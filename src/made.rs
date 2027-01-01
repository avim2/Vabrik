// Files a model made for the owner. An answer that names one ("The app file: D:\test\build\Skeleton.apk") gets a card for it, in the
// window and on the owner's phone, where it can be saved, opened and shared (phone.rs "file").
//
// Which files: only one that is really there, inside the folder this chat works in (its project's, a role's own copy), of a kind
// that is made to be opened, not a piece of source. Never one whose name says that it holds secrets, nor anything hidden or of
// Vabrik's own. A device never names a place: it asks for the number of a card that stands in a chat it may see, and what is behind
// the number is looked up here again. What is in a folder that has to stay on this PC gets no card on a device.
use crate::attach;
use crate::core::Shared;
use crate::phonefiles::Who;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// cards under one answer
const MOST: usize = 6;
/// looks at the drive for one answer
const TRIES: usize = 40;
/// answers of one chat that are looked through, the newest
const ANSWERS: usize = 60;
/// what a device gets in one piece (that is 700 KB as base64)
pub const PIECE: usize = 512 << 10;
/// a file nobody asked on for is looked up again
const IDLE: u64 = 600;

/// made to be opened
#[rustfmt::skip]
const WARE: [&str; 77] = [
    "apk", "aab", "ipa", "exe", "msi", "msix", "jar", "whl", "deb", "rpm", "appimage", "dmg", "iso", "img", "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "bz2",
    "pdf", "doc", "docx", "odt", "rtf", "epub", "ppt", "pptx", "odp", "xls", "xlsx", "ods",
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "svg", "ico", "heic", "psd",
    "mp4", "mkv", "mov", "webm", "avi", "m4v", "mp3", "wav", "ogg", "flac", "m4a", "opus", "aac", "mid", "srt", "vtt",
    "stl", "3mf", "step", "stp", "obj", "glb", "dxf", "gcode", "ttf", "otf", "woff2", "ics", "vcf", "gpx", "kml",
];
/// as often a part of a project as something for the owner: only when it is as new as the answer
const PAPER: [&str; 8] = ["html", "htm", "md", "txt", "csv", "tsv", "tex", "log"];

/// for the standing prompt of a model that makes files here
pub fn told() -> &'static str {
    "When you made a file for the owner (an app, a document, a picture, a film), make it inside your working folder and name its full path in your answer: under the answer stands a card for it then, which opens it. The owner may be reading on their phone, where the same card saves the file on the phone; so do not leave it at a command that copies it there. When they ask you to send or attach a file, naming its full path is how you send it, to their phone as well: do that, and do not say that you cannot."
}

/// the places on this PC that an answer names, in its order. Told from the text alone; nothing is looked at
fn named(text: &str, cwd: &Path) -> Vec<Vec<PathBuf>> {
    let mut out: Vec<Vec<PathBuf>> = vec![];
    let mut add = |l: Vec<PathBuf>| {
        if !l.is_empty() {
            out.push(l);
        }
    };
    for line in text.lines() {
        let b = line.as_bytes();
        // D:\...  D:/...  anywhere in the line
        let mut whole = vec![];
        let mut i = 0;
        while i + 3 < b.len() {
            if b[i].is_ascii_alphabetic() && b[i + 1] == b':' && matches!(b[i + 2], b'\\' | b'/') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
                let rest = &line[i..];
                let end = rest.char_indices().skip(3).find(|(_, c)| matches!(c, '"' | '<' | '>' | '|' | '*' | '?' | '`' | ':') || (*c as u32) < 32).map(|x| x.0).unwrap_or(rest.len());
                // (the ":" of the next place in the same line: its letter belongs to that one)
                let next = rest[end..].starts_with(":\\") || rest[end..].starts_with(":/");
                let end = if next && rest.as_bytes()[end - 1].is_ascii_alphabetic() { end - 1 } else { end };
                whole.push((i, i + end));
                add(ends(&rest[..end]).into_iter().map(PathBuf::from).collect());
                i += end.max(1);
            } else {
                i += 1;
            }
        }
        // /home/...  where a word begins
        let starts = |i: usize| b[i] == b'/' && b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 0x80 || b"._-".contains(c)) && (i == 0 || b[i - 1].is_ascii_whitespace() || b"\"'`(=*".contains(&b[i - 1]));
        let mut i = 0;
        while cfg!(unix) && i + 1 < b.len() {
            if !starts(i) {
                i += 1;
                continue;
            }
            // (two places in one line: the first one ends where the next one begins)
            let next = (i + 1..b.len()).find(|n| starts(*n)).unwrap_or(b.len());
            let rest = &line[i..next];
            let end = rest.char_indices().skip(1).find(|(_, c)| matches!(c, '"' | '<' | '>' | '|' | '*' | '?' | '`' | ':') || (*c as u32) < 32).map(|x| x.0).unwrap_or(rest.len());
            whole.push((i, i + end));
            add(ends(&rest[..end]).into_iter().map(PathBuf::from).collect());
            i += end.max(1);
        }
        // `build\app.apk`, [the app](build/app.apk)
        let mut spans: Vec<(usize, usize)> = vec![];
        let ticks: Vec<usize> = line.match_indices('`').map(|x| x.0).collect();
        spans.extend(ticks.chunks_exact(2).map(|p| (p[0] + 1, p[1])));
        for (k, _) in line.match_indices("](") {
            if let Some(n) = line[k + 2..].find(')') {
                spans.push((k + 2, k + 2 + n));
            }
        }
        spans.sort();
        for (a, z) in spans {
            let t = line[a..z].trim();
            if t.is_empty() || t.contains(':') || whole.iter().any(|w| w.0 < z && a < w.1) || t.starts_with(['/', '\\', '~', '%', '$', '#']) {
                continue;
            }
            let t = if t.contains("%20") { t.replace("%20", " ") } else { t.to_string() };
            if kind(&t).is_some() {
                // a name, or a command that ends with one (`adb install build\x.apk`): the longest that is there counts
                let from = t.char_indices().filter(|(i, c)| c.is_whitespace() && t[i + c.len_utf8()..].contains(['/', '\\'])).map(|(i, c)| i + c.len_utf8());
                add([0].into_iter().chain(from).take(8).map(|i| cwd.join(t[i..].trim_start())).collect());
            } else {
                // (of another command only its words with a place)
                for w in t.split_whitespace().filter(|w| w.contains(['/', '\\']) && kind(w).is_some()) {
                    add(vec![cwd.join(w)]);
                }
            }
        }
    }
    out
}
/// the beginnings of a text that end like the name of a file, the longest first: "D:\a b.apk (17 KB). It" -> "D:\a b.apk"
fn ends(t: &str) -> Vec<String> {
    let mut l = vec![];
    for (i, _) in t.match_indices('.') {
        let e: String = t[i + 1..].chars().take_while(char::is_ascii_alphanumeric).collect();
        let after = t[i + 1 + e.len()..].chars().next();
        if ours(&e) && after.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '_' | '\\' | '/')) {
            l.push(t[..i + 1 + e.len()].to_string());
        }
    }
    l.reverse();
    l.truncate(4);
    l
}
fn ours(ext: &str) -> bool {
    let e = ext.to_ascii_lowercase();
    WARE.contains(&e.as_str()) || PAPER.contains(&e.as_str())
}
/// Some(true): made to be opened. Some(false): only when it is new. None: no card
fn kind(name: &str) -> Option<bool> {
    let e = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    if WARE.contains(&e.as_str()) { Some(true) } else { PAPER.contains(&e.as_str()).then_some(false) }
}
fn page(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}
fn ms(t: std::io::Result<SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn number(p: &Path) -> String {
    sha2::Sha256::digest(p.to_string_lossy().to_lowercase().as_bytes()).iter().take(10).map(|b| format!("{:02x}", b)).collect()
}

/// a file on its way to a device: looked up once, then only the same file goes on
pub(crate) struct Going {
    path: PathBuf,
    name: String,
    of: u64,
    changed: u64,
    used: Instant,
}
/// films whose still is to be made: of which chat, and their cards
#[derive(Default)]
pub struct Later {
    want: Vec<(String, Value)>,
    busy: bool,
}
#[derive(Default)]
pub struct Films(Mutex<Later>);
#[derive(Default)]
pub struct Goings(pub(crate) Mutex<HashMap<String, Going>>);

impl Shared {
    /// where the files of a chat may lie: its folder, and of a project also the folder and the copies its roles work in
    fn made_roots(&self, cwd: &Path, pid: Option<&str>) -> Vec<PathBuf> {
        let mut l = vec![cwd.to_path_buf()];
        if let Some(p) = pid {
            l.extend(self.lock().projects.recs.get(p).map(|r| PathBuf::from(str_of(r, "folder"))));
            l.push(self.cfg.state_dir.join("worktrees").join(p));
        }
        l.retain(|p| p.is_absolute() && !off_pc(p));
        l
    }
    /// this file as a card, if it may be one
    fn made_card(&self, p: &Path, roots: &[PathBuf], since: u64) -> Option<Value> {
        let raw = p.to_string_lossy();
        let always = kind(&raw)?;
        if crate::pages::bad_path(&raw).is_some() {
            return None;
        }
        let p = normalize(p);
        // (from the text first: a place outside is not even looked at)
        let fits = |p: &Path, roots: &[PathBuf]| {
            roots.iter().any(|r| inside(p, r) && !p.strip_prefix(r).map(|x| x.to_path_buf()).unwrap_or_default().components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')))
        };
        if !fits(&p, roots) || link_off_pc(&p).is_some() {
            return None;
        }
        let real = realpath(&p).ok()?;
        let there: Vec<PathBuf> = roots.iter().filter_map(|r| realpath(r).ok()).collect();
        let own = [self.cfg.state_dir.clone(), self.cfg.sessions_dir.clone(), self.cfg.llm_root.join("state")];
        let copy = self.cfg.state_dir.join("worktrees");
        if !fits(&real, &there) || own.iter().any(|d| inside(&real, &realpath(d).unwrap_or(d.clone()))) && !inside(&real, &realpath(&copy).unwrap_or(copy.clone())) {
            return None;
        }
        let m = std::fs::metadata(&real).ok().filter(|m| m.is_file() && m.len() > 0)?;
        if crate::egress::secret_name(&real.to_string_lossy()).is_some() || crate::egress::secret_name(&p.to_string_lossy()).is_some() {
            return None;
        }
        // (a clock of the drive may stand a little behind)
        if !always && since > 0 && ms(m.modified()) + 2000 < since {
            return None;
        }
        let what = match crate::projects::kind_of(&real.to_string_lossy()) {
            "image" => "picture",
            _ if film(&real) => "video",
            _ => "other",
        };
        // ("when": a file that was made again under its name is another one, whatever its size)
        let mut v = json!({"id": number(&real), "name": real.file_name()?.to_string_lossy(), "bytes": m.len(), "when": ms(m.modified()), "kind": what, "path": real.to_string_lossy(),
            "run": crate::projects::runnable(&real), "stays": self.forced_local(real.parent()?)});
        // (one that Windows can show stands in the chat itself: ui/picui.rs, android/src/chat.rs)
        if let Some((w, h)) = Some(&real).filter(|_| what == "picture").and_then(|p| crate::media::picture_size(p)) {
            v["w"] = json!(w);
            v["h"] = json!(h);
        }
        if what == "video" {
            // (one that is not made yet comes later: films_tick)
            if let Kept::Here(s) = kept(&self.cfg, str_of(&v, "id"), m.len()) {
                with_still(&mut v, &s);
            }
        }
        Some(v)
    }
    /// the cards for one answer. `since`: when it was asked for
    fn made_in(&self, text: &str, cwd: &Path, pid: Option<&str>, since: u64) -> Vec<Value> {
        let mut l: Vec<Value> = vec![];
        let all = named(text, cwd);
        if all.is_empty() {
            return l;
        }
        let roots = self.made_roots(cwd, pid);
        let mut tries = 0;
        for way in all {
            for p in way {
                tries += 1;
                if tries > TRIES || l.len() >= MOST {
                    return l;
                }
                if let Some(c) = self.made_card(&p, &roots, since) {
                    if !l.iter().any(|x| x["id"] == c["id"]) {
                        l.push(c);
                    }
                    break;
                }
            }
        }
        l
    }
    /// ... for every answer of a chat ("made"). A file that several answers to one message name has its card under the last of them
    pub(crate) fn made_dress(&self, sid: &str, h: &mut [Value], cwd: &Path, pid: Option<&str>) {
        self.made_dress_from(sid, h, cwd, pid, None);
    }
    /// ... of the work of a role. It made them in a copy of its own; once that is cleared away (tidy.rs) they are in the project's folder, if
    /// the work was taken over
    pub(crate) fn made_dress_sub(&self, pid: &str, s: &Value, h: &mut [Value]) {
        let (cwd, moved) = self.made_place(pid, s);
        let p = Some(pid).filter(|p| *p != crate::chats::PLAIN);
        self.made_dress_from(str_of(s, "sid"), h, &cwd, p, moved.as_deref().map(|c| (c, cwd.as_path())));
    }
    /// where a role works or worked, and its copy when that is gone
    fn made_place(&self, pid: &str, s: &Value) -> (PathBuf, Option<PathBuf>) {
        let copy = PathBuf::from(str_of(&s["worktree"], "path"));
        // (thrown away: what the project's folder has under the same name is not what this role made)
        if copy.is_dir() || s["worktree"]["discarded"] == json!(true) {
            return (if copy.is_absolute() { copy } else { self.cfg.state_dir.join("worktrees").join("gone") }, None);
        }
        let folder = self.lock().projects.recs.get(pid).map(|r| PathBuf::from(str_of(r, "folder"))).unwrap_or_default();
        (folder, Some(copy).filter(|c| c.is_absolute()))
    }
    /// `moved`: what an answer names in the first folder is looked for in the second
    fn made_dress_from(&self, sid: &str, h: &mut [Value], cwd: &Path, pid: Option<&str>, moved: Option<(&Path, &Path)>) {
        let mut asked = 0;
        let since: Vec<u64> = h
            .iter()
            .map(|e| {
                if e["role"] == json!("user") {
                    asked = e["at"].as_u64().unwrap_or(asked);
                }
                asked
            })
            .collect();
        let mut had: Vec<Value> = vec![];
        let mut left = ANSWERS;
        for i in (0..h.len()).rev() {
            if h[i]["role"] == json!("user") {
                had.clear();
            }
            if h[i]["role"] != json!("assistant") || h[i]["partial"] == json!(true) {
                continue;
            }
            let t = h[i]["blocks"].as_array().into_iter().flatten().filter(|b| b["type"] == json!("text")).map(|b| str_of(b, "text")).collect::<Vec<_>>().join("\n");
            if t.trim().is_empty() {
                continue;
            }
            let t = match moved {
                Some((a, b)) => {
                    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
                    t.replace(&*a, &b).replace(&a.replace('\\', "/"), &b)
                }
                None => t,
            };
            if left == 0 {
                break;
            }
            left -= 1;
            let mut l = self.made_in(&t, cwd, pid, since[i]);
            l.retain(|c| !had.contains(&c["id"]));
            had.extend(l.iter().map(|c| c["id"].clone()));
            if !l.is_empty() {
                self.films_later(sid, &l);
                h[i]["made"] = json!(l);
            }
        }
    }
    /// an answer is whole: its cards follow it
    pub(crate) fn made_tell(self: &Arc<Self>, sid: String, text: String, cwd: String, pid: Option<String>, since: u64) {
        if named(&text, Path::new(&cwd)).is_empty() {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let l = me.made_in(&text, Path::new(&cwd), pid.as_deref(), since);
            if !l.is_empty() {
                me.emit(json!({"t": "made", "sid": sid, "made": l}));
                me.films_later(&sid, &l);
                me.films_tick();
            }
        });
    }
    /// films among these cards that have no still yet: they are looked into beside everything else, and no chat waits for it
    fn films_later(&self, sid: &str, l: &[Value]) {
        for c in l.iter().filter(|c| c["kind"] == json!("video") && !c["w"].is_u64()) {
            if matches!(kept(&self.cfg, str_of(c, "id"), c["bytes"].as_u64().unwrap_or(0)), Kept::No) {
                continue;
            }
            let mut g = self.films.0.lock().unwrap_or_else(|e| e.into_inner());
            if !g.want.iter().any(|(s, x)| s == sid && x["id"] == c["id"]) {
                g.want.push((sid.into(), c.clone()));
            }
        }
    }
    /// ... one after the other. A card that has its still now is told once more ("made_more"), and changes where it stands
    pub(crate) fn films_tick(self: &Arc<Self>) {
        {
            let mut g = self.films.0.lock().unwrap_or_else(|e| e.into_inner());
            if g.busy || g.want.is_empty() {
                return;
            }
            g.busy = true;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                let next = {
                    let mut g = me.films.0.lock().unwrap_or_else(|e| e.into_inner());
                    let n = if g.want.is_empty() || me.quitting.load(std::sync::atomic::Ordering::SeqCst) { None } else { Some(g.want.remove(0)) };
                    g.busy = n.is_some();
                    n
                };
                let Some((sid, mut c)) = next else { return };
                if let Some(s) = still(&me.cfg, Path::new(str_of(&c, "path")), str_of(&c, "id"), c["bytes"].as_u64().unwrap_or(0)) {
                    with_still(&mut c, &s);
                    me.emit(json!({"t": "made_more", "sid": sid, "made": [c]}));
                }
            }
        });
    }
    /// the file behind a card of this chat, looked up again
    /// (the owner, 31 Dec 2026, of a role's file that said "unknown session": "the error message should be clearer or something to make this
    /// interaction smoother/clearer". The work of a role is no chat of the list once it is over)
    pub(crate) fn made_find(&self, sid: &str, id: &str) -> Result<Value, String> {
        let sub = self.sub_of_sid(sid).or_else(|| self.find_sub(sid).ok());
        let h = match &sub {
            Some((_, s)) => self.chat_history(sid).or_else(|_| self.sub_open(str_of(s, "id")))?,
            None => self.chat_history(sid)?,
        };
        let all = || h["history"].as_array().into_iter().flatten().flat_map(|e| e["made"].as_array().into_iter().flatten());
        if let Some(f) = all().find(|f| f["id"] == json!(id)) {
            return Ok(f.clone());
        }
        if sub.as_ref().is_some_and(|(_, s)| s["worktree"]["discarded"] == json!(true)) {
            return Err("This work was thrown away, and its files with it.".into());
        }
        let Some((folder, Some(copy))) = sub.map(|(pid, s)| self.made_place(&pid, &s)) else {
            return Err("This file is not on the PC any more, or it is not a file of this chat.".into());
        };
        // (its card came while the copy was there: the same file, where it is now)
        let tops = (realpath(&folder).unwrap_or(folder), copy.parent().and_then(|p| realpath(p).ok()).and_then(|p| Some(p.join(copy.file_name()?))).unwrap_or(copy));
        let same = |f: &&Value| Path::new(str_of(f, "path")).strip_prefix(&tops.0).is_ok_and(|r| number(&tops.1.join(r)) == id);
        all().find(same).cloned().ok_or("This file was in the role's own copy of the project, and that copy is cleared away. What was taken over is in the project's folder.".into())
    }
    /// a web page that a model made, as one text for the reader of a device (onefile.rs): the page's files are not over there
    pub(crate) fn phone_made_page(&self, sid: &str, id: &str) -> Result<(String, String), String> {
        if self.phone_sid_locked(sid) {
            return Err("The folder of this chat stays on the PC, so its files can only be opened there.".into());
        }
        let f = self.made_find(sid, id)?;
        if f["stays"] == json!(true) {
            return Err("This file comes from a folder that stays on the PC.".into());
        }
        let (p, name) = (PathBuf::from(str_of(&f, "path")), str_of(&f, "name").to_string());
        if !page(&name) {
            return Err("Only a web page can be opened this way. Save the file instead.".into());
        }
        // (of the folders it may lie in, the closest one: what it names further out stays out)
        let sub = self.sub_of_sid(sid).or_else(|| self.find_sub(sid).ok());
        let (cwd, pid) = match &sub {
            Some((pid, s)) => (self.made_place(pid, s).0, Some(pid.clone()).filter(|p| p != crate::chats::PLAIN)),
            None => self.chat_row(sid).map(|r| (PathBuf::from(str_of(&r, "cwd")), r["project"].as_str().map(String::from))).unwrap_or_default(),
        };
        let near = self.made_roots(&cwd, pid.as_deref()).into_iter().filter_map(|r| realpath(&r).ok()).filter(|r| inside(&p, r)).max_by_key(|r| r.components().count());
        let root = near.or(p.parent().map(Path::to_path_buf)).ok_or("This file is not on the PC any more.")?;
        let rel = p.strip_prefix(&root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
        let may = |x: &Path| x.strip_prefix(&root).is_ok_and(|r| !crate::egress::secret_place(r)) && !self.forced_local(x);
        let (html, out) = crate::onefile::whole(&root, &rel, &may)?;
        Ok((crate::onefile::lacking(crate::pages::wrapped(&name, &name, &html, false), &out), name))
    }
    /// the window's buttons. A file that would run is only shown where it lies
    pub fn made_open(&self, sid: &str, id: &str, show: bool) -> Result<Value, String> {
        let f = self.made_find(sid, id)?;
        let p = PathBuf::from(str_of(&f, "path"));
        if show || f["run"] == json!(true) {
            if self.cfg.test_mode {
                return self.made_note("show", &p);
            }
            crate::projects::reveal(&p)?;
            return Ok(json!({"ok": true}));
        }
        if self.cfg.test_mode {
            return self.made_note("open", &p);
        }
        let (verb, file) = crate::projects::open_call(&p);
        crate::projects::shell_open(&verb, &file)?;
        Ok(json!({"ok": true}))
    }

    /// tests open nothing: they read what would have been
    pub(crate) fn made_note(&self, what: &str, p: &Path) -> Result<Value, String> {
        use std::io::Write;
        let f = std::fs::File::options().append(true).create(true).open(made_said(&self.cfg));
        f.and_then(|mut f| writeln!(f, "{} {}", what, p.display())).map(|_| json!({"ok": true})).map_err(|e| e.to_string())
    }

    // ---------------------------------------------------------------- to a device
    /// a piece of a file: of a card under an answer ("made"), or of what went along with a message of this chat ("file")
    pub(crate) fn phone_file(&self, who: &Who, sid: &str, req: &Value) -> Result<Value, String> {
        let (made, id) = match req["made"].as_str() {
            Some(m) => (true, m),
            None => (false, str_of(req, "file")),
        };
        let at = req["at"].as_u64().unwrap_or(0);
        // (locked meanwhile, or a chat the device may not see any more: asked again for every piece)
        if !sid.is_empty() && self.phone_sid_locked(sid) {
            return Err("The folder of this chat stays on the PC, so its files can only be opened there.".into());
        }
        let key = format!("{}|{}|{}|{}", who.key, sid, made, id);
        if at == 0 {
            let r = self.phone_file_find(sid, made, id);
            let g = match r {
                Ok(g) => g,
                Err(e) => {
                    self.phone_log(who.fp, "file", false, format!("{}: {}", if sid.is_empty() { "the phone app" } else { "a file of a chat" }, e));
                    return Err(e);
                }
            };
            self.phone_log(who.fp, "file", true, format!("took {} ({} bytes)", one_line(&g.name, 80), g.of));
            let mut m = self.phones.out.0.lock().unwrap_or_else(|e| e.into_inner());
            m.retain(|_, g| g.used.elapsed().as_secs() < IDLE);
            m.insert(key.clone(), g);
        }
        let (path, name, of, was) = {
            let mut m = self.phones.out.0.lock().unwrap_or_else(|e| e.into_inner());
            let g = m.get_mut(&key).ok_or("The file was not asked for from its start.")?;
            g.used = Instant::now();
            (g.path.clone(), g.name.clone(), g.of, g.changed)
        };
        let gone = |_| "This file is not on the PC any more.".to_string();
        let mut f = std::fs::File::open(&path).map_err(gone)?;
        let m = f.metadata().map_err(gone)?;
        if m.len() != of || ms(m.modified()) != was {
            return Err("The file was changed on the PC meanwhile. Save it once more.".into());
        }
        if at > of || at == of && of > 0 {
            return Err("That part of the file does not exist.".into());
        }
        f.seek(SeekFrom::Start(at)).map_err(gone)?;
        let mut b = vec![];
        f.take(PIECE as u64).read_to_end(&mut b).map_err(gone)?;
        if at + b.len() as u64 >= of {
            self.phones.out.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        }
        Ok(json!({"name": name, "at": at, "of": of, "data": attach::base64(&b)}))
    }
    fn phone_file_find(&self, sid: &str, made: bool, id: &str) -> Result<Going, String> {
        let (path, name) = if sid.is_empty() {
            // the phone app that belongs to this Vabrik, and nothing else that is of no chat
            let a = crate::phone::phone_app(&self.cfg);
            let v = str_of(&a, "version");
            if made || v.is_empty() || id.strip_prefix(vabrik_phone::APP_FILE) != Some(v) {
                return Err("That version of the phone app is not on this PC.".into());
            }
            (PathBuf::from(str_of(&a, "path")), format!("Vabrik {}.apk", v))
        } else if made {
            let f = self.made_find(sid, id)?;
            if f["stays"] == json!(true) {
                return Err("This file comes from a folder that stays on the PC.".into());
            }
            (PathBuf::from(str_of(&f, "path")), str_of(&f, "name").to_string())
        } else {
            if !self.chat_has_file(sid, id) {
                return Err("That file is not in this chat.".into());
            }
            let a = attach::info(&self.cfg, id).ok_or("This file is not on the PC any more.")?;
            if a["stays"] == json!(true) {
                return Err("This file comes from a folder that stays on the PC.".into());
            }
            (PathBuf::from(a["path"].as_str().ok_or("This file is not on the PC any more.")?), str_of(&a, "name").to_string())
        };
        let m = std::fs::metadata(&path).ok().filter(|m| m.is_file()).ok_or("This file is not on the PC any more.")?;
        Ok(Going { path, name, of: m.len(), changed: ms(m.modified()), used: Instant::now() })
    }
}

pub fn made_said(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("made-opened.txt")
}

/// the cards of an answer for another device: no place on this PC, and nothing that has to stay on it
pub fn for_device(l: &Value) -> Value {
    l.as_array().into_iter().flatten().filter(|f| f["stays"] != json!(true)).map(|f| {
        let mut o = json!({"id": f["id"], "name": f["name"], "kind": f["kind"], "bytes": f["bytes"]});
        if f["when"].is_u64() {
            o["when"] = f["when"].clone();
        }
        // (a picture is shown there too: phonechats.rs, "pic")
        if f["w"].is_u64() {
            (o["w"], o["h"], o["pic"]) = (f["w"].clone(), f["h"].clone(), json!(true));
            if f["secs"].is_number() {
                o["secs"] = f["secs"].clone();
            }
        }
        o
    }).collect()
}

/// a film, by its name
pub fn film(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["mp4", "webm", "mov", "m4v", "mkv", "avi", "wmv"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
/// stills of films that are kept
const STILLS: usize = 300;
/// how long looking into one film may take, and how often one that did not open is tried again
const LOOK: Duration = Duration::from_secs(20);
const AGAIN: u64 = 3;
fn still_at(cfg: &Config, id: &str, bytes: u64) -> PathBuf {
    cfg.state_dir.join("film-stills").join(format!("{}-{}.json", id, bytes))
}
/// what is known of a film: its still, or that it is worth a (further) look after so many, or not now
enum Kept {
    Here(Value),
    Try(u64),
    No,
}
fn kept(cfg: &Config, id: &str, bytes: u64) -> Kept {
    let Some(v) = std::fs::read(still_at(cfg, id, bytes)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return Kept::Try(0) };
    if Path::new(str_of(&v, "still")).is_file() {
        return Kept::Here(v);
    }
    let tried = v["tries"].as_u64().unwrap_or(0);
    if tried >= AGAIN || now_ms() < v["at"].as_u64().unwrap_or(0) + 60_000 { Kept::No } else { Kept::Try(tried) }
}
fn with_still(card: &mut Value, s: &Value) {
    for k in ["w", "h", "secs", "still"] {
        card[k] = s[k].clone();
    }
}
/// one picture of a film for its card, with the film's size and length, made in the closed program that reads every file from elsewhere
/// (toolbox/apart.rs). It is made once and kept; a film that this PC cannot open has none, which is kept too after a few tries, and its
/// card is that of any other file
fn still(cfg: &Config, p: &Path, id: &str, bytes: u64) -> Option<Value> {
    let tried = match kept(cfg, id, bytes) {
        Kept::Here(v) => return Some(v),
        Kept::No => return None,
        Kept::Try(n) => n,
    };
    let (at, began) = (still_at(cfg, id, bytes), Instant::now());
    let d = at.parent()?;
    std::fs::create_dir_all(d).ok()?;
    let mut l: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if l.len() >= 2 * STILLS {
        l.sort();
        l.into_iter().take(20).for_each(|(_, p)| _ = std::fs::remove_file(p));
    }
    // (a little after the beginning: many begin in black)
    let file = at.with_extension("png");
    let late = || began.elapsed() > LOOK;
    let got = crate::toolbox::apart::plays(p, &late).filter(|x| x.0).and_then(|(_, _, secs)| {
        let (_, pix) = crate::toolbox::apart::moment(p, 0.6f64.min(secs / 2.0), 1280, &late).ok()?;
        crate::media::save_png(&pix, &file).ok()?;
        Some(json!({"still": file.to_string_lossy(), "w": pix.w, "h": pix.h, "secs": secs}))
    });
    let _ = write_json(&at, got.as_ref().unwrap_or(&json!({"tries": tried + 1, "at": now_ms()})));
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a blank of more than one byte in a name: an answer with one could end the thread that reads it, and the chat with it
    #[test]
    fn a_blank_that_is_no_blank_is_no_accident() {
        for c in ['\u{a0}', '\u{202f}', '\u{3000}'] {
            let l = named(&format!("Saved as `out/My{}Song.mp3` and `adb install{}out/x.apk`.", c, c), Path::new("/x"));
            assert!(l.iter().flatten().any(|p| p.ends_with(format!("My{}Song.mp3", c))), "{:?}", l);
        }
    }

    #[cfg(windows)]
    fn first(t: &str) -> Vec<String> {
        named(t, Path::new(r"D:\test")).into_iter().map(|l| l[0].to_string_lossy().replace('/', "\\")).collect()
    }
    #[cfg(unix)]
    #[test]
    fn the_files_an_answer_names() {
        let first = |t: &str| named(t, Path::new("/home/a/test")).into_iter().map(|l| l[0].to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(first("**The app file:** `/home/a/test/build/Dance-debug.apk` (17 KB).\n\n`adb install -r /home/a/test/build/Dance-debug.apk`"), ["/home/a/test/build/Dance-debug.apk"; 2]);
        for (t, want) in [
            ("It is in /home/a/test/My Reports/May 2026.pdf, 3 pages.", "/home/a/test/My Reports/May 2026.pdf"),
            ("Saved as `out/song.mp3`.", "/home/a/test/out/song.mp3"),
            ("Open [the report](docs/Report%202.docx).", "/home/a/test/docs/Report 2.docx"),
            ("Take `My Reports/May 2026.pdf`", "/home/a/test/My Reports/May 2026.pdf"),
        ] {
            assert_eq!(first(t).first().map(String::as_str), Some(want), "{}", t);
        }
        assert_eq!(first("Made /home/a/test/a.pdf and /home/a/test/b.pdf, \"/home/a/c d.pdf\""), ["/home/a/test/a.pdf", "/home/a/test/b.pdf", "/home/a/c d.pdf"]);
        for t in ["Changed `src/main.rs` and `Cargo.toml`.", "See https://example.com/a.pdf", "`//server/a.pdf`", "e.g. a.pdf without a sign", "`~/a.pdf`", "`$HOME/a.pdf`"] {
            assert!(first(t).is_empty(), "{} {:?}", t, first(t));
        }
    }
    #[cfg(windows)]
    #[test]
    fn the_files_an_answer_names() {
        // the answer of 26 Dec that this is for
        let t = "**The app file:** `D:\\test\\build\\direct\\SkeletonDance-debug.apk` (17 KB). With a phone connected, install it with:\n\n`adb install -r D:\\test\\build\\direct\\SkeletonDance-debug.apk`";
        assert_eq!(first(t), vec![r"D:\test\build\direct\SkeletonDance-debug.apk"; 2]);
        for (t, want) in [
            ("It is in D:/test/My Reports/May 2026.pdf, 3 pages.", r"D:\test\My Reports\May 2026.pdf"),
            ("Saved as `out/song.mp3`.", r"D:\test\out\song.mp3"),
            ("Open [the report](docs/Report%202.docx).", r"D:\test\docs\Report 2.docx"),
            ("```\ncopy build/a.zip there\n`build/a.zip`\n```", r"D:\test\build\a.zip"),
            ("The film: \"D:\\test\\a.v2.mp4\"", r"D:\test\a.v2.mp4"),
            ("Take `My Reports/May 2026.pdf`", r"D:\test\My Reports\May 2026.pdf"),
            ("Run `adb install build\\x.apk -r` now", r"D:\test\build\x.apk"),
        ] {
            assert_eq!(first(t).first().map(String::as_str), Some(want), "{}", t);
        }
        assert_eq!(first("Made D:\\test\\a.pdf and D:\\test\\b.pdf and D:/test/c.pdf, D:\\test\\d.pdf"), [r"D:\test\a.pdf", r"D:\test\b.pdf", r"D:\test\c.pdf", r"D:\test\d.pdf"]);
        // a command that ends with the file: what is there decides
        let l: Vec<String> = named("Run `adb install my build\\x.apk` now", Path::new(r"D:\test")).concat().iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(l, [r"D:\test\adb install my build\x.apk", r"D:\test\install my build\x.apk", r"D:\test\my build\x.apk", r"D:\test\build\x.apk"]);
        // source, addresses, other computers, and words that only look like it
        for t in ["Changed `src/main.rs` and `Cargo.toml`.", "See https://example.com/a.pdf", "`https://example.com/a.zip`", r"\\server\share\a.pdf", "`//server/a.pdf`", "e.g. a.pdf without a sign", "`~/a.pdf`", "`$HOME/a.pdf`", "D:\\test\\a.pdfx"] {
            assert!(first(t).is_empty(), "{} {:?}", t, first(t));
        }
    }
    #[test]
    fn a_device_hears_no_place_and_nothing_that_stays() {
        let l = json!([{"id": "1", "name": "a.apk", "bytes": 5, "kind": "other", "path": "D:\\test\\a.apk", "run": false, "stays": false}, {"id": "2", "name": "b.pdf", "bytes": 5, "kind": "other", "path": "D:\\x\\b.pdf", "stays": true}]);
        assert_eq!(for_device(&l), json!([{"id": "1", "name": "a.apk", "kind": "other", "bytes": 5}]));
        // (when it was written goes along: one that was made again under its name is told from the one before)
        let p = json!([{"id": "3", "name": "sea.png", "bytes": 5, "when": 1700, "kind": "picture", "path": "D:\\test\\sea.png", "run": false, "stays": false, "w": 768, "h": 448}]);
        assert_eq!(for_device(&p), json!([{"id": "3", "name": "sea.png", "kind": "picture", "bytes": 5, "when": 1700, "w": 768, "h": 448, "pic": true}]));
        assert_eq!(for_device(&Value::Null), json!([]));
    }
}
