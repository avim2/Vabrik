// Windows' side of outside.rs: which window is in front, and a notice of Windows' own. ../linux/outside.rs does the same there.
use super::{NAME, is_ours};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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

/// Vabrik is already open on these records: bring that window to the front
pub fn show_open_window() -> bool {
    // its title starts with what waits ("2 for you - Vabrik"), so it is found by how the title ends
    let h = open_window();
    if h.is_null() {
        return false;
    }
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h) != 0
    }
}

/// why no window opens, in a small one of Windows' own
pub fn tell(text: &str) {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe { MessageBoxW(std::ptr::null_mut(), w(text).as_ptr(), w(NAME).as_ptr(), MB_ICONINFORMATION | MB_SETFOREGROUND) };
}

// ---------------------------------------------------------------- Windows notices
thread_local! {
    /// the notice on screen: was it clicked, and is it over?
    static NOW: RefCell<(bool, bool)> = const { RefCell::new((false, true)) };
}
const WM_NOTICE: u32 = WM_APP + 7;
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NOTICE {
        match l as u32 & 0xffff {
            NIN_BALLOONUSERCLICK | WM_LBUTTONUP => NOW.with_borrow_mut(|n| {
                *n = (true, true);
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
/// one notice; true = it was clicked
pub fn show(title: &str, text: &str) -> bool {
    unsafe {
        let class: Vec<u16> = "VabrikNotice\0".encode_utf16().collect();
        let inst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&wc); // (a second time it only says that it exists)
        let h = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), inst, std::ptr::null());
        if h.is_null() {
            return false;
        }
        // the logo, as Windows wants it: blue first, bottom... top row first with its own alpha
        const S: usize = 32;
        let mut px = super::super::look::logo_rgba(0, S, true, false, super::super::look::logo::STILL);
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mask = [0u8; S * S / 8];
        let icon = CreateIcon(inst, S as i32, S as i32, 1, 32, mask.as_ptr(), px.as_ptr());
        let mut d = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_INFO, uCallbackMessage: WM_NOTICE, hIcon: icon, ..Default::default() };
        d.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
        let (mut tip, mut info, mut head) = ([0u16; 128], [0u16; 256], [0u16; 64]);
        put(&mut tip, NAME);
        put(&mut info, text);
        put(&mut head, title);
        (d.szTip, d.szInfo, d.szInfoTitle) = (tip, info, head);
        NOW.with_borrow_mut(|x| *x = (false, false));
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
    NOW.with_borrow(|x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_texts_end_inside_their_field() {
        let mut b = [7u16; 6];
        put(&mut b, "abcdefgh");
        assert_eq!(b, [97, 98, 99, 100, 101, 0]);
        put(&mut b, "abcd\u{1f600}");
        assert_eq!(b[4], 0);
    }
}
