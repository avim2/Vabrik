// The relay on 127.0.0.1 with a PC and phones in this process: who gets through, who does not, what the relay can see,
// and what happens when it goes away.
use super::super::*;
use super::*;

fn keys() -> Keys {
    let (public, private) = keypair();
    Keys { public, private }
}
struct Lab {
    srv: Server,
    info: RelayInfo,
    pc: Keys,
    stop: Arc<AtomicBool>,
    who: Arc<Mutex<(Vec<String>, bool)>>,
    state: Arc<Mutex<Vec<HostState>>>,
}
/// a relay and one PC that answers every phone link with "ok" and echoes each message
fn lab(limits: bool) -> Lab {
    let rk = keys();
    let mut cfg = ServerCfg::new(rk.clone(), vec![7; 32]);
    if !limits {
        cfg.max_fails = 10_000;
        cfg.max_waiting_per_ip = 100;
    }
    let srv = Server::start(TcpListener::bind("127.0.0.1:0").unwrap(), cfg).unwrap();
    let info = RelayInfo { addr: srv.addr.to_string(), key: rk.public, secret: Some(vec![7; 32]) };
    let l = Lab { srv, info, pc: keys(), stop: Arc::new(AtomicBool::new(false)), who: Default::default(), state: Default::default() };
    agent(&l, l.info.clone());
    assert!(until(5000, || l.srv.counts().0 == 1));
    l
}
fn agent(l: &Lab, info: RelayInfo) {
    let (k, stop, who, st) = (l.pc.clone(), l.stop.clone(), l.who.clone(), l.state.clone());
    let pk = l.pc.private.clone();
    let serve = move |mut s: TcpStream, _: String| {
        if read_frame(&mut s).unwrap_or_default() != MODE_PHONE {
            return;
        }
        let Ok((t, _)) = noise_handshake(&mut s, false, &pk, None) else { return };
        let link = Link::new(s, t).unwrap();
        let _ = link.send(&json!({"ok": true, "name": "PC"}), &[]);
        while let Ok((v, _)) = link.recv() {
            let _ = link.send(&json!({"ok": true, "rid": v["rid"], "echo": v["text"]}), &[]);
        }
    };
    std::thread::spawn(move || host_agent(info, k, stop, Arc::new(move || who.lock().unwrap().clone()), Arc::new(serve), Arc::new(move |s| st.lock().unwrap().push(s))));
}
fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}
fn set_who(l: &Lab, allow: Vec<String>, pair: bool) {
    *l.who.lock().unwrap() = (allow, pair);
    std::thread::sleep(Duration::from_millis(900));
}
fn phone(l: &Lab, k: &Keys, info: RelayInfo) -> Result<PhoneSession, String> {
    let pin = PcPin { public: l.pc.public.clone(), name: "PC".into(), relay: Some(RelayInfo { secret: None, ..info }), ..Default::default() };
    PhoneSession::connect_any(&pin.ways(k), k, &pin, Arc::new(|| {}))
}
fn end(l: &Lab) {
    l.stop.store(true, Ordering::SeqCst);
    l.srv.stop();
}

#[test]
fn setup_line_round_trip() {
    let i = RelayInfo { addr: "relay.example.com:443".into(), key: vec![1; 32], secret: Some(vec![2; 32]) };
    assert_eq!(RelayInfo::parse(&format!(" {}\n", i.line())).unwrap(), i);
    assert!(RelayInfo::parse("odrelay1/x/00/00").is_err());
    assert!(!i.for_phone().to_string().contains(&"02".repeat(32)));
    assert_eq!(with_port("a.b"), "a.b:47611");
    assert_eq!(with_port("1.2.3.4:443"), "1.2.3.4:443");
    assert_eq!(with_port("[::1]:443"), "[::1]:443");
}

#[test]
fn a_paired_phone_gets_through_and_others_do_not() {
    let l = lab(false);
    let (good, bad) = (keys(), keys());
    assert!(phone(&l, &good, l.info.clone()).is_err(), "not on the list yet");
    set_who(&l, vec![hex(&good.public)], false);
    let s = phone(&l, &good, l.info.clone()).unwrap();
    assert!(s.via.starts_with("relay "));
    assert_eq!(s.call("x", json!({"text": "hello"}), 5000).unwrap()["echo"], json!("hello"));
    // a large message, both ways
    let big = "z".repeat(3_000_000);
    assert_eq!(s.call("x", json!({"text": big}), 20000).unwrap()["echo"].as_str().unwrap().len(), 3_000_000);
    assert!(phone(&l, &bad, l.info.clone()).is_err(), "an unknown phone");
    // taken off the list: refused from then on
    set_who(&l, vec![], false);
    assert!(phone(&l, &good, l.info.clone()).is_err());
    drop(s);
    assert!(until(5000, || l.srv.counts().1 == 0), "both ends are let go");
    l.stop.store(true, Ordering::SeqCst);
    assert!(until(5000, || l.srv.counts().0 == 0));
    end(&l);
}

#[test]
fn a_strange_device_at_the_lan_address_does_not_stop_the_relay() {
    let l = lab(false);
    let k = keys();
    set_who(&l, vec![hex(&k.public)], false);
    // something else answers at the PC's home address: another Vabrik with another key
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = other.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut s, _) = other.accept().unwrap();
        let _ = read_frame(&mut s);
        let _ = noise_handshake(&mut s, false, &keypair().1, None);
        std::thread::sleep(Duration::from_millis(500));
    });
    let pin = PcPin { addr, public: l.pc.public.clone(), name: "PC".into(), relay: Some(RelayInfo { secret: None, ..l.info.clone() }) };
    let s = PhoneSession::connect_any(&pin.ways(&k), &k, &pin, Arc::new(|| {})).unwrap();
    assert!(s.via.starts_with("relay "));
    end(&l);
}

#[test]
fn wrong_secret_and_wrong_relay_are_refused() {
    let l = lab(false);
    // a stranger with a wrong secret cannot register as a PC
    let other = keys();
    let r = open(&l.info.addr, K_PC, &other.private, Some(&[9; 32]), &l.info.key).and_then(|(_, k)| ask(&k, json!({"op": "host", "allow": [], "pair": true})));
    assert!(r.is_err());
    // a device (no secret) can neither register nor take another's connection
    for op in ["host", "take"] {
        let r = open(&l.info.addr, K_DEVICE, &other.private, None, &l.info.key).and_then(|(_, k)| ask(&k, json!({"op": op, "ticket": "", "allow": []})));
        assert!(r.is_err());
    }
    assert_eq!(l.srv.counts().0, 1);
    // a server with another key is not the relay
    let e = phone(&l, &other, RelayInfo { key: vec![3; 32], ..l.info.clone() }).err().unwrap();
    assert!(e.contains("not your relay"), "{}", e);
    end(&l);
}

#[test]
fn a_guest_reaches_only_a_pc_that_shows_a_code() {
    let l = lab(false);
    let info = RelayInfo { addr: l.info.addr.clone(), ..Default::default() };
    let guest = || Relay { info: info.clone(), pc: String::new(), keys: None }.dial_tcp();
    assert!(guest().err().unwrap().contains("pairing code"));
    set_who(&l, vec![], true);
    assert!(guest().is_ok());
    // a guest cannot name a PC
    assert!(Relay { info: info.clone(), pc: hex(&l.pc.public), keys: None }.dial_tcp().is_err());
    end(&l);
}

#[test]
fn the_relay_sees_only_ciphertext() {
    // a tap in front of the relay records every byte in both directions, on the phone's and the PC's side
    let l = lab(false);
    l.stop.store(true, Ordering::SeqCst);
    assert!(until(5000, || l.srv.counts().0 == 0));
    let seen: Arc<Mutex<Vec<u8>>> = Default::default();
    let tap = TcpListener::bind("127.0.0.1:0").unwrap();
    let (ta, to, s2) = (tap.local_addr().unwrap(), l.srv.addr, seen.clone());
    std::thread::spawn(move || {
        for a in tap.incoming().flatten() {
            let Ok(b) = TcpStream::connect(to) else { return };
            for (mut f, mut t) in [(a.try_clone().unwrap(), b.try_clone().unwrap()), (b, a)] {
                let s3 = s2.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 16384];
                    while let Ok(n) = f.read(&mut buf) {
                        if n == 0 || t.write_all(&buf[..n]).is_err() {
                            break;
                        }
                        s3.lock().unwrap().extend_from_slice(&buf[..n]);
                    }
                    let _ = t.shutdown(Shutdown::Both);
                });
            }
        }
    });
    let info = RelayInfo { addr: ta.to_string(), ..l.info.clone() };
    let l = Lab { stop: Arc::new(AtomicBool::new(false)), ..l };
    agent(&l, info.clone());
    assert!(until(5000, || l.srv.counts().0 == 1));
    let k = keys();
    set_who(&l, vec![hex(&k.public)], false);
    let s = phone(&l, &k, info).unwrap();
    let secret = "the owner's private words";
    assert_eq!(s.call("x", json!({"text": secret}), 5000).unwrap()["echo"], json!(secret));
    let b = seen.lock().unwrap().clone();
    assert!(b.len() > 500);
    let has = |n: &[u8]| b.windows(n.len()).any(|w| w == n);
    for n in [secret.as_bytes(), b"echo", b"\"op\"", hex(&k.public).as_bytes(), &k.public, &l.pc.public, &[7u8; 32]] {
        assert!(!has(n), "{}", String::from_utf8_lossy(n));
    }
    end(&l);
}

#[test]
fn the_pc_comes_back_after_the_relay_restarts() {
    let l = lab(false);
    let addr = l.srv.addr;
    l.srv.stop();
    assert!(until(5000, || matches!(l.state.lock().unwrap().last(), Some(HostState::Down(_)))));
    let mut again = None;
    for _ in 0..200 {
        match TcpListener::bind(addr) {
            Ok(x) => {
                again = Some(x);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let srv = Server::start(again.expect("the port is free again"), l.srv.core.cfg.clone()).unwrap();
    assert!(until(20000, || srv.counts().0 == 1), "{:?}", l.state.lock().unwrap());
    l.stop.store(true, Ordering::SeqCst);
    srv.stop();
}

#[test]
fn strangers_are_cut_off() {
    let l = lab(true);
    // junk, then the address is ignored for a minute
    for _ in 0..12 {
        let mut s = TcpStream::connect(l.srv.addr).unwrap();
        let _ = s.write_all(b"GET / HTTP/1.1\r\n\r\n");
        let mut b = [0u8; 16];
        let _ = s.set_read_timeout(Some(Duration::from_millis(3000)));
        assert!(matches!(s.read(&mut b), Ok(0) | Err(_)));
    }
    let e = phone(&l, &keys(), l.info.clone()).err().unwrap();
    assert!(!e.contains("not connected"), "{}", e);
    // the PC that was already connected stays
    assert_eq!(l.srv.counts().0, 1);
    end(&l);
}

#[test]
fn two_pcs_and_their_phones_share_a_relay() {
    let a = lab(false);
    // a second PC with its own key and phone list on the same relay
    let b = Lab { srv: Server::start(TcpListener::bind("127.0.0.1:0").unwrap(), ServerCfg::new(keys(), vec![1; 32])).unwrap(), info: a.info.clone(), pc: keys(), stop: Default::default(), who: Default::default(), state: Default::default() };
    agent(&b, a.info.clone());
    assert!(until(5000, || a.srv.counts().0 == 2));
    let (pa, pb) = (keys(), keys());
    set_who(&a, vec![hex(&pa.public)], false);
    set_who(&b, vec![hex(&pb.public)], false);
    // both pairs at the same time
    let sa = phone(&a, &pa, a.info.clone()).unwrap();
    let sb = phone(&b, &pb, a.info.clone()).unwrap();
    for i in 0..20 {
        assert_eq!(sa.call("x", json!({"text": format!("a{}", i)}), 5000).unwrap()["echo"], json!(format!("a{}", i)));
        assert_eq!(sb.call("x", json!({"text": format!("b{}", i)}), 5000).unwrap()["echo"], json!(format!("b{}", i)));
    }
    // neither phone gets to the other PC
    assert!(phone(&b, &pa, a.info.clone()).is_err());
    assert!(phone(&a, &pb, a.info.clone()).is_err());
    // one PC going away leaves the other pair alone
    b.stop.store(true, Ordering::SeqCst);
    assert!(until(5000, || a.srv.counts().0 == 1));
    assert_eq!(sa.call("x", json!({"text": "still here"}), 5000).unwrap()["echo"], json!("still here"));
    end(&b);
    end(&a);
}
