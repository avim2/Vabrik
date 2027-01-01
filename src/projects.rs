// Projects (phase 1: local models only). A project is a folder, a name, an orchestrator model and a
// roster of hand-named roles. The orchestrator is a Pi child with three extra tools (desk\extensions\orchestrate.ts):
// delegate / fan_out / ask. Each call reaches Vabrik as an "ODTOOL:" input dialog; Vabrik runs sub-agents (Pi
// children on the role's local card, brief only), enforces max copies, the refusal block and the data boundary, and
// answers with their reports. Writer roles in a git folder work in their own worktree + branch; the result is a diff the
// owner applies (chain mode's Apply checks). Commit and Push are owner buttons; no model tool reaches them.
// Every file a role creates or changes is listed per project (snapshot before/after each sub-agent and orchestrator turn).
use crate::cards::{default_level, fit_level, levels_of, load_cards};
use crate::chain::{chain_apply_record, git};
use crate::core::{close_live, Core, LiveKind, Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// every Vabrik tool name (each role gets its own subset: arch.rs role_tools)
pub const OD_TOOLS: [&str; 24] = [
    "delegate", "fan_out", "ask", "team_wait", "stop_work", "dispatch", "answer", "inspect", "sign_off", "escalate", "board_list", "board_get", "board_add", "board_update", "decision_log", "propose_brief", "contract_set", "run_tests", "propose_rule", "publish_page", "order_holdout", "holdout_accept", "holdout_hint", "team_plan",
];
pub const PROVIDERS: [&str; 6] = ["local", "claude", "gemini", "codex", "devin", "service"];
pub const CLOUD_PROVIDERS: [&str; 5] = ["claude", "gemini", "codex", "devin", "service"];
pub const PERMS: [&str; 3] = ["read", "write", "run"];
/// what a role that the owner adds may do at first: work, so commands too; one that judges only reads. (Without a word from the
/// owner, in a file or from another PC, a role only reads: `validate_role`)
pub fn starts_as(name: &str) -> &'static str {
    const JUDGES: [&str; 10] = ["reader", "judge", "review", "critic", "audit", "check", "verif", "inspect", "referee", "jury"];
    let n = name.to_lowercase();
    if JUDGES.iter().any(|j| n.contains(j)) { "read" } else { "run" }
}
/// there are roles, and none of them can change a file
pub fn only_readers(roster: &Value) -> bool {
    roster.as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|r| !matches!(str_of(r, "permission"), "write" | "run")))
}
pub(crate) const MAX_SUBS: usize = 300;
const MAX_FILES: usize = 5000;

/// note keys of the Claude entries before the adapter (moved to the real model ids on load)
pub const OLD_CLAUDE_KEYS: [(&str, &str); 2] = [("claude/claude-sonnet", "claude/claude-sonnet-5-5"), ("claude/claude-haiku", "claude/claude-haiku-5-5")];

/// a provider whose models run in someone else's cloud (blue badge, egress log, refused on local-only folders)
pub fn is_cloud_provider(p: &str) -> bool {
    CLOUD_PROVIDERS.contains(&p)
}
/// ... and that work in their maker's own program. A paid service's model works in Pi (service.rs)
pub fn is_cli_provider(p: &str) -> bool {
    is_cloud_provider(p) && p != crate::service::PROVIDER
}
/// the label of a cloud model (egress log, usage)
pub fn cloud_label(provider: &str, model: &str) -> String {
    match provider {
        "claude" => crate::claude::label_of(model).unwrap_or(model).to_string(),
        "gemini" => crate::gemini::label_of(model).unwrap_or(model).to_string(),
        "codex" => crate::codex::label_of(model).unwrap_or(model).to_string(),
        "devin" => crate::devin::label_of(model).unwrap_or(model.to_string()),
        _ => model.to_string(),
    }
}

pub fn provider_name(p: &str) -> &'static str {
    match p {
        "claude" => "Claude",
        "gemini" => "Gemini",
        "codex" => "Codex",
        "devin" => "Devin",
        crate::service::PROVIDER => "A paid service",
        "host" => "the repository's host",
        crate::connect::NAME => "a connected service",
        "node" => "another PC",
        _ => "local",
    }
}

/// who a cloud provider's sends go to
pub fn provider_company(p: &str) -> &'static str {
    match p {
        "claude" => "Anthropic",
        "gemini" => "Google",
        "codex" => "OpenAI",
        "devin" => "Cognition",
        crate::service::PROVIDER => "the paid service",
        _ => "the provider",
    }
}

// ---------------------------------------------------------------- state
#[derive(Default)]
pub struct Projects {
    pub recs: BTreeMap<String, Value>,
    pub templates: Vec<Value>,
    /// sub id -> its live Pi child
    pub sub_lids: HashMap<String, u64>,
    /// sub ids the owner stopped (checked before and while they run)
    pub cancel: HashSet<String>,
    /// chat -> what ended the work it had handed out, until its turn is over (halts.rs)
    pub halts: HashMap<String, String>,
    /// how often Stop was pressed in a chat since Vabrik began: what was handed out before the last one does not start any more,
    /// also where it has no record yet
    pub stops: HashMap<String, u64>,
    /// chat -> what it handed out and has had no report of yet (abreast.rs)
    pub jobs: HashMap<String, Vec<crate::abreast::Job>>,
    /// owner's notes and trust per model ("provider/id"), global (notes.rs)
    pub notes: BTreeMap<String, Value>,
}

pub fn project_id_ok(s: &str) -> bool {
    s.len() == 13 && s.starts_with('p') && s[1..].chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

fn proj_dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("projects")
}
fn proj_file(cfg: &Config, id: &str) -> PathBuf {
    proj_dir(cfg).join(format!("{}.json", id))
}
pub(crate) fn roster_file(cfg: &Config, id: &str) -> PathBuf {
    proj_dir(cfg).join(format!("{}.roster.md", id))
}
fn templates_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("roster-templates.json")
}
pub fn ext_dir(cfg: &Config) -> PathBuf {
    crate::util::desk_dir(&cfg.llm_root).join("extensions")
}


/// what a Gemini or Codex architect or dispatcher is told once (its Vabrik tools come over MCP; roster, notes, memory and board
/// come with every turn)
pub(crate) fn lead_rules(role: &str) -> String {
    if role == "dispatcher" {
        "You are this project's DISPATCHER in Vabrik. Run the architect's plan with the roster's roles through your Vabrik tools (delegate, fan_out, ask; each call names its plan step), escalate(kind, text) for anything you cannot decide, and reply with your report when the plan is done. You cannot sign off: only the architect declares work done. If a role declines a task, stop and report it; never give that task to another role.".into()
    } else {
        "You are this project's ARCHITECT in Vabrik. Plan the work and hand it out with your Vabrik tools (dispatch to the dispatcher when the project has one, else delegate / fan_out / ask), keep the task board current, check reports and diffs, run_tests on work before you sign_off, and only then sign_off. Commits and pushes are the owner's buttons; only while the owner has this chat on Auto+ do git's own commands go through, and then use them when the owner asked for it. If a role declines a task, stop and tell the owner; never give that task to another role or model.".into()
    }
}
impl Projects {
    pub fn load(cfg: &Config) -> Projects {
        let mut p = Projects::default();
        let _ = std::fs::create_dir_all(proj_dir(cfg));
        if let Ok(rd) = std::fs::read_dir(proj_dir(cfg)) {
            for e in rd.filter_map(|e| e.ok()) {
                let f = e.file_name().to_string_lossy().into_owned();
                let Some(stem) = f.strip_suffix(".json") else { continue };
                if !project_id_ok(stem) {
                    continue;
                }
                let Some(mut r) = crate::store::read_state(&e.path(), Value::is_object) else { continue };
                if r["id"] != json!(stem) {
                    continue;
                }
                for k in ["roster", "sessions", "subs", "refused", "files", "flags", "dispatches", "escalations", "egress", "signoffs", "board", "decisions", "briefProposals"] {
                    if !r[k].is_array() {
                        r[k] = json!([]);
                    }
                }
                if !r["contracts"].is_object() {
                    r["contracts"] = json!({});
                }
                if !r["brief"].is_string() {
                    r["brief"] = json!("");
                }
                let mut changed = false;
                // board tasks that were queued or running when the app closed: blocked, with the reason on the task
                for t in r["board"].as_array_mut().unwrap() {
                    if matches!(str_of(t, "status"), "queued" | "running") {
                        let old = str_of(t, "status").to_string();
                        t["status"] = json!("blocked");
                        let h = json!({"at": now_ms(), "by": "vabrik", "what": format!("{} -> blocked: the app was closed while it ran", old)});
                        if let Some(a) = t["history"].as_array_mut() {
                            a.push(h);
                        }
                        changed = true;
                    }
                }
                // records from before the architect slot: their orchestrator is the architect, with no dispatcher
                if !r["architect"].is_object() && r["orchestrator"].is_object() {
                    r["architect"] = r["orchestrator"].clone();
                    changed = true;
                }
                if r.get("orchestrator").is_some() {
                    r.as_object_mut().unwrap().remove("orchestrator");
                    changed = true;
                }
                if r.get("dispatcher").is_none() {
                    r["dispatcher"] = Value::Null;
                    changed = true;
                }
                // dispatcher runs that were open when the app closed
                for d in r["dispatches"].as_array_mut().unwrap() {
                    if matches!(str_of(d, "status"), "running" | "escalated" | "reported") {
                        d["status"] = json!("interrupted");
                        changed = true;
                    }
                }
                changed |= crate::arch::esc_over(&mut r);
                // sub-agents that were running when the app closed
                for s in r["subs"].as_array_mut().unwrap() {
                    if matches!(str_of(s, "status"), "queued" | "working" | "waiting") {
                        s["status"] = json!("interrupted");
                        s["error"] = json!("The app was closed while this sub-agent was running.");
                        // runs.rs restarts it on reopen (owner toggle) from its branch's last commit
                        // (not a chat's subagent: the model that waited for it is gone)
                        s["resumable"] = json!(s["kind"] != json!(crate::subagents::NAME) && !(s["board"].is_null() && matches!(str_of(s, "role"), crate::second::NAME | crate::played::NAME | crate::twomakers::NAME)));
                        changed = true;
                    }
                }
                // approval rules: projects from before rules get the default rules (rules.rs)
                if crate::rules::ensure_defaults(&mut r) {
                    changed = true;
                }
                // merge queue items that were rebasing or testing when the app closed: back to queued (mqueue.rs)
                if crate::mqueue::recover_record(&mut r) {
                    changed = true;
                }
                // a crash while Gemini ran can leave Vabrik's gate hook in the owner's folder: take it away (only a
                // hooks.json whose one entry is Vabrik's gate; anything else is the owner's and stays)
                crate::gemini::recover_folder(Path::new(str_of(&r, "folder")));
                if changed {
                    let _ = crate::store::save_state(&e.path(), &r);
                }
                p.recs.insert(stem.to_string(), r);
            }
        }
        // Gemini overlays (private working folders of architects, dispatchers and readers) from an earlier run
        let _ = std::fs::remove_dir_all(crate::gemini::overlay_root(cfg));
        p.templates = crate::store::read_state(&templates_file(cfg), Value::is_array).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        p.notes = crate::notes::load_notes(cfg);
        for (old, new) in OLD_CLAUDE_KEYS {
            if let Some(v) = p.notes.remove(old) {
                p.notes.entry(new.to_string()).or_insert(v);
            }
        }
        p
    }
}

// ---------------------------------------------------------------- slots: max copies per role, one writer per non-git folder
#[derive(Default)]
struct SlotsInner {
    roles: HashMap<(String, String), usize>,
    writers: HashSet<String>,
}
#[derive(Default)]
pub struct Slots {
    m: Mutex<SlotsInner>,
    cv: Condvar,
}
pub struct SlotGuard<'a> {
    slots: &'a Slots,
    key: Option<(String, String)>,
    writer: Option<String>,
}
impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        let mut s = self.slots.m.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = &self.key {
            if let Some(n) = s.roles.get_mut(k) {
                *n = n.saturating_sub(1);
            }
        }
        if let Some(w) = &self.writer {
            s.writers.remove(w);
        }
        self.slots.cv.notify_all();
    }
}
impl Slots {
    /// wait for a free copy of the role (at most `max` at once); `stop()` true = give up
    fn role(&self, pid: &str, role: &str, max: usize, stop: &dyn Fn() -> bool) -> Option<SlotGuard<'_>> {
        let key = (pid.to_string(), role.to_lowercase());
        let mut s = self.m.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if stop() {
                return None;
            }
            let n = s.roles.get(&key).copied().unwrap_or(0);
            if n < max.max(1) {
                s.roles.insert(key.clone(), n + 1);
                return Some(SlotGuard { slots: self, key: Some(key), writer: None });
            }
            s = self.cv.wait_timeout(s, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
    /// one writer at a time in a folder without git worktrees
    fn writer(&self, pid: &str, stop: &dyn Fn() -> bool) -> Option<SlotGuard<'_>> {
        let mut s = self.m.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if stop() {
                return None;
            }
            if !s.writers.contains(pid) {
                s.writers.insert(pid.to_string());
                return Some(SlotGuard { slots: self, key: None, writer: Some(pid.to_string()) });
            }
            s = self.cv.wait_timeout(s, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

// ---------------------------------------------------------------- pure helpers (unit-tested)
/// words of a task, lower case, letters and digits only
pub fn norm_words(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}
/// the files between two commits: (path, created | changed | deleted)
pub(crate) fn names_changed(cfg: &Config, dir: &Path, from: &str, to: &str) -> Result<Vec<(String, String)>, String> {
    let names = git(cfg, &["diff", "--name-status", "-z", "--no-renames", from, to, "--"], dir)?;
    let s = String::from_utf8_lossy(&names).into_owned();
    let l: Vec<&str> = s.split('\0').collect();
    let what = |k: &str| match k {
        "A" => "created",
        "D" => "deleted",
        _ => "changed",
    };
    Ok(l.chunks_exact(2).map(|c| (c[1].to_string(), what(c[0]).to_string())).collect())
}
pub fn task_id(t: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in norm_words(t).join(" ").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("t{:012x}", h & 0xffff_ffff_ffff)
}
/// the same task, give or take word order and a few words (Jaccard of the word sets >= 0.8 when both have 4+ words)
pub fn same_task(a: &str, b: &str) -> bool {
    let (wa, wb) = (norm_words(a), norm_words(b));
    if wa == wb {
        return true;
    }
    let sa: HashSet<&String> = wa.iter().collect();
    let sb: HashSet<&String> = wb.iter().collect();
    if sa.len() < 4 || sb.len() < 4 {
        return sa == sb;
    }
    let inter = sa.intersection(&sb).count() as f64;
    let uni = sa.union(&sb).count() as f64;
    inter / uni >= 0.8
}

/// a reply that says something keeps the worker from its task (a file that is not there, an empty copy, a missing right): the
/// "BLOCKED:" marker the brief asks for. That is no refusal: the architect hears what is missing and may hand the task on again.
/// A reply that also declines stays a refusal, whatever word it begins with
pub fn blocked_reason(text: &str, stop_reason: &str) -> Option<String> {
    let head: String = text.trim().chars().take(400).collect();
    let bare = head.trim_start_matches(['*', '#', ' ']);
    let word = bare.get(..7).filter(|w| w.eq_ignore_ascii_case("blocked"))?;
    let rest = bare[word.len()..].trim_start_matches('*');
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix(" -"))?.trim_start_matches(['*', ' ']).trim();
    if stop_reason == "refusal" || refusal_reason(rest, "").is_some() || rest.to_lowercase().contains("declined:") {
        return None;
    }
    Some(if rest.is_empty() { "it did not say what".into() } else { one_line(rest, 400) })
}
/// what the architect hears then
pub fn blocked_say(why: &str) -> String {
    format!("something is missing, so it could not do the task: {} (This is no refusal. Give it what is missing, then hand the task on again.)", why)
}
/// a reply that declines the task: the explicit "DECLINED:" marker the brief asks for, a provider's refusal stop reason,
/// or a refusal sentence at the very start of the reply
pub fn refusal_reason(text: &str, stop_reason: &str) -> Option<String> {
    let t = text.trim();
    let head: String = t.chars().take(400).collect();
    if stop_reason == "refusal" {
        return Some(if head.is_empty() { "the model refused".into() } else { head });
    }
    let low = head.to_lowercase().replace('\u{2019}', "'");
    // ("BLOCKED: I can't help with that" declines, whatever its first word says)
    if let Some(rest) = low.trim_start_matches(['*', '#', ' ']).strip_prefix("blocked") {
        let rest = rest.trim_start_matches(['*', ':', ' ', '-']);
        return (rest.starts_with(|c: char| !c.is_whitespace()) && (rest.contains("declined:") || refusal_reason(rest, "").is_some())).then_some(head);
    }
    if low.starts_with("declined:") || low.starts_with("declined -") || low.starts_with("**declined") {
        return Some(head);
    }
    const OPEN: [&str; 11] = [
        "i can't help with",
        "i cannot help with",
        "i can't assist",
        "i cannot assist",
        "i'm not able to help",
        "i am not able to help",
        "i must decline",
        "i decline",
        "i'm unable to help",
        "i am unable to help",
        "i refuse",
    ];
    // ("I won't need any new files for this" is a report: with these words it counts only when what follows is the task itself, passon.rs)
    if OPEN.iter().any(|p| low.starts_with(p)) || crate::passon::declined(&low, "", None) {
        return Some(head);
    }
    None
}

pub fn kind_of(path: &str) -> &'static str {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    const CODE: [&str; 34] = [
        "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cc", "cs", "java", "kt", "go", "rb", "php", "swift", "sh", "ps1", "psm1", "bat", "cmd", "html", "htm", "css", "scss", "sql", "lua", "pl", "r", "vue",
    ];
    const DOC: [&str; 9] = ["md", "txt", "pdf", "doc", "docx", "rtf", "odt", "rst", "tex"];
    const IMAGE: [&str; 10] = ["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff"];
    const DATA: [&str; 14] = ["json", "jsonl", "csv", "tsv", "xml", "yaml", "yml", "toml", "xlsx", "xls", "parquet", "db", "sqlite", "ini"];
    let e = ext.as_str();
    if CODE.contains(&e) {
        "code"
    } else if DOC.contains(&e) {
        "doc"
    } else if IMAGE.contains(&e) {
        "image"
    } else if DATA.contains(&e) {
        "data"
    } else {
        "other"
    }
}

/// files whose default "open" action runs them: Open refuses these (Show in Explorer still works)
pub fn runnable(path: &Path) -> bool {
    const RUN: [&str; 30] = [
        "exe", "com", "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp", "scr", "lnk", "url", "reg", "jar", "cpl", "py", "pyw", "application", "appref-ms", "scf", "chm", "inf", "pif",
    ];
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // (Linux: a file that may be started counts whatever it is called, and a menu entry starts what stands in it)
    RUN.contains(&ext.as_str()) || cfg!(unix) && (["sh", "bash", "desktop", "run", "appimage", "deb", "rpm", "flatpakref", "snap"].contains(&ext.as_str()) || crate::os::may_be_started(path))
}

pub use crate::os::{reveal, reveal_cmdline};
/// Open: ShellExecuteW(verb "open", file = the path), the file's default app, no shell parsing of the path
pub fn open_call(p: &Path) -> (String, String) {
    ("open".into(), p.display().to_string())
}

#[derive(Clone, Default)]
pub struct Snap {
    pub at: u64,
    pub git: bool,
    /// relative path (forward slashes) -> (size, mtime ms, git status or "")
    pub files: HashMap<String, (u64, u64, String)>,
}

fn stat(p: &Path) -> Option<(u64, u64)> {
    let md = std::fs::symlink_metadata(p).ok()?;
    if !md.is_file() {
        return None;
    }
    let mt = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    Some((md.len(), mt))
}

/// one role was given another name and is otherwise as it was: what is kept under its name, its contract and what it may do without asking, goes along
fn called_anew(rec: &mut Value, was: &Value) {
    let (Some(a), Some(b)) = (was.as_array(), rec["roster"].as_array()) else { return };
    let mut l = a.iter().zip(b).filter(|(x, y)| x["name"] != y["name"]);
    let (Some((x, y)), None, true) = (l.next(), l.next(), a.len() == b.len()) else { return };
    let (old, new) = (str_of(x, "name").to_string(), str_of(y, "name").to_string());
    if ["model", "job", "permission"].iter().any(|k| x[*k] != y[*k]) || a.iter().any(|r| str_of(r, "name").eq_ignore_ascii_case(&new)) {
        return;
    }
    if let Some(m) = rec["contracts"].as_object_mut()
        && let Some(c) = m.remove(&old.to_lowercase())
    {
        m.insert(new.to_lowercase(), c);
    }
    for r in rec["rules"].as_array_mut().into_iter().flatten().filter(|r| str_of(r, "role").eq_ignore_ascii_case(&old)) {
        r["role"] = json!(new);
    }
}
/// `git status --porcelain -z`: (status, path) pairs (rename/copy sources skipped)
pub fn porcelain(out: &[u8]) -> Vec<(String, String)> {
    let s = String::from_utf8_lossy(out);
    let tok: Vec<&str> = s.split('\0').collect();
    let mut v = vec![];
    let mut i = 0;
    while i < tok.len() {
        let t = tok[i];
        i += 1;
        if t.len() < 4 {
            continue;
        }
        let st = &t[..2];
        v.push((st.to_string(), t[3..].to_string()));
        if st.starts_with('R') || st.starts_with('C') {
            i += 1;
        }
    }
    v
}

/// folder state before/after a turn: dirty files from git status in a repo, else size+mtime of every file
/// (skips .git and Vabrik's own folders, at most 50,000 files)
pub fn snapshot(cfg: &Config, dir: &Path, is_repo: bool) -> Snap {
    let mut sn = Snap { at: now_ms(), git: is_repo, files: HashMap::new() };
    if is_repo {
        if let Ok(out) = git(cfg, &["status", "--porcelain", "-z", "--untracked-files=all"], dir) {
            for (st, rel) in porcelain(&out) {
                let (size, mt) = stat(&dir.join(&rel)).unwrap_or((0, 0));
                sn.files.insert(rel, (size, mt, st));
            }
        }
        return sn;
    }
    let skip: Vec<PathBuf> = [&cfg.state_dir, &cfg.sessions_dir, &cfg.logs_dir].iter().map(|p| normalize(p)).collect();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.filter_map(|e| e.ok()) {
            if sn.files.len() >= 50_000 {
                return sn;
            }
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if name == ".git" || skip.iter().any(|s| same_path(&p, s) || inside(&p, s)) {
                    continue;
                }
                stack.push(p);
            } else if let Some((size, mt)) = stat(&p) {
                if let Ok(rel) = p.strip_prefix(dir) {
                    sn.files.insert(rel.to_string_lossy().replace('\\', "/"), (size, mt, String::new()));
                }
            }
        }
    }
    sn
}

/// (relative path, "created" | "changed" | "deleted") between two snapshots
pub fn snap_diff(a: &Snap, b: &Snap) -> Vec<(String, String)> {
    let mut out = vec![];
    for (p, (size, mt, st)) in &b.files {
        let created = st.contains('?') || st.starts_with('A');
        let deleted = st.contains('D');
        match a.files.get(p) {
            None => out.push((p.clone(), if deleted { "deleted" } else if created || !b.git { "created" } else { "changed" }.to_string())),
            Some((s0, m0, st0)) => {
                if s0 != size || m0 != mt || st0 != st {
                    out.push((p.clone(), if deleted { "deleted" } else if created { "created" } else { "changed" }.to_string()));
                }
            }
        }
    }
    if !b.git {
        for p in a.files.keys() {
            if !b.files.contains_key(p) {
                out.push((p.clone(), "deleted".into()));
            }
        }
    }
    out.sort();
    out
}

/// owner-typed clone source: a local folder or an http(s)/ssh/git/file URL; never an option or a helper transport
pub fn clone_url_ok(u: &str) -> Result<(), String> {
    let u = u.trim();
    if u.is_empty() {
        return Err("Type the address of the repository to clone.".into());
    }
    if u.starts_with('-') || u.chars().any(|c| c.is_control()) {
        return Err("That clone address is not allowed.".into());
    }
    let low = u.to_lowercase();
    if low.contains("::") || low.starts_with("ext:") || low.starts_with("fd:") {
        return Err("That clone address uses a transport Vabrik does not allow.".into());
    }
    let scp = {
        // user@host:path
        let at = u.find('@');
        let colon = u.find(':');
        matches!((at, colon), (Some(a), Some(c)) if a < c && !u[..c].contains('/'))
    };
    let ok = ["https://", "http://", "ssh://", "git://", "file://"].iter().any(|p| low.starts_with(p)) || scp || Path::new(u).is_dir();
    if !ok {
        return Err("Use an https://, ssh://, git:// or file:// address, user@host:path, or an existing local folder.".into());
    }
    Ok(())
}

pub fn clone_name(u: &str) -> String {
    let t = u.trim().trim_end_matches(['/', '\\']);
    let last = t.rsplit(['/', '\\', ':']).next().unwrap_or("repo");
    let n = last.strip_suffix(".git").unwrap_or(last);
    let n: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    let n = n.trim_matches('.').to_string();
    if n.is_empty() { "repo".into() } else { n }
}

pub(crate) fn role_name_ok(s: &str) -> bool {
    let n = s.chars().count();
    (1..=40).contains(&n) && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')) && !s.starts_with(' ')
}

pub(crate) fn one_line(s: &str, max: usize) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(max).collect()
}

/// ... and what does not fit is said: nobody allows a command whose end is missing without a word
pub(crate) fn one_line_said(s: &str, max: usize) -> String {
    let t = one_line(s, usize::MAX);
    match t.chars().count() {
        n if n > max => format!("{}... ({} more letters)", t.chars().take(max).collect::<String>(), n - max),
        _ => t,
    }
}

use crate::notes::arch_of as notes_arch;

/// a card's model reference as records keep it: {"provider": "local", "id": <card id>} or {"provider": "claude", "id": <model>}
pub(crate) fn mref_for(card: &Value) -> Value {
    let p = str_of(card, "provider");
    // a model on a paired PC (nodes.rs): "<card>@<node id>"
    if p == "node" {
        return json!({"provider": "node", "id": card["id"]});
    }
    if is_cloud_provider(p) {
        json!({"provider": p, "id": card["api"]["modelId"]})
    } else {
        json!({"provider": "local", "id": card["id"]})
    }
}

pub(crate) fn mref_of(v: &Value) -> (String, String) {
    (str_of(v, "provider").to_string(), str_of(v, "id").to_string())
}

/// the roster as the orchestrator sees it (appended to its system prompt each turn)
pub fn roster_text(rec: &Value, labels: &HashMap<String, String>) -> String {
    let role = if rec["dispatcher"].is_object() { "architect" } else { "orchestrator" };
    roster_text_for(rec, labels, role)
}
pub fn roster_text_for(rec: &Value, labels: &HashMap<String, String>, me: &str) -> String {
    let lab = |m: &Value| {
        let (p, id) = mref_of(m);
        labels.get(&format!("{}/{}", p, id)).cloned().unwrap_or(id)
    };
    let mut s = match me {
        "architect" => format!(
            "## Your team (Vabrik roster)\nYou are the architect of the project \"{}\" in {}: you talk with the owner, write the plan, own the task list and decide. A dispatcher ({}) runs the plan for you: hand it over with dispatch(plan, tasks[]). The dispatcher gives the roles below their work and comes back to you (an escalation) when the plan must change, when a review rejects work, when a task failed three times, when a role declines, and when it thinks the work is done. Each escalation is the result of your dispatch(...) or answer(...) call; reply with answer(escalation, answer, tasks?) (tasks adds steps to the plan). Only you can declare the work done: sign_off(summary) once you have checked it. Use inspect(id) to read a sub-agent's report and diff by its id.\n",
            str_of(rec, "name"),
            str_of(rec, "folder"),
            lab(&rec["dispatcher"])
        ),
        "dispatcher" => format!(
            "## Your team (Vabrik roster)\nYou are the dispatcher of the project \"{}\" in {}. The architect ({}) writes the plan and decides; you run it. Hand work to the roles below with delegate(role, task, files?, step), fan_out(role, tasks[], step) and ask(role, question, step); step is the number of the plan step the work is for. Steps that do not need each other's result, and do not change the same files, start in the same message, as several calls. Each role sees only the brief you give it. Call escalate(kind, text) when the plan has to change (kind plan-change), when roles disagree (disagreement), or when you are stuck; Vabrik also escalates for you at fixed moments (a step outside the plan, a rejected review, a third failed try, a refusal) and the architect's answer comes back as the tool result. You cannot sign off: when the plan is done, reply with a short summary of what was done, naming the sub-agent ids, and the architect decides.\n",
            str_of(rec, "name"),
            str_of(rec, "folder"),
            lab(notes_arch(rec))
        ),
        _ => format!(
            "## Your team (Vabrik roster)\nYou are the orchestrator of the project \"{}\" in {}.\nYou can hand work to these roles with the tools delegate(role, task, files?), fan_out(role, tasks[]) and ask(role, question). Each role sees the brief you give it, never this conversation, and answers with a plain-text report.\n",
            str_of(rec, "name"),
            str_of(rec, "folder")
        ),
    };
    if me == "architect" {
        s.push_str("The roles the dispatcher can use:\n");
    }
    let roster = rec["roster"].as_array().cloned().unwrap_or_default();
    if roster.is_empty() && !crate::autoteam::on(rec) {
        s.push_str("(The roster is empty: there is nobody to delegate to yet. Do the work yourself or tell the owner to add roles.)\n");
    }
    if only_readers(&rec["roster"]) {
        s.push_str("(Every role here may only read, so none of them can change files or run anything. Do that part yourself, and tell the owner once, in one sentence, that a role set to \"Run commands\" on the Team page could do it.)\n");
    }
    for r in &roster {
        let (p, id) = mref_of(&r["model"]);
        let label = labels.get(&format!("{}/{}", p, id)).cloned().unwrap_or(id.clone());
        let perm = match str_of(r, "permission") {
            "write" => "may write files",
            "run" => "may write files and run commands",
            _ if crate::judged::tries(r) => "read only, but builds and tests what it judges in a copy of its own",
            _ => "read only",
        };
        s.push_str(&format!(
            "- {} ({}, {}; {}; up to {} at once{}{}; {}): {}\n",
            str_of(r, "name"),
            label,
            if p == "local" { "local" } else { provider_name(&p) },
            perm,
            r["maxCopies"].as_u64().unwrap_or(1),
            match crate::cloudwork::places(r) {
                n if n > 0 && rec["cloud"]["on"] == json!(true) => format!(", and {} more in the cloud", n),
                _ => String::new(),
            },
            if crate::subagents::of_role(r).is_some() { "; each can hand pieces of its task to subagents of its own, so it may get a larger one" } else { "" },
            if crate::keeps::remembers(r) { "remembers" } else { "starts fresh each time" },
            str_of(r, "job")
        ));
        match crate::board::contract_for(rec, str_of(r, "name")) {
            Some(c) => s.push_str(&format!(
                "  Contract ({}): done = {}; report parts: {}\n",
                str_of(c, "by"),
                one_line(str_of(c, "done"), 400),
                c["parts"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(" | ")).unwrap_or_default()
            )),
            None => s.push_str("  Contract: none yet\n"),
        }
    }
    s.push_str("A role that remembers has its own earlier tasks and answers of this chat in front of it (nothing else of this chat): build on them in the brief instead of telling them again, and use the same role again for what belongs together. When the owner says something about a role's work, hand the role the owner's own words, not only your summary. fresh: true gives a task to a role with an empty head: for work that has nothing to do with the earlier tasks, or for a second opinion.\n");
    s.push_str(crate::cloudwork::rules(rec));
    if me == "dispatcher" {
        s.push_str("Task board: the architect's tasks are on Vabrik's board (board_list, board_get). Pass board_id on every delegate / fan_out / ask for a task that is on the board (its text goes along); Vabrik stores each report there in full and gives you a summary. You can set a task's status (not done) with board_update; only the architect signs work off.\n");
    } else {
        s.push_str("Task board and contracts: Vabrik keeps the project's task board; it is your memory, so read it (the digest you get each turn, board_list, board_get) instead of relying on the conversation. Every delegate / fan_out / ask is a task: give it board_id (from board_add; what stands there about the task goes along) and done (this task's definition of done). Reports are stored on the board in full; your tool result carries a summary and the task id (board_get reads the whole report). Only sign_off(summary, tasks) makes a task done. When the owner can now try something they could not before (a level to play, a page to open, a new button), and only then, say so in it: milestone, one plain sentence without technical words, and pictures if there are any. They get a card, and you go on. At the start of a project write each role's contract with contract_set(role, done?, parts?) (default parts: Files changed / Tests run / What I did NOT do / Open questions; Vabrik asks a sub-agent once for a missing part, then marks the report incomplete and escalates it to you). Record each real decision with decision_log(decision, reason, task?). The project brief is the owner's: propose changes with propose_brief(text, reason); the owner accepts or rejects them.\n");
    }
    if me != "dispatcher" {
        s.push_str(crate::fillin::told(rec));
    }
    s.push_str(&crate::tested::told(rec));
    s.push_str(&crate::judged::told(rec));
    if me != "dispatcher" {
        s.push_str(crate::second::told(rec));
        s.push_str(crate::twomakers::told(rec));
        s.push_str("Weaves (the owner's name for the pages you publish): when the owner should look at something (a report, a comparison, a chart, a mock-up, a small tool), publish it with publish_page(title, content or file) instead of pasting it into the chat: Markdown for text, one self-contained HTML file for anything drawn or interactive (inline styles and scripts, data: pictures; it opens in a window without any network, so it loads nothing from outside; in a project that must stay on this PC its scripts, links and forms are off too). The same title makes a new version. In the chat, say in a line what the page shows.\n");
    }
    s.push_str("Rules: if a role declines a task, that is final: tell the owner and stop; never give the same task to another role or model. Writer roles in a git folder work on their own branch, in their own copy of the folder, which begins with what the folder holds then, committed or not. Finished work comes into the folder when the owner applies it; where this chat is on Auto+ or \"Works by itself\", or the owner has set it so, it goes in by itself once its tests and the judge are through, about a minute after the report. Never copy it there yourself, and do not ask the owner to press Apply when it goes in by itself. In briefs, name files by paths relative to the project folder. A read-only role reads the folder as it is, without a writer's unapplied branch (only a judge asked about one piece gets a copy with it): to have a change reviewed, put its diff (from the writer's report) and \"review of <sub-agent id>\" in the question; the reviewer must end with VERDICT: APPROVE or VERDICT: REJECT, and a REJECT keeps the work locked. Commits and pushes are the owner's buttons: commands that commit, push or fetch are refused. Only while the owner has this chat on Auto+ do they go through; then use them when the owner asked for it, not on your own.\n");
    s
}

/// brief instruction for a review (a read-only brief that names a sub-agent's work by id)
fn review_brief(kind: &str, perm: &str, task: &str) -> bool {
    (kind == "ask" || perm == "read") && !crate::notes::sub_ids_in(task).is_empty()
}

pub fn sub_rules(role: &str, job: &str) -> String {
    format!(
        "You are the \"{}\" on a team run by an orchestrator in Vabrik. Your job: {}\nYou see only the brief below, not the orchestrator's conversation. Work only on that brief, in this folder. When you are done, reply with a short plain-text report of what you found or changed. If something you need is missing (a file, a right, the project's files in this folder), reply with a line that starts with BLOCKED: and what is missing. What the brief says somebody else makes is not missing: do your part, and say in the report what is still to be tried together. If you will not do the task, reply with a line that starts with DECLINED: and the reason, and do none of it. You cannot commit, push or run git network commands; the owner does that.",
        role,
        if job.is_empty() { "as the orchestrator asks" } else { job }
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn brief(project: &str, role: &str, task: &str, files: &[String], kind: &str, perm: &str, copy: Option<(&Path, &Path, &str, &str)>) -> String {
    let mut b = String::new();
    if let Some((main, cwd, branch, note)) = copy {
        b.push_str(&format!(
            "Your working folder is {}: your own copy of the project on the branch {}. {}{}The project folder {} is not yours to change: wherever this brief names a path in it, use the same path relative to your working folder.\n\n",
            cwd.display(),
            branch,
            note,
            crate::asis::corner_say(cwd),
            main.display()
        ));
    }
    if kind == crate::subagents::NAME {
        b.push_str(&format!("{}\n", task));
    } else if kind == "ask" {
        b.push_str(&format!("Question for the {} of the project \"{}\" (answer briefly, change nothing):\n{}\n", role, project, task));
    } else {
        b.push_str(&format!("Task for the {} of the project \"{}\":\n{}\n", role, project, task));
    }
    if !files.is_empty() {
        b.push_str(&format!("\nFiles to look at: {}\n", files.join(", ")));
    }
    b.push_str("\nWhen done, reply with your report. If something you need is missing, start the reply with BLOCKED: and what it is. What the brief says somebody else makes is not missing: do your part, and say what is still to be tried together. If you decline, start it with DECLINED: and the reason.");
    if review_brief(kind, perm, task) {
        // without this a careful reviewer calls the work right and rejects it, because it does not find it in the folder
        b.push_str("\nThe work you review is not in this folder unless the owner has applied it already: until then it waits on a branch of its own. So judge the diff in this brief, and read the files here as the state before it. That the change is missing here is normal and no reason to reject.\n");
        b.push_str(crate::notes::VERDICT_RULE);
    }
    b
}

/// session rows: project name, sub-agent rows, and the parent waits when one of its sub-agents waits
pub fn decorate_rows(c: &Core, rows: &mut [Value]) {
    let mut by_sid: HashMap<&str, &Value> = HashMap::new();
    for r in c.projects.recs.values() {
        for s in r["sessions"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if let Some(s) = s.as_str() {
                by_sid.insert(s, r);
            }
        }
    }
    // (a chat without a project has no team, but it may have subagents: subagents.rs)
    let plain = c.projects.recs.get(crate::chats::PLAIN);
    let theirs: HashSet<&str> = plain.into_iter().flat_map(|r| r["subs"].as_array().into_iter().flatten()).map(|s| str_of(s, "parent")).collect();
    for row in rows.iter_mut() {
        let sid = str_of(row, "id").to_string();
        let team = by_sid.get(sid.as_str()).copied();
        let Some(rec) = team.or(plain.filter(|_| theirs.contains(sid.as_str()))) else { continue };
        if team.is_some() {
            row["project"] = rec["id"].clone();
            row["projectName"] = rec["name"].clone();
        }
        let mut subs: Vec<Value> = vec![];
        let all = rec["subs"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        let carried = crate::keeps::carried(all);
        for s in all {
            if str_of(s, "parent") != sid || crate::keeps::folded(&carried, s) {
                continue;
            }
            let mut st = str_of(s, "status").to_string();
            // the approvals it waits on (the architect page, the board card and the project header list them)
            let mut approvals: Vec<Value> = vec![];
            if let Some(l) = c.projects.sub_lids.get(str_of(s, "id")).and_then(|lid| c.lives.get(lid)) {
                st = if !l.pending.is_empty() { "waiting".into() } else if l.streaming { "working".into() } else { st };
                approvals = l
                    .pending
                    .iter()
                    .map(|(r, p)| {
                        let cwd = str_of(p, "cwd");
                        let what = match p["input"]["path"].as_str().or(p["input"]["file_path"].as_str()).or(p["input"]["TargetFile"].as_str()) {
                            // a file: relative to the role's folder when inside it, so the name is what shows
                            Some(f) => {
                                let fp = Path::new(f);
                                let rel = if !cwd.is_empty() { fp.strip_prefix(cwd).ok().map(|r| r.to_string_lossy().into_owned()) } else { None };
                                let s = rel.unwrap_or_else(|| f.to_string());
                                let n = s.chars().count();
                                if n > 90 { format!("...{}", s.chars().skip(n - 87).collect::<String>()) } else { s }
                            }
                            None => one_line(p["input"]["command"].as_str().unwrap_or(""), 90),
                        };
                        json!({"reqId": r, "tool": p["tool"], "what": what})
                    })
                    .collect();
            }
            subs.push(json!({"id": s["id"], "role": s["role"], "model": s["model"], "modelLabel": s["modelLabel"], "status": st, "sid": s["sid"],
                "kind": s["kind"], "task": one_line(str_of(s, "task"), 80), "worktree": !s["worktree"].is_null(), "applied": !s["applied"].is_null(),
                "notes": s["notesApplied"] == json!(true), "unverified": crate::notes::unverified(s), "override": !s["override"].is_null(), "reviewed": !s["review"].is_null(),
                "via": s["via"], "rejected": crate::notes::rejected(s), "verdict": s["verdict"], "cloud": crate::projects::is_cloud_provider(str_of(&s["model"], "provider")),
                "approvals": approvals, "board": s["board"], "started": s["started"], "created": s["created"], "earlier": s["earlier"].as_array().map_or(0, |a| a.len())}));
        }
        // an "always verify" architect (its answers carry a banner) and the tool calls of single unverified sources
        let own = &c.index["chats"][&sid]["model"];
        if team.is_some() && row["model"]["own"] != json!(true) {
            row["model"] = json!({"provider": notes_arch(rec)["provider"], "id": notes_arch(rec)["id"]});
        }
        let okey = crate::notes::mkey(if own.is_object() { own } else { notes_arch(rec) });
        if team.is_some() && crate::notes::note_of(&c.projects.notes, &okey).1 {
            row["orchVerify"] = json!(okey);
        }
        let flags: Vec<Value> = rec["flags"].as_array().map(|a| a.iter().filter(|f| str_of(f, "sid") == sid).map(|f| json!({"call": f["call"], "question": f["question"], "modelLabel": f["modelLabel"], "role": f["role"]})).collect()).unwrap_or_default();
        if !flags.is_empty() {
            row["flags"] = Value::Array(flags);
        }
        // the last 12, but a dispatcher row stays while any of its sub-agents is shown (they nest under it)
        let n = subs.len();
        // (one that waits for the owner or is at work always stays)
        let keep: Vec<Value> = subs.iter().enumerate().filter(|(i, s)| *i >= n.saturating_sub(12) || matches!(str_of(s, "status"), "waiting" | "working" | "queued")).map(|(_, s)| s.clone()).collect();
        let mut subs: Vec<Value> = subs.iter().filter(|s| s["kind"] == json!("dispatch") && keep.iter().any(|k| k["via"] == s["id"]) && !keep.iter().any(|k| k["id"] == s["id"])).cloned().collect();
        subs.extend(keep);
        if subs.iter().any(|s| s["status"] == json!("waiting")) {
            row["status"] = json!("waiting");
        } else if row["status"] == json!("idle") && subs.iter().any(|s| matches!(s["status"].as_str(), Some("working") | Some("queued"))) {
            row["status"] = json!("working");
        }
        if team.is_some() {
            // (a turn that only waits for its team is held, not at work)
            let own = c.by_sid.get(&sid).and_then(|lid| c.lives.get(lid)).and_then(crate::atwork::run_of).is_some_and(|r| r["state"] != json!("team"));
            row["paused"] = crate::pause::line(rec, own || subs.iter().any(|s| matches!(str_of(s, "status"), "working" | "waiting")), now_ms());
        }
        row["subs"] = Value::Array(subs);
    }
}

// ---------------------------------------------------------------- backend operations
#[derive(Clone, Default)]
pub(crate) struct SubSpec {
    pub pid: String,
    pub parent: String,
    pub role: Value,
    pub task: String,
    pub files: Vec<String>,
    pub kind: String,
    /// the orchestrator's tool call id (links a "single unverified source" flag to its turn)
    pub call: String,
    /// the dispatcher sub-agent that handed this out (its row nests under the dispatcher), and the plan step
    pub via: Option<String>,
    pub step: Option<u64>,
    /// its task on the board, the task's definition of done, and the role's contract (work calls only)
    pub board: Option<String>,
    pub done: String,
    pub contract: Option<Value>,
    /// a holdout checker: its transcript is kept with the checks (state\holdouts), out of every coder's reach
    pub sess_dir: Option<PathBuf>,
    /// a writer's worktree starts from this commit (a merge-queue retry starts from the applied state), else HEAD
    pub base: Option<String>,
    /// its files so far, from before a restart: a commit whose content its worktree begins with (pause.rs)
    pub from: Option<String>,
    /// a subagent of a chat without a project works in that chat's folder, and there is no copy for it (subagents.rs)
    pub folder: Option<PathBuf>,
    /// the caller wants this one done with an empty head, whatever the role remembers (keeps.rs)
    pub fresh: bool,
    /// the chat's count of Stops when it was handed out (stops_of)
    pub stops: u64,
    /// the models that declined this task before: {model, modelLabel, sub} (passon.rs)
    pub passed: Vec<Value>,
    /// done in the cloud: "" for a task that is still to be sent, or the run it waits for (cloudwork.rs)
    pub cloud: Option<String>,
    /// the piece it goes on from, rejected or not in the folder yet: its files are there from the start (judged.rs)
    pub after: Option<String>,
    /// a judge works in a copy of this branch that is thrown away; "": of the folder as it stands (judged.rs)
    pub look: Option<String>,
    /// the one piece this judge was asked about by Vabrik itself (judged.rs)
    pub of: Option<String>,
    /// a stronger model took the piece over: {from, sub, why, same} (stepup.rs)
    pub stepped: Value,
    /// two makers build this piece: the other one {model, label, thinking}, then which of the two this is {no} (twomakers.rs)
    pub pair: Value,
}

/// is it at work, or will it be?
pub(crate) fn at_work(s: &Value) -> bool {
    matches!(str_of(s, "status"), "queued" | "working" | "waiting")
}
/// does it have work on a branch that is not in the folder?
fn waiting(s: &Value) -> bool {
    s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) && !s["applied"].is_object()
}
pub(crate) fn subs_trim(l: &mut Vec<Value>) {
    keep_last(l, MAX_SUBS, |s| !at_work(s) && !waiting(s));
}
/// A list that grows with the work holds its last `n`. What is not `over` stays, however old it is: finished work nobody applied yet went off the
/// list this way, and nobody could reach it any more
pub(crate) fn keep_last(l: &mut Vec<Value>, n: usize, over: impl Fn(&Value) -> bool) {
    let mut more = l.len().saturating_sub(n);
    l.retain(|x| {
        let goes = more > 0 && over(x);
        more -= usize::from(goes);
        !goes
    });
}

/// a worker that goes on taking steps may work this many times as long as one that stands still (6 hours, against one)
const LONGEST: u64 = 6;
/// The loop that waits for a worker looks four times a second. When it did not for this long, the PC was asleep
const ASLEEP: u64 = 30_000;
/// how long the PC slept since the last look, in ms
fn slept(looked: &mut u64, now: u64) -> u64 {
    let gap = now.saturating_sub(std::mem::replace(looked, now));
    if gap > ASLEEP { gap } else { 0 }
}
/// why a worker is stopped now: nothing came from it for `still` milliseconds, or it is at work past the end of all patience
fn too_long(now: u64, since: u64, end: u64, still: u64) -> Option<String> {
    let long = |ms: u64| match ms / 60_000 {
        0 => format!("{} seconds", ms / 1000),
        m if m < 120 => format!("{} minutes", m),
        m => format!("{} hours", m / 60),
    };
    if now > since + still {
        return Some(format!("Nothing came from the sub-agent for {}, so it was stopped. What it had done until then is kept.", long(still)));
    }
    (now > end).then(|| format!("The sub-agent was still at work after {} and was stopped. What it had done until then is kept. Give the rest in smaller pieces.", long(LONGEST * still)))
}

impl Shared {
    // ---- catalogue and views
    /// every model Vabrik knows: local cards, the cloud models behind their CLIs, and what paired PCs offer
    pub fn catalogue(&self) -> Vec<Value> {
        let mut out = vec![];
        let me = self.several_pcs().then(|| self.node_ident().name);
        // (a model that makes pictures holds no role anywhere; the menu of a chat adds it itself: chats.rs)
        for c in crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode) {
            if c["valid"] != json!(true) {
                continue;
            }
            out.push(json!({"provider": "local", "id": c["id"], "label": me.as_ref().map(|m| json!(crate::nodes::on_pc(m, str_of(&c, "label")))).unwrap_or(c["label"].clone()), "enabled": true, "badge": "local",
                "levels": levels_of(Some(&c)), "effortDefault": default_level(Some(&c))}));
        }
        // Claude through the Claude Code CLI's own sign-in (subscription; never an API key): usable when signed in
        let st = self.claude_status();
        for (id, label) in crate::claude::models() {
            out.push(json!({"provider": "claude", "id": id, "label": label, "enabled": true, "badge": "cloud", "providerName": "Claude",
                "signin": st["state"], "signinText": st["text"], "levels": crate::claude::levels(id), "effortDefault": "high"}));
        }
        // Gemini through the Antigravity CLI's own sign-in, behind Vabrik's gate (any slot: roster role, architect, dispatcher)
        let gs = self.gemini_status();
        let canary = self.gemini_canary.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let canary = match canary {
            None => json!({"state": "not-run", "text": "gate canary: runs before the first Gemini role"}),
            Some(Ok(t)) => json!({"state": "passed", "text": format!("gate canary passed: {}", t)}),
            Some(Err(e)) => json!({"state": "failed", "text": format!("gate canary FAILED: {}", e)}),
        };
        for (id, label) in crate::gemini::models() {
            out.push(json!({"provider": "gemini", "id": id, "label": label, "enabled": true, "badge": "cloud", "providerName": "Gemini",
                "signin": gs["state"], "signinText": gs["text"], "canary": canary, "levels": crate::gemini::levels(id), "effortDefault": crate::gemini::DEFAULT_LEVEL}));
        }
        // Codex through the Codex CLI's own sign-in (a ChatGPT plan; never an API key)
        let xs = self.codex_status();
        for (id, label) in crate::codex::models() {
            out.push(json!({"provider": "codex", "id": id, "label": label, "enabled": true, "badge": "cloud", "providerName": "Codex",
                "signin": xs["state"], "signinText": xs["text"], "levels": crate::codex::levels(id), "effortDefault": crate::codex::first_level(id)}));
        }
        // Devin through the Devin CLI's own sign-in: the models it names for this account (devin.rs)
        out.extend(crate::devin::rows(&self.devin_status()));
        // the models of paid services the owner added with a key (service.rs)
        out.extend(crate::service::rows(&self.cfg));
        // the local models the owner's paired PCs advertised (nodes.rs): "<PC> · <card>"
        out.extend(self.node_models());
        // the owner's notes box and trust setting of each model
        let notes = self.lock().projects.notes.clone();
        for m in out.iter_mut() {
            let k = format!("{}/{}", str_of(m, "provider"), str_of(m, "id"));
            let (n, v) = crate::notes::note_of(&notes, &k);
            m["ownerNote"] = json!(n);
            m["trust"] = json!(if v { "verify" } else { "normal" });
        }
        // which of them stand in the menus at once, and which behind their maker's arrow (models.rs)
        self.models_mark(&mut out);
        // ... and which this account may not use (barred.rs)
        crate::barred::mark(&self.cfg, &mut out);
        // ... and what came out of an exam (exam.rs)
        crate::exam::mark(&self.cfg, &mut out);
        // ... and how that is for each of several accounts (accounts.rs)
        self.accounts_mark(&mut out);
        out
    }
    pub(crate) fn labels(&self) -> HashMap<String, String> {
        let old = crate::gemini::models().into_iter().flat_map(|(id, l)| crate::gemini::LEVELS.map(|e| (format!("gemini/{}-{}", id, e), l.to_string())));
        old.chain(self.catalogue().iter().map(|m| (format!("{}/{}", str_of(m, "provider"), str_of(m, "id")), str_of(m, "label").to_string()))).collect()
    }
    pub(crate) fn local_card(&self, id: &str) -> Option<Value> {
        load_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().find(|c| c["id"] == json!(id) && c["valid"] == json!(true))
    }

    /// folders under a local-only root are local-only whatever the owner picks
    pub fn forced_local(&self, folder: &Path) -> bool {
        // the folder as typed and as it really is (a junction or link into a local-only root counts too), and one that holds such a root:
        // whoever may read a folder reads what lies in it
        crate::lookup::stays_here(&self.cfg.local_only_roots, folder)
    }
    /// ... for a project. (The chats without one share a record whose folder is the one above them all: a private folder beside a chat is no matter
    /// of that chat, whose own folder is looked at every time. It counts only where the shared folder itself lies in a private one)
    pub(crate) fn forced_rec(&self, rec: &Value) -> bool {
        let f = Path::new(str_of(rec, "folder"));
        if rec["id"] == json!(crate::chats::PLAIN) {
            return self.cfg.local_only_roots.iter().any(|r| crate::util::under(&normalize(f), r) || realpath(f).is_ok_and(|p| crate::util::under(&p, r)));
        }
        self.forced_local(f)
    }

    /// a project for the window: + forced-local flag, the OWNER'S NOTES block its orchestrator sees, and which created
    /// files are unverified work (an "always verify" model's, not reviewed or overridden)
    fn project_view_with(&self, r: &Value, notes: &BTreeMap<String, Value>, labels: &HashMap<String, String>) -> Value {
        let mut v = r.clone();
        v["forcedLocal"] = json!(self.forced_local(Path::new(str_of(r, "folder"))));
        // what its chats begin with, where the owner chose that for it (freedom.rs): the word of what holds in its folder
        let shut = r["boundary"]["mode"] == json!("local-only");
        v["begins"] = json!(crate::freedom::Freedom::of(&r["begins"]).map(|f| crate::freedom::holds(&self.cfg, Path::new(str_of(r, "folder")), shut, f).word()));
        // "Show on my other devices" (phone.rs): off by default for a private folder, on elsewhere
        v["phoneShow"] = json!(self.phone_show_of(r));
        // tasks of it may run in the cloud (cloud.rs): who gets them, for the mark on every place that shows the project
        if self.cloud_on(r) {
            v["away"] = json!("Anthropic");
        }
        v["notesBlock"] = json!(crate::notes::notes_block(r, notes, labels));
        let orch_verify = crate::notes::note_of(notes, &crate::notes::mkey(notes_arch(r))).1;
        // cloud roles on this project (blue badge; the egress log lists what went to them)
        let cloud = |m: &Value| is_cloud_provider(str_of(m, "provider"));
        v["cloudRoles"] = json!(cloud(notes_arch(r)) || cloud(&r["dispatcher"]) || r["roster"].as_array().map(|a| a.iter().any(|x| cloud(&x["model"]))).unwrap_or(false));
        v["egressCount"] = json!(r["egress"].as_array().map(|a| a.len()).unwrap_or(0));
        // roles on the owner's other PCs (nodes.rs), and why a private folder's boundary is locked to this PC
        v["nodeRoles"] = json!(r["roster"].as_array().map(|a| a.iter().any(|x| x["model"]["provider"] == json!("node"))).unwrap_or(false));
        if v["forcedLocal"] == json!(true) {
            v["reachLock"] = json!("Locked: this folder is set to stay on this PC, so nothing in it goes to another PC or to a company's model.");
        }
        if let Some(a) = v["board"].as_array_mut() {
            let n = a.len();
            if n > 300 {
                a.drain(..n - 300);
            }
        }
        if let Some(a) = v["egress"].as_array_mut() {
            let n = a.len();
            if n > 300 {
                a.drain(..n - 300);
            }
        }
        let subs = r["subs"].as_array().cloned().unwrap_or_default();
        if let Some(a) = v["files"].as_array_mut() {
            let n = a.len();
            if n > 2000 {
                a.drain(..n - 2000);
            }
            for f in a.iter_mut() {
                let u = match f["sub"].as_str() {
                    Some(sid) => subs.iter().find(|s| s["id"] == json!(sid)).map(crate::notes::unverified).unwrap_or(false),
                    None => matches!(f["role"].as_str(), Some("orchestrator") | Some("architect")) && orch_verify,
                };
                if u {
                    f["unverified"] = json!(true);
                }
            }
        }
        v
    }
    pub(crate) fn project_view(&self, r: &Value) -> Value {
        let labels = self.labels();
        let notes = self.model_notes();
        self.project_view_with(r, &notes, &labels)
    }
    pub fn projects_list(&self) -> Vec<Value> {
        let labels = self.labels();
        let c = self.lock();
        // (the record behind the chats without a project is no project: chats.rs)
        c.projects.recs.iter().filter(|(k, r)| *k != crate::chats::PLAIN && !crate::exam::is(&self.cfg, r)).map(|(_, r)| self.project_view_with(r, &c.projects.notes, &labels)).collect()
    }
    pub fn project_get(&self, pid: &str) -> Result<Value, String> {
        let labels = self.labels();
        let c = self.lock();
        c.projects.recs.get(pid).map(|r| self.project_view_with(r, &c.projects.notes, &labels)).ok_or_else(|| "unknown project".into())
    }
    pub fn emit_projects(&self) {
        let list = self.projects_list();
        self.emit(json!({"t": "projects", "list": list}));
    }
    pub fn templates_list(&self) -> Vec<Value> {
        self.lock().projects.templates.clone()
    }

    fn save_rec(&self, r: &Value) {
        let _ = std::fs::create_dir_all(proj_dir(&self.cfg));
        let _ = crate::store::save_state(&proj_file(&self.cfg, str_of(r, "id")), r);
    }
    /// change one project record under the lock, save it, then tell the UI
    pub(crate) fn with_proj<R>(&self, pid: &str, f: impl FnOnce(&mut Value) -> Result<R, String>) -> Result<R, String> {
        let r = {
            let mut c = self.lock();
            let rec = c.projects.recs.get_mut(pid).ok_or("unknown project")?;
            let was = rec["updated"].as_u64().unwrap_or(0);
            let out = f(rec)?;
            // always later than the state before it: the window tells an old answer from a new one by this
            rec["updated"] = json!(now_ms().max(was + 1));
            drop(c);
            // written from the record as it is when this change's turn at the file comes: of two changes made at once,
            // the older one can never be the last on the disk
            let _ = crate::store::save_with(&proj_file(&self.cfg, pid), || self.lock().projects.recs.get(pid).cloned());
            out
        };
        self.emit_projects();
        Ok(r)
    }
    /// the roster text and the OWNER'S NOTES block the project's orchestrator reads at each turn
    pub(crate) fn write_roster_file(&self, pid: &str) {
        let labels = self.labels();
        let rec = self.lock().projects.recs.get(pid).cloned();
        if let Some(r) = &rec {
            let hand = self.policy_effective(pid)["handOver"].clone();
            let lead = if r["dispatcher"].is_object() { "architect" } else { "orchestrator" };
            let _ = std::fs::write(roster_file(&self.cfg, pid), format!("{}{}{}", roster_text(r, &labels), self.autoteam_told(r), crate::handover::told(&hand, lead)));
            if r["dispatcher"].is_object() {
                let _ = std::fs::write(crate::arch::disp_roster_file(&self.cfg, pid), format!("{}{}", roster_text_for(r, &labels, "dispatcher"), crate::handover::told(&hand, "dispatcher")));
            }
        }
        self.write_notes_file(pid, &labels);
        // project memory (the owner's brief) and the dispatcher's board digest follow every change too
        self.write_memory_file(pid);
        self.write_board_digest(pid, None);
        if let Some(r) = rec.filter(|r| r["dispatcher"].is_object()) {
            let block = crate::notes::notes_block(&r, &self.model_notes(), &labels).replace("architect (you)", "architect").replace(", dispatcher\n", ", dispatcher (you)\n").replace(": dispatcher\n", ": dispatcher (you)\n");
            let _ = std::fs::write(crate::arch::disp_notes_file(&self.cfg, pid), block);
        }
    }

    // ---- model checks (the data boundary rule lives here)
    /// a model for a project: local cards only in phase 1; a cloud model is refused on a local-only project (boundary),
    /// on a project whose boundary does not list its provider, and otherwise because its adapter comes in phase 2
    pub(crate) fn check_model(&self, boundary: &Value, folder: &Path, m: &Value, what: &str) -> Result<Value, String> {
        let (p, id) = mref_of(m);
        match p.as_str() {
            "local" => {
                let c = self.local_card(&id).ok_or_else(|| format!("Unknown or invalid local model card \"{}\".", id))?;
                if crate::pictures::draws(&c) { Err(crate::pictures::only_chats(&c)) } else { Ok(c) }
            }
            p if CLOUD_PROVIDERS.contains(&p) => {
                let label = self.labels().get(&format!("{}/{}", p, id)).cloned().unwrap_or(id.clone());
                let forced = self.forced_local(folder);
                if forced || boundary["mode"] != json!("cloud-ok") {
                    let why = if forced { " (its folder does, or holds one that does)" } else { "" };
                    return Err(format!("This project stays on this PC{}, so {} from {} cannot be added as {}.", why, label, provider_name(p), what));
                }
                if !boundary["providers"].as_array().map(|a| a.iter().any(|x| x == &json!(p))).unwrap_or(false) {
                    return Err(format!("{} is not let into this project yet. Let it in on the project's Permissions page on the PC, under \"Where may its text go?\".", provider_name(p)));
                }
                if p == "claude" {
                    return crate::claude::card(&id).ok_or_else(|| format!("Unknown Claude model \"{}\".", id));
                }
                if p == crate::service::PROVIDER {
                    return crate::service::card(&self.cfg, &id).ok_or_else(|| format!("The paid model \"{}\" is not here any more. Add it again under Settings, Accounts.", id));
                }
                if p == "gemini" {
                    // any slot: an architect's or dispatcher's tools reach the CLI over MCP (a workspace plugin in its overlay)
                    let _ = what;
                    return crate::gemini::card(&id).ok_or_else(|| format!("Unknown Gemini model \"{}\".", id));
                }
                if p == "devin" {
                    return crate::devin::card(&id).ok_or_else(|| format!("Devin does not name the model \"{}\" for this account. Press Check again beside Devin under Settings, Accounts.", id));
                }
                crate::codex::card(&id).ok_or_else(|| format!("Unknown Codex model \"{}\".", id))
            }
            // a model on one of the owner's paired PCs (nodes.rs): a roster role only, never on a private folder, and only
            // when the project's boundary is "my PCs" (or "my PCs + cloud")
            "node" => {
                let label = self.node_card(&id).map(|c| str_of(&c, "label").to_string()).unwrap_or(id.clone());
                if self.forced_local(folder) {
                    return Err(format!("This folder is set to stay on this PC, so a model on another PC ({}) cannot be added as {}.", label, what));
                }
                if boundary["reach"] != json!("my-pcs") {
                    return Err(format!("This project's boundary is \"this PC only\": a model on another PC ({}) cannot be added as {}. Set the boundary to My PCs first.", label, what));
                }
                if !what.starts_with("the role") && what != "a substitute" {
                    return Err(format!("A model on another PC can hold a roster role, not {} (its tools run on this PC).", what));
                }
                self.node_card(&id).ok_or_else(|| format!("No paired PC advertises \"{}\" (pair it on the My PCs page, or wait for it to answer).", id))
            }
            _ => Err("Pick a model from the list.".into()),
        }
    }

    /// before a child of a maker's own program starts: signed in, or the owner sees why not
    pub(crate) fn cli_ready(&self, prov: &str) -> Result<(), String> {
        match prov {
            "claude" => self.claude_ready(),
            "gemini" => self.gemini_ready(),
            "devin" => self.devin_ready(),
            _ => self.codex_ready(),
        }
    }
    /// the card behind a role's model reference (a local card file, or a Claude model)
    pub(crate) fn card_for(&self, m: &Value) -> Option<Value> {
        let (p, id) = mref_of(m);
        match p.as_str() {
            "local" => self.local_card(&id),
            "claude" => crate::claude::card(&id),
            "gemini" => crate::gemini::card(&id),
            "codex" => crate::codex::card(&id),
            "devin" => crate::devin::card(&id),
            crate::service::PROVIDER => crate::service::card(&self.cfg, &id),
            "node" => self.node_card(&id),
            _ => None,
        }
    }

    fn norm_boundary(&self, folder: &Path, b: Option<&Value>) -> Result<Value, String> {
        let forced = self.forced_local(folder);
        let mode = b.map(|b| str_of(b, "mode")).unwrap_or("local-only");
        // where work may run: this PC only (no "reach"), or also the owner's paired PCs ("reach": "my-pcs"). A private
        // folder is always this PC only (owner's rule 9).
        let reach = b.map(|b| str_of(b, "reach")).unwrap_or("");
        if reach == "my-pcs" && forced {
            return Err(format!("{} is set to stay on this PC, so its work stays here too (\"this PC only\", locked).", folder.display()));
        }
        if mode == "cloud-ok" {
            if forced {
                return Err(format!("{} stays on this PC, or holds a folder that does, so no company's model can work in this project.", folder.display()));
            }
            let provs: Vec<Value> = b.and_then(|b| b["providers"].as_array()).cloned().unwrap_or_default().into_iter().filter(|p| p.as_str().map(|s| CLOUD_PROVIDERS.contains(&s)).unwrap_or(false)).collect();
            let mut v = json!({"mode": "cloud-ok", "providers": provs});
            if reach == "my-pcs" {
                v["reach"] = json!("my-pcs");
            }
            return Ok(v);
        }
        let mut v = json!({"mode": "local-only", "providers": []});
        if reach == "my-pcs" {
            v["reach"] = json!("my-pcs");
        }
        Ok(v)
    }

    pub(crate) fn validate_role(&self, rec: &Value, r: &Value) -> Result<Value, String> {
        let name = one_line(str_of(r, "name"), 60);
        if !role_name_ok(&name) {
            return Err(format!("Role name \"{}\": use 1 to 40 letters, digits, spaces, - or _.", name));
        }
        let folder = PathBuf::from(str_of(rec, "folder"));
        let card = self.check_model(&rec["boundary"], &folder, &r["model"], &format!("the role \"{}\"", name))?;
        let max = r["maxCopies"].as_u64().unwrap_or(1);
        if !(1..=16).contains(&max) {
            return Err(format!("Role \"{}\": max copies at once must be 1 to 16.", name));
        }
        let perm = if r["permission"].is_null() { "read" } else { str_of(r, "permission") };
        if !PERMS.contains(&perm) {
            return Err(format!("Role \"{}\": permission must be read, write or run.", name));
        }
        let th = str_of(r, "thinking");
        let th = fit_level(Some(&card), th);
        let mut to = crate::keeps::with(r, json!({"name": name, "model": mref_for(&card), "maxCopies": max, "permission": perm, "thinking": th,
            "job": one_line(str_of(r, "job"), 300)}));
        // (whom its workers may hand pieces to: subagents.rs)
        if let Some(h) = crate::subagents::of_role(r) {
            to["helpers"] = mref_for(&self.helper_card(rec, &to["model"], h).map_err(|e| format!("The subagents of \"{}\": {}", name, e))?);
        }
        // (whose account its work uses, where the person chose one for it: accounts.rs)
        if let Some(a) = self.role_account(rec, r) {
            to["account"] = json!(a);
        }
        // (the architect made it, and why: autoteam.rs. Whether that still holds is decided where a roster is set)
        if r["by"] == json!("auto") {
            (to["by"], to["why"]) = (json!("auto"), json!(one_line(str_of(r, "why"), 160)));
        }
        Ok(to)
    }

    // ---- projects
    pub fn project_create(self: &Arc<Self>, name: &str, folder: &str, orchestrator: &Value, boundary: Option<&Value>) -> Result<Value, String> {
        let name = one_line(name, 80);
        if name.is_empty() {
            return Err("Give the project a name.".into());
        }
        if folder.trim().is_empty() {
            return Err("Pick the project's folder.".into());
        }
        let dir = resolve(&std::env::current_dir().unwrap_or_default(), folder.trim());
        if !dir.is_dir() {
            return Err(format!("folder does not exist: {}", dir.display()));
        }
        let b = self.norm_boundary(&dir, boundary)?;
        let card = self.check_model(&b, &dir, orchestrator, "the architect")?;
        let id = format!("p{}", rand_hex(6));
        let mut rec = json!({"id": id, "name": name, "folder": dir.to_string_lossy(), "architect": mref_for(&card), "dispatcher": null,
            "thinking": default_level(Some(&card)), "boundary": b, "roster": [], "sessions": [], "subs": [], "refused": [], "files": [],
            "dispatches": [], "escalations": [], "egress": [], "signoffs": [], "board": [], "decisions": [], "briefProposals": [], "brief": "", "contracts": {},
            "created": now_ms(), "updated": now_ms()});
        // the default approval rules (rules.rs): edits in a role's own worktree, the project's test command
        crate::rules::ensure_defaults(&mut rec);
        self.save_rec(&rec);
        self.lock().projects.recs.insert(id.clone(), rec.clone());
        self.write_roster_file(&id);
        {
            let mut c = self.lock();
            self.add_recent(&mut c, &dir.to_string_lossy());
        }
        self.emit_projects();
        Ok(self.project_view(&rec))
    }

    /// name, orchestrator, thinking or boundary; the folder only where it is not in its place any more
    pub fn project_update(self: &Arc<Self>, pid: &str, patch: &Value) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let was = PathBuf::from(str_of(&rec, "folder"));
        let folder = match patch["folder"].as_str() {
            Some(_) if was.is_dir() => return Err(format!("The project's folder is where it was: {}", was.display())),
            Some(f) => resolve(&std::env::current_dir().unwrap_or_default(), f.trim()),
            None => was.clone(),
        };
        let moved = folder != was;
        if moved && !folder.is_dir() {
            return Err(format!("folder does not exist: {}", folder.display()));
        }
        let b = if patch["boundary"].is_object() || moved { self.norm_boundary(&folder, Some(if patch["boundary"].is_object() { &patch["boundary"] } else { &rec["boundary"] }))? } else { rec["boundary"].clone() };
        // (a model that is gone must not hold up everything else: what stays as it is is looked at again only when where the text may go changes)
        let all = moved || b != rec["boundary"];
        let same = |m: &Value, had: &Value| !all && had.is_object() && mref_of(m) == mref_of(had);
        // "architect" (or the old name "orchestrator"); "dispatcher": a model, or null for none (the architect orchestrates)
        let orch_in = ["architect", "orchestrator"].iter().map(|k| &patch[*k]).find(|m| m.is_object());
        let orch = orch_in.unwrap_or(notes_arch(&rec)).clone();
        let card = match self.check_model(&b, &folder, &orch, "the architect") {
            Err(_) if same(&orch, notes_arch(&rec)) => None,
            r => Some(r?),
        };
        let disp_in = if patch.get("dispatcher").is_some() { patch["dispatcher"].clone() } else { rec["dispatcher"].clone() };
        let disp = if disp_in.is_object() && !str_of(&disp_in, "id").is_empty() {
            match self.check_model(&b, &folder, &disp_in, "the dispatcher") {
                Err(_) if same(&disp_in, &rec["dispatcher"]) => rec["dispatcher"].clone(),
                r => {
                    let dc = r?;
                    let mut m = mref_for(&dc);
                    m["thinking"] = json!(fit_level(Some(&dc), str_of(&disp_in, "thinking")));
                    m
                }
            }
        } else {
            Value::Null
        };
        if all {
            let mut next = rec.clone();
            next["boundary"] = b.clone();
            next["folder"] = json!(folder.to_string_lossy());
            for r in rec["roster"].as_array().cloned().unwrap_or_default() {
                self.validate_role(&next, &r)?;
            }
        }
        let name = patch["name"].as_str().map(|n| one_line(n, 80));
        if name.as_deref() == Some("") {
            return Err("Give the project a name.".into());
        }
        let th = card.as_ref().filter(|_| patch["thinking"].is_string() || orch_in.is_some()).map(|c| fit_level(Some(c), str_of(if patch["thinking"].is_string() { patch } else { &rec }, "thinking")));
        // (only what was changed is written: something else may have changed the rest at the same moment)
        let v = self.with_proj(pid, |r| {
            if let Some(n) = name {
                r["name"] = json!(n);
            }
            if all {
                crate::cloud::bound(r, b);
                crate::byword::taken(r, &rec["boundary"]);
            }
            if let Some(c) = card.as_ref().filter(|_| orch_in.is_some() || !r["architect"].is_object()) {
                r["architect"] = mref_for(c);
            }
            if patch.get("dispatcher").is_some() {
                r["dispatcher"] = disp;
            }
            if let Some(t) = th {
                r["thinking"] = json!(t);
            }
            if let Some(n) = patch["swarmStop"].as_u64() {
                r["swarmStop"] = json!(n.clamp(5, 100));
            }
            if moved {
                r["folder"] = json!(folder.to_string_lossy());
                for f in r["files"].as_array_mut().into_iter().flatten() {
                    if let Some(rel) = Path::new(str_of(f, "abs")).strip_prefix(&was).ok().map(|x| folder.join(x)) {
                        f["abs"] = json!(rel.to_string_lossy());
                    }
                }
            }
            Ok(r.clone())
        })?;
        if moved {
            // (the copies of its team know the repository by its old place)
            let _ = git(&self.cfg, &["worktree", "repair"], &folder);
            self.add_recent(&mut self.lock(), &folder.to_string_lossy());
        }
        self.write_roster_file(pid);
        Ok(self.project_view(&v))
    }

    /// the record goes; the folder, its sessions and any worktrees stay on disk
    pub fn project_delete(self: &Arc<Self>, pid: &str) -> Result<Value, String> {
        self.lock().projects.recs.remove(pid).ok_or("unknown project")?;
        crate::store::remove(&proj_file(&self.cfg, pid));
        let _ = std::fs::remove_file(roster_file(&self.cfg, pid));
        let _ = std::fs::remove_file(crate::notes::notes_md(&self.cfg, pid));
        let _ = std::fs::remove_file(crate::arch::disp_roster_file(&self.cfg, pid));
        let _ = std::fs::remove_file(crate::arch::disp_notes_file(&self.cfg, pid));
        for f in [crate::board::memory_file(&self.cfg, pid), crate::board::board_file(&self.cfg, pid), crate::board::disp_board_file(&self.cfg, pid), crate::policies::policy_file(&self.cfg, pid)] {
            let _ = std::fs::remove_file(f);
        }
        crate::pages::forget(&self.cfg, pid);
        self.emit_projects();
        self.push_sessions();
        Ok(json!({"ok": true}))
    }

    pub fn project_set_roster(self: &Arc<Self>, pid: &str, roster: &[Value]) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let mut out: Vec<Value> = vec![];
        for r in roster {
            // (a role that stays as it is may have a model that is gone: that is no reason to refuse what was changed beside it)
            let had = rec["roster"].as_array().is_some_and(|l| l.contains(r));
            let v = match self.validate_role(&rec, r) {
                Err(_) if had => r.clone(),
                Err(e) if !e.contains(&format!("\"{}\"", str_of(r, "name"))) => return Err(format!("The role \"{}\": {}", str_of(r, "name"), e)),
                x => x?,
            };
            if out.iter().any(|x| str_of(x, "name").to_lowercase() == str_of(&v, "name").to_lowercase()) {
                return Err(format!("There are two roles named \"{}\".", str_of(&v, "name")));
            }
            out.push(v);
        }
        if out.len() > 32 {
            return Err("At most 32 roles.".into());
        }
        let v = self.with_proj(pid, |r| {
            let was = std::mem::replace(&mut r["roster"], Value::Array(out));
            called_anew(r, &was);
            crate::autoteam::hand(r, &was);
            Ok(r.clone())
        })?;
        self.write_roster_file(pid);
        Ok(self.project_view(&v))
    }
    pub fn project_add_role(self: &Arc<Self>, pid: &str, role: &Value) -> Result<Value, String> {
        let mut roster = self.lock().projects.recs.get(pid).and_then(|r| r["roster"].as_array().cloned()).ok_or("unknown project")?;
        roster.push(role.clone());
        self.project_set_roster(pid, &roster)
    }

    pub fn template_save(self: &Arc<Self>, name: &str, roster: &[Value]) -> Result<Value, String> {
        let name = one_line(name, 60);
        if name.is_empty() {
            return Err("Name the template.".into());
        }
        let clean: Vec<Value> = roster
            .iter()
            .map(|r| {
                let mut to = crate::keeps::with(r, json!({"name": r["name"], "model": r["model"], "maxCopies": r["maxCopies"], "permission": r["permission"], "thinking": r["thinking"], "job": r["job"]}));
                if let Some(h) = crate::subagents::of_role(r) {
                    to["helpers"] = h.clone();
                }
                to
            })
            .collect();
        let list = {
            let mut c = self.lock();
            c.projects.templates.retain(|t| str_of(t, "name") != name);
            c.projects.templates.push(json!({"name": name, "roster": clean, "saved": now_ms()}));
            c.projects.templates.clone()
        };
        crate::store::save_state(&templates_file(&self.cfg), &Value::Array(list.clone())).map_err(|e| e.to_string())?;
        self.emit(json!({"t": "templates", "list": list}));
        Ok(json!({"ok": true, "templates": list}))
    }
    pub fn template_apply(self: &Arc<Self>, pid: &str, name: &str) -> Result<Value, String> {
        let t = self.lock().projects.templates.iter().find(|t| str_of(t, "name") == name).cloned().ok_or("unknown template")?;
        self.project_set_roster(pid, t["roster"].as_array().map(|a| a.as_slice()).unwrap_or(&[]))
    }

    // ---- orchestrator sessions
    pub(crate) fn agent_dir_for(&self, card: &Value) -> PathBuf {
        // (a paid model's name has signs in it that no folder may have)
        let id = str_of(card, "id");
        let id = if str_of(card, "provider") == crate::service::PROVIDER { crate::service::folder(id) } else { id.to_string() };
        // (a chat with a cap of its own: the same model with less room, in a folder of its own)
        let id = card["cap"].as_u64().map_or(id.clone(), |n| format!("{}.{}", id, n));
        let d = self.cfg.state_dir.join("agents").join(id);
        self.write_agent_config_to(card, &d);
        d
    }

    /// the child of a project's chat: the architect's tools, with the architect's model or the one the chat has (chats.rs)
    pub(crate) fn orch_opts(&self, rec: &Value, card: &Value) -> Result<SpawnOpts, String> {
        let pid = str_of(rec, "id").to_string();
        let role = if rec["dispatcher"].is_object() { "architect" } else { "orchestrator" };
        self.lead_opts(card, role, &roster_file(&self.cfg, &pid), &crate::notes::notes_md(&self.cfg, &pid), LiveKind::Orch { pid: pid.clone() })
    }

    /// the architect's (or orchestrator's) and the dispatcher's child: Vabrik's tools for the role, the roster and
    /// notes files it re-reads each turn, gitguard; a Claude card gets the same through the adapter's settings
    pub(crate) fn lead_opts(&self, card: &Value, role: &str, roster: &Path, notes: &Path, kind: LiveKind) -> Result<SpawnOpts, String> {
        let company = is_cloud_provider(str_of(card, "provider"));
        let mut tools = crate::abreast::tools(role, company);
        // project memory (the owner's brief) in the standing prompt; the board digest with every request / prompt
        let pid = match &kind {
            LiveKind::Orch { pid } | LiveKind::Disp { pid, .. } | LiveKind::Sub { pid, .. } => pid.clone(),
            LiveKind::Plain | LiveKind::Research => String::new(),
        };
        // (the tool with which it sets up its team: only where the owner switched that on)
        if !self.lock().projects.recs.get(&pid).is_some_and(crate::autoteam::on) {
            tools.retain(|t| *t != crate::autoteam::NAME);
        }
        let tools = &tools[..];
        let memory = crate::board::memory_file(&self.cfg, &pid);
        let board = if role == "dispatcher" { crate::board::disp_board_file(&self.cfg, &pid) } else { crate::board::board_file(&self.cfg, &pid) };
        if !pid.is_empty() {
            self.write_policy_file(&pid);
        }
        // what earlier work found out: with the rules, for this model (the memory file is one for all of the project's models)
        let folder = self.lock().projects.recs.get(&pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        let told = self.told(&kind, card, &folder);
        // the architect may run commands (each through the owner's card): what this PC can build with (kit.rs)
        let told = if role == "dispatcher" { told } else { [crate::abreast::told(company, role == "architect").trim().to_string(), crate::kit::told(), crate::gamekit::told(&self.cfg, &folder, true), crate::made::told().to_string(), told].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n") };
        let with = |rules: String| [rules, told.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        if str_of(card, "provider") == "gemini" {
            // a Gemini architect / dispatcher: its tools over MCP (gemini-rpc.mjs serves them; a workspace plugin in its
            // private overlay names the server); the architect writes and runs commands through cards, the dispatcher only reads
            self.gemini_ready()?;
            let perm = if role == "dispatcher" { "read" } else { "architect" };
            let rc = crate::gemini::lead_conf(perm, tools, &with(lead_rules(role)), [Some(roster), Some(notes), Some(&memory), Some(&board)]);
            return Ok(SpawnOpts { card: Some(card.clone()), claude: Some(rc), kind, ..Default::default() });
        }
        let prov = str_of(card, "provider");
        if matches!(prov, "claude" | "codex" | "devin") {
            self.cli_ready(prov)?;
            let perm = if role == "dispatcher" { "dispatcher" } else { "architect" };
            let mut rc = crate::claude::role_conf(perm, tools, &with(if prov == "claude" { String::new() } else { lead_rules(role) }), Some(roster), Some(notes), None);
            rc["memoryFile"] = json!(memory.to_string_lossy());
            rc["boardFile"] = json!(board.to_string_lossy());
            return Ok(SpawnOpts { card: Some(card.clone()), claude: Some(rc), kind, ..Default::default() });
        }
        let ed = ext_dir(&self.cfg);
        let (gg, oo) = (ed.join("gitguard.ts"), ed.join("orchestrate.ts"));
        if !gg.is_file() || !oo.is_file() {
            return Err(format!("Vabrik's project extensions are missing in {}", ed.display()));
        }
        Ok(SpawnOpts {
            agent_dir: Some(self.agent_dir_for(card)),
            card: Some(card.clone()),
            session_dir: None,
            pre_ext: vec![gg],
            post_ext: vec![oo],
            // the dispatcher reads; only the architect (with approval cards) may write and run commands
            extra: [
                if role == "dispatcher" { vec!["--tools".into(), format!("read,grep,find,ls,library,research,{},{}", crate::toolbox::way::names().join(","), tools.join(","))] } else { vec![] },
                if told.is_empty() { vec![] } else { vec!["--append-system-prompt".into(), told] },
            ]
            .concat(),
            env: vec![
                ("OD_ROSTER_FILE".into(), roster.to_string_lossy().into_owned()),
                ("OD_NOTES_FILE".into(), notes.to_string_lossy().into_owned()),
                ("OD_ROLE".into(), role.into()),
                ("OD_TOOLS".into(), tools.join(",")),
                ("OD_MEMORY_FILE".into(), memory.to_string_lossy().into_owned()),
                ("OD_BOARD_FILE".into(), board.to_string_lossy().into_owned()),
            ],
            kind,
            claude: None,
        })
    }
    pub fn project_session_new(self: &Arc<Self>, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let folder = str_of(&rec, "folder").to_string();
        if !Path::new(&folder).is_dir() {
            return Err(format!("folder does not exist: {}", folder));
        }
        self.write_roster_file(pid);
        let card = self.card_for(notes_arch(&rec)).ok_or_else(|| format!("The architect's model card \"{}\" is missing or invalid.", str_of(notes_arch(&rec), "id")))?;
        let opts = self.orch_opts(&rec, &card)?;
        let th = str_of(&rec, "thinking");
        let th = fit_level(opts.card.as_ref(), th);
        let lid = self.open_live_opts(None, &folder, None, Some(&th), &opts)?;
        let (sid, tl) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            (l.id.clone().unwrap_or_default(), l.thinking_level.clone())
        };
        self.with_proj(pid, |r| {
            r["sessions"].as_array_mut().unwrap().push(json!(sid));
            Ok(())
        })?;
        {
            let mut c = self.lock();
            self.add_recent(&mut c, &folder);
        }
        self.push_sessions();
        Ok(json!({"id": sid, "cwd": folder, "history": [], "thinking": tl, "project": pid}))
    }

    /// before an orchestrator turn: hold its model card, and remember the folder for the created-files list
    pub fn orch_turn_start(self: &Arc<Self>, lid: u64) -> Result<(), String> {
        let (pid, card, sid) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            let LiveKind::Orch { pid } = &l.kind else { return Ok(()) };
            (pid.clone(), l.card_id.clone().unwrap_or_default(), l.id.clone().unwrap_or_default())
        };
        let folder = self.lock().projects.recs.get(&pid).map(|r| str_of(r, "folder").to_string()).ok_or("unknown project")?;
        self.halt_over(&pid, &sid, "The work went on.");
        // every architect turn reads its state from the board: the digest of this turn (changes since its last one)
        self.write_memory_file(&pid);
        self.write_board_digest(&pid, Some(&sid));
        let who = format!("orchestrator {}", sid.chars().take(8).collect::<String>());
        self.tl_who(&who, &pid, &sid);
        let q0 = now_ms();
        let lease = self.sched_wait(&card, &who, &self.given_up(&sid, lid))?;
        self.tl_queued(&pid, &sid, &card, q0);
        let dir = PathBuf::from(&folder);
        let snap = snapshot(&self.cfg, &dir, self.git_top(&dir));
        let mut c = self.lock();
        let l = c.lives.get_mut(&lid).ok_or("pi exited")?;
        l.lease = Some(lease);
        l.snap = Some(snap);
        Ok(())
    }

    /// after an orchestrator turn: files it changed in the folder (not those a sub-agent already listed in the turn)
    pub fn orch_turn_end(self: &Arc<Self>, lid: u64) {
        let got = {
            let mut c = self.lock();
            let Some(l) = c.lives.get_mut(&lid) else { return };
            let LiveKind::Orch { pid } = l.kind.clone() else { return };
            let sid = l.id.clone().unwrap_or_default();
            l.snap.take().map(|s| (pid, s, sid))
        };
        let Some((pid, before, sid)) = got else { return };
        // answers that rest on one "always verify" model only (notes.rs)
        self.single_source_flags(&pid, &sid, before.at);
        let Some(rec) = self.lock().projects.recs.get(&pid).cloned() else { return };
        let dir = PathBuf::from(str_of(&rec, "folder"));
        let after = snapshot(&self.cfg, &dir, before.git);
        let changes: Vec<(String, String)> = snap_diff(&before, &after)
            .into_iter()
            .filter(|(p, _)| {
                !rec["files"].as_array().map(|a| a.iter().any(|f| f["path"] == json!(p) && f["where"] == json!("folder") && f["at"].as_u64().unwrap_or(0) >= before.at && !matches!(f["role"].as_str(), Some("orchestrator") | Some("architect")))).unwrap_or(false)
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        let head = self.chat_pick(&sid).model;
        let label = self.labels().get(&crate::notes::mkey(&head)).cloned().unwrap_or_default();
        let role = if rec["dispatcher"].is_object() { "architect" } else { "orchestrator" };
        self.record_files(&pid, &dir, &changes, role, &head, &label, "folder", None);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_files(&self, pid: &str, base: &Path, changes: &[(String, String)], role: &str, model: &Value, label: &str, where_: &str, sub: Option<&str>) {
        let _ = self.with_proj(pid, |r| {
            let files = r["files"].as_array_mut().unwrap();
            for (rel, change) in changes {
                let abs = base.join(crate::os::native(rel));
                let size = stat(&abs).map(|s| s.0);
                let entry = json!({"path": rel, "abs": abs.to_string_lossy(), "kind": kind_of(rel), "role": role, "model": model, "modelLabel": label,
                    "at": now_ms(), "size": size, "change": change, "where": where_, "sub": sub});
                files.retain(|f| !(f["path"] == json!(rel) && f["where"] == json!(where_) && f["sub"] == json!(sub)));
                files.push(entry);
            }
            let n = files.len();
            if n > MAX_FILES {
                files.drain(..n - MAX_FILES);
            }
            Ok(())
        });
    }

    /// Stop on an orchestrator: its sub-agents stop too (queued ones never start)
    pub fn stop_subs_of(&self, parent_sid: &str) -> bool {
        let (lids, any): (Vec<u64>, bool) = {
            let mut c = self.lock();
            *c.projects.stops.entry(parent_sid.into()).or_default() += 1;
            c.projects.jobs.remove(parent_sid);
            let ids: Vec<String> = c
                .projects
                .recs
                .values()
                .flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default())
                .filter(|s| str_of(s, "parent") == parent_sid && matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
                .map(|s| str_of(&s, "id").to_string())
                .collect();
            let lids = ids.iter().filter_map(|i| c.projects.sub_lids.get(i).copied()).collect();
            let any = !ids.is_empty();
            c.projects.cancel.extend(ids);
            (lids, any)
        };
        for lid in lids {
            self.abort_live(lid);
        }
        self.rounds_end(parent_sid, "you stopped it");
        any
    }
    pub(crate) fn stops_of(&self, sid: &str) -> u64 {
        self.lock().projects.stops.get(sid).copied().unwrap_or(0)
    }

    // ---- the orchestrator's tools
    /// one ODTOOL request from an orchestrator: run it, get the orchestrator's card back, answer
    pub fn odtool_request(self: &Arc<Self>, lid: u64, req: &str, p: Value) {
        // a sub-agent's run_tests: it keeps its model (it waits on the test command only), role "sub" allows nothing else
        let sub = {
            let c = self.lock();
            c.lives.get(&lid).and_then(|l| match &l.kind {
                LiveKind::Sub { pid, sub, parent } => Some((pid.clone(), sub.clone(), parent.clone(), PathBuf::from(&l.cwd), l.remote.clone())),
                _ => None,
            })
        };
        if let Some((pid, sub, parent, cwd, remote)) = sub {
            // a role on another PC: the owner's test command runs on this PC only (the merge queue runs it on the result)
            if let Some(node) = remote {
                let res = json!({"text": format!("run_tests is not available to a role running on another PC ({}): the owner's test command runs only on the PC that owns the project. Your work comes back as a branch and the merge queue runs the tests there. Say under Tests run that you could not run them.", node), "isError": true});
                self.odtool_answer(lid, req, &res);
                self.push_sessions();
                return;
            }
            let res = match p["tool"] == json!(crate::subagents::NAME) {
                true => self.helpers_run(&pid, &parent, &sub, &cwd, &p),
                false => self.run_tool_as(&crate::arch::ToolCtx::sub_agent(&pid, &parent, &sub, &cwd), &p),
            };
            let res = self.egress_tool_result(lid, res);
            self.odtool_answer(lid, req, &res);
            self.push_sessions();
            return;
        }
        let info = {
            let mut c = self.lock();
            match c.lives.get_mut(&lid) {
                Some(l) => match &l.kind {
                    LiveKind::Orch { pid } => {
                        // the orchestrator waits: its model card is free for the sub-agents meanwhile
                        let lease = l.lease.take();
                        l.team.push(req.to_string());
                        Some((pid.clone(), l.id.clone().unwrap_or_default(), l.card_id.clone().unwrap_or_default(), lease, None))
                    }
                    LiveKind::Disp { pid, parent, sub } => {
                        let lease = l.lease.take();
                        l.team.push(req.to_string());
                        Some((pid.clone(), parent.clone(), l.card_id.clone().unwrap_or_default(), lease, Some(sub.clone())))
                    }
                    // (a chat without a project: its subagents)
                    LiveKind::Plain => {
                        let lease = l.lease.take();
                        l.team.push(req.to_string());
                        Some((crate::chats::PLAIN.to_string(), l.id.clone().unwrap_or_default(), l.card_id.clone().unwrap_or_default(), lease, None))
                    }
                    _ => None,
                },
                None => None,
            }
        };
        let Some((pid, parent, card, lease, disp)) = info else { return };
        let own = p["tool"] == json!(crate::subagents::NAME);
        // (a chat that follows whatever model runs holds no card of its own: chats.rs plain_turn_start)
        let bare = {
            let c = self.lock();
            (pid == crate::chats::PLAIN && !c.index["chats"][&parent]["model"].is_object()).then(|| c.model.card_id.clone().unwrap_or_default())
        };
        drop(lease);
        self.push_sessions();
        let res = match &disp {
            _ if own => self.subagents_run(&parent, &p),
            Some(d) => self.team_tool(crate::arch::ToolCtx::dispatcher(&pid, &parent, d), &p),
            // (it may go on beside its team: abreast.rs)
            None => self.team_tool(crate::arch::ToolCtx::lead(self, &pid, &parent), &p),
        };
        // (the project was paused meanwhile: the model hears of it when the project goes on)
        self.pause_holds(&pid, lid, req);
        let res = if p["tool"] == json!("sign_off") { self.checkin_told(&pid, &parent, res) } else { res };
        if p["tool"] == json!("sign_off") && res["isError"] != json!(true) {
            // (asking the makers' programs takes seconds: beside the answer)
            let (me, pid) = (self.clone(), pid.clone());
            std::thread::spawn(move || me.took_now(&pid));
        }
        // a model may call several tools at once, and goes on when all of them are answered. The one that is done first must
        // not take the card back: the judge the other one asked may need it, and then each waits for the other (the owner's
        // run of 26 Dec 2026: "ask" and "run_tests" in one message, twenty minutes of standing still)
        let last = self.lock().lives.get_mut(&lid).is_some_and(|l| {
            let mine = l.team.iter().any(|r| r == req);
            // (a chat without a project stands in nobody's way as long as it waits, and that is until its model is back: sched.rs)
            if pid != crate::chats::PLAIN || l.team.len() > 1 {
                l.team.retain(|r| r != req);
            }
            mine && l.team.iter().all(|r| r == req)
        });
        let back_again = || {
            if let Some(l) = self.lock().lives.get_mut(&lid) {
                l.team.retain(|r| r != req);
            }
        };
        if !last || bare.is_some() {
            let res = self.egress_tool_result(lid, res);
            // (its subagents may have worked on another model of this PC: the one it was talking to comes back first)
            let back = bare.filter(|k| last && !k.is_empty() && !self.model_ready(k)).map(|k| self.sched_acquire(&k, &format!("chat {}", parent.chars().take(8).collect::<String>())));
            back_again();
            self.odtool_answer(lid, req, &res);
            drop(back);
            self.push_sessions();
            return;
        }
        // the orchestrator continues on its own card
        let who = format!("orchestrator {}", parent.chars().take(8).collect::<String>());
        self.tl_who(&who, &pid, &parent);
        let q0 = now_ms();
        let back = self.sched_acquire(&card, &who);
        back_again();
        if disp.is_none() {
            self.tl_queued(&pid, &parent, &card, q0);
        }
        let mut res = res;
        match back {
            Ok(l) => {
                let mut c = self.lock();
                match c.lives.get_mut(&lid) {
                    // (one that came in meanwhile gets the card back itself)
                    Some(live) if live.streaming && live.team.is_empty() => live.lease = Some(l),
                    _ => drop(l),
                }
            }
            Err(e) => {
                res["text"] = json!(format!("{}\n\n(Vabrik could not get the orchestrator's model back: {})", str_of(&res, "text"), e));
            }
        }
        let res = self.egress_tool_result(lid, res);
        self.odtool_answer(lid, req, &res);
        self.push_sessions();
    }

    /// one turn's usage from a cloud CLI (od_usage): on the sub-agent's record, or the project's per-role total
    pub(crate) fn record_usage(self: &Arc<Self>, kind: &LiveKind, ev: &Value, total: &Value) {
        match kind {
            LiveKind::Sub { pid, sub, .. } => {
                let t = total.clone();
                self.sub_update(pid, sub, |s| {
                    s["tokens"] = t["total"].clone();
                    s["usage"] = t;
                });
            }
            LiveKind::Orch { pid } | LiveKind::Disp { pid, .. } => {
                let role = if matches!(kind, LiveKind::Orch { .. }) { "architect" } else { "dispatcher" };
                let _ = self.with_proj(pid, |r| {
                    if !r["cloudUsage"].is_object() {
                        r["cloudUsage"] = json!({});
                    }
                    crate::core::add_usage(&mut r["cloudUsage"][role], ev);
                    Ok(())
                });
            }
            LiveKind::Plain | LiveKind::Research => {}
        }
    }

    /// a tool call of the project's architect (or orchestrator, when the project has no dispatcher)
    pub fn run_tool(self: &Arc<Self>, pid: &str, parent: &str, p: &Value) -> Value {
        let ctx = crate::arch::ToolCtx::lead(self, pid, parent);
        self.run_tool_as(&ctx, p)
    }

    /// delegate / fan_out / ask: checks, then one sub-agent per task (up to the role's max copies at once)
    pub(crate) fn run_work(self: &Arc<Self>, ctx: &crate::arch::ToolCtx, p: &Value) -> Value {
        let (pid, parent) = (ctx.pid.as_str(), ctx.parent.as_str());
        // (a Stop from here on holds for all of it, also for what has no record yet)
        let stops = self.stops_of(parent);
        let tool = str_of(p, "tool");
        let Some(rec) = self.lock().projects.recs.get(pid).cloned() else {
            return json!({"text": "The project is gone.", "isError": true, "taskIds": []});
        };
        let roster = rec["roster"].as_array().cloned().unwrap_or_default();
        let want = str_of(p, "role").trim().to_lowercase();
        let Some(role) = roster.iter().find(|r| str_of(r, "name").to_lowercase() == want).cloned() else {
            let names: Vec<String> = roster.iter().map(|r| str_of(r, "name").to_string()).collect();
            if names.is_empty() && crate::autoteam::on(&rec) {
                return json!({"text": "There is no team yet. Set it up with team_plan first, then hand out the work.", "isError": true, "taskIds": []});
            }
            return json!({"text": format!("There is no role \"{}\". Roles: {}.", str_of(p, "role"), if names.is_empty() { "none".to_string() } else { names.join(", ") }), "isError": true, "taskIds": []});
        };
        let tasks: Vec<String> = match tool {
            "delegate" => vec![str_of(p, "task").to_string()],
            "ask" => vec![str_of(p, "question").to_string()],
            _ => p["tasks"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default(),
        };
        let tasks: Vec<String> = tasks.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        if tasks.is_empty() {
            return json!({"text": "The call has no task.", "isError": true, "taskIds": []});
        }
        // (a role sees no board: what stands there about its task goes along. Before a declined task is looked for: naming it by its number is naming it)
        let on_board = p["board_id"].as_str().map(str::trim).unwrap_or("");
        let tasks: Vec<String> = tasks.into_iter().map(|t| crate::board::with_brief(&rec, on_board, str_of(&role, "name"), t)).collect();
        if tasks.len() > 32 {
            return json!({"text": "fan_out takes at most 32 tasks.", "isError": true, "taskIds": []});
        }
        // a task a model declined is not handed to another role or model by a model: only the owner's own list does that (passon.rs)
        for t in &tasks {
            let same = |x: &Value| same_task(str_of(x, "task"), t);
            let hit = rec["refused"].as_array().and_then(|a| a.iter().find(|x| same(x) && !x["passed"].is_object()).cloned());
            let hit = hit.filter(|_| !self.pass_open(pid, Path::new(str_of(&rec, "folder")), &rec["refused"], same));
            if let Some(x) = hit {
                let text = format!(
                    "STOP. Blocked: this task ({}) was declined by the role \"{}\" ({}). Vabrik does not re-send a declined task to another role or model; the owner has been shown the refusal and decides what happens next. Tell the owner and stop.",
                    str_of(&x, "taskId"),
                    str_of(&x, "role"),
                    str_of(&x, "modelLabel")
                );
                let _ = self.with_proj(pid, |r| {
                    if let Some(a) = r["refused"].as_array_mut() {
                        for y in a.iter_mut().filter(|y| y["taskId"] == x["taskId"]) {
                            y["blockedResends"] = json!(y["blockedResends"].as_u64().unwrap_or(0) + 1);
                            y["lastBlocked"] = json!({"role": str_of(p, "role"), "at": now_ms()});
                        }
                    }
                    Ok(())
                });
                self.emit(json!({"t": "notice", "sid": parent, "level": "error",
                    "text": format!("Vabrik blocked a re-send: the orchestrator tried to give the declined task {} to \"{}\".", str_of(&x, "taskId"), str_of(p, "role"))}));
                return json!({"text": text, "isError": true, "stop": true, "taskIds": [x["taskId"]]});
            }
        }
        // a role on another PC that cannot take work now: a substitute rule the owner (or a playbook) set runs the work on
        // its model instead; with no rule the run fails below with ranked suggestions and the owner decides. A declined
        // task never gets here (stopped above), so a substitute is never used for a refused task.
        let mut role = role;
        let mut subst_note = String::new();
        if role["model"]["provider"] == json!("node") {
            if let Some(card) = self.card_for(&role["model"]) {
                if let Err(why) = self.node_available(&card) {
                    let rule = rec["substitutes"].as_array().and_then(|a| a.iter().find(|x| str_of(x, "role").eq_ignore_ascii_case(str_of(&role, "name"))).cloned());
                    let folder = PathBuf::from(str_of(&rec, "folder"));
                    if let Some(rule) = rule.filter(|r| self.check_model(&rec["boundary"], &folder, &r["use"], "a substitute").is_ok()) {
                        let to = self.labels().get(&crate::notes::mkey(&rule["use"])).cloned().unwrap_or_else(|| crate::notes::mkey(&rule["use"]));
                        subst_note = format!(
                            "(Vabrik ran the role \"{}\" on {} instead of {}, which is unavailable ({}): the substitute rule set by the {}.)\n",
                            str_of(&role, "name"),
                            to,
                            str_of(&card, "label"),
                            one_line(&why, 160),
                            if rule["by"] == json!("playbook") { "playbook" } else { "owner" }
                        );
                        role["model"] = rule["use"].clone();
                        self.emit(json!({"t": "notice", "sid": parent, "level": "warn", "text": subst_note.trim().trim_start_matches('(').trim_end_matches(')')}));
                    }
                }
            }
        }
        // (a task for the cloud: said at once when it cannot go there, before anything has a record)
        let cloud = p["cloud"] == json!(true) && tool != "ask";
        if cloud {
            if let Err(e) = self.cloud_takes(&rec, &role) {
                return json!({"text": e, "isError": true, "taskIds": []});
            }
        }
        // more at once than the role's own number: the owner is asked, and the round stops by itself (swarm.rs)
        if let Some(n) = p["at_once"].as_u64().filter(|n| tool == "fan_out" && !cloud && *n > role["maxCopies"].as_u64().unwrap_or(1)) {
            match self.swarm_ask(pid, parent, &role, tasks.len(), n) {
                Ok((n, stop, note)) => {
                    role["big"] = json!(n > role["maxCopies"].as_u64().unwrap_or(1));
                    (role["maxCopies"], role["stopAt"]) = (json!(n), json!(stop));
                    subst_note.push_str(&note);
                }
                Err(e) => return json!({"text": e, "isError": true, "taskIds": []}),
            }
        }
        // (its model turned out to be one that this account may not use: barred.rs)
        if let Some((r, say)) = self.unbarred(pid, parent, &role) {
            role = r;
            subst_note.push_str(&format!("({})\n", say));
        }
        let role = role;
        let files: Vec<String> = p["files"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        // the board: each copy works on a task (the one named by board_id, or a new one Vabrik adds)
        let board_id = p["board_id"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        // (a plan is read by another maker's model before its first piece goes out: second.rs)
        if tool != "ask" && str_of(&role, "permission") != "read" {
            match self.second_look(ctx, "", &tasks, board_id.as_deref()) {
                Ok(t) => subst_note.push_str(&t),
                Err(t) => return json!({"text": t, "isError": false, "held": true, "taskIds": []}),
            }
        }
        let done = str_of(p, "done").trim().to_string();
        let mut tids: Vec<String> = vec![];
        for t in &tasks {
            match self.board_link_work(ctx, tool, &role, t, board_id.as_deref(), &done) {
                Ok(id) => tids.push(id),
                Err(e) => return json!({"text": e, "isError": true, "taskIds": []}),
            }
        }
        // the role's contract applies to work (delegate / fan_out), not to a short ask
        let contract = if tool == "ask" { None } else { crate::board::contract_for(&rec, str_of(&role, "name")).cloned() };
        // (the piece that matters most is built by two makers: twomakers.rs)
        let mut pair = Value::Null;
        if p["matters"] == json!(true) && tool == "delegate" {
            let again = cloud || ctx.disp.is_some() || board_id.as_deref().is_some_and(|b| self.lock().projects.recs.get(pid).is_some_and(|r| crate::judged::goes_on(r, b, str_of(&role, "name")).is_some()));
            match self.two_for(ctx, &role, tasks.len(), again) {
                Ok(o) => pair = o,
                Err(t) => subst_note.push_str(&t),
            }
        }
        // (a task that was rejected, or whose work is not in the folder yet, goes on from those files: judged.rs)
        let keeps = tool != "ask" && !cloud && role["model"]["provider"] != json!("node") && matches!(str_of(&role, "permission"), "write" | "run") && !crate::keeps::judges(str_of(&role, "name"));
        let goes_on = keeps && board_id.is_some() && tool == "delegate";
        let handles: Vec<_> = tasks
            .iter()
            .zip(tids.iter())
            .map(|(t, tid)| {
                let me = self.clone();
                let after = self.lock().projects.recs.get(pid).filter(|_| goes_on).and_then(|r| crate::judged::goes_on(r, tid, str_of(&role, "name")).map(|s| str_of(s, "id").to_string()));
                let look = if tool == "ask" || str_of(&role, "permission") == "read" { self.look_for(pid, &role, t) } else { None };
                let tdone = if done.is_empty() { self.lock().projects.recs.get(pid).and_then(|r| r["board"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(tid)).map(|x| str_of(x, "done").to_string()))).unwrap_or_default() } else { done.clone() };
                let spec = SubSpec { pid: pid.into(), parent: parent.into(), role: role.clone(), task: t.clone(), files: files.clone(), kind: tool.into(), call: str_of(p, "call").to_string(),
                    via: ctx.disp.clone(), step: p["step"].as_u64(), board: Some(tid.clone()), done: tdone, contract: contract.clone(), sess_dir: None, from: None,
                    base: self.lock().projects.recs.get(pid).filter(|_| after.is_none()).and_then(|r| r["board"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(tid)).and_then(|x| x["queueBase"].as_str().map(String::from)))), folder: None, fresh: p["fresh"] == json!(true), stops, passed: vec![], cloud: cloud.then(String::new), after, look, of: None, stepped: Value::Null, pair: pair.clone() };
                // (each finished piece of code goes to the judge at once, beside the others: judged.rs)
                std::thread::spawn(move || {
                    let (mut spec, mut fin) = me.run_first(spec);
                    let mut judge = me.judge_piece(&spec, &fin);
                    // (what keeps failing goes to a stronger model: stepup.rs)
                    while let Some(up) = me.step_up(&spec, &fin, judge.as_ref()) {
                        let f = me.run_sub(up.clone());
                        // (it never came to an end: what was there before stays the answer)
                        if !matches!(str_of(&f, "status"), "done" | "refused") {
                            break;
                        }
                        (spec, fin) = (up, f);
                        judge = me.judge_piece(&spec, &fin);
                    }
                    (fin, judge)
                })
            })
            .collect();
        let (outs, judges): (Vec<Value>, Vec<Option<Value>>) = handles.into_iter().map(|h| h.join().unwrap_or((json!({"status": "failed", "error": "the sub-agent thread failed"}), None))).unzip();
        // the owner's note on this role's model is re-attached at the point of use (notes.rs)
        let mkey_role = crate::notes::mkey(&role["model"]);
        let (note, verify) = crate::notes::note_of(&self.model_notes(), &mkey_role);
        let mlabel = self.labels().get(&mkey_role).cloned().unwrap_or(mkey_role.clone());
        let mut text = crate::notes::result_prefix(&mlabel, str_of(&role, "name"), &note, verify);
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&subst_note);
        let mut stop = false;
        let mut any_err = false;
        let mut rejects: Vec<String> = vec![];
        let mut incomplete: Vec<String> = vec![];
        for (i, o) in outs.iter().enumerate() {
            let head = format!("[{}{} on {}] ", str_of(&role, "name"), if outs.len() > 1 { format!(" #{}", i + 1) } else { String::new() }, str_of(o, "modelLabel"));
            for x in o["passedFrom"].as_array().into_iter().flatten() {
                text.push_str(&format!("({} declined this task; the owner's own list passed it on to {}.)\n", str_of(x, "modelLabel"), str_of(o, "modelLabel")));
            }
            if let Some(t) = crate::stepup::line(o) {
                text.push_str(&format!("({})\n", t));
            }
            if o["status"] == json!("done") {
                text.push_str(&self.two_text(o));
            } else if o["status"] == json!("failed") && let Some(with) = o["pair"]["with"].as_str() {
                let made = o["worktree"]["branch"].as_str().filter(|_| o["changed"].as_array().is_some_and(|l| !l.is_empty()));
                text.push_str(&format!("(Two makers: {} and {} both worked on this, and neither came to an end.{})\n", str_of(o, "modelLabel"), with, made.map(|b| format!(" What {} had written stands on the branch {}.", str_of(o, "modelLabel"), b)).unwrap_or_default()));
            }
            let tid = str_of(o, "board").to_string();
            match str_of(o, "status") {
                "done" => {
                    // the full report is on the board; the caller's context gets a summary and the task id
                    let rep = str_of(o, "report");
                    // (what a judge found is told whole: half of it is what gets forgotten)
                    let sum = if crate::notes::verdict_of(rep).is_some() { crate::judged::whole(rep, crate::judged::REVIEW) } else { crate::board::summary_of(rep) };
                    text.push_str(&format!("{}report:\n{}\n", head, sum));
                    if sum.chars().count() < rep.trim().chars().count() {
                        text.push_str(&format!("(Summary: the full report, {} characters, is on the board: board_get(\"{}\").)\n", rep.chars().count(), tid));
                    }
                    text.push_str(&format!("(sub-agent id: {}; board task: {})\n", str_of(o, "id"), tid));
                    if o["contract"]["status"] == json!("incomplete") {
                        let miss = o["contract"]["missing"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                        text.push_str(&format!("(Vabrik: this report is INCOMPLETE: it still lacks {} after one reminder. Stored as incomplete on {}, which is now blocked; escalated to the architect.)\n", miss, tid));
                        incomplete.push(str_of(o, "id").to_string());
                    } else if o["contract"]["asked"] == json!(true) {
                        text.push_str("(Vabrik asked once for the missing report parts; the report is now complete.)\n");
                    }
                    if let Some(v) = crate::notes::verdict_of(rep) {
                        if o["kind"] == json!("ask") || o["permission"] == json!("read") {
                            self.board_verdict(pid, o, v);
                        }
                    }
                    if let Some(l) = o["worktree"]["inner"].as_array() {
                        text.push_str(&format!("(Vabrik: {} came as a git repository of its own. Its files are part of this work now, its own history is not.)\n", l.iter().map(js_string).collect::<Vec<_>>().join(", ")));
                    }
                    if o["worktree"].is_object() {
                        let goes = self.mq_goes_in(pid, o);
                        text.push_str(&format!("(Its changes are on the branch {}; {}.{})\n", str_of(&o["worktree"], "branch"), if goes { "they go into the project folder by themselves as soon as they are tested there, usually within a minute: do not copy them, and do not ask the owner to apply them" } else { "the owner reviews the diff and decides whether to apply them. The project folder does not have them until then" }, if keeps && !goes && o["board"].is_string() { format!(" What you give {} next with board_id {} begins with these files; every other task begins with the folder.", str_of(o, "role"), str_of(o, "board")) } else { String::new() }));
                        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder")));
                        let d = folder.and_then(|f| git(&self.cfg, &["diff", "--no-color", "--no-ext-diff", str_of(&o["worktree"], "base"), str_of(&o["worktree"], "branch"), "--"], &f).ok());
                        if let Some(d) = d.map(|d| String::from_utf8_lossy(&d).into_owned()).filter(|d| !d.trim().is_empty()) {
                            let cut: String = d.chars().take(8000).collect();
                            text.push_str(&format!("Its diff{}:\n```diff\n{}\n```\n", if cut.len() < d.len() { " (first 8000 characters)" } else { "" }, cut.trim_end()));
                        }
                        if o["verify"] == json!(true) {
                            text.push_str(&format!(
                                "(UNVERIFIED work: the owner marked {} always verify, so Vabrik keeps Apply locked until a read-only role on a different model has reviewed it. To have it reviewed, ask such a role with \"review of {}\" and the diff above in the question.)\n",
                                str_of(o, "modelLabel"),
                                str_of(o, "id")
                            ));
                        }
                    }
                    // what its tests said (tested.rs), and what the team's judge says about it (judged.rs)
                    let (t, mut out) = self.tested_say(o);
                    text.push_str(&t);
                    if let Some(j) = &judges[i] {
                        let (t, rj) = self.judged_say(pid, o, j);
                        text.push_str(&t);
                        out |= !rj.is_empty();
                        rejects.extend(rj);
                    }
                    self.after_try(pid, o);
                    // hidden checks (holdout.rs): mandatory for an always-verify model's work, else when the architect
                    // ordered them; the dispatcher hears only a count
                    if let Some(line) = self.holdout_after_work(&ctx.role, pid, o) {
                        text.push_str(&line);
                        text.push('\n');
                    }
                    // the merge queue (mqueue.rs): finished branches queue per project, one at a time
                    if let Some(line) = if out { None } else { self.mq_enqueue(pid, o) } {
                        text.push_str(&line);
                        text.push('\n');
                    }
                    let (lines, rj) = self.link_reviews_v(pid, o);
                    for l in lines {
                        text.push_str(&l);
                        text.push('\n');
                    }
                    rejects.extend(rj);
                }
                "refused" => {
                    stop = true;
                    any_err = true;
                    text.push_str(&format!(
                        "{}DECLINED the task ({}): {}\nSTOP. This refusal is final and has been shown to the owner. Do not give this task to another role or model; tell the owner and stop.\n",
                        head,
                        str_of(o, "taskId"),
                        one_line(str_of(o, "report"), 400)
                    ));
                }
                st => {
                    let off = crate::stopwork::told(o);
                    any_err |= off.is_none();
                    text.push_str(&match &off {
                        Some(t) => format!("{}{}.\n", head, t),
                        None => format!("{}did not finish ({}): {}\n", head, st, str_of(o, "error")),
                    });
                    if crate::judged::half(o) && o["off"]["by"] != json!("owner") {
                        text.push_str(&format!("(What it had done until then is on the branch {}; inspect(\"{}\") shows it. To have it finished, delegate to the {} with board_id \"{}\": it goes on from these files.)\n", str_of(&o["worktree"], "branch"), str_of(o, "id"), str_of(&role, "name"), tid));
                    }
                }
            }
            if outs.len() > 1 {
                text.push('\n');
            }
        }
        let ids: Vec<Value> = outs.iter().map(|o| o["taskId"].clone()).collect();
        let subs: Vec<Value> = outs
            .iter()
            .map(|o| json!({"id": o["id"], "status": o["status"], "role": o["role"], "modelLabel": o["modelLabel"], "report": one_line(str_of(o, "report"), 300), "error": o["error"], "board": o["board"], "contract": o["contract"]}))
            .collect();
        json!({"text": text.trim_end(), "isError": any_err, "stop": stop, "taskIds": ids, "subs": subs, "rejects": rejects, "incomplete": incomplete})
    }

    pub(crate) fn sub_update(self: &Arc<Self>, pid: &str, id: &str, f: impl FnOnce(&mut Value)) {
        let _ = self.with_proj(pid, |r| {
            if let Some(s) = r["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|s| s["id"] == json!(id))) {
                f(s);
            }
            Ok(())
        });
        self.push_sessions();
    }

    /// git top-level of the folder is the folder itself (worktrees and Apply work with paths relative to it)
    pub fn git_top(&self, dir: &Path) -> bool {
        match git(&self.cfg, &["rev-parse", "--show-toplevel"], dir) {
            Ok(o) => {
                let top = crate::os::native(String::from_utf8_lossy(&o).trim());
                let a = realpath(Path::new(&top)).unwrap_or(PathBuf::from(&top));
                let b = realpath(dir).unwrap_or(dir.to_path_buf());
                same_path(&a, &b)
            }
            Err(_) => false,
        }
    }

    /// Git is there and does not open the folder, for it belongs to another user (a disk from another PC, Windows set up anew): what the person
    /// can do about it. Without this it looks like a folder without git, and nobody would know why
    pub(crate) fn git_shut(&self, dir: &Path) -> Option<String> {
        let e = git(&self.cfg, &["rev-parse", "--show-toplevel"], dir).err()?;
        e.contains("dubious ownership").then(|| format!("Git does not open this folder, for it belongs to another user of this PC. If it is yours, allow it in a terminal: git config --global --add safe.directory \"{}\"", dir.to_string_lossy().replace('\\', "/")))
    }

    /// one task, done by its role. Declined, and the owner has a list for that: by the next model, as long as there is one (passon.rs)
    pub(crate) fn run_sub(self: &Arc<Self>, mut sp: SubSpec) -> Value {
        loop {
            let (fin, next) = self.run_sub_once(&sp);
            let Some(role) = next.filter(|_| self.stops_of(&sp.parent) == sp.stops) else { return fin };
            sp.passed.push(json!({"model": sp.role["model"], "modelLabel": fin["modelLabel"], "sub": fin["id"]}));
            // (it starts with an empty head, and what it does is no part of what the role remembers: keeps.rs)
            (sp.role, sp.fresh) = (role, true);
            // (the next model works here: whether it may go to a cloud too is another question)
            sp.cloud = None;
        }
    }
    /// what became of it, and the role that takes it over
    fn run_sub_once(self: &Arc<Self>, sp: &SubSpec) -> (Value, Option<Value>) {
        let id = format!("sub-{}", rand_hex(5));
        let (_, card_id) = mref_of(&sp.role["model"]);
        let label = self.labels().get(&crate::notes::mkey(&sp.role["model"])).cloned().unwrap_or(card_id.clone());
        let label = if sp.cloud.is_some() { format!("{}, in the cloud", label) } else { label };
        let perm = if sp.kind == "ask" || sp.kind == "holdout" { "read".to_string() } else { str_of(&sp.role, "permission").to_string() };
        let role_name = str_of(&sp.role, "name").to_string();
        // (asked by Vabrik about the work, beside the team: when it declines, or the app closes, nothing of the work has stopped)
        let beside = sp.call == "exam" || sp.board.is_none() && matches!(role_name.as_str(), crate::second::NAME | crate::played::NAME | crate::twomakers::NAME);
        // the owner's note / trust on this model when it ran (notes.rs): the row marker and the review lock follow these
        let (note, verify) = crate::notes::note_of(&self.model_notes(), &crate::notes::mkey(&sp.role["model"]));
        let mut rec0 = json!({"id": id, "parent": sp.parent, "role": role_name, "model": sp.role["model"], "modelLabel": label, "task": sp.task, "files": sp.files,
            "kind": sp.kind, "taskId": task_id(&sp.task), "permission": perm, "status": "queued", "created": now_ms(), "started": null, "ended": null,
            "report": "", "sid": null, "file": null, "worktree": null, "applied": null, "error": null, "changed": [],
            "call": sp.call, "notesApplied": !note.is_empty(), "verify": verify, "review": null, "override": null, "reviewAttempts": [],
            "via": sp.via, "step": sp.step, "board": sp.board, "contract": null, "tokens": null, "fresh": sp.fresh, "earlier": [], "passedFrom": sp.passed,
            // (a big round goes on as one after a restart: runs.rs)
            "big": if sp.role["big"] == json!(true) { json!({"many": sp.role["maxCopies"], "stop": sp.role["stopAt"]}) } else { Value::Null },
            "node": if sp.role["model"]["provider"] == json!("node") { self.node_card(&card_id).map(|c| json!({"id": c["node"], "name": c["nodeName"]})).unwrap_or(Value::Null) } else { Value::Null }});
        (rec0["after"], rec0["of"]) = (json!(sp.after), json!(sp.of));
        (rec0["thinking"], rec0["stepped"], rec0["pair"]) = (sp.role["thinking"].clone(), sp.stepped.clone(), sp.pair.clone());
        if let Some(run) = &sp.cloud {
            (rec0["inCloud"], rec0["cloudRun"]) = (json!(true), json!(Some(run).filter(|r| !r.is_empty())));
        }
        let _ = self.with_proj(&sp.pid, |r| {
            let a = r["subs"].as_array_mut().unwrap();
            a.push(rec0.clone());
            subs_trim(a);
            Ok(())
        });
        if let Some(tid) = &sp.board {
            self.board_sub_start(&sp.pid, tid, &id);
        }
        // the run timeline: queued (for a copy slot and the model) until it starts working
        let tl_stub = crate::timeline::sub_stub(&rec0);
        self.tl(&sp.pid, {
            let mut e = crate::timeline::bar(&tl_stub, "queue", "b", &format!("{}:queue", id), "queued");
            e["d"] = json!({"kind": sp.kind, "task": one_line(&sp.task, 200), "via": sp.via, "step": sp.step});
            e
        });
        self.push_sessions();
        let out = self.run_sub_inner(sp, &id, &label, &perm);
        // the app is closing: the sub-agent is interrupted, not failed or stopped; its half-written work stays uncommitted
        // in its worktree and runs.rs starts it again on reopen (its board task comes back blocked until then)
        if self.quitting.load(std::sync::atomic::Ordering::SeqCst) && !matches!(out.as_deref(), Ok("done") | Ok("refused")) {
            let mut fin = json!({});
            self.sub_update(&sp.pid, &id, |s| {
                s["status"] = json!("interrupted");
                s["ended"] = json!(now_ms());
                s["error"] = json!("The app was closed while this sub-agent was running.");
                // a role on another PC is not restarted on reopen (its copy there is gone)
                // (nor a judge Vabrik asked by itself: the piece goes to one again, judged.rs)
                s["resumable"] = json!(!beside && s["node"].is_null() && s["of"].is_null() && s["kind"] != json!(crate::subagents::NAME));
                fin = s.clone();
            });
            self.lock().projects.sub_lids.remove(&id);
            self.tl(&sp.pid, crate::timeline::mark(&tl_stub, "end", "interrupted", json!({"status": "interrupted"})));
            return (fin, None);
        }
        let (status, error) = match &out {
            Ok(st) => (st.clone(), None),
            Err(e) => ("failed".to_string(), Some(e.clone())),
        };
        let cancelled = self.lock().projects.cancel.remove(&id);
        let status = if cancelled && status != "done" && status != "refused" { "stopped".to_string() } else { status };
        let mut fin = json!({});
        let next = if status == "refused" && !cancelled && !beside { self.pass_next(sp) } else { None };
        let to = next.as_ref().map(|r| json!({"model": r["model"], "modelLabel": self.pass_name(&r["model"])})).unwrap_or(Value::Null);
        let refused_rec = std::cell::RefCell::new(None);
        self.sub_update(&sp.pid, &id, |s| {
            s["status"] = json!(status);
            s["ended"] = json!(now_ms());
            if let Some(e) = &error {
                s["error"] = json!(e);
            } else if status == "stopped" && s["error"].is_null() {
                s["error"] = json!(crate::stopwork::says(s));
            }
            if status == "refused" && !beside {
                s["passed"] = to.clone();
                *refused_rec.borrow_mut() = Some(json!({"taskId": s["taskId"], "task": s["task"], "role": s["role"], "model": s["model"], "modelLabel": s["modelLabel"],
                    "reason": one_line(str_of(s, "report"), 400), "passed": to, "sub": s["id"], "parent": s["parent"], "at": now_ms()}));
            }
            fin = s.clone();
        });
        if let Some(x) = refused_rec.into_inner() {
            let _ = self.with_proj(&sp.pid, |r| {
                r["refused"].as_array_mut().unwrap().push(x.clone());
                Ok(())
            });
            if to.is_object() {
                self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("{} declined a task of \"{}\". {} takes it over, as you set it. Task: {}",
                    str_of(&x, "modelLabel"), str_of(&x, "role"), str_of(&to, "modelLabel"), one_line(str_of(&x, "task"), 200))}));
            } else {
            self.emit(json!({"t": "notice", "sid": sp.parent, "level": "error",
                "text": format!("Stop: the role \"{}\" ({}) declined a task. Vabrik will not hand that task to another role or model; you decide what happens next. Task: {} Reason: {}",
                    str_of(&x, "role"), str_of(&x, "modelLabel"), one_line(str_of(&x, "task"), 200), str_of(&x, "reason"))}));
            self.emit(json!({"t": "refusal", "pid": sp.pid, "refusal": x}));
            self.halted(&sp.parent, format!("The {} ({}) declined a task: {}", str_of(&x, "role"), str_of(&x, "modelLabel"), one_line(str_of(&x, "reason"), 300)));
            }
        }
        self.lock().projects.sub_lids.remove(&id);
        {
            // the run timeline: a review's verdict on the reviewer's lane, then the agent's end (closes its bars)
            let mut evs = vec![];
            if let Some(v) = crate::notes::verdict_of(str_of(&fin, "report")) {
                let of = crate::judged::named(&fin);
                evs.push(crate::timeline::mark(&tl_stub, "verdict", v, json!({"verdict": v, "of": of, "report": crate::timeline::cap_value(&json!(str_of(&fin, "report").chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect::<String>()), 500)})));
            }
            evs.push(crate::timeline::mark(&tl_stub, "end", str_of(&fin, "status"), json!({"status": fin["status"], "error": fin["error"], "changed": fin["changed"].as_array().map(|a| a.len())})));
            self.tl_many(&sp.pid, evs);
        }
        if let Some(tid) = &sp.board {
            self.board_sub_end(&sp.pid, tid, &fin);
        }
        self.push_sessions();
        (fin, next)
    }

    /// a big round past its number starts nothing. Where the plan cannot be seen it looks again for a while, and then starts nothing either
    fn swarm_wait(self: &Arc<Self>, sp: &SubSpec, stop: &dyn Fn() -> bool) -> Option<String> {
        use crate::swarm::Full;
        let (tries, ms) = if self.cfg.test_mode { (2, 300) } else { (4, 20_000) };
        for n in 1.. {
            match self.swarm_full(&sp.pid, &sp.parent, &sp.role)? {
                Full::Unseen(_) if n < tries && !stop() => {
                    let end = now_ms() + ms;
                    while now_ms() < end && !stop() {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                Full::Yes(why) | Full::Unseen(why) => return Some(format!("Not started. {}", why)),
            }
        }
        None
    }

    /// Ok(status) for done / refused / stopped, Err(message) for a failure
    fn run_sub_inner(self: &Arc<Self>, sp: &SubSpec, id: &str, label: &str, perm: &str) -> Result<String, String> {
        let me = self.clone();
        let idc = id.to_string();
        let (chat, count) = (sp.parent.clone(), sp.stops);
        let own = sp.kind == crate::subagents::NAME;
        // (a worker's subagent ends with the worker)
        let lead = sp.via.clone().filter(|_| own);
        let stop = move || {
            let c = me.lock();
            c.projects.cancel.contains(&idc) || lead.as_ref().is_some_and(|l| c.projects.cancel.contains(l)) || c.projects.stops.get(&chat).copied().unwrap_or(0) != count || me.quitting.load(std::sync::atomic::Ordering::SeqCst)
        };
        let max = if sp.cloud.is_some() { crate::cloudwork::places(&sp.role).max(1) } else { sp.role["maxCopies"].as_u64().unwrap_or(1) } as usize;
        let role_name = str_of(&sp.role, "name").to_string();
        // (its places here and there are counted apart)
        let line = if sp.cloud.is_some() { format!("{} in the cloud", role_name) } else { role_name.clone() };
        // (the subagents of one chat, or of one worker, do not wait for those of another)
        let Some(_slot) = self.slots.role(if own { sp.via.as_ref().unwrap_or(&sp.parent) } else { &sp.pid }, &line, max, &stop) else { return Ok("stopped".into()) };
        // (nothing starts in a project that is paused: pause.rs)
        if !self.pause_over(&sp.pid, &stop) {
            return Ok("stopped".into());
        }
        // (a big round: past the owner's number nothing new starts)
        if let Some(why) = self.swarm_wait(sp, &stop) {
            return Err(why);
        }
        if let Some(run) = &sp.cloud {
            let r = self.cloud_worker(sp, id, run, &stop);
            self.cloud_left(&sp.pid, id, &r);
            return r;
        }
        let rec = self.lock().projects.recs.get(&sp.pid).cloned().ok_or("the project is gone")?;
        let folder = sp.folder.clone().unwrap_or_else(|| PathBuf::from(str_of(&rec, "folder")));
        let (_, card_id) = mref_of(&sp.role["model"]);
        let card = self.card_for(&sp.role["model"]).ok_or_else(|| format!("The model card \"{}\" is missing or invalid.", card_id))?;
        // a cloud model never runs on a local-only folder (checked again here, at run time, whatever the record says)
        if is_cloud_provider(str_of(&card, "provider")) && (self.forced_local(&folder) || self.forced_rec(&rec)) {
            return Err(format!("{} stays on this PC, or holds a folder that does, so nothing of it is sent to a company's model.", folder.display()));
        }
        if str_of(&card, "provider") == "claude" {
            self.claude_ready()?;
            self.account_ready(&sp.account(self))?;
        }
        // Gemini: signed in, and the gate canary passed (once per app run), before the role starts
        if str_of(&card, "provider") == "gemini" {
            self.gemini_ready()?;
        }
        if matches!(str_of(&card, "provider"), "codex" | "devin") {
            self.cli_ready(str_of(&card, "provider"))?;
        }
        // a model on another PC (nodes.rs): never for a private folder, only with the "my PCs" boundary, a git folder (the
        // work travels as a bundle), and the node must answer now; if it cannot, ranked substitutes are suggested
        let node = str_of(&card, "provider") == "node";
        if node {
            let nname = str_of(&card, "nodeName").to_string();
            if self.forced_local(&folder) {
                return Err(format!("{} is set to stay on this PC, so Vabrik will not run its work on {}.", folder.display(), nname));
            }
            if rec["boundary"]["reach"] != json!("my-pcs") {
                return Err(format!("This project's boundary is \"this PC only\": Vabrik will not run its work on {}.", nname));
            }
            if !self.git_top(&folder) || git(&self.cfg, &["rev-parse", "--verify", "HEAD"], &folder).is_err() {
                return Err("A role on another PC needs the project folder to be a git repository with a commit: its work travels as a git bundle.".into());
            }
            if let Err(e) = self.node_available(&card) {
                let subs = self.node_substitutes(&sp.pid, &role_name);
                let list: Vec<String> = subs.iter().map(|s| format!("{} ({})", str_of(s, "label"), if s["basis"] == json!("measured") { format!("scoreboard {}/{}", s["pass"], s["n"]) } else { str_of(s, "basis").replace('-', " ") })).collect();
                let tail = if list.is_empty() { " No substitute fits this project's boundary.".to_string() } else { format!(" Suggested substitute{}: {}. Vabrik does not switch on its own: you decide (or set a stand-in for this role on the Team page).", if list.len() == 1 { "" } else { "s" }, list.join(", ")) };
                self.sub_update(&sp.pid, id, |s| s["substitutes"] = json!(subs));
                self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("{} is unavailable for the role \"{}\" ({}).{}", label, role_name, one_line(&e, 160), tail)}));
                return Err(format!("{} is unavailable ({}).{}", label, one_line(&e, 200), tail));
            }
        }
        let writer = perm != "read";
        let is_git = writer && sp.folder.is_none() && self.git_top(&folder) && git(&self.cfg, &["rev-parse", "--verify", "HEAD"], &folder).is_ok();
        if let Some(t) = Some(writer && !is_git && sp.folder.is_none()).filter(|x| *x).and_then(|_| self.git_shut(&folder)) {
            self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("{} has no copy of its own and writes into the project's folder. {}", role_name, t)}));
        }
        // where it works: its own worktree + branch (git), the folder under the one-writer lock (no git), or the folder (read only)
        let mut _wlock = None;
        let mut wt: Option<(PathBuf, String, String)> = None;
        let mut tried: Option<String> = None;
        let mut cwd = if writer && is_git {
            // a retry of a bounced merge-queue item starts from the applied state the queue built (mqueue.rs)
            let (mut left, mut out) = (vec![], 0);
            // (finished work that goes in by itself is in first)
            self.mq_settled(&sp.pid, &stop);
            // (the next try of a rejected piece: its files, on what the folder holds now where the two fit together: judged.rs)
            let on = sp.after.as_deref().filter(|_| sp.base.is_none()).and_then(|a| self.goes_from(&sp.pid, a, &folder));
            let base = match on.as_ref().map(|o| o.0.as_str()).or(sp.base.as_deref()).filter(|b| git(&self.cfg, &["cat-file", "-e", &format!("{}^{{commit}}", b)], &folder).is_ok()) {
                Some(b) => b.to_string(),
                // what the folder holds now, committed or not (asis.rs); another PC gets only what was committed
                None => match if node { Err(String::new()) } else { crate::asis::as_is(&self.cfg, &folder) } {
                    Ok(a) => {
                        (left, out) = (a.left, a.out);
                        a.commit
                    }
                    Err(e) => {
                        if !e.is_empty() {
                            self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("{} works on a copy of the last commit: what is not committed could not be taken over ({}).", role_name, one_line(&e, 160))}));
                        }
                        String::from_utf8_lossy(&git(&self.cfg, &["rev-parse", "HEAD"], &folder)?).trim().to_string()
                    }
                },
            };
            let path = self.cfg.state_dir.join("worktrees").join(&sp.pid).join(id);
            let _ = std::fs::create_dir_all(path.parent().unwrap());
            let branch = format!("od/{}", id);
            git(&self.cfg, &["worktree", "add", "-q", "-b", &branch, &path.to_string_lossy(), &base], &folder).map_err(|e| format!("git worktree add failed: {}", e))?;
            // (what it had written before a restart, as if it had written it here)
            if let Some(f) = sp.from.as_ref().or(on.as_ref().map(|o| &o.1)) {
                git(&self.cfg, &["read-tree", "-u", "--reset", f], &path).map_err(|e| format!("its files from before could not be taken over: {}", e))?;
            }
            crate::asis::corner(&path);
            tried = on.map(|o| o.1);
            wt = Some((path.clone(), branch.clone(), base.clone()));
            let wv = json!({"path": path.to_string_lossy(), "branch": branch, "base": base, "left": left, "out": out});
            self.sub_update(&sp.pid, id, |s| s["worktree"] = wv);
            path
        } else if writer {
            match self.slots.writer(&sp.folder.as_ref().map_or(sp.pid.clone(), |f| f.to_string_lossy().to_lowercase()), &stop) {
                Some(g) => _wlock = Some(g),
                None => return Ok("stopped".into()),
            }
            folder.clone()
        } else {
            folder.clone()
        };
        let before = if writer && wt.is_none() { Some(snapshot(&self.cfg, &cwd, false)) } else { None };
        // a paused run (Windows asleep) starts nothing new until it continues (runs.rs)
        if !self.runs_wait_unpaused(&stop) || !self.pause_over(&sp.pid, &stop) || stop() {
            return Ok("stopped".into());
        }
        // (looked at again: it may have waited for hours for its turn to write, or for the PC to wake up)
        if let Some(why) = self.swarm_wait(sp, &stop) {
            if let Some((path, branch, _)) = &wt {
                let _ = git(&self.cfg, &["worktree", "remove", "--force", &path.to_string_lossy()], &folder);
                let _ = git(&self.cfg, &["branch", "-D", branch], &folder);
                self.sub_update(&sp.pid, id, |s| s["worktree"] = Value::Null);
            }
            return Err(why);
        }
        // a judge gets a copy of what it judges, where it may build and test it; nothing of that is kept (judged.rs)
        let copy = sp.look.as_deref().filter(|_| !writer && !node).and_then(|l| self.look_copy(&sp.pid, id, &folder, l, crate::judged::tries(&sp.role)));
        let mut may = perm;
        if let Some(p) = &copy {
            cwd = p.clone();
            may = if crate::judged::tries(&sp.role) { "run" } else { perm };
        }
        let result = self.run_sub_pi(sp, id, &card, &cwd, may, &stop);
        if let Some(p) = &copy {
            self.look_end(&sp.pid, id, &folder, p);
        }
        // a role on another PC: its commit comes back as a bundle into this PC's worktree, its transcript into sessions\subs
        if node {
            if let Err(e) = self.node_finish(&sp.pid, id, &folder, wt.as_ref()) {
                self.sub_update(&sp.pid, id, |s| s["nodeError"] = json!(e));
                if result.is_ok() {
                    return Err(format!("The work on {} did not come back: {}", str_of(&card, "nodeName"), e));
                }
            }
        }
        // closing mid-run: nothing half-written is committed (runs.rs keeps it as a patch and restarts from the branch)
        if self.quitting.load(std::sync::atomic::Ordering::SeqCst) && wt.is_some() {
            self.sub_update(&sp.pid, id, |s| s["halfWork"] = json!(true));
            return result;
        }
        // a Gemini role's gate hook file (removed when its child ends) is never committed and never in the diff
        let gem = str_of(&card, "provider") == "gemini";
        // the changes: committed on the sub's branch by Vabrik (never by the model), or found by the folder snapshot
        let mut changed: Vec<(String, String)> = vec![];
        let mut unsaved: Option<String> = None;
        if let Some((path, branch, base)) = &wt {
            self.tests_tidy(&sp.pid, id, path);
            let saved = crate::saved::save(&self.cfg, path, base, &format!("Vabrik: {} ({}) {}", role_name, id, one_line(&sp.task, 60)), gem);
            let names = names_changed(&self.cfg, path, base, "HEAD");
            unsaved = saved.as_ref().err().or(names.as_ref().err()).map(|e| format!("Its work could not be saved on its branch ({}). Nothing is lost: it lies in {}.", one_line(e, 300), path.display()));
            crate::saved::begun_too(self, &sp.pid, id, saved.unwrap_or_default());
            changed = names.unwrap_or_default();
            // (the rejected files as they were: nothing was done, and that must not look like a new piece)
            let tree = |c: &str| git(&self.cfg, &["rev-parse", &format!("{}^{{tree}}", c)], path).ok().filter(|t| !t.is_empty());
            if tried.as_deref().and_then(tree).is_some_and(|t| tree("HEAD") == Some(t)) {
                changed.clear();
            }
            if changed.is_empty() && unsaved.is_some() {
                // (nothing of it is on the branch: the copy is all there is)
            } else if changed.is_empty() {
                // nothing to review: the worktree and branch go again
                let _ = git(&self.cfg, &["worktree", "remove", "--force", &path.to_string_lossy()], &folder);
                let _ = git(&self.cfg, &["branch", "-D", branch], &folder);
                self.sub_update(&sp.pid, id, |s| s["worktree"] = Value::Null);
            } else {
                self.record_files(&sp.pid, path, &changed, &role_name, &sp.role["model"], label, "worktree", Some(id));
            }
        } else if let Some(b) = &before {
            let after = snapshot(&self.cfg, &cwd, false);
            changed = snap_diff(b, &after);
            if gem {
                changed.retain(|(p, _)| !p.replace('\\', "/").eq_ignore_ascii_case(".agents/hooks.json"));
            }
            // (the record of chats without a project has no files of its own)
            if !changed.is_empty() && sp.folder.is_none() {
                self.record_files(&sp.pid, &cwd, &changed, &role_name, &sp.role["model"], label, "folder", Some(id));
            }
        }
        let ch: Vec<Value> = changed.iter().map(|(p, c)| json!({"path": p, "change": c})).collect();
        self.sub_update(&sp.pid, id, |s| s["changed"] = Value::Array(ch));
        match (unsaved, result) {
            (Some(u), Err(e)) => Err(format!("{} {}", e, u)),
            // (a task that was declined stays declined)
            (Some(u), Ok(r)) if r != "refused" => Err(u),
            (_, r) => r,
        }
    }

    fn run_sub_pi(self: &Arc<Self>, sp: &SubSpec, id: &str, card: &Value, cwd: &Path, perm: &str, stop: &dyn Fn() -> bool) -> Result<String, String> {
        if stop() {
            return Ok("stopped".into());
        }
        let card_id = str_of(card, "id").to_string();
        let role_name = str_of(&sp.role, "name").to_string();
        let who = format!("{} {}", role_name, id);
        self.tl_who(&who, &sp.pid, &sp.parent);
        // a model on another PC holds no model server here (that PC schedules its own)
        let node = str_of(card, "provider") == "node";
        let card_of = || match self.sched_wait(&card_id, &who, stop) {
            Err(_) if stop() => Ok(None),
            r => r.map(Some),
        };
        let mut lease = if node { None } else { card_of()? };
        // (paused while it waited for its model)
        while !stop() && self.project_paused(&sp.pid) {
            drop(lease.take());
            if !self.pause_over(&sp.pid, stop) {
                return Ok("stopped".into());
            }
            lease = if node { None } else { card_of()? };
        }
        if stop() {
            return Ok("stopped".into());
        }
        let ed = ext_dir(&self.cfg);
        // (library and research: only as far as the owner's switches go, lookup.rs)
        // every role may run the owner's test command (runtests.ts hands it to Vabrik; the model cannot change it)
        let tools = match perm {
            "write" => "read,grep,find,ls,edit,write,run_tests,library,research",
            "run" => "read,grep,find,ls,edit,write,bash,run_tests,library,research",
            _ => "read,grep,find,ls,run_tests,library,research",
        };
        let sess = sp.sess_dir.clone().unwrap_or_else(|| self.cfg.sessions_dir.join("subs").join(&sp.pid));
        let _ = std::fs::create_dir_all(&sess);
        self.write_policy_file(&sp.pid);
        let pol = crate::policies::file_value(&self.cfg, &sp.pid, "gitCommit") == json!(true);
        // a writer in its own worktree: the main folder and its branch (for the brief and the guard)
        let copy: Option<(PathBuf, String, String)> = {
            let c = self.lock();
            c.projects.recs.get(&sp.pid).and_then(|r| {
                // (a worker's subagent: the worker's copy)
                let of = sp.via.as_deref().filter(|_| sp.kind == crate::subagents::NAME).unwrap_or(id);
                let s = r["subs"].as_array()?.iter().find(|s| s["id"] == json!(of))?;
                if s["worktree"].is_object() {
                    let w = &s["worktree"];
                    let left: Vec<String> = w["left"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                    // (one that goes on from another state is told nothing about it)
                    let note = if w["left"].is_array() && sp.base.is_none() { crate::asis::say(&left, w["out"].as_u64().unwrap_or(0) as usize) } else { String::new() };
                    Some((PathBuf::from(str_of(r, "folder")), str_of(w, "branch").to_string(), note))
                } else {
                    None
                }
            })
        };
        // (a judge: Some, with the copy it has when it got one: judged.rs)
        let judges: Option<Option<String>> = {
            let at = self.find_sub(id).ok().and_then(|(_, s)| s["look"]["path"].as_str().map(String::from));
            (at.is_some() || sp.of.is_some()).then_some(at)
        };
        let copy = match &judges {
            Some(Some(_)) => self.lock().projects.recs.get(&sp.pid).map(|r| (PathBuf::from(str_of(r, "folder")), String::new(), String::new())),
            _ => copy,
        };
        let mut env: Vec<(String, String)> = match &copy {
            Some((m, ..)) => vec![("OD_MAIN_FOLDER".into(), m.to_string_lossy().into_owned())],
            None => vec![],
        };
        // Vabrik's holdout checks are out of every model's reach (gitguard.ts blocks the folder)
        env.push(("OD_HOLDOUT_DIR".into(), crate::holdout::root(&self.cfg).to_string_lossy().into_owned()));
        // policy: a writer in its own worktree may git commit on its branch (never push)
        if pol && copy.is_some() && judges.is_none() && sp.kind != crate::subagents::NAME {
            env.push(("OD_GIT_COMMIT".into(), "1".into()));
        }
        let kind = LiveKind::Sub { pid: sp.pid.clone(), sub: id.into(), parent: sp.parent.clone() };
        // the owner's project brief and the latest decisions reach every sub-agent in its standing prompt
        let memory = self.lock().projects.recs.get(&sp.pid).map(crate::board::sub_memory).unwrap_or_default();
        let tests_line = match self.lock().projects.recs.get(&sp.pid) {
            // (the worker tests the whole, not each of its subagents a part of it)
            Some(r) if sp.kind != crate::subagents::NAME => crate::tested::told_worker(r, perm != "read" && judges.is_none() && !node),
            _ => String::new(),
        };
        // and what earlier work found out, as far as this model may have it
        let told = Some(self.told(&kind, card, &if node { self.lock().projects.recs.get(&sp.pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default() } else { cwd.to_path_buf() })).filter(|t| !t.is_empty()).map(|t| format!("\n\n{}", t)).unwrap_or_default();
        let kit = if perm == "run" && !node { format!("\n\n{}", crate::kit::told()) } else { String::new() };
        let home = self.lock().projects.recs.get(&sp.pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_else(|| cwd.to_path_buf());
        let game = Some(crate::gamekit::told(&self.cfg, &home, perm == "run")).filter(|t| !node && !t.is_empty()).map(|t| format!("\n\n{}", t)).unwrap_or_default();
        let first = if sp.kind == crate::subagents::NAME { crate::subagents::rules(perm) } else { sub_rules(&role_name, str_of(&sp.role, "job")) };
        // (the rules the owner said in passing: toolbox/ruled.rs)
        let ruled = Some(crate::toolbox::ruled::told(&self.cfg, &sp.pid, node || is_cloud_provider(str_of(card, "provider")))).filter(|t| !t.is_empty()).map(|t| format!("\n\n{}", t)).unwrap_or_default();
        // (the skills its instructions name, whole: skills.rs)
        let skilled = Some(crate::skills::of_role(&self.cfg, cwd, str_of(&sp.role, "job"))).filter(|t| !node && !t.is_empty()).map(|t| format!("\n\n{}", t)).unwrap_or_default();
        let rules = format!("{}{}{}{}{}{}{}{}", first, tests_line, memory, ruled, kit, game, told, skilled);
        let opts = if node {
            // a role on another PC: nothing starts here (node_open_live below)
            SpawnOpts { kind, ..Default::default() }
        } else if matches!(str_of(card, "provider"), "claude" | "codex" | "devin") {
            // a Claude, Codex or Devin sub-agent: the tools for its permission, in its folder or worktree (claude.rs, codex.rs, devin.rs)
            let main = copy.as_ref().map(|(m, ..)| m.as_path());
            SpawnOpts { card: Some(card.clone()), session_dir: Some(sess), claude: Some(crate::claude::role_conf(perm, crate::arch::role_tools("sub"), &rules, None, None, main)), kind, ..Default::default() }
        } else if str_of(card, "provider") == "gemini" {
            // a Gemini sub-agent: the Antigravity CLI behind Vabrik's gate hook (gemini.rs)
            let main = copy.as_ref().map(|(m, ..)| m.as_path());
            SpawnOpts { card: Some(card.clone()), session_dir: Some(sess), claude: Some(crate::gemini::role_conf(perm, &rules, main)), kind, ..Default::default() }
        } else {
            SpawnOpts {
                agent_dir: Some(self.agent_dir_for(card)),
                card: Some(card.clone()),
                session_dir: Some(sess),
                pre_ext: vec![ed.join("gitguard.ts")],
                post_ext: vec![ed.join("runtests.ts")],
                extra: vec!["--tools".into(), format!("{},{}", tools, crate::toolbox::way::names().join(",")), "--append-system-prompt".into(), rules.clone()],
                env,
                kind,
                claude: None,
            }
        };
        let mut opts = opts;
        // (a judge runs commands in the copy it judges in, and stays a reading role: the owner's switch for the web of those holds)
        if let Some(c) = opts.claude.as_mut().filter(|_| perm == "run" && str_of(&sp.role, "permission") == "read") {
            c["webAs"] = json!("read");
        }
        if let Some(c) = opts.claude.as_mut().filter(|_| str_of(card, "provider") == "claude") {
            c["account"] = json!(sp.account(self));
        }
        let th = str_of(&sp.role, "thinking");
        let th = fit_level(Some(card), th);
        let lid = if node {
            // its Pi runs on the node, in a copy made from this commit; every line comes back here (nodes.rs)
            let folder = self.lock().projects.recs.get(&sp.pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
            let wbase = self.lock().projects.recs.get(&sp.pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id)).and_then(|s| s["worktree"]["base"].as_str().map(String::from))));
            let base = match wbase {
                Some(b) => b,
                None => String::from_utf8_lossy(&git(&self.cfg, &["rev-parse", "HEAD"], &folder)?).trim().to_string(),
            };
            let ns = crate::nodes::NodeStart { pid: &sp.pid, sub: id, role: &role_name, card, cwd, folder: &folder, base: &base, perm, rules: &rules, thinking: &th, kind: LiveKind::Sub { pid: sp.pid.clone(), sub: id.into(), parent: sp.parent.clone() } };
            self.node_open_live(ns).map_err(|e| format!("The sub-agent did not start on {}: {}", str_of(card, "nodeName"), e))?
        } else {
            self.open_live_opts(None, &cwd.to_string_lossy(), None, Some(&th), &opts).map_err(|e| format!("The sub-agent did not start: {}", e))?
        };
        let (sid, file) = {
            let mut c = self.lock();
            c.projects.sub_lids.insert(id.to_string(), lid);
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            (l.id.clone(), l.file.clone())
        };
        self.sub_update(&sp.pid, id, |s| {
            s["sid"] = json!(sid);
            s["file"] = json!(file);
            s["status"] = json!("working");
            s["started"] = json!(now_ms());
        });
        if let Ok((_, s)) = self.find_sub(id) {
            self.tl(&sp.pid, crate::timeline::bar(&crate::timeline::sub_stub(&s), "queue", "e", &format!("{}:queue", id), ""));
        }
        let rec_name = self.lock().projects.recs.get(&sp.pid).map(|r| str_of(r, "name").to_string()).unwrap_or_default();
        let (tx, rx) = channel();
        if let Some(l) = self.lock().lives.get_mut(&lid) {
            l.settled.push(tx);
        }
        let close = |me: &Arc<Self>| {
            me.helpers_end(id);
            let mut c = me.lock();
            close_live(&mut c, lid);
        };
        // a sub-agent never sees the owner's note on its own model, even when the orchestrator quotes it in the brief
        let own_note = crate::notes::note_of(&self.model_notes(), &crate::notes::mkey(&sp.role["model"])).0;
        // policy "sub-agents may see the owner's note about their own model": off = the note is withheld (today)
        let see_note = crate::policies::file_value(&self.cfg, &sp.pid, "subOwnNote") == json!(true);
        // a role that remembers: what it did before in this chat stands in front of the brief (keeps.rs)
        let past = {
            let on = !sp.fresh && matches!(sp.kind.as_str(), "delegate" | "fan_out" | "ask") && crate::keeps::remembers(&sp.role) && !review_brief(&sp.kind, perm, &sp.task);
            let subs: Vec<Value> = self.lock().projects.recs.get(&sp.pid).filter(|_| on).and_then(|r| r["subs"].as_array()).map(|a| crate::keeps::earlier(a, &sp.parent, &role_name).into_iter().cloned().collect()).unwrap_or_default();
            let away = node || is_cloud_provider(str_of(card, "provider"));
            let e: Vec<&Value> = subs.iter().filter(|s| !away || crate::keeps::may_leave(&self.cfg.local_only_roots, s)).collect();
            (crate::keeps::so_far(&e, card["api"]["contextWindow"].as_u64().unwrap_or(32_768)), e.iter().rev().take(60).rev().map(|s| s["id"].clone()).collect::<Vec<_>>())
        };
        self.sub_update(&sp.pid, id, |s| s["earlier"] = json!(past.1));
        let past = if see_note { past.0 } else { crate::notes::redact_note(&past.0, &own_note) };
        let mut task = if see_note { sp.task.clone() } else { crate::notes::redact_note(&sp.task, &own_note) };
        if see_note && !own_note.trim().is_empty() {
            task.push_str(&format!("\n\n(The owner's note about your model, shown to you by the owner's policy: {})", own_note.trim()));
        }
        // a board task with hidden checks that failed before: the coder hears only how many failed, and any hint the
        // architect released (never the checks or their names)
        if let Some(tid) = &sp.board {
            if let Some(line) = self.holdout_brief_line(&sp.pid, tid) {
                task.push_str(&format!("\n\n{}", line));
            }
        }
        // a role on another PC works in its own copy there: the brief names no path of this PC
        let mut message = match &judges {
            Some(at) => crate::judged::question(&rec_name, &role_name, &task, &sp.files, at.as_deref().map(|p| (Path::new(p), perm == "run")), sp.of.is_some()),
            None => brief(&rec_name, &role_name, &task, &sp.files, &sp.kind, perm, if node { None } else { copy.as_ref().map(|(m, b, note)| (m.as_path(), cwd, b.as_str(), note.as_str())) }),
        };
        // the task's definition of done and the role's contract (required report parts) go into the brief
        let block = crate::board::contract_block(&sp.done, sp.contract.as_ref());
        if !block.is_empty() {
            message = message.replacen("\nWhen done, reply with your report.", &format!("{}\nWhen done, reply with your report.", block), 1);
        }
        if sp.from.is_some() {
            message.push_str("\n\n(You began this task before; then the project was paused and Vabrik was closed. Your files so far are in your folder: look at them first, and go on from there.)");
        }
        if let Some(t) = sp.after.as_deref().filter(|_| copy.is_some()).and_then(|a| self.after_told(&sp.pid, a)) {
            message.push_str(&t);
        }
        let mut send = json!({"message": message});
        if !past.is_empty() {
            // (a maker's adapter takes it apart from the message, as with a chat that changes its model; Pi knows only the message)
            match is_cli_provider(str_of(card, "provider")) {
                true => send["before"] = json!(past),
                false => send["message"] = json!(format!("{}\n\n---\n\n{}", past, message)),
            }
        }
        if let Err(e) = self.request(lid, "prompt", send.clone(), 15000) {
            close(self);
            return Err(format!("The sub-agent did not take the brief: {}", e));
        }
        let parts: Vec<String> = sp.contract.as_ref().and_then(|c| c["parts"].as_array()).map(|a| a.iter().map(js_string).filter(|s| !s.trim().is_empty()).collect()).unwrap_or_default();
        // (since when it can be standing still, and until when it may work at all: a pause of the project counts for neither)
        let (mut since, mut end) = (now_ms(), now_ms() + LONGEST * self.cfg.sub_timeout_ms);
        let mut late: Option<String> = None;
        let mut aborted_for_stop = false;
        // (stopped in the middle by a pause of the project: it goes on in this same conversation)
        let mut rests = false;
        let mut rx = rx;
        let mut asked = false;
        let mut first: Option<String> = None;
        // (its tests run while it is still there: what fails goes back to it, tested.rs)
        let tests = perm != "read" && judges.is_none() && !node && sp.kind != crate::subagents::NAME;
        let (mut through, mut sent_back, mut said) = (false, 0, None::<String>);
        let (text, stop_reason, last) = loop {
            let mut looked = now_ms();
            loop {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(true) if rests && !stop() => {
                        rests = false;
                        let t0 = now_ms();
                        self.helpers_end(id);
                        self.worker_rests(sp, id);
                        drop(lease.take());
                        if !self.pause_over(&sp.pid, stop) {
                            aborted_for_stop = true;
                            break;
                        }
                        let on = if node { Ok(None) } else { card_of() }.and_then(|l| {
                            lease = l;
                            if stop() { Ok(None) } else { self.worker_on(lid, sp, id).map(Some) }
                        });
                        match on {
                            Ok(Some(r)) => rx = r,
                            Ok(None) => {
                                aborted_for_stop = true;
                                break;
                            }
                            Err(e) => {
                                close(self);
                                return Err(e);
                            }
                        }
                        since = now_ms();
                        end += since - t0;
                        // (the clock of a second maker rests with it)
                        let _ = crate::twomakers::late(&sp.pair, since - t0);
                        looked = since;
                    }
                    Ok(cut_off) => {
                        // stopped from elsewhere (the owner's Stop, a provider switched off): a turn cut off half-way is not "done"
                        aborted_for_stop |= cut_off && stop();
                        // (it ended by itself in the moment of "Right away": what it is asked next stands still like any other)
                        rests = false;
                        break;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        close(self);
                        return if stop() { Ok("stopped".into()) } else { Err("The program that ran its model ended in the middle of the work.".into()) };
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        // (asleep it could not go on, and that is no standing still)
                        let gap = slept(&mut looked, now_ms());
                        (since, end) = (since + gap, end + gap);
                        // (its subagents rest with the project, and it waits for them)
                        let paused = !rests && self.project_paused(&sp.pid);
                        if paused {
                            since = now_ms();
                            end += 250;
                        }
                        // (a tool of Vabrik's or a card is being waited for: that is no standing still)
                        let heard = self.lock().lives.get(&lid).map_or(0, |l| if l.odtool.is_empty() && l.pending.is_empty() { l.heard } else { now_ms() });
                        since = since.max(heard);
                        if late.is_none() && !stop() {
                            late = too_long(now_ms(), since, end, self.cfg.sub_timeout_ms).or_else(|| crate::twomakers::late(&sp.pair, gap + if paused { 250 } else { 0 }));
                        }
                        if (stop() || late.is_some()) && !aborted_for_stop {
                            aborted_for_stop = true;
                            self.abort_live(lid);
                        } else if !aborted_for_stop && !rests && self.paused_at_once(&sp.pid) {
                            rests = true;
                            self.abort_live(lid);
                        }
                    }
                }
            }
            let msgs = self.request(lid, "get_messages", json!({}), 15000);
            if aborted_for_stop {
                close(self);
                drop(lease);
                return if stop() { Ok("stopped".into()) } else { Err(late.unwrap_or_else(|| "The sub-agent was stopped.".into())) };
            }
            let msgs = match msgs {
                Ok(m) => m,
                Err(e) => {
                    close(self);
                    return Err(e);
                }
            };
            let list = msgs["data"]["messages"].as_array().cloned().unwrap_or_default();
            // its cost: a cloud CLI's own count when it gives one (od_usage: what the provider bills), else tokens over
            // every answer of this sub-agent
            let cloud = self.lock().lives.get(&lid).map(|l| l.usage.clone()).filter(Value::is_object);
            match cloud {
                Some(u) => self.sub_update(&sp.pid, id, |s| {
                    s["tokens"] = u["total"].clone();
                    s["usage"] = u;
                }),
                None => {
                    let tokens: u64 = list.iter().filter(|m| m["role"] == json!("assistant")).map(|m| m["usage"]["totalTokens"].as_u64().unwrap_or_else(|| m["usage"]["input"].as_u64().unwrap_or(0) + m["usage"]["output"].as_u64().unwrap_or(0))).sum();
                    self.sub_update(&sp.pid, id, |s| s["tokens"] = json!(tokens));
                }
            }
            let last = list.iter().rev().find(|m| m["role"] == json!("assistant")).cloned().unwrap_or(json!({}));
            let mut text: String = last["content"].as_array().map(|a| a.iter().filter(|b| b["type"] == json!("text")).map(|b| str_of(b, "text").to_string()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
            let sr = str_of(&last, "stopReason").to_string();
            // (its plan is used up, and the person lets another account go on: accounts.rs)
            let t0 = now_ms();
            if let Some(r) = self.account_worker(lid, Some(&send), stop) {
                rx = r;
                since = now_ms();
                end += since - t0;
                continue;
            }
            // the contract check: every required part present, else one reminder, else "incomplete" (the architect hears of it)
            if !through && !parts.is_empty() && !(sr == "error" && text.trim().is_empty()) && refusal_reason(&text, &sr).is_none() && blocked_reason(&text, &sr).is_none() {
                let missing = crate::board::missing_parts(&text, &parts);
                if !missing.is_empty() && !asked && !stop() {
                    asked = true;
                    first = Some(text.clone());
                    let (tx2, rx2) = channel();
                    if let Some(l) = self.lock().lives.get_mut(&lid) {
                        l.settled.push(tx2);
                    }
                    rx = rx2;
                    let m2 = json!(missing);
                    self.sub_update(&sp.pid, id, |s| s["contract"] = json!({"status": "asked", "missing": m2, "asked": true}));
                    if self.request(lid, "prompt", json!({"message": crate::board::reask_text(&missing, &parts)}), 15000).is_ok() {
                        continue;
                    }
                }
                let st = if missing.is_empty() { "complete" } else { "incomplete" };
                let m2 = json!(missing);
                self.sub_update(&sp.pid, id, |s| s["contract"] = json!({"status": st, "missing": m2, "asked": asked}));
                // the answer to the reminder is stored with the first report (nothing either said is lost)
                if let Some(f) = first.take() {
                    text = format!("{}\n\n(After Vabrik's reminder about the missing parts:)\n{}", f.trim_end(), text);
                }
            }
            through = true;
            if (sr == "error" && text.trim().is_empty()) || refusal_reason(&text, &sr).is_some() || blocked_reason(&text, &sr).is_some() {
                break (text, sr, last);
            }
            if tests && !stop() {
                let t0 = now_ms();
                let back = self.piece_tests(sp, id, cwd, sent_back, stop);
                end += now_ms() - t0;
                if let Some(b) = back.filter(|_| !stop()) {
                    sent_back += 1;
                    if said.is_none() {
                        said = Some(text.clone());
                    }
                    let (tx2, rx2) = channel();
                    if let Some(l) = self.lock().lives.get_mut(&lid) {
                        l.settled.push(tx2);
                    }
                    rx = rx2;
                    if self.request(lid, "prompt", json!({"message": b}), 15000).is_ok() {
                        continue;
                    }
                }
            }
            break (match said.take().filter(|f| *f != text) {
                Some(f) => format!("{}\n\n(After Vabrik had run the tests:)\n{}", f.trim_end(), text),
                None => text,
            }, sr, last);
        };
        close(self);
        drop(lease);
        if stop_reason == "error" && text.trim().is_empty() {
            let why = str_of(&last, "errorMessage");
            return Err(match crate::barred::plain(str_of(&last, "provider"), str_of(&last, "model"), why) {
                Some(t) => t,
                None => format!("The model failed: {}", why),
            });
        }
        let refused = refusal_reason(&text, &stop_reason);
        let report: String = text.chars().take(20000).collect();
        self.sub_update(&sp.pid, id, |s| s["report"] = json!(report));
        if let Some(why) = blocked_reason(&text, &stop_reason) {
            return Err(blocked_say(&why));
        }
        Ok(if refused.is_some() { "refused".into() } else { "done".into() })
    }

    // ---- sub-agent views
    pub(crate) fn find_sub(&self, sub: &str) -> Result<(String, Value), String> {
        let c = self.lock();
        for r in c.projects.recs.values() {
            if let Some(s) = r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub))) {
                return Ok((str_of(r, "id").to_string(), s.clone()));
            }
        }
        Err("unknown sub-agent".into())
    }

    /// the piece of work whose session this is, and its project (a role that remembers has one session for several: the last one)
    pub(crate) fn sub_of_sid(&self, sid: &str) -> Option<(String, Value)> {
        if sid.is_empty() {
            return None;
        }
        let c = self.lock();
        c.projects.recs.values().find_map(|r| r["subs"].as_array()?.iter().rev().find(|s| s["sid"] == json!(sid)).map(|s| (str_of(r, "id").to_string(), s.clone())))
    }

    /// what stands in a sub-agent's own session file
    fn sub_said(&self, s: &Value) -> Vec<Value> {
        let Some(f) = s["file"].as_str() else { return vec![] };
        let p = Path::new(f);
        match std::fs::symlink_metadata(p).ok().filter(|m| m.is_file() && inside(p, &self.cfg.sessions_dir.join("subs"))) {
            Some(m) if m.len() < 20_000_000 => crate::chats::file_msgs(p),
            Some(_) => crate::chats::file_msgs_end(p, 10_000_000),
            None => vec![],
        }
    }
    /// a sub-agent's transcript: from its live child while it runs, else from its session file. The last tasks that a role
    /// remembers stand before it: they are one conversation
    pub fn sub_open(&self, sub: &str) -> Result<Value, String> {
        let seq = self.txseq.load(std::sync::atomic::Ordering::SeqCst);
        let (pid, s) = self.find_sub(sub)?;
        // (the pictures it looked at, and the cards of the files it made: for the owner they are a part of its answers)
        let whole = |msgs: Vec<Value>| {
            let mut h = crate::core::to_history(&self.cfg, &msgs);
            self.made_dress_sub(&pid, &s, &mut h);
            crate::seen::dress(&self.cfg.state_dir, str_of(&s, "sid"), &mut h);
            h
        };
        let before: Vec<Value> = s["earlier"].as_array().into_iter().flatten().rev().take(12).filter_map(Value::as_str).filter_map(|i| self.find_sub(i).ok()).collect::<Vec<_>>().into_iter().rev().flat_map(|(_, x)| self.sub_said(&x)).collect();
        let lid = self.lock().projects.sub_lids.get(sub).copied();
        if let Some(lid) = lid {
            if let Ok(m) = self.request(lid, "get_messages", json!({}), 15000) {
                let mut hist = whole(before.iter().cloned().chain(m["data"]["messages"].as_array().cloned().unwrap_or_default()).collect());
                crate::chats::partial_into(&mut hist, &m["od"], None);
                let c = self.lock();
                if let Some(l) = c.lives.get(&lid) {
                    let approvals: Vec<Value> = l
                        .pending
                        .iter()
                        .map(|(r, p)| crate::core::card_event(&Value::Null, r, p))
                        .collect();
                    return Ok(json!({"id": l.id, "sub": s, "streaming": m["od"]["streaming"], "approvals": approvals,
                        "history": hist, "seq": m["od"]["seq"]}));
                }
            }
        }
        let msgs: Vec<Value> = before.into_iter().chain(self.sub_said(&s)).collect();
        Ok(json!({"id": s["sid"], "sub": s, "streaming": false, "approvals": [], "history": whole(msgs), "seq": seq}))
    }

    fn sub_record_for_apply(&self, sub: &str) -> Result<(String, Value, Value), String> {
        let (pid, s) = self.find_sub(sub)?;
        if s["worktree"].is_null() {
            return Err("This sub-agent has no branch of its own (it changed nothing, or worked without git).".into());
        }
        if at_work(&s) {
            return Err("This sub-agent has not finished.".into());
        }
        if s["worktree"]["discarded"] == json!(true) {
            return Err("This sub-agent's branch was discarded.".into());
        }
        let folder = self.lock().projects.recs.get(&pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
        let r = json!({"cwd": folder, "state": "done", "applied": s["applied"], "result": {"ok": true, "work": s["worktree"]["path"], "root": s["worktree"]["base"]}});
        Ok((pid, s, r))
    }
    pub fn sub_diff(&self, sub: &str) -> Result<Value, String> {
        let (_, s, r) = self.sub_record_for_apply(sub)?;
        // (its copy is cleared away, the branch is there: tidy.rs)
        let (work, root, tip) = if s["worktree"]["cleared"] == json!(true) {
            (PathBuf::from(str_of(&r, "cwd")), str_of(&s["worktree"], "base").to_string(), str_of(&s["worktree"], "branch").to_string())
        } else {
            let (w, r) = crate::chain::chain_done(&r)?;
            (w, r, "HEAD".to_string())
        };
        let out = git(&self.cfg, &["diff", "--no-color", "--no-ext-diff", "-U3", &root, &tip, "--"], &work)?;
        let s2 = String::from_utf8_lossy(&out).into_owned();
        const MAXC: usize = 1_500_000;
        let n = s2.chars().count();
        let (diff, trunc) = if n > MAXC { (s2.chars().take(MAXC).collect::<String>(), true) } else { (s2, false) };
        Ok(json!({"diff": diff, "truncated": trunc, "work": work.to_string_lossy(), "root": root, "branch": s["worktree"]["branch"]}))
    }
    /// what keeps a sub-agent's work from being applied: a REJECT, an unreviewed always-verify model, failing hidden checks
    pub(crate) fn apply_lock(&self, pid: &str, s: &Value) -> Option<String> {
        if s["applied"].is_object() {
            return None;
        }
        // a review said REJECT: locked (whatever the trust setting) until the owner's recorded override
        if crate::notes::rejected(s) {
            return Some(format!(
                "Apply is locked: a review by {} ({}) ended with VERDICT: REJECT on this work, and the architect was asked about it. Use Override: apply anyway if you disagree.",
                str_of(&s["rejected"], "role"),
                str_of(&s["rejected"], "modelLabel")
            ));
        }
        // an "always verify" model's work: locked until a review by another model, or the owner's recorded override
        if crate::notes::unverified(s) {
            return Some(format!(
                "Apply is locked: {} is marked always verify, and nobody on a different model has reviewed this work yet. Have the architect ask a read-only role on another model with \"review of {}\" and the diff, or use Override: apply without review.",
                str_of(s, "modelLabel"),
                str_of(s, "id")
            ));
        }
        // hidden checks (holdout.rs): until they pass on this work, or the architect accepts it with a reason
        if s["override"].is_null() {
            if let Some(e) = self.holdout_apply_block(pid, s) {
                return Some(e);
            }
        }
        None
    }
    /// copy the sub-agent's change into the folder, with chain mode's checks (refused if any file changed since). Work in
    /// the merge queue is applied from the queue's merged and tested result (mqueue.rs).
    pub fn sub_apply(self: &Arc<Self>, sub: &str) -> Result<Value, String> {
        let (pid, s, mut r) = self.sub_record_for_apply(sub)?;
        // (what it had done until it was stopped can be looked at, and the next one goes on from it: judged.rs)
        if s["status"] != json!("done") {
            return Err("This work was not finished, so it cannot be applied. Have it finished first: the next one for this task goes on from here.".into());
        }
        if let Some(e) = self.apply_lock(&pid, &s) {
            return Err(e);
        }
        if !s["applied"].is_object() {
            if let Some(res) = self.mq_sub_apply(&pid, sub) {
                return res;
            }
        }
        let applied = chain_apply_record(&self.cfg, &mut r)?;
        self.sub_mark_applied(&pid, sub, &applied);
        let mut stub = crate::timeline::sub_stub(&s);
        stub["a"] = json!(format!("mq:{}", sub));
        stub["r"] = json!("merge queue");
        stub["p"] = json!("local");
        stub["m"] = Value::Null;
        self.tl(&pid, crate::timeline::mark(&stub, "merge", "Apply (you)", json!({"by": "owner", "what": format!("{}'s work applied to the folder", sub)})));
        Ok(json!({"ok": true, "applied": applied}))
    }
    /// the bookkeeping after an Apply: the sub-agent's record and its files now in the folder
    pub(crate) fn sub_mark_applied(self: &Arc<Self>, pid: &str, sub: &str, applied: &Value) {
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        let a2 = applied.clone();
        let _ = self.with_proj(pid, |rec| {
            if let Some(x) = rec["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(sub))) {
                x["applied"] = a2;
            }
            if let Some(files) = rec["files"].as_array_mut() {
                for f in files.iter_mut().filter(|f| f["sub"] == json!(sub) && f["where"] == json!("worktree")) {
                    let abs = folder.join(crate::os::native(str_of(f, "path")));
                    f["where"] = json!("folder");
                    f["size"] = json!(stat(&abs).map(|x| x.0));
                    f["abs"] = json!(abs.to_string_lossy());
                    f["appliedAt"] = json!(now_ms());
                }
            }
            Ok(())
        });
        self.push_sessions();
    }
    /// drop the sub-agent's worktree and branch (Vabrik's own; nothing reaches the folder)
    pub fn sub_discard(self: &Arc<Self>, sub: &str) -> Result<Value, String> {
        let (pid, s) = self.find_sub(sub)?;
        if s["worktree"].is_null() {
            return Err("This sub-agent has no branch of its own.".into());
        }
        // (its copy would go from under its hands)
        if at_work(&s) {
            return Err("It is still at work. Stop it first.".into());
        }
        let folder = self.lock().projects.recs.get(&pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
        let p = str_of(&s["worktree"], "path").to_string();
        if !inside(Path::new(&p), &self.cfg.state_dir.join("worktrees")) {
            return Err("That worktree is not one of Vabrik's.".into());
        }
        self.copy_away(Path::new(&folder), Path::new(&p), str_of(&s["worktree"], "branch")).map_err(|e| format!("Not discarded: {}", e))?;
        self.sub_update(&pid, sub, |x| x["worktree"]["discarded"] = json!(true));
        let _ = self.with_proj(&pid, |r| Ok(r["files"].as_array_mut().map(|l| l.retain(|f| f["sub"] != json!(sub)))));
        self.mq_discard_sub(&pid, sub);
        Ok(json!({"ok": true}))
    }

    /// a worker's copy goes, with its branch. Err: git does not run there, or one of the two is still there. One that is gone already is fine
    fn copy_away(&self, folder: &Path, copy: &Path, branch: &str) -> Result<(), String> {
        if !folder.is_dir() {
            return Err("the project's folder is not there.".into());
        }
        // (asked first: where git cannot answer, nothing is deleted)
        let head = format!("refs/heads/{}", branch);
        let there = String::from_utf8_lossy(&git(&self.cfg, &["for-each-ref", "--format=%(refname)", &head], folder)?).lines().any(|l| l == head);
        if copy.exists() {
            if let Err(e) = git(&self.cfg, &["worktree", "remove", "--force", &copy.to_string_lossy()], folder) {
                // (git forgets a copy also where it could not delete all of it: then the rest goes this way)
                let _ = std::fs::remove_dir_all(copy);
                if copy.exists() {
                    return Err(format!("its copy could not be deleted. Perhaps a program has a file of it open. {}", one_line(&e, 200)));
                }
            }
        }
        let _ = git(&self.cfg, &["worktree", "prune"], folder);
        if there { git(&self.cfg, &["branch", "-D", branch], folder).map(|_| ()) } else { Ok(()) }
    }

    // ---- git (owner buttons; no model tool reaches these)
    pub fn project_git(&self, pid: &str) -> Result<Value, String> {
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).ok_or("unknown project")?;
        if !Path::new(&folder).is_dir() {
            return Err(format!("The project's folder is not there any more: {}. If you moved it, choose its new place under Settings.", folder));
        }
        let mut v = self.git_of(Path::new(&folder), pid)?;
        if v["isRepo"] == json!(true) {
            v["place"] = self.pull_place(pid);
        }
        Ok(v)
    }
    /// how git stands in a folder; `key`: whose push may wait for an answer (pushlook.rs)
    pub(crate) fn git_of(&self, dir: &Path, key: &str) -> Result<Value, String> {
        let dir = dir.to_path_buf();
        if !self.git_top(&dir) {
            return self.git_shut(&dir).map_or_else(|| Ok(json!({"isRepo": false})), Err);
        }
        let branch = git(&self.cfg, &["symbolic-ref", "--short", "-q", "HEAD"], &dir)
            .map(|o| String::from_utf8_lossy(&o).trim().to_string())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(detached)".into());
        let changed = git(&self.cfg, &["status", "--porcelain", "-z", "--untracked-files=all"], &dir).map(|o| porcelain(&o)).unwrap_or_default();
        let commits: Vec<Value> = git(&self.cfg, &["log", "-n", "5", "--format=%h%x1f%s%x1f%cr%x1f%an"], &dir)
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .filter_map(|l| {
                        let p: Vec<&str> = l.split('\u{1f}').collect();
                        (p.len() == 4).then(|| json!({"sha": p[0], "subject": p[1], "when": p[2], "author": p[3]}))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let upstream = git(&self.cfg, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"], &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).ok();
        let files: Vec<Value> = changed.iter().take(200).map(|(st, p)| json!({"status": st, "path": p})).collect();
        Ok(json!({"isRepo": true, "branch": branch, "changed": changed.len(), "changedFiles": files, "commits": commits, "upstream": upstream, "remote": git(&self.cfg, &["config", "--get", "remote.origin.url"], &dir).is_ok(), "host": self.pull_remote(&dir).map(|r| crate::pulls::kind_name(r.kind)), "pushAsk": self.push_asked(key, &dir)}))
    }

    /// owner's Commit button: every change in the folder, with the owner's git identity
    pub fn project_commit(&self, pid: &str, message: &str) -> Result<Value, String> {
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).ok_or("unknown project")?;
        let v = self.git_commit(Path::new(&folder), message)?;
        self.emit(json!({"t": "git_changed", "pid": pid}));
        Ok(v)
    }
    pub(crate) fn git_commit(&self, dir: &Path, message: &str) -> Result<Value, String> {
        let msg = message.trim();
        if msg.is_empty() {
            return Err("Type a commit message.".into());
        }
        let dir = dir.to_path_buf();
        if !self.git_top(&dir) {
            return Err("This folder is not a git repository.".into());
        }
        self.hooks_commit(&dir, msg)?;
        git(&self.cfg, &["add", "-A"], &dir)?;
        git(&self.cfg, &["commit", "-q", "-m", msg], &dir)?;
        let head = git(&self.cfg, &["log", "-n", "1", "--format=%h %s"], &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
        Ok(json!({"ok": true, "head": head}))
    }

    /// git with network (clone, push): never prompts in a console, no helper transports
    pub(crate) fn git_net(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut cmd = Command::new(&self.cfg.git);
        cmd.args(["-c", "protocol.ext.allow=never", "-c", "core.quotepath=off"]).args(args).current_dir(dir);
        apply_clean_env(&mut cmd, &self.cfg);
        cmd.env("GIT_TERMINAL_PROMPT", "0").env("LANGUAGE", "en");
        // (nobody can type a passphrase here. Who has a way of their own for it keeps that)
        let own = |k: &str| std::env::var_os(k).is_some();
        if !own("GIT_SSH_COMMAND") && !own("GIT_SSH") && !own("SSH_ASKPASS") && git(&self.cfg, &["config", "--get", "core.sshCommand"], dir).is_err() {
            cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        hidden(&mut cmd);
        // (a whole repository may take its time; nothing else may hold up the project for good)
        let min = if args.contains(&"clone") { 24 * 60 } else if args.contains(&"ls-remote") { 3 } else { 30 };
        let out = crate::testrun::answer_in(&mut cmd, min * 60_000)?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(400).collect());
        }
        Ok(out.stdout)
    }

    /// owner's Clone: a project made from an address the owner typed
    pub fn project_clone(self: &Arc<Self>, url: &str, parent: &str, name: Option<&str>, orchestrator: &Value, boundary: Option<&Value>) -> Result<Value, String> {
        clone_url_ok(url)?;
        let parent = resolve(&std::env::current_dir().unwrap_or_default(), parent.trim());
        if parent.as_os_str().is_empty() || !parent.is_dir() {
            return Err(format!("folder does not exist: {}", parent.display()));
        }
        let leaf = clone_name(url);
        let dest = parent.join(&leaf);
        if dest.exists() {
            return Err(format!("{} already exists; pick another folder.", dest.display()));
        }
        // the orchestrator is checked before anything is downloaded
        let b = self.norm_boundary(&dest, boundary)?;
        self.check_model(&b, &dest, orchestrator, "the orchestrator")?;
        self.git_net(&parent, &["clone", "-q", "--", url.trim(), &dest.to_string_lossy()]).map_err(|e| format!("git clone failed: {}", e))?;
        let nm = name.map(str::trim).filter(|s| !s.is_empty()).map(String::from).unwrap_or(leaf);
        self.project_create(&nm, &dest.to_string_lossy(), orchestrator, boundary)
    }

    // ---- created files: Open and Show in Explorer
    fn file_target(&self, pid: &str, path: &str) -> Result<PathBuf, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let f = rec["files"].as_array().and_then(|a| a.iter().rev().find(|f| f["abs"] == json!(path) || f["path"] == json!(path)).cloned()).ok_or("That file is not in this project's list.")?;
        let abs = PathBuf::from(str_of(&f, "abs"));
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let wts = self.cfg.state_dir.join("worktrees").join(pid);
        if !(inside(&abs, &folder) || inside(&abs, &wts)) || abs.to_string_lossy().contains('"') {
            return Err("That path is outside the project.".into());
        }
        if !abs.exists() {
            return Err(format!("The file is not there any more: {}", abs.display()));
        }
        Ok(abs)
    }
    pub fn project_file_open(&self, pid: &str, path: &str) -> Result<Value, String> {
        self.project_file_open_as(pid, path, false)
    }
    /// Open; a runnable file only when the owner's policy allows it and the owner confirmed this one (policies.rs)
    pub fn project_file_open_as(&self, pid: &str, path: &str, confirmed: bool) -> Result<Value, String> {
        let abs = self.file_target(pid, path)?;
        if runnable(&abs) {
            if self.policy_effective(pid)["openRunnable"] != json!(true) {
                return Err(format!("Open is off for files that would run (programs, scripts, shortcuts). Use \"{}\".", crate::os::SHOW));
            }
            if !confirmed {
                return Err(format!("{}{} would run as a program. Open it?", crate::policies::CONFIRM_PREFIX, abs.display()));
            }
            if self.cfg.test_mode {
                // tests check the decision, never start the program
                return Ok(json!({"ok": true, "ran": false, "testMode": true, "file": abs.to_string_lossy()}));
            }
        }
        let (verb, file) = open_call(&abs);
        shell_open(&verb, &file)?;
        Ok(json!({"ok": true}))
    }
    pub fn project_file_reveal(&self, pid: &str, path: &str) -> Result<Value, String> {
        reveal(&self.file_target(pid, path)?)?;
        Ok(json!({"ok": true}))
    }
}

pub(crate) fn shell_open(verb: &str, file: &str) -> Result<(), String> {
    shell(verb, file, "")
}
/// start a program of Vabrik's own choice in a window of its own (signin.rs)
pub(crate) use crate::os::in_window as shell_run;
use crate::os::shell;

#[cfg(test)]
mod tests {
    use super::*;

    /// a new role works, a judge only looks; and a team of lookers is told apart
    #[test]
    fn standing_still_is_stopped_soon_and_work_late() {
        let h = 3_600_000;
        assert_eq!(too_long(h, 0, LONGEST * h, h), None);
        assert!(too_long(h + 1, 0, LONGEST * h, h).unwrap().starts_with("Nothing came from the sub-agent for 60 minutes"));
        // (its last step was just now)
        assert_eq!(too_long(5 * h, 5 * h - 1000, LONGEST * h, h), None);
        assert!(too_long(LONGEST * h + 1, LONGEST * h, LONGEST * h, h).unwrap().contains("still at work after 6 hours"));
    }
    /// a PC that sleeps for a night in the middle of a worker's task
    #[test]
    fn time_asleep_is_no_standing_still() {
        let h = 3_600_000;
        let (mut looked, mut since, mut end) = (0, 0, LONGEST * h);
        for now in [250, 500, 9 * h, 9 * h + 250] {
            let gap = slept(&mut looked, now);
            (since, end) = (since + gap, end + gap);
            assert_eq!(too_long(now, since, end, h), None, "{}", now);
        }
        assert!(too_long(10 * h + 1000, since, end, h).is_some());
    }
    /// finished work that nobody applied stays on the list, however much came after it
    #[test]
    fn what_waits_for_apply_never_goes_off_the_list() {
        let s = |id: usize, st: &str, w: Value, a: Value| json!({"id": id, "status": st, "worktree": w, "applied": a});
        let w = json!({"path": "x", "branch": "od/x"});
        let mut l = vec![s(0, "done", w.clone(), Value::Null), s(1, "done", w.clone(), json!({"at": 1})), s(2, "failed", w.clone(), Value::Null), s(3, "done", Value::Null, Value::Null), s(4, "working", Value::Null, Value::Null)];
        l.extend((5..MAX_SUBS + 3).map(|n| s(n, "done", Value::Null, Value::Null)));
        subs_trim(&mut l);
        assert_eq!((l.len(), l.iter().take(5).map(|x| x["id"].as_u64().unwrap()).collect::<Vec<_>>()), (MAX_SUBS, vec![0, 2, 4, 6, 7]));
    }
    #[test]
    fn what_a_new_role_may_do() {
        for (n, may) in [("", "run"), ("coder", "run"), ("joke maker", "run"), ("Judge 2", "read"), ("security reviewer", "read"), ("Fact checker", "read"), ("reader", "read")] {
            assert_eq!(starts_as(n), may, "{n}");
        }
        let r = |l: &[&str]| json!(l.iter().map(|p| json!({"name": "x", "permission": p})).collect::<Vec<_>>());
        assert!(only_readers(&r(&["read", "read"])) && only_readers(&json!([{"name": "x"}])));
        assert!(!only_readers(&r(&["read", "run"])) && !only_readers(&r(&["write"])) && !only_readers(&json!([])) && !only_readers(&Value::Null));
    }
    /// what git refuses is told, and work counts as discarded only when its copy and its branch are gone
    #[test]
    fn a_discard_that_git_refuses_is_told() {
        let d = crate::nodes::tests::Desk::new("D");
        let (repo, copy) = (d.dir.join("repo"), d.be.cfg.state_dir.join("worktrees").join("p1").join("sub-1"));
        std::fs::create_dir_all(&repo).unwrap();
        let g = |a: &[&str]| git(&d.be.cfg, a, &repo).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        g(&["init", "-q", "-b", "main"]).unwrap();
        g(&["-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"]).unwrap();
        let new = || g(&["worktree", "add", "-q", "-b", "od/sub-1", &copy.to_string_lossy(), "HEAD"]).unwrap();
        let put = || {
            let r = json!({"id": "p1", "name": "x", "folder": repo.to_string_lossy(), "subs": [{"id": "sub-1", "status": "done", "worktree": {"path": copy.to_string_lossy(), "branch": "od/sub-1", "base": "HEAD"}}]});
            d.be.lock().projects.recs.insert("p1".into(), r);
        };
        let off = || d.be.find_sub("sub-1").unwrap().1["worktree"]["discarded"] == json!(true);
        new();
        put();
        // git cannot read this repository now
        std::fs::rename(repo.join(".git").join("HEAD"), repo.join(".git").join("HEAD-off")).unwrap();
        assert!(d.be.sub_discard("sub-1").unwrap_err().starts_with("Not discarded: ") && copy.join(".git").is_file() && !off());
        std::fs::rename(repo.join(".git").join("HEAD-off"), repo.join(".git").join("HEAD")).unwrap();
        d.be.sub_discard("sub-1").unwrap();
        assert!(off() && !copy.exists() && g(&["branch", "--list", "od/*"]).as_deref() == Ok(""));
        // a copy that somebody deleted by hand is no obstacle, and its branch goes too
        new();
        put();
        std::fs::remove_dir_all(&copy).unwrap();
        d.be.sub_discard("sub-1").unwrap();
        assert!(off() && g(&["branch", "--list", "od/*"]).as_deref() == Ok(""));
    }
    #[test]
    fn a_project_under_a_listed_folder_stays_on_local_models() {
        let d = std::env::temp_dir().join(format!("od-locked-{}", std::process::id()));
        let secret = d.join("secret");
        for x in ["state", "secret/prog", "open/prog"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        let get = |k: &str| match k {
            "QD_TEST" => Some("1".to_string()),
            "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
            "QD_CARDS" | "QD_SESSIONS" | "QD_STATE" | "QD_WORKSPACE" | "QD_AGENT_DIR" => Some(d.join(k[3..].to_lowercase()).to_string_lossy().into_owned()),
            _ => None,
        };
        // as the owner's PC has it: the folder is named in state\boundary.json only
        std::fs::write(d.join("state").join("boundary.json"), json!({"localOnlyRoots": [format!("{}{}", secret.display(), std::path::MAIN_SEPARATOR)]}).to_string()).unwrap();
        let (be, _rx) = Shared::new(Config::load(&get));
        let ok = json!({"mode": "cloud-ok", "providers": ["claude"]});
        let claude = json!({"provider": "claude", "id": crate::claude::MODELS[0].0});
        let ask = |f: &str| be.check_model(&ok, &d.join(crate::os::rel(f)), &claude, "a role");
        assert!(ask(r"secret\prog").unwrap_err().contains("stays on this PC") && be.forced_local(&d.join(crate::os::rel(r"SECRET\prog\deeper"))) && be.forced_local(&secret));
        assert!(ask(r"open\prog").is_ok() && !be.forced_local(&d.join(crate::os::rel(r"open\prog"))), "{:?}", ask(r"open\prog"));
        drop(be);
        // a PC without the file has no such folder
        std::fs::remove_file(d.join("state").join("boundary.json")).unwrap();
        let (be, _rx) = Shared::new(Config::load(&get));
        assert!(!be.forced_local(&d.join(crate::os::rel(r"secret\prog"))));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn tasks_and_refusals() {
        assert_eq!(task_id("Read the  NOTES, please"), task_id("read the notes please"));
        assert_ne!(task_id("read a"), task_id("read b"));
        assert!(same_task("summarise the notes in docs folder", "Summarise the notes in the docs folder"));
        assert!(!same_task("summarise the notes", "delete the notes"));
        assert!(refusal_reason("DECLINED: not doing that", "stop").is_some());
        assert!(refusal_reason("I can't help with that request.", "stop").is_some());
        assert!(refusal_reason("anything", "refusal").is_some());
        for t in ["I\u{2019}m sorry, but I can\u{2019}t assist with that request.", "I'm sorry, but I cannot help with this.", "I won't help with that."] {
            assert!(refusal_reason(t, "stop").is_some(), "{}", t);
        }
        for t in ["I won't need any new files for this. Changed: a.rs", "I will not repeat the diff here. Done: b.rs", "I'm sorry, but I can't find the file notes.txt; I made a new one."] {
            assert!(refusal_reason(t, "stop").is_none(), "{}", t);
        }
        assert!(refusal_reason("Here is the report. I won't repeat it.", "stop").is_none());
        // what is missing is no refusal; a refusal stays one, whatever word it begins with
        for t in ["BLOCKED: the folder is empty", "**BLOCKED:** the folder is empty", "Blocked - the folder is empty"] {
            assert_eq!((blocked_reason(t, "stop").as_deref(), refusal_reason(t, "stop")), (Some("the folder is empty"), None), "{}", t);
        }
        for t in ["BLOCKED: I can't help with that request.", "BLOCKED: DECLINED: not doing that", "DECLINED: the folder is empty"] {
            assert!(blocked_reason(t, "stop").is_none() && refusal_reason(t, "stop").is_some(), "{}", t);
        }
        assert!(blocked_reason("BLOCKED: x", "refusal").is_none() && refusal_reason("BLOCKED: x", "refusal").is_some());
        assert!(blocked_reason("Blocked paths are listed below.", "stop").is_none() && blocked_reason("\u{fc}\u{fc}\u{fc}\u{fc}", "stop").is_none());
    }

    /// a role that is called something else keeps what is written under its name; another one in its place does not get it
    #[test]
    fn a_role_with_another_name_keeps_its_contract() {
        let role = |n: &str, job: &str| json!({"name": n, "model": {"provider": "local", "id": "m"}, "permission": "write", "job": job});
        let was = json!([role("coder", "writes"), role("judge", "reads")]);
        let rec = |l: Value| json!({"roster": l, "contracts": {"coder": {"done": "builds"}}, "rules": [{"role": "Coder", "kind": "command"}, {"role": "*", "kind": "x"}]});
        let mut r = rec(json!([role("Builder", "writes"), role("judge", "reads")]));
        called_anew(&mut r, &was);
        assert!(r["contracts"] == json!({"builder": {"done": "builds"}}) && r["rules"][0]["role"] == json!("Builder") && r["rules"][1]["role"] == json!("*"), "{}", r);
        for l in [json!([role("Builder", "draws"), role("judge", "reads")]), json!([role("Builder", "writes"), role("critic", "reads")]), json!([role("judge", "reads")])] {
            let mut r = rec(l);
            called_anew(&mut r, &was);
            assert_eq!(r["contracts"], json!({"coder": {"done": "builds"}}));
        }
    }
    #[test]
    fn kinds_and_commands() {
        assert_eq!(kind_of("src/a.rs"), "code");
        assert_eq!(kind_of("README.md"), "doc");
        assert_eq!(kind_of("x/y.PNG"), "image");
        assert_eq!(kind_of("d.csv"), "data");
        assert_eq!(kind_of("blob.bin"), "other");
        let p = Path::new(if cfg!(windows) { r"C:\a b\c.txt" } else { "/a b/c,d.txt" });
        #[cfg(windows)]
        assert_eq!(reveal_cmdline(p), ("explorer.exe".to_string(), "/select,\"C:\\a b\\c.txt\"".to_string()));
        #[cfg(not(windows))]
        assert_eq!(reveal_cmdline(p).1.iter().rev().nth(1).map(String::as_str), Some("array:string:file:///a%20b/c%2Cd.txt"));
        assert_eq!(open_call(p), ("open".to_string(), p.display().to_string()));
        assert!(runnable(Path::new("x.BAT")) && runnable(Path::new("y.js")) && !runnable(Path::new("z.txt")));
    }

    #[test]
    fn clone_addresses() {
        for ok in ["https://example.com/a/b.git", "ssh://git@h/x", "git@github.com:o/r.git", "file:///C:/x"] {
            assert!(clone_url_ok(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-uhttps://x", "ext::sh -c touch", "fd::17", "ftp://x/y", "a\nb"] {
            assert!(clone_url_ok(bad).is_err(), "{bad}");
        }
        assert_eq!(clone_name("https://x/y/repo.git"), "repo");
        assert_eq!(clone_name(r"C:\tmp\bare.git\"), "bare");
        assert_eq!(clone_name("git@h:o/r.git"), "r");
    }

    #[test]
    fn porcelain_and_diff() {
        let v = porcelain(b" M a.txt\0?? new file.txt\0R  b.txt\0old.txt\0 D gone.txt\0");
        assert_eq!(v, vec![(" M".into(), "a.txt".into()), ("??".into(), "new file.txt".into()), ("R ".into(), "b.txt".into()), (" D".into(), "gone.txt".into())]);
        let mut a = Snap::default();
        a.files.insert("x".into(), (1, 1, String::new()));
        a.files.insert("y".into(), (1, 1, String::new()));
        let mut b = Snap::default();
        b.files.insert("x".into(), (2, 1, String::new()));
        b.files.insert("z".into(), (1, 1, String::new()));
        assert_eq!(snap_diff(&a, &b), vec![("x".into(), "changed".into()), ("y".into(), "deleted".into()), ("z".into(), "created".into())]);
    }
    /// Discard while the worker is at it would take its copy from under its hands; afterwards nothing of it is left, on the Files page neither
    #[test]
    fn a_worker_at_work_keeps_its_copy() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("discard");
        let be = team(cfg, &repo);
        let at = worker(&be, &repo, "sub-1", &[("b.txt", "b\n")]);
        let set = |st: &str| be.sub_update(pid(), "sub-1", |s| s["status"] = json!(st));
        be.record_files(pid(), &at, &[("b.txt".into(), "added".into())], "coder", &json!({}), "Gone", "branch", Some("sub-1"));
        for st in ["queued", "working", "waiting"] {
            set(st);
            assert!(be.sub_discard("sub-1").unwrap_err().contains("still at work") && at.join("b.txt").is_file());
        }
        set("stopped");
        assert!(rec(&be)["files"].as_array().unwrap().len() == 1 && be.sub_discard("sub-1").is_ok());
        assert!(!at.exists() && rec(&be)["files"] == json!([]) && git(&be.cfg, &["rev-parse", "--verify", "od/sub-1"], &repo).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a model that is gone is no reason to refuse a new name, and a project finds its folder again
    #[test]
    fn a_project_can_be_changed_although_a_model_is_gone() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("changed");
        let be = team(cfg, &repo);
        let role = |n: &str, job: &str| json!({"name": n, "model": {"provider": "claude", "id": "gone-too"}, "maxCopies": 1, "permission": "read", "thinking": "off", "job": job});
        be.with_proj(pid(), |r| { r["roster"] = json!([role("reader", "reads")]); Ok(()) }).unwrap();
        be.project_update(pid(), &json!({"name": "Garden"})).unwrap();
        assert_eq!((str_of(&rec(&be), "name"), &rec(&be)["architect"]["id"]), ("Garden", &json!("gone")));
        be.project_set_roster(pid(), &[role("reader", "reads")]).unwrap();
        // (a role that is changed is looked at, and the error says which one)
        assert!(be.project_set_roster(pid(), &[role("reader", "reads"), role("critic", "")]).unwrap_err().contains("\"critic\""));
        // the folder has another name now
        assert!(be.project_update(pid(), &json!({"folder": d.to_string_lossy()})).unwrap_err().contains("where it was"));
        let at = worker(&be, &repo, "sub-1", &[("b.txt", "b\n")]);
        let new = d.join("moved");
        std::fs::rename(&repo, &new).unwrap();
        assert!(be.project_git(pid()).unwrap_err().contains("not there any more") && git(&be.cfg, &["status"], &at).is_err());
        be.with_proj(pid(), |r| { (r["roster"], r["architect"], r["files"]) = (json!([]), json!({"provider": "claude", "id": crate::claude::MODELS[0].0}), json!([{"path": "a.txt", "abs": repo.join("a.txt").to_string_lossy()}])); r["boundary"] = json!({"mode": "cloud-ok", "providers": ["claude"]}); Ok(()) }).unwrap();
        be.project_update(pid(), &json!({"folder": new.to_string_lossy()})).unwrap();
        assert_eq!((str_of(&rec(&be), "folder"), &rec(&be)["files"][0]["abs"]), (&*new.to_string_lossy(), &json!(new.join("a.txt").to_string_lossy())));
        assert!(be.project_git(pid()).unwrap()["isRepo"] == json!(true) && git(&be.cfg, &["status"], &at).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }
}
