// Playbooks (playbooks.rs): the starters, save, apply (a new project in two calls, an existing one), export, import, the
// secrets promise and the locked-folder promise. Test mode with stand-in cards that are never started: applying a playbook
// starts no model, so no process runs here.
use super::T;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

fn card(id: &str, py: &Path, port: u16) -> Value {
    json!({"id": id, "label": format!("{} (test)", id), "description": "stand-in (never started)", "kind": "llama-server",
        "server": {"command": py.to_string_lossy(), "args": ["-c", "pass"], "port": port},
        "api": {"modelId": "qwen4", "contextWindow": 65536, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off", "low", "high"], "effortDefault": "high"}, "guard": {"budgetChars": 12345}})
}
fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}
fn roles(p: &Value) -> Vec<String> {
    p["roster"].as_array().map(|a| a.iter().map(|r| format!("{}={}/{}", str_of(r, "name"), str_of(&r["model"], "provider"), str_of(&r["model"], "id"))).collect()).unwrap_or_default()
}
fn has_rule(p: &Value, kind: &str) -> bool {
    p["rules"].as_array().map(|a| a.iter().any(|r| r["kind"] == json!(kind) && r["default"] != json!(true))).unwrap_or(false)
}
fn rep_has(v: &Value, part: &str, needle: &str) -> bool {
    v["playbookReport"][part].as_array().map(|a| a.iter().any(|x| js_string(x).contains(needle))).unwrap_or(false)
}

pub fn pb_e2e(t: &mut T, llm: &Path, base: &Path) {
    let fb = base.join("pb");
    let ws = fb.join("ws");
    let cards = fb.join("cards");
    let src = ws.join("src");
    let locked_root = ws.join("private");
    for d in [&cards, &src, &locked_root.join("prog"), &ws.join("new1"), &ws.join("new2"), &ws.join("new3"), &ws.join("out")] {
        let _ = std::fs::create_dir_all(d);
    }
    let py = crate::os::python_in(&llm);
    let _ = write_json(&cards.join("model-x.json"), &card("model-x", &py, super::port(8141)));
    let _ = write_json(&cards.join("rev-glimmer.json"), &card("rev-glimmer", &py, super::port(8142)));
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", cards.to_string_lossy().into());
    over.insert("QD_SESSIONS", fb.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", fb.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", fb.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", fb.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", locked_root.to_string_lossy().into());
    over.insert("QD_CLAUDE_BIN", crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-claude.mjs")).to_string_lossy().into());
    over.insert("QD_CLAUDE_CONFIG", fb.join("claude-config").to_string_lossy().into());
    over.insert("QD_AGY_BIN", crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-agy.mjs")).to_string_lossy().into());
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, _rx) = Shared::new(cfg.clone());
    let pdir = crate::playbooks::dir(&cfg);
    let cs = crate::cards::load_cards(&cards, true);
    t.check("playbooks: (setup) two stand-in cards, never started", cs.len() == 2 && cs.iter().all(|c| c["valid"] == json!(true)), format!("{:?}", cs.iter().map(|c| c["error"].clone()).collect::<Vec<_>>()));

    // ---------------------------------------------------------------- starters and the folder
    let list = be.playbooks_list();
    let names: Vec<String> = list.iter().map(|p| str_of(p, "name").to_string()).collect();
    t.check(
        "playbooks: the three starters are written to state\\playbooks with the README",
        names.iter().any(|n| n == "Local only (Qwen executor + Glimmer judge)") && names.iter().any(|n| n == "Claude architect + local workers") && names.iter().any(|n| n == "Mixed cloud (Claude architect, Gemini designer, local coder)") && pdir.join("README.md").is_file() && list.iter().all(|p| p["error"].is_null()),
        format!("{:?}", names),
    );
    let _ = std::fs::remove_file(pdir.join("mixed-cloud.json"));
    let again = be.playbooks_list();
    t.check("playbooks: a starter the owner deleted is not written again", again.len() == 2 && !pdir.join("mixed-cloud.json").exists(), format!("{}", again.len()));
    let _ = std::fs::write(pdir.join("mixed-cloud.json"), include_str!("../playbooks/mixed-cloud.json"));
    let _ = std::fs::write(pdir.join("broken.json"), "{ not json");
    let _ = std::fs::write(pdir.join("hand.json"), json!({"format": "vabrik-playbook", "version": 1, "name": "Hand edited", "architect": {"provider": "local", "id": "model-x"}, "roster": [{"name": "coder", "model": {"provider": "local", "id": "model-x"}, "permission": "write"}], "colour": "blue"}).to_string());
    let l2 = be.playbooks_list();
    let broken = l2.iter().find(|p| p["file"] == json!("broken.json")).cloned().unwrap_or(json!({}));
    let hand = l2.iter().find(|p| p["file"] == json!("hand.json")).cloned().unwrap_or(json!({}));
    t.check(
        "playbooks: hand-edited files are read again on every list (a broken one is listed with its error, an unknown field is named)",
        str_of(&broken, "error").starts_with("not valid JSON") && hand["name"] == json!("Hand edited") && hand["notes"].as_array().map(|a| a.iter().any(|n| js_string(n).contains("colour"))).unwrap_or(false),
        format!("{} {}", broken, hand["notes"]),
    );
    let _ = std::fs::remove_file(pdir.join("broken.json"));

    // ---------------------------------------------------------------- save from a project
    let pr = be.project_create("Source", &src.to_string_lossy(), &json!({"provider": "local", "id": "model-x"}), None);
    let spid = pr.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let _ = be.project_set_roster(&spid, &[
        json!({"name": "coder", "model": {"provider": "local", "id": "model-x"}, "maxCopies": 1, "permission": "write", "thinking": "high", "job": "writes code"}),
        json!({"name": "judge", "model": {"provider": "local", "id": "rev-glimmer"}, "maxCopies": 2, "permission": "read", "thinking": "low", "job": "reviews diffs"}),
    ]);
    let _ = be.project_contract_set(&spid, "coder", "builds and passes", &["Files changed".to_string(), "Tests run".to_string()]);
    let token = format!("ghp_{}", "Pb7xK2m9PL4rT8wZb3NcV5yH1jD6fG0sA2eR");
    let _ = be.project_tests_set(&spid, &format!("set GH_TOKEN={} && python check.py", token), 120);
    let _ = be.project_holdout_cmd_set(&spid, "python -X utf8 {checks_file}");
    let _ = be.project_queue_mode(&spid, "auto");
    let _ = be.project_policy_set(&spid, "gitCommit", &json!(true));
    let _ = be.project_policy_set(&spid, "webCloud", &json!({"read": true, "write": false, "run": false}));
    let _ = be.add_rule(&spid, json!({"role": "coder", "kind": "command", "command": "python check.py", "label": "coder running exactly `python check.py`"}), "owner");
    let _ = be.add_rule(&spid, json!({"role": "coder", "kind": "edit-file", "path": src.join("docs").join("notes.md").to_string_lossy(), "label": "x"}), "owner");
    let _ = be.model_note_set("local", "rev-glimmer", "Glimmer-test: good reviewer, slow.", "normal");
    let _ = be.project_brief_set(&spid, "SECRET-FREE BRIEF MARKER");
    let saved = be.playbook_save(&spid, "Team A", "the source project's setup");
    let file = saved.as_ref().map(|v| pdir.join(str_of(v, "file"))).unwrap_or_default();
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let fv: Value = serde_json::from_str(&text).unwrap_or(json!({}));
    t.check(
        "playbooks: Save writes the project's roster (models, permissions), contracts, rules, policies, hidden-checks command, queue mode and note references",
        saved.is_ok() && fv["roster"].as_array().map(|a| a.len()) == Some(2) && fv["roster"][1]["permission"] == json!("read") && fv["roster"][1]["maxCopies"] == json!(2)
            && fv["contracts"]["coder"]["done"] == json!("builds and passes") && fv["policies"]["gitCommit"] == json!(true) && fv["holdoutCmd"] == json!("python -X utf8 {checks_file}")
            && fv["queueMode"] == json!("auto") && fv["notesRefs"].as_array().map(|a| a.contains(&json!("local/rev-glimmer"))).unwrap_or(false)
            && fv["rules"].as_array().map(|a| a.iter().any(|r| r["kind"] == json!("command") && r["command"] == json!("python check.py")) && a.iter().any(|r| r["kind"] == json!("edit-file") && r["path"] == json!(crate::os::native("docs/notes.md")))).unwrap_or(false),
        format!("{:?} {}", saved.as_ref().err(), text.chars().take(400).collect::<String>()),
    );
    t.check(
        "playbooks: Save never carries secrets (the test command holding a token is left out and named) nor logs, board, brief or note text",
        !text.contains(&token) && !text.contains("ghp_") && fv["tests"].is_null() && fv["withheld"] == json!(["tests.cmd"]) && saved.as_ref().map(|v| v["withheld"] == json!(["tests.cmd"])).unwrap_or(false)
            && !text.contains("SECRET-FREE BRIEF MARKER") && !text.contains("good reviewer") && !text.contains("ruleLog") && !text.contains("egress") && !text.contains("policyLog") && !text.contains(serde_json::to_string(&src.to_string_lossy()).unwrap_or_default().trim_matches('"')),
        text.chars().take(300).collect::<String>(),
    );
    let _ = be.project_tests_set(&spid, "python check.py", 120);
    let saved2 = be.playbook_save(&spid, "Team A", "again");
    let f2: Value = read_json(&file).unwrap_or(json!({}));
    t.check("playbooks: saving under the same name replaces that playbook (now with its test command)", saved2.as_ref().map(|v| v["file"] == json!(str_of(saved.as_ref().unwrap_or(&json!({})), "file"))).unwrap_or(false) && f2["tests"]["cmd"] == json!("python check.py") && f2["tests"]["timeoutS"] == json!(120) && f2.get("withheld").is_none(), f2["tests"].to_string());

    // ---------------------------------------------------------------- a new project from a playbook
    let n1 = be.project_from_playbook("Team A", &ws.join("new1").to_string_lossy(), "");
    let n1p = n1.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let p1 = proj(&be, &n1p);
    let pol1 = be.policy_effective(&n1p);
    t.check(
        "playbooks: a new project from a playbook in one call (name from the folder): roster, contracts, test and hidden-checks commands, queue mode",
        n1.is_ok() && p1["name"] == json!("new1") && roles(&p1) == vec!["coder=local/model-x", "judge=local/rev-glimmer"] && p1["roster"][1]["thinking"] == json!("low")
            && p1["contracts"]["coder"]["done"] == json!("builds and passes") && p1["tests"]["cmd"] == json!("python check.py") && p1["holdoutCmd"] == json!("python -X utf8 {checks_file}") && p1["queue"]["mode"] == json!("auto"),
        format!("{:?} {:?}", n1.as_ref().err(), roles(&p1)),
    );
    let log_by = p1["policyLog"].as_array().map(|a| a.iter().all(|e| str_of(e, "by") == "owner (playbook Team A)")).unwrap_or(false);
    t.check(
        "playbooks: its policies and rules are applied and logged as the owner's (playbook Team A); an edit-file rule is re-anchored in the new folder",
        pol1["gitCommit"] == json!(true) && pol1["webCloud"]["read"] == json!(true) && log_by && has_rule(&p1, "command")
            && p1["rules"].as_array().map(|a| a.iter().any(|r| r["kind"] == json!("edit-file") && str_of(r, "path").to_lowercase().contains("new1") && str_of(r, "by") == "owner (playbook Team A)")).unwrap_or(false),
        format!("{} {}", pol1, p1["rules"]),
    );
    t.check("playbooks: the report names the owner's note the playbook relies on", rep_has(n1.as_ref().unwrap_or(&json!({})), "applied", "owner's note on local/rev-glimmer in use"), n1.as_ref().map(|v| v["playbookReport"].to_string()).unwrap_or_default());

    // starters: substitution on this PC, the flow in the architect's standing instructions
    let n2 = be.project_from_playbook("Local only (Qwen executor + Glimmer judge)", &ws.join("new2").to_string_lossy(), "Local team");
    let n2p = n2.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let p2 = proj(&be, &n2p);
    let rep2 = n2.as_ref().map(|v| v["playbookReport"].clone()).unwrap_or(json!({}));
    t.check(
        "playbooks: a starter on a PC without its models: each local model by the playbook's match words (glimmer), else the first card, and the report says so",
        roles(&p2) == vec!["coder=local/model-x", "judge=local/rev-glimmer"] && p2["architect"]["id"] == json!("model-x")
            && rep_has(n2.as_ref().unwrap_or(&json!({})), "substituted", "is not on this PC; using rev-glimmer (test) instead"),
        format!("{:?} {}", roles(&p2), rep2),
    );
    let mem = std::fs::read_to_string(crate::board::memory_file(&cfg, &n2p)).unwrap_or_default();
    t.check(
        "playbooks: the playbook's flow goes into the architect's standing instructions (follow by default, log deviations with a reason)",
        mem.contains(crate::board::FLOW_HEAD) && mem.contains("Local only (Qwen executor + Glimmer judge)") && mem.contains("log it with decision_log") && mem.contains("1. Put each step on the board"),
        mem.chars().take(300).collect::<String>(),
    );
    t.check("playbooks: rules from a starter are Vabrik's two defaults only", p2["rules"].as_array().map(|a| a.len() == 2 && a.iter().all(|r| r["default"] == json!(true))).unwrap_or(false), p2["rules"].to_string());
    let n3 = be.project_from_playbook("Claude architect + local workers", &ws.join("new3").to_string_lossy(), "");
    let p3 = proj(&be, n3.as_ref().map(|v| str_of(v, "id")).unwrap_or(""));
    t.check(
        "playbooks: \"Claude architect + local workers\" on an ordinary folder: Claude Opus architect, cloud OK for Claude only, three local roles (reader x3)",
        p3["architect"] == json!({"provider": "claude", "id": "claude-opus-5-6"}) && p3["boundary"] == json!({"mode": "cloud-ok", "providers": ["claude"]}) && p3["roster"].as_array().map(|a| a.len()) == Some(3) && p3["roster"][0]["maxCopies"] == json!(3),
        format!("{:?} {} {}", n3.as_ref().err(), p3["architect"], p3["boundary"]),
    );
    let n4 = be.project_from_playbook("Mixed cloud (Claude architect, Gemini designer, local coder)", &ws.join("new3").to_string_lossy(), "Mixed");
    let p4 = proj(&be, n4.as_ref().map(|v| str_of(v, "id")).unwrap_or(""));
    t.check("playbooks: \"Mixed cloud\" on an ordinary folder: Gemini designer, local coder and judge, cloud OK for Claude and Gemini", roles(&p4).first().map(|s| s == "designer=gemini/gemini-4-neon").unwrap_or(false) && p4["boundary"]["providers"] == json!(["claude", "gemini"]), format!("{:?} {:?}", n4.as_ref().err(), roles(&p4)));

    // apply to an existing project
    let ap = be.playbook_apply(&n2p, "Hand edited");
    let pa = proj(&be, &n2p);
    t.check("playbooks: Apply on an existing project replaces its roster and records which playbook it came from", ap.is_ok() && roles(&pa) == vec!["coder=local/model-x"] && pa["playbook"]["name"] == json!("Hand edited") && pa["playbook"]["report"]["applied"].is_array(), format!("{:?} {:?}", ap.as_ref().err(), roles(&pa)));

    // ---------------------------------------------------------------- export and import
    let out = ws.join("out").join("team-a.json");
    let ex = be.playbook_export("Team A", &out.to_string_lossy());
    let ev: Value = read_json(&out).unwrap_or(json!({}));
    t.check("playbooks: Export writes the playbook file where the owner says", ex.is_ok() && ev["name"] == json!("Team A") && ev["format"] == json!("vabrik-playbook") && ev["roster"].as_array().map(|a| a.len()) == Some(2), format!("{:?}", ex.err()));
    let _ = std::fs::write(ws.join("out").join("other.json"), "{\"mine\": 1}");
    let ex2 = be.playbook_export("Team A", &ws.join("out").join("other.json").to_string_lossy());
    let ex3 = be.playbook_export("Team A", "relative.json");
    t.check("playbooks: Export never replaces a file that is not a playbook, and needs a full .json path", ex2.as_ref().err().map(|e| e.contains("not a Vabrik playbook")).unwrap_or(false) && ex3.is_err() && std::fs::read_to_string(ws.join("out").join("other.json")).unwrap_or_default() == "{\"mine\": 1}", format!("{:?} {:?}", ex2, ex3));
    let im = be.playbook_import(&out.to_string_lossy());
    t.check("playbooks: Import of a playbook with a name already used keeps both (\"Team A (imported)\")", im.as_ref().map(|v| v["name"] == json!("Team A (imported)")).unwrap_or(false) && be.playbook_get("Team A (imported)").is_ok(), format!("{:?}", im));
    let shared = ws.join("out").join("shared.json");
    let _ = std::fs::write(&shared, json!({"format": "vabrik-playbook", "version": 1, "name": "Shared", "architect": {"provider": "local", "id": "model-x"}, "apiKey": "not-kept",
        "roster": [{"name": "coder", "model": {"provider": "local", "id": "model-x"}, "permission": "run"}], "rules": [{"role": "coder", "kind": "command", "command": "git push origin main"}, {"role": "*", "kind": "edit-own-worktree", "default": true}]}).to_string());
    let im2 = be.playbook_import(&shared.to_string_lossy());
    let sh = std::fs::read_to_string(pdir.join(im2.as_ref().map(|v| str_of(v, "file")).unwrap_or("x"))).unwrap_or_default();
    t.check("playbooks: Import keeps only the known fields (an unknown one is named and not written)", im2.as_ref().map(|v| v["notes"].to_string().contains("apiKey")).unwrap_or(false) && !sh.contains("apiKey") && sh.contains("\"Shared\""), format!("{:?}", im2));
    let leak = ws.join("out").join("leak.json");
    let _ = std::fs::write(&leak, json!({"format": "vabrik-playbook", "version": 1, "name": "Leaky", "architect": {"provider": "local", "id": "model-x"},
        "roster": [{"name": "coder", "model": {"provider": "local", "id": "model-x"}, "job": format!("use token {}", token)}]}).to_string());
    let hidden = ws.join("out").join("hidden.json");
    let _ = std::fs::write(&hidden, json!({"format": "vabrik-playbook", "version": 1, "name": "Hidden", "architect": {"provider": "local", "id": "model-x"}, "extra": {"aws": format!("AKIA{}", "Q3ZT7XKD4MBN2P6W")}}).to_string());
    let im3 = be.playbook_import(&leak.to_string_lossy());
    let im4 = be.playbook_import(&hidden.to_string_lossy());
    let im5 = be.playbook_import(&ws.join("out").join("other.json").to_string_lossy());
    t.check(
        "playbooks: Import refuses a file that carries a secret (in a known field or an ignored one) and a file that is not a playbook",
        im3.as_ref().err().map(|e| e.starts_with("Not imported: roster[0].job looks like a secret") && !e.contains(&token)).unwrap_or(false) && im4.as_ref().err().map(|e| e.contains("extra.aws")).unwrap_or(false)
            && im5.as_ref().err().map(|e| e.contains("not a Vabrik playbook")).unwrap_or(false) && be.playbook_get("Leaky").is_err() && be.playbook_get("Hidden").is_err(),
        format!("{:?} {:?} {:?}", im3, im4, im5),
    );
    let _ = std::fs::write(pdir.join("planted.json"), std::fs::read_to_string(&leak).unwrap_or_default());
    t.check("playbooks: a file placed in the folder by hand that carries a secret is listed as unusable, never applied", be.playbook_get("Leaky").is_err() && be.playbooks_list().iter().any(|p| p["file"] == json!("planted.json") && str_of(p, "error").contains("looks like a secret")), "");
    let _ = std::fs::remove_file(pdir.join("planted.json"));
    let sp = be.project_from_playbook("Shared", &ws.join("new1").to_string_lossy(), "Shared team");
    let spp = proj(&be, sp.as_ref().map(|v| str_of(v, "id")).unwrap_or(""));
    t.check(
        "playbooks: a never-automatic rule in a playbook (git push) is left out, and a default rule the playbook does not list is removed",
        sp.is_ok() && !has_rule(&spp, "command") && rep_has(sp.as_ref().unwrap_or(&json!({})), "skipped", "never automatic") && spp["rules"].as_array().map(|a| a.len() == 1 && a[0]["kind"] == json!("edit-own-worktree")).unwrap_or(false),
        format!("{:?} {}", sp.as_ref().err(), spp["rules"]),
    );

    // ---------------------------------------------------------------- a locked (private) folder
    let lk = be.project_from_playbook("Mixed cloud (Claude architect, Gemini designer, local coder)", &locked_root.join("prog").to_string_lossy(), "");
    let lpid = lk.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let lp = proj(&be, &lpid);
    t.check(
        "playbooks: on a locked folder the cloud playbook stays local-only: local architect, the Gemini designer left out, each named in the report",
        lk.is_ok() && lp["boundary"]["mode"] == json!("local-only") && lp["architect"]["provider"] == json!("local") && roles(&lp).iter().all(|r| r.contains("=local/")) && !roles(&lp).iter().any(|r| r.starts_with("designer"))
            && rep_has(lk.as_ref().unwrap_or(&json!({})), "skipped", "this folder stays on this PC") && rep_has(lk.as_ref().unwrap_or(&json!({})), "skipped", "role \"designer\" left out") && rep_has(lk.as_ref().unwrap_or(&json!({})), "substituted", "architect: Claude Opus 5.6 cannot be used here"),
        format!("{:?} {:?} {}", lk.as_ref().err(), roles(&lp), lk.as_ref().map(|v| v["playbookReport"].to_string()).unwrap_or_default()),
    );
    let before = be.policy_effective(&lpid);
    let la = be.playbook_apply(&lpid, "Team A");
    let lp2 = proj(&be, &lpid);
    let after = be.policy_effective(&lpid);
    t.check(
        "playbooks: applying a looser playbook to a locked folder turns no policy on, adds no command or file rule, keeps the queue on owner click",
        la.is_ok() && after["gitCommit"] == before["gitCommit"] && after["gitCommit"] != json!(true) && after["webCloud"]["read"] != json!(true) && !has_rule(&lp2, "command") && !has_rule(&lp2, "edit-file")
            && lp2["queue"]["mode"] != json!("auto") && lp2["policies"].as_object().map(|o| o.is_empty()).unwrap_or(true)
            && rep_has(la.as_ref().unwrap_or(&json!({})), "skipped", "never turns a policy on") && rep_has(la.as_ref().unwrap_or(&json!({})), "skipped", "adds no command or single-file rule") && rep_has(la.as_ref().unwrap_or(&json!({})), "skipped", "waits until you press Apply"),
        format!("{:?} {} {}", la.as_ref().err(), after, lp2["rules"]),
    );
    let cl = be.playbook_apply(&lpid, "Claude architect + local workers");
    t.check("playbooks: a Claude architect playbook on a locked folder: the architect stays local", cl.is_ok() && proj(&be, &lpid)["architect"]["provider"] == json!("local") && proj(&be, &lpid)["boundary"]["mode"] == json!("local-only"), format!("{:?}", cl.as_ref().err()));

    // ---------------------------------------------------------------- after a restart
    be.shutdown();
    let (be2, _rx2) = Shared::new(cfg.clone());
    let r2 = proj(&be2, &n2p);
    let mem2 = crate::board::memory_text(&be2.lock().projects.recs.get(&n1p).cloned().unwrap_or(json!({})));
    t.check(
        "playbooks: after a restart the projects keep what the playbooks set (playbook record, rules, policies) and the folder lists the same playbooks",
        r2["playbook"]["name"] == json!("Hand edited") && be2.policy_effective(&n1p)["gitCommit"] == json!(true) && has_rule(&proj(&be2, &n1p), "command") && be2.playbook_get("Team A (imported)").is_ok() && be2.playbook_get("Team A").is_ok() && mem2.is_empty(),
        r2["playbook"].to_string(),
    );
    be2.shutdown();
}
