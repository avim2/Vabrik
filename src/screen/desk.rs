// The windows on the screen: which there are, whose they are, and which one a step means. Nothing is pressed here.
use super::shut::Win;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct Open {
    pub hwnd: isize,
    pub pid: u32,
    pub win: Win,
    pub rect: (i32, i32, i32, i32),
    /// it was made small, or lies on another desktop
    pub small: bool,
}
fn string(f: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut b = [0u16; 512];
    let n = f(&mut b).max(0) as usize;
    String::from_utf16_lossy(&b[..n.min(512)])
}
/// a window as it is now
pub fn of(hwnd: isize) -> Option<Open> {
    unsafe {
        let h = HWND(hwnd as *mut _);
        if !IsWindow(Some(h)).as_bool() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // (what Windows lets nobody look into runs as an administrator, or is Windows itself)
        let (mut exe, mut path, mut high) = (String::new(), String::new(), true);
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let (mut b, mut n) = ([0u16; 1024], 1024u32);
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
                path = String::from_utf16_lossy(&b[..n as usize]);
                exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
            }
            let mut t = HANDLE::default();
            if OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() {
                let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
                if GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok() {
                    high = e.TokenIsElevated != 0;
                }
                let _ = CloseHandle(t);
            }
            let _ = CloseHandle(p);
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let win = Win { exe, path, title: string(|b| GetWindowTextW(h, b)), class: string(|b| GetClassNameW(h, b)), own: pid == std::process::id(), high };
        Some(Open { hwnd, pid, win, rect: (r.left, r.top, r.right, r.bottom), small: IsIconic(h).as_bool() })
    }
}
/// every window a person could go to, the front one first
pub fn all() -> Vec<Open> {
    unsafe extern "system" fn one(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut Vec<isize>);
        let style = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if IsWindowVisible(h).as_bool() && !style.contains(WS_EX_TOOLWINDOW) && GetWindowTextLengthW(h) > 0 {
            out.push(h.0 as isize);
        }
        BOOL(1)
    }
    let mut l: Vec<isize> = vec![];
    unsafe {
        let _ = EnumWindows(Some(one), LPARAM(&mut l as *mut _ as isize));
    }
    l.into_iter().filter_map(of).filter(|w| w.win.class != "Progman" && w.small | (w.rect.2 - w.rect.0 > 60 && w.rect.3 - w.rect.1 > 30)).collect()
}
/// the one somebody means by a name: a word of its title, or its program
pub fn named<'a>(l: &'a [Open], name: &str) -> Result<&'a Open, String> {
    let low = name.trim().to_lowercase();
    let title = |w: &&Open| w.win.title.to_lowercase();
    let steps: [&dyn Fn(&&Open) -> bool; 3] = [&|w| title(w) == low, &|w| title(w).contains(&low), &|w| known(&w.win.exe).is_some_and(|k| k.eq_ignore_ascii_case(&low)) || w.win.exe.trim_end_matches(".exe") == low];
    for f in steps {
        let hit: Vec<&Open> = l.iter().filter(f).collect();
        match hit.len() {
            0 => continue,
            1 => return Ok(hit[0]),
            // (several of one program: the one that is in front of the others)
            _ if hit.iter().all(|w| w.pid == hit[0].pid) => return Ok(hit[0]),
            n => return Err(format!("{} windows fit \"{}\": {}. Say more of the title.", n, name, hit.iter().take(6).map(|w| format!("\"{}\"", w.win.title)).collect::<Vec<_>>().join(", "))),
        }
    }
    Err(format!("There is no window \"{}\". Open: {}", name, l.iter().filter(|w| super::shut::closed(&w.win, false).is_none()).take(12).map(|w| format!("\"{}\"", w.win.title)).collect::<Vec<_>>().join(", ")))
}
/// what people call a program
pub fn known(exe: &str) -> Option<&'static str> {
    Some(match exe.trim_end_matches(".exe") {
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "outlook" | "olk" => "Outlook",
        "onenote" => "OneNote",
        "explorer" => "File Explorer",
        "notepad" => "Notepad",
        "msedge" => "Edge",
        "chrome" => "Chrome",
        "firefox" => "Firefox",
        "mspaint" => "Paint",
        "thunderbird" => "Thunderbird",
        "soffice" | "soffice.bin" => "LibreOffice",
        "calculatorapp" => "Calculator",
        "systemsettings" => "Settings",
        "snippingtool" => "Snipping Tool",
        "acrobat" | "acrord32" => "Acrobat",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(title: &str, exe: &str, pid: u32) -> Open {
        Open { hwnd: pid as isize, pid, win: Win { exe: exe.into(), title: title.into(), ..Default::default() }, rect: (0, 0, 800, 600), small: false }
    }
    #[test]
    fn a_window_is_found_by_its_title_or_its_program() {
        let l = [w("Letter.docx - Word", "winword.exe", 1), w("Downloads", "explorer.exe", 2), w("Pictures", "explorer.exe", 2), w("Letter to Anna - Notepad", "notepad.exe", 3)];
        let n = |s: &str| named(&l, s).map(|w| w.hwnd);
        assert_eq!(n("Word"), Ok(1));
        assert_eq!(n("downloads"), Ok(2));
        assert_eq!(n("file explorer"), Ok(2));
        assert_eq!(n("notepad"), Ok(3));
        assert!(n("Letter").unwrap_err().contains("2 windows fit"));
        assert!(n("Excel").unwrap_err().contains("There is no window"));
    }
}
