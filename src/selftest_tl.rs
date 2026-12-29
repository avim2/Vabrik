// The run timeline (timeline.rs): every mark and bar kind recorded by the real flows the earlier sections ran (their
// state folders are scanned), the log surviving a restart (a second backend on the same state: numbering goes on, a
// "boot" line, bars a crash left open end there), approval cards answered by you / by a rule / denied / stopped, the
// view model (lanes, rows, culling, level of detail) and the 10k-event budget. No model and no process runs here.
use super::T;
use crate::core::Shared;
use crate::timeline::{self as tl, BuildOpts, Mk};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn logs_under(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            logs_under(&p, out, depth + 1);
        } else if p.file_name().and_then(|n| n.to_str()).map(|n| n.ends_with(".timeline.jsonl")).unwrap_or(false) {
            out.push(p);
        }
    }
}
fn read_log(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}

fn backend(base: &Path, llm: &Path) -> (crate::core::Backend, std::sync::mpsc::Receiver<Value>) {
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", base.join("cards").to_string_lossy().into());
    over.insert("QD_SESSIONS", base.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", base.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", base.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", base.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    Shared::new(cfg)
}

pub fn tl_e2e(t: &mut T, llm: &Path, base: &Path) {
    // ---------------------------------------------------------------- what the real flows recorded
    let mut files = vec![];
    logs_under(base, &mut files, 0);
    let mut kinds: HashMap<String, usize> = HashMap::new();
    let mut evs_all = 0usize;
    let mut bad_lines = 0usize;
    let mut no_agent = 0usize;
    let mut nameless: Vec<String> = vec![];
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        for l in text.lines() {
            match serde_json::from_str::<Value>(l) {
                Ok(e) => {
                    evs_all += 1;
                    let mut k = str_of(&e, "k").to_string();
                    if k == "verdict" {
                        k = format!("verdict:{}", str_of(&e["d"], "verdict"));
                    }
                    if let Some(ph) = e["ph"].as_str() {
                        k = format!("{}:{}", k, ph);
                    }
                    *kinds.entry(k).or_insert(0) += 1;
                    if e["k"] != json!("boot") && str_of(&e, "a").is_empty() {
                        no_agent += 1;
                        if nameless.len() < 3 {
                            nameless.push(format!("{}: {}", f.display(), l.chars().take(400).collect::<String>()));
                        }
                    }
                }
                Err(_) => bad_lines += 1,
            }
        }
    }
    println!("timeline logs from the earlier sections: {} files, {} events: {:?}", files.len(), evs_all, {
        let mut v: Vec<_> = kinds.iter().collect();
        v.sort();
        v
    });
    t.check("timeline: the earlier sections' projects wrote their logs (one JSON object per line, every event names its agent)", !files.is_empty() && bad_lines == 0 && no_agent == 0 && evs_all > 20, format!("{} files, {} events, {} bad lines, {} without an agent {:?}", files.len(), evs_all, bad_lines, no_agent, nameless));
    let has = |k: &str| kinds.get(k).copied().unwrap_or(0) > 0;
    for (k, what) in [
        ("tool", "tool calls (every role's tool_execution_start)"),
        ("ask", "approvals you answered (Allow on a card)"),
        ("auto", "approvals by a rule (a project rule allowed the card)"),
        ("deny", "denied cards (Deny, or open when stopped)"),
        ("send", "sends to a cloud model (egress log)"),
        ("pass", "tests passed (run_tests / merge queue green)"),
        ("fail", "tests failed (run_tests / merge queue bounced)"),
        ("merge", "merges and applies"),
        ("sign", "sign-offs"),
        ("work:b", "working bars (agent_start)"),
        ("work:e", "working bars end (agent_settled)"),
        ("queue:b", "queued bars (a sub-agent waits for its slot and model)"),
        ("wait:b", "waiting-for-you bars (an approval card opened)"),
        ("mqq:b", "merge-queue waiting bars"),
        ("mqrun:b", "merge-queue merge + tests bars"),
        ("end", "an agent's end"),
    ] {
        t.check(&format!("timeline: real flows recorded {} [{}]", what, k), has(k), format!("{:?}", kinds.get(k)));
    }
    t.check("timeline: real flows recorded review verdicts (APPROVE and REJECT)", has("verdict:APPROVE") && has("verdict:REJECT"), format!("{:?} {:?}", kinds.get("verdict:APPROVE"), kinds.get("verdict:REJECT")));
    t.check("timeline: real flows recorded model swaps on the model server lane (begin and end with how long)", has("swap:b") && has("swap:e"), format!("{:?} {:?}", kinds.get("swap:b"), kinds.get("swap:e")));
    // every real log builds into a view model, every bar is closed or live, approvals hide their tool call
    let mut built_ok = true;
    let mut detail = String::new();
    for f in &files {
        let evs = read_log(f);
        let m = tl::build(&evs, &BuildOpts { run: Some(String::new()), now_ms: now_ms(), born_ms: now_ms() });
        let _ = m;
        let m = tl::build(&evs, &BuildOpts { run: None, now_ms: now_ms(), born_ms: now_ms() });
        if m.lanes.is_empty() || m.spans.iter().any(|s| s.t1 < s.t0) || m.marks.windows(2).any(|w| w[0].t > w[1].t) {
            built_ok = false;
            detail = format!("{}: {} lanes", f.display(), m.lanes.len());
        }
    }
    t.check("timeline: every real log builds (lanes, bars in order, marks sorted)", built_ok, detail);

    // ---------------------------------------------------------------- restart: the log outlives the app
    let tb = base.join("tl");
    let _ = std::fs::create_dir_all(tb.join("cards"));
    let pid = "p0123456789ab";
    let (be, _rx) = backend(&tb, llm);
    let stub = json!({"a": "sub-aaaa000001", "r": "coder", "m": "local/x", "p": "local", "run": "run-1", "sub": "sub-aaaa000001", "task": "t-1"});
    be.tl(pid, tl::bar(&stub, "work", "b", "sub-aaaa000001:work", ""));
    be.tl(pid, tl::mark(&stub, "tool", "read a.py", json!({"name": "read", "toolId": "c1"})));
    // an approval card: open, then a rule added while it was open answers it ("by a rule")
    be.tl_card_open(pid, &stub, "req-1", &json!({"tool": "edit", "id": "c2", "input": {"path": "a.py"}}));
    be.tl_hint("req-1", json!({"rule": "r-7", "label": "edit in src"}));
    be.tl_answer("req-1", "allow");
    be.tl_card_open(pid, &stub, "req-2", &json!({"tool": "bash", "id": "c3", "input": {"command": "rm -rf x"}}));
    be.tl_answer("req-2", "deny");
    be.tl_card_open(pid, &stub, "req-3", &json!({"tool": "write", "id": "c4", "input": {"path": "b.py"}}));
    be.tl_answer("req-3", "allow");
    be.tl_card_open(pid, &stub, "req-4", &json!({"tool": "bash", "id": "c5", "input": {"command": "curl x"}}));
    be.tl_answer("req-4", "cancel");
    be.tl_answer("req-unknown", "allow");
    let first = read_log(&tl::tl_file(&be.cfg, pid));
    let ks: Vec<String> = first.iter().map(|e| format!("{}{}", str_of(e, "k"), e["ph"].as_str().map(|p| format!(":{}", p)).unwrap_or_default())).collect();
    t.check(
        "timeline: approval cards are recorded as a waiting bar and then by a rule / denied / you / stopped (denied)",
        ks == ["work:b", "tool", "wait:b", "wait:e", "auto", "wait:b", "wait:e", "deny", "wait:b", "wait:e", "ask", "wait:b", "wait:e", "deny"]
            && first[4]["d"]["rule"] == json!("r-7")
            && first[13]["d"]["by"].as_str().map(|s| s.starts_with("stopped")).unwrap_or(false)
            && first.iter().enumerate().all(|(i, e)| e["n"] == json!(i as u64 + 1)),
        format!("{:?}", ks),
    );
    be.shutdown();
    drop(be);
    std::thread::sleep(std::time::Duration::from_millis(30));
    let (be2, _rx2) = backend(&tb, llm);
    let stub2 = json!({"a": "sub-bbbb000001", "r": "coder", "m": "local/x", "p": "local", "run": "run-1", "sub": "sub-bbbb000001"});
    be2.tl(pid, tl::bar(&stub2, "work", "b", "sub-bbbb000001:work", ""));
    let after = be2.tl_read(pid).unwrap_or(json!({}));
    let evs: Vec<Value> = after["events"].as_array().cloned().unwrap_or_default();
    let boot = evs.iter().position(|e| e["k"] == json!("boot"));
    t.check(
        "timeline: the log survives a restart (a second backend on the same state reads every line, writes a boot line, numbering goes on)",
        evs.len() == first.len() + 2 && boot == Some(first.len()) && evs.last().map(|e| e["n"] == json!(first.len() as u64 + 2)).unwrap_or(false) && after["born"].as_u64().unwrap_or(0) >= evs[boot.unwrap_or(0)]["at"].as_u64().unwrap_or(u64::MAX),
        format!("{} -> {} events, boot at {:?}", first.len(), evs.len(), boot),
    );
    let m = tl::build(&evs, &BuildOpts { run: None, now_ms: now_ms(), born_ms: after["born"].as_u64().unwrap_or(0) });
    let old = m.spans.iter().find(|s| evs[s.ev]["a"] == json!("sub-aaaa000001") && s.k == tl::Bar::Work);
    let new = m.spans.iter().find(|s| evs[s.ev]["a"] == json!("sub-bbbb000001"));
    t.check(
        "timeline: a bar the old run left open ends with it (not live); the new run's bar is live",
        old.map(|s| !s.open).unwrap_or(false) && new.map(|s| s.open).unwrap_or(false) && m.live,
        format!("old {:?} new {:?}", old.map(|s| (s.t0, s.t1, s.open)), new.map(|s| (s.t0, s.t1, s.open))),
    );
    t.check(
        "timeline: a tool call that went through a card shows once (as its approval mark)",
        m.marks.iter().filter(|x| x.k == Mk::Tool).count() == 1 && m.kind_counts.get(&Mk::Auto) == Some(&1) && m.kind_counts.get(&Mk::Deny) == Some(&2) && m.kind_counts.get(&Mk::Ask) == Some(&1),
        format!("{:?}", m.kind_counts),
    );
    // a third backend that only reads: no boot line (one is written only with the first new line)
    be2.shutdown();
    drop(be2);
    let (be3, _rx3) = backend(&tb, llm);
    let n3 = be3.tl_read(pid).ok().and_then(|v| v["events"].as_array().map(|a| a.len())).unwrap_or(0);
    t.check("timeline: reading a log writes nothing", n3 == evs.len(), format!("{} vs {}", n3, evs.len()));
    t.check("timeline: a bad project id is refused (no file outside the projects folder)", be3.tl_read("../x").is_err(), "");
    be3.tl("../../evil", json!({"a": "x", "k": "tool"}));
    t.check("timeline: writing under a bad project id does nothing", !tb.join("evil.timeline.jsonl").exists() && !tb.join("state").join("evil.timeline.jsonl").exists(), "");
    be3.shutdown();

    // ---------------------------------------------------------------- the view model and the 10k budget
    let run = "run-perf";
    let t0 = now_ms() - 3_600_000;
    let big = tl::demo_events(12_000, 3000.0, t0, run);
    let kinds_demo: HashSet<String> = big.iter().map(|e| str_of(e, "k").to_string()).collect();
    t.check("timeline: (setup) the 12k demo run has every mark and bar kind", ["tool", "ask", "auto", "deny", "send", "pass", "fail", "verdict", "merge", "sign", "work", "queue", "wait", "swap", "mqq", "mqrun"].iter().all(|k| kinds_demo.contains(*k)), format!("{:?}", kinds_demo));
    let (be4, _rx4) = backend(&tb, llm);
    let pf = tl::tl_file(&be4.cfg, "p00000000beef");
    let _ = std::fs::create_dir_all(pf.parent().unwrap());
    let text: String = big.iter().map(|e| format!("{}\n", e)).collect();
    let _ = std::fs::write(&pf, &text);
    let a = Instant::now();
    let r = be4.tl_read("p00000000beef").unwrap_or(json!({}));
    let read_ms = a.elapsed().as_secs_f64() * 1000.0;
    let evs: Vec<Value> = r["events"].as_array().cloned().unwrap_or_default();
    let a = Instant::now();
    let m = tl::build(&evs, &BuildOpts { run: Some(run.into()), now_ms: now_ms(), born_ms: now_ms() });
    let build_ms = a.elapsed().as_secs_f64() * 1000.0;
    // a frame's worth of queries at three zoom levels: every lane's visible bars and marks, and the overview's bins
    let a = Instant::now();
    let mut touched = 0usize;
    for (w0, w1) in [(0.0, m.t_end), (m.t_end * 0.4, m.t_end * 0.45), (m.t_end * 0.5, m.t_end * 0.5 + 2.0)] {
        for li in 0..m.lanes.len() {
            touched += m.lane_spans(li, w0, w1).count();
            touched += m.lane_marks(li, w0, w1).len();
            touched += m.bins(li, w0, w1, 600).len();
        }
    }
    let q_ms = a.elapsed().as_secs_f64() * 1000.0 / 3.0;
    println!("timeline 12k: file {} KB, read+parse {:.1} ms, build {:.1} ms, per-frame queries {:.3} ms ({} items), {} lanes, {} marks, {} bars", text.len() / 1024, read_ms, build_ms, q_ms, touched, m.lanes.len(), m.marks.len(), m.spans.len());
    t.check(&format!("timeline: 12k events read and parsed within 600 ms ({:.0} ms)", read_ms), evs.len() == 12_000 && read_ms < 600.0, format!("{} events", evs.len()));
    t.check(&format!("timeline: 12k events built into lanes within 250 ms ({:.0} ms)", build_ms), m.marks.len() > 11_000 && build_ms < 250.0, format!("{} marks", m.marks.len()));
    t.check(&format!("timeline: a frame's culling / level-of-detail queries take under 4 ms at 12k events ({:.2} ms)", q_ms), q_ms < 4.0, "");
    let coders = m.lanes.iter().filter(|l| l.role == "coder").count();
    t.check("timeline: copies of a role at once get their own rows; architect first, model server and merge queue last", coders == 2 && m.lanes.first().map(|l| l.role == "architect").unwrap_or(false) && m.lanes.last().map(|l| l.sys).unwrap_or(false), format!("{:?}", m.lanes.iter().map(|l| format!("{}#{}", l.role, l.row)).collect::<Vec<_>>()));
    let loaded = m.spans.iter().filter(|s| s.k == tl::Bar::Loaded).count();
    t.check("timeline: the model server lane shows swaps with their time and the model loaded between them", loaded == 2 && m.spans.iter().any(|s| s.k == tl::Bar::Swap && s.label.ends_with(" s")), format!("{} loaded", loaded));
    be4.shutdown();
}
