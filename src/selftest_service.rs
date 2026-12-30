// Paid services (service.rs) end to end: the real agent, the real way out, and a stand-in for the service on this PC. No real key, nothing
// leaves this PC and nothing is paid. What must hold: the key goes to that one address and is found nowhere else; nothing goes out of a
// folder that stays here, with a secret in it, past the limit, or through a redirect.
use super::chats_t::{desk, desk_end, flat};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(crate) const KEY: &str = "made-up-key-for-the-test-0123456789abcdef";

#[derive(Clone)]
pub(crate) struct Req {
    verb: String,
    pub path: String,
    head: String,
    pub body: Value,
    /// how many pieces of the answer were taken before the other side hung up
    pub sent: usize,
}
#[derive(Clone)]
pub(crate) struct Fake {
    pub port: u16,
    log: Arc<Mutex<Vec<Req>>>,
}
impl Fake {
    pub fn start() -> Fake {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let f = Fake { port: l.local_addr().unwrap().port(), log: Default::default() };
        let g = f.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let g = g.clone();
                std::thread::spawn(move || {
                    let _ = g.serve(s);
                });
            }
        });
        f
    }
    fn all(&self) -> Vec<Req> {
        self.log.lock().unwrap().clone()
    }
    pub fn posts(&self) -> Vec<Req> {
        self.all().into_iter().filter(|r| r.verb == "POST").collect()
    }
    fn serve(&self, mut s: TcpStream) -> std::io::Result<()> {
        let mut r = BufReader::new(s.try_clone()?);
        let (mut head, mut len) = (String::new(), 0);
        loop {
            let mut l = String::new();
            if r.read_line(&mut l)? == 0 || l.trim().is_empty() {
                break;
            }
            if let Some(n) = l.to_lowercase().strip_prefix("content-length:") {
                len = n.trim().parse().unwrap_or(0);
            }
            head += &l;
        }
        let mut b = vec![0; len];
        r.read_exact(&mut b)?;
        let mut w = head.split_whitespace();
        let (verb, path) = (w.next().unwrap_or("").to_string(), w.next().unwrap_or("").to_string());
        let body: Value = serde_json::from_slice(&b).unwrap_or_default();
        let n = {
            let mut l = self.log.lock().unwrap();
            l.push(Req { verb: verb.clone(), path: path.clone(), head: head.clone(), body: body.clone(), sent: 0 });
            l.len() - 1
        };
        let mut whole = |st: u16, more: &str, v: &Value| {
            let t = v.to_string();
            s.write_all(format!("HTTP/1.1 {} X\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}", st, more, t.len(), t).as_bytes())
        };
        if path.starts_with("/moved") {
            return whole(302, &format!("Location: http://127.0.0.1:{}/elsewhere\r\nSet-Cookie: a=b\r\n", self.port), &json!({}));
        }
        if !head.contains(KEY) {
            return whole(401, "", &json!({"error": {"message": "bad key"}}));
        }
        if verb == "GET" {
            return whole(200, "", &json!({"data": [
                {"id": "deep-1", "name": "Deep One", "context_length": 64000, "max_output_tokens": 8000, "pricing": {"prompt": "0.000002", "completion": "0.00001"}},
                {"id": "a/b:free", "name": "B Free", "context_length": 64000, "pricing": {"prompt": "0", "completion": "0"}},
                {"id": "no-price", "context_length": 64000}, {"id": "text-embedding-1"}]}));
        }
        // what the last message of the person says, and whether a tool has answered since
        let msgs = body["messages"].as_array().or(body["input"].as_array()).cloned().unwrap_or_default();
        let last = msgs.iter().rposition(|m| m["role"] == json!("user") && !m["content"].to_string().contains("tool_result")).unwrap_or(0);
        let ask = msgs.get(last).map(|m| m["content"].to_string()).unwrap_or_else(|| body["input"].to_string());
        let after = msgs.len().saturating_sub(last + 1);
        let words = |c: &Value| c.as_str().map(String::from).unwrap_or_else(|| c.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"));
        let say = msgs.get(last).map(|m| words(&m["content"])).unwrap_or_default();
        let used = json!({"prompt_tokens": 1000, "completion_tokens": 100, "total_tokens": 1100, "prompt_cache_hit_tokens": 400});
        if ask.contains("@broke") {
            return whole(402, "", &json!({"error": {"message": "Insufficient Balance"}}));
        }
        if body["stream"] != json!(true) {
            let call = json!([{"id": "c1", "type": "function", "function": {"name": "ready", "arguments": "{}"}}]);
            let m = if ask.contains("ready") { json!({"role": "assistant", "content": null, "tool_calls": call}) } else { json!({"role": "assistant", "content": "ASK: Half of it is done."}) };
            return whole(200, "", &json!({"choices": [{"message": m, "finish_reason": "stop"}], "usage": used}));
        }
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n")?;
        let mut ev = |name: &str, v: &Value| -> std::io::Result<()> {
            let e = if name.is_empty() { String::new() } else { format!("event: {}\n", name) };
            s.write_all(format!("{}data: {}\n\n", e, v).as_bytes())?;
            s.flush()?;
            self.log.lock().unwrap()[n].sent += 1;
            Ok(())
        };
        if path.ends_with("/responses") {
            let item = json!({"type": "message", "id": "m1", "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": "Newer form.", "annotations": []}]});
            ev("response.created", &json!({"type": "response.created", "response": {"id": "r1", "status": "in_progress"}}))?;
            ev("response.output_item.added", &json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "m1", "role": "assistant", "status": "in_progress", "content": []}}))?;
            ev("response.content_part.added", &json!({"type": "response.content_part.added", "item_id": "m1", "output_index": 0, "content_index": 0, "part": {"type": "output_text", "text": "", "annotations": []}}))?;
            ev("response.output_text.delta", &json!({"type": "response.output_text.delta", "item_id": "m1", "output_index": 0, "content_index": 0, "delta": "Newer form."}))?;
            ev("response.output_item.done", &json!({"type": "response.output_item.done", "output_index": 0, "item": item}))?;
            return ev("response.completed", &json!({"type": "response.completed", "response": {"id": "r1", "status": "completed", "output": [item], "usage": {"input_tokens": 1000, "output_tokens": 100, "total_tokens": 1100, "input_tokens_details": {"cached_tokens": 400}}}}));
        }
        if path.ends_with("/messages") {
            ev("message_start", &json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant", "model": "deep-1", "content": [], "stop_reason": null, "usage": {"input_tokens": 600, "cache_read_input_tokens": 400, "cache_creation_input_tokens": 0, "output_tokens": 1}}}))?;
            ev("content_block_start", &json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}))?;
            ev("content_block_delta", &json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Third form."}}))?;
            ev("content_block_stop", &json!({"type": "content_block_stop", "index": 0}))?;
            ev("message_delta", &json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 100}}))?;
            return ev("message_stop", &json!({"type": "message_stop"}));
        }
        let piece = |d: Value, f: Value| json!({"id": "x", "object": "chat.completion.chunk", "model": "deep-1", "choices": [{"index": 0, "delta": d, "finish_reason": f}]});
        let declines = say.contains("@refuse") && say.split("@refuse-by ").nth(1).is_none_or(|x| x.starts_with(str_of(&body, "model")));
        if ask.contains("@read") && !ask.contains("@hand") && after == 0 {
            ev("", &piece(json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "read", "arguments": "{\"path\":\"note.txt\"}"}}]}), Value::Null))?;
            ev("", &piece(json!({}), json!("tool_calls")))?;
        } else if let Some((n, v)) = say.split("@call ").nth(1).filter(|_| after == 0).and_then(|t| t.split_once(' ')) {
            // (any tool by its name)
            let one = serde_json::Deserializer::from_str(v).into_iter::<Value>().next().and_then(Result::ok).unwrap_or_default();
            ev("", &piece(json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": n, "arguments": one.to_string()}}]}), Value::Null))?;
            ev("", &piece(json!({}), json!("tool_calls")))?;
        } else if let Some(v) = say.split("@hand ").nth(1).filter(|_| after == 0) {
            // (subagents: the pieces of work stand in the message itself)
            let call = |n: &str, a: String| json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": n, "arguments": a}}]});
            let one = serde_json::Deserializer::from_str(v).into_iter::<Value>().next().and_then(Result::ok).unwrap_or_default();
            ev("", &piece(call("subagents", one.to_string()), Value::Null))?;
            ev("", &piece(json!({}), json!("tool_calls")))?;
        } else if let Some(p) = say.split("@write ").nth(1).filter(|_| after == 0).and_then(|p| p.split_whitespace().next()) {
            // ("@write name = text": that text)
            let own = say.split("@write ").nth(1).and_then(|x| x.lines().next()).and_then(|x| x.split_once(" = ")).map(|x| format!("{}\n", x.1));
            let a = json!({"path": p, "content": own.unwrap_or("made by a subagent\n".into())}).to_string();
            ev("", &piece(json!({"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "write", "arguments": a}}]}), Value::Null))?;
            ev("", &piece(json!({}), json!("tool_calls")))?;
        // ("@refuse-by deep-1 ...": only that model declines)
        } else if ask.contains("@hand") || ask.contains("@call") || ask.contains("@say") || ask.contains("@refuse") || ask.contains("@write") {
            let heard = msgs.last().map(|m| words(&m["content"])).unwrap_or_default();
            let t = if ask.contains("@hand") || ask.contains("@call") { format!("HEARD {}", heard) } else if declines { "DECLINED: this one is not for me".into() } else if let Some(x) = say.split("@refuse-by ").nth(1) { format!("TOOK OVER {}", x.lines().next().unwrap_or("")) } else if ask.contains("@write") { "It is written.".into() }
                else { let l = say.split("@say ").nth(1).and_then(|x| x.lines().next()).unwrap_or(""); if l.starts_with("BLOCKED:") { l.to_string() } else { format!("REPORT {}", l) } };
            ev("", &piece(json!({"role": "assistant", "content": t}), Value::Null))?;
            ev("", &piece(json!({}), json!("stop")))?;
        } else if ask.contains("@long") {
            for i in 0..400 {
                ev("", &piece(json!({"role": "assistant", "content": format!("word{} ", i)}), Value::Null))?;
                std::thread::sleep(Duration::from_millis(50));
            }
        } else {
            ev("", &piece(json!({"role": "assistant", "content": "Paid "}), Value::Null))?;
            ev("", &piece(json!({"content": "words."}), Value::Null))?;
            ev("", &piece(json!({}), json!("stop")))?;
        }
        ev("", &json!({"id": "x", "object": "chat.completion.chunk", "choices": [], "usage": used}))?;
        s.write_all(b"data: [DONE]\n\n")
    }
}

pub fn service_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("service");
    // (the record that chats without a project share, as it was before there were paid services)
    let old = ab.join("state").join("projects");
    let _ = std::fs::create_dir_all(&old);
    let mut r = json!({"id": crate::chats::PLAIN, "name": "Chats without a project", "folder": ab.join("ws").to_string_lossy(), "architect": null, "dispatcher": null, "thinking": "high",
        "boundary": {"mode": "cloud-ok", "providers": ["claude", "gemini", "codex"]}, "brief": "", "contracts": {}, "phoneShow": false, "created": 1, "updated": 1});
    for k in ["roster", "sessions", "subs", "refused", "files", "flags", "dispatches", "escalations", "egress", "signoffs", "board", "decisions", "briefProposals"] {
        r[k] = json!([]);
    }
    let _ = std::fs::write(old.join(format!("{}.json", crate::chats::PLAIN)), r.to_string());
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab)));
    if res.is_err() {
        t.check("paid services end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}
/// every file under `d` that has `w` in it
fn having(d: &Path, w: &str) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(having(&p, w));
        } else if std::fs::read(&p).is_ok_and(|b| b.windows(w.len()).any(|x| x == w.as_bytes())) {
            out.push(p.display().to_string());
        }
    }
    out
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let f = Fake::start();
    let ws = ab.join("ws");
    let base = format!("http://127.0.0.1:{}/v1", f.port);
    let known = crate::service::known(cfg);
    let deep = crate::service::from_data(cfg, "deepseek");
    t.check("Paid services: the list has DeepSeek first, with its models and their prices, before there is a key", known.first().is_some_and(|k| k["id"] == json!("deepseek") && k["base"] == json!("https://api.deepseek.com"))
        && known.len() >= 8 && !deep.is_empty() && deep.iter().all(|m| m["cost"]["output"].as_f64().is_some_and(|p| p > 0.0)), format!("{:?} {:?}", known, deep));

    // the key: refused, moved, right
    let own = |b: &str, api: &str| json!({"id": "", "known": "", "name": "Stand-in", "base": b, "api": api});
    let v = own(&base, "openai-completions");
    let r = be.service_look(&v, "sk-wrong");
    t.check("Paid services: a key that is not accepted is said in plain words", r.as_ref().is_err_and(|e| e.contains("did not accept the key")), format!("{:?}", r));
    let n = f.all().len();
    let r = be.service_look(&own(&format!("http://127.0.0.1:{}/moved", f.port), "openai-completions"), KEY);
    t.check("Paid services: an address that sends on to another one gets no further, and neither does the key", r.as_ref().is_err_and(|e| e.contains("another address")) && f.all().len() == n + 1 && !f.all().iter().any(|q| q.path.contains("elsewhere")), format!("{:?} {}", r, f.all().len() - n));
    let r = be.service_look(&own("https://10.0.0.9/v1", "openai-completions"), KEY);
    t.check("Paid services: an address in the home is refused before anything is sent", r.as_ref().is_err_and(|e| e.contains("in your home")), format!("{:?}", r));
    let looked = be.service_look(&v, KEY).unwrap_or_default();
    let ids: Vec<&str> = looked["models"].as_array().into_iter().flatten().map(|m| str_of(m, "id")).collect();
    t.check("Paid services: the right key gives its models, those that talk", ids.len() == 3 && ids.contains(&"deep-1") && ids.contains(&"a/b:free"), format!("{}", looked));
    let of = |id: &str| looked["models"].as_array().into_iter().flatten().find(|m| m["id"] == json!(id)).cloned().unwrap_or_default();
    let with = |limit: f64, models: Value| {
        let mut x = v.clone();
        (x["limit"], x["models"]) = (json!(limit), models);
        x
    };
    let r = be.service_keep(&with(5.0, json!([of("no-price")])), KEY);
    t.check("Paid services: a model without a price is not taken, for the limit could not be kept", r.as_ref().is_err_and(|e| e.contains("What does no-price cost")), format!("{:?}", r));
    let r = be.service_keep(&with(0.0, json!([of("deep-1")])), KEY);
    t.check("Paid services: there is no service without a limit", r.as_ref().is_err_and(|e| e.contains("limit has to be")), format!("{:?}", r));
    let sid = be.service_keep(&with(5.0, json!([of("deep-1"), of("a/b:free")])), KEY).unwrap_or_default();
    let view = json!(be.services_view());
    t.check("Paid services: it is kept, and what the window gets says there is a key and never which", sid == "stand-in" && view[0]["key"] == json!(true) && !view.to_string().contains(KEY), view.to_string());
    let r = be.service_try(&sid, "deep-1").unwrap_or_default();
    // 600 new and 400 known tokens (no lower price for those here) and 100 written
    let once = (1000.0 * 2.0 + 100.0 * 10.0) / 1e6;
    let (usd, times) = crate::service::spent(cfg, &sid);
    t.check("Paid services: a small question shows that it answers and can use tools, and is counted", r["tools"] == json!(true) && times == 1 && (usd - once).abs() < 1e-9, format!("{} {} {}", r, usd, times));

    // a chat
    // (where a chat without a project works)
    std::fs::create_dir_all(ws.join("Chats")).unwrap();
    std::fs::write(ws.join("Chats").join("note.txt"), "The tea is green.\n").unwrap();
    let model = |m: &str| json!({"provider": "service", "id": format!("{}/{}", sid, m)});
    let row = be.catalogue().into_iter().find(|m| m["provider"] == json!("service") && m["id"] == json!("stand-in/deep-1")).unwrap_or_default();
    t.check("Paid services: its models stand in the list, under the service's name", row["providerName"] == json!("Stand-in") && row["label"] == json!("Deep One") && row["signin"] == json!("signed-in"), row.to_string());
    let named = |c: &str| be.chat_view(c).map(|v| str_of(&v["model"], "label").to_string()).unwrap_or_default();
    let done = |c: &str, n: usize| wait_until(60000, || be.chat_history(c).is_ok_and(|h| h["streaming"] == json!(false) && flat(&h).iter().filter(|l| l.starts_with("A ") && l.len() > 2).count() >= n));
    let c = be.chat_new(None, None, Some(&model("deep-1")), None, None).unwrap_or_default();
    t.check("Paid services: its chat shows the model by its name, not by its address", named(&c) == "Deep One", named(&c));
    let n = f.posts().len();
    let k = ev.mark();
    let sent = be.chat_send(&c, "@read what does note.txt say?", &[]);
    let ok = done(&c, 1);
    let h = be.chat_history(&c).unwrap_or_default();
    let p: Vec<Req> = f.posts()[n..].to_vec();
    let _ = ev.wait(1500, |_| false);
    t.check("Paid services: a chat works with tools like one on this PC: it read the file and answered", sent.is_ok() && ok && flat(&h).last().is_some_and(|l| l == "A Paid words.") && p.len() == 2 && p[1].body.to_string().contains("The tea is green"), format!("{:?} {:?} {}", sent, flat(&h), p.len()));
    t.check("Paid services: the service is asked for its model by its own name, with the owner's key, and hears nothing of the way", p.iter().all(|q| q.path == "/v1/chat/completions" && q.body["model"] == json!("deep-1") && q.head.contains(&format!("Bearer {}", KEY)) && !q.head.to_lowercase().contains("cookie") && !q.head.contains("127.0.0.1:0")), format!("{:?}", p.iter().map(|q| (&q.path, &q.body["model"])).collect::<Vec<_>>()));
    let (usd, times) = crate::service::spent(cfg, &sid);
    let total = ev.since(k).iter().rev().find(|e| e["t"] == json!("usage") && e["sid"] == json!(c)).map(|e| e["total"]["costUsd"].as_f64().unwrap_or(0.0)).unwrap_or(-1.0);
    t.check("Paid services: every answer is counted, for the month and for the chat", times == 3 && (usd - 3.0 * once).abs() < 1e-9 && (total - 2.0 * once).abs() < 1e-9, format!("{} {} {}", usd, times, total));
    let c2 = be.chat_new(None, None, Some(&model("a/b:free")), None, None).unwrap_or_default();
    let _ = be.chat_send(&c2, "hello", &[]);
    let ok = done(&c2, 1);
    t.check("Paid services: a model whose name has / and : in it works too", ok && f.posts().last().is_some_and(|q| q.body["model"] == json!("a/b:free")), format!("{:?}", f.posts().last().map(|q| q.body["model"].clone())));
    // (Vabrik's own tools are asked for by the model's name: one with a colon got none)
    let tools = |m: &str| f.posts().iter().rev().find(|q| q.body["model"] == json!(m)).map(|q| q.body["tools"].as_array().into_iter().flatten().filter_map(|x| x["function"]["name"].as_str().map(String::from)).collect::<std::collections::BTreeSet<_>>()).unwrap_or_default();
    t.check("Paid services: ... and has the same tools of Vabrik as any other", ["deep-1", "a/b:free"].iter().all(|m| tools(m).contains(crate::toolbox::show::TOOL.name)), format!("{:?} {:?}", tools("deep-1"), tools("a/b:free")));
    let left = having(ab, KEY);
    t.check("Paid services: the key stands in no file in the clear: no chat, no setting, no log", left.is_empty(), format!("{:?}", left));

    // stop: the service is hung up on, and what came is counted
    let _ = be.chat_send(&c, "@long please", &[]);
    let began = wait_until(20000, || f.posts().last().is_some_and(|q| q.body.to_string().contains("@long") && q.sent > 5));
    let (_, times) = crate::service::spent(cfg, &sid);
    let _ = be.session_abort(&c);
    let counted = wait_until(15000, || crate::service::spent(cfg, &sid).1 == times + 1);
    std::thread::sleep(Duration::from_millis(600));
    let a = f.posts().last().map(|q| q.sent).unwrap_or(0);
    std::thread::sleep(Duration::from_millis(600));
    let b = f.posts().last().map(|q| q.sent).unwrap_or(0);
    t.check("Paid services: Stop ends it at the service too, and what came until then is counted", began && counted && a == b && b < 400, format!("{} {} {} {}", began, counted, a, b));

    // what may not go out
    let n = f.posts().len();
    // (put together here: installer\make.py stops at a text shaped like a key)
    let secret = ["ghp_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let gone = || f.posts()[n..].iter().any(|q| q.body.to_string().contains(&secret));
    let _ = be.chat_send(&c, &format!("the key is {} , what is it for?", secret), &[]);
    let card = ev.wait(30000, |v| v["t"] == json!("approval") && v["sid"] == json!(c));
    let req = card.as_ref().map(|c| str_of(c, "reqId").to_string()).unwrap_or_default();
    let held = !gone();
    let _ = be.session_approval(&c, &req, false);
    ev.wait(30000, |v| v["t"] == json!("working") && v["on"] == json!(false) && v["sid"] == json!(c));
    t.check("Paid services: a secret in a message raises the card and is not sent, nor after No", card.as_ref().is_some_and(|c| c["tool"] == json!("secrets") && c.to_string().contains("Stand-in")) && held && !gone(), format!("{} {:?}", held, card));
    let forced = ws.join("h1like").join("prog1");
    let n = f.posts().len();
    let r = be.chat_new(None, Some(&forced.to_string_lossy()), Some(&model("deep-1")), None, None).and_then(|c| be.chat_send(&c, "hello", &[]).map(|_| c));
    std::thread::sleep(Duration::from_millis(1500));
    t.check("Paid services: nothing goes out of a folder that stays on this PC", f.posts().len() == n, format!("{:?} {}", r, f.posts().len() - n));
    let closed = json!({"mode": "local-only", "providers": []});
    ["closed", "open"].iter().for_each(|d| drop(std::fs::create_dir_all(ws.join(d))));
    let r = be.project_create("Closed", &ws.join("closed").to_string_lossy(), &model("deep-1"), Some(&closed));
    t.check("Paid services: a project that stays here takes none of their models", r.as_ref().is_err_and(|e| !e.contains("folder")), format!("{:?}", r));

    // the way itself: a stranger, and one that has a pass and wants something else of the service
    let ask = |pass: &str, verb: &str, path: &str, body: &Value| -> String {
        let port = be.service_way_for_a_test().0;
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
        let b = body.to_string();
        let _ = s.write_all(format!("{} {} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}", verb, path, pass, b.len(), b).as_bytes());
        let mut o = String::new();
        let _ = s.read_to_string(&mut o);
        o.lines().next().unwrap_or("").to_string() + &o.chars().rev().take(260).collect::<Vec<_>>().into_iter().rev().collect::<String>()
    };
    let n = f.all().len();
    let way = format!("/{}/127.0.0.1:{}/v1", sid, f.port);
    let body = json!({"model": "stand-in/deep-1", "stream": false, "messages": [{"role": "user", "content": "hi"}]});
    let pass = be.service_way_for_a_test().1;
    let said = [ask("no-such-pass", "POST", &format!("{}/chat/completions", way), &body), ask(&pass, "GET", &format!("{}/models", way), &body), ask(&pass, "POST", &format!("{}/files", way), &body),
        ask(&pass, "POST", &format!("{}/chat/completions/../../files", way), &body), ask(&pass, "POST", &format!("{}/chat/completions", way), &json!({"model": "stand-in/a/b:dearer", "messages": []}))];
    t.check("Paid services: a stranger on this PC gets nowhere, and a pass is good for the one model and nothing else", !pass.is_empty() && f.all().len() == n && said[0].contains(" 403 ") && said[1..4].iter().all(|s| s.contains(" 404 ")) && said[4].contains(" 403 "), format!("{:?} {}", said, f.all().len() - n));

    // a project that is closed while a chat of it is at work, with something in the next request that also looks like a secret
    let open = json!({"mode": "cloud-ok", "providers": ["service"]});
    let pid = be.project_create("Open", &ws.join("open").to_string_lossy(), &model("deep-1"), Some(&open)).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let pc = be.chat_new(Some(&pid), None, Some(&model("deep-1")), None, None).unwrap_or_default();
    let sent = be.chat_send(&pc, "hello", &[]);
    let ok = done(&pc, 1);
    let pass = be.service_way_for_a_test().1;
    let with_find = json!({"model": "stand-in/deep-1", "stream": false, "messages": [{"role": "user", "content": "hello"}, {"role": "assistant", "content": "x"}, {"role": "tool", "tool_call_id": "c", "content": format!("found {}", secret)}, {"role": "tool", "tool_call_id": "d", "content": "of the closed project"}]});
    let n = f.all().len();
    // (the last look, on the way out: the checks before a message is sent would stop it earlier, so the state is changed under the running chat)
    let post = |b: &Value| ask(&pass, "POST", &format!("{}/chat/completions", way), b);
    let boundary = |v: Value| be.lock().projects.recs.get_mut(&pid).map(|r| std::mem::replace(&mut r["boundary"], v)).unwrap_or_default();
    let was = boundary(json!({"mode": "local-only", "providers": []}));
    let a = post(&with_find);
    t.check("Paid services: a project closed in the middle of a chat sends nothing more, also when a secret is found", sent.is_ok() && ok && f.all().len() == n && a.contains("stays on this PC"), format!("{:?} {} {} {}", sent, ok, a, f.all().len() - n));
    boundary(was);
    let fine = json!({"model": "stand-in/deep-1", "stream": false, "messages": [{"role": "user", "content": "hello again"}]});
    let lid = be.lock().by_sid.get(&pc).copied().unwrap_or(0);
    let cwd = |to: &Path| be.lock().lives.get_mut(&lid).map(|l| std::mem::replace(&mut l.cwd, to.to_string_lossy().into_owned())).unwrap_or_default();
    let was = cwd(&forced);
    let a = post(&fine);
    let none = f.all().len() == n;
    cwd(Path::new(&was));
    let b = post(&fine);
    t.check("Paid services: a chat that works in a folder that stays on this PC gets nothing out, and the same chat elsewhere does", none && a.contains("stays on this PC") && b.contains(" 200 ") && f.all().len() == n + 1, format!("{} {} {}", none, a, b));
    let shut = be.project_update(&pid, &json!({"boundary": {"mode": "local-only", "providers": []}, "architect": {"provider": "local", "id": "fake-endpoint"}}));
    let r = be.chat_send(&pc, "still there?", &[]);
    std::thread::sleep(Duration::from_millis(1200));
    t.check("Paid services: ... and a message in a closed project is not sent", shut.is_ok() && f.all().len() == n + 1, format!("{:?} {:?} {}", shut.map(|_| ()), r, f.all().len() - n));

    // no money left, and the limit
    let c3 = be.chat_new(None, None, Some(&model("deep-1")), None, None).unwrap_or_default();
    let _ = be.chat_send(&c3, "@broke", &[]);
    let e = ev.wait(40000, |e| e["t"] == json!("msg_end") && e["sid"] == json!(c3) && e["stopReason"] == json!("error"));
    t.check("Paid services: an empty account is said in plain words", e.as_ref().is_some_and(|e| str_of(e, "error").contains("no money left")), format!("{:?}", e));
    // (a message that comes before that turn is over waits in the queue, which rests after a fault)
    ev.wait(10000, |e| e["t"] == json!("turn_over") && e["sid"] == json!(c3));
    let mut low = with(0.0001, json!([of("deep-1"), of("a/b:free")]));
    low["id"] = json!(sid);
    let kept = be.service_keep(&low, "");
    let n = f.posts().len();
    let k = ev.mark();
    let more = be.chat_send(&c3, "one more", &[]);
    let e = ev.wait(40000, |e| e["t"] == json!("msg_end") && e["sid"] == json!(c3) && e["stopReason"] == json!("error"));
    t.check("Paid services: at the limit nothing more is sent, and the chat says why", kept.is_ok() && e.as_ref().is_some_and(|e| str_of(e, "error").contains("limit for Stand-in is reached")) && f.posts().len() == n, format!("{:?} {:?} {} {:?} {:?}", kept, e, f.posts().len() - n, more, ev.since(k).iter().filter(|v| v["sid"] == json!(c3)).map(|v| v.to_string().chars().take(200).collect::<String>()).collect::<Vec<_>>()));
    let r = be.service_try(&sid, "deep-1");
    t.check("Paid services: ... a try neither", r.is_err() && f.posts().len() == n, format!("{:?}", r));
    let mut moved = low.clone();
    moved["base"] = json!(format!("http://127.0.0.1:{}/other", f.port));
    let r = be.service_keep(&moved, "");
    t.check("Paid services: a key never moves to another address with a changed setting", r.as_ref().is_err_and(|e| e.contains("paste the key")), format!("{:?}", r));

    // the other two forms, with the real agent
    for (api, path, words) in [("openai-responses", "/v1/responses", "Newer form."), ("anthropic-messages", "/v1/messages", "Third form.")] {
        let b = if api == "anthropic-messages" { base.trim_end_matches("/v1").to_string() } else { base.clone() };
        let mut x = own(&b, api);
        (x["name"], x["limit"], x["models"]) = (json!(api), json!(5.0), json!([of("deep-1")]));
        let s2 = be.service_keep(&x, KEY).unwrap_or_default();
        let c = be.chat_new(None, None, Some(&json!({"provider": "service", "id": format!("{}/deep-1", s2)})), None, None).unwrap_or_default();
        let r = be.chat_send(&c, "hello", &[]);
        let ok = done(&c, 1);
        let h = flat(&be.chat_history(&c).unwrap_or_default());
        let (usd, n) = crate::service::spent(cfg, &s2);
        t.check(&format!("Paid services: a service that speaks {} answers and is counted", api), r.is_ok() && ok && h.last().is_some_and(|l| l.contains(words)) && f.posts().last().is_some_and(|q| q.path == path) && n == 1 && (usd - once).abs() < 1e-9, format!("{:?} {:?} {:?} {} {}", r, h, f.posts().last().map(|q| q.path.clone()), n, usd));
    }

    // gone
    let r = be.service_remove(&sid);
    let r2 = be.chat_send(&c3, "still there?", &[]);
    let list = be.catalogue().iter().any(|m| str_of(m, "id").starts_with("stand-in/"));
    std::thread::sleep(Duration::from_millis(1200));
    t.check("Paid services: a removed one is out of the list, its key is gone, and its chats send nothing more", r.is_ok() && !list && !be.services_view().iter().any(|s| s["id"] == json!(sid)) && f.posts().iter().filter(|q| q.body.to_string().contains("still there?")).count() == 0, format!("{:?} {:?}", r, r2));
}
