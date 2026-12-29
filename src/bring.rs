// Chats from other programs on this PC (Claude Code, Codex, OpenCode, Pi), so that nobody has to begin anew here.
//
// The owner presses a button, sees what is there and says what comes along. The reading is extensions\bring.mjs: it opens the folders
// where those programs keep their chats, never a sign-in or a setting of theirs, and changes nothing there. Each chat becomes one of
// ours, in its own folder. What was said there counts as said by another model ("import"): whoever goes on with it gets it to read
// first (chats.rs), so the rules for what leaves this PC hold for it as well. The folder it came from stands in the first line of its
// file for that: a chat about a folder that stays on this PC (private folders) stays here, also when that folder is gone by now.
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// who answered in what was brought over, for the rest of the program: no maker, no model of this PC
pub const ELSEWHERE: &str = "import";
/// older than this: into the archive, if the owner leaves that ticked
pub const OLD_MS: u64 = 30 * 86_400_000;

#[derive(Default)]
pub struct BringBox {
    /// what was found last, by "program:its number"
    found: Mutex<BTreeMap<String, Value>>,
    /// (done, of): chats are being brought over
    now: Mutex<Option<(usize, usize)>>,
    stop: AtomicBool,
}

/// where these programs keep things. A test never looks at the owner's: for it they lie beside its state folder, if it made them
fn homes(cfg: &Config) -> Value {
    let env = |k: &str| vars().into_iter().find(|(n, v)| n.eq_ignore_ascii_case(k) && !v.is_empty()).map(|x| x.1);
    if cfg.test_mode {
        return ["claude", "codex", "opencode", "pi"].into_iter().map(|a| (a.to_string(), json!(cfg.state_dir.parent().unwrap_or(&cfg.state_dir).join("elsewhere").join(a)))).collect::<serde_json::Map<_, _>>().into();
    }
    let Some(me) = env("USERPROFILE").map(PathBuf::from).filter(|p| p.is_absolute()) else { return json!({}) };
    // (a folder of Vabrik's own is none of another program's)
    let named = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute() && !inside(p, &cfg.llm_root));
    let data = named("XDG_DATA_HOME").unwrap_or_else(|| me.join(crate::os::rel(r".local\share")));
    json!({"claude": named("CLAUDE_CONFIG_DIR").unwrap_or_else(|| me.join(".claude")), "codex": named("CODEX_HOME").unwrap_or_else(|| me.join(".codex")),
        "opencode": data.join("opencode"), "pi": me.join(".pi")})
}

/// the folder a chat goes on in: its own; when that is gone, the nearest one above it that says something; else `chats`. A chat about
/// what stays on this PC never leaves such a folder. (folder, stays on this PC)
fn place(roots: &[PathBuf], home: Option<&Path>, chats: &Path, cwd: &str) -> (String, bool) {
    let p = Path::new(cwd);
    if cwd.is_empty() || !p.is_absolute() {
        return (chats.to_string_lossy().into_owned(), false);
    }
    // (a folder on another computer is not looked for: that can take minutes)
    if off_pc(p) {
        return (cwd.into(), roots.iter().any(|r| crate::util::under(p, r)));
    }
    let stays = |p: &Path| crate::lookup::stays_here(roots, p);
    let locked = stays(p);
    // (on Linux the folders right below / are the system's: /home, /mnt)
    let says = |d: &Path| d.parent().is_some_and(|p| cfg!(windows) || p.parent().is_some()) && !home.is_some_and(|h| same_path(h, d) || inside(h, d));
    match p.ancestors().find(|d| d.is_dir()) {
        Some(d) if same_path(d, p) || (says(d) && (!locked || stays(d))) => (d.to_string_lossy().into_owned(), locked),
        _ if locked => (cwd.into(), true),
        _ => (chats.to_string_lossy().into_owned(), false),
    }
}

fn len(f: &Path) -> u64 {
    std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)
}

impl Shared {
    /// one run of bring.mjs: `each` gets its lines and says whether it may go on
    fn bring_run(&self, ask: &Value, mut each: impl FnMut(Value) -> bool) -> Result<(), String> {
        let mut cmd = Command::new(&self.cfg.node);
        cmd.arg(crate::projects::ext_dir(&self.cfg).join("bring.mjs")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, &self.cfg);
        hidden(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("The chats could not be read: {}", e))?;
        let mut err = child.stderr.take();
        let said = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = err.as_mut().map(|e| e.read_to_end(&mut b));
            String::from_utf8_lossy(&b).into_owned()
        });
        // (it reads all of this before it says anything)
        let sent = child.stdin.take().is_some_and(|mut i| i.write_all(ask.to_string().as_bytes()).is_ok());
        let mut stopped = !sent;
        for l in child.stdout.take().map(std::io::BufReader::new).into_iter().flat_map(|r| r.lines()).map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                if !each(v) {
                    stopped = true;
                    break;
                }
            }
        }
        if stopped {
            let _ = child.kill();
        }
        let ok = child.wait().is_ok_and(|s| s.success());
        let said = said.join().unwrap_or_default();
        match ok || (stopped && sent) {
            true => Ok(()),
            false => Err(format!("The chats could not be read. {}", said.lines().rev().find(|l| l.contains("Error")).unwrap_or("").trim()).trim().to_string()),
        }
    }

    /// what other programs have on this PC: [{app, name, why, chats: [{no, title, cwd, at, size, state, stays}]}], newest first.
    /// state: "new", "same" (it is here already), "more" (it is here, and it went on over there since)
    pub fn bring_find(&self) -> Result<Value, String> {
        let mut apps = vec![];
        self.bring_run(&json!({"op": "find", "homes": homes(&self.cfg)}), |v| {
            apps.push(v);
            true
        })?;
        let had = self.lock().index["brought"].clone();
        let mut found = BTreeMap::new();
        for a in apps.iter_mut() {
            let app = str_of(a, "app").to_string();
            for c in a["chats"].as_array_mut().into_iter().flatten() {
                let no = format!("{}:{}", app, str_of(c, "key"));
                let was = &had[&no];
                let here = was["file"].as_str().is_some_and(|f| Path::new(f).is_file());
                let state = if !here { "new" } else if was["at"] == c["at"] && was["size"] == c["size"] { "same" } else { "more" };
                (c["app"], c["no"], c["state"]) = (json!(app), json!(no), json!(state));
                found.insert(no, c.clone());
                // (where it lies is nobody's to know but this part's)
                if let Some(m) = c.as_object_mut() {
                    m.retain(|k, _| !["file", "key", "app"].contains(&k.as_str()));
                }
            }
        }
        *self.bring.found.lock().unwrap_or_else(|e| e.into_inner()) = found;
        Ok(json!({"apps": apps}))
    }

    /// (done, of) while chats are being brought over
    pub fn bring_now(&self) -> Option<(usize, usize)> {
        *self.bring.now.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn bring_stop(&self) {
        self.bring.stop.store(true, Ordering::SeqCst);
    }

    /// these chats of what was found come here. `away`: the ones older than a month go into the archive.
    /// {done, failed: [title], stopped, first: <the newest one's number here>}
    pub fn bring_take(self: &std::sync::Arc<Self>, nos: &[String], away: bool) -> Result<Value, String> {
        {
            let mut n = self.bring.now.lock().unwrap_or_else(|e| e.into_inner());
            if n.is_some() {
                return Err("Chats are being brought over already.".into());
            }
            // (a stop counts from the moment it can be seen that something goes on)
            self.bring.stop.store(false, Ordering::SeqCst);
            *n = Some((0, nos.len()));
        }
        let r = self.bring_these(nos, away);
        *self.bring.now.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.push_sessions();
        r
    }
    fn bring_these(self: &std::sync::Arc<Self>, nos: &[String], away: bool) -> Result<Value, String> {
        let chats = self.cfg.workspace.join("Chats");
        std::fs::create_dir_all(&chats).map_err(|e| format!("Could not make the folder for chats: {}", e))?;
        std::fs::create_dir_all(&self.cfg.sessions_dir).map_err(|e| format!("Could not make the folder for chats: {}", e))?;
        let home = vars().into_iter().find(|(k, _)| k.eq_ignore_ascii_case("USERPROFILE")).map(|x| PathBuf::from(x.1));
        let roots = &self.cfg.local_only_roots;
        let mut want: Vec<Value> = {
            let f = self.bring.found.lock().unwrap_or_else(|e| e.into_inner());
            nos.iter().filter_map(|n| f.get(n).cloned()).collect()
        };
        want.sort_by_key(|w| std::cmp::Reverse(w["at"].as_f64().unwrap_or(0.0) as u64));
        let mut places: HashMap<String, (String, bool)> = HashMap::new();
        let had = self.lock().index["brought"].clone();
        for w in want.iter_mut() {
            let cwd = str_of(w, "cwd").to_string();
            let (dir, stays) = places.entry(cwd.clone()).or_insert_with(|| place(roots, home.as_deref(), &chats, &cwd)).clone();
            (w["was"], w["cwd"], w["stays"]) = (json!(cwd), json!(dir), json!(stays));
            // it is here already and went on over there: into the same place, unless it went on here too (then beside it)
            let was = &had[str_of(w, "no")];
            let (f, id) = (PathBuf::from(str_of(was, "file")), str_of(was, "id"));
            if f.is_file() && was["len"].as_u64() == Some(len(&f)) && !self.lock().by_sid.contains_key(id) {
                w["to"] = json!(f);
            }
        }
        // the projects whose folder it is: such a chat stands there
        let projects: Vec<(String, PathBuf)> = self.lock().projects.recs.iter().filter(|(k, _)| *k != crate::chats::PLAIN).map(|(k, r)| (k.clone(), PathBuf::from(str_of(r, "folder")))).collect();
        let mut firsts: HashMap<String, Option<(Value, String)>> = HashMap::new();
        let mut joins: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let (mut done, mut failed, mut first) = (0, vec![], Value::Null);
        let ask = json!({"op": "take", "dir": self.cfg.sessions_dir, "want": want});
        let ran = self.bring_run(&ask, |v| {
            let w = v["n"].as_u64().and_then(|n| want.get(n as usize)).cloned().unwrap_or(Value::Null);
            let file = PathBuf::from(str_of(&v, "file"));
            let id = str_of(&v, "id").to_string();
            // (now it is a chat of ours. Somebody may be reading the one it takes the place of: a moment later that is over)
            let named = !id.is_empty() && (0..20).any(|n| {
                std::thread::sleep(std::time::Duration::from_millis(if n == 0 { 0 } else { 50 }));
                std::fs::rename(str_of(&v, "part"), &file).is_ok()
            });
            if !named {
                failed.push(w["title"].clone());
            } else {
                let dir = str_of(&w, "cwd").to_string();
                let project = projects.iter().find(|p| same_path(&p.1, Path::new(&dir))).map(|p| p.0.clone());
                // who goes on with it: the last choice, as for a new chat. In a project that is its architect; and a chat in which a folder
                // came up that stays on this PC gets no maker's model, but the one that is loaded
                let model = match project.is_some() || (w["stays"] != json!(true) && crate::lookup::came_up(roots, &file).is_some()) {
                    true => None,
                    false => firsts.entry(dir.clone()).or_insert_with(|| self.chat_first(Path::new(&dir)).ok()).clone(),
                };
                let mut c = self.lock();
                let again = !w["to"].is_null();
                if !again {
                    if let Some((m, t)) = model {
                        c.index["chats"][&id] = json!({"model": m, "thinking": t});
                    }
                    c.index["titles"][&id] = w["title"].clone();
                    if away && (w["at"].as_f64().unwrap_or(0.0) as u64) < now_ms().saturating_sub(OLD_MS) {
                        c.index["archived"][&id] = json!(true);
                    }
                    if let Some(p) = project {
                        joins.entry(p).or_default().push(id.clone());
                    }
                }
                c.index["brought"][str_of(&w, "no")] = json!({"id": id, "file": file, "at": w["at"], "size": w["size"], "len": len(&file)});
                done += 1;
                if first.is_null() {
                    first = json!(id);
                }
                // (now and then, so that little is forgotten if the PC goes off in the middle)
                if done % 25 == 0 {
                    self.save_index(&c);
                }
            }
            *self.bring.now.lock().unwrap_or_else(|e| e.into_inner()) = Some((done + failed.len(), want.len()));
            !self.bring.stop.load(Ordering::SeqCst) && !self.quitting.load(Ordering::SeqCst)
        });
        self.save_index(&self.lock());
        // (stopped in the middle: what had no name yet goes)
        for f in std::fs::read_dir(&self.cfg.sessions_dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".jsonl.part")) {
            let _ = std::fs::remove_file(f.path());
        }
        for (p, ids) in joins {
            let _ = self.with_proj(&p, |r| {
                r["sessions"].as_array_mut().ok_or("unknown project")?.extend(ids.into_iter().map(|i| json!(i)));
                Ok(())
            });
            self.write_roster_file(&p);
        }
        ran?;
        Ok(json!({"done": done, "failed": failed, "first": first, "stopped": done + failed.len() < want.len()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_chat_goes_on_in_its_folder_or_the_nearest_that_is_left() {
        let b = std::env::temp_dir().join(format!("od-place-{}", rand_hex(4)));
        let (shop, chats, private) = (b.join("shop"), b.join("Chats"), b.join("private"));
        for d in [&shop, &chats, &private.join("acme")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let roots = [private.clone()];
        let at = |p: &str| place(&roots, Some(&b), &chats, p);
        assert_eq!(at(&s(&shop)), (s(&shop), false));
        // a worktree that is gone: the folder it was made from
        assert_eq!(at(&s(&shop.join(crate::os::rel(r".claude\worktrees\x")))), (s(&shop), false));
        // nothing is left but the owner's own folder, or a drive: the folder for chats
        assert_eq!(at(&s(&b.join("gone"))), (s(&chats), false));
        assert_eq!(at(r"Q:\nowhere\at all"), (s(&chats), false));
        assert_eq!((at(""), at("/home/me/x")), ((s(&chats), false), (s(&chats), false)));
        // what stays on this PC does so, also when its folder is gone
        assert_eq!(at(&s(&private.join("acme"))), (s(&private.join("acme")), true));
        assert_eq!(at(&s(&private.join(crate::os::rel(r"old\one")))), (s(&private), true));
        std::fs::remove_dir_all(&private).unwrap();
        assert_eq!(at(&s(&private.join("acme"))), (s(&private.join("acme")), true));
        // another computer is not asked
        if cfg!(windows) {
            assert_eq!(at(r"\\nas\work\x"), (r"\\nas\work\x".to_string(), false));
        }
        let _ = std::fs::remove_dir_all(&b);
    }
}
