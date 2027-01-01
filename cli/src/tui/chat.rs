// The chat page: what was said, what was done in between as quiet lines, who of the team is at work, the card that waits, and the box
// to write in.
use super::grid::*;
use super::*;
use crate::steps::{self, Did};
use std::hash::{Hash, Hasher};

/// so many columns are read well
const WIDE: usize = 104;
/// lines of a change or of a command's answer before "more"
const SOME: usize = 12;

fn blank() -> Line {
    vec![]
}
fn indent(l: Line, n: usize) -> Line {
    let mut o = vec![span(" ".repeat(n), Style::default())];
    o.extend(l);
    o
}
/// the letters of a thing that turns
pub(super) fn turning(since: Instant) -> &'static str {
    ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"][(since.elapsed().as_millis() / 100) as usize % 10]
}
/// what a tool changed in a file: the lines that went and those that came
pub(super) fn change(args: &Value) -> Option<(String, Vec<(char, String)>)> {
    let first = |ks: &[&str]| ks.iter().find_map(|k| args[*k].as_str()).map(String::from);
    let path = first(&["path", "file_path", "filePath", "absolute_path", "TargetFile", "notebook_path"])?;
    let one = |a: &str, b: &str| {
        let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
        let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let post = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
        let mut o: Vec<(char, String)> = vec![];
        o.extend(a[pre.saturating_sub(2)..pre].iter().map(|x| (' ', x.to_string())));
        o.extend(a[pre..a.len() - post].iter().map(|x| ('-', x.to_string())));
        o.extend(b[pre..b.len() - post].iter().map(|x| ('+', x.to_string())));
        o.extend(a[a.len() - post..].iter().take(2).map(|x| (' ', x.to_string())));
        o
    };
    let pair = |v: &Value| Some((["old_string", "oldText", "old_text", "oldString"].iter().find_map(|k| v[*k].as_str())?.to_string(), ["new_string", "newText", "new_text", "newString"].iter().find_map(|k| v[*k].as_str())?.to_string()));
    if let Some((a, b)) = pair(args) {
        return Some((path, one(&a, &b)));
    }
    let l: Vec<_> = list(args, "edits").iter().filter_map(pair).collect();
    if !l.is_empty() {
        let mut o = vec![];
        for (i, (a, b)) in l.iter().enumerate() {
            if i > 0 {
                o.push(('~', String::new()));
            }
            o.extend(one(a, b));
        }
        return Some((path, o));
    }
    let new = first(&["content", "CodeContent", "file_text"])?;
    Some((path, new.lines().map(|x| ('+', x.to_string())).collect()))
}
/// lines of a change in their colours, the code in it too
pub(super) fn change_lines(path: &str, l: &[(char, String)], w: usize, look: &Look) -> Vec<Line> {
    let name = crate::ink::of_file(path);
    let all: String = l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join("\n");
    let ink = md::code(name, &all, look);
    l.iter()
        .zip(ink)
        .map(|((k, _), code)| {
            let mix = |a: [u8; 3], n: u16| [0, 1, 2].map(|i| ((a[i] as u16 * n + look.bg[i] as u16 * (100 - n)) / 100) as u8);
            let (col, ground) = match k {
                '+' => (look.green, Some(mix(look.green, 16))),
                '-' => (look.red, Some(mix(look.red, 16))),
                _ => (look.muted, None),
            };
            let sign = if *k == '~' { "⋮ ".to_string() } else { format!("{} ", k) };
            let mut o = vec![span(sign, Style { bg: ground, ..Style::fg(col) })];
            let mut n = 2;
            for s in code {
                let t = cut(&s.t, w.saturating_sub(n));
                n += width(&t);
                o.push(span(t, Style { bg: ground, ..s.s }));
                if n >= w {
                    break;
                }
            }
            if ground.is_some() {
                o.push(span(" ".repeat(w.saturating_sub(n)), Style { bg: ground, ..Default::default() }));
            }
            o
        })
        .collect()
}
/// everything about a card
pub(super) fn card_whole(c: &Value, l: &Look, w: usize) -> Vec<Line> {
    let mut o: Vec<Line> = vec![];
    let mut put = |t: &str, st: Style| o.extend(wrap(&[span(t, st)], w, &[]));
    put(&format!("{} {}", s(c, "tool"), one(s(c, "what"))), Style::fg(l.text).bold());
    if !s(c, "projectName").is_empty() {
        put(&format!("{}, {}", s(c, "projectName"), s(c, "role")), Style::fg(l.muted));
    }
    if !s(c, "cwd").is_empty() {
        put(&format!("In {}", s(c, "cwd")), Style::fg(l.muted));
    }
    if !s(&c["plain"], "ask").is_empty() {
        put(&format!("{} {}", s(&c["plain"], "ask"), s(&c["plain"], "more")), Style::fg(l.text));
    }
    if !s(c, "why").is_empty() {
        put(s(c, "why"), Style::fg(l.text));
    }
    for x in list(c, "warn").iter().filter_map(Value::as_str) {
        put(&format!("Look closely: {}", x), Style::fg(l.warn));
    }
    let i = &c["input"];
    if let Some((p, d)) = change(i) {
        o.push(blank());
        o.push(vec![span(p.clone(), Style::fg(l.blue))]);
        o.extend(change_lines(&p, &d, w, l));
    } else {
        for (k, v) in i.as_object().into_iter().flatten() {
            let t = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
            o.push(blank());
            o.push(vec![span(k.clone(), Style::fg(l.muted))]);
            let lang = if matches!(k.as_str(), "command" | "cmd" | "CommandLine") { "bash" } else { "" };
            o.extend(md::lay(&format!("```{}\n{}\n```", lang, t.replace("```", "'''")), w, l));
        }
    }
    let a = c["always"]["label"].as_str().or(c["always"].as_str()).unwrap_or("");
    if !a.is_empty() {
        o.push(blank());
        o.extend(wrap(&[span(format!("Always here means: {}", a), Style::fg(l.muted))], w, &[]));
    }
    o
}

impl App {
    fn step_lines(&self, i: usize, j: usize, items: &[Item], live: bool, w: usize) -> Vec<Line> {
        let l = &self.look;
        let mut out = vec![];
        let steps: Vec<(&String, &Did, &String, bool)> = items[i..j].iter().filter_map(|x| if let Item::Step { id, did, out, done } = x { Some((id, did, out, *done)) } else { None }).collect();
        let dids: Vec<Did> = steps.iter().map(|x| x.1.clone()).collect();
        let key = format!("{}", i);
        let open = self.all_open || self.open.contains(&key);
        let bad = dids.iter().any(|d| d.failed && !d.not);
        // what it does now, or what it did, in a line
        let t = steps::say(&dids, live).replace('\u{1f}', ", ");
        let (mark, st) = if live { (turning(self.began), Style::fg(l.blue)) } else if bad { ("!", Style::fg(l.warn)) } else if dids.iter().any(|d| d.not) && dids.iter().all(|d| d.not || d.tool.is_empty()) { ("–", Style::fg(l.muted)) } else { ("✓", Style::fg(l.green)) };
        let mut head = vec![span(format!("{} ", mark), st), span(cut(&t, w.saturating_sub(6)), Style::fg(if live { l.text } else { l.muted }))];
        if !open && !live {
            head.push(span(" ›", Style::fg(l.line)));
        }
        out.push(head);
        if open {
            for (id, d, answer, done) in &steps {
                let name = if d.tool.is_empty() { "Thought".to_string() } else { steps::one(d) };
                let st = if d.failed { Style::fg(l.warn) } else { Style::fg(l.text) };
                out.push(vec![span("  ", Style::default()), span(cut(&one(&name), w.saturating_sub(4)), st)]);
                let args = self.args.get(*id).unwrap_or(&Value::Null);
                let cmd = ["command", "CommandLine", "cmd"].iter().find_map(|k| args[*k].as_str());
                if let Some(c) = cmd {
                    for x in md::lay(&format!("```bash\n{}\n```", c.replace("```", "'''")), w.saturating_sub(4), l).into_iter().take(SOME * 2) {
                        out.push(indent(x, 4));
                    }
                }
                if let Some((p, c)) = change(args) {
                    out.extend(change_lines(&p, &c, w.saturating_sub(4), l).into_iter().take(400).map(|x| indent(x, 4)));
                } else if !d.pics.is_empty() {
                    // (a terminal draws no pictures: it says what there is, and where it can be seen)
                    let n = d.pics.len();
                    let size = if n == 1 { format!(" ({} × {})", d.pics[0].1, d.pics[0].2) } else { String::new() };
                    out.push(vec![span(format!("    {}{}. Vabrik's window and the phone show {}", if n == 1 { "1 picture".into() } else { format!("{} pictures", n) }, size, if n == 1 { "it" } else { "them" }), Style::fg(l.muted))]);
                } else if !answer.trim().is_empty() {
                    let st = if d.tool.is_empty() { Style::fg(l.muted).italic() } else { Style::fg(l.muted) };
                    let all: Vec<&str> = answer.trim_end().lines().collect();
                    let most = if d.tool.is_empty() { 60 } else { SOME * 2 };
                    for x in all.iter().take(most) {
                        out.extend(wrap(&[span(x.replace('\t', "    "), st)], w.saturating_sub(4), &[]).into_iter().take(4).map(|x| indent(x, 4)));
                    }
                    if all.len() > most {
                        out.push(vec![span(format!("    {} more lines", all.len() - most), Style::fg(l.line))]);
                    }
                }
                let _ = done;
            }
            return out;
        }
        // what it changed is worth seeing without asking: the lines, a few of them
        for (id, d, _, done) in &steps {
            let Some((p, c)) = self.args.get(*id).and_then(change).filter(|_| *done && !d.failed) else { continue };
            let n = |k: char| c.iter().filter(|x| x.0 == k).count();
            out.push(vec![span("  ", Style::default()), span(cut(&p, w.saturating_sub(20)), Style::fg(l.text)), span(format!("  +{}", n('+')), Style::fg(l.green)), span(format!(" -{}", n('-')), Style::fg(l.red))]);
            let lines = change_lines(&p, &c, w.saturating_sub(4), l);
            let more = lines.len().saturating_sub(SOME);
            out.extend(lines.into_iter().take(if more > 2 { SOME } else { usize::MAX }).map(|x| indent(x, 4)));
            if more > 2 {
                out.push(vec![span(format!("    {} more lines", more), Style::fg(l.line))]);
            }
        }
        out
    }
    /// the whole chat as lines, and which of them open something
    fn lines(&mut self, w: usize) -> (Vec<Line>, Vec<(usize, Act)>) {
        let Some(mut t) = self.talk.take() else { return (vec![], vec![]) };
        let l = self.look.clone();
        let now = self.began.elapsed().as_secs_f64() + 1.0;
        let mut out: Vec<Line> = vec![];
        let mut acts = vec![];
        let n = t.items.len();
        let mut i = 0;
        // (words that still come out hold back what follows them, so that nothing jumps)
        let mut flows = false;
        if t.total as usize > n && t.total > 120 {
            out.push(vec![span("Older messages are in Vabrik's window", Style::fg(l.line))]);
            out.push(blank());
        }
        while i < n && !flows {
            if matches!(t.items[i], Item::Step { .. }) {
                let mut j = i;
                while j < n && matches!(t.items[j], Item::Step { .. }) {
                    j += 1;
                }
                let live = t.working && j == n && t.items[i..j].iter().any(|x| matches!(x, Item::Step { done: false, .. }));
                let mut h = std::hash::DefaultHasher::new();
                (w, j, live, self.all_open, self.open.contains(&i.to_string())).hash(&mut h);
                for x in &t.items[i..j] {
                    if let Item::Step { did, out, done, .. } = x {
                        (&did.on, did.failed, did.not, out.len(), done).hash(&mut h);
                    }
                }
                let sum = h.finish();
                let lines = match self.laid.get(&i).filter(|x| x.0 == sum && !live) {
                    Some(x) => x.1.clone(),
                    None => {
                        let x = self.step_lines(i, j, &t.items, live, w);
                        self.laid.insert(i, (sum, x.clone()));
                        x
                    }
                };
                acts.push((out.len(), Act::Step(i.to_string())));
                out.extend(lines);
                out.push(blank());
                i = j;
                continue;
            }
            match &mut t.items[i] {
                Item::User { text, files } => {
                    let st = Style::fg(l.accent).bold();
                    let lines: Vec<&str> = text.trim_end().lines().collect();
                    let most = 40;
                    for (k, x) in lines.iter().take(most).enumerate() {
                        out.extend(wrap(&[span(if k == 0 { "❯ " } else { "  " }, st), span(x.replace('\t', "    "), st)], w, &[span("  ", st)]));
                    }
                    if lines.len() > most {
                        out.push(vec![span(format!("  {} more lines", lines.len() - most), Style::fg(l.line))]);
                    }
                    for f in files.iter() {
                        out.push(vec![span(format!("  + {}", cut(&f.name, w.saturating_sub(6))), Style::fg(l.muted))]);
                    }
                }
                Item::Text { text, flow, done } => {
                    let shown = flow.show(text, now, !*done).to_string();
                    flows = flow.going();
                    let mut h = std::hash::DefaultHasher::new();
                    // (the words themselves: old steps are let go, and then another text stands in this place)
                    (w, *done, 7u8).hash(&mut h);
                    shown.hash(&mut h);
                    let sum = h.finish();
                    let lines = match self.laid.get(&i).filter(|x| x.0 == sum) {
                        Some(x) => x.1.clone(),
                        None => {
                            let x = md::lay(&if *done && !flows { shown } else { crate::flow::settled(&shown) }, w, &l);
                            self.laid.insert(i, (sum, x.clone()));
                            x
                        }
                    };
                    out.extend(lines);
                }
                Item::Page { title, .. } => out.push(vec![span("▤ ", Style::fg(l.accent)), span(cut(&one(title), w - 20), Style::fg(l.text)), span("  a weave, in Vabrik's window", Style::fg(l.muted))]),
                Item::Made(files) => {
                    for f in files.iter() {
                        out.push(vec![span("↓ ", Style::fg(l.accent)), span(cut(&f.name, w.saturating_sub(4)), Style::fg(l.text))]);
                    }
                }
                Item::By(m) => out.push(vec![span(format!("{} goes on from here", m), Style::fg(l.muted))]),
                Item::Source { title, url, .. } => out.push(vec![span(cut(&one(title), w / 2), Style::fg(l.text)), span(format!("  {}", cut(url, w / 2 - 4)), Style::fg(l.muted))]),
                Item::Notice { text, bad } => out.extend(wrap(&[span(one(text), Style::fg(if *bad { l.red } else { l.muted }))], w, &[])),
                Item::Asked { q, a } => {
                    let bar = [span("┆ ", Style::fg(l.accent))];
                    for (t, st) in [(one(q), Style::fg(l.muted)), (one(a), Style::fg(l.text).bold())] {
                        let mut x = bar.to_vec();
                        x.push(span(t, st));
                        out.extend(wrap(&x, w, &bar));
                    }
                }
                Item::Aside { q, a, then, .. } if matches!(then.as_str(), "run" | "hook") => {
                    let bar = [span("┆ ", Style::fg(l.accent2))];
                    let mut put = |t: Line| {
                        let mut x = bar.to_vec();
                        x.extend(t);
                        out.extend(wrap(&x, w, &bar));
                    };
                    if then == "hook" {
                        put(vec![span("Your hook failed", Style::fg(l.muted))]);
                    }
                    for x in q.lines() {
                        put(vec![span("! ", Style::fg(l.accent2).bold()), span(crate::safe(x), Style::fg(l.text).bold())]);
                    }
                    if a.is_empty() {
                        put(vec![span(format!("{} Running", turning(self.began)), Style::fg(l.blue))]);
                    }
                    let (n, all) = (a.lines().count(), self.all_open);
                    let from = if all { 0 } else { n.saturating_sub(14) };
                    if from > 0 {
                        put(vec![span(format!("{} lines above, Ctrl+O shows them", from), Style::fg(l.muted))]);
                    }
                    for x in a.lines().skip(from) {
                        put(vec![span(crate::safe(x).replace('\t', "    "), Style::fg(l.muted))]);
                    }
                }
                Item::Aside { q, a, bad, side, .. } => {
                    // (the person's words, as every message of theirs)
                    if !side.moved {
                        let st = Style::fg(l.accent).bold();
                        for (k, x) in side.said(q.trim_end()).lines().take(40).enumerate() {
                            out.extend(wrap(&[span(if k == 0 { "❯ " } else { "  " }, st), span(x.replace('\t', "    "), st)], w, &[span("  ", st)]));
                        }
                    }
                    let bar = [span("┆ ", Style::fg(l.accent2))];
                    let mut put = |t: Line| {
                        let mut x = bar.to_vec();
                        x.extend(t);
                        out.extend(wrap(&x, w, &bar));
                    };
                    if side.moved {
                        put(vec![span(crate::steps::about(&one(q)), Style::fg(l.muted))]);
                    }
                    if a.is_empty() {
                        put(vec![span(format!("{} Answering while the work goes on", turning(self.began)), Style::fg(l.blue))]);
                    } else {
                        for x in md::lay(a, w.saturating_sub(2), &l) {
                            put(if *bad { vec![span(x.iter().map(|s| s.t.as_str()).collect::<String>(), Style::fg(l.red))] } else { x });
                        }
                    }
                }
                Item::Changed { files, saved: true, .. } => out.push(vec![span(if *files == 1 { "Saved, 1 file changed".to_string() } else { format!("Saved, {} files changed", files) }, Style::fg(l.muted)), span("  /back goes back", Style::fg(l.line))]),
                Item::Changed { files, plus, minus, .. } => out.push(vec![
                    span(if *files == 1 { "1 file changed ".to_string() } else { format!("{} files changed ", files) }, Style::fg(l.muted)),
                    span(format!(" +{}", plus), Style::fg(l.green)),
                    span(format!(" \u{2212}{}", minus), Style::fg(l.red)),
                    span("  /diff shows them", Style::fg(l.line)),
                ]),
                Item::Stopped => out.push(vec![span("Stopped", Style::fg(l.muted))]),
                Item::Step { .. } => {}
            }
            out.push(blank());
            i += 1;
        }
        if let Some((text, _)) = &t.sent {
            out.extend(wrap(&[span("❯ ", Style::fg(l.muted)), span(one(text), Style::fg(l.muted))], w, &[span("  ", Style::default())]));
            out.push(blank());
        }
        if let Some(x) = &t.waiting {
            out.extend(wrap(&[span("❯ ", Style::fg(l.muted)), span(one(&x.text), Style::fg(l.muted))], w, &[span("  ", Style::default())]));
            let st = if x.failed { Style::fg(l.red) } else { Style::fg(l.muted) };
            out.extend(wrap(&[span(if x.why.is_empty() { format!("  {} The model gets ready", turning(self.began)) } else { format!("  {}", one(&x.why)) }, st)], w, &[span("  ", st)]));
            out.push(blank());
        } else if t.working && !flows && !matches!(t.items.last(), Some(Item::Step { done: false, .. } | Item::Text { done: false, .. })) {
            let long = self.working_since.map(|t| t.elapsed().as_secs()).filter(|s| *s > 2).map(|s| format!("  {}", super::long(s * 1000))).unwrap_or_default();
            out.push(vec![span(format!("{} Working", turning(self.began)), Style::fg(l.blue)), span(format!("{}  Esc stops it", long), Style::fg(l.line))]);
            out.push(blank());
        }
        self.talk = Some(t);
        (out, acts)
    }

    /// who of the team is at work for this chat
    fn team_lines(&self, w: usize) -> Vec<Line> {
        let l = &self.look;
        let Some(r) = self.sid.as_deref().and_then(|s| self.row(s)) else { return vec![] };
        let live: Vec<&Value> = list(r, "subs").iter().filter(|x| matches!(s(x, "status"), "working" | "running" | "waiting" | "queued")).collect();
        let wide = live.iter().map(|x| width(s(x, "role"))).max().unwrap_or(0).min(16);
        let mut out: Vec<Line> = live
            .iter()
            .take(5)
            .map(|x| {
                let waits = matches!(s(x, "status"), "queued" | "waiting");
                let role = cut(s(x, "role"), 16);
                let pad = " ".repeat(wide.saturating_sub(width(&role)) + 2);
                let now = if s(x, "now").is_empty() { if waits { "waits".to_string() } else { "at work".into() } } else { one(s(x, "now")) };
                let time = x["since"].as_u64().map(|t| super::long(now_ms().saturating_sub(t))).unwrap_or_default();
                let model = s(x, "model").trim_start_matches("Claude ").to_string();
                let room = w.saturating_sub(2 + wide + 2 + width(&model) + 2 + width(&time) + 2);
                vec![
                    span(if waits { "○ " } else { "● " }, Style::fg(if waits { l.muted } else { l.blue })),
                    span(role, Style::fg(l.text).bold()),
                    span(pad, Style::default()),
                    span(model, Style::fg(l.muted)),
                    span(format!("  {}", cut(&now, room)), Style::fg(if waits { l.muted } else { l.text })),
                    span(format!("  {}", time), Style::fg(l.muted)),
                ]
            })
            .collect();
        if live.len() > 5 {
            out.push(vec![span(format!("  and {} more, Tab shows them", live.len() - 5), Style::fg(l.muted))]);
        }
        out
    }
    /// the card that waits here, in a few lines, and its keys (the place of each in the last line)
    fn card_lines(&self, c: &Value, w: usize) -> (Vec<Line>, Vec<(usize, usize, char)>) {
        let l = &self.look;
        let bar = span("┃ ", Style::fg(l.wait));
        if s(c, "tool") == "ask_owner" {
            return self.question_lines(c, w);
        }
        let own = &c["own"];
        let who = match s(c, "role") {
            "" | "session" | "architect" | "research" => "It".to_string(),
            r => format!("The {}", r),
        };
        let secret = c["secrets"] == json!(true);
        let says = crate::doing::says(&c["input"]);
        let title = if own.is_object() {
            s(own, "title").to_string()
        } else if secret && s(&c["input"], "kind") == "folder" {
            "Some files may hold a secret".into()
        } else if secret {
            "Something in what would be sent looks secret".into()
        } else if s(c, "tool") == "schedule" {
            format!("{} asks: plan this for later?", who)
        } else if s(c, "tool") == "skill" {
            format!("{} asks: save this as a skill?", who)
        } else if s(c, "tool") == "swarm" {
            format!("{} asks: start a big round?", who)
        } else if s(c, "tool") == "team_plan" {
            format!("{} asks: work with this team?", who)
        } else if s(c, "tool") == "apps" {
            format!("{} asks: do this in {}?", who, c["input"]["app"].as_str().unwrap_or("a connected service"))
        } else if s(c, "tool") == "screen" {
            let app = c["input"]["app"].as_str().unwrap_or("a program");
            match s(&c["input"], "kind") {
                "steps" => format!("{} asks: do these steps on the PC?", who),
                "program" => format!("{} asks: work in {}?", who, app),
                _ => format!("{} asks: do this in {}?", who, app),
            }
        } else if !says.is_empty() {
            format!("{} asks: {}?", who, says.trim_end_matches('.'))
        } else {
            let d = Did::of(s(c, "tool"), &c["input"]);
            let t = steps::say(std::slice::from_ref(&d), true).replace('\u{1f}', ", ");
            format!("{} asks: {}?", who, t)
        };
        let mut out: Vec<Line> = vec![];
        let mut put = |t: &str, st: Style, most: usize| {
            // (line by line, as it stands: a second line is a second command)
            let l_: Vec<Line> = t.lines().flat_map(|x| wrap(&[span(crate::safe(x).replace('\t', "    "), st)], w.saturating_sub(2), &[])).collect();
            let more = l_.len().saturating_sub(most);
            for x in l_.into_iter().take(most) {
                let mut y = vec![bar.clone()];
                y.extend(x);
                out.push(y);
            }
            // (nobody says yes to something that was cut off without a word)
            if more > 0 {
                out.push(vec![bar.clone(), span(format!("{} more {}: e shows everything", more, if more == 1 { "line" } else { "lines" }), Style::fg(l.warn))]);
            }
        };
        // (a question that says what happens, for somebody who does not write code)
        let asks = &c["plain"];
        put(&one(if s(asks, "ask").is_empty() { &title } else { s(asks, "ask") }), Style::fg(l.wait).bold(), 3);
        if !s(asks, "ask").is_empty() {
            put(&one(s(asks, "more")), Style::fg(l.text), 3);
        }
        if own.is_object() {
            put(&one(s(own, "text")), Style::fg(l.text), 8);
        }
        let what = s(c, "what").trim();
        if !what.is_empty() {
            put(what, Style::fg(l.text), 5);
        }
        for x in list(c, "warn").iter().filter_map(Value::as_str).take(4) {
            put(&format!("Look closely: {}", one(x)), Style::fg(l.warn), 3);
        }
        if let Some((_, d)) = change(&c["input"]) {
            let lines = change_lines(s(&c["input"], "path"), &d, w.saturating_sub(2), l);
            let more = lines.len().saturating_sub(6);
            for x in lines.into_iter().take(6) {
                let mut y = vec![bar.clone()];
                y.extend(x);
                out.push(y);
            }
            if more > 0 {
                out.push(vec![bar.clone(), span(format!("{} more lines", more), Style::fg(l.muted))]);
            }
        }
        let mut keys: Vec<(char, &str)> = vec![('y', if own.is_object() { "change Vabrik anyway" } else if secret { "let it go once" } else if !s(asks, "yes").is_empty() { s(asks, "yes") } else { "yes" }), ('n', if s(asks, "no").is_empty() { "no" } else { s(asks, "no") })];
        if s(asks, "ask").is_empty() && s(c, "never").is_empty() && !own.is_object() && !secret && !c["always"].is_null() {
            keys.push(('a', "always here"));
        }
        keys.push(('e', "everything about it"));
        let mut line = vec![bar];
        let mut spots = vec![];
        let mut x = 2;
        for (k, t) in keys {
            spots.push((x, 2 + width(t), k));
            line.push(span(k.to_string(), if self.writes { Style::fg(l.muted) } else { Style::fg(l.accent).bold() }));
            line.push(span(format!(" {}   ", t), Style::fg(l.muted)));
            x += 5 + width(t);
        }
        if self.writes {
            line.push(span("Esc first", Style::fg(l.line)));
        }
        out.push(line);
        (out, spots)
    }

    /// a question of the model: its choices have numbers
    fn question_lines(&self, c: &Value, w: usize) -> (Vec<Line>, Vec<(usize, usize, char)>) {
        let l = &self.look;
        let bar = span("┃ ", Style::fg(l.wait));
        let i = &c["input"];
        let several = i["several"] == json!(true);
        let mut out: Vec<Line> = vec![];
        for x in wrap(&[span(one(s(i, "question")), Style::fg(l.text).bold())], w.saturating_sub(2), &[]) {
            out.push([vec![bar.clone()], x].concat());
        }
        for (n, x) in list(i, "choices").iter().enumerate() {
            let on = self.ticked.contains(&(n as u64));
            let mut t = vec![span(format!("{} ", n + 1), if self.writes { Style::fg(l.muted) } else { Style::fg(l.accent).bold() })];
            if several {
                t.push(span(if on { "[x] " } else { "[ ] " }, Style::fg(if on { l.accent } else { l.muted })));
            }
            t.push(span(one(s(x, "label")), Style::fg(l.text)));
            if !s(x, "note").is_empty() {
                t.push(span(format!("  {}", one(s(x, "note"))), Style::fg(l.muted)));
            }
            for x in wrap(&t, w.saturating_sub(2), &[span("  ", Style::fg(l.muted))]) {
                out.push([vec![bar.clone()], x].concat());
            }
        }
        // (what is written goes to it as the answer: the PC sees to that)
        let mut line = vec![bar];
        let mut spots = vec![];
        if self.writes {
            line.push(span("What you type is sent as your answer. Esc: choose by number", Style::fg(l.muted)));
        } else {
            let mut x = 2;
            let many = if several { "ticks, Enter sends" } else { "takes it" };
            line.push(span(format!("a number {}   ", many), Style::fg(l.muted)));
            x += width(&format!("a number {}   ", many));
            spots.push((x, 2 + width("you decide"), 'd'));
            line.push(span("d", Style::fg(l.accent).bold()));
            line.push(span(" you decide   ", Style::fg(l.muted)));
            line.push(span("Tab", Style::fg(l.accent).bold()));
            line.push(span(" your own words", Style::fg(l.muted)));
        }
        out.push(line);
        (out, spots)
    }

    pub(super) fn suggested(&self) -> Option<&str> {
        let t = self.talk.as_ref().filter(|t| !t.working && self.sid.as_deref() == Some(&t.sid))?;
        t.suggest.as_deref().filter(|_| self.edit.text.is_empty())
    }
    pub(super) fn draw_chat(&mut self, g: &mut Grid) {
        let l = self.look.clone();
        let x0 = 2;
        let w = (g.w - 4).min(WIDE);
        // from below: the last line is taken; the box, a line over it, the queue, the card, the team; the chat gets the rest
        let bw = g.w - 6;
        let bh = self.edit.high(bw).clamp(1, (g.h / 3).max(3));
        let mut y = g.h - 2 - bh;
        let (rows, cur) = self.edit.show(bw, bh);
        let card = self.card_here();
        let writing = card.is_none() || self.writes;
        self.boxed = Place { x: x0 + 2, y, w: bw, h: bh };
        self.hits.push(Hit { x: 0, y, w: g.w, h: bh, act: Act::Write });
        g.put(x0, y, "❯", Style::fg(if writing { l.accent } else { l.line }).bold());
        for (i, r) in rows.iter().enumerate() {
            g.put_to(x0 + 2, y + i, g.w - 1, r, Style::fg(l.text));
        }
        // (a likely next message stands there in grey, and Tab takes it)
        if let Some(t) = self.suggested().filter(|_| writing).map(String::from) {
            let e = g.put(x0 + 2, y, &cut(&t, bw.saturating_sub(5)), Style::fg(l.muted));
            g.put(e + 2, y, "Tab", Style::fg(l.line));
        } else if self.edit.text.is_empty() {
            let t = if !writing { "Tab to write first" } else if self.busy() { "Write a message. The model gets it at its next step" } else if self.sid.is_some() { "Write a message" } else { "What are we working on?" };
            g.put(x0 + 2, y, &cut(t, bw), Style::fg(l.line));
        }
        if writing && self.pop.is_empty() {
            g.cursor = Some((x0 + 2 + cur.0, y + cur.1));
        }
        y -= 1;
        g.put(1, y, &"─".repeat(g.w - 2), Style::fg(l.line));
        // the list of commands or files stands over the box
        if let Some(o) = &self.offer {
            let most = (g.h / 3).clamp(3, 10).min(o.rows.len());
            let from = o.sel.saturating_sub(most - 1);
            let wide = o.rows.iter().skip(from).take(most).map(|r| width(&r.0)).max().unwrap_or(0).min(bw / 2) + 3;
            let top = y.saturating_sub(most);
            g.fill(0, top, g.w, most, Style::fg(l.text).on(l.bg2));
            for (i, r) in o.rows.iter().enumerate().skip(from).take(most) {
                let yy = top + i - from;
                let st = if i == o.sel { Style::fg(l.accent).bold() } else { Style::fg(l.text) };
                if i == o.sel {
                    g.restyle(0, yy, g.w, |s| s.on(l.chosen));
                }
                g.put_to(x0, yy, x0 + wide.max(bw / 2), &format!("{}{}", o.sign, r.0), st);
                if !r.1.is_empty() {
                    g.put_to(x0 + wide, yy, g.w - 2, &cut(&r.1, (g.w - 4).saturating_sub(wide)), Style::fg(l.muted));
                }
            }
            y = top;
        }
        let mut above: Vec<(Line, Vec<(usize, usize, char)>)> = vec![];
        let team = self.team_lines(w);
        let has_team = !team.is_empty();
        above.extend(team.into_iter().map(|x| (x, vec![])));
        let mut mine = 0..0;
        if let Some(c) = &card {
            if has_team {
                above.push((blank(), vec![]));
            }
            let (lines, spots) = self.card_lines(c, w);
            let n = lines.len();
            mine = above.len()..above.len() + n;
            above.extend(lines.into_iter().enumerate().map(|(i, x)| (x, if i + 1 == n { spots.clone() } else { vec![] })));
        }
        if let Some(t) = &self.talk {
            for q in t.queue.iter().take(3) {
                above.push((vec![span("❯ ", Style::fg(l.line)), span(cut(&one(&q.text), w.saturating_sub(24)), Style::fg(l.muted)), span("  sent when the model is done", Style::fg(l.line))], vec![]));
            }
        }
        if !above.is_empty() {
            above.push((blank(), vec![]));
        }
        let room = y.saturating_sub(4);
        let skip = above.len().saturating_sub(room);
        let top = y - (above.len() - skip);
        // (a card whose beginning has no room says so, and a yes to it opens it first: read_first)
        self.cut = card.as_ref().filter(|_| skip > mine.start).map(|c| s(c, "reqId").to_string());
        if self.cut.is_some() && skip + 1 < mine.end {
            above[skip].0 = vec![span("┃ ", Style::fg(l.wait)), span(cut("There is more above: e shows everything", w - 2), Style::fg(l.warn))];
        }
        for (i, (line, spots)) in above.into_iter().skip(skip).enumerate() {
            g.line(x0, top + i, g.w - 1, &line);
            for (x, w, k) in spots {
                self.hits.push(Hit { x: x0 + x, y: top + i, w, h: 1, act: Act::Key(k) });
            }
        }
        // the chat
        let (y0, high) = (2, top.saturating_sub(2));
        if self.talk.is_none() {
            if self.sid.is_none() {
                self.greeting(g, y0, high);
            } else if self.began.elapsed() > Duration::from_millis(300) {
                g.put(x0, y0 + 1, &format!("{} Opening the chat", turning(self.began)), Style::fg(l.muted));
            }
            return;
        }
        let (lines, acts) = self.lines(w);
        let was = self.tall;
        self.tall = (lines.len() + 1).saturating_sub(high);
        // (who reads further up stays where they are while more is written below)
        if self.back > 0 && was > 0 {
            self.back = (self.back + self.tall.saturating_sub(was)).min(self.tall);
        }
        let from = self.tall.saturating_sub(self.back);
        for (i, line) in lines.iter().skip(from).take(high).enumerate() {
            // (a short chat begins at the top)
            g.line(x0, y0 + i + usize::from(self.tall == 0 && lines.len() < high), g.w - 1, line);
        }
        let shift = usize::from(self.tall == 0 && lines.len() < high);
        for (n, act) in acts {
            if n >= from && n < from + high {
                self.hits.push(Hit { x: 0, y: y0 + n - from + shift, w: g.w, h: 1, act });
            }
        }
        if self.back > 0 {
            let t = format!(" ↓ {} lines below ", self.back);
            let x = g.w.saturating_sub(width(&t) + 2);
            g.put(x, y0 + high.saturating_sub(1), &t, Style::fg(l.text).on(l.chosen));
            self.hits.push(Hit { x, y: y0 + high.saturating_sub(1), w: width(&t), h: 1, act: Act::End });
        }
    }

    /// before the first message: the mark, whose threads come down one after the other, and where one is
    fn greeting(&self, g: &mut Grid, y0: usize, high: usize) {
        let l = &self.look;
        let mut y = y0 + 1;
        if high >= 14 && g.w >= 50 {
            // the V of woven threads: each a column that falls to its length and gives a little when it arrives
            let long = [3.0f32, 5.0, 7.0, 9.0, 11.0, 9.0, 7.0, 5.0, 3.0];
            let t = self.began.elapsed().as_secs_f32();
            let dots = 6;
            for (i, len) in long.iter().enumerate() {
                let start = 0.08 + (4 - (i as i32 - 4).abs()) as f32 * 0.05 + i as f32 * 0.03;
                let p = ((t - start) / 0.55).clamp(0.0, 1.0);
                let e = 1.0 + 2.3 * (p - 1.0).powi(3) + 1.3 * (p - 1.0).powi(2);
                let half = (1.0 + (len - 1.0) * e).round().max(0.0) as usize;
                let half = if t < start - 0.05 { 0 } else { half };
                let col = if i % 2 == 0 { l.accent } else { l.accent2 };
                for r in 0..dots {
                    let (a, b) = (half > r * 2, half > r * 2 + 1);
                    let c = if a && b { "█" } else if a { "▀" } else { " " };
                    g.put(2 + i * 2, y + r, c, Style::fg(col));
                }
            }
            let x = 24;
            g.put(x, y + 1, "Vabrik", Style::fg(l.text).bold());
            let wh = match (&self.pid, &self.folder) {
                (Some(p), _) => list(&self.projects, "list").iter().find(|x| s(x, "id") == p).map(|x| format!("In the project {}{}", s(x, "name"), if x["paused"].is_string() { ", paused (/resume)" } else { "" })).unwrap_or_default(),
                (_, Some(f)) => format!("In {}", f.display()),
                _ => "In no folder of yours".into(),
            };
            g.put_to(x, y + 2, g.w - 2, &cut(&wh, g.w - x - 2), Style::fg(l.muted));
            let m = self.model();
            if !s(&m, "label").is_empty() {
                g.put_to(x, y + 3, g.w - 2, &format!("{}, {}", s(&m, "label"), MODES.iter().find(|x| x.0 == self.free()).map_or("asks before each change", |x| x.2)), Style::fg(l.muted));
            }
            y += dots + 1;
        }
        // the last chats of this place, one press away
        let here: Vec<&Value> = self.rows.iter().filter(|r| match &self.pid { Some(p) => s(r, "project") == p, None => r["project"].is_null() }).take(3).collect();
        if !here.is_empty() && y + 6 < y0 + high {
            g.put(2, y, "Lately", Style::fg(l.text).bold());
            for (i, r) in here.iter().enumerate() {
                let when = ago(r["updated"].as_u64().unwrap_or(0));
                let t = cut(&one(s(r, "title")), g.w.saturating_sub(24).min(70));
                let e = g.put(2, y + 1 + i, &t, Style::fg(l.muted));
                g.put(e + 2, y + 1 + i, &when, Style::fg(l.line));
            }
            y += here.len() + 1;
            g.put(2, y, "Ctrl+P goes to a chat", Style::fg(l.line));
        }
    }
}
