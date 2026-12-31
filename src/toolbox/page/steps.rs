// What a visitor does on a page before it is looked at again, in one line ("press" of check_page): "Start; type Name = Ada; key Enter; hold
// Right 800; wait 2; at 200,300". So a model can fill in the form it built, or play the game, and read what happened. Real keys and real
// presses of the closed browser: what a page hears is what it would hear from a person.
use super::*;

/// how many at once, how long one may hold or wait, and all of them together
const MOST: usize = 12;
const ONE_MS: u64 = 5_000;
const ALL_MS: u64 = 12_000;
const KEYS: &str = "Enter, Space, Escape, Tab, Backspace, Delete, Up, Down, Left, Right, a letter or a digit";

#[derive(Debug, PartialEq, Clone)]
pub(super) struct Key {
    said: String,
    key: String,
    code: String,
    vk: u32,
    text: &'static str,
}
#[derive(Debug, PartialEq, Clone)]
pub(super) enum Step {
    /// what has these words on it
    Press(String),
    At(f64, f64),
    Type(String, String),
    /// how long it is held, in ms
    Key(Key, u64),
    Wait(u64),
}
fn key(name: &str) -> Option<Key> {
    let n = name.trim().to_lowercase();
    let k = |said: &str, key: &str, code: &str, vk: u32, text: &'static str| Some(Key { said: said.into(), key: key.into(), code: code.into(), vk, text });
    match n.strip_prefix("arrow").unwrap_or(&n).trim() {
        "enter" | "return" => k("Enter", "Enter", "Enter", 13, "\r"),
        "space" => k("Space", " ", "Space", 32, " "),
        "escape" | "esc" => k("Escape", "Escape", "Escape", 27, ""),
        "tab" => k("Tab", "Tab", "Tab", 9, ""),
        "backspace" => k("Backspace", "Backspace", "Backspace", 8, ""),
        "delete" => k("Delete", "Delete", "Delete", 46, ""),
        "left" => k("Left", "ArrowLeft", "ArrowLeft", 37, ""),
        "up" => k("Up", "ArrowUp", "ArrowUp", 38, ""),
        "right" => k("Right", "ArrowRight", "ArrowRight", 39, ""),
        "down" => k("Down", "ArrowDown", "ArrowDown", 40, ""),
        o => {
            let c = o.chars().next().filter(|c| c.is_ascii_alphanumeric() && o.len() == 1)?;
            // (every letter and digit once: a static text for each)
            const ALL: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
            let i = ALL.find(c)?;
            let up = c.to_ascii_uppercase();
            let code = if c.is_ascii_digit() { format!("Digit{}", c) } else { format!("Key{}", up) };
            k(&up.to_string(), o, &code, up as u32, &ALL[i..i + 1])
        }
    }
}
/// "800", "800 ms", "1.5 s" in ms; a number alone is `alone` ms each
fn time(s: &str, alone: f64) -> Option<u64> {
    let s = s.trim().to_lowercase();
    let (n, by) = if let Some(n) = s.strip_suffix("ms") { (n, 1.0) } else if let Some(n) = s.strip_suffix('s') { (n, 1000.0) } else { (s.as_str(), alone) };
    let v = n.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)? * by;
    Some(v as u64)
}
fn one(s: &str) -> Step {
    let (head, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a.to_lowercase(), b.trim())).unwrap_or((String::new(), ""));
    // (what is not quite one of these is the words of something to press: "Wait for me", "Key data")
    match head.as_str() {
        "type" => rest.split_once('=').filter(|(a, _)| !a.trim().is_empty()).map(|(a, b)| Step::Type(a.trim().into(), b.trim().into())),
        "key" => key(rest).map(|k| Step::Key(k, 60)),
        "hold" => rest.rsplit_once(char::is_whitespace).and_then(|(k, t)| {
            // ("hold Right 1.5 s" has its unit apart)
            let (k, t) = if ["s", "ms"].contains(&t.to_lowercase().as_str()) { k.trim().rsplit_once(char::is_whitespace).map(|(a, n)| (a, format!("{} {}", n, t)))? } else { (k, t.to_string()) };
            Some(Step::Key(key(k)?, time(&t, 1.0)?))
        }),
        "wait" => time(rest, 1000.0).map(Step::Wait),
        "at" => rest.split_once(',').and_then(|(x, y)| Some(Step::At(x.trim().parse().ok()?, y.trim().parse().ok()?))),
        _ => None,
    }
    .unwrap_or_else(|| Step::Press(s.into()))
}
pub(super) fn read(s: &str) -> Result<Vec<Step>, String> {
    let l: Vec<Step> = s.split(';').map(str::trim).filter(|s| !s.is_empty()).map(one).collect();
    if l.len() > MOST {
        return Err(format!("These are {} steps: at most {} at once. Do the first ones, look, then go on in a new check with the shortest way there.", l.len(), MOST));
    }
    let ms = |s: &Step| match s { Step::Key(_, ms) | Step::Wait(ms) => *ms, _ => 0 };
    if l.iter().any(|s| ms(s) > ONE_MS) || l.iter().map(ms).sum::<u64>() > ALL_MS {
        return Err(format!("That is too long: one key or wait may take {} s, all of them together {} s.", ONE_MS / 1000, ALL_MS / 1000));
    }
    Ok(l)
}
/// how long the steps take of themselves, in seconds
pub(super) fn secs(l: &[Step]) -> u64 {
    l.iter().map(|s| match s { Step::Key(_, ms) | Step::Wait(ms) => *ms, _ => 0 }).sum::<u64>().div_ceil(1000)
}
/// a point is one of the width it was seen at
pub(super) fn points(l: &[Step]) -> bool {
    l.iter().any(|s| matches!(s, Step::At(..)))
}
impl Step {
    /// "After ..."
    pub(super) fn said(&self) -> String {
        let long = |ms: &u64| format!("{} s", (*ms as f64 / 100.0).round() / 10.0);
        match self {
            Step::Press(w) => format!("pressing \"{}\"", code::one_line(w, 60)),
            Step::At(x, y) => format!("pressing at {},{}", x, y),
            Step::Type(f, t) => format!("typing \"{}\" into \"{}\"", code::one_line(t, 60), code::one_line(f, 40)),
            Step::Key(k, ms) if *ms <= 60 => format!("the key {}", k.said),
            Step::Key(k, ms) => format!("holding {} for {}", k.said, long(ms)),
            Step::Wait(ms) => format!("waiting {}", long(ms)),
        }
    }
}
/// the lines that were not there before
pub(super) fn fresh(was: &str, now: &str) -> String {
    let old: std::collections::HashSet<&str> = was.lines().map(str::trim).collect();
    let mut l: Vec<&str> = vec![];
    for x in now.lines().map(str::trim).filter(|x| !x.is_empty() && !old.contains(x)) {
        if !l.contains(&x) {
            l.push(x);
        }
    }
    code::one_line(&l.join(" / "), 240)
}

const NOW: &str = "[document.body?.innerText, document.documentElement.outerHTML.length, location.href, [...document.querySelectorAll('input,select,textarea,details,dialog')].map((e) => [e.value, e.checked, e.open]), scrollY, [...document.querySelectorAll('*')].slice(0, 3000).map((e) => e.getBoundingClientRect().height | 0)].map((v) => JSON.stringify(v)).join('|')";
/// what a visitor calls a field: its label, what stands in it while it is empty, its name
const FIELD: &str = r##"((w, t) => { const n = (s) => (s || "").toLowerCase().replace(/\s+/g, " ").trim(); w = n(w);
    const l = [...document.querySelectorAll("input:not([type=hidden]):not([type=checkbox]):not([type=radio]):not([type=button]):not([type=submit]):not([type=file]),textarea,select,[contenteditable=''],[contenteditable=true]")].filter((e) => { const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0; });
    const say = (e) => [...[...(e.labels || [])].map((x) => x.innerText), e.getAttribute("aria-label"), (e.getAttribute("aria-labelledby") || "").split(" ").map((i) => i && document.getElementById(i)?.innerText).join(" "), e.placeholder, e.name, e.id, e.title].map(n).filter(Boolean);
    const e = (w.startsWith("#") && l.find((e) => "#" + n(e.id) === w)) || l.find((e) => say(e).includes(w)) || l.find((e) => say(e).some((s) => s.startsWith(w))) || l.find((e) => say(e).some((s) => s.includes(w)));
    if (!e) return { there: l.map((e) => say(e)[0] || e.tagName.toLowerCase()).slice(0, 25).map((s) => s.slice(0, 40)) };
    e.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
    if (e.disabled || e.readOnly) return { no: "it cannot be changed now" };
    const tell = () => { for (const k of ["input", "change"]) e.dispatchEvent(new Event(k, { bubbles: true })); };
    if (e.tagName === "SELECT") { const o = [...e.options].find((o) => n(o.text) === n(t) || o.value === t) || [...e.options].find((o) => n(o.text).includes(n(t))); if (!o) return { no: "it has no such choice, only " + [...e.options].slice(0, 12).map((o) => o.text.trim()).join(", ") }; e.value = o.value; tell(); return {}; }
    if (["date", "time", "datetime-local", "month", "week", "range", "color"].includes(e.type)) { e.focus(); e.value = t; tell(); return e.value ? {} : { no: "it takes a " + e.type + " in another form" }; }
    e.focus(); if (e.select) e.select(); else getSelection().selectAllChildren(e); return { write: true }; })"##;

impl Window<'_> {
    /// do it as a visitor would. Back: did anything on the page change?
    pub(super) fn act(&mut self, s: &Step) -> Result<bool, String> {
        // (a drawing, such as a game's, is compared by what is seen)
        let drawn = self.run("!!document.querySelector('canvas,video')")? == json!(true);
        let was = (self.run(NOW)?, if drawn { self.shot()? } else { String::new() });
        match s {
            Step::Press(w) => {
                let (x, y) = self.find(w)?;
                self.point(x, y)?;
            }
            Step::At(x, y) => {
                let r = self.run(&format!("(() => {{ const y = {y}, h = innerHeight; if (y < scrollY || y > scrollY + h - 1) scrollTo({{ top: y - h / 2, behavior: 'instant' }}); return [scrollX, scrollY, innerWidth, document.documentElement.scrollHeight]; }})()"))?;
                let n = |i: usize| r[i].as_f64().unwrap_or(0.0);
                if *x < 0.0 || *y < 0.0 || *x > n(2) || *y > n(3) {
                    return Err(format!("{},{} is not on the page: it is {} px wide and {} px high.", x, y, n(2), n(3)));
                }
                self.point(x - n(0), y - n(1))?;
            }
            Step::Type(f, t) => {
                let r = self.run(&format!("{}({}, {})", FIELD, json!(f), json!(t)))?;
                if let Some(l) = r["there"].as_array() {
                    return Err(format!("There is no field called \"{}\". There is: {}.", code::one_line(f, 60), if l.is_empty() { "none".into() } else { names(l) }));
                }
                if let Some(no) = r["no"].as_str() {
                    return Err(format!("\"{}\" did not take \"{}\": {}.", code::one_line(f, 60), code::one_line(t, 60), code::one_line(no, 200)));
                }
                if r["write"] == json!(true) {
                    if t.is_empty() {
                        self.key(&key("backspace").unwrap(), 60)?;
                    } else {
                        self.call("Input.insertText", json!({"text": t}))?;
                    }
                }
            }
            Step::Key(k, ms) => self.key(k, *ms)?,
            Step::Wait(ms) => self.wait(Duration::from_millis(*ms))?,
        }
        self.wait(SETTLE + Duration::from_millis(200))?;
        Ok(self.run(NOW)? != was.0 || drawn && self.shot()? != was.1)
    }
    fn shot(&mut self) -> Result<String, String> {
        Ok(str_of(&self.call("Page.captureScreenshot", json!({"format": "jpeg", "quality": 60}))?, "data").to_string())
    }
    fn find(&mut self, words: &str) -> Result<(f64, f64), String> {
        let find = format!(
            r##"(() => {{ const w = {}.toLowerCase().replace(/\s+/g, " ").trim(), say = (e) => (e.innerText || e.value || e.getAttribute("aria-label") || e.title || e.querySelector("img")?.alt || "").toLowerCase().replace(/\s+/g, " ").trim();
            const l = [...document.querySelectorAll("a,button,input,select,textarea,summary,label,[role],[onclick],[tabindex]")].filter((e) => {{ const b = e.getBoundingClientRect(); return b.width > 0 && b.height > 0 && getComputedStyle(e).visibility === "visible"; }});
            const e = (w.startsWith("#") && document.querySelector(CSS.escape ? "#" + CSS.escape(w.slice(1)) : w)) || l.find((e) => say(e) === w) || l.find((e) => say(e).startsWith(w)) || l.find((e) => say(e).includes(w));
            if (!e) return {{ there: [...new Set(l.map(say).filter(Boolean))].slice(0, 25).map((s) => s.slice(0, 40)) }};
            e.scrollIntoView({{ block: "center", inline: "center", behavior: "instant" }}); const b = e.getBoundingClientRect(); return {{ x: b.left + b.width / 2, y: b.top + b.height / 2 }}; }})()"##,
            json!(words)
        );
        let r = self.run(&find)?;
        if let Some(l) = r["there"].as_array() {
            let keys = if ["key ", "hold "].iter().any(|k| words.to_lowercase().starts_with(k)) { format!(" Keys are {}.", KEYS) } else { String::new() };
            return Err(format!("There is nothing to press with the words \"{}\". There is: {}.{}", code::one_line(words, 60), names(l), keys));
        }
        Ok((r["x"].as_f64().unwrap_or(0.0), r["y"].as_f64().unwrap_or(0.0)))
    }
    fn point(&mut self, x: f64, y: f64) -> Result<(), String> {
        for (kind, n) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 1)] {
            self.call("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": if n == 0 { "none" } else { "left" }, "clickCount": n}))?;
        }
        Ok(())
    }
    /// a key goes down, stays down (and repeats, as a keyboard does) and comes up
    fn key(&mut self, k: &Key, ms: u64) -> Result<(), String> {
        let v = |kind: &str, again: bool| {
            let mut v = json!({"type": kind, "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk, "autoRepeat": again});
            if !k.text.is_empty() && kind == "keyDown" {
                v["text"] = json!(k.text);
            }
            v
        };
        let down = if k.text.is_empty() { "rawKeyDown" } else { "keyDown" };
        self.call("Input.dispatchKeyEvent", v(down, false))?;
        let (from, long) = (Instant::now(), Duration::from_millis(ms));
        while let Some(left) = long.checked_sub(from.elapsed()).filter(|d| !d.is_zero()) {
            self.wait(left.min(Duration::from_millis(50)))?;
            if from.elapsed() > Duration::from_millis(400) && from.elapsed() < long {
                self.call("Input.dispatchKeyEvent", v(down, true))?;
            }
        }
        self.call("Input.dispatchKeyEvent", v("keyUp", false)).map(|_| ())
    }
}
fn names(l: &[Value]) -> String {
    l.iter().filter_map(Value::as_str).map(|s| format!("\"{}\"", code::one_line(s, 40))).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_steps_is_read() {
        let l = read("Start; type Your name = Ada = L; key enter; hold ArrowRight 800; hold d 1.5 s; wait 2; at 200, 30.5;; Wait for me; Key data; type nothing").unwrap();
        let said: Vec<String> = l.iter().map(Step::said).collect();
        assert_eq!(said, ["pressing \"Start\"", "typing \"Ada = L\" into \"Your name\"", "the key Enter", "holding Right for 0.8 s", "holding D for 1.5 s", "waiting 2 s", "pressing at 200,30.5", "pressing \"Wait for me\"", "pressing \"Key data\"", "pressing \"type nothing\""]);
        assert!(points(&l) && secs(&l) == 5);
        // too many, or too long: said, never cut short in silence
        assert!(read(&"a;".repeat(13)).unwrap_err().starts_with("These are 13 steps") && read("wait 6").is_err() && read("wait 5; wait 5; wait 5").is_err() && read("").unwrap().is_empty());
        assert_eq!(key("7").map(|k| (k.code, k.vk, k.text)), Some(("Digit7".into(), 55, "7")));
        assert_eq!(fresh("Score 0\nMenu", "Score 1\nMenu\nWell done\nWell done"), "Score 1 / Well done");
    }
}
