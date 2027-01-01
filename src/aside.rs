// An answer while a model is at work. Since 31 Dec
// 2026 the model that works answers itself, from all it knows ("the chats you send me when im messaging you while you work absolutely
// take from the context, but sidebar chat like this apparently does not"): the message goes in at its next step (queue.rs), and a
// step that would take long makes room for it: a team is not waited for (abreast.rs), a command goes on beside the model (steer.mjs,
// served.mjs, toolbox.ts). Only when it has not heard the owner after a while (it thinks for long, a card waits, Gemini's own long
// commands), or cannot be told in the middle, the same model is asked a second time, apart from its work: it gets what happened in the
// chat so far, what runs now, and the owner's words, has no tools, and answers in a few lines. The work goes on undisturbed.
//   written while it works   the answer from beside says first what becomes of the message: only asked (it is settled and leaves the
//                            queue), changes the work (the model takes it in at its next step), or something for later (it stays, and
//                            goes when this is done)
//   /btw                     only the answer; the model at work never hears of it
// The model at work hears of the first kind with the owner's next message: what was asked and answered goes in front of it, unseen
// (shorts.rs).
// It goes to the chat's own model and to no other, through the same check before anything leaves this PC (egress.rs). What was asked
// and answered is kept with the chat's record, not in its file. "got", "off", "told": what became of the message since then.
use crate::core::{truthy, Live, LiveKind, Shared};
use crate::projects::one_line;
use crate::util::*;
use vabrik_phone::steps;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

const KEEP: usize = 40;
/// how long the model has to hear a message before it is answered from beside its work
pub(crate) static LATE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(20_000);
/// what stands in front of a message that comes in the middle of the work
pub(crate) const MEANWHILE: &str = "The owner wrote the message below while you are at work. Answer it first, as ordinary text (what you only think does not reach them), in a few plain sentences and in its language: a question from what you know by now, anything else by saying what you will do about it. Then carry on with your work in this same turn, from where you are. Do not end the turn with the answer while work is left.\n";
/// was this message answered from beside the work already?
pub(crate) fn answered(l: &Value, qid: &str) -> bool {
    l.as_array().into_iter().flatten().any(|a| a["a"].is_string() && a["off"].is_null() && str_of(a, "qid") == qid)
}
const HOW: &str = "The owner writes to you while you are at work in a chat. You answer on the side: your work goes on meanwhile, you have no tools here, and nothing you say here changes it. Below is what happened so far, what runs at this moment, and the owner's message.\n\
Write first one line with one of these words, alone:\n\
ASKED - they only ask something, and your answer settles it\n\
CHANGE - they want the present work done differently, stopped or added to\n\
LATER - they want something done that can wait until the present work is done\n\
Then answer in at most 100 words, in the language of the message, plainly, as yourself. Asked how far you are: what is done, what runs now and since when, what is still to come. Say only what the record shows; what it does not show, say you do not know. For CHANGE and LATER say in one sentence that you will get to it, and promise nothing else: you get the message by itself.";

/// is a message answered at once while its chat is at work? The owner's switch, in state\context.json beside the level (context.rs)
pub fn wanted(cfg: &Config) -> bool {
    read_json(&crate::context::Room::file(&cfg.state_dir)).unwrap_or(Value::Null)["aside"].as_bool().unwrap_or(!cfg.test_mode)
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Then {
    Asked,
    Change,
    Later,
}
/// the first line says what becomes of the message; without it the message stays where it is
fn parts(t: &str) -> (Then, String) {
    let t = t.trim();
    // (some models think aloud first)
    let t = t.rsplit_once("</think>").map(|x| x.1).unwrap_or(t).trim();
    let (head, rest) = t.split_once('\n').unwrap_or((t, ""));
    let w: String = head.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    match w.as_str() {
        "ASKED" => (Then::Asked, rest.trim().into()),
        "CHANGE" => (Then::Change, rest.trim().into()),
        "LATER" => (Then::Later, rest.trim().into()),
        _ => {
            // (the word and the answer on one line)
            for (k, th) in [("ASKED", Then::Asked), ("CHANGE", Then::Change), ("LATER", Then::Later)] {
                if let Some(r) = t.strip_prefix(k).filter(|r| r.starts_with([' ', ':', '-', '.', '\u{2013}'])) {
                    return (th, r.trim_start_matches([' ', ':', '-', '.', '\u{2013}']).trim().into());
                }
            }
            (Then::Later, t.into())
        }
    }
}
/// the message that an answer was about is with the model now ("got"), or the owner took it back ("off"). What to show anew
pub(crate) fn became(c: &mut crate::core::Core, id: &str, qid: &str, what: &str) -> Option<Value> {
    let l = c.index.get_mut("chats")?.get_mut(id)?.get_mut("asides")?.as_array_mut()?;
    let a = l.iter_mut().rev().find(|a| !qid.is_empty() && str_of(a, "qid") == qid)?;
    a[what] = json!(now_ms());
    Some(a.clone())
}
/// of what was said on the side, what the model has not heard of yet: (what it is, the owner's words, the answer). An answer about
/// the very message it goes in front of does not say that one again
fn news(a: &Value) -> bool {
    a["a"].is_string() && a["told"].is_null() && a["btw"].is_null() && a["off"].is_null() && a["qid"].is_string()
}
pub(crate) fn told_of(l: &Value, message: &str) -> Vec<(&'static str, String, String)> {
    let l: Vec<&Value> = l.as_array().into_iter().flatten().filter(|a| news(a)).collect();
    l[l.len().saturating_sub(8)..]
        .iter()
        .map(|a| {
            let same = str_of(a, "q").trim() == message.trim();
            let what = if same {
                "The message below was answered at once, beside the work, by the same model asked a second time without tools. It said:"
            } else {
                "While the work went on, the owner asked this, and the same model, asked a second time without tools, answered beside the work. The owner has read it:"
            };
            (what, if same { String::new() } else { cut(str_of(a, "q"), 1500) }, cut(str_of(a, "a"), 1500))
        })
        .collect()
}
/// ... and that it has heard of it now, with a message that was put together at `from`
pub(crate) fn told(c: &mut crate::core::Core, id: &str, from: u64) -> Vec<Value> {
    let Some(l) = c.index.get_mut("chats").and_then(|c| c.get_mut(id)).and_then(|c| c.get_mut("asides")).and_then(|l| l.as_array_mut()) else { return vec![] };
    let l = l.iter_mut().filter(|a| news(a) && a["at"].as_u64().is_some_and(|t| t <= from));
    l.map(|a| {
        a["told"] = json!(true);
        a.clone()
    })
    .collect()
}
fn cut(t: &str, n: usize) -> String {
    let t = t.trim();
    if t.chars().count() <= n { t.into() } else { format!("{} [...]", t.chars().take(n).collect::<String>().trim_end()) }
}
/// the end of something: a command's last lines say the most
fn tail(t: &str, n: usize) -> String {
    let t = t.trim();
    let have = t.chars().count();
    if have <= n { t.into() } else { format!("[...] {}", t.chars().skip(have - n).collect::<String>().trim_start()) }
}
/// what happened in the chat, as text of at most `room` letters: its newest part, and always the owner's last words
fn record(msgs: &[Value], room: usize) -> String {
    let mut out: Vec<String> = vec![];
    let (mut have, mut results, mut asked) = (0, 0, false);
    for m in msgs.iter().rev() {
        let t = match str_of(m, "role") {
            "user" => {
                asked = true;
                format!("OWNER: {}", cut(crate::attach::split(&text_of(&m["content"])).0, 2000))
            }
            "assistant" => {
                let l = m["content"].as_array().into_iter().flatten().filter_map(|b| match str_of(b, "type") {
                    "text" if !str_of(b, "text").trim().is_empty() => Some(format!("YOU: {}", cut(str_of(b, "text"), 1500))),
                    "toolCall" => {
                        let n = str_of(b, "name");
                        Some(format!("YOUR STEP: {} ({})", steps::one(&steps::Did::of(n, &b["arguments"])), cut(&b["arguments"].to_string(), 300)))
                    }
                    _ => None,
                });
                l.collect::<Vec<_>>().join("\n")
            }
            "toolResult" => {
                results += 1;
                format!("RESULT{}: {}", if truthy(&m["isError"]) { " (failed)" } else { "" }, tail(&text_of(&m["content"]), if results <= 2 { 1500 } else { 200 }))
            }
            "compactionSummary" => format!("SUMMARY OF EARLIER: {}", cut(str_of(m, "summary"), 2500)),
            _ => continue,
        };
        if t.is_empty() {
            continue;
        }
        have += t.chars().count();
        if have > room && !out.is_empty() {
            // the question all this answers is never left out
            if !asked {
                if let Some(u) = msgs.iter().rev().find(|m| m["role"] == json!("user")) {
                    out.push(format!("(steps left out here)\nOWNER: {}", cut(crate::attach::split(&text_of(&u["content"])).0, 2000)));
                }
            }
            break;
        }
        out.push(t);
    }
    out.reverse();
    out.join("\n\n")
}
/// the steps that run at this moment: called, and without a result
fn running(msgs: &[Value]) -> Vec<(String, u64, String)> {
    let done: Vec<&Value> = msgs.iter().rev().take(60).filter(|m| m["role"] == json!("toolResult")).map(|m| &m["toolCallId"]).collect();
    let Some(m) = msgs.iter().rev().find(|m| m["role"] != json!("toolResult")).filter(|m| m["role"] == json!("assistant")) else { return vec![] };
    let l = m["content"].as_array().into_iter().flatten().filter(|b| b["type"] == json!("toolCall") && !done.contains(&&b["id"]));
    l.map(|b| {
        let n = str_of(b, "name");
        (str_of(b, "id").to_string(), m["timestamp"].as_u64().unwrap_or(0), steps::one(&steps::Did::of(n, &b["arguments"])))
    })
    .collect()
}
fn since(ms: u64) -> String {
    let s = ms / 1000;
    if s < 90 { format!("{} s", s) } else if s < 5400 { format!("{} min", (s + 30) / 60) } else { format!("{} h {} min", s / 3600, s % 3600 / 60) }
}

/// one question to an OpenAI-style server on this PC or in its network (http), answered as a whole
/// where a card's server answers, and what the model is called there
pub(crate) fn server_of(k: &Value) -> (String, String) {
    let base = if k["kind"] == json!("endpoint") { str_of(&k["endpoint"], "baseUrl").trim_end_matches('/').to_string() } else { format!("http://127.0.0.1:{}/v1", k["server"]["port"]) };
    (base, str_of(&k["api"], "modelId").to_string())
}
pub(crate) fn ask_server(base: &str, model: &str, system: &str, text: &str, most: u32, wait: Duration) -> Result<String, String> {
    use std::net::{TcpStream, ToSocketAddrs};
    let u = url::Url::parse(&format!("{}/chat/completions", base.trim_end_matches('/'))).map_err(|e| e.to_string())?;
    if u.scheme() != "http" {
        return Err("This model's server takes no question on the side.".into());
    }
    let host = u.host_str().unwrap_or("").to_string();
    let port = u.port_or_known_default().unwrap_or(80);
    let body = json!({"model": model, "stream": false, "max_tokens": most, "temperature": 0.3, "chat_template_kwargs": {"enable_thinking": false},
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": text}]})
    .to_string();
    let gone = |e: std::io::Error| format!("The model did not answer: {}", e);
    let to = (host.trim_matches(['[', ']']), port).to_socket_addrs().map_err(gone)?.next().ok_or("The model's server is not there.")?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(5)).map_err(gone)?;
    s.set_read_timeout(Some(wait)).map_err(gone)?;
    s.set_write_timeout(Some(Duration::from_secs(10))).map_err(gone)?;
    let head = format!("POST {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nContent-Type: application/json\r\nAuthorization: Bearer local-dummy\r\nContent-Length: {}\r\n\r\n", u.path(), host, port, body.len());
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(body.as_bytes())).map_err(gone)?;
    let mut all = vec![];
    s.take(4 << 20).read_to_end(&mut all).map_err(gone)?;
    let (code, b) = answer_of(&all).ok_or("The model's server gave no answer.")?;
    let v: Value = serde_json::from_slice(&b).map_err(|_| format!("The model's server answered {}.", code))?;
    let t = v["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
    if code != 200 || t.is_empty() {
        return Err(v["error"]["message"].as_str().map(|e| one_line(e, 200)).unwrap_or("The model gave no answer.".into()));
    }
    Ok(t)
}
/// status and body of an HTTP answer, also of one that comes in pieces
fn answer_of(all: &[u8]) -> Option<(u16, Vec<u8>)> {
    let at = all.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&all[..at]).to_lowercase();
    let code = head.split(' ').nth(1)?.parse().ok()?;
    let mut b = &all[at + 4..];
    if !head.contains("transfer-encoding: chunked") {
        return Some((code, b.to_vec()));
    }
    let mut out = vec![];
    loop {
        let e = b.windows(2).position(|w| w == b"\r\n")?;
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..e]).split(';').next()?.trim(), 16).ok()?;
        if n == 0 {
            return Some((code, out));
        }
        out.extend_from_slice(b.get(e + 2..e + 2 + n)?);
        b = b.get(e + 4 + n..)?;
    }
}

impl Shared {
    /// can this chat's model be asked on the side: its live child, or why not
    fn aside_can(&self, id: &str) -> Result<(u64, String, String), String> {
        let c = self.lock();
        let l = c.by_sid.get(id).and_then(|x| c.lives.get(x).map(|l| (*x, l)));
        let at_work = |l: &Live| l.streaming || !l.pending.is_empty();
        let Some((lid, l)) = l.filter(|(_, l)| at_work(l)) else { return Err("The model is not working in this chat now. Just write your message.".into()) };
        let card = l.card_id.clone().unwrap_or_default();
        match crate::chats::provider(Some(&card)) {
            _ if l.kind == LiveKind::Research || l.remote.is_some() => Err("This chat cannot answer side questions. Your message is sent when the model is done.".into()),
            p => Ok((lid, p.to_string(), card)),
        }
    }
    /// what the model is told of its own work, and the owner's words
    fn aside_text(&self, id: &str, words: &str, window: u64) -> String {
        let row = self.chat_row(id).unwrap_or(Value::Null);
        let msgs = crate::chats::file_msgs(std::path::Path::new(str_of(&row, "file")));
        let (began, now) = {
            let c = self.lock();
            let l = c.by_sid.get(id).and_then(|l| c.lives.get(l));
            (l.map_or(0, |l| l.turn_at), l.and_then(|l| l.tool_now.clone()))
        };
        let t = now_ms();
        let mut at = format!("You have been at this for {}.", since(t.saturating_sub(began)));
        for (tid, from, what) in running(&msgs) {
            at.push_str(&format!("\nRunning now, for {}: {}", since(t.saturating_sub(from.max(began))), what));
            if let Some((_, how)) = now.as_ref().filter(|n| n.0 == tid && !n.1.is_empty()) {
                at.push_str(&format!(" ({})", how));
            }
        }
        let team: Vec<String> = row["subs"].as_array().into_iter().flatten().filter(|s| matches!(str_of(s, "status"), "working" | "queued" | "waiting")).map(|s| format!("- {} (on {}): {} ({})", str_of(s, "role"), s["model"]["label"].as_str().or(s["model"]["id"].as_str()).unwrap_or("its model"), one_line(str_of(s, "title"), 160), str_of(s, "status"))).collect();
        if !team.is_empty() {
            at.push_str(&format!("\nYour team at work:\n{}", team.join("\n")));
        }
        if !self.lock().index["chats"][id]["waiting"].is_null() || row["status"] == json!("waiting") {
            at.push_str("\nIt waits for the owner's answer to a card.");
        }
        let room = ((window as usize * 4) / 10 * 3).clamp(3000, 20_000);
        format!("# What happened in the chat\n\n{}\n\n# At this moment\n\n{}\n\n# The owner's message now\n\n{}", record(&msgs, room), at, words)
    }
    fn aside_run(self: &Arc<Self>, id: &str, words: &str) -> Result<(Then, String), String> {
        let (lid, maker, card) = self.aside_can(id)?;
        let k = self.local_card(&card);
        if k.as_ref().is_some_and(crate::pictures::draws) {
            return Err("A picture model answers no questions.".into());
        }
        // (Gemini's program takes the words as an argument, which has room for less)
        let window = if maker == "gemini" { 10_000 } else { self.lock().lives.get(&lid).map_or(131_072, |l| l.ctx_window) };
        let text = self.aside_text(id, words, window);
        let t = if maker == "local" {
            let k = k.ok_or("This chat's model is not there any more.")?;
            let (base, model) = server_of(&k);
            ask_server(&base, &model, HOW, &text, 500, Duration::from_secs(300))?
        } else if maker == crate::service::PROVIDER {
            self.service_ask(lid, card.split_once(':').map_or("", |c| c.1), HOW, &text)?
        } else if maker == "gemini" {
            self.gemini_ask(lid, &card, HOW, &text)?
        } else {
            let r = self.request(lid, "aside", json!({"system": HOW, "text": text}), 180_000)?;
            r["data"]["text"].as_str().unwrap_or("").to_string()
        };
        let (then, said) = parts(&t);
        if said.is_empty() {
            return Err("The model gave no answer.".into());
        }
        Ok((then, said.chars().take(4000).collect()))
    }
    pub(crate) fn aside_say(&self, id: &str, a: &Value) {
        let mut e = a.clone();
        e["t"] = json!("aside");
        e["sid"] = json!(id);
        self.emit(e);
    }
    /// ask on the side. `qid`: the message that waits in the queue; None: /btw. Empty words: how far is it?
    pub fn aside(self: &Arc<Self>, id: &str, words: &str, qid: Option<&str>) -> Result<Value, String> {
        self.aside_can(id)?;
        let words = if words.trim().is_empty() { "How far are you?" } else { words.trim() }.to_string();
        let mut a = json!({"id": format!("a{}", rand_hex(6)), "q": words, "at": now_ms()});
        if let Some(q) = qid {
            a["qid"] = json!(q);
        } else {
            a["btw"] = json!(true);
            self.aside_say(id, &a);
        }
        let (me, id, qid, mut a) = (self.clone(), id.to_string(), qid.map(String::from), a.clone());
        let out = a.clone();
        std::thread::spawn(move || {
            let r = me.aside_run(&id, &words);
            match (r, &qid) {
                (Err(e), None) => {
                    a["error"] = json!(e);
                    me.aside_say(&id, &a);
                }
                // (the message waits as it did before: nothing is lost, and nothing needs to be said)
                (Err(e), Some(_)) => dlog(&format!("aside: {}", e)),
                (Ok((then, said)), _) => me.aside_settle(&id, a, qid.as_deref(), then, &said),
            }
        });
        Ok(out)
    }
    /// what the answer makes of the message
    fn aside_settle(self: &Arc<Self>, id: &str, mut a: Value, qid: Option<&str>, then: Then, said: &str) {
        let there = |c: &crate::core::Core, q: &str| c.index["chats"][id]["queue"].as_array().is_some_and(|l| l.iter().any(|m| m["id"] == json!(q) && !m["now"].is_string()));
        // the owner sent it, changed it or took it away meanwhile, or the work is done: then the answer is no news
        // (nor is one for a chat that was deleted: it would come back as an empty row)
        if qid.is_some_and(|q| !there(&self.lock(), q)) || self.row_of(id).is_none() {
            return;
        }
        a["a"] = json!(said);
        a["at"] = json!(now_ms());
        match (qid, then) {
            (Some(q), Then::Asked) => {
                let _ = self.queue_take(id, q);
            }
            (Some(q), Then::Change) => {
                // the model takes it in at its next step, with the answer it was given already. Where its program cannot do that,
                // it would have to be stopped: that is the owner's to say
                let steers = {
                    let c = self.lock();
                    let m = c.index["chats"][id]["queue"].as_array().and_then(|l| l.iter().find(|m| m["id"] == json!(q)).cloned());
                    m.is_some_and(|m| crate::queue::goes_in(&c, id, &m))
                };
                a["then"] = json!(if steers { "in" } else { "stop" });
                if steers {
                    self.aside_keep(id, &a);
                    let _ = self.queue_now(id, q);
                    return;
                }
            }
            (Some(_), Then::Later) => a["then"] = json!("later"),
            _ => {}
        }
        self.aside_keep(id, &a);
    }
    /// a message is on its way into the model. When it has not been heard after a while, it is answered from beside the work and taken
    /// back; what the model hears in the last moment is its own to answer
    pub(crate) fn aside_late(self: &Arc<Self>, id: &str, words: &str, qid: &str) {
        let (me, id, words, qid) = (self.clone(), id.to_string(), words.trim().to_string(), qid.to_string());
        std::thread::spawn(move || {
            let on = || me.lock().index["chats"][&id]["queue"].as_array().is_some_and(|l| l.iter().any(|m| str_of(m, "id") == qid && m["now"] == json!("in")));
            let end = now_ms() + LATE_MS.load(std::sync::atomic::Ordering::Relaxed);
            // (while a card waits for the owner the model hears nothing at all)
            let card = || me.chat_row(&id).is_some_and(|r| r["status"] == json!("waiting"));
            while on() && now_ms() < end && !card() {
                std::thread::sleep(Duration::from_millis(200));
            }
            if !on() || !me.queue_off(&id, &qid, true) {
                return;
            }
            match me.aside_run(&id, &words) {
                Err(e) => dlog(&format!("aside: {}", e)),
                Ok((then, said)) => {
                    if on() && me.queue_off(&id, &qid, false) {
                        me.aside_settle(&id, json!({"id": format!("a{}", rand_hex(6)), "q": words, "at": now_ms(), "qid": qid}), Some(&qid), then, &said);
                    }
                }
            }
        });
    }
    /// it stays with the chat's record, and is in sight at once
    pub(crate) fn aside_keep(&self, id: &str, a: &Value) {
        {
            let mut c = self.lock();
            let l = &mut c.index["chats"][id]["asides"];
            if !l.is_array() {
                *l = json!([]);
            }
            if let Some(l) = l.as_array_mut() {
                l.push(a.clone());
                let n = l.len().saturating_sub(KEEP);
                l.drain(..n);
            }
            self.save_index(&c);
        }
        self.aside_say(id, a);
    }
    /// the chat goes back to before `at`: what was asked beside it since then goes along
    pub(crate) fn asides_take(&self, id: &str, at: u64) -> Vec<Value> {
        let mut c = self.lock();
        let Some(l) = c.index["chats"][id]["asides"].as_array_mut() else { return vec![] };
        let (keep, gone) = std::mem::take(l).into_iter().partition(|a| a["at"].as_u64().unwrap_or(0) < at);
        *l = keep;
        self.save_index(&c);
        gone
    }
    pub(crate) fn asides_return(&self, id: &str, gone: &Value) {
        let mut c = self.lock();
        if let (Some(l), Some(g)) = (c.index["chats"][id]["asides"].as_array_mut(), gone.as_array()) {
            l.extend(g.iter().cloned());
            self.save_index(&c);
        }
    }
    /// ... into the history of the chat, each where it was said
    pub(crate) fn asides_into(&self, id: &str, h: &mut Vec<Value>) {
        for a in self.lock().index["chats"][id]["asides"].as_array().into_iter().flatten() {
            let mut e = a.clone();
            e["role"] = json!("aside");
            let t = a["at"].as_u64().unwrap_or(0);
            let at = h.iter().position(|m| m["at"].as_u64().is_some_and(|x| x > t)).unwrap_or(h.len());
            h.insert(at, e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_first_word_says_what_becomes_of_the_message() {
        assert_eq!(parts("ASKED\nHalf of it."), (Then::Asked, "Half of it.".into()));
        assert_eq!(parts("**CHANGE**\n\nI will use blue."), (Then::Change, "I will use blue.".into()));
        assert_eq!(parts("LATER - I will do it."), (Then::Later, "I will do it.".into()));
        assert_eq!(parts("<think>hm\nASKED</think>\nASKED\nYes."), (Then::Asked, "Yes.".into()));
        // without the word the message stays where it is
        assert_eq!(parts("Half of it is done."), (Then::Later, "Half of it is done.".into()));
        assert_eq!(parts("ASKEDNESS is no word"), (Then::Later, "ASKEDNESS is no word".into()));
    }
    #[test]
    fn it_is_told_what_happened_and_what_runs() {
        let call = |id: &str, cmd: &str| json!({"role": "assistant", "timestamp": 5000, "content": [{"type": "toolCall", "id": id, "name": "bash", "arguments": {"command": cmd}}]});
        let mut m = vec![json!({"role": "user", "content": "Fetch the big file, then unpack it."})];
        for i in 0..200 {
            m.push(call(&format!("c{}", i), &format!("echo step {}", i)));
            m.push(json!({"role": "toolResult", "toolCallId": format!("c{}", i), "content": [{"type": "text", "text": "x".repeat(900)}]}));
        }
        assert!(running(&m).is_empty());
        m.push(call("last", "curl -O https://example.org/big.zip"));
        let r = running(&m);
        assert!(r.len() == 1 && r[0].0 == "last" && r[0].1 == 5000, "{:?}", r);
        let t = record(&m, 4000);
        assert!(t.starts_with("(steps left out here)\nOWNER: Fetch the big file") && t.contains("big.zip") && t.chars().count() < 7000, "{}", t);
        assert!(record(&m[..1], 4000) == "OWNER: Fetch the big file, then unpack it.");
        assert_eq!((since(4_000), since(600_000), since(7_500_000)), ("4 s".into(), "10 min".into(), "2 h 5 min".into()));
    }
    #[test]
    fn an_answer_in_pieces_is_put_together() {
        assert_eq!(answer_of(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"), Some((200, b"hi".to_vec())));
        assert_eq!(answer_of(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n3;x\r\n ho\r\n0\r\n\r\n"), Some((200, b"hi ho".to_vec())));
        assert_eq!(answer_of(b"HTTP/1.1 503 No\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nhi"), None);
    }
}
