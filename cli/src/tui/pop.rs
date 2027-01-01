// What stands over the page for a moment: a list to choose from, words to write, a question before something is done, a text to read.
use super::grid::*;
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Chat,
    Project,
    /// Some: for a role of the team ("" is the architect)
    Model,
    Effort,
    Mode,
    /// a choice of the settings page: its key
    Set,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub t: String,
    pub end: String,
    pub say: String,
    pub v: Value,
    /// a line between groups
    pub head: bool,
}
impl Row {
    pub fn new(t: &str, end: String, say: String, v: Value) -> Row {
        Row { t: one(t), end, say, v, head: false }
    }
    pub fn head(t: &str) -> Row {
        Row { t: one(t), end: String::new(), say: String::new(), v: Value::Null, head: true }
    }
}
pub struct Pop {
    title: String,
    what: What,
    sel: usize,
    from: usize,
    high: usize,
    /// it shows all of this card, or its question is as long as that: whoever saw its end has read it
    pub card: String,
    /// there are lines of the question below that were not in sight yet
    more: bool,
}
enum What {
    List { kind: Kind, of: String, rows: Vec<Row>, find: Edit },
    Words { say: String, edit: Edit, tag: String, op: String, req: Value, key: String, wide: usize },
    /// `op` empty: the terminal does it itself
    Ask { text: String, yes: String, tag: String, op: String, req: Value, careful: bool },
    Text { lines: Vec<Line> },
    Written { text: String },
}
impl Pop {
    fn new(title: &str, what: What) -> Pop {
        Pop { title: one(title), what, sel: 0, from: 0, high: 10, card: String::new(), more: false }
    }
    pub fn list(title: &str, kind: Kind, rows: Vec<Row>) -> Pop {
        Pop::list_of(title, kind, "", rows)
    }
    pub fn list_of(title: &str, kind: Kind, of: &str, rows: Vec<Row>) -> Pop {
        let mut p = Pop::new(title, What::List { kind, of: of.into(), rows, find: Edit::default() });
        p.first();
        p
    }
    pub fn at(mut self, v: &Value) -> Pop {
        if let What::List { rows, .. } = &self.what
            && let Some(i) = rows.iter().position(|r| r.v == *v)
        {
            self.sel = i;
        }
        self
    }
    /// `key`: where in the request the words go
    pub fn words(title: &str, say: &str, value: &str, tag: &str, op: &str, req: Value, key: &str) -> Pop {
        let mut edit = Edit::default();
        edit.set(value);
        Pop::new(title, What::Words { say: say.into(), edit, tag: tag.into(), op: op.into(), req, key: key.into(), wide: 60 })
    }
    pub fn ask(text: &str, yes: &str, tag: &str, op: &str, req: Value) -> Pop {
        Pop::new("", What::Ask { text: text.into(), yes: yes.into(), tag: tag.into(), op: op.into(), req, careful: false })
    }
    /// the question that one letter answers
    pub fn asks(&self) -> Option<&str> {
        match &self.what {
            What::Ask { text, careful: false, .. } => Some(text),
            _ => None,
        }
    }
    /// it asks for the whole word
    pub fn careful(&mut self) {
        if let What::Ask { careful, .. } = &mut self.what {
            *careful = true;
        }
    }
    pub fn text(title: &str, lines: Vec<Line>) -> Pop {
        Pop::new(title, What::Text { lines })
    }
    pub fn written(title: &str, t: &str) -> Pop {
        Pop::new(title, What::Written { text: t.into() })
    }
    /// the rows that fit what was written
    fn shown(&self) -> Vec<usize> {
        let What::List { rows, find, .. } = &self.what else { return vec![] };
        let words: Vec<String> = find.text.to_lowercase().split_whitespace().map(String::from).collect();
        let fits = |r: &Row| words.iter().all(|w| r.t.to_lowercase().contains(w) || r.say.to_lowercase().contains(w) || r.end.to_lowercase().contains(w));
        (0..rows.len()).filter(|&i| if rows[i].head { words.is_empty() } else { fits(&rows[i]) }).collect()
    }
    fn first(&mut self) {
        let l = self.shown();
        if let What::List { rows, .. } = &self.what
            && (!l.contains(&self.sel) || rows.get(self.sel).is_some_and(|r| r.head))
        {
            self.sel = l.into_iter().find(|&i| !rows[i].head).unwrap_or(0);
        }
    }
    fn step(&mut self, n: isize) {
        let l = self.shown();
        let What::List { rows, .. } = &self.what else { return };
        let l: Vec<usize> = l.into_iter().filter(|&i| !rows[i].head).collect();
        if l.is_empty() {
            return;
        }
        let at = l.iter().position(|&i| i == self.sel).unwrap_or(0) as isize;
        let to = if n.abs() == 1 { (at + n).rem_euclid(l.len() as isize) } else { (at + n).clamp(0, l.len() as isize - 1) };
        self.sel = l[to as usize];
    }
    /// a press on a row; true: it is chosen
    pub fn choose(&mut self, i: usize) -> bool {
        self.sel = i;
        true
    }
    pub fn scroll(&mut self, n: i32) {
        match self.what {
            What::List { .. } => self.step(n.signum() as isize),
            _ => self.from = (self.from as i64 + n as i64).max(0) as usize,
        }
    }
    pub fn paste(&mut self, t: &str) {
        match &mut self.what {
            What::Words { edit, .. } => edit.put(t.trim_end_matches('\n')),
            What::List { find, .. } => {
                find.put(&one(t));
                self.first();
            }
            _ => {}
        }
    }
}
/// the ways of the cursor in a box, the same everywhere
fn write(e: &mut Edit, k: &Key, m: Mods, w: usize) -> bool {
    let word = m.ctrl || m.alt;
    match k {
        Key::Left => e.left(word),
        Key::Right => e.right(word),
        Key::Home => e.home(m.ctrl),
        Key::End => e.end(m.ctrl),
        Key::Up => drop(e.updown(w, false)),
        Key::Down => drop(e.updown(w, true)),
        Key::Back => e.back(word),
        Key::Del => e.del(word),
        Key::Char('w') if m.ctrl => e.back(true),
        Key::Char('u') if m.ctrl => e.kill(true),
        Key::Char('k') if m.ctrl => e.kill(false),
        Key::Char('z') if m.ctrl => e.undo(),
        Key::Char('a') if m.ctrl => e.home(false),
        Key::Char('e') if m.ctrl => e.end(false),
        Key::Char('j') if m.ctrl => e.put("\n"),
        Key::Enter => e.put("\n"),
        Key::Char(c) if !m.ctrl && !m.alt => e.put(c.encode_utf8(&mut [0; 4])),
        _ => return false,
    }
    true
}

impl App {
    pub(super) fn pop_key(&mut self, k: Key, m: Mods) {
        // (a question can come by itself, in the middle of a word)
        let meant = self.meant();
        let Some(mut p) = self.pop.pop() else { return };
        if k == Key::Esc {
            return;
        }
        // (Shift+Tab goes on from the question about Auto+)
        if k == Key::Tab && m.shift && matches!(&p.what, What::Ask { tag, .. } if tag == "mode") {
            return self.put_mode("manual");
        }
        let page = p.high.max(2) as isize - 1;
        match &mut p.what {
            What::List { kind, of, rows, find } => match k {
                Key::Up => p.step(-1),
                Key::Down => p.step(1),
                Key::Tab => p.step(if m.shift { -1 } else { 1 }),
                Key::PageUp => p.step(-page),
                Key::PageDown => p.step(page),
                Key::Enter => {
                    let (kind, of) = (*kind, of.clone());
                    let r = rows.get(p.sel).filter(|r| !r.head).cloned();
                    if let Some(r) = r.filter(|_| p.shown().contains(&p.sel)) {
                        return self.chosen(kind, &of, &r.v);
                    }
                }
                // (a chat: named, kept at the top, put away)
                Key::Char(c @ ('r' | 't' | 'x')) if m.ctrl && *kind == Kind::Chat => {
                    if let Some(id) = rows.get(p.sel).and_then(|r| r.v.as_str()).map(String::from) {
                        let title = rows[p.sel].t.clone();
                        let pinned = self.row(&id).is_some_and(|r| r["pinned"] == json!(true));
                        match c {
                            'r' => self.pop.push(Pop::words("The chat's name", "", &title, "do", "chat_rename", json!({"sid": id}), "title")),
                            't' => self.ask("do", "chat_pin", json!({"sid": id, "on": !pinned})),
                            _ => self.pop.push(Pop::ask(&format!("Delete \"{}\"? It cannot be brought back.", title), "Delete it", &format!("deleted:{}", id), "chat_delete", json!({"sid": id}))),
                        }
                        return;
                    }
                }
                _ => {
                    write(find, &k, m, 40);
                    p.first();
                }
            },
            What::Words { edit, tag, op, req, key, wide, .. } => {
                if k == Key::Enter && !m.shift && !m.alt && !m.ctrl {
                    let mut r = req.clone();
                    r[key.as_str()] = json!(edit.text.trim_end());
                    let tag = if tag == "search" { format!("search:{}", edit.text.trim()) } else { tag.clone() };
                    let (op, empty) = (op.clone(), edit.is_empty());
                    // (nothing written: nothing asked. A setting may be emptied)
                    if !empty || op == "set_do" {
                        self.ask(&tag, &op, r);
                    }
                    return;
                }
                write(edit, &k, m, *wide);
            }
            What::Ask { tag, op, req, careful, .. } => match k {
                Key::Char(_) if !*careful && !meant => {}
                // (a question that is higher than the window: the rest of it first)
                Key::Down | Key::PageDown | Key::Char(' ') => p.from += if k == Key::Down { 1 } else { page as usize },
                Key::Up | Key::PageUp => p.from = p.from.saturating_sub(if k == Key::Up { 1 } else { page as usize }),
                Key::Char('y' | 'Y') if p.more => p.from += page as usize,
                Key::Char('y' | 'Y') if !m.ctrl && !*careful => return self.yes(tag, op, req),
                Key::Enter if *careful && p.sel == 3 && !p.more => return self.yes(tag, op, req),
                Key::Char('n' | 'N') => return,
                Key::Char(c) if *careful => {
                    let c = c.to_ascii_lowercase();
                    p.sel = if Some(c) == "yes".chars().nth(p.sel) { p.sel + 1 } else { usize::from(c == 'y') };
                }
                Key::Back => p.sel = p.sel.saturating_sub(1),
                _ => {}
            },
            What::Text { .. } | What::Written { .. } => match k {
                Key::Up => p.from = p.from.saturating_sub(1),
                Key::Down => p.from += 1,
                Key::PageUp => p.from = p.from.saturating_sub(page as usize),
                Key::PageDown | Key::Char(' ') => p.from += page as usize,
                Key::Home => p.from = 0,
                Key::End => p.from = usize::MAX / 2,
                Key::Enter | Key::Char('q') => return,
                _ => {}
            },
        }
        self.pop.push(p);
    }
    fn yes(&mut self, tag: &str, op: &str, req: &Value) {
        if op.is_empty() {
            return self.put_mode(s(req, "free"));
        }
        self.ask(tag, op, req.clone());
    }
    fn chosen(&mut self, kind: Kind, of: &str, v: &Value) {
        match kind {
            Kind::Chat => match v.as_str() {
                Some("") | None => self.new_chat(),
                Some(id) => self.open_chat(id),
            },
            Kind::Project => {
                self.new_chat();
                self.pid = v.as_str().filter(|p| !p.is_empty()).map(String::from);
                self.pages.clear();
                self.commands_for();
            }
            Kind::Model if of.is_empty() => self.set_model(v),
            Kind::Model => self.team_set(of, "model", json!({"provider": v["provider"], "id": v["id"], "label": v["label"]})),
            Kind::Effort if of.is_empty() => self.set_effort(v.as_str().unwrap_or("")),
            Kind::Effort => self.team_set(of, "thinking", v.clone()),
            Kind::Mode => self.set_mode(v.as_str().unwrap_or("")),
            Kind::Set => {
                // (what never asks again takes the whole word, here as in a chat)
                let sure = self.items().iter().filter(|x| s(x, "key") == of).flat_map(|x| list(x, "options")).any(|o| o["v"] == *v && o["sure"] == json!(true));
                if sure {
                    let (page, pid) = self.sets.last().cloned().unwrap_or_default();
                    let mut p = Pop::ask(PLUS, "Turn on Auto+", "setdo", "set_do", json!({"page": page, "pid": pid, "key": of, "value": v}));
                    p.careful();
                    return self.pop.push(p);
                }
                self.set_do(of, v.clone())
            }
        }
    }
    /// the architect ("architect") or a role
    fn team_set(&mut self, role: &str, key: &str, v: Value) {
        let mut r = json!({"pid": self.pid, key: v});
        if role == "architect" { r["architect"] = json!(true) } else { r["role"] = json!(role) }
        self.ask("tab:Team", "team_set", r);
    }

    // ---------------------------------------------------------------- the lists
    pub(super) fn pick_chat(&mut self) {
        let mut rows = vec![];
        let row = |r: &Value| {
            let end = if at_work(r) { "at work".to_string() } else if s(r, "status") == "waiting" { "waits for you".into() } else if r["unread"].is_object() { "new".into() } else { ago(r["updated"].as_u64().unwrap_or(0)) };
            Row::new(s(r, "title"), end, one(s(r, "last")), json!(s(r, "id")))
        };
        let mut l: Vec<&Value> = self.rows.iter().collect();
        l.sort_by_key(|r| (r["pinned"] != json!(true), std::cmp::Reverse(r["updated"].as_u64().unwrap_or(0))));
        let mine = |r: &&&Value| r["project"].as_str() == self.pid.as_deref();
        rows.extend(l.iter().filter(mine).map(|r| row(r)));
        // the others by their project, those with the newest chat first
        let mut names: Vec<(&str, &str)> = vec![];
        for r in l.iter().filter(|r| !mine(r)) {
            let k = (s(r, "project"), s(r, "projectName"));
            if !names.contains(&k) {
                names.push(k);
            }
        }
        for (p, name) in names {
            rows.push(Row::head(if p.is_empty() { "Without a project" } else { name }));
            rows.extend(l.iter().filter(|r| !mine(r) && s(r, "project") == p).map(|r| row(r)));
        }
        if rows.is_empty() {
            return self.say("There are no chats yet", false);
        }
        let p = Pop::list("Chats", Kind::Chat, rows).at(&json!(self.sid));
        self.pop.push(p);
    }
    pub(super) fn pick_project(&mut self) {
        let mut rows = vec![Row::new("No project", String::new(), "Chats in the folder you are in".into(), json!(""))];
        for p in list(&self.projects, "list") {
            let end = if p["cards"].as_u64().unwrap_or(0) > 0 { "waits for you".to_string() } else if p["paused"].is_string() { "paused".into() } else if p["working"] == json!(true) { "at work".into() } else { String::new() };
            rows.push(Row::new(s(p, "name"), end, format!("{}, {} open tasks", s(p, "folder"), p["openTasks"].as_u64().unwrap_or(0)), json!(s(p, "id"))));
        }
        self.pop.push(Pop::list("Work in", Kind::Project, rows).at(&json!(self.pid.clone().unwrap_or_default())));
    }
    /// `role`: "architect", a role's name, or none for this chat
    pub(super) fn pick_model(&mut self, role: Option<&str>) {
        let (mut rows, mut group) = (vec![], "");
        let l = list(&self.catalog, "list");
        let mut order: Vec<&Value> = l.iter().filter(|m| m["fav"] == json!(true)).collect();
        let first = order.len();
        let mut rest: Vec<&Value> = l.iter().filter(|m| m["fav"] != json!(true)).collect();
        let groups: Vec<&str> = l.iter().map(|m| s(m, "group")).collect();
        rest.sort_by_key(|m| (groups.iter().position(|g| *g == s(m, "group")), m["nth"].as_u64()));
        order.extend(rest);
        // (whichever fits what is asked: for a chat, not for a role)
        let left = &self.catalog["choose"];
        if left.is_object() && role.is_none() {
            rows.push(Row::new(s(left, "label"), String::new(), one(s(left, "say")), left.clone()));
        }
        for (i, m) in order.into_iter().enumerate() {
            if role.is_some() && m["draws"] == json!(true) || role.is_none() && s(m, "note") == "team roles only" {
                continue;
            }
            let head = if i < first { "Favorites" } else { s(m, "group") };
            if head != group {
                group = head;
                rows.push(Row::head(group));
            }
            // (whose it is, where several makers' stand together)
            let note = if i < first && s(m, "note").is_empty() { s(m, "group") } else { s(m, "note") };
            rows.push(Row::new(s(m, "label"), one(note), one(s(m, "say")), m.clone()));
        }
        if rows.is_empty() {
            return self.say("There is no model yet. Vabrik's window helps to get one: /open", true);
        }
        let now = self.model();
        let at = l.iter().chain(Some(left)).find(|m| m["provider"] == now["provider"] && m["id"] == now["id"]).cloned().unwrap_or_default();
        let title = role.map_or("Which model answers".into(), |r| format!("The model of the {}", r));
        self.pop.push(Pop::list_of(&title, Kind::Model, role.unwrap_or(""), rows).at(&at));
    }
    pub(super) fn pick_effort(&mut self, role: Option<(&str, Vec<String>, String)>) {
        let (of, l, now) = role.map_or_else(|| (String::new(), self.levels(), self.effort()), |r| (r.0.to_string(), r.1, r.2));
        if l.is_empty() {
            return self.say("This model has no levels of effort", false);
        }
        let rows = l.iter().map(|x| Row::new(x, String::new(), String::new(), json!(x))).collect();
        self.pop.push(Pop::list_of("How long it thinks", Kind::Effort, &of, rows).at(&json!(now)));
    }
    pub(super) fn pick_mode(&mut self) {
        let t = self.talk.as_ref();
        let no = |m: &str| match m {
            "auto" | "itself" => t.and_then(|t| t.no_auto.clone()),
            "auto+" => t.and_then(|t| t.no_plus.clone()),
            _ => None,
        };
        let plain = self.nocode();
        let rows = plain.then_some(&super::ITSELF).into_iter().chain(MODES.iter().filter(|m| !plain || m.0 == "auto+")).map(|m| Row::new(m.1, String::new(), no(m.0).unwrap_or_else(|| m.2.into()), json!(m.0))).collect();
        let now = self.free();
        self.pop.push(Pop::list("Permission mode", Kind::Mode, rows).at(&json!(now)));
    }

    // ---------------------------------------------------------------- drawing
    pub(super) fn draw_pop(&mut self, g: &mut Grid) {
        let Some(mut p) = self.pop.pop() else { return };
        let l = self.look.clone();
        let w = (g.w - 4).min(match p.what {
            What::Text { .. } | What::Written { .. } => 104,
            What::List { .. } => 92,
            _ => 72,
        });
        let inner = w - 4;
        let x = (g.w - w) / 2;
        let most = g.h - 6;
        // (a press goes to what stands on top)
        self.hits.clear();
        // what is behind it steps back
        for y in 0..g.h {
            g.restyle(0, y, g.w, |s| s.dim());
        }
        g.cursor = None;
        let frame = |g: &mut Grid, high: usize| {
            let y = (g.h - high - 2) / 2;
            g.fill(x, y, w, high + 2, Style::fg(l.text).on(l.bg2));
            let st = Style::fg(l.line);
            g.put(x, y, &format!("╭{}╮", "─".repeat(w - 2)), st);
            for i in 0..high {
                g.put(x, y + 1 + i, "│", st);
                g.put(x + w - 1, y + 1 + i, "│", st);
            }
            g.put(x, y + 1 + high, &format!("╰{}╯", "─".repeat(w - 2)), st);
            y + 1
        };
        let foot = |g: &mut Grid, y: usize, t: &str| {
            let t = cut(t, w - 6);
            g.put(x + 2, y, &format!(" {} ", t), Style::fg(l.muted));
        };
        match &p.what {
            What::List { rows, find, kind, .. } => {
                let shown = p.shown();
                // (a second line where there is something to say)
                let two = |i: usize| !rows[i].head && !matches!(kind, Kind::Chat) && !rows[i].say.is_empty();
                let per = |i: usize| if two(i) { 2 } else { 1 };
                let high = (shown.iter().map(|&i| per(i)).sum::<usize>()).min(most.saturating_sub(4)).max(1);
                let y = frame(g, high + 3);
                g.put(x + 2, y, &p.title, Style::fg(l.accent).bold());
                let e = g.put(x + 2, y + 1, "❯ ", Style::fg(l.accent));
                if find.text.is_empty() {
                    g.put(e, y + 1, "Write to find", Style::fg(l.line));
                } else {
                    g.put_to(e, y + 1, x + w - 2, &find.text, Style::fg(l.text));
                }
                let (_, c) = find.show(inner - 4, 1);
                g.cursor = Some((e + c.0, y + 1));
                // as many as fit, with the chosen one among them
                let at = shown.iter().position(|&i| i == p.sel).unwrap_or(0);
                let size = |k: usize| per(shown[k]);
                let mut from = p.from.min(at);
                while from < at && (from..=at).map(size).sum::<usize>() > high {
                    from += 1;
                }
                // (the name of the first group stays in sight)
                if from == 1 && rows[shown[0]].head && (0..=at).map(size).sum::<usize>() <= high {
                    from = 0;
                }
                let mut yy = y + 3;
                for k in from..shown.len() {
                    let (i, r) = (shown[k], &rows[shown[k]]);
                    if yy + size(k) > y + 3 + high {
                        break;
                    }
                    if r.head {
                        g.put_to(x + 2, yy, x + w - 2, &r.t, Style::fg(l.muted));
                        yy += 1;
                        continue;
                    }
                    let on = i == p.sel;
                    if on {
                        for q in 0..per(i) {
                            g.restyle(x + 1, yy + q, w - 2, |s| s.on(l.chosen));
                        }
                    }
                    self.hits.push(Hit { x, y: yy, w, h: per(i), act: Act::Row(i) });
                    let end = cut(&r.end, inner / 3);
                    g.put(x + 2, yy, if on { "❯" } else { " " }, Style::fg(l.accent));
                    g.put_to(x + 4, yy, x + w - 2, &cut(&r.t, inner.saturating_sub(4 + width(&end))), if on { Style::fg(l.text).bold() } else { Style::fg(l.text) });
                    g.put(x + w - 2 - width(&end), yy, &end, Style::fg(if end == "waits for you" { l.wait } else { l.muted }));
                    if two(i) {
                        g.put_to(x + 4, yy + 1, x + w - 2, &cut(&r.say, inner - 3), Style::fg(l.muted));
                    }
                    yy += per(i);
                }
                if shown.is_empty() {
                    g.put(x + 4, yy, "Nothing like that", Style::fg(l.muted));
                }
                foot(g, y + high + 3, if *kind == Kind::Chat { "Enter opens  Ctrl+R renames  Ctrl+T pins  Ctrl+X deletes  Esc back" } else { "Enter chooses  Esc back" });
                p.high = high;
                p.from = from;
            }
            What::Words { say, edit, .. } => {
                let said = if say.is_empty() { vec![] } else { wrap(&[span(say.clone(), Style::fg(l.muted))], inner, &[]) };
                let h = edit.high(inner - 2).clamp(1, (most.saturating_sub(4 + said.len())).max(1));
                let y = frame(g, said.len() + h + 2);
                g.put_to(x + 2, y, x + w - 2, &p.title, Style::fg(l.accent).bold());
                for (i, t) in said.iter().enumerate() {
                    g.line(x + 2, y + 1 + i, x + w - 2, t);
                }
                let yy = y + 2 + said.len();
                g.put(x + 2, yy, "❯", Style::fg(l.accent));
                let (rows, c) = edit.show(inner - 2, h);
                for (i, r) in rows.iter().enumerate() {
                    g.put_to(x + 4, yy + i, x + w - 1, r, Style::fg(l.text));
                }
                g.cursor = Some((x + 4 + c.0, yy + c.1));
                foot(g, yy + h, "Enter saves  Shift+Enter a new line  Esc back");
            }
            What::Ask { text, yes, careful, .. } => {
                let t = md::lay(text, inner, &l);
                let high = t.len().min(most.saturating_sub(2).max(1));
                let y = frame(g, high + 2);
                p.from = p.from.min(t.len() - high);
                for (i, t) in t.iter().skip(p.from).take(high).enumerate() {
                    g.line(x + 2, y + i, x + w - 2, t);
                }
                let yy = y + high + 1;
                (p.high, p.more) = (high, t.len() > high + p.from);
                if p.more {
                    g.put_to(x + 2, yy - 1, x + w - 2, &format!("{} more lines, Down shows them", t.len() - high - p.from), Style::fg(l.warn));
                }
                if *careful {
                    let e = g.put(x + 2, yy, "Type yes and press Enter: ", Style::fg(l.warn));
                    g.put(e, yy, &"yes"[..p.sel.min(3)], Style::fg(l.text).bold());
                    g.cursor = Some((e + p.sel.min(3), yy));
                    foot(g, yy + 1, &format!("{}   Esc cancels", yes));
                } else {
                    let a = g.put(x + 2, yy, "y", Style::fg(l.accent).bold());
                    let a = g.put(a + 1, yy, yes, Style::fg(l.text));
                    self.hits.push(Hit { x: x + 2, y: yy, w: a - x, h: 1, act: Act::Key('y') });
                    let b = g.put(a + 3, yy, "n", Style::fg(l.accent).bold());
                    let c = g.put(b + 1, yy, "no", Style::fg(l.text));
                    self.hits.push(Hit { x: a + 3, y: yy, w: c - a, h: 1, act: Act::Key('n') });
                }
            }
            What::Text { .. } | What::Written { .. } => {
                let lines = match &p.what {
                    What::Text { lines } => lines.clone(),
                    What::Written { text } => md::lay(text, inner, &l),
                    _ => vec![],
                };
                let high = lines.len().min(most - 2).max(1);
                let y = frame(g, high + 2);
                g.put_to(x + 2, y, x + w - 2, &p.title, Style::fg(l.accent).bold());
                p.from = p.from.min(lines.len().saturating_sub(high));
                for (i, t) in lines.iter().skip(p.from).take(high).enumerate() {
                    g.line(x + 2, y + 2 + i, x + w - 2, t);
                }
                let more = lines.len().saturating_sub(high + p.from);
                if more == 0 && !p.card.is_empty() {
                    self.read.insert(p.card.clone());
                }
                foot(g, y + 2 + high, &if more > 0 { format!("{} more lines below  Esc back", more) } else { "Esc back".to_string() });
                p.high = high;
            }
        }
        self.pop.push(p);
    }
}
