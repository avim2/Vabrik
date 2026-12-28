// Compares what the app's Rust code says about Android's Java classes with the SDK's own android.jar. The phone would only find
// a wrong letter when the owner presses the button. In the Rust code every Java method is one text, the first text in a call:
//     e.void(view, "android/view/View.setEnabled(Z)V", &[..])      e.s_int("30:android/view/WindowInsets$Type.ime()I", &[])
// class, method, what it takes, what it gives back; in front of it the Android version it came with, when that is later than the
// oldest the app runs on (jvm.rs then refuses the call on an older phone). Checked: that it exists there, static or not, that the
// Rust call takes what it gives, and since when. Also that each native method of our own classes takes the place of a real one.
use crate::dex::Class;
use std::collections::HashMap;
use std::path::Path;

/// the oldest Android the app runs on (the manifest says the same)
pub const OLDEST: u32 = 26;
const STATIC: u16 = 0x8;
const FINAL: u16 = 0x10;

#[derive(Default)]
struct Java {
    up: Vec<String>,
    /// "name(args)ret" or "name:type" -> its flags
    has: HashMap<String, u16>,
}
pub struct Sdk {
    zip: Vec<u8>,
    /// class file -> where its entry stands in the zip
    at: HashMap<String, usize>,
    read: std::cell::RefCell<HashMap<String, Option<std::rc::Rc<Java>>>>,
    /// class -> (since, member -> since)
    since: HashMap<String, (u32, HashMap<String, u32>)>,
}

impl Sdk {
    /// none when this PC has no SDK
    pub fn open(platform: &Path) -> Option<Sdk> {
        let zip = std::fs::read(platform.join("android.jar")).ok()?;
        let xml = std::fs::read_to_string(platform.join("data").join("api-versions.xml")).ok()?;
        let (_, mut p, len) = crate::eocd(&zip).ok()?;
        let (mut at, end) = (HashMap::new(), p + len);
        while p < end {
            let n = |o: usize| crate::u16at(&zip, p + o).unwrap_or(0) as usize;
            let name = String::from_utf8_lossy(zip.get(p + 46..p + 46 + n(28))?).to_string();
            if let Some(c) = name.strip_suffix(".class") {
                at.insert(c.to_string(), p);
            }
            p += 46 + n(28) + n(30) + n(32);
        }
        Some(Sdk { zip, at, read: Default::default(), since: versions(&xml) })
    }
    fn class(&self, name: &str) -> Option<std::rc::Rc<Java>> {
        if let Some(c) = self.read.borrow().get(name) {
            return c.clone();
        }
        let c = self.at.get(name).and_then(|p| self.unzip(*p)).and_then(|b| parse(&b)).map(std::rc::Rc::new);
        self.read.borrow_mut().insert(name.to_string(), c.clone());
        c
    }
    fn unzip(&self, p: usize) -> Option<Vec<u8>> {
        let z = &self.zip;
        let (size, lo) = (crate::u32at(z, p + 20).ok()? as usize, crate::u32at(z, p + 42).ok()? as usize);
        let d = lo + 30 + crate::u16at(z, lo + 26).ok()? as usize + crate::u16at(z, lo + 28).ok()? as usize;
        let raw = z.get(d..d + size)?;
        if crate::u16at(z, p + 10).ok()? == 0 {
            return Some(raw.to_vec());
        }
        let mut out = vec![];
        std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(raw), &mut out).ok()?;
        Some(out)
    }
    /// a member of a class or of what it comes from: its flags, and since which Android it can be used through this class
    fn member(&self, class: &str, m: &str) -> Option<(u16, u32)> {
        let c = self.class(class)?;
        let own = self.since.get(class);
        let from = own.map_or(1, |s| s.0);
        if let Some(f) = c.has.get(m) {
            return Some((*f, from.max(own.and_then(|s| s.1.get(m).copied()).unwrap_or(1))));
        }
        if m.starts_with('<') {
            return None;
        }
        c.up.iter().find_map(|u| self.member(u, m)).map(|(f, s)| (f, s.max(from)))
    }
}

/// a class file: what it comes from, and its members
fn parse(b: &[u8]) -> Option<Java> {
    let n1 = |o: usize| b.get(o).map(|x| *x as usize);
    let n2 = |o: usize| b.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize);
    let n4 = |o: usize| b.get(o..o + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let count = n2(8)?;
    let (mut p, mut pool) = (10, vec![0usize; count]);
    let mut i = 1;
    while i < count {
        pool[i] = p;
        p += match n1(p)? {
            1 => 3 + n2(p + 1)?,
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => 5,
            5 | 6 => 9,
            7 | 8 | 16 | 19 | 20 => 3,
            15 => 4,
            _ => return None,
        };
        i += if matches!(n1(pool[i])?, 5 | 6) { 2 } else { 1 };
    }
    let text = |i: usize| Some(String::from_utf8_lossy(b.get(pool.get(i)? + 3..pool[i] + 3 + n2(pool[i] + 1)?)?).to_string());
    let class = |i: usize| text(n2(pool.get(i)? + 1)?);
    let mut j = Java::default();
    if n2(p + 4)? != 0 {
        j.up.push(class(n2(p + 4)?)?);
    }
    let faces = n2(p + 6)?;
    for i in 0..faces {
        j.up.push(class(n2(p + 8 + 2 * i)?)?);
    }
    p += 8 + 2 * faces;
    for kind in 0..2 {
        let n = n2(p)?;
        p += 2;
        for _ in 0..n {
            let (name, ty) = (text(n2(p + 2)?)?, text(n2(p + 4)?)?);
            j.has.insert(if kind == 0 { format!("{}:{}", name, ty) } else { format!("{}{}", name, ty) }, n2(p)? as u16);
            let more = n2(p + 6)?;
            p += 8;
            for _ in 0..more {
                p += 6 + n4(p + 2)?;
            }
        }
    }
    Some(j)
}

/// api-versions.xml: since when each class and member is there
fn versions(xml: &str) -> HashMap<String, (u32, HashMap<String, u32>)> {
    let get = |l: &str, k: &str| l.split(&format!("{}=\"", k)).nth(1).and_then(|x| x.split('"').next()).map(|x| x.replace("&lt;", "<"));
    let mut out: HashMap<String, (u32, HashMap<String, u32>)> = HashMap::new();
    let mut now = String::new();
    for l in xml.lines().map(str::trim) {
        let since = get(l, "since").and_then(|s| s.split('.').next().and_then(|s| s.parse().ok()));
        if l.starts_with("<class ") {
            now = get(l, "name").unwrap_or_default();
            out.insert(now.clone(), (since.unwrap_or(1), HashMap::new()));
        } else if l.starts_with("<method ") || l.starts_with("<field ") {
            if let (Some(n), Some(s), Some(c)) = (get(l, "name"), since, out.get_mut(&now)) {
                c.1.insert(n, s);
            }
        }
    }
    out
}

/// every text of a Rust source with the call it is the first text of: (line, call, text). Comments are left out
fn texts(src: &str) -> Vec<(usize, String, String)> {
    let b: Vec<char> = src.chars().collect();
    let (mut out, mut i, mut line) = (vec![], 0, 1);
    // the call that is open, until its first text
    let mut call: Vec<(String, bool)> = vec![];
    let mut word = String::new();
    while i < b.len() {
        match b[i] {
            '\n' => line += 1,
            '/' if b.get(i + 1) == Some(&'/') => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // (a letter in quotes; a lifetime has no second quote)
            '\'' if b.get(i + 1) == Some(&'\\') => i += b[i + 2..].iter().skip(1).position(|c| *c == '\'').unwrap_or(0) + 2,
            '\'' if b.get(i + 2) == Some(&'\'') => i += 2,
            '"' => {
                let from = i + 1;
                i += 1;
                while i < b.len() && b[i] != '"' {
                    i += if b[i] == '\\' { 2 } else { 1 };
                }
                let t: String = b[from..i.min(b.len())].iter().collect();
                line += t.matches('\n').count();
                if let Some((name, used)) = call.last_mut() {
                    if !*used {
                        *used = true;
                        out.push((line, name.clone(), t));
                    }
                }
            }
            '(' => {
                call.push((std::mem::take(&mut word), false));
            }
            ')' => {
                call.pop();
            }
            _ => {}
        }
        match b.get(i) {
            Some(c) if c.is_alphanumeric() || *c == '_' => word.push(*c),
            _ => word.clear(),
        }
        i += 1;
    }
    out
}

/// what the calls of jvm.rs take from Java: the call, the types it may give, on a class and not on a thing
const CALLS: [(&str, &str, bool); 20] = [
    ("new", "V", false),
    ("obj", "L[", false),
    ("text_of", "L", false),
    ("void", "V", false),
    ("int", "I", false),
    ("yes", "Z", false),
    ("long", "J", false),
    ("float", "F", false),
    ("above", "V", false),
    ("above_obj", "L[", false),
    ("above_yes", "Z", false),
    ("field_int", "I", false),
    ("field_float", "F", false),
    ("set_int", "I", false),
    ("s_obj", "L[", true),
    ("s_void", "V", true),
    ("s_int", "I", true),
    ("s_yes", "Z", true),
    ("s_field", "I", true),
    ("s_field_obj", "L[", true),
];

/// what is wrong in the sources; and how many methods were looked at
pub fn check(sdk: &Sdk, ours: &[Class], sources: &[(String, String)]) -> (usize, Vec<String>) {
    let (mut n, mut bad) = (0, vec![]);
    for c in ours {
        let parent = sdk.since.get(c.parent);
        if sdk.class(c.parent).is_none() {
            bad.push(format!("{}: there is no {}", c.name, c.parent));
            continue;
        }
        let up = format!("<init>({})V", c.init);
        if sdk.member(c.parent, &up).is_none() {
            bad.push(format!("{}: {} has no {}", c.name, c.parent, up));
        }
        for (m, all) in c.natives {
            n += 1;
            match sdk.member(c.parent, m) {
                None => bad.push(format!("{}: {} has no {}", c.name, c.parent, m)),
                Some((f, _)) if f & (STATIC | FINAL) != 0 || (f & 1 != 0) != *all => bad.push(format!("{}.{} does not fit {}'s (flags {:#x})", c.name, m, c.parent, f)),
                _ => {}
            }
        }
        let _ = parent;
    }
    for (file, src) in sources {
        for (line, call, text) in texts(src) {
            let (since, name) = match text.split_once(':') {
                Some((v, r)) if v.parse::<u32>().is_ok() => (v.parse().unwrap(), r),
                _ => (0, text.as_str()),
            };
            let mut say = |w: String| bad.push(format!("{}:{}: {}: {}", file, line, text, w));
            // a class by itself
            if call == "class" || call == "mine" {
                n += 1;
                let real = if call == "class" { name.to_string() } else { ours.iter().find(|c| c.name.rsplit('.').next() == Some(name)).map(|c| c.parent.to_string()).unwrap_or_default() };
                match sdk.class(&real) {
                    None => say("no such class".into()),
                    Some(_) => {
                        let s = sdk.since.get(&real).map_or(1, |s| s.0);
                        if s > OLDEST && since < s {
                            say(format!("only since Android version {}: write {}: in front", s, s));
                        }
                    }
                }
                continue;
            }
            let shaped = name.contains('/') && name.contains('.') && !name.contains(' ') && (name.contains('(') || name.contains(':'));
            let Some((_, gives, on_class)) = CALLS.iter().find(|c| c.0 == call) else {
                if shaped && name.starts_with(['a', 'j']) && name.contains("/") && name.contains(")") {
                    say(format!("not in a call this check knows ({})", call));
                }
                continue;
            };
            if !shaped {
                // (a call of the same name on something else)
                continue;
            }
            n += 1;
            let (class, m) = name.split_once('.').unwrap();
            match sdk.member(class, m) {
                None => say("there is no such thing in the SDK".into()),
                Some((f, s)) => {
                    let ret = if m.contains('(') { m.rsplit(')').next() } else { m.split(':').nth(1) }.unwrap_or("");
                    if !gives.contains(ret.chars().next().unwrap_or('?')) {
                        say(format!("gives {}, which {} does not take", ret, call));
                    }
                    if (f & STATIC != 0) != *on_class {
                        say(if *on_class { "is not static" } else { "is static" }.into());
                    }
                    // (protected ones only from the class that takes the parent's place)
                    if f & 1 == 0 && !call.starts_with("above") {
                        say("is not public".into());
                    }
                    if s > OLDEST && since < s {
                        say(format!("only since Android version {}: write {}: in front", s, s));
                    }
                }
            }
        }
    }
    (n, bad)
}

/// the app's own sources beside this program's
pub fn sources(dir: &Path) -> Vec<(String, String)> {
    let mut l: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
    l.sort();
    l.iter().map(|p| (p.file_name().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(p).unwrap_or_default())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sdk() -> Option<Sdk> {
        let s = Sdk::open(Path::new(r"D:\Android\Sdk\platforms\android-34"));
        if s.is_none() {
            println!("SKIPPED: no Android SDK on this PC, so the names of Java's classes in the app were not compared with it");
        }
        s
    }
    #[test]
    fn all_java_names_in_the_app_are_in_the_sdk() {
        let Some(sdk) = sdk() else { return };
        let ours = crate::dex::classes("app.vabrik.phone");
        let src = sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../src"));
        let (n, bad) = check(&sdk, &ours, &src);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        assert!(n > 150, "only {} names found: does the check still read the sources?", n);
    }
    #[test]
    fn mistakes_are_found() {
        let Some(sdk) = sdk() else { return };
        let try_ = |s: &str| check(&sdk, &[], &[("x.rs".into(), s.into())]).1;
        assert!(try_(r#"e.void(v, "android/view/View.setEnabled(Z)V", &[z(true)]); e.yes(v, "android/widget/EditText.requestFocus()Z", &[])"#).is_empty());
        for (wrong, why) in [
            (r#"e.void(v, "android/view/View.setEnabld(Z)V", &[])"#, "no such"),
            (r#"e.void(v, "android/view/View.setEnabled(I)V", &[])"#, "no such"),
            (r#"e.void(v, "android/view/View.requestFocus()Z", &[])"#, "does not take"),
            (r#"e.int(v, "android/view/View.getDefaultSize(II)I", &[])"#, "is static"),
            (r#"e.s_int("android/view/View.getHeight()I", &[])"#, "not static"),
            (r#"e.void(v, "android/view/View.onDetachedFromWindow()V", &[])"#, "not public"),
            (r#"e.obj(v, "android/view/View.getWindowInsetsController()Landroid/view/WindowInsetsController;", &[])"#, "write 30:"),
            (r#"e.class("android/view/Vew")"#, "no such class"),
            (r#"e.s_field("android/os/Build$VERSION.SDK_IN:I")"#, "no such"),
        ] {
            let got = try_(wrong);
            assert!(got.len() == 1 && got[0].contains(why), "{} -> {:?}", wrong, got);
        }
        assert!(try_(r#"e.obj(v, "30:android/view/View.getWindowInsetsController()Landroid/view/WindowInsetsController;", &[])"#).is_empty());
        // a class of ours whose native method takes nothing's place
        let c = Class { name: "x.Y".into(), parent: "android/app/Activity", init: "", natives: &[("onCreat(Landroid/os/Bundle;)V", false)] };
        assert_eq!(check(&sdk, &[c], &[]).1.len(), 1);
    }
    #[test]
    fn texts_are_found_in_their_calls() {
        let t = texts("a.void(o, \"x\", &[l(e.string(\"y\"))]); // \"no\"\n let c = '\"'; b(\"z\\\"\")");
        assert_eq!(t, [(1, "void".into(), "x".into()), (1, "string".into(), "y".into()), (2, "b".into(), "z\\\"".into())]);
    }
}
