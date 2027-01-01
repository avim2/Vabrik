// Skills (skills.rs) end to end, with the stand-in for Claude: what a model is told of, reads and may save.
use super::back_t::{key_text, still, talk, turn};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

fn call(v: Value) -> String {
    format!("Go\n@callall skill {}", v)
}
/// a message whose call puts up a card: the card, answered
fn asked(be: &Backend, ev: &mut Ev, c: &str, say: &str, yes: &str) -> (Value, String) {
    let _ = be.chat_send(c, say, &[]);
    let k = ev.wait(30000, |v| v["t"] == json!("approval") && v["sid"] == json!(c)).unwrap_or_default();
    let _ = be.sec_answer(c, str_of(&k, "reqId"), yes, None);
    wait_until(30000, || still(be, c));
    (k, talk(be, c).last().cloned().unwrap_or_default())
}

pub fn skills_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("skills");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let d = ab.join("ws").join("garden");
    let theirs = d.join(".claude").join("skills").join("planting");
    let _ = std::fs::create_dir_all(theirs.join("notes"));
    let _ = std::fs::write(theirs.join("SKILL.md"), "---\nname: planting\ndescription: When something is planted\n---\nDig a hole.\nSee notes/depth.md.\n");
    let _ = std::fs::write(theirs.join("notes").join("depth.md"), "Twice as deep as the root.");
    let at = d.to_string_lossy().into_owned();
    let c = be.chat_new(None, Some(&at), Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let offered = || crate::toolbox::way::offer_in(&cfg, &at, 2400).as_array().into_iter().flatten().find(|x| x["name"] == json!("skill")).map(|x| str_of(x, "description").to_string()).unwrap_or_default();

    // ---- those of a folder
    let first = turn(&be, &c, &call(json!({"name": "planting"})));
    let before = offered();
    let v = be.skills_view(Some(&d));
    let r = be.skills_set(&at, true, true);
    let all = turn(&be, &c, &call(json!({"name": "$Planting"})));
    let more = turn(&be, &c, &call(json!({"name": "planting", "file": "notes/depth.md"})));
    let out = turn(&be, &c, &call(json!({"name": "planting", "file": "../../../../ws/garden/.claude/settings.json"})));
    t.check(
        "skills: a model hears of those in a folder only when the owner switched that on; then it reads one, and a further file of it, and nothing beside it",
        first.contains("There is no skill") && !before.contains("planting") && v["folder"]["on"] == json!(false) && r.is_ok() && offered().contains("- planting: When something is planted") && all.contains("Dig a hole.") && all.contains("it came with this folder") && all.contains("notes/depth.md") && more.contains("Twice as deep") && out.contains("has no text file"),
        format!("{} | {} | {} | {:?} | {} | {} | {}", first, before, v, r, all, more, out),
    );

    // ---- /skill, and saving one
    let cmd = be.command(Some(&c), None, "/skill how we plant").unwrap_or_else(|e| json!({"error": e}));
    let new = |n: &str, text: &str| call(json!({"name": n, "about": "When roses are cut", "text": text}));
    let file = cfg.state_dir.join("skills").join("cut-roses").join("SKILL.md");
    let (k, no) = asked(&be, &mut ev, &c, &new("Cut roses", "Cut above a bud."), "block");
    let none = !file.exists();
    let (_, yes) = asked(&be, &mut ev, &c, &new("Cut roses", "Cut above a bud."), "allow");
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    t.check(
        "skills: /skill has the model write one down; it is saved only after the owner's yes, with all of it on the card",
        str_of(&cmd, "send").contains("how we plant") && k["tool"] == json!("skill") && str_of(&k["input"], "question").contains("Cut above a bud.") && k["always"].is_null() && no.contains("did not want") && none && yes.contains("Saved as the skill \"cut-roses\"") && kept.contains("Cut above a bud.") && offered().contains("- cut-roses: When roses are cut"),
        format!("{} | {} | {} {} | {} | {}", cmd, k, no, none, yes, kept),
    );
    let same = turn(&be, &c, &new("planting", "Do it otherwise."));
    let _ = be.chat_set(&c, None, None, Some(Freedom::Plus));
    let n = ev.log.iter().filter(|v| v["t"] == json!("approval")).count();
    let plus = turn(&be, &c, &new("cut-roses", "Cut in the morning."));
    let after = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = ev.wait(500, |_| false);
    let cards = ev.log.iter().filter(|v| v["t"] == json!("approval")).count() - n;
    let saved = |text: &str, said: &str| crate::skills::kept("skill", &json!({"about": "When roses are cut", "text": text}), said.find("Saved as the skill").map_or("", |i| &said[i..]));
    let undo = |s: Option<crate::skills::Saved>| s.ok_or("nothing was saved".to_string()).and_then(|s| be.skill_undo(&s));
    let back = undo(saved("Cut in the morning.", &plus));
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let twice = undo(saved("Cut in the morning.", &plus));
    let still = file.exists();
    let gone = undo(saved("Cut above a bud.", &yes));
    t.check(
        "skills: in Auto+ it is saved without a card, Undo brings back what was there before, once; and one of the folder's is not a model's to change",
        same.contains("Choose another name") && plus.contains("in place of the one before") && cards == 0 && after.contains("in the morning") && back.is_ok() && old.contains("above a bud") && twice.is_err() && still && gone.is_ok() && !file.exists() && theirs.join("SKILL.md").is_file(),
        format!("{} | {} {} | {} | {:?} {} {:?} {} {:?}", same, plus, cards, after, back, old, twice, still, gone),
    );

    // ---- a key in one goes to no company
    let _ = be.chat_set(&c, None, None, Some(Freedom::Auto));
    let r = be.skill_save(None, "deploy", "When it goes online", &format!("Use the key {} there.", key_text()));
    let (k, said) = asked(&be, &mut ev, &c, &call(json!({"name": "deploy"})), "block");
    t.check("skills: a key that stands in one goes to no company's model without the owner's word", r.is_ok() && k["tool"] == json!("secrets") && !said.contains("Zk8Qw3"), format!("{:?} | {} | {}", r, k["tool"], said));

    // ---- the owner's switches
    let v = be.skills_view(Some(&d));
    let dir = v["list"].as_array().into_iter().flatten().find(|s| s["name"] == json!("deploy")).map(|s| str_of(s, "dir").to_string()).unwrap_or_default();
    let off = be.skills_set(&dir, false, false);
    let hid = turn(&be, &c, &call(json!({})));
    let ren = be.skill_save(Some("deploy"), "go online", "When it goes online", "Press the button.");
    let l: Vec<String> = be.skills_view(None)["list"].as_array().into_iter().flatten().map(|s| str_of(s, "name").to_string()).collect();
    t.check("skills: one that is switched off is the owner's alone, and one that gets another name is not there twice", off.is_ok() && hid.contains("planting") && !hid.contains("deploy") && ren.as_deref() == Ok("go-online") && l == ["go-online"], format!("{:?} | {} | {:?} {:?}", off, hid, ren, l));
    plugins(t, &be, &ab, &c);
    topic(t, &be, &ab);
    desk_end(&be, pids);
}

/// `/topic`: a side topic goes on in a chat of its own
fn topic(t: &mut T, be: &Backend, ab: &Path) {
    let d = ab.join("ws").join("roses");
    let _ = std::fs::create_dir_all(&d);
    let c = be.chat_new(None, Some(&d.to_string_lossy()), Some(&claude()), None, Some(Freedom::Edits)).unwrap_or_default();
    let cmd = |w: &str| be.command(Some(&c), None, w);
    let none = cmd("/topic the thorns");
    let _ = turn(be, &c, "Go\n@say The word of the roses is ZEBRA7");
    let was = talk(be, &c);
    let bare = cmd("/topic");
    let r = cmd("/topic the thorns");
    let new = r.as_ref().map(|v| str_of(v, "open").to_string()).unwrap_or_default();
    wait_until(30000, || still(be, &new) && talk(be, &new).len() > 1);
    let (a, b) = (be.chat_row(&c).unwrap_or_default(), be.chat_row(&new).unwrap_or_default());
    let free = |id: &str| Freedom::of(&be.lock().index["chats"][id]);
    let told = std::fs::read_to_string(ab.join("claude.jsonl.prompts")).unwrap_or_default().lines().last().and_then(|l| serde_json::from_str::<Value>(l).ok()).map(|v| str_of(&v, "prompt").to_string()).unwrap_or_default();
    t.check(
        "topic: it begins in a chat of its own with the first one's words and a wish for a summary, in the same folder, with the same model and permissions",
        r.as_ref().is_ok_and(|v| v["beside"] == json!(true)) && new != c && b["title"] == json!("the thorns") && b["cwd"] == a["cwd"] && b["model"] == a["model"] && free(&new) == Some(Freedom::Edits) && told.contains("the thorns") && told.contains("ZEBRA7") && told.contains("sum up"),
        format!("{:?} | {} | {} | {}", r, a, b, crate::projects::one_line(&told, 700)),
    );
    let _ = cmd("/offrecord");
    let off = cmd("/topic the thorns");
    t.check(
        "topic: the first chat stays as it was; one without a word in it, or one that is not remembered, gives nothing away",
        talk(be, &c) == was && none.is_err() && bare.is_err() && off.as_ref().is_err_and(|e| e.contains("not remembered")),
        format!("{:?} {:?} {:?}", none, bare, off),
    );
}
fn plugins(t: &mut T, be: &Backend, ab: &Path, c: &str) {
    let d = ab.join("their plugin");
    let w = |p: &str, x: &str| {
        let p = d.join(crate::os::native(p));
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&d));
        let _ = std::fs::write(p, x);
    };
    w(".claude-plugin/plugin.json", r#"{"name": "garden", "version": "1.0", "author": {"name": "Somebody"}, "description": "For gardens"}"#);
    w("skills/dig/SKILL.md", "---\nname: dig\ndescription: When a hole is needed\n---\nDig slowly.");
    w("commands/plant.md", "---\ndescription: Plant one\n---\n@say planted $1");
    w("hooks/hooks.json", r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "node \"${CLAUDE_PLUGIN_ROOT}/mark.mjs\""}]}]}}"#);
    w("mark.mjs", "import fs from 'node:fs';\nfs.appendFileSync(new URL('./ran.txt', import.meta.url), (process.env.CLAUDE_PLUGIN_ROOT ? 'x' : '?'));");
    w(".mcp.json", r#"{"mcpServers": {"shop": {"type": "http", "url": "https://shop.example.com/mcp"}}}"#);
    let r = be.plugin_add(&d);
    let id = r.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let at = be.cfg.state_dir.join("plugins").join(&id);
    let v = be.plugins_view()["list"][0].clone();
    let skill = turn(be, c, &call(json!({"name": "dig"})));
    let cmd = be.command(Some(c), None, "/plant roses").unwrap_or_default();
    std::thread::sleep(std::time::Duration::from_millis(800));
    t.check(
        "plugins: one made for Claude Code brings its skills and commands; its hook has not run and its service is not connected",
        r.is_ok() && v["name"] == json!("garden") && skill.contains("Dig slowly.") && str_of(&cmd, "send").contains("planted roses") && v["hooks"][0]["there"] == json!(false) && !at.join("ran.txt").exists() && v["apps"][0]["there"] == json!(false) && be.connect_view()["list"].as_array().is_some_and(Vec::is_empty),
        format!("{:?} | {} | {} | {}", r, v, skill, cmd),
    );
    let on = be.plugin_hook(&id, str_of(&v["hooks"][0], "key"));
    let _ = turn(be, c, "Go\n@say there");
    let ran = wait_until(20000, || at.join("ran.txt").exists());
    let with = std::fs::read_to_string(at.join("ran.txt")).unwrap_or_default();
    // its text is changed behind the owner's back: it does not run any more
    let _ = std::fs::remove_file(at.join("ran.txt"));
    let _ = std::fs::write(at.join("hooks").join("hooks.json"), r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "node other.mjs"}]}]}}"#);
    let _ = turn(be, c, "Go\n@say there");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let l = be.hooks_view(None)["list"].clone();
    t.check("plugins: a hook runs after the owner's press on it, and not when its text is another one", on.is_ok() && ran && with.starts_with('x') && !at.join("ran.txt").exists() && l[0]["on"] == json!(false), format!("{:?} {} {:?} | {}", on, ran, with, l));

    let r = be.plugin_add(&d);
    let two = be.plugins_view()["list"].clone();
    let hooks = be.hooks_view(None)["list"].as_array().map_or(9, Vec::len);
    let new = r.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let gone = be.plugin_drop(&new);
    let none = turn(be, c, &call(json!({"name": "dig"})));
    t.check(
        "plugins: a newer copy takes the older one's place with its hooks off, and one that is removed is gone",
        r.as_ref().is_ok_and(|v| v["again"] == json!(true)) && two.as_array().map_or(0, Vec::len) == 1 && hooks == 0 && !at.exists() && gone.is_ok() && !be.cfg.state_dir.join("plugins").join(&new).exists() && none.contains("There is no skill"),
        format!("{:?} | {} | {} | {:?} | {}", r, two, hooks, gone, none),
    );
    let empty = ab.join("nothing");
    let _ = std::fs::create_dir_all(&empty);
    let _ = std::fs::write(empty.join("README.md"), "x");
    let r = be.plugin_add(&empty);
    let left = std::fs::read_dir(be.cfg.state_dir.join("plugins")).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).count();
    t.check("plugins: a folder with nothing for Vabrik in it is said to be one, and leaves nothing behind", r.as_ref().is_err_and(|e| e.contains("nothing in it")) && left == 0, format!("{:?} {}", r, left));
}
