// The other pages: the team at work, the board, finished work and git, what waits for the owner, the times of a run, the settings.
use super::grid::*;
use super::pop::{Kind, Row};
use super::*;
use crate::steps;

/// a line of a page: what stands there, and whether the arrows stop at it
struct Put {
    line: Line,
    /// what the arrows choose: its number
    at: Option<usize>,
    /// what stands at the right end
    end: Line,
}
fn put(line: Line) -> Put {
    Put { line, at: None, end: vec![] }
}
fn stop(at: usize, line: Line, end: Line) -> Put {
    Put { line, at: Some(at), end }
}
fn t(x: impl Into<String>, c: [u8; 3]) -> Span {
    span(x, Style::fg(c))
}
fn pad(x: &str, w: usize) -> String {
    let x = cut(&one(x), w);
    let n = w.saturating_sub(width(&x));
    x + &" ".repeat(n)
}
/// a file by file change, as git writes it
pub fn diff(v: &Value, l: &Look) -> Vec<Line> {
    let mut o = vec![];
    for f in list(v, "files") {
        if !o.is_empty() {
            o.push(vec![]);
        }
        let path = s(f, "path");
        o.push(vec![span(path, Style::fg(l.text).bold()), t(format!("  +{}", f["plus"].as_u64().unwrap_or(0)), l.green), t(format!(" -{}", f["minus"].as_u64().unwrap_or(0)), l.red)]);
        let mut part: Vec<(char, String)> = vec![];
        for x in s(f, "text").lines() {
            if x.starts_with("diff --git") || x.starts_with("index ") || x.starts_with("--- ") || x.starts_with("+++ ") || x.starts_with("new file") || x.starts_with("deleted file") || x.starts_with("\\ ") {
                continue;
            }
            if x.starts_with("@@") {
                if !part.is_empty() {
                    part.push(('~', String::new()));
                }
                continue;
            }
            let k = x.chars().next().filter(|c| "+-".contains(*c)).unwrap_or(' ');
            part.push((k, x.get(1..).unwrap_or("").to_string()));
        }
        o.extend(chat::change_lines(path, &part, 98, l));
        if f["more"] == json!(true) {
            o.push(vec![t("  There is more. Vabrik's window shows all of it", l.muted)]);
        }
    }
    if o.is_empty() {
        o.push(vec![t("Nothing was changed", l.muted)]);
    }
    o
}
fn status_of(x: &str) -> &str {
    match x {
        "running" => "at work",
        "queued" => "waits its turn",
        "blocked" => "stuck",
        "review" => "to be looked at",
        x => x,
    }
}

impl App {
    /// the helpers of this project that are at work, or were last: role, chat, state, since when
    fn hands(&self) -> Vec<&Value> {
        self.rows.iter().filter(|r| r["project"].as_str() == self.pid.as_deref()).flat_map(|r| list(r, "subs")).collect()
    }
    fn hand(&self, role: &str) -> Option<&Value> {
        let l = self.hands();
        l.iter().rev().find(|x| s(x, "role").eq_ignore_ascii_case(role) && matches!(s(x, "status"), "running" | "working" | "waiting")).or_else(|| l.iter().rev().find(|x| s(x, "role").eq_ignore_ascii_case(role) && !s(x, "sid").is_empty())).copied()
    }
    /// the rows of the team: what it is called in a request, its name, the rest
    fn team(&self) -> Vec<(String, Value)> {
        let Some(p) = self.pages.get(&Tab::Team) else { return vec![] };
        let mut o = vec![("architect".to_string(), json!({"role": "architect", "model": p["architect"], "thinking": p["architect"]["thinking"], "about": "Talks with you, plans, and gives the work out.", "may": "plan"}))];
        if p["dispatcher"].is_object() {
            o.push(("dispatcher".into(), json!({"role": "dispatcher", "model": p["dispatcher"], "thinking": p["dispatcher"]["thinking"], "about": "Hands the tasks of a plan to the roles.", "may": "plan"})));
        }
        o.extend(list(p, "roles").iter().map(|r| (s(r, "role").to_string(), r.clone())));
        o
    }
    /// the helper whose work is looked into: its chat and its role
    pub(super) fn helper(&self) -> Option<(String, String)> {
        let l = self.team();
        let (role, _) = l.get(self.sel.get(&Tab::Team).copied().unwrap_or(0).min(l.len().max(1) - 1))?;
        if role == "architect" {
            let r = self.rows.iter().filter(|r| r["project"].as_str() == self.pid.as_deref()).max_by_key(|r| (at_work(r), r["updated"].as_u64()))?;
            return Some((s(r, "id").into(), role.clone()));
        }
        self.hand(role).map(|h| (s(h, "sid").to_string(), role.clone()))
    }
    pub(super) fn keys(&self) -> Vec<(&'static str, &'static str)> {
        let mut o = match self.tab {
            Tab::Team if self.pid.is_some() => vec![("Enter", "look into it"), ("m", "model"), ("e", "effort")],
            Tab::Board if self.pid.is_some() => vec![("Enter", "read"), ("n", "new task"), ("a", "a note to it")],
            Tab::Changes if self.pid.is_some() => vec![("Enter", "what changed"), ("a", "apply"), ("x", "throw away"), ("c", "commit"), ("p", "push"), ("r", "pull request")],
            Tab::You => vec![("y", "yes"), ("n", "no"), ("a", "always here"), ("e", "everything about it"), ("Enter", "open the chat")],
            Tab::Time if self.pid.is_some() => vec![("Left", "the run before"), ("Right", "the next")],
            Tab::Settings if self.sets.len() > 1 => vec![("Enter", "change"), ("Esc", "back")],
            Tab::Settings => vec![("Enter", "open or change")],
            _ => vec![("p", "choose a project")],
        };
        if !matches!(self.tab, Tab::Settings | Tab::Changes | Tab::You) && self.pid.is_some() {
            o.push(("p", "another project"));
        }
        o.push(("Tab", "next page"));
        if !(self.tab == Tab::Settings && self.sets.len() > 1) {
            o.push(("Esc", "chat"));
        }
        o
    }

    // ---------------------------------------------------------------- what stands on a page
    fn page(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        if matches!(self.tab, Tab::Team | Tab::Board | Tab::Changes | Tab::Time) {
            if self.pid.is_none() {
                return vec![put(vec![]), put(vec![t("This page belongs to a project.", l.text)]), put(vec![t("p chooses one. A new one is made with /project and a name.", l.muted)])];
            }
            if let Some(e) = self.failed.get(&self.tab) {
                return wrap(&[t(e, l.warn)], w, &[]).into_iter().map(put).collect();
            }
            if !self.pages.contains_key(&self.tab) {
                return vec![put(vec![t(format!("{} One moment", chat::turning(self.began)), l.muted)])];
            }
        }
        match self.tab {
            Tab::Team => self.page_team(w),
            Tab::Board => self.page_board(w),
            Tab::Changes => self.page_changes(w),
            Tab::You => self.page_you(w),
            Tab::Time => self.page_time(w),
            Tab::Settings => self.page_settings(w),
            Tab::Chat => vec![],
        }
    }
    fn page_team(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        let team = self.team();
        let (a, b) = (team.iter().map(|x| width(&x.0)).max().unwrap_or(8).clamp(9, 18), team.iter().map(|x| width(s(&x.1["model"], "label").trim_start_matches("Claude "))).max().unwrap_or(8).clamp(8, 26));
        let mut o = vec![put(vec![t(format!("  {}  {}  {}  ", pad("Role", a), pad("Model", b), pad("Effort", 7)), l.muted), t("Now", l.muted)])];
        for (i, (role, r)) in team.iter().enumerate() {
            let h = if role == "architect" { None } else { self.hand(role) };
            let arch = role == "architect" && self.rows.iter().any(|r| r["project"].as_str() == self.pid.as_deref() && s(r, "status") == "working");
            let st = h.map(|h| s(h, "status")).unwrap_or("");
            let live = arch || matches!(st, "running" | "working");
            let waits = matches!(st, "waiting" | "queued");
            let now = if live && !h.map(|h| s(h, "task")).unwrap_or("").is_empty() { one(s(h.unwrap(), "task")) } else if live { "at work".into() } else if st == "waiting" { "waits for you".into() } else if st == "queued" { "waits its turn".into() } else if !s(&r["model"], "note").is_empty() { s(&r["model"], "note").to_string() } else { "free".into() };
            let time = h.filter(|_| live || waits).and_then(|h| h["since"].as_u64()).map(|x| long(now_ms().saturating_sub(x))).unwrap_or_default();
            let col = if live { l.blue } else if st == "waiting" { l.wait } else { l.muted };
            let effort = Some(s(r, "thinking")).filter(|x| *x != "off").unwrap_or("");
            let room = w.saturating_sub(a + b + 7 + 8 + width(&time) + 3);
            o.push(stop(i, vec![span(if live { "● " } else { "○ " }, Style::fg(col)), span(pad(role, a), Style::fg(l.text).bold()), t(format!("  {}  ", pad(s(&r["model"], "label").trim_start_matches("Claude "), b)), l.text), t(pad(effort, 7), l.muted), t(format!("  {}", cut(&now, room)), if live { l.text } else { col })], vec![t(time, l.muted)]));
        }
        o.push(put(vec![]));
        let i = self.sel.get(&Tab::Team).copied().unwrap_or(0).min(team.len().max(1) - 1);
        let Some((role, r)) = team.get(i) else { return o };
        o.push(put(vec![t("─".repeat(w), l.line)]));
        let may = match s(r, "may") {
            "write" => "It writes in a copy of the folder",
            "test" => "It runs tests and commands, and changes no file",
            "read" => "It reads, and changes nothing",
            _ => "",
        };
        let mut head = vec![span(role.clone(), Style::fg(l.text).bold())];
        if !may.is_empty() {
            head.push(t(format!("  {}", may), l.muted));
        }
        o.push(put(head));
        o.extend(wrap(&[t(one(s(r, "about")), l.muted)], w, &[]).into_iter().take(3).map(put));
        // what it does at the moment, its last steps
        if let Some(p) = &self.peek {
            o.push(put(vec![]));
            let mut lines: Vec<Line> = vec![];
            for x in p.items.iter().rev().take(14).collect::<Vec<_>>().into_iter().rev() {
                match x {
                    Item::Step { did, done, .. } => {
                        let (m, c) = if !*done { (chat::turning(self.began), l.blue) } else if did.failed { ("!", l.warn) } else { ("✓", l.green) };
                        lines.push(vec![t(format!("{} ", m), c), t(cut(&steps::say(std::slice::from_ref(did), !*done).replace('\u{1f}', ", "), w - 4), if *done { l.muted } else { l.text })]);
                    }
                    Item::Text { text, .. } if !text.trim().is_empty() => lines.extend(md::lay(text, w, l).into_iter().take(8)),
                    Item::Notice { text, bad } => lines.push(vec![t(cut(&one(text), w), if *bad { l.red } else { l.muted })]),
                    _ => {}
                }
            }
            o.extend(lines.into_iter().map(put));
        }
        o
    }
    fn tasks(&self) -> Vec<Value> {
        let order = ["running", "review", "blocked", "queued", "planned", "failed", "refused", "done"];
        let mut v: Vec<Value> = self.pages.get(&Tab::Board).map(|p| list(p, "tasks").to_vec()).unwrap_or_default();
        v.sort_by_key(|x| order.iter().position(|o| *o == s(x, "status")).unwrap_or(9));
        v
    }
    fn page_board(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        let tasks = self.tasks();
        if tasks.is_empty() {
            return vec![put(vec![]), put(vec![t("The board is empty.", l.text)]), put(vec![t("n writes a task on it. The architect puts its own here too.", l.muted)])];
        }
        let (mut o, mut was) = (vec![], "");
        for (i, x) in tasks.iter().enumerate() {
            let st = s(x, "status");
            if st != was {
                if !was.is_empty() {
                    o.push(put(vec![]));
                }
                let n = tasks.iter().filter(|y| s(y, "status") == st).count();
                let c = match st {
                    "running" => l.blue,
                    "done" => l.green,
                    "failed" | "refused" | "blocked" => l.warn,
                    _ => l.muted,
                };
                let mut name = status_of(st).to_string();
                name[..1].make_ascii_uppercase();
                o.push(put(vec![span(name, Style::fg(c).bold()), t(format!("  {}", n), l.muted)]));
                was = st;
            }
            let owner = cut(s(x, "owner"), 16);
            o.push(stop(i, vec![t("  ", l.text), t(cut(&one(s(x, "title")), w.saturating_sub(width(&owner) + 14)), if st == "done" { l.muted } else { l.text })], vec![t(owner, l.muted), t(format!("  {}", ago(x["updated"].as_u64().unwrap_or(0))), l.line)]));
        }
        o
    }
    fn page_changes(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        let p = &self.pages[&Tab::Changes];
        let mut o = vec![];
        if let g @ Value::Object(_) = &p["git"] {
            let mut line = vec![t("On ", l.muted), span(one(s(g, "branch")), Style::fg(l.text).bold())];
            let n = g["changed"].as_u64().unwrap_or(0);
            line.push(t(if n == 0 { "  everything is committed".to_string() } else { format!("  {} changed, not committed", if n == 1 { "1 file".into() } else { format!("{} files", n) }) }, if n == 0 { l.muted } else { l.warn }));
            if let Some(a) = g["ahead"].as_u64().filter(|a| *a > 0) {
                line.push(t(format!("  {} to push", if a == 1 { "1 commit".into() } else { format!("{} commits", a) }), l.accent));
            }
            o.push(put(line));
            o.push(put(vec![]));
        }
        let work = list(p, "list");
        if work.is_empty() {
            o.push(put(vec![t("No finished work of the team waits here.", l.muted)]));
        }
        for (i, x) in work.iter().enumerate() {
            let (say, c) = match s(x, "state") {
                "applied" => ("applied", l.muted),
                "testing" => ("being tested", l.blue),
                "failed" => ("did not pass", l.red),
                "ready" if x["canApply"] == json!(true) => ("ready to apply", l.green),
                "ready" => ("not yet", l.warn),
                x => (x, l.muted),
            };
            let end = vec![t(format!("+{}", x["plus"].as_u64().unwrap_or(0)), l.green), t(format!(" -{}  ", x["minus"].as_u64().unwrap_or(0)), l.red), t(pad(say, 14), c)];
            o.push(stop(i, vec![t(cut(&one(s(x, "title")), w.saturating_sub(48)), if s(x, "state") == "applied" { l.muted } else { l.text }), t(format!("  {}", cut(s(x, "role"), 14)), l.muted)], end));
            if self.sel.get(&Tab::Changes).copied().unwrap_or(0) == i && !s(x, "why").is_empty() {
                o.extend(wrap(&[t("  ", l.text), t(one(s(x, "why")), l.warn)], w, &[t("  ", l.text)]).into_iter().map(put));
            }
        }
        let pulls = list(p, "pulls");
        if !pulls.is_empty() {
            o.push(put(vec![]));
            o.push(put(vec![span("Pull requests", Style::fg(l.text).bold())]));
            for (i, x) in pulls.iter().enumerate() {
                let n = x["number"].as_u64().map(|n| format!("{} ", n)).unwrap_or_default();
                o.push(stop(work.len() + i, vec![t(n, l.muted), t(cut(&one(s(x, "title")), w.saturating_sub(30)), l.text)], vec![t(pad(s(x, "state"), 14), if s(x, "state") == "merged" { l.green } else { l.muted })]));
            }
        }
        o
    }
    /// what waits for the owner, then what is new: kind and the thing itself
    /// the lines of a page that the bar goes through, by what they are about
    pub(super) fn names(&self, tab: Tab) -> Vec<String> {
        let of = |x: &Value, k: &[&str]| k.iter().map(|k| s(x, k)).collect::<Vec<_>>().join("\u{1f}");
        match tab {
            Tab::You => self.yours().iter().map(|x| format!("{}{}", x.0, of(&x.1, &["reqId", "id"]))).collect(),
            Tab::Board => self.tasks().iter().map(|x| of(x, &["id"])).collect(),
            Tab::Changes => self.pages.get(&tab).map(|p| list(p, "list").iter().chain(list(p, "pulls")).map(|x| of(x, &["id", "url"])).collect()).unwrap_or_default(),
            Tab::Settings => self.lines_of().iter().map(|x| of(x, &["key", "page", "t"])).collect(),
            _ => vec![],
        }
    }
    pub(super) fn yours(&self) -> Vec<(char, Value)> {
        let mut o: Vec<(char, Value)> = self.cards().into_iter().map(|c| ('c', c.clone())).collect();
        o.extend(list(&self.needs, "escalations").iter().map(|e| ('e', e.clone())));
        o.extend(self.rows.iter().filter(|r| r["unread"].is_object() && s(r, "status") != "waiting").map(|r| ('n', r.clone())));
        o
    }
    /// the answers of a model's question in one line, each with its number
    fn choices_line(&self, x: &Value) -> String {
        let i = &x["input"];
        let l = list(i, "choices").iter().enumerate().map(|(n, c)| {
            let on = if i["several"] != json!(true) { "" } else if self.ticked.contains(&(n as u64)) { "[x] " } else { "[ ] " };
            format!("{} {}{}", n + 1, on, one(s(c, "label")))
        });
        l.chain(["d you decide".to_string(), "Enter opens the chat".to_string()]).collect::<Vec<_>>().join("   ")
    }
    fn page_you(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        let (mut o, mut was) = (vec![], ' ');
        for (i, (k, x)) in self.yours().iter().enumerate() {
            let head = |a: &str, c| put(vec![span(a, Style::fg(c).bold())]);
            if *k != was {
                if was != ' ' && !(was == 'c' && *k == 'e') {
                    o.push(put(vec![]));
                }
                if *k == 'n' {
                    o.push(head("Done since you looked", l.text));
                } else if was == ' ' {
                    o.push(head("Waits for you", l.wait));
                }
                was = *k;
            }
            match k {
                'c' => {
                    let wh = if s(x, "projectName").is_empty() { self.row(s(x, "sid")).map(|r| one(s(r, "title"))).unwrap_or_default() } else { format!("{}, {}", s(x, "projectName"), s(x, "role")) };
                    let says = crate::doing::says(&x["input"]);
                    let what = if s(x, "tool") == "schedule" { "Plan a task for later".into() } else if s(x, "tool") == "skill" { "Save a skill".into() } else if s(x, "tool") == "swarm" { "Start a big round".into() } else if s(x, "tool") == "team_plan" { "Work with this team".into() } else if s(x, "tool") == "apps" { format!("Do something in {}", x["input"]["app"].as_str().unwrap_or("a connected service")) } else if s(x, "tool") == "screen" { "Use this PC".into() } else if says.is_empty() { steps::say(&[steps::Did::of(s(x, "tool"), &x["input"])], true).replace('\u{1f}', ", ") } else { says };
                    o.push(stop(i, vec![t("  ", l.text), t(cut(&one(&what), w / 2), l.text), t(format!("  {}", cut(&wh, w / 3)), l.muted)], vec![t(x["at"].as_u64().map(ago).unwrap_or_default(), l.line)]));
                    let under = if s(x, "tool") == "ask_owner" { self.choices_line(x) } else { one(s(x, "what")) };
                    o.push(put(vec![t(format!("    {}", cut(&under, w.saturating_sub(5))), l.muted)]));
                    for y in list(x, "warn").iter().filter_map(Value::as_str).take(2) {
                        o.push(put(vec![t(format!("    Look closely: {}", cut(&one(y), w.saturating_sub(20))), l.warn)]));
                    }
                }
                'e' => {
                    o.push(stop(i, vec![t("  ", l.text), t(cut(&one(s(x, "text")), w.saturating_sub(16)), l.text)], vec![t(ago(x["at"].as_u64().unwrap_or(0)), l.line)]));
                    o.push(put(vec![t(format!("    {}, {}", s(x, "projectName"), if s(x, "kind") == "checkin" { "can be tried. Enter says what you think of it" } else { "Enter answers it" }), l.muted)]));
                }
                _ => {
                    let wh = Some(s(x, "projectName")).filter(|x| !x.is_empty()).map(|p| format!("  {}", p)).unwrap_or_default();
                    o.push(stop(i, vec![t("  ● ", l.green), t(cut(&one(s(x, "title")), w.saturating_sub(40)), l.text), t(cut(&wh, 24), l.muted)], vec![t(ago(x["updated"].as_u64().unwrap_or(0)), l.line)]));
                }
            }
        }
        if o.is_empty() {
            o = vec![put(vec![]), put(vec![t("Nothing waits for you.", l.text)])];
        }
        let hidden = self.needs["hidden"].as_u64().unwrap_or(0);
        if hidden > 0 {
            o.push(put(vec![]));
            o.push(put(vec![t(format!("{} more in projects that are shown only in Vabrik's window", hidden), l.muted)]));
        }
        o
    }
    fn page_time(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        let p = &self.pages[&Tab::Time];
        let end = p["tEnd"].as_f64().unwrap_or(0.0).max(1.0);
        let lanes = list(p, "lanes");
        if lanes.is_empty() {
            return vec![put(vec![]), put(vec![t("There is no run of the team yet.", l.text)]), put(vec![t("When the architect gives work out, this page shows who worked when.", l.muted)])];
        }
        let mut o = vec![put(vec![span(format!("Run {} of {}", p["nth"].as_u64().unwrap_or(1), p["runs"].as_u64().unwrap_or(1)), Style::fg(l.text).bold()), t(format!("  {}{}", long((end * 1000.0) as u64), if p["live"] == json!(true) { ", still going" } else { "" }), l.muted)]), put(vec![])];
        let a = lanes.iter().filter(|x| x["sys"] != json!(true)).map(|x| width(s(x, "role"))).max().unwrap_or(8).clamp(8, 16);
        let n = w.saturating_sub(a + 2 + 9).max(10);
        let mut seen: Vec<(&str, [u8; 3])> = vec![];
        for x in lanes {
            let mut cells: Vec<Option<[u8; 3]>> = vec![None; n];
            // (what the local model server holds is not work)
            if x["sys"] == json!(true) || s(x, "role") == "model server" {
                continue;
            }
            let mut on: Vec<(f64, f64)> = vec![];
            // (they come newest first)
            for sp in list(x, "spans").iter().rev() {
                let (t0, t1) = (sp[0].as_f64().unwrap_or(0.0), if sp[3] == json!(true) { end } else { sp[1].as_f64().unwrap_or(0.0) });
                let (name, c) = match sp[2].as_str().unwrap_or("") {
                    k if k.contains("wait") || k.contains("card") || k.contains("own") => ("waits for you", l.wait),
                    k if k.contains("queue") => ("waits its turn", l.line),
                    k if k.contains("test") => ("tests", l.green),
                    k if k.contains("tool") => ("uses a tool", l.accent2),
                    _ => ("works", l.accent),
                };
                if !seen.iter().any(|s| s.0 == name) {
                    seen.push((name, c));
                }
                if name != "waits its turn" {
                    on.push((t0, t1));
                }
                let (i, j) = ((t0 / end * n as f64) as usize, ((t1 / end * n as f64).ceil() as usize).max((t0 / end * n as f64) as usize + 1));
                cells[i.min(n - 1)..j.min(n).max(i.min(n - 1))].iter_mut().for_each(|x| *x = Some(c));
            }
            // (what overlaps, a card in the middle of its work, counts once)
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let busy = on.iter().fold((0.0, 0.0f64), |(sum, till), (a, b)| (sum + (b - a.max(till)).max(0.0), till.max(*b))).0;
            let mut line = vec![span(pad(s(x, "role"), a), Style::fg(l.text)), t("  ", l.text)];
            for c in cells {
                line.push(match c {
                    Some(c) => t("▄", c),
                    None => t("·", l.line),
                });
            }
            o.push(Put { line, at: None, end: vec![t(long((busy * 1000.0) as u64), l.muted)] });
            o.push(put(vec![t(format!("{}  {}", " ".repeat(a), cut(s(x, "model"), 40)), l.line)]));
        }
        o.push(put(vec![]));
        o.push(put(seen.into_iter().flat_map(|(n, c)| [t("▄ ", c), t(format!("{}   ", n), l.muted)]).collect()));
        o
    }
    /// the lines of the open settings page that can be chosen, cards taken apart
    pub(super) fn items(&self) -> Vec<Value> {
        let mut o = vec![];
        for x in list(&self.set, "items") {
            if s(x, "k") == "card" {
                o.extend(list(x, "items").iter().cloned());
                o.push(json!({"k": "gap"}));
            } else if s(x, "k") == "diff" {
                // (line by line: each can be chosen)
                let l = crate::lines::rows(s(x, "diff"));
                let more = l.len() > 1500;
                o.extend(l.into_iter().take(1500).map(|r| json!({"k": "code", "sign": r.kind.to_string(), "no": r.no, "t": r.text, "key": crate::lines::key(&r), "path": x["path"]})));
                if more {
                    o.push(json!({"k": "note", "t": "There is more. Vabrik's window shows all of it"}));
                }
            } else {
                o.push(x.clone());
            }
        }
        o
    }
    fn page_settings(&self, w: usize) -> Vec<Put> {
        let l = &self.look;
        if self.set.is_null() {
            return vec![put(vec![t(format!("{} One moment", chat::turning(self.began)), l.muted)])];
        }
        let mut o = vec![];
        let title = s(&self.set, "title");
        o.push(put(vec![span(if title.is_empty() { "Settings" } else { title }.to_string(), Style::fg(l.accent).bold())]));
        o.push(put(vec![]));
        let mut n = 0;
        let mut gap = true;
        for x in self.items() {
            let say = one(s(&x, "say"));
            let tt = one(s(&x, "t"));
            let mut one_of = |line: Line, end: Line, o: &mut Vec<Put>| {
                o.push(stop(n, line, end));
                n += 1;
            };
            match s(&x, "k") {
                "head" => {
                    if !gap {
                        o.push(put(vec![]));
                    }
                    o.push(put(vec![span(tt, Style::fg(l.text).bold())]));
                }
                "gap" => o.push(put(vec![])),
                "code" => {
                    let k = s(&x, "sign").chars().next().unwrap_or(' ');
                    let mut line = vec![t(format!("{:>5} ", x["no"].as_u64().filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default()), l.line)];
                    line.extend(chat::change_lines(s(&x, "path"), &[(k, s(&x, "t").to_string())], w.saturating_sub(6), l).into_iter().flatten());
                    if k == '~' { o.push(put(line)) } else { one_of(line, vec![], &mut o) }
                }
                "note" => o.extend(md::lay(s(&x, "t"), w, l).into_iter().map(|y| put(y.into_iter().map(|z| if s(&x, "tone") == "warn" { span(z.t, Style { fg: Some(l.warn), ..z.s }) } else { z }).collect()))),
                "switch" => {
                    let on = x["on"] == json!(true);
                    one_of(vec![t(tt, l.text)], vec![span(if on { "on" } else { "off" }, if on { Style::fg(l.green).bold() } else { Style::fg(l.muted) })], &mut o);
                }
                "go" => one_of(vec![t(tt, l.text)], vec![t(format!("{} ›", cut(&one(s(&x, "end")), w / 2)), l.muted)], &mut o),
                "pick" => {
                    let now = list(&x, "options").iter().find(|y| y["v"] == x["value"]).map(|y| s(y, "t").to_string()).unwrap_or_default();
                    one_of(vec![t(tt, l.text)], vec![t(cut(&one(&now), w / 2), l.accent)], &mut o)
                }
                "words" => {
                    let v = one(s(&x, "value"));
                    one_of(vec![t(tt, l.text)], vec![t(if v.is_empty() { "nothing yet".into() } else { cut(&v, w / 2) }, if v.is_empty() { l.line } else { l.accent })], &mut o)
                }
                "do" => one_of(vec![t(tt, if x["sure"] == json!(true) { l.warn } else { l.accent })], vec![], &mut o),
                "line" => {
                    let end = vec![t(cut(&one(s(&x, "end")), w / 2), l.muted)];
                    if x["act"].is_object() || !s(&x, "key").is_empty() { one_of(vec![t(tt, l.text)], end, &mut o) } else { o.push(Put { line: vec![t(tt, l.text)], at: None, end }) }
                }
                _ => {}
            }
            if !say.is_empty() {
                o.extend(wrap(&[t("  ", l.text), t(say, l.muted)], w.min(96), &[t("  ", l.text)]).into_iter().map(put));
            }
            gap = matches!(s(&x, "k"), "gap" | "head");
        }
        o
    }

    pub(super) fn draw_view(&mut self, g: &mut Grid) {
        let w = (g.w - 4).min(120);
        let l = self.look.clone();
        let lines = self.page(w);
        let (y0, high) = (3, g.h.saturating_sub(5));
        let most = lines.iter().filter_map(|p| p.at).max();
        let tab = self.tab;
        // (the choice stays on something that is there)
        let sel = self.sel.entry(tab).or_insert(0);
        *sel = (*sel).min(most.unwrap_or(0));
        let sel = *sel;
        let at = lines.iter().position(|p| p.at == Some(sel)).unwrap_or(0);
        // (what belongs to the chosen line stays in sight with it, and so does the head of the page)
        let last = lines.iter().enumerate().skip(at + 1).find(|(_, p)| p.at.is_some()).map_or(lines.len(), |x| x.0).min(at + high.max(1)) - 1;
        let from = self.from.entry(tab).or_insert(0);
        if most.is_none() {
            *from = (*from + sel).min(lines.len().saturating_sub(high));
        } else {
            if last.max(at) >= *from + high {
                *from = (last.max(at) + 1).saturating_sub(high).min(at);
            }
            if at < *from + 1 {
                *from = at.saturating_sub(1);
            }
            if sel == 0 && at < high {
                *from = 0;
            }
        }
        let from = (*from).min(lines.len().saturating_sub(high));
        self.from.insert(tab, from);
        for (i, p) in lines.iter().enumerate().skip(from).take(high) {
            let y = y0 + i - from;
            if p.at == Some(sel) && most.is_some() {
                g.restyle(1, y, w + 2, |s| s.on(l.chosen));
            }
            let e = line_width(&p.end);
            let x = g.line(2, y, 2 + w.saturating_sub(if e > 0 { e + 1 } else { 0 }), &p.line);
            let _ = x;
            if e > 0 {
                g.line(2 + w - e.min(w), y, 2 + w, &p.end);
            }
            if let Some(n) = p.at {
                self.hits.push(Hit { x: 0, y, w: g.w, h: 1, act: Act::Row(n) });
            }
        }
        if lines.len() > from + high {
            g.put(2, y0 + high, &format!("{} more lines below", lines.len() - from - high), Style::fg(l.line));
        }
    }

    // ---------------------------------------------------------------- keys on a page
    pub(super) fn view_key(&mut self, k: Key, m: Mods) {
        let i = self.sel.get(&self.tab).copied().unwrap_or(0);
        let pid = self.pid.clone().unwrap_or_default();
        // (the line that this letter was meant for is gone, and another one came under the bar)
        if matches!(k, Key::Char(_) | Key::Enter) && self.moved.is_some_and(|t| t.elapsed() < super::MOMENT) {
            return;
        }
        match k {
            Key::Up => return self.move_sel(-1),
            Key::Down => return self.move_sel(1),
            Key::PageUp => return self.move_sel(-10),
            Key::PageDown => return self.move_sel(10),
            Key::Home => return self.move_sel(-100_000),
            Key::End => return self.move_sel(100_000),
            Key::Tab => {
                let at = TABS.iter().position(|t| t.0 == self.tab).unwrap();
                let n = TABS.len();
                return self.go(TABS[if m.shift { (at + n - 1) % n } else { (at + 1) % n }].0);
            }
            Key::Esc if self.tab == Tab::Settings && self.sets.len() > 1 => {
                self.sets.pop();
                self.set = Value::Null;
                self.sel.remove(&Tab::Settings);
                return self.load_tab();
            }
            Key::Esc => return self.go(Tab::Chat),
            Key::Char('p') if m.ctrl => return self.pick_chat(),
            Key::Char('n') if m.ctrl => return self.new_chat(),
            Key::Char('?') => return self.pop.push(Pop::written("Keys", HELP)),
            Key::Char('p') if matches!(self.tab, Tab::Team | Tab::Board | Tab::Time) || pid.is_empty() && self.tab == Tab::Changes => return self.pick_project(),
            // (a word begins a message, wherever one is)
            Key::Char('/') => {
                self.tab = Tab::Chat;
                return self.key(k, m);
            }
            _ => {}
        }
        match self.tab {
            Tab::Team => {
                let team = self.team();
                let Some((role, r)) = team.get(i) else { return };
                match k {
                    Key::Enter => match self.helper().filter(|h| !h.0.is_empty()) {
                        Some((sid, _)) => self.open_chat(&sid),
                        None => self.say("It has not worked in this project yet", false),
                    },
                    Key::Char('m') if role != "dispatcher" => self.pick_model(Some(&role.clone())),
                    Key::Char('e') if role != "dispatcher" => {
                        let l = list(&r["model"], "levels").iter().filter_map(|x| x.as_str().map(String::from)).collect();
                        let now = s(r, "thinking").to_string();
                        self.pick_effort(Some((&role.clone(), l, now)));
                    }
                    Key::Char('m' | 'e') => self.say("The dispatcher's model is chosen in Vabrik's window", false),
                    _ => {}
                }
            }
            Tab::Board => match k {
                Key::Enter => {
                    if let Some(x) = self.tasks().get(i) {
                        let mut t = format!("{}{}\n", status_of(s(x, "status")), if s(x, "owner").is_empty() { String::new() } else { format!(", {}", s(x, "owner")) });
                        for (n, k) in [("What came of it", "report"), ("Last note", "note")] {
                            if !s(x, k).trim().is_empty() {
                                t += &format!("\n## {}\n{}\n", n, s(x, k));
                            }
                        }
                        self.pop.push(Pop::written(s(x, "title"), &t));
                    }
                }
                Key::Char('n') if !pid.is_empty() => self.pop.push(Pop::words("A task for the board", "The architect sees it at its next turn.", "", "tab:Board", "board_add", json!({"pid": pid}), "title")),
                Key::Char('a') if !pid.is_empty() => {
                    if let Some(x) = self.tasks().get(i) {
                        self.pop.push(Pop::words(&format!("A note to: {}", s(x, "title")), "", "", "tab:Board", "board_note", json!({"pid": pid, "id": x["id"]}), "text"));
                    }
                }
                _ => {}
            },
            Tab::Changes => {
                let p = self.pages.get(&Tab::Changes).cloned().unwrap_or_default();
                let one_of = list(&p, "list").get(i).cloned();
                let work = |what: &str, id: &Value| json!({"pid": pid, "id": id, "do": what});
                // (one letter changes the folder, or sends something out: it asks first)
                let sure = |a: &mut Self, t: &str, yes: &str, req: Value| a.pop.push(Pop::ask(t, yes, "do", "work_do", req));
                let name = |x: &Value| cut(&one(s(x, "title")), 80);
                match (k, one_of) {
                    (Key::Enter, Some(x)) => self.ask(&format!("diff:{}", one(s(&x, "title")).replace(':', "")), "work_diff", json!({"pid": pid, "id": x["id"]})),
                    (Key::Enter, None) => {
                        if let Some(x) = list(&p, "pulls").get(i.saturating_sub(list(&p, "list").len())) {
                            let u = s(x, "url").to_string();
                            self.say(&format!("{} (copied)", u), false);
                            self.copy = Some(u);
                        }
                    }
                    (Key::Char('a'), Some(x)) if x["canApply"] == json!(true) => sure(self, &format!("Put \"{}\" into the folder?", name(&x)), "Apply it", work("apply", &x["id"])),
                    (Key::Char('a'), Some(x)) => self.say(if s(&x, "why").is_empty() { "This is in the folder already" } else { s(&x, "why") }, false),
                    (Key::Char('x'), Some(x)) => sure(self, &format!("Reject \"{}\"? It does not go into the folder.", name(&x)), "Reject it", work("reject", &x["id"])),
                    (Key::Char('r'), Some(x)) if x["canPull"] == json!(true) => sure(self, &format!("Open a pull request for \"{}\"? The work leaves this PC.", name(&x)), "Open it", work("pull_request", &x["id"])),
                    (Key::Char('r'), Some(_)) => self.say("This cannot go out as a pull request now. It has to pass its tests, and the folder needs a place on GitHub or the like", false),
                    (Key::Char('c'), _) if p["git"].is_object() => self.pop.push(Pop::words("Commit what is in the folder", "A few words on what changed.", "", "do", "work_do", json!({"pid": pid, "do": "commit"}), "text")),
                    (Key::Char('p'), _) if p["git"].is_object() => sure(self, "Push this folder? What is committed leaves this PC.", "Push it", json!({"pid": pid, "do": "push"})),
                    (Key::Char('c' | 'p'), _) => self.say("This folder is not under git", false),
                    _ => {}
                }
            }
            Tab::You => {
                let Some((kind, x)) = self.yours().get(i).cloned() else { return };
                match (k, kind) {
                    (Key::Enter, 'e') => self.pop.push(Pop::words("Your answer", s(&x, "text"), "", "do", "escalation_answer", json!({"pid": x["pid"], "eid": x["id"], "rev": x["rev"]}), "text")),
                    (Key::Enter, 'c') => self.open_chat(&s(&x, "sid").to_string()),
                    (Key::Enter, _) => self.open_chat(&s(&x, "id").to_string()),
                    (Key::Char(_), 'c') if !self.meant() => {}
                    (Key::Char(c), 'c') if !m.ctrl => drop(self.card_key(&x, c.to_ascii_lowercase())),
                    _ => {}
                }
            }
            Tab::Time => {
                let p = self.pages.get(&Tab::Time).cloned().unwrap_or_default();
                let (n, all) = (p["nth"].as_u64().unwrap_or(1), p["runs"].as_u64().unwrap_or(1));
                match k {
                    Key::Left if n > 1 => self.run = n - 1,
                    // (0 is the newest, also when another one begins)
                    Key::Right if n < all => self.run = if n + 1 == all { 0 } else { n + 1 },
                    _ => return,
                }
                self.load_tab();
            }
            Tab::Settings => {
                if matches!(k, Key::Enter | Key::Char(' ' | 'y')) {
                    self.change(i);
                }
            }
            Tab::Chat => {}
        }
    }
    pub(super) fn set_do(&mut self, key: &str, v: Value) {
        let (page, pid) = self.sets.last().cloned().unwrap_or_default();
        self.ask("setdo", "set_do", json!({"page": page, "pid": pid, "key": key, "value": v}));
    }
    /// the lines of the settings that Enter does something with
    fn lines_of(&self) -> Vec<Value> {
        self.items().into_iter().filter(|x| matches!(s(x, "k"), "switch" | "go" | "pick" | "words" | "do") || s(x, "k") == "code" && s(x, "sign") != "~" || s(x, "k") == "line" && (x["act"].is_object() || !s(x, "key").is_empty())).collect()
    }
    /// Enter on a line of the settings
    fn change(&mut self, i: usize) {
        let Some(x) = self.lines_of().into_iter().nth(i) else { return };
        let (page, pid) = self.sets.last().cloned().unwrap_or_default();
        let key = s(&x, "key").to_string();
        let title = one(s(&x, "t"));
        let sure = |v: Value| json!({"page": page, "pid": pid, "key": key, "value": v});
        match s(&x, "k") {
            "switch" => self.set_do(&key, json!(x["on"] != json!(true))),
            "go" => {
                let to = s(&x, "page").to_string();
                let pid = x["pid"].as_str().map(String::from).unwrap_or(pid);
                self.sets.push((to, pid));
                self.set = Value::Null;
                self.sel.remove(&Tab::Settings);
                self.from.remove(&Tab::Settings);
                self.load_tab();
            }
            "pick" => {
                let rows = list(&x, "options").iter().map(|o| Row::new(s(o, "t"), String::new(), one(s(o, "say")), o["v"].clone())).collect();
                self.pop.push(Pop::list_of(&title, Kind::Set, &key, rows).at(&x["value"]));
            }
            "words" => {
                let mut r = sure(Value::Null);
                r["value"] = json!("");
                self.pop.push(Pop::words(&title, &one(s(&x, "say")), s(&x, "value"), "setdo", "set_do", r, "value"));
            }
            "code" => {
                let r = sure(json!(""));
                self.pop.push(Pop::words(&format!("Line {}", x["no"]), &one(s(&x, "t")), "", "setdo", "set_do", r, "value"));
            }
            "do" if x["sure"] == json!(true) => self.pop.push(Pop::ask(&format!("{}?", title), "Yes", "setdo", "set_do", sure(Value::Null))),
            "do" => self.set_do(&key, Value::Null),
            _ => {
                let a = &x["act"];
                let key = if a.is_object() { s(a, "key").to_string() } else { key };
                self.set_do(&key, a["value"].clone());
            }
        }
    }
}
