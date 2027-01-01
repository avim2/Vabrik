// The phone's notices: one for each thing that waits or is ready, under a name of its own, "<PC>|<what>:<which>". The name says
// where a tap leads (an answer to its chat, everything else to what waits) and which notice goes when its thing is done.
use super::*;

/// how long after a push it is looked at once more whether the owner put the phone away meanwhile
const LATE: std::time::Duration = std::time::Duration::from_millis(1500);

/// what a push is about
pub(crate) fn name(pc: &str, e: &Value) -> Option<String> {
    let what = match s(e, "ev") {
        "answered" => format!("answer:{}", s(e, "sid")),
        "card" => format!("card:{}", s(&e["card"], "reqId")),
        "card_done" => format!("card:{}", s(e, "reqId")),
        // (of these the PC says no more than that there are some)
        "hidden_card" => "hidden:".into(),
        "escalation" => format!("ask:{}", s(&e["escalation"], "id")),
        _ => return None,
    };
    Some(format!("{}|{}", pc, what))
}
/// a push came from this PC (on the link's thread, also while the app is away). True: Android shows the owner a notice of it
pub(super) fn heard(plat: &Platform, pc: &str, e: &Value) -> bool {
    let Some(name) = name(pc, e) else { return false };
    let Some((title, text)) = away(e) else {
        plat.done(&name);
        return false;
    };
    // (Google was faster, with this or with the word that it is over)
    if !plat.wanted(pc, &name, e["id"].as_u64()) {
        return true;
    }
    if plat.in_back() {
        plat.notify(&name, &title, &text);
        return true;
    }
    // the owner may be putting the phone away at this very moment: look again shortly after
    plat.notify_soon(&name, &title, &text);
    let plat = plat.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LATE);
        plat.notify_late(&name);
    });
    false
}

impl PhoneApp {
    pub(super) fn pc_id(&self) -> String {
        self.pc.as_ref().map(|p| odlink::node_id_of(&p.public)).unwrap_or_default()
    }
    /// with every picture: a notice was tapped, or the chat it is about is in view
    pub(super) fn notices(&mut self) {
        #[cfg(target_os = "android")]
        self.plat.hung(crate::google::hung());
        if let Some(name) = self.plat.tapped() {
            self.tapped(&name);
        }
        if let (Screen::Session(sid), false) = (&self.screen, self.plat.in_back()) {
            self.plat.seen(&format!("{}|answer:{}", self.pc_id(), sid));
        }
    }
    fn tapped(&mut self, name: &str) {
        let Some((pc, what)) = name.split_once('|') else { return };
        // a test is about nothing: the app comes to the front as it was left
        if what == "test:" {
            return;
        }
        if self.pc_id() != pc {
            // (a PC that was forgotten since: the app just opens)
            let Some(p) = self.pcs.iter().find(|p| odlink::node_id_of(&p.public) == pc).cloned() else { return };
            self.open_pc(Some(p));
        }
        self.sheet = None;
        match what.split_once(':') {
            Some(("answer", sid)) if !sid.is_empty() => {
                self.go_root(Screen::Session(sid.into()));
                self.to_end = true;
            }
            _ => self.go_root(Screen::Needs),
        }
    }
    /// the PC's list of what waits: the notice of anything that is not on it any more goes (what was answered while the app slept)
    pub(super) fn notices_left(&self, needs: &Value) {
        let ids = |k: &str, id: &str, what: &str| needs[k].as_array().into_iter().flatten().map(|x| format!("{}:{}", what, s(x, id))).collect::<Vec<_>>();
        let mut open: HashSet<String> = ids("cards", "reqId", "card").into_iter().chain(ids("escalations", "id", "ask")).collect();
        if needs["hidden"].as_u64().unwrap_or(0) > 0 {
            open.insert("hidden:".into());
        }
        let pc = self.pc_id();
        let other = |what: &str| what.starts_with("answer:") || what == "test:";
        self.plat.keep_notices(|n| !n.split_once('|').is_some_and(|(p, what)| p == pc && !other(what) && !open.contains(what)));
    }
    /// the PC's list of chats: the notice of an answer goes once somebody read that answer at the PC. (One that is still at work, and a chat
    /// that is not in the list, a hidden one say, tell nothing)
    pub(super) fn notices_read(&self, chats: &Value) {
        let read = |x: &Value| x["run"].is_null() && x.get("unread").is_some_and(|u| u.is_null() || u["seen"] == json!(true));
        let ids: HashSet<String> = chats["list"].as_array().into_iter().flatten().filter(|x| read(x)).map(|x| format!("answer:{}", s(x, "id"))).collect();
        let pc = self.pc_id();
        self.plat.keep_notices(|n| !n.split_once('|').is_some_and(|(p, what)| p == pc && ids.contains(what)));
    }
    /// a PC that is forgotten has nothing more to say
    pub(super) fn notices_forget(&self) {
        let pc = self.pc_id();
        self.plat.keep_notices(|n| n.split_once('|').is_none_or(|(p, _)| p != pc));
        if let Some(g) = self.plat.google.clone() {
            let book = self.plat.book();
            std::thread::spawn(move || crate::push::forget(&book, &*g, &pc));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(k: u8) -> PcPin {
        PcPin { addr: "127.0.0.1:1".into(), public: vec![k; 32], name: format!("PC {}", k), relay: None }
    }
    fn of(k: u8) -> String {
        odlink::node_id_of(&[k; 32])
    }
    fn app(dir: &str) -> PhoneApp {
        let dir = std::env::temp_dir().join(format!("od-phone-{}-{}", dir, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        let _turn = crate::theme::turn();
        crate::theme::setup(&ctx, true);
        let mut a = PhoneApp::new(ctx, Platform::desktop(dir), None);
        // (no link: what a PC says goes in by hand)
        a.net.send(Cmd::Use(None));
        (a.pc, a.pcs, a.screen) = (Some(pin(1)), vec![pin(1), pin(2)], Screen::Home);
        a
    }
    /// the next picture
    fn frame(a: &mut PhoneApp) {
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 915.0))), ..Default::default() };
        let _ = a.ctx.clone().run_ui(raw, |ui| a.frame(ui));
    }
    fn answer(sid: &str) -> Value {
        json!({"ev": "answered", "sid": sid, "about": "Make a page", "failed": false})
    }
    fn card(req: &str) -> Value {
        json!({"ev": "card", "card": {"reqId": req, "sid": "s-1", "tool": "bash", "what": "dir", "projectName": "Bees"}})
    }

    #[test]
    fn a_tap_leads_to_what_the_notice_is_about() {
        let mut a = app("tap");
        frame(&mut a);
        assert!(a.screen == Screen::Home);
        a.sheet = Some(Sheet::Plus);
        a.plat.put_away(true);
        assert!(heard(&a.plat, &of(1), &answer("s-7")) && heard(&a.plat, &of(1), &card("r-1")) && heard(&a.plat, &of(1), &json!({"ev": "hidden_card"})));
        let l = a.plat.hanging();
        assert_eq!(l.len(), 3);
        a.plat.put_away(false);
        let at = |what: &str| l.iter().find(|n| n.contains(what)).unwrap().clone();
        a.plat.tap(&at("|answer:"));
        frame(&mut a);
        assert!(a.screen == Screen::Session("s-7".into()) && a.back == [Screen::Home] && a.sheet.is_none() && a.to_end);
        for what in ["|card:", "|hidden:"] {
            a.go_root(Screen::Search);
            a.plat.tap(&at(what));
            frame(&mut a);
            assert!(a.screen == Screen::Needs && a.back == [Screen::Home], "{}", what);
        }
        // once: the next picture goes nowhere
        a.go_root(Screen::Home);
        frame(&mut a);
        assert!(a.screen == Screen::Home);
    }
    #[test]
    fn a_tap_on_another_pcs_notice_opens_that_pc() {
        let mut a = app("tap2");
        a.plat.tap(&format!("{}|answer:s-9", of(2)));
        frame(&mut a);
        assert!(a.pc_id() == of(2) && a.screen == Screen::Session("s-9".into()));
        // a PC that is not known here, or no name at all: nothing moves
        for n in [format!("{}|answer:s-1", of(3)), "ranker_group".into(), String::new()] {
            a.plat.tap(&n);
            frame(&mut a);
            assert!(a.pc_id() == of(2) && a.screen == Screen::Session("s-9".into()));
        }
    }
    #[test]
    fn a_notice_goes_when_its_thing_is_done() {
        let mut a = app("done");
        let pc = of(1);
        let say = |a: &PhoneApp, e: Value| heard(&a.plat, &of(1), &e);
        let left = |a: &PhoneApp| a.plat.hanging().iter().map(|n| n.split_once('|').unwrap().1.to_string()).collect::<Vec<_>>();
        a.plat.put_away(true);
        for e in [answer("s-1"), answer("s-2"), card("r-1"), card("r-2"), card("r-3"), json!({"ev": "escalation", "escalation": {"id": "e-1", "text": "Which?"}}), json!({"ev": "hidden_card"})] {
            assert!(say(&a, e));
        }
        assert_eq!(left(&a), ["answer:s-1", "answer:s-2", "ask:e-1", "card:r-1", "card:r-2", "card:r-3", "hidden:"]);
        // answered on the PC while the phone is away
        assert!(!say(&a, json!({"ev": "card_done", "reqId": "r-1"})));
        // the same number at another PC is another card
        heard(&a.plat, &of(2), &json!({"ev": "card_done", "reqId": "r-2"}));
        assert_eq!(left(&a), ["answer:s-1", "answer:s-2", "ask:e-1", "card:r-2", "card:r-3", "hidden:"]);
        // the chat is the page that was left, but nobody sees it yet
        a.screen = Screen::Session("s-1".into());
        frame(&mut a);
        assert!(left(&a).contains(&"answer:s-1".to_string()));
        a.plat.put_away(false);
        frame(&mut a);
        assert_eq!(left(&a), ["answer:s-2", "ask:e-1", "card:r-2", "card:r-3", "hidden:"]);
        // the PC's list of what still waits; what another PC said stays
        a.plat.notify(&format!("{}|card:r-9", of(2)), "x", "y");
        a.on_reply("needs".into(), Ok(json!({"cards": [{"reqId": "r-3"}], "escalations": [{"id": "e-1"}], "hidden": 1})));
        assert_eq!(left(&a).len(), 5, "{:?}", left(&a));
        assert!(!a.plat.hanging().contains(&format!("{}|card:r-2", pc)));
        a.on_reply("needs".into(), Ok(json!({"cards": [], "escalations": [], "hidden": 0})));
        let mut l = left(&a);
        l.sort();
        assert_eq!(l, ["answer:s-2", "card:r-9"]);
        // read at the PC: not while it works on, not while it is new there, and nothing is known of a chat that is not named
        let row = |id: &str, run: Value, unread: Value| json!({"id": id, "run": run, "unread": unread});
        for l in [json!([]), json!([{"id": "s-2"}]), json!([row("s-2", json!({"state": "working"}), Value::Null)]), json!([row("s-2", Value::Null, json!({"kind": "done"})), row("s-1", Value::Null, Value::Null)])] {
            a.on_reply("sessions:".into(), Ok(json!({"list": l})));
            assert_eq!(left(&a).len(), 2, "{:?}", left(&a));
        }
        a.on_reply("sessions:".into(), Ok(json!({"list": [row("s-2", Value::Null, Value::Null)]})));
        assert_eq!(left(&a), ["card:r-9"]);
        // and a PC that is forgotten takes its own along
        a.forget();
        assert_eq!(left(&a), ["card:r-9"]);
    }
    /// of a folder that stays on the PC there are no words: a whole sentence all the same
    #[test]
    fn a_notice_without_words_is_a_sentence() {
        let of = |e: Value| away(&e).unwrap();
        assert_eq!(of(json!({"ev": "escalation", "escalation": {"id": "e-1", "text": " "}})), ("A chat".to_string(), "waits for your answer".to_string()));
        assert_eq!(of(json!({"ev": "escalation", "escalation": {"id": "e-1", "projectName": "Bees", "text": "Which?"}})), ("Bees".to_string(), "asks: Which?".to_string()));
        for text in ["The work stopped before it was done. The coder declined a task.", "The coder declined a task."] {
            assert_eq!(of(json!({"ev": "escalation", "escalation": {"id": "e-1", "projectName": "Bees", "kind": "stopped", "text": text}})), ("Bees".to_string(), "stopped early: The coder declined a task.".to_string()));
        }
        let tried = |t: &str| of(json!({"ev": "escalation", "escalation": {"id": "e-1", "projectName": "Bees", "kind": "checkin", "text": t}})).1;
        assert_eq!((tried("The hive opens."), tried("")), ("can be tried: The hive opens.".to_string(), "has something you can try".to_string()));
        assert_eq!(of(json!({"ev": "card", "card": {"reqId": "r-1"}})).1, "waits for your yes or no");
        assert_eq!(of(json!({"ev": "card", "card": {"reqId": "r-1", "tool": "bash", "what": "dir"}})).1, "wants to run dir");
    }
    /// pushed while the app was still on the screen: a notice only if it was put away right after, and the thing is still open
    #[test]
    fn a_late_notice_is_only_for_what_is_still_open() {
        let mut a = app("late");
        a.screen = Screen::Session("s-1".into());
        for e in [card("r-1"), card("r-2"), answer("s-1"), answer("s-2")] {
            assert!(!heard(&a.plat, &of(1), &e));
        }
        heard(&a.plat, &of(1), &json!({"ev": "card_done", "reqId": "r-1"}));
        frame(&mut a);
        a.plat.put_away(true);
        let end = std::time::Instant::now() + LATE * 6;
        while a.plat.hanging().len() < 2 && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-2", of(1)), format!("{}|card:r-2", of(1))]);
    }
    /// the whole way, with a PC at the other end of a real link and the tests' own Google: the address, "told", a notice that comes
    /// both ways, one that only Google brings, and the end of it
    #[test]
    fn a_notice_comes_once_whichever_way() {
        use crate::push::tests::{hello, tok, Play};
        use std::sync::{mpsc::channel, Arc};
        use std::time::{Duration, Instant};
        let until = |what: &str, f: &mut dyn FnMut() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(20), "{}", what);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let (public, private) = odlink::keypair();
        let seal = odlink::seal::new_key();
        let ((asked, asks), (say, says), hex) = (channel::<Value>(), channel::<Value>(), odlink::hex(&seal));
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            assert_eq!(odlink::read_frame(&mut c).unwrap(), odlink::MODE_PHONE);
            let (t, _) = odlink::noise_handshake(&mut c, false, &private, None).unwrap();
            let link = odlink::Link::new(c, t).unwrap();
            link.send(&hello("1:2:android:3"), &[]).unwrap();
            let l2 = link.clone();
            std::thread::spawn(move || says.iter().for_each(|e| l2.send(&e, &[]).unwrap()));
            while let Ok((q, _)) = link.recv() {
                let _ = link.send(&json!({"rid": q["rid"], "ok": true, "seal": hex}), &[]);
                let _ = asked.send(q);
            }
        });
        let next = |op: &str| loop {
            let q = asks.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("no {}", op));
            if q["op"] == json!(op) {
                return q;
            }
        };

        let dir = std::env::temp_dir().join(format!("od-phone-push-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pc = odlink::node_id_of(&public);
        Store::new(dir.clone()).save_pc(&PcPin { addr, public, name: "PC".into(), relay: None });
        let ctx = egui::Context::default();
        let _turn = crate::theme::turn();
        crate::theme::setup(&ctx, true);
        let (mut plat, google) = (Platform::desktop(dir.clone()), Arc::new(Play::default()));
        plat.google = Some(google.clone());
        plat.put_away(true);
        let mut a = PhoneApp::new(ctx, plat, None);
        assert_eq!(next("push_token")["token"], json!(tok("1")));
        until("the key", &mut || std::fs::read_to_string(dir.join("push.json")).is_ok_and(|t| t.contains(&odlink::hex(&seal))));
        // what Google brings: sealed by the PC, and the receiver of the phone
        let brings = |a: &PhoneApp, v: Value| {
            let (n, c) = odlink::seal::seal(&seal, &v).unwrap();
            let r = crate::push::came(&a.plat.book(), &n, &c, now_ms());
            match &r {
                Some(crate::push::Came::Show(name, _, _)) => a.plat.hung(vec![(name.clone(), true)]),
                Some(crate::push::Came::Gone(name)) => a.plat.hung(vec![(name.clone(), false)]),
                None => {}
            }
            r.is_some()
        };
        let at = now_ms();
        let sealed = |id: u64, sid: &str| json!({"id": id, "at": at, "k": "answered", "sid": sid, "about": "Make a page", "failed": false});
        let linked = |id: u64, sid: &str| json!({"ev": "answered", "id": id, "sid": sid, "about": "Make a page", "failed": false});

        // over the link, while the phone is put away: shown, and the PC hears it. Google's copy is not shown again
        say.send(linked(at, "s-1")).unwrap();
        assert_eq!(next("told")["id"], json!(at));
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-1", pc)]);
        assert!(!brings(&a, sealed(at, "s-1")));
        // Google first, the link later: one notice too
        assert!(brings(&a, sealed(at + 1, "s-2")));
        a.plat.unnotify(&format!("{}|answer:s-2", pc));
        say.send(linked(at + 1, "s-2")).unwrap();
        assert_eq!(next("told")["id"], json!(at + 1));
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-1", pc)]);
        // the app is in view: the PC hears that too, and there is no notice
        a.plat.put_away(false);
        say.send(linked(at + 2, "s-3")).unwrap();
        assert_eq!(next("told")["id"], json!(at + 2));
        assert!(!brings(&a, sealed(at + 2, "s-3")));
        // a notice from Google goes, as any other, when its chat is in view
        assert!(brings(&a, sealed(at + 3, "s-4")));
        assert_eq!(a.plat.hanging().len(), 2);
        a.go_root(Screen::Session("s-4".into()));
        frame(&mut a);
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-1", pc)]);
        // the PC's test shows although the app is in view, stays when the list of what waits comes, and a tap on it moves nothing
        assert!(brings(&a, json!({"k": "test", "id": now_ms() + 50, "at": at})));
        a.on_reply("needs".into(), Ok(json!({"cards": [], "escalations": [], "hidden": 0})));
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-1", pc), format!("{}|test:", pc)]);
        a.plat.tap(&format!("{}|test:", pc));
        frame(&mut a);
        assert!(a.screen == Screen::Session("s-4".into()));
        a.plat.unnotify(&format!("{}|test:", pc));
        // Google says that a card is over while the phone sleeps: when the link's own word of the card comes, it is not shown
        // (s-3 was told of a moment ago, in view: putting the phone away now would bring a late notice of it)
        a.plat.unnotify(&format!("{}|answer:s-3", pc));
        a.plat.put_away(true);
        assert!(brings(&a, json!({"k": "done", "id": now_ms() + 61, "at": at, "reqId": "r-9"})));
        say.send(json!({"ev": "card", "id": now_ms() + 60, "card": {"reqId": "r-9", "tool": "bash", "what": "dir"}})).unwrap();
        next("told");
        assert_eq!(a.plat.hanging(), [format!("{}|answer:s-1", pc)]);
        a.plat.put_away(false);
        // a card that was answered on the PC does not come any more
        say.send(json!({"ev": "card_done", "id": at + 4, "reqId": "r-1"})).unwrap();
        until("the card is done", &mut || std::fs::read_to_string(dir.join("push.json")).is_ok_and(|t| t.contains("|card:r-1")));
        assert!(!brings(&a, json!({"id": at + 5, "at": at, "k": "card", "reqId": "r-1", "who": "Bees", "what": "dir"})));
        // switched off on the PC while the phone is connected, and on again
        let has_key = || std::fs::read_to_string(dir.join("push.json")).is_ok_and(|t| t.contains(&odlink::hex(&seal)));
        let deleted = || google.asked().iter().filter(|q| q.starts_with("DELETE projects/my-desk/installations/")).count();
        say.send(json!({"ev": "push", "push": null})).unwrap();
        until("switched off", &mut || !has_key() && deleted() == 1);
        say.send(json!({"ev": "push", "push": hello("1:2:android:3")["push"]})).unwrap();
        assert_eq!(next("push_token")["token"], json!(tok("1")));
        until("switched on", &mut || has_key());
        // forgotten: the key is gone here, and the phone's place at Google
        a.forget();
        until("deleted at Google", &mut || deleted() == 2);
        assert!(!brings(&a, sealed(at + 6, "s-5")) && a.plat.hanging().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
