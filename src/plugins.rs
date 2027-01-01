// Plugins: a folder or a .zip with skills, commands, hooks and connectors that belong together, the way Claude Code keeps them
// (.claude-plugin\plugin.json, or none and the usual folders), or as Vabrik's own (vabrik-plugin.json, the same words in it). A single
// skill in a .zip counts too.
//
// What is fixed (docs/SECURITY.md, rule 36):
//   - only the owner adds one, in the window. It is copied into Vabrik's own folder, and nothing in it runs because it was added.
//   - its skills and commands are words: they are there at once, and each skill has its switch (skills.rs).
//   - each hook and each connector in it is shown as it stands and begins only with a press of the owner's on this one. When a newer copy of
//     the plugin comes in, its hooks are off again.
//   - from an archive come ordinary files below its own folder and nothing else: no way up, no links, a bound on their number and size.
use crate::core::Shared;
use crate::projects::one_line;
use crate::skills::Skill;
use crate::toolbox::zip::Zip;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const FILES: usize = 3_000;
const BYTES: u64 = 100 << 20;
const MOST: usize = 50;
/// where it says what it is; the first that is there counts
const HEADS: [&str; 2] = ["vabrik-plugin.json", ".claude-plugin/plugin.json"];

fn root(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("plugins")
}
fn file(cfg: &Config) -> PathBuf {
    root(cfg).join("list.json")
}
fn list(cfg: &Config) -> Vec<Value> {
    crate::store::read_state(&file(cfg), Value::is_object).and_then(|v| v["list"].as_array().cloned()).unwrap_or_default()
}
fn put(cfg: &Config, l: &[Value]) -> Result<(), String> {
    crate::store::write_json(&file(cfg), &json!({"list": l})).map_err(|e| e.to_string())
}
pub fn dir_of(cfg: &Config, id: &str) -> PathBuf {
    root(cfg).join(id)
}

// ------------------------------------------------------------------------------------------------ what is in one

fn small(p: &Path) -> Option<String> {
    if std::fs::symlink_metadata(p).ok()?.file_type().is_symlink() || p.metadata().ok()?.len() > 512 << 10 {
        return None;
    }
    std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string())
}
fn head(d: &Path) -> Value {
    HEADS.iter().find_map(|h| small(&d.join(crate::os::native(h)))).and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or(Value::Null)
}
/// the places a head names for one kind, beside the usual one; never outside the plugin
fn places(d: &Path, h: &Value, kind: &str, usual: &str) -> Vec<PathBuf> {
    let more: Vec<String> = match &h[kind] {
        Value::String(s) => vec![s.clone()],
        Value::Array(l) => l.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => vec![],
    };
    let mut o = vec![d.join(usual)];
    for m in more {
        if let Some(r) = plain(m.trim_start_matches("./")) {
            let p = d.join(r);
            if !o.contains(&p) {
                o.push(p);
            }
        }
    }
    o
}
/// a place inside, as a relative path of ordinary names; None for everything else
fn plain(t: &str) -> Option<PathBuf> {
    let t = t.replace('\\', "/");
    let t = t.trim_end_matches('/');
    let ok = |p: &str| !p.is_empty() && p != "." && p != ".." && !p.ends_with(['.', ' ']) && !p.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c));
    (!t.is_empty() && t.len() < 220 && t.split('/').all(ok)).then(|| t.split('/').collect())
}
fn skills_in(d: &Path, h: &Value) -> Vec<Skill> {
    let mut o = vec![];
    if d.join("SKILL.md").is_file() {
        o.extend(crate::skills::one(d, "a plugin"));
    }
    for p in places(d, h, "skills", "skills") {
        crate::skills::of(&p, "a plugin", &mut o);
    }
    o
}
/// (what it is called there, address or None, the program it would start)
fn apps_in(d: &Path, h: &Value) -> Vec<Value> {
    let v = match &h["mcpServers"] {
        Value::Object(_) => h["mcpServers"].clone(),
        Value::String(s) => plain(s.trim_start_matches("./")).and_then(|p| small(&d.join(p))).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null),
        _ => small(&d.join(".mcp.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null),
    };
    let v = if v["mcpServers"].is_object() { v["mcpServers"].clone() } else { v };
    v.as_object().into_iter().flatten().take(30).map(|(n, x)| {
        let args: Vec<&str> = x["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        json!({"name": one_line(n, 40), "url": x["url"].as_str().filter(|_| x["command"].is_null()), "program": x["command"].as_str().map(|c| one_line(&format!("{} {}", c, args.join(" ")), 200))})
    }).collect()
}
/// all of one: skills, commands, hooks, connectors, and what Vabrik has no use for
fn inside_of(d: &Path) -> Value {
    let h = head(d);
    let skills: Vec<Value> = skills_in(d, &h).iter().map(|s| json!({"name": s.name, "about": s.about, "dir": s.dir.to_string_lossy()})).collect();
    let commands: Vec<Value> = commands_in(d, &h).into_iter().map(|(n, what, _)| json!({"name": n, "what": what})).collect();
    let mut hooks = vec![];
    if h["hooks"].is_object() {
        hooks.extend(crate::hooks::written(&h, "plugin.json"));
    }
    for p in places(d, &h, "hooks", "hooks/hooks.json") {
        if let Some(v) = small(&p).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            hooks.extend(crate::hooks::written(&v, "hooks.json"));
        }
    }
    // (they name their own folder with a word that Claude Code fills in)
    let at = d.to_string_lossy().replace('\\', "/");
    for x in &mut hooks {
        x["cmd"] = json!(str_of(x, "cmd").replace("${CLAUDE_PLUGIN_ROOT}", &at).replace("$CLAUDE_PLUGIN_ROOT", &at));
    }
    let mut seen: Vec<String> = vec![];
    hooks.retain(|x| {
        let k = str_of(x, "key").to_string();
        !seen.contains(&k) && {
            seen.push(k);
            true
        }
    });
    let other: Vec<&str> = [("agents", "subagents"), ("output-styles", "answer styles"), (".lsp.json", "language servers"), ("themes", "colours"), ("monitors", "monitors")].iter().filter(|x| d.join(x.0).exists()).map(|x| x.1).collect();
    json!({"skills": skills, "commands": commands, "hooks": hooks, "apps": apps_in(d, &h), "other": other})
}
fn commands_in(d: &Path, h: &Value) -> Vec<(String, String, String)> {
    let mut o = vec![];
    for p in places(d, h, "commands", "commands") {
        crate::commands::walk(&p, "", 0, &mut o);
    }
    o
}
/// does this hook still stand in this plugin as it did?
pub fn holds(cfg: &Config, id: &str, piece: &str) -> bool {
    list(cfg).iter().any(|p| str_of(p, "id") == id) && inside_of(&dir_of(cfg, id))["hooks"].as_array().is_some_and(|l| l.iter().any(|h| str_of(h, "key") == piece))
}
/// the skills of every plugin that is here (skills.rs lists them with the others)
pub fn skills(cfg: &Config) -> Vec<Skill> {
    list(cfg).iter().flat_map(|p| {
        let d = dir_of(cfg, str_of(p, "id"));
        skills_in(&d, &head(&d))
    }).collect()
}
/// their commands: (name, what, words)
pub fn commands(cfg: &Config) -> Vec<(String, String, String)> {
    list(cfg).iter().flat_map(|p| {
        let d = dir_of(cfg, str_of(p, "id"));
        commands_in(&d, &head(&d))
    }).collect()
}

// ------------------------------------------------------------------------------------------------ bringing one in

/// copies a folder: ordinary files only
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    fn walk(from: &Path, to: &Path, deep: u8, n: &mut (usize, u64)) -> Result<(), String> {
        for e in std::fs::read_dir(from).map_err(|e| format!("The folder cannot be read: {}", e))?.flatten() {
            let (Ok(t), name) = (e.file_type(), e.file_name()) else { continue };
            if t.is_symlink() || name == ".git" || deep > 12 {
                continue;
            }
            let at = to.join(&name);
            if t.is_dir() {
                walk(&e.path(), &at, deep + 1, n)?;
                continue;
            }
            *n = (n.0 + 1, n.1 + e.metadata().map(|m| m.len()).unwrap_or(0));
            bound(*n)?;
            std::fs::create_dir_all(to).and_then(|_| std::fs::copy(e.path(), &at)).map_err(|e| format!("{} could not be copied: {}", name.to_string_lossy(), e))?;
        }
        Ok(())
    }
    walk(from, to, 0, &mut (0, 0))
}
fn bound(n: (usize, u64)) -> Result<(), String> {
    if n.0 > FILES || n.1 > BYTES {
        return Err(format!("That is too much for a plugin: at most {} files and {} MB.", FILES, BYTES >> 20));
    }
    Ok(())
}
/// unpacks an archive; one folder that holds all of it falls away
fn unpack(from: &Path, to: &Path) -> Result<(), String> {
    let z = Zip::open(from).map_err(|e| format!("{} cannot be opened: {}", from.file_name().unwrap_or_default().to_string_lossy(), e))?;
    let mut names: Vec<String> = z.names().filter(|n| !n.ends_with('/') && !n.starts_with("__MACOSX/") && !n.contains("/.git/") && !n.starts_with(".git/")).map(String::from).collect();
    names.sort();
    let top = names.first().and_then(|n| n.split_once('/')).map(|x| format!("{}/", x.0)).filter(|t| names.iter().all(|n| n.starts_with(t.as_str())) && !["skills/", "commands/", "hooks/", ".claude-plugin/"].contains(&t.as_str()));
    let mut n = (0, 0);
    for name in &names {
        let r = plain(name.strip_prefix(top.as_deref().unwrap_or("")).unwrap_or(name)).ok_or_else(|| format!("It holds a file with a place that is not allowed: {}", one_line(name, 80)))?;
        let b = z.read(name).ok_or_else(|| format!("{} cannot be unpacked: it is damaged or locked.", one_line(name, 80)))?;
        n = (n.0 + 1, n.1 + b.len() as u64);
        bound(n)?;
        if z.cut.get() || z.damaged.get() {
            return Err("The file is damaged, or far bigger unpacked than a plugin may be.".into());
        }
        let p = to.join(r);
        std::fs::create_dir_all(p.parent().unwrap_or(to)).and_then(|_| std::fs::write(&p, b)).map_err(|e| format!("{} could not be written: {}", one_line(name, 80), e))?;
    }
    Ok(())
}

impl Shared {
    fn say_plugins(&self) {
        self.emit(json!({"t": "plugins"}));
        self.emit(json!({"t": "skills"}));
    }
    pub fn plugins_view(&self) -> Value {
        let used = self.hooks_view(None)["list"].as_array().cloned().unwrap_or_default();
        let there: Vec<String> = self.connect_view()["list"].as_array().into_iter().flatten().map(|a| str_of(a, "url").to_string()).collect();
        let l: Vec<Value> = list(&self.cfg).into_iter().map(|mut p| {
            let id = str_of(&p, "id").to_string();
            let mut v = inside_of(&dir_of(&self.cfg, &id));
            for h in v["hooks"].as_array_mut().into_iter().flatten() {
                h["there"] = json!(used.iter().any(|u| u["from"]["plugin"] == json!(id) && u["from"]["piece"] == h["key"] && u["on"] == json!(true)));
            }
            for a in v["apps"].as_array_mut().into_iter().flatten() {
                a["there"] = json!(a["url"].as_str().is_some_and(|u| there.iter().any(|t| t == u)));
            }
            for (k, x) in v.as_object().into_iter().flatten() {
                p[k] = x.clone();
            }
            p
        }).collect();
        json!({"list": l})
    }
    /// brings one in, from a folder or a .zip. One with the same name is replaced by it
    pub fn plugin_add(&self, from: &Path) -> Result<Value, String> {
        let id = format!("p{}", rand_hex(5));
        let to = dir_of(&self.cfg, &id);
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        let r = if from.is_dir() { copy(from, &to) } else { unpack(from, &to) };
        let r = r.and_then(|_| self.plugin_in(&id, &to, from));
        if r.is_err() {
            let _ = std::fs::remove_dir_all(&to);
        }
        self.say_plugins();
        r
    }
    fn plugin_in(&self, id: &str, to: &Path, from: &Path) -> Result<Value, String> {
        let h = head(to);
        let v = inside_of(to);
        if ["skills", "commands", "hooks", "apps"].iter().all(|k| v[*k].as_array().is_none_or(|l| l.is_empty())) {
            // (a collection names its plugins and is none itself)
            let many: Vec<String> = small(&to.join(".claude-plugin").join("marketplace.json")).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["plugins"].as_array().cloned()).into_iter().flatten().filter_map(|p| p["source"].as_str().map(|s| s.trim_start_matches("./").to_string())).take(12).collect();
            return Err(if many.is_empty() { "There is nothing in it that Vabrik can use: no skills, commands, hooks or connectors.".into() } else { format!("This is a collection of plugins. Unpack it and choose one of its folders: {}.", many.join(", ")) });
        }
        let stem = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let name = one_line(h["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(&stem), 60);
        let mut l = list(&self.cfg);
        let old = l.iter().position(|p| str_of(p, "name").eq_ignore_ascii_case(&name)).map(|i| l.remove(i));
        if l.len() >= MOST {
            return Err(format!("There are {} plugins already. Remove one first.", MOST));
        }
        let by = h["author"]["name"].as_str().or(h["author"].as_str());
        l.push(json!({"id": id, "name": name, "version": h["version"].as_str().map(|v| one_line(v, 30)), "about": h["description"].as_str().map(|v| one_line(v, 300)), "by": by.map(|v| one_line(v, 60)), "from": from.to_string_lossy(), "at": now_ms()}));
        put(&self.cfg, &l)?;
        if let Some(o) = &old {
            self.plugin_out(str_of(o, "id"));
        }
        Ok(json!({"id": id, "name": name, "again": old.is_some()}))
    }
    /// its hooks and its copy go
    fn plugin_out(&self, id: &str) {
        for h in self.hooks_view(None)["list"].as_array().into_iter().flatten().filter(|h| h["from"]["plugin"] == json!(id)) {
            let _ = self.hook_drop(str_of(h, "id"));
        }
        // (a name that this file made, never one from outside)
        if id.len() == 11 && id.starts_with('p') && id[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
            let _ = std::fs::remove_dir_all(dir_of(&self.cfg, id));
        }
    }
    pub fn plugin_drop(&self, id: &str) -> Result<(), String> {
        let mut l = list(&self.cfg);
        let n = l.len();
        l.retain(|p| str_of(p, "id") != id);
        if l.len() == n {
            return Err("It is not there any more.".into());
        }
        put(&self.cfg, &l)?;
        self.plugin_out(id);
        self.say_plugins();
        Ok(())
    }
    fn plugin_piece(&self, id: &str, kind: &str, key: &str, name: &str) -> Result<(Value, Value), String> {
        let p = list(&self.cfg).into_iter().find(|p| str_of(p, "id") == id).ok_or("It is not there any more.")?;
        let x = inside_of(&dir_of(&self.cfg, id))[kind].as_array().into_iter().flatten().find(|x| str_of(x, key) == name).cloned().ok_or("That is not in it any more.")?;
        Ok((p, x))
    }
    /// "Use this one" beside a hook of a plugin: it runs in every folder from now on
    pub fn plugin_hook(&self, id: &str, piece: &str) -> Result<String, String> {
        let (p, h) = self.plugin_piece(id, "hooks", "key", piece)?;
        h["when"].as_str().ok_or("Vabrik has no such moment.")?;
        self.hook_of_plugin(&h, json!({"file": format!("the plugin {}", str_of(&p, "name")), "plugin": id, "piece": piece, "name": p["name"], "event": h["event"]}))
    }
    /// a phone and a terminal see what is there
    pub(crate) fn set_plugins(&self) -> Value {
        use crate::phoneset::{card, line, note};
        let mut items = vec![note("Skills, commands, hooks and connectors that belong together.")];
        for p in self.plugins_view()["list"].as_array().into_iter().flatten() {
            let n = |k: &str, one: &str, many: &str| match p[k].as_array().map_or(0, Vec::len) {
                0 => None,
                1 => Some(format!("1 {}", one)),
                n => Some(format!("{} {}", n, many)),
            };
            let what: Vec<String> = [n("skills", "skill", "skills"), n("commands", "command", "commands"), n("hooks", "hook", "hooks"), n("apps", "connector", "connectors")].into_iter().flatten().collect();
            items.push(card(vec![line(str_of(p, "name"), str_of(p, "version"), format!("{}{}", what.join(", "), p["about"].as_str().map(|a| format!("\n{}", a)).unwrap_or_default()))]));
        }
        if items.len() == 1 {
            items.push(note("There is none yet."));
        }
        items.push(note("Add and remove plugins at the PC: Settings, Add-ons, Plugins."));
        json!({"title": "Plugins", "items": items})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vabrik-plugins-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn places_stay_inside() {
        for (t, ok) in [("a/b.md", true), ("a\\b.md", true), ("../a", false), ("a/../../b", false), ("/etc/x", false), ("C:/x", false), ("a//b", false), ("a/b:stream", false), ("a. /b", false), ("", false), ("nul\u{0}", false)] {
            assert_eq!(plain(t).is_some(), ok, "{:?}", t);
        }
    }
    #[test]
    fn an_archive_brings_only_files_of_its_own() {
        let d = at("zip");
        let z = d.join("a.zip");
        crate::toolbox::zip::made(&z, &[("garden-main/skills/dig/SKILL.md", "---\nname: dig\ndescription: Digging\n---\nDig."), ("garden-main/README.md", "x")], None);
        unpack(&z, &d.join("one")).unwrap();
        assert!(d.join("one").join("skills").join("dig").join("SKILL.md").is_file());
        for bad in ["../out.txt", "skills/../../out.txt", "/out.txt", "C:/out.txt"] {
            crate::toolbox::zip::made(&z, &[("skills/dig/SKILL.md", "x"), (bad, "x")], None);
            assert!(unpack(&z, &d.join("two")).unwrap_err().contains("not allowed"), "{}", bad);
        }
        assert!(!d.join("out.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn what_is_in_one_is_read_as_claude_code_writes_it() {
        let d = at("read");
        let w = |p: &str, t: &str| {
            let p = d.join(crate::os::native(p));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        w(".claude-plugin/plugin.json", r#"{"name": "garden", "commands": ["./more/water.md", "../../etc"], "hooks": "./hooks/hooks.json"}"#);
        w("skills/dig/SKILL.md", "---\nname: dig\ndescription: Digging\n---\nDig.");
        w("commands/plant.md", "---\ndescription: Plant one\n---\nPlant $1.");
        w("hooks/hooks.json", r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}/check.sh\""}]}], "PreCompact": [{"hooks": [{"type": "command", "command": "x"}]}]}}"#);
        w(".mcp.json", r#"{"mcpServers": {"shop": {"type": "http", "url": "https://shop.example.com/mcp"}, "own": {"command": "node", "args": ["server.mjs"]}}}"#);
        w("agents/helper.md", "x");
        let v = inside_of(&d);
        let names = |k: &str, n: &str| v[k].as_array().unwrap().iter().map(|x| str_of(x, n).to_string()).collect::<Vec<_>>();
        assert_eq!((names("skills", "name"), names("commands", "name"), names("apps", "name")), (vec!["dig".to_string()], vec!["plant".to_string()], vec!["shop".to_string(), "own".into()]));
        let h = v["hooks"].as_array().unwrap();
        assert!(h.len() == 2 && h[0]["when"] == json!("answer") && str_of(&h[0], "cmd").ends_with("/check.sh\"") && !str_of(&h[0], "cmd").contains("ROOT") && h[1]["when"].is_null(), "{:?}", h);
        assert!(v["apps"][0]["url"].is_string() && v["apps"][1]["url"].is_null() && v["apps"][1]["program"] == json!("node server.mjs") && v["other"] == json!(["subagents"]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
