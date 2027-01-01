// What fills a model's memory of a chat (its context), and making room in it: the panel behind the meter at the top right, the level
// at which older messages are summed up by themselves, and "Compact now".
// Only the total is a number of the model's maker. The parts are counted here in letters and scaled to that total; what is left over
// is what the owner never sees in the chat: the instructions and the descriptions of the tools.
use crate::core::Shared;
use crate::util::{group, now_ms, read_json, str_of, text_of, write_json, Config};
use vabrik_phone::steps;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

// ---------------------------------------------------------------- the owner's setting (state\context.json), for all chats
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Room {
    pub auto: bool,
    /// how full it may get, in percent
    pub at: u32,
    /// the owner set it; before that each program does as its maker wants
    pub chosen: bool,
}
pub const LEVELS: [u32; 6] = [40, 50, 60, 70, 80, 90];
impl Room {
    pub fn file(state: &Path) -> PathBuf {
        state.join("context.json")
    }
    pub fn load(state: &Path) -> Room {
        let v = read_json(&Self::file(state)).unwrap_or(Value::Null);
        let at = v["at"].as_u64().filter(|a| (30..=95).contains(a));
        Room { auto: v["auto"] != json!(false), at: at.unwrap_or(80) as u32, chosen: at.is_some() || v["auto"].is_boolean() }
    }
}
/// Pi's two numbers for a window: how many tokens stay free, and how many of the newest are kept word for word. Pi's own (16,384 and
/// 20,000) leave a small model nothing
pub fn numbers(window: u64, at: u32) -> (u64, u64) {
    let free = (window * (100 - at.min(95)) as u64 / 100).max((window / 5).min(6000)).min(window * 7 / 10);
    let keep = ((window - free) / 4).clamp(1000.min(window / 8), 20_000);
    (free, keep)
}
/// ... put into the settings of a Pi folder, for the model whose folder it is
pub fn pi_settings(cfg: &Config, card: &Value, dir: &Path) {
    let r = Room::load(&cfg.state_dir);
    let window = card["api"]["contextWindow"].as_u64().unwrap_or(131_072);
    let p = dir.join("settings.json");
    let was = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
    // (the owner's cap for one chat holds, whatever is set for all)
    let capped = card["cap"].is_u64();
    if !r.chosen && !capped && (window > 65_536 || was["compaction"].is_object()) {
        return;
    }
    let (free, keep) = numbers(window, r.at);
    let mut s = was.clone();
    s["compaction"] = json!({"enabled": r.auto || capped, "reserveTokens": free, "keepRecentTokens": keep});
    if s != was {
        let _ = write_json(&p, &s);
    }
}

// ---------------------------------------------------------------- the owner's cap for one chat
/// less than this is filled by the instructions and tools alone
pub fn least(maker: &str) -> u64 {
    if maker == "claude" { 40_000 } else { 16_000 }
}
/// the card as this chat has it: with less room, if the owner capped it below what the model holds
pub fn capped(card: &Value, cap: Option<u64>) -> Value {
    let mut c = card.clone();
    let full = c["api"]["contextWindow"].as_u64().unwrap_or(131_072);
    if let Some(n) = cap.filter(|n| *n > 0 && *n < full && c["api"].is_object()) {
        c["api"]["contextWindow"] = json!(n);
        c["cap"] = json!(n);
        if c["api"]["maxTokens"].as_u64().is_some_and(|m| m > n / 3) {
            c["api"]["maxTokens"] = json!(n / 3);
        }
    }
    c
}
/// the caps a panel offers for a model that holds `full`: up to four, none of them close to all of it
pub fn steps(maker: &str, full: u64) -> Vec<u64> {
    let l: Vec<u64> = [16_000, 32_000, 64_000, 100_000, 200_000, 300_000, 500_000].into_iter().filter(|n| *n >= least(maker) && *n * 10 <= full * 9).collect();
    l[l.len().saturating_sub(4)..].to_vec()
}
/// a number of tokens as people write it: 300k, 1.5m, 300,000, 300 000
pub fn tokens_of(w: &str) -> Option<u64> {
    let t: String = w.to_lowercase().replace("tokens", "").chars().filter(|c| !c.is_whitespace()).collect();
    let (n, by) = match t.strip_suffix(['k', 'm']) {
        Some(n) => (n, if t.ends_with('k') { 1e3 } else { 1e6 }),
        None => (t.as_str(), 1.0),
    };
    // (a point or a comma before three digits parts thousands, unless k or m follows)
    let n = if by == 1.0 { n.replace([',', '.'], "") } else { n.replace(',', ".") };
    let v: f64 = n.parse().ok().filter(|v: &f64| v.is_finite() && *v > 0.0)?;
    // (a bare small number means thousands: nobody caps a chat at 300 tokens)
    let v = if by == 1.0 && v < 2_000.0 { v * 1e3 } else { v * by };
    (v <= 1e8).then_some(v.round() as u64)
}
/// 300k, 1M
pub fn short_of(n: u64) -> String {
    if n >= 1_000_000 && n % 100_000 == 0 { format!("{}M", n as f64 / 1e6) } else if n % 1_000 == 0 { format!("{}k", n / 1_000) } else { crate::util::group(n) }
}

// ---------------------------------------------------------------- counting
const PICTURE: f64 = 1400.0;
fn tok(s: &str) -> f64 {
    // (letters of English or code: nearly 4 to a token; of other scripts fewer)
    let wide = s.chars().filter(|c| *c as u32 > 0x2e7f).count() as f64;
    (s.chars().count() as f64 - wide) / 3.7 + wide * 0.9
}
#[derive(Default)]
struct Part {
    key: &'static str,
    name: String,
    n: f64,
}
#[derive(Default)]
struct Sum {
    parts: Vec<Part>,
    big: Vec<(String, f64)>,
}
impl Sum {
    fn add(&mut self, key: &'static str, name: &str, n: f64) {
        match self.parts.iter_mut().find(|p| p.key == key && p.name == name) {
            Some(p) => p.n += n,
            None => self.parts.push(Part { key, name: name.into(), n }),
        }
    }
    fn all(&self) -> f64 {
        self.parts.iter().map(|p| p.n).sum()
    }
}
fn short(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > 60 { format!("{}\u{2026}", t.chars().take(60).collect::<String>().trim_end()) } else { t }
}
/// one message, put where it belongs. `calls`: what each tool call was for. `thinks`: earlier thinking stays with this model
fn message(s: &mut Sum, m: &Value, calls: &mut HashMap<String, (String, String)>, thinks: bool) {
    let pictures = m["content"].as_array().map(|a| a.iter().filter(|b| b["type"] == json!("image")).count()).unwrap_or(0) as f64;
    match str_of(m, "role") {
        "user" => {
            let t = text_of(&m["content"]);
            let (words, _) = crate::attach::split(&t);
            let (a, all) = (tok(words), tok(&t));
            s.add("you", "Your messages", a + 4.0);
            if all > a {
                s.add("files", "Files you added", all - a);
            }
            if a > 200.0 {
                s.big.push((format!("Your message: {}", short(words)), a));
            }
            if pictures > 0.0 {
                s.add("files", "Files you added", pictures * PICTURE);
            }
        }
        "assistant" => {
            let mut said = 0.0;
            for b in m["content"].as_array().into_iter().flatten() {
                match str_of(b, "type") {
                    "text" => said += tok(str_of(b, "text")),
                    "thinking" if thinks => s.add("thinking", "Its thinking", tok(str_of(b, "thinking"))),
                    "toolCall" => {
                        let name = str_of(b, "name");
                        let n = tok(&b["arguments"].to_string()) + 12.0;
                        s.add("calls", "What it asked its tools", n);
                        let line = steps::one(&steps::Did::of(name, &b["arguments"]));
                        if n > 400.0 {
                            s.big.push((short(&line), n));
                        }
                        calls.insert(str_of(b, "id").into(), (name.into(), line));
                    }
                    _ => {}
                }
            }
            if let Some(t) = m["content"].as_str() {
                said += tok(t);
            }
            s.add("answers", "Its answers", said);
            if said > 400.0 {
                s.big.push((format!("Its answer: {}", short(&text_of(&m["content"]))), said));
            }
        }
        "toolResult" => {
            let n = tok(&text_of(&m["content"])) + pictures * PICTURE + 4.0;
            let (name, line) = calls.get(str_of(m, "toolCallId")).cloned().unwrap_or_else(|| (str_of(m, "toolName").into(), str_of(m, "toolName").into()));
            s.add("tools", steps::sort(&name), n);
            s.big.push((short(&line), n));
        }
        "compactionSummary" => s.add("summary", "Summary of earlier messages", tok(str_of(m, "summary"))),
        _ => s.add("other", "Notes of Vabrik", tok(&text_of(&m["content"]))),
    }
}
/// what the maker counted for an answer: (all that went in, all with the answer)
fn used(m: &Value) -> Option<(f64, f64)> {
    let u = &m["usage"];
    let all = u["totalTokens"].as_f64().filter(|t| *t > 0.0)?;
    Some((all - u["output"].as_f64().unwrap_or(0.0), all))
}
/// the lines of a chat's file as {"total", "known", "parts", "big", "times"}: the biggest part first
pub fn count(lines: &[Value], thinks: bool) -> Value {
    let mut calls = HashMap::new();
    // what the model still has word for word: from the last time the chat was summed up
    let mut from = 0;
    let (mut times, mut sum, mut lost) = (0u64, None, false);
    for (i, o) in lines.iter().enumerate() {
        match str_of(o, "type") {
            "compaction" => {
                let keep = lines.iter().position(|x| x["id"].is_string() && x["id"] == o["firstKeptEntryId"]);
                (from, sum, lost) = (keep.filter(|k| *k < i).unwrap_or(i), Some(str_of(o, "summary").to_string()), false);
                times += 1;
            }
            // (a maker's own program did it and does not show what it kept)
            "made_room" => {
                (from, sum, lost) = (i, None, true);
                times += 1;
            }
            _ => {}
        }
    }
    let msgs = |r: std::ops::Range<usize>| lines[r].iter().filter(|o| o["type"] == json!("message") && o["message"].is_object()).map(|o| &o["message"]);
    // the first answer tells how much is there before anything was said
    let mut first = Sum::default();
    let mut c0 = HashMap::new();
    let mut setup = None;
    for m in msgs(0..lines.len()) {
        if let Some((input, _)) = used(m) {
            setup = Some((input - first.all()).max(0.0));
            break;
        }
        message(&mut first, m, &mut c0, thinks);
    }
    for m in msgs(0..from) {
        message(&mut Sum::default(), m, &mut calls, thinks);
    }
    let mut s = Sum::default();
    if let Some(t) = &sum {
        s.add("summary", "Summary of earlier messages", tok(t));
    }
    // the last answer whose size is known, and what came after it
    let (mut total, mut after) = (None, 0.0);
    // (the numbers from before it was summed up are those of the longer chat)
    let marks: Vec<usize> = (0..lines.len()).filter(|i| matches!(str_of(&lines[*i], "type"), "compaction" | "made_room")).collect();
    for i in from..lines.len() {
        let m = &lines[i]["message"];
        if lines[i]["type"] != json!("message") || !m.is_object() {
            continue;
        }
        let was = s.all();
        message(&mut s, m, &mut calls, thinks);
        match used(m).filter(|_| marks.last().is_none_or(|l| i > *l)) {
            Some((_, all)) => (total, after) = (Some(all), 0.0),
            None => after += s.all() - was,
        }
    }
    let said = s.all();
    let known = total.is_some();
    let all = total.map(|t| t + after).unwrap_or(said + setup.unwrap_or(0.0));
    let mut hidden = setup.unwrap_or(0.0).min(all);
    if lost {
        // what is neither said since nor there from the start is the summary
        let rest = (all - hidden - said).max(0.0);
        s.add("summary", "Summary of earlier messages", rest);
    }
    let said = s.all().max(1.0);
    let k = ((all - hidden) / said).clamp(0.4, 2.2).min(all / said);
    hidden = (all - said * k).max(0.0);
    let mut parts: Vec<Value> = s.parts.iter().filter(|p| p.n * k >= 1.0).map(|p| json!({"key": p.key, "name": p.name, "tokens": (p.n * k).round() as u64})).collect();
    if hidden >= 1.0 {
        parts.push(json!({"key": "setup", "name": "Instructions and tools", "tokens": hidden.round() as u64}));
    }
    parts.sort_by_key(|p| std::cmp::Reverse(p["tokens"].as_u64()));
    s.big.sort_by(|a, b| b.1.total_cmp(&a.1));
    let big: Vec<Value> = s.big.iter().take(6).filter(|b| b.1 * k > 100.0).map(|b| json!({"t": b.0, "tokens": (b.1 * k).round() as u64})).collect();
    json!({"total": all.round() as u64, "known": known, "parts": parts, "big": big, "times": times})
}

impl Shared {
    /// what fills the context of a chat, and what can be done about it
    pub fn context_view(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        let row = self.chat_row(id).ok_or("This chat has nothing in it yet.")?;
        let live = {
            let c = self.lock();
            c.by_sid.get(id).and_then(|l| c.lives.get(l)).map(|l| (l.ctx_window, l.streaming, l.card_id.clone(), l.label.clone(), l.kind.is_worker()))
        };
        let cap = self.lock().index["chats"][id]["cap"].as_u64();
        // the model that would answer, with all the room it has
        let whole = self.chat_pick(id).card.unwrap_or(Value::Null);
        let next = if live.is_none() { capped(&whole, cap) } else { Value::Null };
        let card = live.as_ref().and_then(|l| l.2.clone()).or_else(|| next["id"].as_str().map(String::from));
        let maker = crate::chats::provider(card.as_deref()).to_string();
        let mut v = count(&crate::chats::lines(Path::new(str_of(&row, "file"))), !crate::projects::is_cli_provider(&maker));
        let window = live.as_ref().map(|l| l.0).filter(|w| *w > 0).or_else(|| next["api"]["contextWindow"].as_u64()).unwrap_or(131_072);
        // (one at work was started before the cap)
        let window = cap.map_or(window, |n| window.min(n));
        let r = Room::load(&self.cfg.state_dir);
        v["window"] = json!(window);
        v["model"] = json!(live.as_ref().map(|l| l.3.clone()).unwrap_or_else(|| str_of(&next, "label").to_string()));
        v["maker"] = json!(maker);
        v["auto"] = json!(r.auto);
        v["at"] = json!(r.at);
        v["chosen"] = json!(r.chosen);
        // the programs of Codex and Gemini do it by themselves and take no orders about it
        v["can"] = json!(matches!(maker.as_str(), "local" | "claude" | crate::service::PROVIDER));
        // the owner's cap for this chat, below what its model holds
        let full = whole["api"]["contextWindow"].as_u64().unwrap_or(window).max(window);
        v["full"] = json!(full);
        v["cap"] = json!(cap.filter(|n| *n < full));
        v["steps"] = json!(steps(&maker, full));
        v["canCap"] = json!(v["can"] == json!(true) && row["research"] != json!(true) && !live.as_ref().is_some_and(|l| l.4));
        v["aside"] = json!(crate::aside::wanted(&self.cfg));
        v["suggest"] = json!(crate::suggest::wanted(&self.cfg));
        v["busy"] = json!(live.is_some_and(|l| l.1));
        Ok(v)
    }
    pub(crate) fn context_put(&self, f: impl FnOnce(&mut Value)) -> Result<(), String> {
        let p = Room::file(&self.cfg.state_dir);
        let mut v = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
        f(&mut v);
        write_json(&p, &v).map_err(|e| e.to_string())
    }
    /// what holds for every chat, for the Settings page (ui/settingsui.rs)
    pub fn chats_prefs(&self) -> Value {
        let r = Room::load(&self.cfg.state_dir);
        json!({"auto": r.auto, "at": r.at, "chosen": r.chosen, "aside": crate::aside::wanted(&self.cfg), "suggest": crate::suggest::wanted(&self.cfg)})
    }
    /// a message to a chat at work is answered at once (aside.rs)
    pub fn aside_set(&self, on: bool) -> Result<Value, String> {
        self.context_put(|v| v["aside"] = json!(on))?;
        Ok(json!({"aside": on}))
    }
    /// the owner's level, for every chat. A child that is idle starts anew with it at its next message
    pub fn context_set(self: &Arc<Self>, auto: bool, at: u32) -> Result<Value, String> {
        let at = at.clamp(30, 95);
        self.context_put(|v| (v["auto"], v["at"]) = (json!(auto), json!(at)))?;
        self.room_at.store(now_ms(), Ordering::SeqCst);
        self.close_idle();
        self.emit(json!({"t": "context_set", "auto": auto, "at": at}));
        Ok(json!({"auto": auto, "at": at}))
    }
    /// the most this chat may hold, in tokens; None: all that its model can. Never more than that: a local model's limit is what its setup
    /// on this PC allows, a company's is the company's
    pub fn context_cap(self: &Arc<Self>, id: &str, cap: Option<u64>) -> Result<Value, String> {
        let v = self.context_view(id)?;
        let (maker, name, full) = (str_of(&v, "maker"), str_of(&v, "model"), v["full"].as_u64().unwrap_or(0));
        if v["can"] != json!(true) {
            return Err(format!("{}'s program decides by itself how much it holds.", crate::projects::provider_name(maker)));
        }
        if v["canCap"] != json!(true) {
            return Err("Only a chat of your own can have a cap.".into());
        }
        if let Some(n) = cap {
            if n > full {
                return Err(format!("{} can hold {} tokens at most{}.", name, group(full), if maker == "local" { ", as it is set up on this PC" } else { "" }));
            }
            if n < least(maker) {
                return Err(format!("That is too little to work with. The least is {} tokens.", group(least(maker))));
            }
        }
        let cap = cap.filter(|n| *n < full);
        self.chat_put(id, |r| match cap {
            Some(n) => r["cap"] = json!(n),
            None => drop(r.as_object_mut().and_then(|o| o.remove("cap"))),
        });
        // its child starts anew with it at the next message; one at work when it is done. (One that answered this very moment
        // still writes: close_idle leaves it alone for a second and a half)
        self.cap_at.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), now_ms());
        let till = now_ms() + 2500;
        loop {
            self.close_idle();
            let waits = {
                let c = self.lock();
                c.by_sid.get(id).and_then(|l| c.lives.get(l)).is_some_and(|l| !l.streaming && l.pending.is_empty())
            };
            if !waits || now_ms() > till {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if v["known"] == json!(true) {
            self.emit(json!({"t": "ctx", "sid": id, "tokens": v["total"], "window": cap.unwrap_or(full)}));
        }
        self.context_view(id)
    }
    /// `/context 300k`, `/context off`
    pub fn context_words(self: &Arc<Self>, id: &str, words: &str) -> Result<Value, String> {
        let cap = match words.trim().to_lowercase().as_str() {
            "off" | "none" | "no" | "max" | "full" | "all" => None,
            w => Some(tokens_of(w).ok_or("Write a number of tokens, like /context 300k, or /context off.")?),
        };
        let v = self.context_cap(id, cap)?;
        let n = |k: &str| group(v[k].as_u64().unwrap_or(0));
        Ok(json!({"say": match v["cap"].as_u64() {
            Some(n) => format!("This chat holds {} tokens at most now. Older messages are summed up before that.", group(n)),
            None => format!("No cap: this chat may hold all {} tokens of its model.", n("full")),
        }}))
    }
    /// sum up the older messages of a chat now. `keep`: what the owner wants to stay in it, in their words
    pub fn session_compact(self: &Arc<Self>, id: &str, keep: &str) -> Result<Value, String> {
        let lid = self.ensure_live(id)?;
        let (busy, card) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("This chat's model has ended.")?;
            (l.streaming, l.card_id.clone())
        };
        if busy {
            return Err("This chat is at work. Compact it when the answer is there.".into());
        }
        match crate::chats::provider(card.as_deref()) {
            p @ ("gemini" | "codex" | "devin") => return Err(format!("{}'s program makes room by itself and takes no order about it.", crate::projects::provider_name(p))),
            "local" if !card.as_deref().is_some_and(|c| self.model_ready(c)) => return Err("The model of this chat is not loaded. Load it, or send a message, and compact it then.".into()),
            _ => {}
        }
        let keep = keep.trim();
        let mut a = json!({});
        if !keep.is_empty() {
            a["customInstructions"] = json!(keep.chars().take(2000).collect::<String>());
        }
        self.request(lid, "compact", a, 600_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(id: &str, m: Value) -> Value {
        json!({"type": "message", "id": id, "message": m})
    }
    fn said(id: &str, t: &str, input: u64, out: u64) -> Value {
        msg(id, json!({"role": "assistant", "content": [{"type": "text", "text": t}], "usage": {"input": input, "output": out, "totalTokens": input + out}}))
    }
    fn part(v: &Value, key: &str) -> u64 {
        v["parts"].as_array().unwrap().iter().filter(|p| p["key"] == json!(key)).map(|p| p["tokens"].as_u64().unwrap()).sum()
    }
    /// the owner's cap for one chat: how it is written, what it leaves, and that it is never more than the model holds
    #[test]
    fn a_cap_for_one_chat() {
        for (w, n) in [("300k", 300_000), ("1.5m", 1_500_000), ("1,5M", 1_500_000), ("300,000", 300_000), ("300 000 tokens", 300_000), ("64000", 64_000), ("200", 200_000), ("128K", 128_000)] {
            assert_eq!(tokens_of(w), Some(n), "{}", w);
        }
        assert!(["", "lots", "-5", "0", "1e99", "k", "300q"].iter().all(|w| tokens_of(w).is_none()));
        assert_eq!([short_of(300_000), short_of(1_000_000), short_of(131_072), short_of(1_500_000)], ["300k", "1M", "131,072", "1.5M"]);
        assert_eq!(steps("claude", 1_000_000), [100_000, 200_000, 300_000, 500_000]);
        assert_eq!((steps("claude", 200_000), steps("local", 131_072), steps("local", 16_384)), (vec![64_000, 100_000], vec![16_000, 32_000, 64_000, 100_000], vec![]));
        let card = json!({"id": "a", "api": {"contextWindow": 131_072, "maxTokens": 32_768}});
        let c = capped(&card, Some(48_000));
        assert_eq!((&c["api"]["contextWindow"], &c["api"]["maxTokens"], &c["cap"]), (&json!(48_000), &json!(16_000), &json!(48_000)));
        // (all it holds, or more: as it was)
        assert!(capped(&card, Some(131_072)) == card && capped(&card, Some(900_000)) == card && capped(&card, None) == card);
        // a cap holds although the owner switched the summing up off for all chats
        let d = std::env::temp_dir().join("od-context-cap");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(d.join("a"));
        let _ = std::fs::write(Room::file(&d), json!({"auto": false, "at": 80}).to_string());
        let cfg = Config { state_dir: d.clone(), ..Default::default() };
        let on = |k: &Value| {
            pi_settings(&cfg, k, &d.join("a"));
            read_json(&d.join("a").join("settings.json")).unwrap_or_default()["compaction"]["enabled"].clone()
        };
        assert_eq!((on(&card), on(&c)), (json!(false), json!(true)));
    }
    #[test]
    fn numbers_fit_every_window() {
        for w in [4096u64, 8192, 16_384, 32_768, 131_072, 200_000, 1_000_000] {
            for at in [30, 40, 60, 80, 95] {
                let (free, keep) = numbers(w, at);
                assert!(free < w && free + keep < w && keep > 0 && keep <= (w - free) / 2, "{} {} {} {}", w, at, free, keep);
            }
        }
        assert_eq!(numbers(131_072, 80), (26_214, 20_000));
    }
    #[test]
    fn the_parts_add_up_to_what_the_maker_counted() {
        let long = "word ".repeat(4000);
        let l = vec![
            json!({"type": "session", "id": "s"}),
            msg("a", json!({"role": "user", "content": "Read the file, please."})),
            msg("b", json!({"role": "assistant", "content": [{"type": "toolCall", "id": "t1", "name": "read", "arguments": {"path": "D:/x/big.rs"}}], "usage": {"input": 9000, "output": 40, "totalTokens": 9040}})),
            msg("c", json!({"role": "toolResult", "toolCallId": "t1", "toolName": "read", "content": [{"type": "text", "text": long}]})),
            said("d", "It is a big file.", 14_500, 10),
        ];
        let v = count(&l, true);
        let sum: u64 = v["parts"].as_array().unwrap().iter().map(|p| p["tokens"].as_u64().unwrap()).sum();
        assert!(v["total"] == json!(14_510) && v["known"] == json!(true) && sum.abs_diff(14_510) <= 4, "{}", v);
        assert!((8_800..9_100).contains(&part(&v, "setup")) && (5_000..5_700).contains(&part(&v, "tools")), "{}", v);
        assert!(v["big"][0]["t"] == json!("Read big.rs") && v["parts"][0]["key"] == json!("setup"), "{}", v);
        // a question that has no answer yet counts too
        let mut l2 = l.clone();
        l2.push(msg("e", json!({"role": "user", "content": "x".repeat(3700)})));
        assert_eq!(count(&l2, true)["total"], json!(14_510 + 1004));
        // Pi summed it up: the old file is gone from it, what was kept is not
        let mut p = l.clone();
        p.push(json!({"type": "compaction", "id": "f", "summary": "s".repeat(3700), "firstKeptEntryId": "d"}));
        let v = count(&p, true);
        assert!(v["times"] == json!(1) && v["known"] == json!(false) && part(&v, "tools") == 0 && part(&v, "summary") > 900 && part(&v, "setup") > 8_000, "{}", v);
        p.push(said("g", "Go on.", 10_200, 5));
        let v = count(&p, true);
        assert!(v["total"] == json!(10_205) && v["known"] == json!(true), "{}", v);
        // Claude's program did: what it kept is what is left over
        let mut c = l.clone();
        c.extend([json!({"type": "made_room"}), msg("h", json!({"role": "user", "content": "And now?"})), said("i", "Done.", 12_000, 4)]);
        let v = count(&c, false);
        assert!(v["total"] == json!(12_004) && (2_500..3_200).contains(&part(&v, "summary")) && part(&v, "tools") == 0, "{}", v);
        // nothing said yet
        assert_eq!(count(&[json!({"type": "session"})], true)["total"], json!(0));
    }
    #[test]
    fn a_small_model_gets_numbers_that_fit_and_the_owners_level_goes_to_all() {
        let d = std::env::temp_dir().join(format!("qd-room-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a")).unwrap();
        let mut cfg = Config::load(&|_| None);
        cfg.state_dir = d.clone();
        let get = || read_json(&d.join("a").join("settings.json")).unwrap_or(Value::Null)["compaction"].clone();
        pi_settings(&cfg, &json!({"api": {"contextWindow": 131_072}}), &d.join("a"));
        assert!(get().is_null(), "Pi's own numbers are good for a large one");
        pi_settings(&cfg, &json!({"api": {"contextWindow": 16_384}}), &d.join("a"));
        assert!(get()["enabled"] == json!(true) && get()["reserveTokens"].as_u64().unwrap() < 5000, "{}", get());
        write_json(&Room::file(&d), &json!({"auto": false, "at": 60})).unwrap();
        pi_settings(&cfg, &json!({"api": {"contextWindow": 131_072}}), &d.join("a"));
        assert!(get() == json!({"enabled": false, "reserveTokens": 52_428, "keepRecentTokens": 19_661}), "{}", get());
        let _ = std::fs::remove_dir_all(&d);
    }
}
