// What stands in a window, as names and numbers: read from Windows' own accessibility interface (UI Automation), the one screen readers
// use. Nothing is pressed here. A password box is named and never read.
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

/// one thing in a window
#[derive(Clone)]
pub struct Thing {
    /// what a step calls it by; 0: words that only stand there
    pub n: u32,
    pub kind: &'static str,
    pub name: String,
    /// what is written or chosen in it
    pub value: String,
    pub on: Option<bool>,
    pub open: Option<bool>,
    pub chosen: bool,
    pub enabled: bool,
    pub password: bool,
    pub focus: bool,
    pub rect: RECT,
    /// a hint of the program ("Ctrl+S")
    pub keys: String,
    pub el: IUIAutomationElement,
    /// read off the window's picture: it can be pressed where it stands, and nothing more is known of it
    pub spot: bool,
}
pub struct Look {
    pub hwnd: isize,
    pub title: String,
    pub things: Vec<Thing>,
    /// there was more than is told
    pub more: usize,
}
/// so much is taken over from a window at most: a long table does not fill a model's memory
const MOST: usize = 260;
const LONG: usize = 160;

pub struct Eye {
    pub auto: IUIAutomation,
    ask: IUIAutomationCacheRequest,
    seen: IUIAutomationCondition,
}
fn e<T>(r: windows::core::Result<T>, what: &str) -> Result<T, String> {
    r.map_err(|x| format!("{}: {}", what, x.message()))
}
impl Eye {
    /// on a thread of its own that has called CoInitializeEx
    pub fn new() -> Result<Eye, String> {
        unsafe {
            let auto: IUIAutomation = e(CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER), "Windows gives no view of its windows")?;
            // (a program that hangs must not hang the assistant)
            if let Ok(a) = auto.cast::<IUIAutomation2>() {
                let _ = (a.SetConnectionTimeout(3000), a.SetTransactionTimeout(6000));
                // (a press must not take the keyboard away from the person, and it would wait two seconds for that)
                let _ = a.SetAutoSetFocus(false);
            }
            let ask = e(auto.CreateCacheRequest(), "UI Automation")?;
            for p in [
                UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_IsEnabledPropertyId, UIA_IsPasswordPropertyId, UIA_BoundingRectanglePropertyId, UIA_HasKeyboardFocusPropertyId, UIA_IsKeyboardFocusablePropertyId, UIA_ValueValuePropertyId, UIA_ValueIsReadOnlyPropertyId,
                UIA_ToggleToggleStatePropertyId, UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_SelectionItemIsSelectedPropertyId, UIA_IsInvokePatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId, UIA_IsValuePatternAvailablePropertyId,
                UIA_IsSelectionItemPatternAvailablePropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_AcceleratorKeyPropertyId, UIA_HelpTextPropertyId, UIA_RangeValueValuePropertyId,
            ] {
                e(ask.AddProperty(p), "UI Automation")?;
            }
            // what is scrolled out of sight or lies on another tab is left out
            let yes = VARIANT::from(true);
            let no = VARIANT::from(false);
            let seen = e(auto.CreateAndCondition(&e(auto.CreatePropertyCondition(UIA_IsControlElementPropertyId, &yes), "UI Automation")?, &e(auto.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &no), "UI Automation")?), "UI Automation")?;
            Ok(Eye { auto, ask, seen })
        }
    }
    pub fn look(&self, hwnd: isize) -> Result<Look, String> {
        unsafe {
            let root = e(self.auto.ElementFromHandle(HWND(hwnd as *mut _)), "The window cannot be read")?;
            let title = root.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            let all = e(root.FindAllBuildCache(TreeScope_Descendants, &self.seen, &self.ask), "The window cannot be read")?;
            let mut out: Vec<Thing> = vec![];
            let (mut n, mut more) = (0, 0);
            // (the cross, and what stands beside it: a step says `close`)
            let mut bar: Option<RECT> = None;
            for i in 0..all.Length().unwrap_or(0) {
                let Ok(el) = all.GetElement(i) else { continue };
                if bar.is_none() && el.CachedControlType().is_ok_and(|t| t == UIA_TitleBarControlTypeId) {
                    bar = el.CachedBoundingRectangle().ok();
                }
                let Some(mut t) = thing(el) else { continue };
                if bar.is_some_and(|b| t.rect.top >= b.top - 2 && t.rect.bottom <= b.bottom + 2 && t.rect.right <= b.right + 2) {
                    continue;
                }
                // (a label that says what the box or button beside it is called already)
                if t.kind == "text" && (t.name.trim().is_empty() || out.last().is_some_and(|l| l.name == t.name)) {
                    continue;
                }
                if out.len() >= MOST {
                    more += 1;
                    continue;
                }
                // (the small button that opens a list belongs to the list)
                if t.kind == "button" && out.iter().rev().take(3).any(|l| l.kind == "list" && l.rect.left <= t.rect.left && l.rect.right >= t.rect.right && l.rect.top <= t.rect.top && l.rect.bottom >= t.rect.bottom) {
                    continue;
                }
                if t.kind == "list" && t.value.is_empty() {
                    t.value = chosen(&t.el);
                }
                if t.kind != "text" {
                    n += 1;
                    t.n = n;
                }
                out.push(t);
            }
            // (the label before a box says what the box is called already)
            let twice: Vec<usize> = (1..out.len()).filter(|i| out[i - 1].kind == "text" && out[*i].n > 0 && out[i - 1].name == out[*i].name).map(|i| i - 1).collect();
            let out = out.into_iter().enumerate().filter(|(i, _)| !twice.contains(i)).map(|x| x.1).collect();
            Ok(Look { hwnd, title, things: out, more })
        }
    }
    /// the window with the words that stand in it only as a picture, for a program that tells little or nothing of itself
    pub fn whole(&self, hwnd: isize) -> Result<Look, String> {
        let mut l = self.look(hwnd)?;
        if l.blind() {
            // (no picture, or no text recognition in this Windows: then it stays at what has a name)
            let _ = self.words(&mut l);
        }
        Ok(l)
    }
    pub fn words(&self, l: &mut Look) -> Result<(), String> {
        if l.things.iter().any(|t| t.spot) {
            return Ok(());
        }
        let el = unsafe { e(self.auto.ElementFromHandle(HWND(l.hwnd as *mut _)), "The window cannot be read")? };
        let mut n = l.things.iter().map(|t| t.n).max().unwrap_or(0);
        for s in super::words::read(l.hwnd, l)? {
            n += 1;
            l.things.push(Thing { n, kind: "word", name: s.text, value: String::new(), on: None, open: None, chosen: false, enabled: true, password: false, focus: false, rect: s.rect, keys: String::new(), el: el.clone(), spot: true });
        }
        Ok(())
    }
    /// the same thing as it is now; None: it is gone, or out of sight
    pub fn again(&self, t: &Thing) -> Option<Thing> {
        if t.spot {
            // (the same word at the same place)
            let mut l = self.look(unsafe { t.el.CurrentNativeWindowHandle().ok()?.0 as isize }).ok()?;
            self.words(&mut l).ok()?;
            let near = |a: i32, b: i32| (a - b).abs() <= 14;
            return l.things.into_iter().find(|x| x.spot && x.name == t.name && near(x.rect.left, t.rect.left) && near(x.rect.top, t.rect.top)).map(|x| Thing { n: t.n, ..x });
        }
        unsafe {
            let el = t.el.BuildUpdatedCache(&self.ask).ok()?;
            let mut x = thing(el)?;
            x.n = t.n;
            if x.kind == "list" && x.value.is_empty() {
                x.value = chosen(&x.el);
            }
            Some(x)
        }
    }
    /// what the cursor is on
    pub fn focus(&self) -> Option<Thing> {
        unsafe { thing(self.auto.GetFocusedElementBuildCache(&self.ask).ok()?) }
    }
    /// the largest thing in a window that can be scrolled
    pub fn scrolls(&self, hwnd: isize) -> Result<IUIAutomationElement, String> {
        unsafe {
            let root = e(self.auto.ElementFromHandle(HWND(hwnd as *mut _)), "The window cannot be read")?;
            let can = e(self.auto.CreatePropertyCondition(UIA_ScrollVerticallyScrollablePropertyId, &VARIANT::from(true)), "UI Automation")?;
            let l = e(root.FindAll(TreeScope_Subtree, &can), "The window cannot be read")?;
            let size = |x: &IUIAutomationElement| x.CurrentBoundingRectangle().map(|r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64).unwrap_or(0);
            (0..l.Length().unwrap_or(0)).filter_map(|i| l.GetElement(i).ok()).max_by_key(size).ok_or_else(|| "Nothing here can be scrolled.".to_string())
        }
    }
    /// ask the window to close, the way its own cross does
    pub fn close(&self, hwnd: isize) -> Result<(), String> {
        unsafe { e(windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(HWND(hwnd as *mut _)), windows::Win32::UI::WindowsAndMessaging::WM_CLOSE, Default::default(), Default::default()), "It could not be closed") }
    }
    /// the entries of a list, also of one that opens only now
    pub fn entries(&self, el: &IUIAutomationElement) -> Result<Vec<(String, IUIAutomationElement)>, String> {
        unsafe {
            let is = e(self.auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)), "UI Automation")?;
            let all = e(el.FindAllBuildCache(TreeScope_Descendants, &is, &self.ask), "The list cannot be read")?;
            let mut l: Vec<(String, IUIAutomationElement)> = vec![];
            for x in (0..all.Length().unwrap_or(0)).filter_map(|i| all.GetElement(i).ok()) {
                let name = x.CachedName().map(|s| s.to_string()).unwrap_or_default();
                // (old lists tell of their entries more than once)
                if !name.is_empty() && !l.iter().any(|y| y.0 == name) {
                    l.push((name, x));
                }
            }
            Ok(l)
        }
    }
}
/// what is chosen in a list that does not say it by itself
unsafe fn chosen(el: &IUIAutomationElement) -> String {
    // (old lists tell it only the old way)
    if let Some(v) = el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId).ok().and_then(|p| p.CurrentValue().ok()).filter(|v| !v.is_empty()) {
        return v.to_string();
    }
    let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId) else { return String::new() };
    let Ok(l) = p.GetCurrentSelection() else { return String::new() };
    let names: Vec<String> = (0..l.Length().unwrap_or(0).min(4)).filter_map(|i| l.GetElement(i).ok()?.CurrentName().ok()).map(|s| s.to_string()).collect();
    names.join(", ")
}
unsafe fn flag(el: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> bool {
    el.GetCachedPropertyValue(p).ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}
unsafe fn num(el: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> Option<i32> {
    el.GetCachedPropertyValue(p).ok().and_then(|v| i32::try_from(&v).ok())
}
unsafe fn text(el: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> String {
    el.GetCachedPropertyValue(p).ok().and_then(|v| windows::core::BSTR::try_from(&v).ok()).map(|s| s.to_string()).unwrap_or_default()
}
fn thing(el: IUIAutomationElement) -> Option<Thing> {
    unsafe {
        let ty = el.CachedControlType().ok()?;
        let rect = el.CachedBoundingRectangle().ok()?;
        if rect.right - rect.left < 2 || rect.bottom - rect.top < 2 {
            return None;
        }
        let (can_press, can_tick, can_write) = (flag(&el, UIA_IsInvokePatternAvailablePropertyId), flag(&el, UIA_IsTogglePatternAvailablePropertyId), flag(&el, UIA_IsValuePatternAvailablePropertyId));
        let (can_choose, can_open) = (flag(&el, UIA_IsSelectionItemPatternAvailablePropertyId), flag(&el, UIA_IsExpandCollapsePatternAvailablePropertyId));
        let kind = match ty {
            UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
            UIA_EditControlTypeId => "box",
            UIA_DocumentControlTypeId => "page",
            UIA_CheckBoxControlTypeId => "tick",
            UIA_RadioButtonControlTypeId => "choice",
            UIA_ComboBoxControlTypeId => "list",
            UIA_HyperlinkControlTypeId => "link",
            UIA_MenuItemControlTypeId => "menu",
            UIA_TabItemControlTypeId => "tab",
            UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "item",
            UIA_TreeItemControlTypeId => "tree",
            UIA_SliderControlTypeId | UIA_SpinnerControlTypeId => "slider",
            UIA_HeaderItemControlTypeId if can_press => "button",
            UIA_TextControlTypeId | UIA_StatusBarControlTypeId => "text",
            UIA_ImageControlTypeId if can_press => "picture",
            // (made by the program itself, and it can be used)
            UIA_CustomControlTypeId | UIA_GroupControlTypeId | UIA_PaneControlTypeId | UIA_ListControlTypeId if can_press || can_tick || can_choose => "button",
            _ => return None,
        };
        let password = el.CachedIsPassword().is_ok_and(|b| b.as_bool());
        let clean = |s: String, n: usize| {
            let s = s.replace('\u{200b}', "").split_whitespace().collect::<Vec<_>>().join(" ");
            if s.chars().count() > n { s.chars().take(n).collect::<String>() + "\u{2026}" } else { s }
        };
        let mut name = clean(el.CachedName().map(|s| s.to_string()).unwrap_or_default(), LONG);
        if name.is_empty() && kind != "text" {
            name = clean(text(&el, UIA_HelpTextPropertyId), LONG);
        }
        // (a page of a document gives its whole text: that is asked for by itself)
        let value = if password || kind == "page" || !can_write { String::new() } else { clean(text(&el, UIA_ValueValuePropertyId), LONG) };
        Some(Thing {
            n: 0,
            kind,
            value: if value == name { String::new() } else { value },
            name,
            on: can_tick.then(|| num(&el, UIA_ToggleToggleStatePropertyId) == Some(ToggleState_On.0)),
            open: can_open.then(|| num(&el, UIA_ExpandCollapseExpandCollapseStatePropertyId)).flatten().filter(|s| *s != ExpandCollapseState_LeafNode.0).map(|s| s == ExpandCollapseState_Expanded.0),
            chosen: can_choose && flag(&el, UIA_SelectionItemIsSelectedPropertyId),
            enabled: el.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
            password,
            focus: el.CachedHasKeyboardFocus().is_ok_and(|b| b.as_bool()),
            rect,
            keys: clean(text(&el, UIA_AcceleratorKeyPropertyId), 30),
            el,
            spot: false,
        })
    }
}
impl Thing {
    /// `13 box "File name" = "a.docx"`
    pub fn said(&self) -> String {
        let mut s = if self.n > 0 { format!("{} {}", self.n, self.kind) } else { self.kind.to_string() };
        if !self.name.is_empty() {
            s += &format!(" \"{}\"", self.name);
        }
        if self.password {
            s += " (a password: write nothing here, use the step: sign in)";
        } else if !self.value.is_empty() {
            s += &format!(" = \"{}\"", self.value);
        }
        for (is, w) in [(self.on == Some(true), "on"), (self.on == Some(false), "off"), (self.open == Some(true), "open"), (self.chosen, "chosen"), (!self.enabled, "cannot be used now"), (self.focus, "the cursor is here")] {
            if is {
                s += &format!(", {}", w);
            }
        }
        s
    }
}
impl Look {
    /// a program that names next to nothing of what it shows
    pub fn blind(&self) -> bool {
        self.things.iter().filter(|t| t.n > 0 && !t.spot && !t.name.is_empty()).count() < 3
    }
    pub fn none(&self, find: &str) -> bool {
        let f = find.trim().to_lowercase();
        !self.things.iter().any(|t| t.said().to_lowercase().contains(&f))
    }
    /// the window as a model reads it; `find`: only what has these words
    pub fn said(&self, find: &str, most: usize) -> String {
        let f = find.trim().to_lowercase();
        let l: Vec<String> = self.things.iter().map(Thing::said).filter(|t| f.is_empty() || t.to_lowercase().contains(&f)).collect();
        // (words that only stand there give way first)
        let (mut l, mut more) = (l, self.more);
        if l.len() > most {
            let was = l.len();
            let mut room = most;
            l.retain(|x| x.starts_with(|c: char| c.is_ascii_digit()) && room > 0 && { room -= 1; true });
            more += was - l.len();
        }
        let mut s = format!("Window \"{}\"\n{}", self.title, l.join("\n"));
        if self.things.iter().any(|t| t.spot) {
            s += "\n(a \"word\" is read off the picture of the window: it may be a button or only a text, and a letter may be wrong)";
        }
        if l.is_empty() {
            s += if f.is_empty() { "(it shows nothing that has a name)" } else { "(nothing in it has these words)" };
        }
        if more > 0 {
            s += &format!("\n({} more things are not listed: use find)", more);
        }
        s
    }
    /// the one a step means. Two that fit are told apart by the model, not guessed
    pub fn which(&self, at: &super::steps::At) -> Result<&Thing, String> {
        if let Some(n) = at.n {
            return self.things.iter().find(|t| t.n == n).ok_or_else(|| format!("There is no number {} in the last look at this window.", n));
        }
        let want = at.name.to_lowercase();
        let of_kind = |t: &&Thing| t.n > 0 && (at.kind.is_empty() || at.kind == t.kind || at.kind == "field" && t.kind == "box");
        let tidy = |s: &str| s.to_lowercase().trim_end_matches([':', '.', '\u{2026}', '*']).trim().to_string();
        let mut l: Vec<&Thing> = self.things.iter().filter(of_kind).filter(|t| tidy(&t.name) == tidy(&want)).collect();
        if l.is_empty() {
            l = self.things.iter().filter(of_kind).filter(|t| t.name.to_lowercase().starts_with(&want)).collect();
        }
        if l.is_empty() {
            l = self.things.iter().filter(of_kind).filter(|t| t.name.to_lowercase().contains(&want)).collect();
        }
        let usable: Vec<&Thing> = l.iter().copied().filter(|t| t.enabled).collect();
        match (l.len(), usable.len()) {
            (0, _) => Err(format!("Nothing here is called \"{}\".", at.name)),
            (1, _) => Ok(l[0]),
            (_, 1) => Ok(usable[0]),
            _ => Err(format!("{} things fit \"{}\": {}. Say which by its number.", l.len(), at.name, l.iter().take(6).map(|t| t.said()).collect::<Vec<_>>().join("; "))),
        }
    }
}
