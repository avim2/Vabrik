// What is new in this version: CHANGELOG.md, which is built in, so nothing is fetched for it. The window shows it once after an update
// (ui\newsui.rs), apart from the tutorial's cards about new things; the Updates page, /news and the other devices show it any time.
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::sync::LazyLock;

#[derive(Debug, PartialEq, Clone)]
pub struct Version {
    pub v: String,
    pub date: String,
    /// ("New" | "Better" | "Fixed", its lines)
    pub parts: Vec<(String, Vec<String>)>,
}
fn parse(t: &str) -> Vec<Version> {
    let mut o: Vec<Version> = vec![];
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(h) = l.strip_prefix("## ") {
            let (v, date) = h.split_once(", ").unwrap_or((h, ""));
            o.push(Version { v: v.into(), date: date.into(), parts: vec![] });
        } else if let Some(x) = o.last_mut() {
            match l.strip_prefix("- ") {
                // (`code` is for GitHub's page)
                Some(s) => x.parts.last_mut().map(|p| p.1.push(s.replace('`', ""))).unwrap_or(()),
                None => x.parts.push((l.into(), vec![])),
            }
        }
    }
    o
}
/// every version, the newest first
pub fn all() -> &'static [Version] {
    static ALL: LazyLock<Vec<Version>> = LazyLock::new(|| parse(include_str!("../CHANGELOG.md")));
    &ALL
}
fn number(v: &str) -> Vec<u64> {
    v.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}
/// what somebody has not seen who last saw `seen`; "": nothing is known of them, so this version alone
fn since(l: &[Version], seen: &str, now: &str) -> usize {
    if seen.is_empty() { l.iter().take(1).filter(|x| number(&x.v) <= number(now)).count() } else { l.iter().filter(|x| number(&x.v) > number(seen) && number(&x.v) <= number(now)).count() }
}

impl Shared {
    fn news_file(&self) -> std::path::PathBuf {
        self.cfg.state_dir.join("news.json")
    }
    /// how many versions are to be shown now, at the start. It counts as seen from here on. `used`: somebody worked with this Vabrik before
    pub fn news_due(&self, used: bool) -> usize {
        let now = crate::renew::VERSION;
        let mut s = read_json(&self.news_file()).filter(|v| v.is_object()).unwrap_or(json!({}));
        let seen = str_of(&s, "seen").to_string();
        if seen == now {
            return 0;
        }
        s["seen"] = json!(now);
        let kept = write_json(&self.news_file(), &s).is_ok();
        // (a new PC has nothing to compare with; and where it cannot be written down it would come at every start)
        if s["off"] == json!(true) || !kept || seen.is_empty() && !used { 0 } else { since(all(), &seen, now) }
    }
    pub fn news_off(&self, off: bool) {
        let mut s = read_json(&self.news_file()).filter(|v| v.is_object()).unwrap_or(json!({}));
        s["off"] = json!(off);
        let _ = write_json(&self.news_file(), &s);
    }
    pub fn news_is_off(&self) -> bool {
        read_json(&self.news_file()).is_some_and(|v| v["off"] == json!(true))
    }
    /// as a page of the phone and the terminal
    pub(crate) fn set_news(&self) -> Value {
        use crate::phoneset::{head, note};
        let mut l = vec![json!({"k": "switch", "key": "show", "t": "Show what is new after every update", "say": "On: a window on the PC lists what changed, once per update. Off: only this page does", "on": !self.news_is_off()})];
        for x in all() {
            l.push(head(&format!("{}, {}", x.v, x.date)));
            for (name, lines) in &x.parts {
                l.push(json!({"k": "card", "items": std::iter::once(note(name.as_str())).chain(lines.iter().map(|s| json!({"k": "line", "t": s, "say": "", "end": ""}))).collect::<Vec<_>>()}));
            }
        }
        json!({"title": "What's new", "items": l})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_version_is_told_about_first() {
        let l = all();
        assert_eq!(l[0].v, env!("CARGO_PKG_VERSION"), "CHANGELOG.md begins with the version in Cargo.toml");
        assert!(l.windows(2).all(|w| number(&w[0].v) > number(&w[1].v)));
        for x in l {
            assert!(!x.date.is_empty() && !x.parts.is_empty(), "{}", x.v);
            for (name, lines) in &x.parts {
                assert!(["New", "Better", "Fixed"].contains(&name.as_str()) && !lines.is_empty(), "{} {}", x.v, name);
                // (one short line each)
                assert!(lines.iter().all(|s| s.chars().count() <= 90 && !s.ends_with('.') && !s.contains(" \u{b7} ")), "{:?}", lines);
            }
        }
    }
    #[test]
    fn only_what_was_not_seen_is_shown() {
        let l = parse("# x\n\n## 0.3.0, today\n\nNew\n- a `b`\n\n## 0.2.10, before\n\nFixed\n- c\n\n## 0.2.9, long ago\n\nNew\n- d\n");
        assert_eq!(l[0].parts, [("New".to_string(), vec!["a b".to_string()])]);
        assert_eq!((since(&l, "0.2.9", "0.3.0"), since(&l, "0.2.10", "0.3.0"), since(&l, "0.3.0", "0.3.0"), since(&l, "", "0.3.0")), (2, 1, 0, 1));
        // (the version before came back: nothing about one that is not here)
        assert_eq!(since(&l, "0.3.0", "0.2.10"), 0);
    }
}
