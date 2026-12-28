// What the owner sees of Vabrik while another window is in front: how much waits, in the window's title (the taskbar shows
// it); a flashing taskbar button; and a Windows notice that says who asks or what is finished, and opens it when clicked.
use super::uitest::probe;
use super::App;
use crate::store::write_json;
use crate::util::{read_json, str_of};
use eframe::egui;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const NAME: &str = "Vabrik";
/// the window's title: what waits comes first, because a taskbar cuts titles off at the end
pub fn title(waiting: usize, new: usize, working: usize) -> String {
    let mut v = vec![];
    if waiting > 0 {
        v.push(format!("{} for you", waiting));
    }
    if new > 0 {
        v.push(format!("{} new", new));
    }
    if working > 0 {
        v.push(format!("{} at work", working));
    }
    if v.is_empty() { NAME.into() } else { format!("{} - {}", v.join(", "), NAME) }
}
fn is_ours(title: &str) -> bool {
    title == NAME || title.strip_suffix(NAME).is_some_and(|t| t.ends_with(" - ") && t.starts_with(|c: char| c.is_ascii_digit()))
}
/// this program's own window when it is in front (null: another program's is)
pub fn front_window() -> HWND {
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == std::process::id() { h } else { std::ptr::null_mut() }
    }
}
/// the program whose window fills the whole screen in front of ours, for the window test: covered, this window is hardly drawn
pub fn covered_by() -> Option<String> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let h = GetForegroundWindow();
        let (mut pid, mut r, mut m): (u32, windows_sys::Win32::Foundation::RECT, MONITORINFO) = (0, std::mem::zeroed(), std::mem::zeroed());
        GetWindowThreadProcessId(h, &mut pid);
        m.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let known = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r) != 0 && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) != 0;
        let s = m.rcMonitor;
        if h.is_null() || pid == std::process::id() || !known || r.left > s.left || r.top > s.top || r.right < s.right || r.bottom < s.bottom {
            return None;
        }
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let ok = !p.is_null() && QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0;
        if !p.is_null() {
            windows_sys::Win32::Foundation::CloseHandle(p);
        }
        // (the desktop itself fills the screen too, and covers nothing)
        let name = if ok { String::from_utf16_lossy(&b[..n as usize]).rsplit('\\').next().unwrap_or("").to_string() } else { "another program".into() };
        (!name.eq_ignore_ascii_case("explorer.exe")).then_some(name)
    }
}
/// the window of a Vabrik that is already running (null: none)
pub fn open_window() -> HWND {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> i32 {
        unsafe {
            let (mut t, mut c) = ([0u16; 200], [0u16; 64]);
            let n = GetWindowTextW(h, t.as_mut_ptr(), t.len() as i32).max(0) as usize;
            let k = GetClassNameW(h, c.as_mut_ptr(), c.len() as i32).max(0) as usize;
            // (the class name of the window library's windows: a folder or a page called Vabrik is not it)
            if String::from_utf16_lossy(&c[..k]) == "Window Class" && is_ours(&String::from_utf16_lossy(&t[..n])) {
                *(out as *mut HWND) = h;
                return 0;
            }
        }
        1
    }
    let mut h: HWND = std::ptr::null_mut();
    unsafe { EnumWindows(Some(each), &mut h as *mut HWND as LPARAM) };
    h
}

// ---------------------------------------------------------------- Windows notices
struct Notice {
    title: String,
    text: String,
    page: String,
}
/// the page of a notice that was clicked, for the window's next frame
static CLICKED: Mutex<Option<String>> = Mutex::new(None);
type Wake = Box<dyn Fn() + Send>;
thread_local! {
    /// the notice on screen: its page, and whether it is over
    static NOW: RefCell<(String, bool)> = const { RefCell::new((String::new(), true)) };
    static WAKE: RefCell<Option<Wake>> = const { RefCell::new(None) };
}
const WM_NOTICE: u32 = WM_APP + 7;
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NOTICE {
        match l as u32 & 0xffff {
            NIN_BALLOONUSERCLICK | WM_LBUTTONUP => NOW.with_borrow_mut(|n| {
                *CLICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(n.0.clone());
                n.1 = true;
                WAKE.with_borrow(|w| {
                    if let Some(w) = w {
                        w();
                    }
                });
            }),
            NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE => NOW.with_borrow_mut(|n| n.1 = true),
            _ => {}
        }
        return 0;
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}
fn put(to: &mut [u16], s: &str) {
    let mut n = 0;
    for c in s.chars() {
        let mut b = [0u16; 2];
        let e = c.encode_utf16(&mut b);
        if n + e.len() >= to.len() {
            break;
        }
        to[n..n + e.len()].copy_from_slice(e);
        n += e.len();
    }
    to[n] = 0;
}
/// one thread shows the notices one after another; what piles up meanwhile becomes one notice
fn sender(ctx: &egui::Context) -> &'static Sender<Notice> {
    static TX: OnceLock<Sender<Notice>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Notice>();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("notices".into()).spawn(move || {
            WAKE.with_borrow_mut(|w| *w = Some(Box::new(move || ctx.request_repaint())));
            while let Ok(first) = rx.recv() {
                let mut n = first;
                let more: Vec<Notice> = rx.try_iter().collect();
                if !more.is_empty() {
                    let k = more.len();
                    n = Notice { title: format!("{} things in Vabrik", k + 1), text: std::iter::once(&n).chain(&more).map(|x| format!("{}: {}", x.title, x.text)).collect::<Vec<_>>().join("\n"), page: String::new() };
                }
                show(&n);
            }
        });
        tx
    })
}
fn show(n: &Notice) {
    unsafe {
        let class: Vec<u16> = "VabrikNotice\0".encode_utf16().collect();
        let inst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&wc); // (a second time it only says that it exists)
        let h = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), inst, std::ptr::null());
        if h.is_null() {
            return;
        }
        // the logo, as Windows wants it: blue first, bottom... top row first with its own alpha
        const S: usize = 32;
        let mut px = super::look::logo_rgba(0, S, true, false, super::look::logo::STILL);
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mask = [0u8; S * S / 8];
        let icon = CreateIcon(inst, S as i32, S as i32, 1, 32, mask.as_ptr(), px.as_ptr());
        let mut d = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_INFO, uCallbackMessage: WM_NOTICE, hIcon: icon, ..Default::default() };
        d.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
        let (mut tip, mut info, mut head) = ([0u16; 128], [0u16; 256], [0u16; 64]);
        put(&mut tip, NAME);
        put(&mut info, &n.text);
        put(&mut head, &n.title);
        (d.szTip, d.szInfo, d.szInfoTitle) = (tip, info, head);
        NOW.with_borrow_mut(|x| *x = (n.page.clone(), false));
        if Shell_NotifyIconW(NIM_ADD, &d) != 0 {
            let until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < until && !NOW.with_borrow(|x| x.1) {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Shell_NotifyIconW(NIM_DELETE, &d);
        }
        DestroyIcon(icon);
        DestroyWindow(h);
    }
}

fn file(app: &App) -> std::path::PathBuf {
    app.be.cfg.state_dir.join("notices.json")
}

impl App {
    fn notices_on(&self) -> bool {
        read_json(&file(self)).map(|v| v["windows"] != json!(false)).unwrap_or(true)
    }
    /// the owner's switch for the Windows notices, at the foot of the For you page
    pub(super) fn notices_box(&mut self, ui: &mut egui::Ui) {
        let mut on = self.notices_on();
        let r = super::theme::tick(ui, true, &mut on, "Tell me in Windows while another window is in front");
        probe("notices", &r);
        if r.on_hover_text("When something waits for you, a reply is finished or a turn failed").changed() {
            let _ = write_json(&file(self), &json!({"windows": on}));
        }
    }
    /// a chat's turn is over
    pub(super) fn turn_over(&mut self, ev: &Value) {
        let sid = str_of(ev, "sid").to_string();
        self.attention = true;
        let row = self.sessions.iter().find(|r| r["id"] == json!(sid));
        let title = row.map(|r| str_of(r, "title").to_string()).filter(|t| !t.is_empty()).unwrap_or("A chat".into());
        let who = match row.and_then(|r| r["projectName"].as_str()) {
            Some(p) => format!("{} in {}", title, p),
            None => title,
        };
        let text = match str_of(ev, "kind") {
            "question" => "asks you something",
            "failed" => "failed",
            _ => "is finished",
        };
        self.notices.push((who, text.into(), sid));
    }
    /// each frame: marks go when their chat is read, the title counts, a notice goes out, a click on one opens its page
    pub(super) fn outside_tick(&mut self, ctx: &egui::Context) {
        let test = self.ut.is_some() || self.lt.is_some() || self.shot.is_some();
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true) || self.ut.is_some();
        // read = its page is open, the window is in front, and the owner is at the PC (the pointer or a key since it came)
        let open = !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open;
        if focused && open && (test || ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving())) {
            if let Some(id) = self.cur.clone().filter(|c| self.sessions.iter().any(|r| r["id"] == json!(c) && r["unread"].is_object() && r["unread"]["seen"] != json!(true))) {
                // (told once; the list that comes back has the mark gone)
                if let Some(r) = self.sessions.iter_mut().find(|r| r["id"] == json!(id)) {
                    if r["unread"]["kind"] == json!("question") { r["unread"]["seen"] = json!(true) } else { r["unread"] = Value::Null }
                }
                self.op(super::Op::Nothing, move |be| {
                    be.session_seen(&id);
                    Ok(json!({}))
                });
            }
        }
        let new = self.unread_rows().iter().filter(|r| r["unread"]["kind"] != json!("question")).count();
        let t = title(self.waiting_count(), new, self.at_work().iter().filter(|a| a.state == "working").count());
        if t != self.win_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.win_title = t;
        }
        let out = std::mem::take(&mut self.notices);
        if !out.is_empty() && !focused && !test && self.notices_on() {
            for (title, text, page) in out {
                let _ = sender(ctx).send(Notice { title, text, page });
            }
        }
        let hit = CLICKED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(page) = hit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if page.is_empty() {
                self.desk.inbox = true;
            } else {
                self.select(&page);
            }
        }
    }
}

/// `--notice-test`: one real notice, so that it can be looked at
pub fn notice_test() {
    show(&Notice { title: "The builder in Example".into(), text: "asks: edit src\\main.rs".into(), page: String::new() });
    println!("clicked: {}", CLICKED.lock().unwrap_or_else(|e| e.into_inner()).is_some());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_title_says_what_waits_and_the_window_is_still_found() {
        assert_eq!((title(0, 0, 0).as_str(), title(2, 1, 3).as_str(), title(0, 0, 1).as_str()), ("Vabrik", "2 for you, 1 new, 3 at work - Vabrik", "1 at work - Vabrik"));
        assert!(is_ours(&title(0, 0, 0)) && is_ours(&title(2, 0, 1)) && is_ours(&title(0, 4, 0)));
        assert!(!is_ours("Notes about Vabrik") && !is_ours("readme - Vabrik") && !is_ours("Vabrik 2"));
    }
    #[test]
    fn long_texts_end_inside_their_field() {
        let mut b = [7u16; 6];
        put(&mut b, "abcdefgh");
        assert_eq!(b, [97, 98, 99, 100, 101, 0]);
        put(&mut b, "abcd\u{1f600}");
        assert_eq!(b[4], 0);
    }
}
