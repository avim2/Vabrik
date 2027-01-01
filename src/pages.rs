// Pages: something the architect made to be looked at (a report, a chart, a mock-up, a small tool), kept by the project in
// every version. publish_page(title, content | file) adds a version to the page of that title, or starts a new page. The
// owner reads text pages inside Vabrik; an HTML page opens in a browser window of its own that has no network at all
// (pagewin.rs). Inside that window the page is wrapped a second time:
//   the wrapper's policy allows only what is written in the page itself, and its frame inherits that policy;
//   the frame is sandboxed: no same-origin, no forms, no pop-ups, no leaving the page;
//   in a folder that must stay on this PC the page's scripts are off and its links and hints are taken out as well;
//   a line above the frame, which the page cannot reach, says who made it.
// Pages stay on this PC: there is no link to share and nothing is put online.
use crate::arch::ToolCtx;
use crate::core::Shared;
use crate::projects::one_line;
use crate::rules::{real_near, within};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MAX_BYTES: usize = 4 << 20;
const MAX_PAGES: usize = 200;
const MAX_VERSIONS: usize = 40;
/// all versions of all pages of one project
const MAX_TOTAL: u64 = 200 << 20;
/// how much of a text page is shown in Vabrik (the whole of it is laid out for every picture of the window)
pub const SHOWN: usize = 200 << 10;
const EXTS: [&str; 6] = ["html", "htm", "svg", "md", "markdown", "txt"];

fn dir(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("pages").join(pid)
}
fn src_file(cfg: &Config, pid: &str, id: &str, n: u64, kind: &str) -> PathBuf {
    dir(cfg, pid).join(format!("{}-v{}.{}", id, n, if kind == "html" { "html" } else { "md" }))
}
fn open_dir(cfg: &Config, pid: &str) -> PathBuf {
    dir(cfg, pid).join("open")
}
/// where a page lies that is opened and is none of these: what can be tried (checkin.rs)
pub(crate) fn to_open(cfg: &Config, pid: &str, name: &str) -> PathBuf {
    open_dir(cfg, pid).join(format!("{}.html", name))
}
/// every file of one page (or of one version of it): what is kept, and what was made to open it
fn drop_files(cfg: &Config, pid: &str, id: &str, n: Option<u64>) {
    let of = |name: &str| name.strip_prefix(id).and_then(|r| r.strip_prefix("-v")).and_then(|r| r.split_once('.')).and_then(|(k, _)| k.parse::<u64>().ok());
    for d in [dir(cfg, pid), open_dir(cfg, pid)] {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if of(&e.file_name().to_string_lossy()).is_some_and(|k| n.is_none_or(|n| n == k)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
/// the pages of a project that is deleted go with it
pub fn forget(cfg: &Config, pid: &str) {
    if !pid.is_empty() && !pid.contains(['/', '\\', '.']) {
        let _ = std::fs::remove_dir_all(dir(cfg, pid));
    }
}

/// the page that a "publish_page" call made, on its result (`e`: an entry of the history, or the live event): the chat shows
/// the page itself there. Only a page the project still has; the version is the one the result speaks of
pub fn name_page(rec: &Value, e: &mut Value) {
    if e["isError"] == json!(true) || !["publish_page", "show_page"].iter().any(|t| str_of(e, "name").ends_with(t)) || !rec["pages"].is_array() {
        return;
    }
    let made = || -> Option<Value> {
        // Published "<title>", version <n> (<id>). (before 25 Dec 2026 without the id)
        let t = str_of(e, "text").strip_prefix("Published \"")?;
        let (title, rest) = t.split_once("\", version ")?;
        let n: u64 = rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
        let id = rest.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(" (").and_then(|r| r.split_once(')')).map(|x| x.0).unwrap_or("");
        let pg = rec["pages"].as_array()?.iter().find(|x| if id.is_empty() { str_of(x, "title").eq_ignore_ascii_case(title) } else { x["id"] == json!(id) })?;
        let v = pg["versions"].as_array()?.iter().find(|v| v["n"] == json!(n))?;
        Some(json!({"id": pg["id"], "title": pg["title"], "n": n, "kind": v["kind"]}))
    };
    if let Some(p) = made() {
        e["page"] = p;
    }
}

fn kind_of(ext: &str, text: &str) -> &'static str {
    let t = text.trim_start_matches('\u{feff}').trim_start().to_lowercase();
    // (a comment, or the first line of an XML file, may stand before it)
    let mut t = t.as_str();
    while let Some(r) = [("<!--", "-->"), ("<?xml", "?>")].iter().find_map(|(a, z)| t.strip_prefix(a)?.split_once(z)) {
        t = r.1.trim_start();
    }
    match ext {
        "html" | "htm" | "svg" => "html",
        "" if ["<!doctype", "<html", "<svg", "<head", "<body", "<style", "<div", "<main", "<section"].iter().any(|x| t.starts_with(x)) => "html",
        _ => "text",
    }
}

/// addresses an HTML page would load from outside itself: they stay empty when the owner opens it. It only words a hint to
/// the model, so a page made to be slow to read is not read to its end
fn outside_refs(html: &str) -> usize {
    let t = html.to_lowercase();
    let mut n = 0;
    for tag in ["<script", "<link", "<img", "<iframe", "<video", "<audio", "<source"] {
        for (i, _) in t.match_indices(tag).take(2000) {
            let a = clip(&t[i..], 2000);
            let a = &a[..a.find('>').unwrap_or(a.len())];
            let at = a.find("src=").map(|x| x + 4).or_else(|| if tag == "<link" { a.find("href=").map(|x| x + 5) } else { None });
            if let Some(x) = at {
                let v = a[x..].trim_start_matches(['"', '\'', ' ']);
                if !v.starts_with("data:") && !v.starts_with('#') {
                    n += 1;
                }
            }
        }
    }
    n + t.matches("@import").count()
}

/// why a page is not made from this path, told from its text before anything is looked at (None: it may be)
pub(crate) fn bad_path(raw: &str) -> Option<&'static str> {
    if off_pc(Path::new(raw)) {
        return Some("A page is made from a file inside the project's folder, not from another computer or a device.");
    }
    // a colon belongs to a drive letter only; anywhere else it names a hidden stream of a file
    let rest = if raw.as_bytes().get(1) == Some(&b':') && raw.as_bytes()[0].is_ascii_alphabetic() { &raw[2..] } else { raw };
    if rest.contains(':') || raw.chars().any(|c| (c as u32) < 32) {
        return Some("That is not the path of a file: name one inside the project's folder.");
    }
    let device = |seg: &str| {
        let b = seg.split('.').next().unwrap_or("").trim_end().to_uppercase();
        ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&b.as_str()) || ((b.starts_with("COM") || b.starts_with("LPT")) && b.chars().count() == 4 && b.ends_with(|c: char| c.is_ascii_digit() || "\u{b9}\u{b2}\u{b3}".contains(c)))
    };
    raw.split(['/', '\\']).any(device).then_some("That name stands for a device, not for a file.")
}

/// a confidential project's page without what could still call out when no script runs: links, connection hints, nested
/// pages and forms become plain elements that do nothing. Works on the names of the tags, the way a browser reads them; a
/// plain link to a place in the page itself stays
fn tame(html: &str) -> String {
    let b = html.as_bytes();
    // an animation can give a link another address
    let low = html.to_ascii_lowercase();
    let still = !low.contains("<animate") && !low.contains("<set");
    let mut out = String::with_capacity(html.len() + 64);
    let (mut last, mut kept) = (0, false);
    for (k, _) in html.match_indices('<') {
        let close = b.get(k + 1) == Some(&b'/');
        let j = k + 1 + close as usize;
        let e = j + b[j..].iter().take(12).take_while(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 12 | b'/' | b'>')).count();
        let new = match b[j..e].to_ascii_lowercase().as_slice() {
            b"link" | b"meta" | b"base" | b"area" | b"embed" | b"frame" => "basefont",
            b"form" => "div",
            b"iframe" | b"frameset" | b"object" | b"portal" | b"fencedframe" | b"math" => "x-frame",
            b"a" if close && kept => {
                kept = false;
                continue;
            }
            b"a" if !close && still && html[e..].strip_prefix(" href=\"#").and_then(|r| r.find("\">").map(|q| &r[..q])).is_some_and(|q| q.len() < 100 && q.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')) => {
                kept = true;
                continue;
            }
            b"a" => "g",
            _ => continue,
        };
        out.push_str(&html[last..j]);
        out.push_str(new);
        last = e;
    }
    out.push_str(&html[last..]);
    out
}

/// the page as the browser gets it. `locked`: of a project that must stay on this PC
pub fn wrapped(project: &str, title: &str, html: &str, locked: bool) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
    let project = match one_line(project, 80) {
        p if p.is_empty() => "a project".to_string(),
        p => p,
    };
    let body = if locked { tame(html) } else { html.to_string() };
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; {}style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'\">\n<meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">\n<meta name=\"referrer\" content=\"no-referrer\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{}: {}</title>\n<style>html,body{{margin:0;height:100%}}body{{display:flex;flex-direction:column}}p{{flex:none;margin:0;padding:7px 14px;font:13px/1.4 'Segoe UI',sans-serif;background:#1b1a18;color:#ece7dc}}iframe{{flex:1;min-height:0;border:0;width:100%;display:block}}</style></head>\n<body><p>Made by a model in <b>{}</b>. Never type a password here.</p><iframe sandbox=\"{}\" title=\"{}\" srcdoc=\"{}\"></iframe></body></html>\n",
        if locked { "" } else { "script-src 'unsafe-inline'; " },
        esc(&project),
        esc(title),
        esc(&project),
        if locked { "" } else { "allow-scripts" },
        esc(title),
        esc(&body)
    )
}

impl Shared {
    /// show_page (toolbox/show.rs): the same for a chat without a project. Its pages lie in the record that those chats share, each
    /// with the chat it is of: a chat makes new versions of its own pages only
    pub(crate) fn page_of_chat(self: &Arc<Self>, sid: &str, cwd: &str, p: &Value) -> Result<crate::toolbox::Answer, String> {
        self.plain_record();
        let ctx = ToolCtx { pid: crate::chats::PLAIN.into(), parent: sid.into(), role: "chat".into(), disp: None, sub: None };
        let v = self.page_put(&ctx, p, Some(cwd));
        let text = str_of(&v, "text").to_string();
        if v["isError"] == json!(true) { Err(text) } else { Ok(text.into()) }
    }
    /// publish_page (the architect / orchestrator)
    pub(crate) fn page_publish(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        self.page_put(ctx, p, None)
    }
    /// `own`: the folder of a chat without a project
    fn page_put(self: &Arc<Self>, ctx: &ToolCtx, p: &Value, own: Option<&str>) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.".into()) };
        let title = one_line(str_of(p, "title"), 120);
        if title.is_empty() {
            return err("Give the page a title. The same title again makes a new version of that page.".into());
        }
        let file = str_of(p, "file").trim();
        let (ext, text) = if file.is_empty() {
            (String::new(), str_of(p, "content").to_string())
        } else {
            if let Some(why) = bad_path(file) {
                return err(why.into());
            }
            let folder = PathBuf::from(own.unwrap_or(str_of(&rec, "folder")));
            if folder.as_os_str().is_empty() {
                return err("This chat has no folder. Give the page as content.".into());
            }
            let want = resolve(&folder, file);
            // the project's folder, or a sub-agent's own copy of it
            let copies = self.cfg.state_dir.join("worktrees").join(&ctx.pid);
            let Some(root) = [&folder, &copies].into_iter().find(|r| within(&want, r)) else {
                return err(format!("A page is made from a file inside the {} folder.", if own.is_some() { "chat's" } else { "project's" }));
            };
            let abs = if off_pc(root) { want } else { real_near(&want) };
            let ext = abs.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !EXTS.contains(&ext.as_str()) {
                return err(format!("A page is one HTML, SVG, Markdown or text file, not .{}.", ext));
            }
            let real_root = if off_pc(root) { normalize(root) } else { real_near(root) };
            // (the page would be the project's, and that may be shown on a phone)
            if crate::attach::stays(&self.cfg, &abs) && !crate::attach::stays(&self.cfg, &folder) {
                return err("That file lies in a folder that stays on this PC, so no page is made from it.".into());
            }
            if crate::egress::secret_place(&abs.components().skip(real_root.components().count()).collect::<PathBuf>()) {
                return err("No page is made from that place: it is where git, a program or somebody keeps settings, keys or secrets.".into());
            }
            match std::fs::metadata(&abs) {
                Ok(m) if !m.is_file() => return err(format!("{} is not a file.", file)),
                Ok(m) if m.len() as usize > MAX_BYTES => return err(format!("That file is over {} MB.", MAX_BYTES >> 20)),
                Err(e) => return err(format!("Could not read {}: {}", file, e)),
                _ => {}
            }
            // never more than one byte over the limit, also when the file grows meanwhile
            let mut b = vec![];
            if let Err(e) = std::fs::File::open(&abs).and_then(|h| std::io::Read::read_to_end(&mut std::io::Read::take(h, MAX_BYTES as u64 + 1), &mut b)) {
                return err(format!("Could not read {}: {}", file, e));
            }
            (ext, crate::attach::decode(&b))
        };
        if text.trim().is_empty() {
            return err("The page is empty: give content (HTML or Markdown), or file.".into());
        }
        if text.len() > MAX_BYTES {
            return err(format!("The page is over {} MB.", MAX_BYTES >> 20));
        }
        let kind = kind_of(&ext, &text);
        let now = now_ms();
        let about = one_line(str_of(p, "about"), 300);
        let mut entry = json!({"at": now, "kind": kind, "bytes": text.len(), "by": ctx.role, "model": self.chat_pick(&ctx.parent).model, "sid": ctx.parent, "note": one_line(str_of(p, "change"), 200)});
        // everything is looked up and counted under the lock: two calls at once with one title make one page, never the same
        // version twice, and never more than the limits
        let whose = if own.is_some() { "The chats' own" } else { "This project's" };
        let made = self.with_proj(&ctx.pid, |r| {
            if !r["pages"].is_array() {
                r["pages"] = json!([]);
            }
            let a = r["pages"].as_array_mut().unwrap();
            let size = |x: &Value| x["versions"].as_array().into_iter().flatten().filter_map(|v| v["bytes"].as_u64()).sum::<u64>();
            if a.iter().map(size).sum::<u64>() + text.len() as u64 > MAX_TOTAL {
                return Err(format!("{} pages take up {} MB, the most that is kept. The owner can remove some.", whose, MAX_TOTAL >> 20));
            }
            let at = a.iter().position(|x| str_of(x, "title").eq_ignore_ascii_case(&title) && (own.is_none() || str_of(x, "sid") == ctx.parent));
            if at.is_none() && a.len() >= MAX_PAGES {
                return Err(format!("{} pages are {}, the most that is kept. The owner can remove some.", whose, MAX_PAGES));
            }
            let id = at.map(|i| str_of(&a[i], "id").to_string()).unwrap_or_else(|| format!("pg-{}", rand_hex(4)));
            let n = at.and_then(|i| a[i]["next"].as_u64()).unwrap_or(1);
            let f = src_file(&self.cfg, &ctx.pid, &id, n, kind);
            std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, &text)).map_err(|e| format!("Could not keep the page: {}", e))?;
            let i = at.unwrap_or_else(|| {
                let mut x = json!({"id": id, "title": title, "about": "", "created": now, "versions": []});
                if let Some(cwd) = own {
                    (x["sid"], x["cwd"]) = (json!(ctx.parent), json!(cwd));
                }
                a.push(x);
                a.len() - 1
            });
            let pg = &mut a[i];
            pg["next"] = json!(n + 1);
            pg["updated"] = json!(now);
            pg["seen"] = json!(false);
            if !about.is_empty() {
                pg["about"] = json!(about);
            }
            entry["n"] = json!(n);
            let v = pg["versions"].as_array_mut().unwrap();
            v.push(entry);
            while v.len() > MAX_VERSIONS {
                let x = v.remove(0);
                drop_files(&self.cfg, &ctx.pid, &id, x["n"].as_u64());
            }
            Ok((id, n))
        });
        let (id, n) = match made {
            Ok(x) => x,
            Err(e) => return err(e),
        };
        // (in a chat of its own the card is right there)
        if own.is_none() {
            let v = if n > 1 { format!(" (version {})", n) } else { String::new() };
            self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "info", "text": format!("New weave: {}{}. It is under Weaves in the project.", title, v)}));
        }
        let mut out = format!("Published \"{}\", version {} ({}). {} the same title again to change it.", title, n, id, if own.is_some() { "A card in this chat opens it, on the owner's PC and phone. Show" } else { "The owner finds it under Weaves in the project. Publish" });
        if kind == "html" {
            let k = outside_refs(&text);
            if k > 0 {
                out.push_str(&format!(" It loads {} thing{} from outside the page (scripts, styles or pictures); those stay empty, because a page loads nothing from the internet or the disk. Put them into the page itself (inline code, data: pictures) and publish again.", k, if k == 1 { "" } else { "s" }));
            }
            if self.page_locked(&rec, &json!({"cwd": own})) {
                out.push_str(" This folder stays on this PC, so its pages run no scripts, and links and forms in them do nothing: the page must read well without them.");
            }
        }
        json!({"text": out, "isError": false, "taskIds": []})
    }

    /// (a page of a chat without a project: by the folder of that chat)
    pub(crate) fn page_locked(&self, rec: &Value, pg: &Value) -> bool {
        self.forced_local(Path::new(pg["cwd"].as_str().unwrap_or(str_of(rec, "folder"))))
    }
    pub(crate) fn page_version(&self, pid: &str, id: &str, n: u64) -> Result<(Value, String, String), String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let pg = rec["pages"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id)).cloned()).ok_or("That weave was removed.")?;
        let v = pg["versions"].as_array().and_then(|a| a.iter().find(|x| x["n"] == json!(n)).cloned()).ok_or("That version is no longer kept.")?;
        let kind = str_of(&v, "kind").to_string();
        let text = std::fs::read(src_file(&self.cfg, pid, id, n, &kind)).map_err(|e| format!("Could not read the page: {}", e))?;
        Ok((rec, kind, String::from_utf8_lossy(&text).into_owned()))
    }
    /// one version's text, as much of it as is shown; the owner has now seen the page
    pub fn page_text(&self, pid: &str, id: &str, n: u64) -> Result<Value, String> {
        let (_, kind, text) = self.page_version(pid, id, n)?;
        self.page_seen(pid, id);
        let shown = clip(&text, SHOWN);
        Ok(json!({"kind": kind, "text": shown, "more": text.len() > shown.len()}))
    }
    pub(crate) fn page_seen(&self, pid: &str, id: &str) {
        let new = self.lock().projects.recs.get(pid).and_then(|r| r["pages"].as_array().map(|a| a.iter().any(|x| x["id"] == json!(id) && x["seen"] != json!(true)))).unwrap_or(false);
        if new {
            let _ = self.with_proj(pid, |r| {
                if let Some(x) = r["pages"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(id))) {
                    x["seen"] = json!(true);
                }
                Ok(())
            });
        }
    }
    pub(crate) fn page_wrapped(&self, rec: &Value, id: &str, text: &str) -> String {
        let none = json!({});
        let pg = rec["pages"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id))).unwrap_or(&none);
        wrapped(str_of(rec, "name"), str_of(pg, "title"), text, self.page_locked(rec, pg))
    }
    /// the owner's Open: the wrapped page, in its own window without a network (pagewin.rs)
    pub fn page_open(&self, pid: &str, id: &str, n: u64) -> Result<Value, String> {
        let (rec, kind, text) = self.page_version(pid, id, n)?;
        if kind != "html" {
            return Err("A weave of text is read here.".into());
        }
        let f = open_dir(&self.cfg, pid).join(format!("{}-v{}.html", id, n));
        std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, self.page_wrapped(&rec, id, &text))).map_err(|e| e.to_string())?;
        let args = crate::pagewin::open(&self.cfg, &f)?;
        self.page_seen(pid, id);
        Ok(json!({"ok": true, "file": f.to_string_lossy(), "args": args}))
    }
    /// a copy of one version into the project's folder, never over a file that is there. An HTML page is saved the way it
    /// opens, never bare: a copy is opened by the owner's own browser, which has a network
    pub fn page_save(&self, pid: &str, id: &str, n: u64) -> Result<Value, String> {
        let (rec, kind, text) = self.page_version(pid, id, n)?;
        let title = rec["pages"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id))).map(|x| str_of(x, "title").to_string()).unwrap_or_default();
        let mut name: String = title.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(60).collect();
        while name.contains("--") {
            name = name.replace("--", "-");
        }
        let name = format!("page-{}", name.trim_matches('-'));
        let html = kind == "html";
        let ext = if html { "html" } else { "md" };
        let text = if html { self.page_wrapped(&rec, id, &text) } else { text };
        let pg = rec["pages"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id))).cloned().unwrap_or(Value::Null);
        // (of a chat: the folder it works in now, which may be another than when the page was made)
        let now = pg["sid"].as_str().and_then(|s| self.row_of(s)).map(|r| str_of(&r, "cwd").to_string()).filter(|d| !d.is_empty());
        let folder = PathBuf::from(now.as_deref().or(pg["cwd"].as_str()).unwrap_or(str_of(&rec, "folder")));
        if folder.as_os_str().is_empty() {
            return Err("This chat has no folder to save it in.".into());
        }
        for k in 0..100 {
            let f = folder.join(if k == 0 { format!("{}.{}", name, ext) } else { format!("{}-{}.{}", name, k + 1, ext) });
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&f) {
                Ok(mut h) => {
                    // (a full disk: no half of a page stays behind)
                    if let Err(e) = std::io::Write::write_all(&mut h, text.as_bytes()).and_then(|_| h.sync_all()) {
                        drop(h);
                        let _ = std::fs::remove_file(&f);
                        return Err(format!("The page could not be saved: {}", e));
                    }
                    let more = if html { " Opened from there, in your normal browser, it is not cut off from the internet." } else { "" };
                    return Ok(json!({"note": format!("Saved as {} in the {} folder.{}", f.file_name().unwrap_or_default().to_string_lossy(), if pg["sid"].is_string() { "chat's" } else { "project's" }, more)}));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Could not save it: {}", e)),
            }
        }
        Err("The folder already has a hundred copies of this page.".into())
    }
    /// a page of a chat without a project, as the window shows it: by its id, or by its title as an older result has it
    pub fn chat_page(&self, sid: &str, id: &str, title: &str) -> Option<Value> {
        let rec = self.lock().projects.recs.get(crate::chats::PLAIN).cloned()?;
        let l = rec["pages"].as_array()?;
        let mut pg = l.iter().find(|x| str_of(x, "sid") == sid && if id.is_empty() { str_of(x, "title").eq_ignore_ascii_case(title) } else { str_of(x, "id") == id }).cloned()?;
        pg["locked"] = json!(self.page_locked(&rec, &pg));
        Some(pg)
    }
    /// all weaves, of every project and of the chats without one, the newest first. `away`: only what another device may see
    pub(crate) fn weaves(&self, away: bool) -> Vec<Value> {
        let (recs, chats) = {
            let mut c = self.lock();
            let recs: Vec<Value> = c.projects.recs.iter().filter(|(_, r)| r["pages"].as_array().is_some_and(|a| !a.is_empty())).map(|(k, r)| json!({"id": k, "name": r["name"], "folder": r["folder"], "pages": r["pages"]})).collect();
            (recs, self.list_sessions_locked(&mut c))
        };
        let mut out = vec![];
        for r in &recs {
            let pid = str_of(r, "id");
            let own = pid == crate::chats::PLAIN;
            if away && !own && (!self.phone_pid_visible(pid) || self.phone_open(pid).is_err()) {
                continue;
            }
            for x in r["pages"].as_array().into_iter().flatten() {
                let Some(v) = x["versions"].as_array().and_then(|a| a.last()) else { continue };
                let sid = str_of(x, "sid");
                let chat = chats.iter().find(|c| own && c["id"] == json!(sid));
                if own && (chat.is_none() || away && (!self.phone_sid_visible(sid) || self.page_locked(r, x))) {
                    continue;
                }
                let place = chat.map_or(str_of(r, "name"), |c| str_of(c, "title"));
                out.push(json!({"id": x["id"], "title": x["title"], "about": x["about"], "updated": x["updated"], "seen": x["seen"] == json!(true), "n": v["n"], "kind": v["kind"], "note": v["note"], "versions": x["versions"].as_array().map_or(1, Vec::len),
                    "pid": if own { Value::Null } else { json!(pid) }, "sid": if own { json!(sid) } else { Value::Null }, "place": one_line(place, 60)}));
            }
        }
        out.sort_by_key(|x| std::cmp::Reverse(x["updated"].as_u64().unwrap_or(0)));
        out.truncate(300);
        out
    }
    /// the pages of a chat that is deleted go with it, like the files that were attached to it
    pub(crate) fn chat_pages_forget(self: &Arc<Self>, sid: &str) {
        let gone: Vec<String> = {
            let c = self.lock();
            let l = c.projects.recs.get(crate::chats::PLAIN).and_then(|r| r["pages"].as_array());
            l.into_iter().flatten().filter(|x| !sid.is_empty() && str_of(x, "sid") == sid).map(|x| str_of(x, "id").to_string()).collect()
        };
        for id in gone {
            let _ = self.page_remove(crate::chats::PLAIN, &id);
        }
    }
    pub fn page_remove(&self, pid: &str, id: &str) -> Result<Value, String> {
        let gone = self.with_proj(pid, |r| {
            let a = r["pages"].as_array_mut().ok_or("That weave was removed.")?;
            let i = a.iter().position(|x| x["id"] == json!(id)).ok_or("That weave was removed.")?;
            Ok(a.remove(i))
        })?;
        drop_files(&self.cfg, pid, id, None);
        Ok(json!({"note": format!("Removed {}.", str_of(&gone, "title"))}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Backend;

    /// a page is the project's and may be shown on a phone: none is made out of a folder that stays on this PC. And its copy goes to where the chat works now
    #[test]
    fn no_page_out_of_a_private_folder_and_the_copy_goes_to_the_chats_folder_of_now() {
        let (base, be) = crate::core::of_test(&["work/kept"]);
        let work = base.join("work");
        std::fs::write(work.join("kept").join("plan.md"), "# Plan").unwrap();
        std::fs::write(work.join("open.md"), "# Open").unwrap();
        let sid = crate::core::chat_of_test(&be, &work, &["Hello"]);
        let page = |cwd: &Path, file: &str| be.page_of_chat(&sid, &cwd.to_string_lossy(), &json!({"title": "It", "file": file}));
        assert!(page(&work, "kept/plan.md").is_err_and(|e| e.contains("stays on this PC")));
        assert!(page(&work.join("kept"), "plan.md").is_ok());
        // (made in a folder that is gone by now)
        let old = base.join("old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a.md"), "# A").unwrap();
        be.page_of_chat(&sid, &old.to_string_lossy(), &json!({"title": "Other", "file": "a.md"})).unwrap();
        std::fs::remove_dir_all(&old).unwrap();
        let id = be.lock().projects.recs[crate::chats::PLAIN]["pages"].as_array().unwrap().iter().find(|p| p["title"] == json!("Other")).map(|p| str_of(p, "id").to_string()).unwrap();
        be.page_save(crate::chats::PLAIN, &id, 1).unwrap();
        assert!(work.join("page-Other.md").is_file());
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn wraps_and_names_what_would_not_load() {
        let w = wrapped("P & Q", "A \"t\" <b>", "<p title=\"x\">&amp;</p></iframe><script>1</script>", false);
        // the page cannot close the frame's attribute, so nothing of it is ever part of the wrapper
        assert!(w.contains("srcdoc=\"&lt;p title=&quot;x&quot;&gt;&amp;amp;&lt;/p&gt;&lt;/iframe&gt;&lt;script&gt;1&lt;/script&gt;\""));
        assert!(w.contains("default-src 'none'") && w.contains("sandbox=\"allow-scripts\"") && w.contains("<title>P &amp; Q: A &quot;t&quot; &lt;b&gt;</title>"));
        // who made it stands outside the frame, above it
        assert!(w.find("Made by a model in <b>P &amp; Q</b>. Never type a password here.").unwrap() < w.find("<iframe").unwrap());
        let q = wrapped("", "t", "<script>1</script>", true);
        assert!(!q.contains("script-src") && q.contains("sandbox=\"\"") && q.contains("<title>a project: t</title>"));
        assert_eq!(kind_of("", "  <!DOCTYPE html><p>"), "html");
        assert_eq!(kind_of("", "\u{feff}<!-- made by hand -->\n<!-- 2 --><html>"), "html");
        assert_eq!(kind_of("", "<!-- only a remark --> words"), "text");
        assert_eq!(kind_of("", "# Report\n<b>x</b>"), "text");
        assert_eq!(kind_of("md", "<div>"), "text");
        assert_eq!(outside_refs("<script src=\"https://a/b.js\"></script><img src='data:image/png;base64,x'><link rel=x href=a.css><script>let src=1</script>"), 2);
        let t = std::time::Instant::now();
        outside_refs(&"<img ".repeat(MAX_BYTES / 5));
        assert!(t.elapsed().as_millis() < 1500, "{:?}", t.elapsed());
    }

    #[test]
    fn a_confidential_page_keeps_no_way_out() {
        for (a, b) in [
            ("<link rel=preconnect href=//x>", "<basefont rel=preconnect href=//x>"),
            ("<LINK\nrel=x>", "<basefont\nrel=x>"),
            ("<a/href=//x>y</a>", "<g/href=//x>y</g>"),
            ("<meta http-equiv=refresh>", "<basefont http-equiv=refresh>"),
            ("<form action=//x></form>", "<div action=//x></div>"),
            ("<iframe src=//x></iframe>", "<x-frame src=//x></x-frame>"),
            ("<a href=\"#top\">up</a> <a href=\"//x\">out</a>", "<a href=\"#top\">up</a> <g href=\"//x\">out</g>"),
            ("<a href=\"#top\" href=\"//x\">out</a>", "<g href=\"#top\" href=\"//x\">out</g>"),
            // an animation can give a link another address, so then no link stays
            ("<svg><a href=\"#t\"><animate attributeName=href to=//x /></a></svg>", "<svg><g href=\"#t\"><animate attributeName=href to=//x /></g></svg>"),
            // other names that only begin alike
            ("<article><abbr>a</abbr></article> <header>é < b</header>", "<article><abbr>a</abbr></article> <header>é < b</header>"),
        ] {
            assert_eq!(tame(a), b);
        }
        assert_eq!(tame("<"), "<");
        assert_eq!(tame("é</"), "é</");
        assert_eq!(tame("<linké"), "<linké");
    }

    #[test]
    fn paths_are_told_from_their_text() {
        for p in [r"\\127.0.0.1\s\x.md", "//h/s/x.md", r"\\?\C:\x.md", r"\\.\C:\x.md", r"\??\C:\x.md", r"/\h\s\x.md", "notes.txt:x.md", r"C:\a\n.txt:x.md", "file://h/x.md", "a\nb.md", "con.md", "sub/NUL.txt", "com1.md", "COM\u{b9}.md", "x/aux /y.md"] {
            assert!(bad_path(p).is_some(), "{:?}", p);
        }
        for p in ["a.md", "docs/plan.md", r"C:\work\a b\x.html", "console.md", "community.md", "../x.md", "é.md"] {
            assert!(bad_path(p).is_none(), "{:?}", p);
        }
    }

    fn setup() -> (PathBuf, Backend, String) {
        let base = std::env::temp_dir().join(format!("od-pages-{}", rand_hex(6)));
        let work = base.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let b = base.clone();
        let mut cfg = Config::load(&move |k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
            "QD_STATE" | "QD_SESSIONS" | "QD_CARDS" | "QD_WORKSPACE" | "QD_QWEN_FLAG" | "QD_AGENT_DIR" | "QD_CLAUDE_CONFIG" => Some(b.join(k).to_string_lossy().into()),
            "QD_LOCAL_ONLY_ROOTS" => Some(b.join("locked").to_string_lossy().into()),
            _ => None,
        });
        cfg.logs_dir = base.join("logs");
        let (be, _) = Shared::new(cfg);
        let pid = format!("p{}", rand_hex(6));
        be.lock().projects.recs.insert(pid.clone(), json!({"id": pid, "name": "Shop", "folder": work.to_string_lossy(), "architect": {"provider": "local", "id": "m"}, "sessions": [], "roster": [], "subs": []}));
        (base, be, pid)
    }
    fn publish(be: &Backend, pid: &str, v: Value) -> Result<String, String> {
        let r = be.page_publish(&crate::arch::ToolCtx::lead(be, pid, "s1"), &v);
        let t = str_of(&r, "text").to_string();
        if r["isError"] == json!(true) { Err(t) } else { Ok(t) }
    }
    fn files(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// a chat without a project has pages of its own: from its own folder only, no other chat adds to them or opens them, one in a
    /// folder that stays on this PC never goes to a phone, and they go with the chat
    #[test]
    fn a_chat_without_a_project_has_its_own_pages() {
        let (base, be, _) = setup();
        let (one, shut) = (base.join("one"), base.join("locked").join("two"));
        for d in [&one, &shut] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(one.join("a.html"), "<!doctype html><h1>A</h1>").unwrap();
        std::fs::write(base.join("out.html"), "<!doctype html><h1>Out</h1>").unwrap();
        let (c1, c2) = (one.to_string_lossy().into_owned(), shut.to_string_lossy().into_owned());
        let show = |sid: &str, cwd: &str, v: Value| be.page_of_chat(sid, cwd, &v).map(|a| a.text);
        let t = show("s1", &c1, json!({"title": "Plan", "file": "a.html"})).unwrap();
        assert!(t.starts_with("Published \"Plan\", version 1 (") && t.contains("card in this chat"), "{}", t);
        assert!(show("s1", &c1, json!({"title": "Plan", "file": "../out.html"})).is_err() && show("s1", "", json!({"title": "Plan", "file": "a.html"})).is_err());
        // the same title: a new version in this chat, a page of its own in another
        assert!(show("s1", &c1, json!({"title": "plan", "content": "# Words"})).unwrap().contains("version 2"));
        assert!(show("s2", &c2, json!({"title": "Plan", "content": "<h1>Two</h1><script>1</script>"})).unwrap().contains("version 1"));
        let (p1, p2) = (be.chat_page("s1", "", "PLAN").unwrap(), be.chat_page("s2", "", "Plan").unwrap());
        let (i1, i2) = (str_of(&p1, "id"), str_of(&p2, "id"));
        assert!(i1 != i2 && be.chat_page("s1", i2, "").is_none() && be.chat_page("s3", "", "Plan").is_none());
        assert_eq!((&p1["locked"], &p2["locked"]), (&json!(false), &json!(true)));
        // its card in the chat
        let mut e = json!({"name": "mcp__od__show_page", "text": t});
        name_page(&be.lock().projects.recs[crate::chats::PLAIN].clone(), &mut e);
        assert_eq!((str_of(&e["page"], "id"), e["page"]["n"].as_u64(), str_of(&e["page"], "kind")), (i1, Some(1), "html"));
        // a phone: with the chat it may see, never by the shared record's name alone, never what stays here
        let phone = |sid: &str, id: &str, n: u64| be.phone_page(crate::chats::PLAIN, &json!({"sid": sid, "id": id, "n": n}));
        assert!(phone("s1", i1, 1).is_ok_and(|v| str_of(&v, "text").contains("&lt;h1&gt;A")) && phone("s1", i1, 2).is_ok_and(|v| str_of(&v, "text").contains("Words")));
        for (sid, id) in [("", i1), ("s2", i1), ("s2", i2), ("s1", i2)] {
            assert!(phone(sid, id, 1).is_err(), "{} {}", sid, id);
        }
        // saved into the chat's folder; and gone with the chat
        assert!(str_of(&be.page_save(crate::chats::PLAIN, i1, 1).unwrap(), "note").contains("chat's folder") && one.join("page-Plan.html").is_file());
        be.chat_pages_forget("");
        assert!(be.chat_page("s1", i1, "").is_some());
        be.chat_pages_forget("s1");
        assert!(be.chat_page("s1", i1, "").is_none() && be.chat_page("s2", i2, "").is_some());
        assert_eq!(files(&dir(&be.cfg, crate::chats::PLAIN)).iter().filter(|f| f.starts_with(i1)).count(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_page_is_made_only_from_the_projects_own_open_files() {
        let (base, be, pid) = setup();
        let work = base.join("work");
        for d in [".git", "secrets", "docs", "docs.md"] {
            std::fs::create_dir_all(work.join(d)).unwrap();
        }
        for f in ["docs/a.md", ".git/x.md", "secrets/x.md", "api-token.txt", "id_rsa.txt"] {
            std::fs::write(work.join(f), "hello").unwrap();
        }
        std::fs::write(base.join("out.md"), "hello").unwrap();
        let file = |f: &str| publish(&be, &pid, json!({"title": "T", "file": f}));
        assert!(file("docs/a.md").is_ok());
        for f in [".git/x.md", ".GIT/x.md", "docs/../.git/x.md", "secrets/x.md", "api-token.txt", "id_rsa.txt", "docs.md", "../out.md", "docs/a.md:x.md", "none.md"] {
            assert!(file(f).is_err(), "{}", f);
        }
        // a path to another computer is refused without a call to it
        #[cfg(windows)]
        {
            let w = crate::util::tests::Witness::new();
            let _ = std::fs::canonicalize(&w.path);
            assert!(w.touched(), "the witness sees a file being looked at");
            for f in [w.path.clone(), w.path.replace('\\', "/"), format!(" {}", w.path)] {
                assert!(file(&f).is_err());
            }
            assert!(!w.touched());
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn versions_limits_and_files() {
        let (base, be, pid) = setup();
        // many calls at once with one new title: one page, every version its own
        std::thread::scope(|s| {
            for i in 0..12 {
                let (be, pid) = (&be, &pid);
                s.spawn(move || publish(be, pid, json!({"title": "Report", "content": format!("<!doctype html><script>{}</script>", i)})).unwrap());
            }
        });
        let pages = |be: &Backend| be.lock().projects.recs[&pid]["pages"].as_array().unwrap().clone();
        let pg = pages(&be);
        let mut ns: Vec<u64> = pg[0]["versions"].as_array().unwrap().iter().map(|v| v["n"].as_u64().unwrap()).collect();
        ns.sort();
        assert!(pg.len() == 1 && ns == (1..=12).collect::<Vec<u64>>(), "{:?}", ns);
        // Open: the wrapped page and the start of its window, which a test never starts
        let id = str_of(&pg[0], "id").to_string();
        let o = be.page_open(&pid, &id, 1).unwrap();
        let w = std::fs::read_to_string(str_of(&o, "file")).unwrap();
        let args: Vec<&str> = o["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(w.contains("Made by a model in <b>Shop</b>") && args[0].starts_with("--app=file:///") && args.contains(&"--host-resolver-rules=MAP * ~NOTFOUND"), "{:?}", args);
        assert!(!base.join("QD_STATE").join("pages-window").exists());
        // a version that is no longer kept leaves no file behind, not even the one it was opened from
        for i in 0..MAX_VERSIONS {
            publish(&be, &pid, json!({"title": "report", "content": format!("more {}", i)})).unwrap();
        }
        let d = dir(&be.cfg, &pid);
        assert_eq!(files(&d).len(), MAX_VERSIONS);
        assert!(files(&d.join("open")).is_empty(), "{:?}", files(&d.join("open")));
        // the project's total
        let at = pages(&be)[0]["versions"].as_array().unwrap().len() - 1;
        be.lock().projects.recs.get_mut(&pid).unwrap()["pages"][0]["versions"][at]["bytes"] = json!(MAX_TOTAL);
        assert!(publish(&be, &pid, json!({"title": "New", "content": "x"})).unwrap_err().contains("200 MB"));
        be.page_remove(&pid, &id).unwrap();
        assert!(files(&d).is_empty() && pages(&be).is_empty());
        // a long text is shown in part; the copy is whole
        let long = "é ".repeat(SHOWN);
        publish(&be, &pid, json!({"title": "Long", "content": long})).unwrap();
        let id = str_of(&pages(&be)[0], "id").to_string();
        let t = be.page_text(&pid, &id, 1).unwrap();
        assert!(t["more"] == json!(true) && str_of(&t, "text").len() <= SHOWN);
        be.page_save(&pid, &id, 1).unwrap();
        assert_eq!(std::fs::read_to_string(base.join("work").join("page-Long.md")).unwrap(), long);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_saved_page_is_never_the_bare_one() {
        let (base, be, pid) = setup();
        let html = "<!doctype html><link rel=preconnect href=//x><script>1</script>";
        publish(&be, &pid, json!({"title": "Chart", "content": html})).unwrap();
        let id = str_of(&be.lock().projects.recs[&pid]["pages"][0], "id").to_string();
        let r = be.page_save(&pid, &id, 1).unwrap();
        let got = std::fs::read_to_string(base.join("work").join("page-Chart.html")).unwrap();
        assert!(str_of(&r, "note").contains("not cut off from the internet") && got.contains("sandbox=\"allow-scripts\"") && got.contains("&lt;link"));
        // the same project in a folder that must stay on this PC
        let locked = base.join("locked").join("w");
        std::fs::create_dir_all(&locked).unwrap();
        be.lock().projects.recs.get_mut(&pid).unwrap()["folder"] = json!(locked.to_string_lossy());
        be.page_save(&pid, &id, 1).unwrap();
        let got = std::fs::read_to_string(locked.join("page-Chart.html")).unwrap();
        assert!(got.contains("sandbox=\"\"") && !got.contains("script-src") && !got.contains("&lt;link"));
        let _ = std::fs::remove_dir_all(base);
    }

    /// test\pagecheck\check.py opens these in a real browser, started the way the program starts it: jobs.json names the
    /// pages, start.json gets the browser and each page's start
    #[test]
    #[ignore]
    fn wraps_pages_for_the_browser_check() {
        let d = PathBuf::from(std::env::var("OD_WRAP").unwrap());
        let jobs: Value = serde_json::from_str(&std::fs::read_to_string(d.join("jobs.json")).unwrap()).unwrap();
        let mut out = vec![];
        for j in jobs.as_array().unwrap() {
            let name = str_of(j, "name");
            let page = std::fs::read_to_string(str_of(j, "page")).unwrap();
            let f = d.join(format!("{}.html", name));
            // "bare": the page alone, to see what the browser's start stops without the wrapper
            std::fs::write(&f, if j["bare"] == json!(true) { page } else { wrapped("the check", name, &page, j["locked"] == json!(true)) }).unwrap();
            let (profile, url) = (d.join(format!("profile-{}", name)), crate::pagewin::file_url(&f).unwrap());
            crate::pagewin::seed_profile(&profile, &url).unwrap();
            out.push(json!({"name": name, "file": f.to_string_lossy(), "args": crate::pagewin::start_args(&profile, &url)}));
        }
        let exe = crate::pagewin::find_browser().map(|p| p.to_string_lossy().into_owned());
        write_json(&d.join("start.json"), &json!({"exe": exe, "pages": out})).unwrap();
    }
}
