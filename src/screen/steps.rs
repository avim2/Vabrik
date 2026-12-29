// What a model asks the screen assistant to do: one step per line, in words a small model gets right too. This reads them; nothing here
// touches the screen.
//   open Word | press "Save" | press 12 | double 12 | right 12 | write "text" in 13 | add "text" in 13 | type "text" | pick "PDF" in 14
//   tick 15 | untick 15 | keys Ctrl+S | scroll down 3 in 16 | wait "Saved" | wait 2 | go "Document1" | close | sign in

/// what a step is about: a number from the last look, or a name
#[derive(Clone, Debug, PartialEq, Default)]
pub struct At {
    pub n: Option<u32>,
    pub name: String,
    /// "button", "box", ... when it was said
    pub kind: String,
}
impl At {
    pub fn said(&self) -> String {
        match self.n {
            Some(n) => n.to_string(),
            None if self.kind.is_empty() => format!("\"{}\"", self.name),
            None => format!("{} \"{}\"", self.kind, self.name),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    Once,
    Double,
    Right,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Open(String),
    Press { at: At, how: How },
    /// `add`: behind what stands there; without a place: where the cursor is
    Write { text: String, at: Option<At>, add: bool },
    Pick { what: String, at: Option<At> },
    Tick { at: At, on: bool },
    Keys(Vec<Chord>),
    Scroll { down: bool, n: u32, at: Option<At> },
    WaitFor(String),
    Wait(u32),
    Go(String),
    Close,
    SignIn,
}
/// keys held together: Ctrl+Shift+S
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// "s", "enter", "f5"
    pub key: String,
}
impl Chord {
    pub fn said(&self) -> String {
        let mut l: Vec<String> = [(self.ctrl, "Ctrl"), (self.shift, "Shift"), (self.alt, "Alt")].iter().filter(|x| x.0).map(|x| x.1.into()).collect();
        let mut c = self.key.chars();
        l.push(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default());
        l.join("+")
    }
}
/// at most so many in one call: after that the model should look again
pub const MOST: usize = 25;
const KEYS: [&str; 40] = [
    "enter", "tab", "esc", "space", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "up", "down", "left", "right", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "plus", "minus", "comma",
    "period", "menu", "slash", "semicolon", "quote", "backtick", "equals", "backslash", "bracketleft", "bracketright",
];
const KINDS: [&str; 17] = ["word", "button", "box", "tick", "choice", "list", "item", "menu", "tab", "link", "row", "cell", "text", "slider", "tree", "picture", "field"];

impl Step {
    /// does it change something, or only look and go about?
    pub fn changes(&self) -> bool {
        !matches!(self, Step::Scroll { .. } | Step::WaitFor(_) | Step::Wait(_) | Step::Go(_))
    }
    /// for the card, in everyday words
    pub fn said(&self) -> String {
        let at = |a: &Option<At>| a.as_ref().map(|a| format!(" in {}", a.said())).unwrap_or_default();
        match self {
            Step::Open(w) => format!("Open {}", w),
            Step::Press { at, how } => format!("{} {}", ["Press", "Press twice on", "Press the right button on"][*how as usize], at.said()),
            Step::Write { text, at: a, add } => format!("{} \"{}\"{}", if *add { "Add" } else { "Write" }, text, at(a)),
            Step::Pick { what, at: a } => format!("Choose \"{}\"{}", what, at(a)),
            Step::Tick { at, on } => format!("{} {}", if *on { "Tick" } else { "Untick" }, at.said()),
            Step::Keys(l) => format!("Press the keys {}", l.iter().map(Chord::said).collect::<Vec<_>>().join(", ")),
            Step::Scroll { down, at: a, .. } => format!("Scroll {}{}", if *down { "down" } else { "up" }, at(a)),
            Step::WaitFor(t) => format!("Wait for \"{}\"", t),
            Step::Wait(s) => format!("Wait {} s", s),
            Step::Go(w) => format!("Go to the window \"{}\"", w),
            Step::Close => "Close the window".into(),
            Step::SignIn => "Sign in with what you saved for it".into(),
        }
    }
}

/// all of them, or the first line that cannot be read, with what would be right
pub fn read(text: &str) -> Result<Vec<Step>, String> {
    let mut out = vec![];
    let mut looks = false;
    for (i, l) in lines(text).iter().enumerate() {
        // ("look at the window": that comes with every answer)
        if matches!(l.split_whitespace().next().unwrap_or("").to_lowercase().as_str(), "look" | "screenshot") {
            looks = true;
            continue;
        }
        out.push(one(l).map_err(|e| format!("Step {} (`{}`): {}", i + 1, short(l, 80), e))?);
    }
    if out.is_empty() && !looks {
        return Err("There is no step in it.".into());
    }
    if out.len() > MOST {
        return Err(format!("{} steps are too many at once: at most {}, then look at what came of them.", out.len(), MOST));
    }
    Ok(out)
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.into() } else { s.chars().take(n).collect::<String>() + "\u{2026}" }
}
const BEGINS: [&str; 21] = ["open", "start", "press", "click", "double", "right", "write", "fill", "type", "add", "pick", "choose", "select", "tick", "untick", "keys", "scroll", "wait", "go", "close", "sign"];
/// one step per line; a line end inside of quotation marks belongs to the text, and a leading "1." or "-" to nobody
fn lines(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut esc) = (vec![], String::new(), false, false);
    let text = text.replace("\r\n", "\n");
    // (some models put several steps into one line, with "|" or ";" between them)
    let verb = |rest: &str| BEGINS.contains(&rest.trim_start().split(char::is_whitespace).next().unwrap_or("").to_lowercase().as_str());
    for (i, c) in text.char_indices() {
        if !quoted && (c == '\n' || matches!(c, '|' | ';') && verb(&text[i + 1..])) {
            out.push(std::mem::take(&mut cur));
            esc = false;
            continue;
        }
        if c == '"' && !esc {
            quoted = !quoted;
        }
        esc = c == '\\' && !esc;
        cur.push(c);
    }
    out.push(cur);
    out.iter().map(|l| {
        let l = l.trim();
        let l = l.strip_prefix("- ").or(l.strip_prefix("* ")).unwrap_or(l);
        let n = l.chars().take_while(char::is_ascii_digit).count();
        let rest = &l[n..];
        (if n > 0 { rest.strip_prefix(". ").or(rest.strip_prefix(") ")).unwrap_or(l) } else { l }).trim().to_string()
    }).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}
/// a text in quotation marks at the front, and what follows it
fn quoted(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    let mut it = s.char_indices();
    let open = it.next()?.1;
    let shut = match open {
        '"' => '"',
        '\u{201c}' => '\u{201d}',
        _ => return None,
    };
    let (mut out, mut esc) = (String::new(), false);
    for (i, c) in it {
        if esc {
            match c {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '"' | '\\' => out.push(c),
                _ => {
                    // (a Windows path: "C:\Users")
                    out.push('\\');
                    out.push(c);
                }
            }
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == shut {
            return Some((out, s[i + c.len_utf8()..].trim_start()));
        } else {
            out.push(c);
        }
    }
    None
}
fn at(s: &str) -> Result<At, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("say on what: its number from the last look, or its name in quotation marks.".into());
    }
    let bare = s.trim_start_matches(['[', '#']).trim_end_matches(']').trim();
    if let Ok(n) = bare.parse::<u32>() {
        return Ok(At { n: Some(n), ..Default::default() });
    }
    // (both of them, `22 "File Tab"` or `File Tab (22)`: the number counts, and the step looks whether it is still the same thing)
    if let Some((a, b)) = s.split_once(char::is_whitespace) {
        if let (Ok(n), true) = (a.trim_start_matches(['[', '#']).trim_end_matches([']', ':']).parse::<u32>(), quoted(b).is_some_and(|x| x.1.is_empty())) {
            return Ok(At { n: Some(n), ..Default::default() });
        }
    }
    if let Some(n) = s.strip_suffix([')', ']']).and_then(|x| x.rsplit_once([' ', '"'])).and_then(|x| x.1.strip_prefix(['(', '['])).and_then(|x| x.parse::<u32>().ok()) {
        return Ok(At { n: Some(n), ..Default::default() });
    }
    let (first, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    let kind = first.to_lowercase();
    if KINDS.contains(&kind.as_str()) && !rest.trim().is_empty() {
        let mut a = at(rest)?;
        a.kind = kind;
        return Ok(a);
    }
    match quoted(s) {
        Some((name, "")) if !name.trim().is_empty() => Ok(At { name: name.trim().into(), ..Default::default() }),
        // ("To:" box)
        Some((name, rest)) if !name.trim().is_empty() && KINDS.contains(&rest.to_lowercase().as_str()) => Ok(At { name: name.trim().into(), kind: rest.to_lowercase(), ..Default::default() }),
        Some((_, rest)) if !rest.is_empty() => Err(format!("`{}` behind the name is not understood.", short(rest, 40))),
        Some(_) => Err("the name is empty.".into()),
        // (a name without marks)
        None if !s.contains('"') => Ok(At { name: s.into(), ..Default::default() }),
        None => Err("a quotation mark is missing.".into()),
    }
}
/// `"text" in 13`: the text, and the place if there is one
fn text_in(s: &str) -> Result<(String, Option<At>), String> {
    // (without marks, but with a place that cannot be meant otherwise: write anna@example.org in 3)
    if !s.contains(['"', '\u{201c}']) {
        if let Some((t, n)) = s.rsplit_once(" in ").and_then(|(t, n)| Some((t.trim(), n.trim().trim_matches(['[', ']', '#']).parse::<u32>().ok()?))).filter(|x| !x.0.is_empty()) {
            return Ok((t.into(), Some(At { n: Some(n), ..Default::default() })));
        }
    }
    let (t, rest) = quoted(s).ok_or("put the text in quotation marks, such as write \"Hello\" in 13.")?;
    if rest.is_empty() {
        return Ok((t, None));
    }
    let to = ["in ", "into ", "to ", "at "].iter().find_map(|w| rest.get(..w.len()).filter(|x| x.eq_ignore_ascii_case(w)).map(|_| &rest[w.len()..]));
    Ok((t, Some(at(to.ok_or_else(|| format!("`{}` behind the text is not understood; write: in 13.", short(rest, 40)))?)?)))
}
pub fn chord(s: &str) -> Result<Chord, String> {
    let mut c = Chord { ctrl: false, shift: false, alt: false, key: String::new() };
    // ("Ctrl++" means the plus key)
    let s = s.trim();
    let s = if s.ends_with("++") { format!("{}plus", &s[..s.len() - 1]) } else { s.to_string() };
    for w in s.split('+').map(|w| w.trim().to_lowercase()) {
        match w.as_str() {
            "ctrl" | "control" | "strg" => c.ctrl = true,
            "shift" => c.shift = true,
            "alt" => c.alt = true,
            "win" | "windows" | "cmd" | "super" | "meta" => return Err("the Windows key is not for you. Use open to start a program and go to change the window.".into()),
            _ if !c.key.is_empty() => return Err(format!("`{}` holds two keys at once. Give one after the other, with a blank between them.", s)),
            w => {
                let k = match w {
                    "return" => "enter",
                    "escape" => "esc",
                    "del" => "delete",
                    "ins" => "insert",
                    "pgup" | "page up" => "pageup",
                    "pgdn" | "page down" => "pagedown",
                    "bksp" | "back" => "backspace",
                    "spacebar" => "space",
                    "," => "comma",
                    "." => "period",
                    "-" => "minus",
                    "/" => "slash",
                    "=" => "equals",
                    w => w,
                };
                let one = k.chars().count() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric());
                if !one && !KEYS.contains(&k) {
                    return Err(format!("there is no key `{}`.", w));
                }
                c.key = k.into();
            }
        }
    }
    if c.key.is_empty() {
        return Err("a key is missing, such as Ctrl+S.".into());
    }
    Ok(c)
}
/// keys, not a thing with that name: with Ctrl, Alt or Shift, or one of F1 to F12 and the like
fn keys_meant(s: &str) -> bool {
    !s.contains('"') && s.split_whitespace().count() == 1 && chord(s).is_ok_and(|c| c.ctrl || c.alt || c.shift || (c.key.starts_with('f') && c.key.len() > 1) || matches!(c.key.as_str(), "enter" | "esc" | "tab"))
}
fn one(l: &str) -> Result<Step, String> {
    let (w, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
    let rest = rest.trim();
    let word = w.to_lowercase();
    let need = |t: &str| if rest.is_empty() { Err(t.to_string()) } else { Ok(()) };
    let name = |s: &str| quoted(s).filter(|x| x.1.is_empty()).map(|x| x.0).unwrap_or(s.into()).trim().to_string();
    Ok(match word.as_str() {
        "open" | "start" | "launch" => {
            need("say which program or file.")?;
            Step::Open(name(rest))
        }
        // ("press Alt+F", "press F12": keys, unless it stands in marks)
        "press" | "tap" if keys_meant(rest) => return one(&format!("keys {}", rest)),
        "press" | "click" | "tap" => Step::Press { at: at(rest)?, how: How::Once },
        "double" | "doubleclick" | "double-click" => Step::Press { at: at(rest.strip_prefix("click ").unwrap_or(rest))?, how: How::Double },
        "right" | "rightclick" | "right-click" => Step::Press { at: at(rest.strip_prefix("click ").unwrap_or(rest))?, how: How::Right },
        "write" | "fill" | "set" | "type" | "add" => {
            let (text, at) = text_in(rest)?;
            Step::Write { text, at, add: matches!(word.as_str(), "type" | "add") }
        }
        "pick" | "choose" | "select" => {
            let (what, at) = text_in(rest)?;
            Step::Pick { what, at }
        }
        "tick" | "check" => Step::Tick { at: at(rest)?, on: true },
        "untick" | "uncheck" => Step::Tick { at: at(rest)?, on: false },
        "keys" | "key" | "hit" => {
            need("say which, such as keys Ctrl+S.")?;
            let l: Vec<Chord> = name(rest).split([' ', ',']).filter(|x| !x.is_empty()).map(chord).collect::<Result<_, _>>()?;
            if l.len() > 30 {
                return Err("these are too many keys.".into());
            }
            Step::Keys(l)
        }
        "scroll" => {
            let low = rest.to_lowercase();
            let down = !low.starts_with("up");
            let rest = if low.starts_with("up") { &rest[2..] } else if low.starts_with("down") { &rest[4..] } else { rest }.trim();
            let (n, rest) = match rest.split_whitespace().next().and_then(|x| x.parse::<u32>().ok()) {
                Some(n) => (n.clamp(1, 50), rest.trim_start_matches(|c: char| c.is_ascii_digit()).trim()),
                None => (3, rest),
            };
            let to = rest.strip_prefix("in ").unwrap_or(rest);
            Step::Scroll { down, n, at: if to.is_empty() { None } else { Some(at(to)?) } }
        }
        "wait" => {
            let t = rest.strip_prefix("for ").unwrap_or(rest);
            match t.trim_end_matches('s').trim().parse::<f32>() {
                Ok(n) => Step::Wait((n.ceil().max(1.0) as u32).min(60)),
                Err(_) => {
                    need("say for what, such as wait \"Saved\".")?;
                    // ("wait for the confirmation that it was sent": no words that will stand there, so a moment)
                    if !t.contains(['"', '\u{201c}']) && (t.split_whitespace().count() > 3 || t.starts_with("the ")) {
                        return Ok(Step::Wait(2));
                    }
                    Step::WaitFor(name(t))
                }
            }
        }
        "go" | "switch" | "focus" => {
            need("say to which window.")?;
            Step::Go(name(rest.strip_prefix("to ").unwrap_or(rest)))
        }
        "close" => {
            if !rest.is_empty() && !rest.eq_ignore_ascii_case("window") && !rest.eq_ignore_ascii_case("the window") {
                return Err("close takes nothing: it closes the window you work in. Go to another one first.".into());
            }
            Step::Close
        }
        "back" => Step::Keys(vec![Chord { ctrl: false, shift: false, alt: true, key: "left".into() }]),
        "reload" | "refresh" => Step::Keys(vec![Chord { ctrl: false, shift: false, alt: false, key: "f5".into() }]),
        "sign" | "signin" | "sign-in" | "login" => Step::SignIn,
        _ => return Err("a step begins with open, press, double, right, write, add, type, pick, tick, untick, keys, scroll, wait, go, close or sign in.".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(n: u32) -> At {
        At { n: Some(n), ..Default::default() }
    }
    fn name(s: &str) -> At {
        At { name: s.into(), ..Default::default() }
    }

    #[test]
    fn several_steps_in_one_line() {
        let l = read("write \"a | press 2; close\" in 3 | write \"b\" in \"To:\" ; press 1 | wait for confirmation that it was sent").unwrap();
        assert_eq!(l.len(), 4, "{:?}", l);
        assert!(matches!(&l[0], Step::Write { text, .. } if text == "a | press 2; close") && l[2] == Step::Press { at: n(1), how: How::Once } && l[3] == Step::Wait(2));
        let k = |s: &str| matches!(&read(s).unwrap()[0], Step::Keys(_));
        assert!(k("press Alt+F") && k("press F12") && k("press Enter") && !k("press \"Enter\"") && !k("press File") && !k("press 12") && !k("click F12"));
        for s in ["click 22 \"File Tab\"", "click File Tab (22)", "click \"File Tab\" [22]", "press #22"] {
            assert_eq!(read(s).unwrap(), vec![Step::Press { at: n(22), how: How::Once }], "{}", s);
        }
        let r = |s: &str| read(s).unwrap();
        assert_eq!(r("type Hello Clara, we open in May in 5"), vec![Step::Write { text: "Hello Clara, we open in May".into(), at: Some(n(5)), add: true }]);
        assert_eq!(r("click \"To:\" box\nwrite \"x\""), vec![Step::Press { at: At { name: "To:".into(), kind: "box".into(), n: None }, how: How::Once }, Step::Write { text: "x".into(), at: None, add: false }]);
        assert!(r("look at the window").is_empty() && r("press 1\nlook").len() == 1 && read("type Enter").is_err() && read("").is_err() && r("wait for the compose window") == vec![Step::Wait(2)]);
        // (a name with such a sign in it stays whole)
        assert_eq!(read("press Print | Preview").unwrap(), vec![Step::Press { at: name("Print | Preview"), how: How::Once }]);
        assert!(read("wait \"The mail was sent today\"").unwrap() == vec![Step::WaitFor("The mail was sent today".into())] && read("wait for Saved").unwrap() == vec![Step::WaitFor("Saved".into())]);
    }
    #[test]
    fn steps_as_models_write_them() {
        let l = read("1. open Word\n- press \"File\"\npress [12]\nClick button \"Save As\"\ndouble 3\nwrite \"C:\\Users\\me\\a \\\"b\\\".docx\" in 13\nadd \"Hello\\n\\nBest\" into box \"Body\"\n\n# a remark\ntype \"x\"\npick \"PDF (*.pdf)\" in \"Save as type\"\ntick 4\nuntick \"Bold\"\nkeys Ctrl+Shift+s Enter\nscroll up 5 in 16\nscroll\nwait \"Saved\"\nwait 2s\ngo to \"Document1\"\nclose\nsign in").unwrap();
        let c = |ctrl, shift, k: &str| Chord { ctrl, shift, alt: false, key: k.into() };
        assert_eq!(
            l,
            vec![
                Step::Open("Word".into()),
                Step::Press { at: name("File"), how: How::Once },
                Step::Press { at: n(12), how: How::Once },
                Step::Press { at: At { name: "Save As".into(), kind: "button".into(), n: None }, how: How::Once },
                Step::Press { at: n(3), how: How::Double },
                Step::Write { text: "C:\\Users\\me\\a \"b\".docx".into(), at: Some(n(13)), add: false },
                Step::Write { text: "Hello\n\nBest".into(), at: Some(At { name: "Body".into(), kind: "box".into(), n: None }), add: true },
                Step::Write { text: "x".into(), at: None, add: true },
                Step::Pick { what: "PDF (*.pdf)".into(), at: Some(name("Save as type")) },
                Step::Tick { at: n(4), on: true },
                Step::Tick { at: name("Bold"), on: false },
                Step::Keys(vec![c(true, true, "s"), c(false, false, "enter")]),
                Step::Scroll { down: false, n: 5, at: Some(n(16)) },
                Step::Scroll { down: true, n: 3, at: None },
                Step::WaitFor("Saved".into()),
                Step::Wait(2),
                Step::Go("Document1".into()),
                Step::Close,
                Step::SignIn,
            ]
        );
        // (a text over several lines)
        assert_eq!(read("write \"a\nb\" in 1\npress 2").unwrap()[0], Step::Write { text: "a\nb".into(), at: Some(n(1)), add: false });
    }
    #[test]
    fn what_cannot_be_read_says_what_would_be_right() {
        for (t, want) in [
            ("", "no step"),
            ("press", "say on what"),
            ("write Hello", "quotation marks"),
            ("write Hello in To", "quotation marks"),
            ("write \"Hello\" 3", "not understood"),
            ("press \"Save", "quotation mark is missing"),
            ("keys Win+R", "Windows key"),
            ("keys Ctrl", "a key is missing"),
            ("keys Ctrl+Blah", "no key"),
            ("keys a+b", "two keys"),
            ("close Word", "closes the window you work in"),
            ("press 1\nexplode 2", "Step 2 (`explode 2`)"),
        ] {
            let e = read(t).unwrap_err();
            assert!(e.contains(want), "{:?}: {}", t, e);
        }
        assert!(read(&"press 1\n".repeat(26)).unwrap_err().contains("too many"));
    }
    #[test]
    fn a_card_says_a_step_in_words() {
        let l = read("press 12\nwrite \"Hi\" in \"To\"\nkeys Ctrl+Plus Ctrl++\npick \"PDF\" in 3\nsign in").unwrap();
        assert_eq!(l.iter().map(Step::said).collect::<Vec<_>>(), ["Press 12", "Write \"Hi\" in \"To\"", "Press the keys Ctrl+Plus, Ctrl+Plus", "Choose \"PDF\" in 3", "Sign in with what you saved for it"]);
        assert!(!read("wait 3").unwrap()[0].changes() && read("press 1").unwrap()[0].changes());
    }
}
