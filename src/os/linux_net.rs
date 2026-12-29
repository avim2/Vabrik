// The network and keys on Linux: the same functions as win_net.rs. https is spoken by Node, which every Vabrik has beside it: a small program of
// ours (extensions/https.mjs) gets one request on its standard input, never among its arguments, where other programs could read a key, and
// writes the answer as it comes. Keys and signatures are done by `ring`, which was in this program already.
use crate::service::{Place, Reply};
use ring::{aead, rand, signature};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Node: the one beside this Vabrik, else the one of this PC
fn node() -> PathBuf {
    let own = super::node_in(&crate::util::find_llmroot());
    if own.is_file() { own } else { PathBuf::from("node") }
}
const SPEAKS: &str = include_str!("../../extensions/https.mjs");

/// one request; `on` gets the head once and then the body as it comes, and ends it with false
pub fn https(p: &Place, verb: &str, path: &str, headers: &str, body: &[u8], quiet: Duration, on: &mut dyn FnMut(&Reply, &[u8]) -> bool) -> Result<(), String> {
    let mut c = Command::new(node());
    // (nothing of this program's surroundings that would change how Node behaves; a proxy the owner set counts for the network, never for this PC)
    c.env_clear().envs(std::env::vars().filter(|(k, _)| ["PATH", "HOME", "LANG", "SSL_CERT_FILE", "SSL_CERT_DIR"].contains(&k.as_str()) || p.secure && ["https_proxy", "HTTPS_PROXY", "no_proxy", "NO_PROXY"].contains(&k.as_str())));
    if p.secure {
        c.env("NODE_USE_ENV_PROXY", "1");
    }
    c.args(["--use-system-ca", "--no-warnings", "--input-type=module", "-e", SPEAKS]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    super::quiet(&mut c, false);
    struct End(std::process::Child);
    impl Drop for End {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut ch = End(c.spawn().map_err(|e| format!("Vabrik's own Node did not start: {}", e))?);
    let (mut to, out) = (ch.0.stdin.take().unwrap(), ch.0.stdout.take().unwrap());
    let list: Vec<Value> = headers.split("\r\n").filter_map(|h| h.split_once(':')).map(|(k, v)| json!([k.trim(), v.trim()])).collect();
    let ask = json!({"secure": p.secure, "host": p.host, "port": p.port, "path": format!("{}{}", p.path, path), "verb": verb, "headers": list, "quiet": quiet.as_millis() as u64, "bytes": body.len()});
    // (written on the side: the answer may begin before everything was sent)
    let all = [format!("{}\n", ask).into_bytes(), body.to_vec()].concat();
    // (its end stays open for as long as this is held: with it closed the program knows that nobody waits any more)
    let _open = std::thread::spawn(move || {
        let _ = to.write_all(&all).and_then(|_| to.flush());
        to
    });
    let mut out = BufReader::new(out);
    let mut l = String::new();
    let _ = (&mut out).take(1 << 16).read_line(&mut l);
    let h: Value = serde_json::from_str(&l).unwrap_or(Value::Null);
    let why = |e: &str| match e {
        "time" => "It did not answer in time.".to_string(),
        "name" => format!("{} was not found. Is this PC online?", p.host),
        "certificate" => "Its certificate is not right, so nothing was sent.".to_string(),
        e => format!("{} could not be reached ({}).", p.host, if e.is_empty() { "no answer" } else { e }),
    };
    let Some(status) = h["status"].as_u64() else { return Err(why(h["error"].as_str().unwrap_or(""))) };
    let text = |k: &str| h[k].as_str().map(str::to_string);
    let status = status as u16;
    let head = Reply { status, json: text("type").is_some_and(|t| t.contains("json")), wait: text("wait").filter(|t| t.bytes().all(|b| b.is_ascii_graphic() || b == b' ')), to: text("to").filter(|_| (300..400).contains(&status)), stream: text("type").is_some_and(|t| t.to_lowercase().contains("event-stream")), session: text("session"), asks: text("asks") };
    // each piece: its length in four bytes, then itself. A length of 0 ends it well; without one it broke off
    let mut n = [0u8; 4];
    let mut b = vec![];
    loop {
        out.read_exact(&mut n).map_err(|_| why("the answer broke off"))?;
        let long = u32::from_be_bytes(n) as usize;
        if long == 0 {
            on(&head, &[]);
            return Ok(());
        }
        b.resize(long.min(1 << 24), 0);
        out.read_exact(&mut b).map_err(|_| why("the answer broke off"))?;
        if !on(&head, &b) {
            return Ok(());
        }
    }
}
/// what its server says the file is long (far.rs)
pub fn size_of_url(u: &str) -> Option<u64> {
    let u = url::Url::parse(u).ok()?;
    let path = match u.query() {
        Some(q) => format!("{}?{}", u.path(), q),
        None => u.path().to_string(),
    };
    let p = Place { host: u.host_str()?.into(), port: u.port_or_known_default()?, path: String::new(), secure: u.scheme() == "https" };
    // (the length stands in the head of the answer alone)
    head_length(&p, &path)
}
fn head_length(p: &Place, path: &str) -> Option<u64> {
    let mut long = None;
    https(p, "HEAD", path, "X-Vabrik-Length: 1\r\n", &[], Duration::from_secs(8), &mut |h, b| {
        if h.status == 200 && !b.is_empty() {
            long = std::str::from_utf8(b).ok().and_then(|t| t.parse::<u64>().ok());
        }
        true
    })
    .ok()?;
    long.filter(|n| *n > 0)
}
/// does this PC's network manager call the connection metered? (Nobody says: no)
pub fn metered() -> bool {
    let t = crate::util::exec_out("nmcli", &["-t", "-f", "GENERAL.STATE,GENERAL.METERED", "device", "show"], 3000);
    t.lines().any(|l| l.strip_prefix("GENERAL.METERED:").is_some_and(|m| m.trim().starts_with("yes")))
}

// ---------------------------------------------------------------- the key for notices
/// a private RSA key. Nothing prints it
pub struct Key(signature::RsaKeyPair);
fn from_base64(t: &str) -> Option<Vec<u8>> {
    let (mut out, mut have, mut bits) = (vec![], 0u32, 0);
    for c in t.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None };
        have = have << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((have >> bits) as u8);
        }
    }
    Some(out)
}
impl Key {
    /// from the text in a key file ("-----BEGIN PRIVATE KEY-----", PKCS#8). 2048 bits or more
    pub fn read(pem: &str) -> Option<Key> {
        // (the whole first line as one text in the program would stop installer/make.py, which looks for keys)
        let head = pem.trim_start();
        if !head.starts_with("-----") || !head.trim_start_matches('-').starts_with("BEGIN PRIVATE KEY-") || pem.len() > 1 << 16 {
            return None;
        }
        let inner: String = head.lines().skip(1).take_while(|l| !l.starts_with("-----")).collect();
        signature::RsaKeyPair::from_pkcs8(&from_base64(&inner)?).ok().map(Key)
    }
    /// RSA, PKCS#1 v1.5, SHA-256
    pub fn sign(&self, b: &[u8]) -> Option<Vec<u8>> {
        let mut s = vec![0u8; self.0.public().modulus_len()];
        self.0.sign(&signature::RSA_PKCS1_SHA256, &rand::SystemRandom::new(), b, &mut s).ok()?;
        Some(s)
    }
    /// is `sig` this key's? Asked with the public half alone, as Google does
    pub fn signed(&self, b: &[u8], sig: &[u8]) -> bool {
        signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, signature::KeyPair::public_key(&self.0).as_ref()).verify(b, sig).is_ok()
    }
    /// a new key as the text of a key file, for the self-test: none lies in the source
    pub fn made() -> Option<String> {
        Some(crate::util::exec_out("openssl", &["genpkey", "-quiet", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"], 20_000)).filter(|t| t.starts_with("-----"))
    }
}

// ---------------------------------------------------------------- locked away for this account
/// The key for it lies outside Vabrik's folder (~/.local/share/vabrik/lock, for this account alone), so that a copy of the folder on a stick or in a
/// backup of it opens nothing. Whoever can read every file of this account can open it, as with any program here that has no password of its own
fn lock_key() -> Option<aead::LessSafeKey> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let d = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or(super::home().map(|h| h.join(".local/share")))?.join("vabrik");
    let f = d.join("lock");
    if !f.is_file() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&d).ok()?;
        let mut k = [0u8; 32];
        rand::SecureRandom::fill(&rand::SystemRandom::new(), &mut k).ok()?;
        // (two that begin at once: the first one's counts)
        let t = d.join(format!("lock-{}", std::process::id()));
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&t).and_then(|mut o| o.write_all(&k).and_then(|_| o.sync_all())).ok()?;
        let _ = std::fs::hard_link(&t, &f);
        let _ = std::fs::remove_file(&t);
    }
    let k = std::fs::read(&f).ok()?;
    Some(aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &k).ok()?))
}
const MARK: &[u8] = b"vabrik-1";
pub fn lock_up(b: &[u8]) -> Option<Vec<u8>> {
    let k = lock_key()?;
    let mut n = [0u8; 12];
    rand::SecureRandom::fill(&rand::SystemRandom::new(), &mut n).ok()?;
    let mut t = b.to_vec();
    k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(n), aead::Aad::from(MARK), &mut t).ok()?;
    Some([MARK, &n, &t].concat())
}
pub fn unlock(b: &[u8]) -> Option<Vec<u8>> {
    let r = b.strip_prefix(MARK)?;
    let (n, t) = r.split_at_checked(12)?;
    let mut t = t.to_vec();
    let long = lock_key()?.open_in_place(aead::Nonce::try_assume_unique_for_key(n).ok()?, aead::Aad::from(MARK), &mut t).ok()?.len();
    t.truncate(long);
    Some(t)
}

// ---------------------------------------------------------------- the signature of a new version
/// is `sig` the signature of these bytes, made with the private half of `key`? (ECDSA on P-256 with SHA-256)
pub fn signed(b: &[u8], sig: &[u8], key: &str) -> bool {
    let Some(xy) = crate::renew::unhex(key).filter(|k| k.len() == 64 && sig.len() == 64) else { return false };
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, [&[4u8][..], &xy].concat()).verify(b, sig).is_ok()
}
/// (tests) a key as `signed` takes it: a point of the curve, or no two sides could agree on anything with it
#[cfg(test)]
pub fn takes_key(key: &str) -> bool {
    use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
    let mine = EphemeralPrivateKey::generate(&ECDH_P256, &rand::SystemRandom::new()).unwrap();
    agree_ephemeral(mine, &UnparsedPublicKey::new(&ECDH_P256, [&[4u8][..], &crate::renew::unhex(key).unwrap()].concat()), |_| ()).is_ok()
}
/// a key of its own for the self-test: none lies in the source
pub struct TestKey(signature::EcdsaKeyPair, pub String);
impl TestKey {
    pub fn made() -> Option<TestKey> {
        let r = rand::SystemRandom::new();
        let how = &signature::ECDSA_P256_SHA256_FIXED_SIGNING;
        let k = signature::EcdsaKeyPair::generate_pkcs8(how, &r).ok()?;
        let k = signature::EcdsaKeyPair::from_pkcs8(how, k.as_ref(), &r).ok()?;
        let public = crate::renew::hex(&signature::KeyPair::public_key(&k).as_ref()[1..]);
        Some(TestKey(k, public))
    }
    /// a release's list as installer/release.py writes it
    pub fn list(&self, list: &Value) -> Vec<u8> {
        let t = list.to_string();
        let s = self.0.sign(&rand::SystemRandom::new(), t.as_bytes()).map(|s| s.as_ref().to_vec()).unwrap_or_default();
        json!({"list": t, "signature": crate::renew::hex(&s)}).to_string().into_bytes()
    }
}
