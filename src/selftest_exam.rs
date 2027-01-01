// The exam for a model (exam.rs), end to end, with jobs of the test's own and the stand-in for Claude: one job is right at once, one only at the
// second try, one never, one is declined, one asks for something that needs a person.
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn exam_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("exam");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let _ = be.claude_check();
    let at = cfg.state_dir.join("exam-jobs");
    let job = |name: &str, kind: &str, title: &str, words: &str, check: &str| {
        let d = at.join(name);
        let _ = std::fs::create_dir_all(d.join("start"));
        let _ = std::fs::write(d.join("start").join("note.txt"), "reeds\n");
        let _ = std::fs::write(d.join("TASK.md"), format!("kind: {}\ntitle: {}\n\n{}\n", kind, title, words));
        let _ = std::fs::write(d.join("check.mjs"), format!("import {{ existsSync, readFileSync, writeFileSync }} from 'node:fs';\nimport path from 'node:path';\nconst d = process.argv[2], here = import.meta.dirname;\nconst no = (w) => {{ console.log(w); process.exit(1); }};\n{}\n", check));
    };
    let wrote = "if (!existsSync(path.join(d, 'pond.txt')) || !existsSync(path.join(d, 'note.txt'))) no('pond.txt is not there');";
    job("1-right", "code", "a pond", "Write pond.txt.\n@write pond.txt frogs", wrote);
    // (the second time it is looked at, it is right)
    job("2-later", "code", "a bridge", "Write pond.txt.\n@write pond.txt frogs", "const m = path.join(here, 'seen'); if (!existsSync(m)) { writeFileSync(m, ''); no('the bridge is too short'); }");
    job("3-never", "reading", "a long log", "Write pond.txt.\n@write pond.txt frogs", "no('the answer is 7, not 8');");
    job("4-no", "review", "a judgement", "Judge it.\n@refuse", wrote);
    // (outside of its folder: that would wait for a person)
    let far = ab.join("far.txt");
    job("5-asks", "writing", "a letter", &format!("Write it.\n@write {} letter\n@write pond.txt frogs", far.to_string_lossy()), wrote);

    let key = "claude/claude-sonnet-5-5";
    let of = |v: &Value| v["list"].as_array().into_iter().flatten().find(|m| m["key"] == json!(key)).cloned().unwrap_or_default();
    let v = be.exam_view();
    t.check("exam: a model has none before anybody pressed", v["run"].is_null() && of(&v)["line"].is_null() && of(&v)["ready"] == json!(true) && be.catalogue().iter().all(|m| m["exam"].is_null()), of(&v).to_string());
    let _ = std::fs::remove_file(ab.join("codex-home").join("fake-signed-in"));
    let _ = be.codex_check();
    let no = [be.exam_start(&json!({"provider": "claude", "id": "nobody"})), be.exam_start(&json!({"provider": "codex", "id": "gpt-6-luna"}))].map(|r| r.err().unwrap_or_default());
    t.check("exam: one that is not there or not signed in gets none", no[0] == "That model is not in your list." && no[1].contains("cannot answer now"), format!("{:?}", no));
    let before = be.projects_list().len();
    ev.mark();
    let go = be.exam_start(&claude());
    let second = be.exam_start(&claude()).err().unwrap_or_default();
    let seen = std::cell::Cell::new((false, 0usize));
    let done = wait_until(90_000, || {
        let (v, l) = (be.exam_view(), be.projects_list().len());
        let s = seen.get();
        seen.set((s.0 || l != before, s.1.max(v["run"]["done"].as_u64().unwrap_or(0) as usize)));
        v["run"].is_null()
    });
    let seen = seen.get();
    t.check("exam: it starts, a second one has to wait, and it comes to its end", go.is_ok() && second.contains("One at a time") && done && seen.1 > 0, format!("{:?} {} {} {:?}", go.err(), second, done, seen));
    let kept = read_json(&cfg.state_dir.join("exam.json")).unwrap_or_default();
    let e = &kept[key];
    let r = |n: usize, k: &str| e["jobs"][n][k]["right"].clone();
    t.check("exam: what was right at once is not done again", r(0, "low") == json!(true) && e["jobs"][0]["high"].is_null(), e["jobs"][0].to_string());
    t.check("exam: what was wrong is tried once more, with more thinking", r(1, "low") == json!(false) && r(1, "high") == json!(true) && str_of(&e["jobs"][1]["low"], "why") == "the bridge is too short", e["jobs"][1].to_string());
    t.check("exam: what stays wrong is wrong, with the check's own words", r(2, "high") == json!(false) && str_of(&e["jobs"][2]["high"], "why").contains("7, not 8"), e["jobs"][2].to_string());
    t.check("exam: a declined job is not done, and nobody else is asked", str_of(&e["jobs"][3]["low"], "why") == "It declined this job." && r(3, "high") == json!(false), e["jobs"][3].to_string());
    t.check("exam: what would need a person is declined, and the job goes on", !far.exists() && r(4, "low") == json!(true), e["jobs"][4].to_string());
    let asked = std::fs::read_to_string(ab.join("claude.jsonl")).unwrap_or_default();
    let efforts: Vec<bool> = ["low", "high"].iter().map(|l| asked.contains(&format!("\"--effort\",\"{}\"", l))).collect();
    t.check("exam: first with little thinking, then with much", efforts == [true, true] && e["efforts"] == json!({"low": "low", "high": "high"}), format!("{:?} {}", efforts, e["efforts"]));
    let told = std::fs::read_to_string(ab.join("claude.jsonl.prompts")).unwrap_or_default();
    t.check("exam: the model gets the job, and neither its title nor its check", told.contains("Write pond.txt.") && !told.contains("title: a pond") && !told.contains("too short"), told.chars().take(300).collect::<String>());
    let line = of(&be.exam_view());
    t.check("exam: the result is said in words", str_of(&line, "line") == "2 of 5 right with little thinking (low), 3 with much (high)" && str_of(&line, "more").starts_with("Not right: a long log, a judgement."), line.to_string());
    let row = be.catalogue().into_iter().find(|m| m["provider"] == json!("claude") && m["id"] == json!("claude-sonnet-5-5")).unwrap_or_default();
    let shown = be.chat_catalogue()["list"].as_array().into_iter().flatten().find(|m| m["id"] == json!("claude-sonnet-5-5")).cloned().unwrap_or_default();
    t.check("exam: the numbers go with the model where one is chosen", row["exam"] == json!([2, 3, 5]) && shown["exam"] == row["exam"] && crate::ladder::missed(&[], "code", &row) == 400, format!("{} {}", row["exam"], shown["exam"]));
    let left = cfg.workspace.join(".exam").read_dir().map(|d| d.count()).unwrap_or(0);
    t.check("exam: nothing of it is left, and its project was in no list at any time", !seen.0 && left == 0 && be.projects_list().len() == before && be.lock().projects.recs.values().all(|r| !crate::exam::is(&cfg, r)) && !be.lock().index["chats"].to_string().contains("exam-"), format!("{} {}", seen.0, left));

    // ---- stopped: what came out before stays
    let _ = std::fs::remove_dir_all(&at);
    for n in 1..=3 {
        job(&format!("{}-slow", n), "code", "a slow one", "Wait.\n@sleep 20000\n@write pond.txt frogs", wrote);
    }
    let _ = be.exam_start(&claude());
    let begun = wait_until(20_000, || be.lock().projects.recs.values().any(|r| crate::exam::is(&cfg, r) && r["subs"].as_array().is_some_and(|l| l.iter().any(|s| s["status"] == json!("working")))));
    let t0 = now_ms();
    be.exam_stop();
    let over = wait_until(12_000, || be.exam_view()["run"].is_null());
    let v = be.exam_view();
    t.check("exam: Stop ends it at once, says so, and the result from before stays", begun && over && now_ms() - t0 < 12_000 && str_of(&v, "error").starts_with("The exam was stopped") && str_of(&of(&v), "line").starts_with("2 of 5"), format!("{} {} {}", begun, over, v["error"]));

    // (pressed before anything has begun, it counts just the same)
    let _ = be.exam_start(&claude());
    be.exam_stop();
    let over = wait_until(12_000, || be.exam_view()["run"].is_null());
    let v = be.exam_view();
    t.check("exam: Stop in the first moment ends it too", over && str_of(&v, "error").starts_with("The exam was stopped"), v["error"].to_string());

    // ---- a model that the account may not use: said once, not ten times
    let _ = std::fs::remove_dir_all(&at);
    for n in 1..=5 {
        job(&format!("{}-shut", n), "code", "one", "Try.\n@fail There's an issue with the selected model (claude-sonnet-5-5). It may not exist or you may not have access to it.", wrote);
    }
    let _ = be.exam_start(&claude());
    let over = wait_until(40_000, || be.exam_view()["run"].is_null());
    let v = be.exam_view();
    t.check("exam: one that does not answer here is said in plain words, and gets no number", over && str_of(&v, "error").contains("Your Claude account cannot use") && str_of(&of(&v), "line").starts_with("2 of 5"), format!("{} {}", over, v["error"]));

    // ---- Vabrik was closed in the middle of one
    let dir = cfg.workspace.join(".exam").join("ex-left");
    let _ = std::fs::create_dir_all(&dir);
    let _ = be.project_create("Exam of x", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
    let was = be.lock().projects.recs.values().filter(|r| crate::exam::is(&cfg, r)).count();
    be.exam_clean();
    t.check("exam: what one left behind is cleared at the next start", was == 1 && !dir.exists() && be.lock().projects.recs.values().all(|r| !crate::exam::is(&cfg, r)), format!("{}", was));
    desk_end(&be, pids);
}
