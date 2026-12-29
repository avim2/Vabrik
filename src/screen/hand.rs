// What a step does to a thing in a window. First by the thing's own way (UI Automation patterns): the mouse stays where the person has
// it, and the window need not even be in front. Real keys and clicks only where a program offers nothing else, and only while
// that window is in front.
use super::see::{Eye, Thing};
use super::steps::{Chord, How};
use std::time::{Duration, Instant};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn pat<T: Interface>(t: &Thing, id: UIA_PATTERN_ID) -> Option<T> {
    unsafe { t.el.GetCurrentPatternAs::<T>(id).ok() }
}
fn no(what: &str, e: windows::core::Error) -> String {
    format!("{}: {}", what, e.message())
}

/// may real keys and clicks go out now? They go to whatever is in front, so that has to be the window a step means
pub struct Front<'a> {
    pub hwnd: isize,
    /// the person's own hands are at rest, or it waited until they were; an Err stops the step
    pub rest: &'a dyn Fn() -> Result<(), String>,
}
impl Front<'_> {
    fn there(&self) -> Result<(), String> {
        (self.rest)()?;
        unsafe {
            let h = HWND(self.hwnd as *mut _);
            let root = |h: HWND| GetAncestor(h, GA_ROOTOWNER);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            if root(GetForegroundWindow()) != root(h) {
                if !SetForegroundWindow(h).as_bool() {
                    // (Windows lets a program do that only when it had the last word on the keyboard: a key without a meaning)
                    let _ = send(&[key(0xE8, 0, false, false), key(0xE8, 0, true, false)]);
                    let _ = SetForegroundWindow(h);
                }
                let t = Instant::now();
                while root(GetForegroundWindow()) != root(h) {
                    if t.elapsed() > Duration::from_millis(1500) {
                        return Err("The window could not be brought to the front, so no key was pressed.".into());
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        }
        Ok(())
    }
}

pub fn grey(t: &Thing) -> String {
    format!("The {} \"{}\" cannot be used now: it is grey.", t.kind, t.name)
}
/// press it once, twice, or with the right button. Says how it was done, for the record
pub fn press(t: &Thing, how: How, f: &Front) -> Result<&'static str, String> {
    if !t.enabled {
        return Err(grey(t));
    }
    if t.spot {
        return click(t, how, f).map(|_| "mouse");
    }
    unsafe {
        match how {
            How::Right => {
                if let Ok(e) = t.el.cast::<IUIAutomationElement3>() {
                    if e.ShowContextMenu().is_ok() {
                        return Ok("its menu");
                    }
                }
                return click(t, how, f).map(|_| "mouse");
            }
            How::Double => {
                // (a file in a folder: its own way of being opened)
                if matches!(t.kind, "item" | "tree") {
                    if let Some(p) = pat::<IUIAutomationInvokePattern>(t, UIA_InvokePatternId) {
                        if p.Invoke().is_ok() {
                            return Ok("opened");
                        }
                    }
                }
                return click(t, how, f).map(|_| "mouse");
            }
            How::Once => {}
        }
        // an entry of a list is chosen, not opened
        if matches!(t.kind, "item" | "tree" | "tab" | "choice") {
            if let Some(p) = pat::<IUIAutomationSelectionItemPattern>(t, UIA_SelectionItemPatternId) {
                if p.Select().is_ok() {
                    return Ok("chosen");
                }
            }
        }
        if let Some(p) = pat::<IUIAutomationInvokePattern>(t, UIA_InvokePatternId) {
            // (a program that asks something while it is pressed may answer only later: that is no failure)
            return match p.Invoke() {
                Ok(()) => Ok("pressed"),
                Err(e) if e.code().0 as u32 == 0x8013_1505 || e.code().0 as u32 == 0x8004_0201 => Ok("pressed"),
                Err(_) => click(t, how, f).map(|_| "mouse"),
            };
        }
        if let Some(p) = pat::<IUIAutomationTogglePattern>(t, UIA_TogglePatternId) {
            if p.Toggle().is_ok() {
                return Ok("switched");
            }
        }
        if let Some(p) = pat::<IUIAutomationExpandCollapsePattern>(t, UIA_ExpandCollapsePatternId) {
            let open = p.CurrentExpandCollapseState().is_ok_and(|s| s == ExpandCollapseState_Expanded);
            if (if open { p.Collapse() } else { p.Expand() }).is_ok() {
                return Ok(if open { "closed" } else { "opened" });
            }
        }
        if let Some(p) = pat::<IUIAutomationLegacyIAccessiblePattern>(t, UIA_LegacyIAccessiblePatternId) {
            if p.CurrentDefaultAction().is_ok_and(|a| !a.is_empty()) && p.DoDefaultAction().is_ok() {
                return Ok("pressed");
            }
        }
        click(t, how, f).map(|_| "mouse")
    }
}
/// the cursor into a box. `bring`: its window comes to the front for it (keys follow); otherwise only if it is there already
pub fn into(t: &Thing, bring: bool, f: &Front) {
    let front = || unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == GetAncestor(HWND(f.hwnd as *mut _), GA_ROOTOWNER) };
    if if bring { f.there().is_ok() } else { front() } {
        unsafe {
            let _ = t.el.SetFocus();
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
/// what is ticked is said, not guessed: it looks first
pub fn tick(t: &Thing, on: bool) -> Result<(), String> {
    if t.spot {
        return Err("Of a word in a picture nobody knows whether it is ticked. Use press.".into());
    }
    if !t.enabled {
        return Err(grey(t));
    }
    unsafe {
        if let Some(p) = pat::<IUIAutomationTogglePattern>(t, UIA_TogglePatternId) {
            let want = if on { ToggleState_On } else { ToggleState_Off };
            // (three states: it may take two presses)
            for _ in 0..3 {
                if p.CurrentToggleState().map_err(|e| no("It could not be read", e))? == want {
                    return Ok(());
                }
                p.Toggle().map_err(|e| no("It could not be changed", e))?;
                std::thread::sleep(Duration::from_millis(60));
            }
            return if p.CurrentToggleState().is_ok_and(|s| s == want) { Ok(()) } else { Err("It did not change.".into()) };
        }
        if let (true, Some(p)) = (on, pat::<IUIAutomationSelectionItemPattern>(t, UIA_SelectionItemPatternId)) {
            return p.Select().map_err(|e| no("It could not be chosen", e));
        }
    }
    Err(format!("{} is nothing that can be ticked.", t.said()))
}
fn read_back(t: &Thing) -> Option<String> {
    unsafe {
        pat::<IUIAutomationValuePattern>(t, UIA_ValuePatternId).and_then(|p| p.CurrentValue().ok()).map(|b| b.to_string()).or_else(|| {
            let p = pat::<IUIAutomationTextPattern>(t, UIA_TextPatternId)?;
            p.DocumentRange().ok()?.GetText(200_000).ok().map(|b| b.to_string())
        })
    }
}
fn even(s: &str) -> String {
    s.replace("\r\n", "\n").replace(['\r', '\u{b}'], "\n").trim_end_matches('\n').to_string()
}
/// write into a box, and look whether it stands there
/// (`soft`: a new line must not send what stands there)
pub fn write(t: &Thing, text: &str, add: bool, soft: bool, f: &Front) -> Result<(), String> {
    if t.password {
        return Err("This is a box for a password. Passwords are written by Vabrik: use the step `sign in`.".into());
    }
    if !t.enabled {
        return Err(grey(t));
    }
    if t.spot {
        // (nothing is marked or deleted before: what else lies there is not known)
        click(t, How::Once, f)?;
        return write_keys(text, soft, f);
    }
    let was = read_back(t).unwrap_or_default();
    let want = if add { format!("{}{}", even(&was), text) } else { text.to_string() };
    unsafe {
        if let Some(p) = pat::<IUIAutomationValuePattern>(t, UIA_ValuePatternId).filter(|_| t.kind != "page") {
            if p.CurrentIsReadOnly().is_ok_and(|b| b.as_bool()) {
                return Err(format!("{} can only be read.", t.said()));
            }
            if p.SetValue(&BSTR::from(want.replace('\n', "\r\n"))).is_ok() && read_back(t).is_some_and(|r| even(&r) == even(&want)) {
                return Ok(());
            }
        }
        // by real keys: the cursor into it, all of it marked (or the end of it), and the text
        t.el.SetFocus().map_err(|e| no("The cursor could not be put there", e))?;
    }
    f.there()?;
    if add {
        keys(&[Chord { ctrl: true, shift: false, alt: false, key: "end".into() }], f)?;
    } else {
        keys(&[Chord { ctrl: true, shift: false, alt: false, key: "a".into() }], f)?;
    }
    write_keys(text, soft, f)?;
    std::thread::sleep(Duration::from_millis(150));
    match read_back(t) {
        Some(r) if even(&r).contains(&even(text)) => Ok(()),
        None => Ok(()),
        Some(r) => Err(format!("The text did not arrive as it was written. There is now: \"{}\"", r.chars().take(200).collect::<String>())),
    }
}
/// choose something in a list
pub fn pick(eye: &Eye, t: &Thing, what: &str) -> Result<(), String> {
    if t.spot {
        return Err("This is a word in a picture. Press it, and then what comes up.".into());
    }
    let from = Instant::now();
    let low = what.trim().to_lowercase();
    unsafe {
        // (many tell their entries while they are shut; the others are opened for it)
        let open = pat::<IUIAutomationExpandCollapsePattern>(t, UIA_ExpandCollapsePatternId);
        let mut l = eye.entries(&t.el)?;
        let mut opened = false;
        if l.is_empty() {
            if let Some(p) = &open {
                opened = p.Expand().is_ok();
            }
            while l.is_empty() && from.elapsed() < Duration::from_millis(1500) {
                std::thread::sleep(Duration::from_millis(60));
                l = eye.entries(&t.el)?;
            }
        }
        let hit = l.iter().find(|x| x.0.to_lowercase() == low).or_else(|| {
            let mut m = l.iter().filter(|x| x.0.to_lowercase().contains(&low));
            let one = m.next();
            if m.next().is_some() { None } else { one }
        });
        let r = match hit {
            Some((name, el)) => match el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                Ok(p) => p.Select().map(|_| name.clone()).map_err(|e| no("It could not be chosen", e)),
                Err(e) => Err(no("It could not be chosen", e)),
            },
            None => Err(format!("\"{}\" is not in the list. It has: {}", what, l.iter().take(40).map(|x| format!("\"{}\"", x.0)).collect::<Vec<_>>().join(", "))),
        };
        if let Some(p) = open.as_ref().filter(|_| opened) {
            let _ = p.Collapse();
        }
        let name = r?;
        // looked after: the list has to say so itself, where it says anything
        std::thread::sleep(Duration::from_millis(40));
        match eye.again(t).map(|t| t.value) {
            Some(v) if !v.is_empty() && v != name => Err(format!("The list still says \"{}\".", v)),
            _ => Ok(()),
        }
    }
}
/// a password goes in without a look at what stands there, and no error tells of it
pub fn write_secret(t: &Thing, pass: &str, f: &Front) -> Result<(), String> {
    unsafe {
        if let Some(p) = pat::<IUIAutomationValuePattern>(t, UIA_ValuePatternId) {
            if p.SetValue(&BSTR::from(pass)).is_ok() {
                return Ok(());
            }
        }
        t.el.SetFocus().map_err(|_| "The cursor could not be put into the box for the password.".to_string())?;
    }
    f.there()?;
    // (only while the cursor is there: a password must never land in another box)
    if !unsafe { t.el.CurrentHasKeyboardFocus() }.is_ok_and(|b| b.as_bool()) {
        return Err("The cursor is not in the box for the password, so it was not written.".into());
    }
    keys(&[Chord { ctrl: true, shift: false, alt: false, key: "a".into() }], f)?;
    write_keys(pass, true, f)
}
pub fn scroll(el: &IUIAutomationElement, down: bool, n: u32) -> Result<(), String> {
    unsafe {
        let p = el.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId).map_err(|_| "This cannot be scrolled.")?;
        for _ in 0..n {
            p.Scroll(ScrollAmount_NoAmount, if down { ScrollAmount_LargeIncrement } else { ScrollAmount_LargeDecrement }).map_err(|e| no("It did not scroll", e))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- real keys and clicks
/// the mark on everything Vabrik presses itself, so that its own keys are not taken for the person's
pub const MARK: usize = 0x5641_4252;
fn send(l: &[INPUT]) -> Result<(), String> {
    super::work::mark();
    let n = unsafe { SendInput(l, std::mem::size_of::<INPUT>() as i32) };
    super::work::mark();
    if n as usize == l.len() { Ok(()) } else { Err("Windows did not take the keys. The program may run as an administrator.".into()) }
}
fn key(vk: u16, unicode: u16, up: bool, wide: bool) -> INPUT {
    let mut fl = KEYBD_EVENT_FLAGS(0);
    if up {
        fl |= KEYEVENTF_KEYUP;
    }
    if unicode != 0 {
        fl |= KEYEVENTF_UNICODE;
    }
    if wide {
        fl |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: unicode, dwFlags: fl, time: 0, dwExtraInfo: MARK } } }
}
/// the key's number, and whether it is one of the keys beside the letters
pub fn code(k: &str) -> Option<(u16, bool)> {
    let c = k.chars().next()?;
    if k.len() == 1 && c.is_ascii_alphanumeric() {
        return Some((c.to_ascii_uppercase() as u16, false));
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some((VK_F1.0 + n - 1, false));
    }
    let (v, wide) = match k {
        "enter" => (VK_RETURN, false),
        "tab" => (VK_TAB, false),
        "esc" => (VK_ESCAPE, false),
        "space" => (VK_SPACE, false),
        "backspace" => (VK_BACK, false),
        "delete" => (VK_DELETE, true),
        "insert" => (VK_INSERT, true),
        "home" => (VK_HOME, true),
        "end" => (VK_END, true),
        "pageup" => (VK_PRIOR, true),
        "pagedown" => (VK_NEXT, true),
        "up" => (VK_UP, true),
        "down" => (VK_DOWN, true),
        "left" => (VK_LEFT, true),
        "right" => (VK_RIGHT, true),
        "menu" => (VK_APPS, true),
        "plus" | "equals" => (VK_OEM_PLUS, false),
        "minus" => (VK_OEM_MINUS, false),
        "comma" => (VK_OEM_COMMA, false),
        "period" => (VK_OEM_PERIOD, false),
        "slash" => (VK_OEM_2, false),
        "semicolon" => (VK_OEM_1, false),
        "quote" => (VK_OEM_7, false),
        "backtick" => (VK_OEM_3, false),
        "backslash" => (VK_OEM_5, false),
        "bracketleft" => (VK_OEM_4, false),
        "bracketright" => (VK_OEM_6, false),
        _ => return None,
    };
    Some((v.0, wide))
}
pub fn keys(l: &[Chord], f: &Front) -> Result<(), String> {
    for c in l {
        f.there()?;
        let (vk, wide) = code(&c.key).ok_or_else(|| format!("There is no key `{}`.", c.key))?;
        let hold: Vec<u16> = [(c.ctrl, VK_CONTROL), (c.shift, VK_SHIFT), (c.alt, VK_MENU)].iter().filter(|x| x.0).map(|x| x.1 .0).collect();
        let mut out: Vec<INPUT> = hold.iter().map(|h| key(*h, 0, false, false)).collect();
        out.extend([key(vk, 0, false, wide), key(vk, 0, true, wide)]);
        out.extend(hold.iter().rev().map(|h| key(*h, 0, true, false)));
        send(&out)?;
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}
/// a text where the cursor is, whatever the keyboard's language
pub fn write_keys(text: &str, soft: bool, f: &Front) -> Result<(), String> {
    let text = text.replace("\r\n", "\n");
    let mut part: Vec<INPUT> = vec![];
    for (i, u) in text.encode_utf16().enumerate() {
        match u {
            10 if soft => part.extend([key(VK_SHIFT.0, 0, false, false), key(VK_RETURN.0, 0, false, false), key(VK_RETURN.0, 0, true, false), key(VK_SHIFT.0, 0, true, false)]),
            10 => part.extend([key(VK_RETURN.0, 0, false, false), key(VK_RETURN.0, 0, true, false)]),
            9 => part.extend([key(VK_TAB.0, 0, false, false), key(VK_TAB.0, 0, true, false)]),
            u => part.extend([key(0, u, false, false), key(0, u, true, false)]),
        }
        // in short pieces: somebody who takes the keyboard or changes the window stops it soon
        if i % 40 == 39 {
            f.there()?;
            send(&std::mem::take(&mut part))?;
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    if !part.is_empty() {
        f.there()?;
        send(&part)?;
    }
    Ok(())
}
/// a desktop that is not on the screen has no mouse: the window is told of the press itself (tests, and never the person's own screen)
unsafe fn post(p: POINT, how: How, f: &Front) -> Result<(), String> {
    let h = WindowFromPoint(p);
    if GetAncestor(h, GA_ROOTOWNER) != GetAncestor(HWND(f.hwnd as *mut _), GA_ROOTOWNER) {
        return Err("Something else lies over it, so it was not pressed.".into());
    }
    let mut q = p;
    let _ = ScreenToClient(h, &mut q);
    let l = LPARAM(((q.y as u16 as u32) << 16 | q.x as u16 as u32) as isize);
    let one: &[u32] = match how { How::Once => &[WM_LBUTTONDOWN, WM_LBUTTONUP], How::Double => &[WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP], How::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP] };
    one.iter().try_for_each(|m| PostMessageW(Some(h), *m, WPARAM(0), l)).map_err(|e| no("It could not be pressed", e))
}
fn on_screen() -> bool {
    unsafe {
        let mut on = 0u32;
        let Ok(d) = GetThreadDesktop(GetCurrentThreadId()) else { return true };
        GetUserObjectInformationW(HANDLE(d.0), UOI_IO, Some(&mut on as *mut u32 as *mut _), 4, None).is_err() || on != 0
    }
}
fn click(t: &Thing, how: How, f: &Front) -> Result<(), String> {
    if !on_screen() {
        (f.rest)()?;
        return unsafe { post(POINT { x: (t.rect.left + t.rect.right) / 2, y: (t.rect.top + t.rect.bottom) / 2 }, how, f) };
    }
    f.there()?;
    unsafe {
        let mut p = POINT::default();
        if t.spot || !t.el.GetClickablePoint(&mut p).is_ok_and(|b| b.as_bool()) {
            p = POINT { x: (t.rect.left + t.rect.right) / 2, y: (t.rect.top + t.rect.bottom) / 2 };
        }
        // what lies there has to belong to that window: nothing else is ever pressed
        let away = super::bar::aside(WindowFromPoint(p));
        let there = GetAncestor(WindowFromPoint(p), GA_ROOTOWNER);
        if there != GetAncestor(HWND(f.hwnd as *mut _), GA_ROOTOWNER) {
            super::bar::back();
            return Err("Something else lies over it, so it was not pressed.".into());
        }
        let mut was = POINT::default();
        let _ = GetCursorPos(&mut was);
        SetCursorPos(p.x, p.y).map_err(|e| no("The mouse could not be moved", e))?;
        let (down, up) = if how == How::Right { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
        let m = |fl| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: fl, dwExtraInfo: MARK, ..Default::default() } } };
        let one = [m(down), m(up)];
        let r = send(&one).and_then(|_| if how == How::Double { send(&one) } else { Ok(()) });
        std::thread::sleep(Duration::from_millis(60));
        super::work::mark();
        let _ = SetCursorPos(was.x, was.y);
        super::work::mark();
        if away {
            super::bar::back();
        }
        r
    }
}
