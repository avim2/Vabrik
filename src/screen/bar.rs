// The bar at the top of the screen while the assistant works: in which program, at which step, and how to stop it. Esc twice, or a press
// on the bar, stops it. It never takes the keyboard, and it lies over everything but the assistant's own clicks.
use crate::core::Shared;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::StationsAndDesktops::{SetThreadDesktop, HDESK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

/// what stands on it: the step, and how it ends
static SAYS: Mutex<(String, bool)> = Mutex::new((String::new(), false));
static PRESSED: AtomicBool = AtomicBool::new(false);
static UP: AtomicBool = AtomicBool::new(false);
pub static BAR: AtomicIsize = AtomicIsize::new(0);
const END: &str = "Esc twice stops it";

pub fn words(b: &super::Busy) -> String {
    if b.waits {
        return "Vabrik waits until you are done".into();
    }
    match (b.program.as_str(), b.step.as_str()) {
        ("", _) => "Vabrik uses this PC".into(),
        (p, "") => format!("Vabrik works in {}", p),
        (p, s) => {
            let mut c = s.chars();
            format!("Vabrik works in {}: {}", p, c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default())
        }
    }
}
fn scale() -> f32 {
    unsafe {
        let d = GetDC(None);
        let s = GetDeviceCaps(Some(d), LOGPIXELSY) as f32 / 96.0;
        ReleaseDC(None, d);
        s.clamp(1.0, 4.0)
    }
}
fn font(px: f32, weight: i32) -> HFONT {
    unsafe { CreateFontW(-(px as i32), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI")) }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let d = BeginPaint(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let (text, waits) = SAYS.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let s = scale();
            let ground = CreateSolidBrush(COLORREF(0x0024_1d1a));
            FillRect(d, &r, ground);
            let _ = DeleteObject(ground.into());
            // (blue-green while it works, amber while it waits)
            let dot = CreateSolidBrush(COLORREF(if waits { 0x0045_b4f0 } else { 0x0092_c98a }));
            let old = SelectObject(d, dot.into());
            let pen = SelectObject(d, GetStockObject(NULL_PEN));
            let (x, y, o) = ((14.0 * s) as i32, r.bottom / 2, (4.0 * s) as i32);
            let _ = Ellipse(d, x, y - o, x + 2 * o, y + o);
            SelectObject(d, pen);
            SelectObject(d, old);
            let _ = DeleteObject(dot.into());
            SetBkMode(d, TRANSPARENT);
            // (Windows' own call that ends a long text in dots faults here now and then: the text is cut to its place before)
            let put = |t: &str, f: HFONT, c: u32, left: i32, most: i32| {
                let was = SelectObject(d, f.into());
                SetTextColor(d, COLORREF(c));
                let size = |t: &[u16]| {
                    let mut z = SIZE::default();
                    let _ = GetTextExtentPoint32W(d, t, &mut z);
                    z
                };
                let mut l: Vec<char> = t.chars().collect();
                let mut now = wide(t);
                while size(&now).cx > most && l.pop().is_some() {
                    now = wide(&format!("{}\u{2026}", l.iter().collect::<String>().trim_end()));
                }
                let _ = TextOutW(d, left, (r.bottom - size(&now).cy) / 2, &now);
                SelectObject(d, was);
                let _ = DeleteObject(f.into());
            };
            let end = wide_of(END, font(12.5 * s, 400));
            let left = x + 2 * o + (9.0 * s) as i32;
            put(&text, font(13.5 * s, 600), 0x00ec_f1ee, left, r.right - end - (30.0 * s) as i32 - left);
            put(END, font(12.5 * s, 400), 0x00a0_aaa4, r.right - end - (16.0 * s) as i32, end + 4);
            let _ = EndPaint(h, &p);
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            PRESSED.store(true, Ordering::SeqCst);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let _ = SetCursor(LoadCursorW(None, IDC_HAND).ok());
            LRESULT(1)
        }
        _ => DefWindowProcW(h, m, a, l),
    }
}
/// how wide a text is; the font goes with it
fn wide_of(t: &str, f: HFONT) -> i32 {
    unsafe {
        let d = GetDC(None);
        let was = SelectObject(d, f.into());
        let mut z = SIZE::default();
        let _ = GetTextExtentPoint32W(d, &wide(t), &mut z);
        SelectObject(d, was);
        ReleaseDC(None, d);
        let _ = DeleteObject(f.into());
        z.cx
    }
}
/// where it stands: at the top, in the middle of the first screen
fn place(h: HWND, text: &str) {
    unsafe {
        let s = scale();
        let w = (wide_of(text, font(13.5 * s, 600)) + wide_of(END, font(12.5 * s, 400)) + (78.0 * s) as i32).min(GetSystemMetrics(SM_CXSCREEN) - 40);
        let t = (36.0 * s) as i32;
        let r = CreateRoundRectRgn(0, 0, w + 1, t + 1, t, t);
        SetWindowRgn(h, Some(r), true);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), (GetSystemMetrics(SM_CXSCREEN) - w) / 2, (10.0 * s) as i32, w, t, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(h), None, false);
    }
}
/// it comes up with the work and goes a moment after it
pub fn show(be: Arc<Shared>) {
    if UP.swap(true, Ordering::SeqCst) {
        return;
    }
    let r = std::thread::Builder::new().name("screen bar".into()).spawn(move || unsafe {
        if let Some(d) = *be.screen.test.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = SetThreadDesktop(HDESK(d as *mut _));
        }
        let class = w!("VabrikBar");
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() };
        RegisterClassW(&c);
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, class, PCWSTR::null(), WS_POPUP, 0, 0, 10, 10, None, None, None, None);
        if let Ok(h) = h {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 244, LWA_ALPHA);
            BAR.store(h.0 as isize, Ordering::SeqCst);
        }
        let (mut last, mut was, mut down, mut first) = (Instant::now(), None, false, None::<Instant>);
        PRESSED.store(false, Ordering::SeqCst);
        while last.elapsed() < Duration::from_millis(1200) {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if let Some(b) = be.screen.busy() {
                last = Instant::now();
                let now = (words(&b), b.waits);
                if let (Ok(h), true) = (&h, was.as_ref() != Some(&now)) {
                    *SAYS.lock().unwrap_or_else(|e| e.into_inner()) = now.clone();
                    place(*h, &now.0);
                    was = Some(now);
                }
                // Esc twice within a second; an Esc that the assistant itself presses is not the person's
                let is = GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000 != 0;
                if is && !down && !super::work::just_pressed() {
                    if first.is_some_and(|t| t.elapsed() < Duration::from_millis(1000)) {
                        be.screen_stop();
                        first = None;
                    } else {
                        first = Some(Instant::now());
                    }
                }
                down = is;
                if PRESSED.swap(false, Ordering::SeqCst) {
                    be.screen_stop();
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        BAR.store(0, Ordering::SeqCst);
        if let Ok(h) = h {
            let _ = DestroyWindow(h);
        }
        UP.store(false, Ordering::SeqCst);
    });
    if r.is_err() {
        UP.store(false, Ordering::SeqCst);
    }
}
/// out of the way of a click of the assistant's own that has to go through where it stands
pub fn aside(under: HWND) -> bool {
    let b = BAR.load(Ordering::SeqCst);
    let is = b != 0 && b == under.0 as isize;
    if is {
        unsafe {
            let _ = ShowWindowAsync(under, SW_HIDE);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    is
}
pub fn back() {
    let b = BAR.load(Ordering::SeqCst);
    if b != 0 {
        unsafe {
            let _ = ShowWindowAsync(HWND(b as *mut _), SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_says_what_happens() {
        let b = |p: &str, s: &str, waits| words(&super::super::Busy { program: p.into(), step: s.into(), waits, ..Default::default() });
        assert_eq!(b("", "", false), "Vabrik uses this PC");
        assert_eq!(b("Word", "Press \"Save\"", false), "Vabrik works in Word: press \"Save\"");
        assert_eq!(b("Word", "writing", true), "Vabrik waits until you are done");
    }
}
