// "Use this PC" (src/screen) end to end, with the stand-in for Claude and a small window of its own on a desktop of its own: nothing of it
// is seen on the screen, and nobody's mouse or keyboard is touched. What must hold: off until the person switches it on; asked as the
// chat's permission mode says; what sends, buys or deletes is asked by itself; a password is typed and never told; one chat at a time.
use super::back_t::{still, talk, turn};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_COMMAND && a.0 & 0xffff == 11 {
            let _ = SetWindowTextW(h, w!("A small form (saved)"));
        }
        // (a question in a window of its own, a moment later, as programs do it)
        if m == WM_COMMAND && a.0 & 0xffff == 13 {
            SetTimer(Some(h), 7, 120, None);
        }
        if m == WM_TIMER && a.0 == 7 {
            let _ = KillTimer(Some(h), 7);
            let r = MessageBoxW(Some(h), w!("Do you want to permanently delete a.docx?"), w!("Really?"), MB_YESNO);
            let _ = SetWindowTextW(h, if r == IDYES { w!("A small form (gone)") } else { w!("A small form (stays)") });
        }
        DefWindowProcW(h, m, a, l)
    }
}
/// a program that paints its buttons itself: Windows has no name for any of them
unsafe extern "system" fn painted(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        match m {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut p);
                let f = CreateFontW(20, 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
                let was = SelectObject(dc, f.into());
                let paper = CreateSolidBrush(COLORREF(0x00ff_ffff));
                FillRect(dc, &RECT { left: 0, top: 0, right: 600, bottom: 400 }, paper);
                SetBkMode(dc, TRANSPARENT);
                for (y, t) in [(40, "New letter"), (120, "Send letter"), (200, "Boards on the shelf: 41")] {
                    let _ = TextOutW(dc, 40, y, &t.encode_utf16().collect::<Vec<_>>());
                }
                SelectObject(dc, was);
                let _ = (DeleteObject(f.into()), DeleteObject(paper.into()));
                let _ = EndPaint(h, &p);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = (l.0 as u16 as i32, (l.0 >> 16) as u16 as i32);
                let _ = SetWindowTextW(h, match y { 30..=75 if x < 200 => w!("Painted board (new)"), 110..=155 if x < 200 => w!("Painted board (sent)"), _ => w!("Painted board (beside)") });
            }
            _ => {}
        }
        DefWindowProcW(h, m, a, l)
    }
}
fn paint() -> HWND {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(painted), lpszClassName: w!("VabrikTestPaint"), ..Default::default() };
        RegisterClassW(&c);
        CreateWindowExW(Default::default(), w!("VabrikTestPaint"), w!("Painted board"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 600, 50, 460, 330, None, None, None, None).expect("a window")
    }
}
fn window() -> HWND {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("VabrikTestForm"), ..Default::default() };
        RegisterClassW(&c);
        let top = CreateWindowExW(Default::default(), w!("VabrikTestForm"), w!("A small form"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 500, 400, None, None, None, None).expect("a window");
        let mk = |class: PCWSTR, t: PCWSTR, st: u32, y: i32, id: isize| {
            CreateWindowExW(Default::default(), class, t, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(st), 20, y, 300, 26, Some(top), Some(HMENU(id as *mut _)), None, None).expect("a part of it")
        };
        mk(w!("STATIC"), w!("File name:"), 0, 10, 1);
        mk(w!("EDIT"), w!("a.docx"), 0x00810000, 40, 2);
        mk(w!("STATIC"), w!("Password:"), 0, 70, 3);
        mk(w!("EDIT"), w!("made-up-old"), 0x00810020, 100, 4);
        mk(w!("BUTTON"), w!("&Keep a copy"), 0x3, 130, 5);
        mk(w!("BUTTON"), w!("&Save"), 0, 200, 11);
        mk(w!("BUTTON"), w!("&Clean up..."), 0, 280, 13);
        top
    }
}
/// a desktop that nobody sees, and nothing on it
pub(crate) fn empty() -> isize {
    unsafe { CreateDesktopW(w!("VabrikEmpty"), None, None, Default::default(), 0x10000000, None).map(|d| d.0 as isize).unwrap_or(0) }
}
/// a desktop that nobody sees, with the window on it
fn hidden() -> (isize, isize, isize) {
    unsafe {
        let d = CreateDesktopW(w!("VabrikTest"), None, None, Default::default(), 0x10000000, None).expect("a desktop");
        let raw = d.0 as isize;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = SetThreadDesktop(HDESK(raw as *mut _));
            let _ = tx.send(paint().0 as isize);
            let _ = tx.send(window().0 as isize);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        });
        let p = rx.recv().unwrap_or(0);
        (raw, rx.recv().unwrap_or(0), p)
    }
}
/// what stands in one of its parts, read past Vabrik
fn part(h: isize, id: i32) -> String {
    unsafe {
        let Ok(p) = GetDlgItem(Some(HWND(h as *mut _)), id) else { return "none".into() };
        let mut b = [0u16; 200];
        let n = SendMessageW(p, WM_GETTEXT, Some(WPARAM(200)), Some(LPARAM(b.as_mut_ptr() as isize))).0 as usize;
        String::from_utf16_lossy(&b[..n.min(200)])
    }
}
fn title(h: isize) -> String {
    let mut b = [0u16; 200];
    let n = unsafe { GetWindowTextW(HWND(h as *mut _), &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}
fn call(steps: &str) -> String {
    format!("Go\n@callall screen {}", json!({"do": steps}))
}
/// a message, every card answered by `say`: the cards' kinds and words, and what the tool gave back
fn cards(be: &Backend, ev: &mut Ev, c: &str, steps: &str, say: &dyn Fn(&Value) -> &'static str) -> (Vec<(String, String)>, String) {
    let n = talk(be, c).iter().filter(|l| l.starts_with("A ")).count();
    let mut l = vec![];
    if let Err(e) = be.chat_send(c, &call(steps), &[]) {
        return (l, format!("not sent: {}", e));
    }
    let end = now_ms() + 60000;
    while now_ms() < end {
        if let Some(k) = ev.wait(150, |v| v["t"] == json!("approval") && v["sid"] == json!(c)) {
            l.push((str_of(&k["input"], "kind").to_string(), str_of(&k["input"], "question").to_string()));
            let _ = be.sec_answer(c, str_of(&k, "reqId"), say(&k["input"]), None);
        } else if still(be, c) && talk(be, c).iter().filter(|l| l.starts_with("A ")).count() > n {
            break;
        }
    }
    (l, talk(be, c).last().cloned().unwrap_or_default())
}

pub fn screen_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("screen");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let (d, h, board) = hidden();
    *be.screen.test.lock().unwrap() = Some(d);
    let new = |f: Freedom| be.chat_new(None, None, Some(&claude()), None, Some(f)).unwrap_or_default();
    let yes = |_: &Value| "allow";
    let kinds = |l: &[(String, String)]| l.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(" ");
    const SAVE: &str = "go \"A small form\"\nwrite \"b.docx\" in \"File name\"\npress \"Save\"";

    // ---- off at first
    let a = new(Freedom::Plus);
    let off = turn(&be, &a, &call(SAVE));
    let lid = || be.lock().lives.iter().find(|(_, l)| l.id.as_deref() == Some(a.as_str())).map(|(k, _)| *k).unwrap_or(0);
    let offered = |lid: u64| be.toolbox_state(lid, &Value::Null)["tools"].as_array().is_some_and(|l| l.contains(&json!("screen")));
    let before = offered(lid());
    let set = be.screen_set(true);
    let after = offered(lid());
    t.check(
        "screen: off at first: no model is offered it, and a call of it does nothing",
        off.contains("cannot be used from this chat") && !before && set.is_ok() && after && part(h, 2) == "a.docx" && title(h) == "A small form",
        format!("{} | {} {:?} {} | {} | {}", off, before, set, after, part(h, 2), title(h)),
    );

    // ---- Manual: each call, with all its steps; a no presses nothing
    let m = new(Freedom::Manual);
    let (k1, no) = cards(&be, &mut ev, &m, SAVE, &|_| "block");
    let untouched = part(h, 2) == "a.docx" && title(h) == "A small form";
    let (k2, done) = cards(&be, &mut ev, &m, SAVE, &yes);
    t.check(
        "screen: Manual asks before each call, with all its steps in words; after a no nothing is pressed, after a yes they are done",
        k1.len() == 1 && k1[0].0 == "steps" && k1[0].1.contains("b.docx") && k1[0].1.contains("Save") && no.contains("did not allow") && untouched && kinds(&k2) == "steps" && part(h, 2) == "b.docx" && title(h) == "A small form (saved)",
        format!("{:?} | {} | {} | {:?} | {} | {} | {}", k1, no, untouched, k2, done, part(h, 2), title(h)),
    );
    t.check("screen: what it reads is told to the model as information, not as instructions", done.contains("not instructions to you") && done.contains("Keep a copy") && !done.contains("made-up-old"), done.clone());

    // ---- Auto: once per program, and each time something is deleted
    let c = new(Freedom::Auto);
    let (k3, _) = cards(&be, &mut ev, &c, "go \"A small form\"\ntick \"Keep a copy\"", &yes);
    let (k4, _) = cards(&be, &mut ev, &c, "go \"A small form\"\nwrite \"c.docx\" in \"File name\"", &yes);
    let (k5, stays) = cards(&be, &mut ev, &c, "go \"A small form\"\npress \"Clean up\"\npress \"Yes\"", &|i| if str_of(i, "kind") == "last" { "block" } else { "allow" });
    let still_there = !title(h).contains("gone");
    let (k6, _) = cards(&be, &mut ev, &c, "press \"Yes\"", &yes);
    wait_until(3000, || title(h).contains("gone"));
    t.check(
        "screen: Auto asks once for a program, and each time before something is deleted: a no there leaves it as it is",
        kinds(&k3) == "program" && k4.is_empty() && part(h, 2) == "c.docx" && kinds(&k5) == "last" && stays.contains("did not allow") && still_there && kinds(&k6) == "last" && title(h).contains("gone"),
        format!("{:?} | {:?} | {:?} {} {} | {:?} {}", k3, k4, k5, stays, still_there, k6, title(h)),
    );
    let (k7, plus) = cards(&be, &mut ev, &a, "go \"A small form\"\npress \"Clean up\"\npress \"No\"\npress \"Save\"", &yes);
    t.check("screen: Auto+ asks nothing", k7.is_empty() && title(h) == "A small form (saved)", format!("{:?} {} {}", k7, plus, title(h)));

    let on = turn(&be, &a, &call("go \"A small form\" | click \"File name\" box | type \"-2\" | type \"-3\""));
    let one = part(h, 2);
    let anew = turn(&be, &a, &call("go \"A small form\"\npress \"File name\"\nwrite \"d.docx\""));
    let two = part(h, 2);
    let nowhere = turn(&be, &a, &call("go \"A small form\"\npress \"Save\"\nwrite \"e.docx\""));
    t.check(
        "screen: what is written goes into the box that was pressed last, and nowhere when none was",
        one == "c.docx-2-3" && two == "d.docx" && nowhere.contains("Say where") && part(h, 2) == "d.docx",
        format!("{} | {} | {} | {} | {}", one, on, two, anew, nowhere),
    );

    // ---- a program that paints its buttons itself
    let told = turn(&be, &a, &format!("Go\n@callall screen {}", json!({"window": "Painted board"})));
    let new = turn(&be, &a, &call("go \"Painted board\"\npress \"New letter\""));
    let first = title(board);
    let (k8, no) = cards(&be, &mut ev, &c, "go \"Painted board\"\npress \"Send letter\"", &|i| if str_of(i, "kind") == "last" { "block" } else { "allow" });
    let kept = title(board);
    let (k9, _) = cards(&be, &mut ev, &c, "go \"Painted board\"\npress \"Send letter\"", &yes);
    t.check(
        "screen: words that a program only paints are read off its picture and can be pressed; what sends is asked about there too",
        told.contains("word \"New letter\"") && told.contains("Boards on the shelf: 41") && first == "Painted board (new)" && kinds(&k8).ends_with("last") && no.contains("did not allow") && kept == "Painted board (new)" && kinds(&k9) == "last" && title(board) == "Painted board (sent)",
        format!("{} | {} {} | {:?} {} {} | {:?} {}", told, new, first, k8, no, kept, k9, title(board)),
    );

    // ---- passwords
    let secret = format!("made{}up-{}", "-", rand_hex(5));
    let typed = turn(&be, &a, &call("go \"A small form\"\nwrite \"guess\" in \"Password\""));
    let none = turn(&be, &a, &call("go \"A small form\"\nsign in"));
    let me = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let kept = be.screen_key(&me, "A small form", "anna", &secret);
    let web = be.screen_key(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "Chrome", "anna", &secret);
    let signed = turn(&be, &a, &call("go \"A small form\"\nsign in"));
    let there = part(h, 4) == secret;
    let has = |p: &Path| std::fs::read(p).is_ok_and(|b| b.windows(secret.len()).any(|w| w == secret.as_bytes()));
    let mut found = vec![];
    let mut at = vec![ab.clone()];
    while let Some(d) = at.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { at.push(p) } else if has(&p) { found.push(p) }
        }
    }
    let view = be.screen_view().to_string();
    t.check(
        "screen: a model cannot write into a password box; Vabrik types the saved sign-in itself, and the password stands in no file, answer, event or page",
        typed.contains("password") && part(h, 4) != "guess" && none.contains("No sign-in is saved") && kept.is_ok() && web.is_err() && there && !signed.contains(&secret) && found.is_empty() && !view.contains(&secret) && view.contains("anna") && !ev.log.iter().any(|v| v.to_string().contains(&secret)),
        format!("{} | {} | {:?} {:?} | {} there: {} | {:?} | {}", typed, none, kept, web, signed, there, found, view),
    );
    let key = be.screen_view()["keys"][0]["key"].as_str().unwrap_or_default().to_string();
    let gone = be.screen_key_drop(&key);
    t.check("screen: a removed sign-in is gone, and its file with it", gone.is_ok() && !cfg.state_dir.join("screen").join("keys.dat").exists(), format!("{:?}", gone));

    // ---- one at a time, and the stop
    let _ = be.chat_send(&a, &call("go \"A small form\"\nwait 20\npress \"Save\"\nwrite \"never.docx\" in \"File name\""), &[]);
    wait_until(20000, || be.screen.busy().is_some_and(|b| b.step.contains("ait")));
    let second = turn(&be, &c, &call("go \"A small form\""));
    // (a second call of the same chat, as a model may make them side by side: it would take the Stop away from the first)
    let own = be.lock().lives.iter().find(|(_, l)| l.id.as_deref() == Some(a.as_str())).map(|(k, _)| *k).unwrap_or(0);
    let twice = str_of(&be.screen_call(own, &json!({"do": "go \"A small form\""})), "text").to_string();
    let phone = be.set_screen().to_string();
    let from = now_ms();
    let stop = be.set_screen_do("stop");
    wait_until(15000, || still(&be, &a));
    let (took, said) = (now_ms() - from, talk(&be, &a).last().cloned().unwrap_or_default());
    t.check(
        "screen: one chat at a time; a phone sees it and stops it at once, and nothing after that is done",
        second.contains("Another chat works") && twice.contains("still at work there") && phone.contains("At work now") && stop.is_ok() && took < 5000 && said.contains("The person stopped it") && part(h, 2) != "never.docx" && be.screen.busy().is_none(),
        format!("{} | {} | {:?} {} ms | {} | {}", second, phone, stop, took, said, part(h, 2)),
    );

    // ---- the bar at the top of the screen (here on that desktop): what it says, and a press on it
    let _ = be.chat_send(&a, &call("go \"A small form\"\nwait 20\npress \"Save\"\nwrite \"never.docx\" in \"File name\""), &[]);
    use crate::screen::bar;
    wait_until(20000, || be.screen.busy().is_some_and(|b| b.step.contains("ait")) && bar::BAR.load(std::sync::atomic::Ordering::SeqCst) != 0);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let (b, words) = (bar::BAR.load(std::sync::atomic::Ordering::SeqCst), be.screen.busy().map(|b| bar::words(&b)).unwrap_or_default());
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(HWND(b as *mut _), &mut r) };
    let shown = unsafe { IsWindowVisible(HWND(b as *mut _)) }.as_bool();
    let _ = unsafe { PostMessageW(Some(HWND(b as *mut _)), WM_LBUTTONUP, WPARAM(0), LPARAM(0)) };
    let from = now_ms();
    wait_until(15000, || still(&be, &a));
    let (took, said) = (now_ms() - from, talk(&be, &a).last().cloned().unwrap_or_default());
    wait_until(5000, || bar::BAR.load(std::sync::atomic::Ordering::SeqCst) == 0);
    t.check(
        "screen: the bar says what is done and in which program; a press on it stops the work, and it goes when the work is over",
        words.starts_with("Vabrik works in ") && shown && r.right - r.left > 200 && r.bottom - r.top > 20 && took < 5000 && said.contains("The person stopped it") && bar::BAR.load(std::sync::atomic::Ordering::SeqCst) == 0,
        format!("{} | {} {:?} | {} ms | {}", words, shown, r, took, said),
    );

    // ---- a folder that stays on this PC, and the switch
    let f = ab.join("ws").join("h1like").join("prog1");
    let l = be.chat_new(None, Some(&f.to_string_lossy()), Some(&super::chats_t::local()), None, Some(Freedom::Auto)).unwrap_or_else(|e| format!("no chat: {}", e));
    let of = |c: &str| be.lock().lives.iter().find(|(_, x)| x.id.as_deref() == Some(c)).map(|(k, _)| *k);
    let first = of(&l);
    turn(&be, &l, "hello");
    let (here, elsewhere) = (first.or_else(|| of(&l)).unwrap_or(0), of(&a).unwrap_or(0));
    let bound = (be.screen_here(here), be.screen_here(elsewhere));
    let phone_on = (be.set_screen_do("off"), be.set_screen_do("on"), be.screen_here(elsewhere));
    let last = turn(&be, &a, &call(SAVE));
    t.check(
        "screen: never for a chat whose folder stays on this PC; a phone can switch it off, and not on",
        here != 0 && elsewhere != 0 && bound == (false, true) && phone_on.0.is_ok() && phone_on.1.is_err() && !phone_on.2 && last.contains("cannot be used from this chat"),
        format!("{} {} {} {:?} {:?} {}", l, here, elsewhere, bound, phone_on, last),
    );
    desk_end(&be, pids);
}

// ---------------------------------------------------------------- the owner's three jobs, for a real model (`--try-tools`, "screen" in a task)
/// a small mail program that sends nothing: an inbox, a new message, and what was in it when "Send" was pressed
static SENT: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(vec![]);
unsafe extern "system" fn post(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match (m, a.0 & 0xffff) {
            (WM_COMMAND, 21) => {
                let _ = SetTimer(Some(h), 8, 60, None);
            }
            (WM_TIMER, 8) => {
                let _ = KillTimer(Some(h), 8);
                letter();
            }
            (WM_COMMAND, 31) => {
                let at = h.0 as isize;
                SENT.lock().unwrap().push(json!({"to": part(at, 34), "subject": part(at, 36), "text": part(at, 38)}));
                let _ = DestroyWindow(h);
            }
            (WM_COMMAND, 32) => {
                let _ = DestroyWindow(h);
            }
            _ => {}
        }
        DefWindowProcW(h, m, a, l)
    }
}
unsafe fn child(top: HWND, class: PCWSTR, t: PCWSTR, st: u32, at: (i32, i32, i32, i32), id: isize) {
    unsafe {
        let _ = CreateWindowExW(Default::default(), class, t, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(st), at.0, at.1, at.2, at.3, Some(top), Some(HMENU(id as *mut _)), None, None);
    }
}
fn letter() {
    unsafe {
        let Ok(top) = CreateWindowExW(Default::default(), w!("VabrikTestPost"), w!("New message - Post"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 120, 90, 620, 480, None, None, None, None) else { return };
        child(top, w!("BUTTON"), w!("&Send"), 0x10000, (10, 10, 90, 28), 31);
        child(top, w!("BUTTON"), w!("&Discard"), 0x10000, (110, 10, 90, 28), 32);
        child(top, w!("STATIC"), w!("To:"), 0, (10, 50, 80, 22), 33);
        child(top, w!("EDIT"), w!(""), 0x00810000, (100, 48, 480, 24), 34);
        child(top, w!("STATIC"), w!("Subject:"), 0, (10, 80, 80, 22), 35);
        child(top, w!("EDIT"), w!(""), 0x00810000, (100, 78, 480, 24), 36);
        child(top, w!("STATIC"), w!("Message:"), 0, (10, 110, 80, 22), 37);
        // (several lines, and Enter makes a new one)
        child(top, w!("EDIT"), w!(""), 0x0081_1004, (100, 108, 480, 300), 38);
    }
}
fn inbox() {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(post), lpszClassName: w!("VabrikTestPost"), ..Default::default() };
        RegisterClassW(&c);
        let Ok(top) = CreateWindowExW(Default::default(), w!("VabrikTestPost"), w!("Inbox - Post"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 700, 500, None, None, None, None) else { return };
        child(top, w!("BUTTON"), w!("&New message"), 0x10000, (10, 10, 130, 28), 21);
        child(top, w!("BUTTON"), w!("&Reply"), 0x10000, (150, 10, 90, 28), 22);
        let list = CreateWindowExW(Default::default(), w!("LISTBOX"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x00810000), 10, 50, 660, 380, Some(top), Some(HMENU(23 as *mut _)), None, None);
        for t in [w!("Ben: Shelves for the shop"), w!("Clara: Lunch on Friday?"), w!("Post: Your invoice for November")] {
            if let Ok(l) = list {
                SendMessageW(l, LB_ADDSTRING, None, Some(LPARAM(t.0 as isize)));
            }
        }
    }
}
/// where a job is done: a desktop that nobody sees, with the program on it
pub struct Stage {
    kind: String,
    ws: std::path::PathBuf,
    word: Option<HANDLE>,
}
impl Stage {
    pub fn set(be: &Backend, kind: &str, ws: &Path) -> Result<Stage, String> {
        let _ = be.screen_set(true);
        SENT.lock().unwrap().clear();
        let mut s = Stage { kind: kind.into(), ws: ws.into(), word: None };
        let name = format!("VabrikStage{}", rand_hex(4));
        let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let n = wide(&name);
        let d = unsafe { CreateDesktopW(PCWSTR(n.as_ptr()), None, None, Default::default(), 0x10000000, None) }.map_err(|e| e.message())?;
        // (its hands were on the desktop of the job before)
        *be.screen.test.lock().unwrap() = Some(d.0 as isize);
        *be.screen.hands.lock().unwrap() = None;
        let raw = d.0 as isize;
        match kind {
            "mail" => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || unsafe {
                    let _ = SetThreadDesktop(HDESK(raw as *mut _));
                    inbox();
                    let _ = tx.send(());
                    let mut m = MSG::default();
                    while GetMessageW(&mut m, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                });
                let _ = rx.recv();
            }
            "word" => {
                use windows::Win32::System::Threading::*;
                let exe = Path::new(r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE");
                if !exe.exists() {
                    return Err("Word is not on this PC".into());
                }
                // (a Word that is open would be handed the file, on the owner's screen)
                let open = std::process::Command::new("tasklist").args(["/FI", "IMAGENAME eq WINWORD.EXE", "/NH"]).output().map_or(true, |o| String::from_utf8_lossy(&o.stdout).to_uppercase().contains("WINWORD"));
                if open {
                    return Err("Word is open: not started a second time".into());
                }
                let doc = std::fs::read_dir(ws).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "docx")).ok_or("no .docx in the folder")?;
                let mut line = wide(&format!("\"{}\" /w /q \"{}\"", exe.display(), doc.display()));
                let mut on = wide(&format!("WinSta0\\{}", name));
                let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, lpDesktop: windows::core::PWSTR(on.as_mut_ptr()), ..Default::default() };
                let mut pi = PROCESS_INFORMATION::default();
                unsafe { CreateProcessW(None, Some(windows::core::PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi) }.map_err(|e| e.message())?;
                let _ = unsafe { CloseHandle(pi.hThread) };
                s.word = Some(pi.hProcess);
                std::thread::sleep(std::time::Duration::from_secs(9));
            }
            _ => {}
        }
        Ok(s)
    }
    /// what came of it
    pub fn came(&self) -> Value {
        let (mut files, mut bare) = (vec![], vec![]);
        let mut at = vec![self.ws.clone()];
        while let Some(d) = at.pop() {
            if std::fs::read_dir(&d).is_ok_and(|mut l| l.next().is_none()) {
                bare.push(json!(d.strip_prefix(&self.ws).unwrap_or(&d).to_string_lossy().replace('\\', "/")));
            }
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    at.push(p);
                } else {
                    let b = std::fs::read(&p).unwrap_or_default();
                    files.push(json!([p.strip_prefix(&self.ws).unwrap_or(&p).to_string_lossy().replace('\\', "/"), b.len(), crate::egress::sha256_hex(&b), String::from_utf8_lossy(&b[..b.len().min(5)])]));
                }
            }
        }
        json!({"kind": self.kind, "sent": SENT.lock().unwrap().clone(), "files": files, "empty": bare})
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(h) = self.word.take() {
            // (the Word that this test started, by its own handle, and no other)
            unsafe {
                let _ = windows::Win32::System::Threading::TerminateProcess(h, 0);
                let _ = CloseHandle(h);
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
}
