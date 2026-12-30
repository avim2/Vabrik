// The game kit for Godot (gamekit.rs) end to end, with the stand-in updater and the stand-in for Claude: when it is suggested, what "Not
// now" does, what the models are told, what of it is read without a card, and what a phone sees. Nothing is downloaded and no game built.
use super::arch_t::{last_sub, sub_by, tool_allowing};
use super::back_t::turn;
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::freedom::Freedom;
use crate::gamekit::{self, Line};
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn gamekit_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("gamekit");
    let kit = ab.join("the kit");
    let tool = crate::util::desk_dir(llm).join("test").join("fake-updates.py");
    unsafe { std::env::set_var("QD_UPDATES_PY", &tool) };
    let (be, rx, cfg) = desk(&ab, llm, &[("QD_GAMEKIT", kit.to_string_lossy().into_owned())]);
    let mut ev = Ev { rx, log: vec![] };
    let ws = ab.join("ws");
    let (comets, shop, rocks) = (ws.join("comets"), ws.join("shop"), ws.join("asteroids"));
    for d in [&comets, &shop, &rocks] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(comets.join("project.godot"), "[application]\n");
    let free = || wait_until(20000, || be.updates_job().is_null());
    let line = |d: &Path, w: &str| be.kit_line(d, w);

    // ---- suggested where Godot is used, and nowhere else
    let first = (line(&comets, ""), line(&shop, "a web shop"), line(&shop, "A game with Godot"));
    let looked = be.kit_look().is_ok() && free();
    let then = (line(&comets, ""), line(&shop, "a web shop"), line(&shop, "A game with Godot"));
    t.check(
        "game kit: suggested where a project uses Godot, by its files or its words, and nowhere else; nothing is fetched for it",
        !cfg!(windows) || (first == (Line::Look, Line::None, Line::Look) && looked && then == (Line::Get, Line::None, Line::Get) && !kit.exists()),
        format!("{:?} {} {:?}", first, looked, then),
    );
    if !cfg!(windows) {
        desk_end(&be, pids);
        return;
    }
    let (h, w, yes) = gamekit::words(&line(&comets, ""), &be.kit_state(), false);
    t.check("game kit: the line names its size and what else it needs before anybody says yes", yes == "Get it" && w.contains("570 MB to download, 700 MB on the drive") && w.contains("Microsoft"), format!("{} {}", h, w));
    let no = be.kit_put(&shop, false);
    t.check("game kit: \"Not now\" holds for that project, and for that one alone", no.is_ok() && line(&shop, "A game with Godot") == Line::None && line(&comets, "") == Line::Get, "");

    // ---- fetched after a yes
    let yes = be.kit_put(&comets, true).is_ok() && be.kit_get().is_ok();
    let on_way = line(&comets, "");
    be.updates_stop();
    let stopped = free() && line(&comets, "") == Line::Again(String::new());
    let again = be.kit_get().is_ok() && free();
    let needs = line(&comets, "");
    let _ = std::fs::write(ab.join("the kit.tools"), "x");
    let done = be.kit_look().is_ok() && free() && line(&comets, "") == Line::None;
    t.check(
        "game kit: fetched after a yes; stopped, it can go on; what only the owner can get is named until it is there",
        yes && on_way == Line::Comes && stopped && again && matches!(needs, Line::Tools(_)) && done && gamekit::here(&cfg),
        format!("{} {:?} {} {} {:?} {}", yes, on_way, stopped, again, needs, done),
    );
    let env = clean_env(&cfg);
    let path = env.iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).map(|x| x.1.clone()).unwrap_or_default();
    t.check("game kit: every program that Vabrik starts finds it by name, behind all that the PC has itself", path.ends_with(&*kit.to_string_lossy()), path.chars().rev().take(80).collect::<String>());

    // ---- what the models are told, and what they may read
    let log = ab.join("claude.jsonl.prompts");
    let told = |f: &dyn Fn()| {
        let n = std::fs::read_to_string(&log).unwrap_or_default().len();
        f();
        std::fs::read_to_string(&log).unwrap_or_default().get(n..).unwrap_or_default().to_string()
    };
    let chat = |d: &Path, f: Freedom| be.chat_new(None, Some(&d.to_string_lossy()), Some(&claude()), None, Some(f)).unwrap_or_default();
    let (a, b) = (chat(&comets, Freedom::Manual), chat(&shop, Freedom::Manual));
    let (ta, tb) = (told(&|| drop(turn(&be, &a, "@say hello"))), told(&|| drop(turn(&be, &b, "@say hello"))));
    t.check("game kit: a chat in that project is told how to use it, one in another project is not", ta.contains("bgd init") && ta.contains("guide.md") && !tb.is_empty() && !tb.contains("bgd"), format!("{} {}", ta.contains("bgd init"), tb.contains("bgd")));
    let cards = |ev: &mut Ev, c: &str, say: String| {
        let _ = ev.wait(50, |_| false);
        let m = ev.mark();
        let _ = be.chat_send(c, &say, &[]);
        let end = now_ms() + 60_000;
        let mut n = 0;
        while now_ms() < end {
            if let Some(v) = ev.wait(150, |v| v["t"] == json!("approval") && v["sid"] == json!(c)) {
                n += 1;
                let _ = be.session_approval(c, str_of(&v, "reqId"), false);
            }
            let l = ev.since(m);
            if l.iter().any(|v| v["t"] == json!("turn_over") && v["sid"] == json!(c)) || (super::back_t::still(&be, c) && super::back_t::talk(&be, c).last().is_some_and(|x| x.contains("over now"))) {
                break;
            }
        }
        n
    };
    let p = |x: &str| kit.join(crate::os::native(x)).to_string_lossy().into_owned();
    let guide = cards(&mut ev, &a, format!("@readask {}\n@say over now 1", p("docs/guide.md")));
    let other = cards(&mut ev, &a, format!("@readask {}\n@say over now 2", p(".toolchain/tmp/other/own.blood")));
    let write = cards(&mut ev, &a, format!("@write {} x\n@say over now 3", p("docs/guide.md")));
    t.check(
        "game kit: its guide is read without a card in the most careful mode too; another project's part of it, and any change to it, ask",
        (guide, other, write) == (0, 1, 1) && std::fs::read_to_string(p("docs/guide.md")).is_ok_and(|x| x == "the guide"),
        format!("{} {} {}", guide, other, write),
    );
    let c = chat(&comets, Freedom::Auto);
    let build = cards(&mut ev, &c, "@bash bgd build\n@bash bgd test\n@bash godot --headless --path . --import\n@say over now 4".into());
    t.check("game kit: in Auto it builds, tests and starts the game without a question", build == 0, build.to_string());

    // ---- a team: who builds is told all of it, who only looks where the guide is
    let r = be.project_create("Comets", &comets.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
    let pid = r.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let team = json!([{"name": "coder", "model": claude(), "maxCopies": 1, "permission": "run", "job": "writes code"}, {"name": "judge", "model": claude(), "maxCopies": 1, "permission": "read", "job": "judges"}]);
    let _ = be.project_set_roster(&pid, team.as_array().unwrap());
    let sid = be.project_session_new(&pid).map(|s| str_of(&s, "id").to_string()).unwrap_or_default();
    let mut of = |role: &str| {
        let n = std::fs::read_to_string(&log).unwrap_or_default().len();
        let _ = tool_allowing(&be, &mut ev, ToolCtx::lead(&be, &pid, &sid), json!({"tool": "delegate", "role": role, "task": format!("@say the {} looked", role)}));
        let id = str_of(&last_sub(&be, &pid, role), "id").to_string();
        wait_until(30000, || !matches!(str_of(&sub_by(&be, &pid, &id), "status"), "working" | "queued" | "waiting"));
        std::fs::read_to_string(&log).unwrap_or_default().get(n..).unwrap_or_default().to_string()
    };
    let (coder, judge) = (of("coder"), of("judge"));
    t.check("game kit: in a team who runs commands is told how to use it, and who only looks where its guide is", coder.contains("bgd init") && judge.contains("Its guide is") && !judge.contains("bgd init"), format!("{:?}", r.err()));

    // ---- on a phone: the switch; and the line for a project that has not answered yet
    let page = |id: &str| be.set_page("p:", id).map(|v| v["items"].to_string()).unwrap_or_default();
    let who = crate::phonefiles::Who { fp: "t", key: "t", cid: 0 };
    let has = page(&pid).contains("Game kit for Godot");
    let off = be.set_do(&who, "p:", &pid, "kit", &json!(false), None).is_ok() && gamekit::said(&cfg, &comets) == Some(false) && gamekit::told(&cfg, &comets, true).is_empty();
    let q = be.project_create("Asteroids", &rocks.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let _ = std::fs::write(rocks.join("project.godot"), "");
    let asks = page(&q);
    let use_it = be.set_do(&who, "p:", &q, "kit:yes", &Value::Null, None).is_ok() && gamekit::on(&cfg, &rocks);
    t.check("game kit: a phone has the project's switch, and the line where the kit is there already", has && off && asks.contains("Use it") && asks.contains("Not now") && use_it, format!("{} {} {} {:?} {}", has, off, use_it, be.set_do(&who, "p:", &q, "kit:yes", &Value::Null, None).err(), asks.chars().take(700).collect::<String>()));
    let dropped = be.kit_drop().is_ok() && free() && !kit.exists() && line(&rocks, "") == Line::None;
    let far = be.set_do(&who, "p:", &pid, "kit:yes", &Value::Null, None);
    t.check("game kit: deleted, it is told to nobody and nobody is asked again; a phone cannot order the download", dropped && gamekit::told(&cfg, &rocks, true).is_empty() && far.is_err(), format!("{} {:?}", dropped, far));
    unsafe { std::env::remove_var("QD_UPDATES_PY") };
    desk_end(&be, pids);
}
