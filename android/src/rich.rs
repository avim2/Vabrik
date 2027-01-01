// Text as models write it: bold, code, headings, lists, tables, quotes, links to press, and emoji in colour. egui's fonts
// have one colour, so an emoji is a gap in the line, and the phone's own picture of it is painted there (`EMOJI`).
use crate::ink::Ink;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Rect, Response, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// how this device draws one emoji: its letters and how many pixels high -> the picture. Set once at the start (app.rs);
/// without it (the simulator) an emoji is drawn with the font's own one-coloured sign, if it has one
pub type Draw = Box<dyn Fn(&str, u32) -> Option<egui::ColorImage> + Send + Sync>;
pub static EMOJI: OnceLock<Draw> = OnceLock::new();

/// may a sign be a picture by itself?
fn pictured(c: char) -> bool {
    matches!(c as u32,
        0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1
        | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA | 0x26FD | 0x2705
        | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55
        | 0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A | 0x1F1E6..=0x1F1FF | 0x1F201 | 0x1F21A | 0x1F22F | 0x1F232..=0x1F236 | 0x1F238..=0x1F23A
        | 0x1F250..=0x1F251 | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F7E0..=0x1F7EB | 0x1F90C..=0x1F9FF | 0x1FA70..=0x1FAFF)
}
/// may a sign be a picture when the next one asks for it (U+FE0F)?
fn may(c: char) -> bool {
    pictured(c) || matches!(c as u32, 0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x2328 | 0x23CF..=0x23FA | 0x24C2 | 0x25AA..=0x25FE | 0x2600..=0x27BF | 0x2934..=0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F170..=0x1F1FF | 0x1F202 | 0x1F237)
}
/// where the emoji of a text are: byte ranges, each one picture (with its skin tone, its joined parts, a flag's two halves)
pub fn emoji(t: &str) -> Vec<Range<usize>> {
    let l: Vec<(usize, char)> = t.char_indices().collect();
    let end = |i: usize| l.get(i).map_or(t.len(), |(b, _)| *b);
    let at = |i: usize| l.get(i).map(|(_, c)| *c as u32).unwrap_or(0);
    let mut out = vec![];
    let mut i = 0;
    while i < l.len() {
        let c = l[i].1;
        let start = i;
        // a key: 1 + FE0F + 20E3
        if matches!(c, '0'..='9' | '#' | '*') && (at(i + 1) == 0x20E3 || (at(i + 1) == 0xFE0F && at(i + 2) == 0x20E3)) {
            i += if at(i + 1) == 0x20E3 { 2 } else { 3 };
            out.push(l[start].0..end(i));
            continue;
        }
        let asked = at(i + 1) == 0xFE0F && may(c);
        if !asked && !(pictured(c) && at(i + 1) != 0xFE0E) {
            i += 1;
            continue;
        }
        let flag = |x: u32| (0x1F1E6..=0x1F1FF).contains(&x);
        if flag(c as u32) {
            i += if flag(at(i + 1)) { 2 } else { 1 };
        } else {
            i += 1;
            loop {
                match at(i) {
                    0xFE0F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F => i += 1,
                    // joined with the next sign
                    0x200D if l.get(i + 1).is_some_and(|(_, c)| may(*c) || pictured(*c)) => i += 2,
                    _ => break,
                }
            }
        }
        out.push(l[start].0..end(i));
    }
    out
}

/// from one line of a text to the next, for letters 1 high. The owner, 26 Dec 2026: the lines were "a bit cramped"; the app they like
/// to read in has 2.7 times the height of an x between them, and this had 2.1
pub const LEAD: f32 = 1.45;

/// a text under construction: egui's own job, and what its fonts cannot do
#[derive(Default)]
pub struct Text {
    job: egui::text::LayoutJob,
    size: f32,
    chars: usize,
    /// (at which letter, the emoji, how high)
    emoji: Vec<(usize, String, f32)>,
    links: Vec<(Range<usize>, String)>,
}
fn fmt(font: FontId, color: Color32, background: Color32) -> egui::TextFormat {
    egui::TextFormat { font_id: font, color, background, ..Default::default() }
}
impl Text {
    pub fn new(t: &str, font: FontId, col: Color32) -> Text {
        let mut x = Text { size: font.size, ..Default::default() };
        x.push(t, &fmt(font, col, Color32::TRANSPARENT));
        x
    }
    /// for a field that is written in: as many letters as `t` has, so that every place in it stays the same place
    fn typed(t: &str, font: &FontId, col: Color32) -> Text {
        let f = fmt(font.clone(), col, Color32::TRANSPARENT);
        let mut x = Text::default();
        let mut from = 0;
        for r in emoji(t) {
            x.plain(&t[from..r.start], &f);
            x.emoji.push((x.chars, t[r.clone()].to_string(), font.size));
            x.plain("\u{2003}", &egui::TextFormat { font_id: FontId::new(font.size * 1.22, font.family.clone()), ..f.clone() });
            // (the emoji's other signs take no room)
            x.plain(&"\u{200B}".repeat(t[r.clone()].chars().count() - 1), &f);
            from = r.end;
        }
        x.plain(&t[from..], &f);
        x
    }
    /// with **bold**, `code` and [links](https://...)
    pub fn marked(t: &str, font: FontId, col: Color32) -> Text {
        let mut x = Text { size: font.size, ..Default::default() };
        x.inline(t, &font, col);
        x
    }
    fn push(&mut self, t: &str, f: &egui::TextFormat) {
        let mut from = 0;
        if EMOJI.get().is_some() {
            for r in emoji(t) {
                self.plain(&t[from..r.start], f);
                self.emoji.push((self.chars, t[r.clone()].to_string(), f.font_id.size));
                // (as wide as it is high, and a line may break beside it, not in it)
                self.plain("\u{2003}", &egui::TextFormat { font_id: FontId::new(f.font_id.size * 1.22, f.font_id.family.clone()), ..f.clone() });
                from = r.end;
            }
        }
        self.plain(&t[from..], f);
    }
    fn plain(&mut self, t: &str, f: &egui::TextFormat) {
        if !t.is_empty() {
            self.job.append(t, 0.0, f.clone());
            self.chars += t.chars().count();
        }
    }
    fn inline(&mut self, t: &str, font: &FontId, col: Color32) {
        self.part(t, font, col, false)
    }
    /// a stretch of a line in one font: what has a mark of its own is taken out of it, and may have marks in it again
    fn part(&mut self, t: &str, font: &FontId, col: Color32, slanted: bool) {
        let plain = egui::TextFormat { italics: slanted, ..fmt(font.clone(), col, Color32::TRANSPARENT) };
        // (`from`: up to there it is known to be plain)
        let (mut rest, mut from) = (t, 0);
        while let Some(i) = rest[from..].find(['\\', '`', '*', '[', '<', 'h']).map(|i| i + from) {
            let (l, before) = (&rest[i..], rest[..i].chars().next_back());
            let word = before.is_some_and(char::is_alphanumeric);
            let used = match l.as_bytes()[0] {
                // a sign that is meant as itself (not the backslash of a place on a PC: "D:\\shop")
                b'\\' if before != Some(':') && l[1..].starts_with(['*', '_', '[', ']', '`', '#', '(', ')', '$', '~', '<', '>', '|', '{', '}']) || l[1..].starts_with('.') && before.is_some_and(|c| c.is_ascii_digit()) => {
                    self.push(&rest[..i], &plain);
                    self.push(&l[1..2], &plain);
                    2
                }
                b'`' => {
                    let n = l.bytes().take_while(|b| *b == b'`').count();
                    match l[n..].find(&l[..n]) {
                        Some(e) => {
                            self.push(&rest[..i], &plain);
                            self.push(&l[n..n + e], &fmt(mono(font.size - 2.0), PRE_TEXT(), BG3()));
                            2 * n + e
                        }
                        None => 0,
                    }
                }
                b'*' => match starred(l, word) {
                    Some((n, inner)) => {
                        self.push(&rest[..i], &plain);
                        self.part(inner, &if n > 1 { strong(font.size) } else { font.clone() }, col, slanted || n != 2);
                        2 * n + inner.len()
                    }
                    None => 0,
                },
                // [words](address)
                b'[' => match linked(l) {
                    Some((words, u, n)) => {
                        self.push(&rest[..i], &plain);
                        let begin = self.chars;
                        let web = is_web(u);
                        self.push(words, &egui::TextFormat { color: if web { ACCENT() } else { col }, ..plain.clone() });
                        if web {
                            self.links.push((begin..self.chars, u.to_string()));
                        }
                        n
                    }
                    None => 0,
                },
                // an address by itself, also in <...>
                c @ (b'<' | b'h') => match address(&l[(c == b'<') as usize..]).filter(|u| !word && (c == b'h' || l[1 + u.len()..].starts_with('>'))) {
                    Some(u) => {
                        self.push(&rest[..i], &plain);
                        let begin = self.chars;
                        self.push(u, &egui::TextFormat { color: ACCENT(), ..plain.clone() });
                        self.links.push((begin..self.chars, u.to_string()));
                        u.len() + if c == b'<' { 2 } else { 0 }
                    }
                    None => 0,
                },
                _ => 0,
            };
            if used > 0 {
                (rest, from) = (&l[used..], 0);
            } else {
                // (a run of stars is looked at once)
                from = i + l.bytes().take_while(|b| matches!(b, b'*' | b'`')).count().max(1);
            }
        }
        self.push(rest, &plain);
    }

    fn lay(mut self, p: &egui::Painter, w: f32, one_line: bool) -> Laid {
        self.job.wrap = if one_line { egui::text::TextWrapping::truncate_at_width(w.max(10.0)) } else { egui::text::TextWrapping { max_width: w.max(10.0), ..Default::default() } };
        if !one_line {
            // (every letter of it, also an emoji: a line with one is as high as the others)
            self.job.sections.iter_mut().for_each(|s| s.format.line_height = Some(self.size * LEAD));
        }
        Laid { galley: p.layout_job(self.job), emoji: self.emoji, links: self.links }
    }
    /// shown at the width there is; a press on a link opens it, a long press copies `all`
    pub fn show(self, ui: &mut Ui, all: &str) -> Response {
        let l = self.lay(ui.painter(), ui.available_width(), false);
        let (r, resp) = ui.allocate_exact_size(l.galley.size(), Sense::click());
        l.paint(ui.painter(), r.min);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, l.galley.text()));
        if let (true, Some(at)) = (resp.clicked(), resp.interact_pointer_pos()) {
            l.press(ui, at - r.min);
        }
        if resp.long_touched() || resp.secondary_clicked() {
            copy(ui.ctx(), all);
        }
        resp
    }
}
fn is_web(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}
/// *slanted*, **bold** or ***both*** at the beginning of `l`: how many stars, and what is between them. `word`: a letter stands right
/// before them (2*3*4 is a sum)
fn starred(l: &str, word: bool) -> Option<(usize, &str)> {
    (1..=l.bytes().take_while(|b| *b == b'*').count().min(3)).rev().find_map(|n| {
        let (inner, mark) = (&l[n..], &l[..n]);
        let e = inner.find(mark).filter(|e| *e > 0)?;
        let after = &inner[e + n..];
        // (bold is taken as it always was; one star alone is often only a star)
        let ok = n > 1 || !word && !inner.starts_with(char::is_whitespace) && !inner[..e].ends_with(char::is_whitespace) && !inner[..e].contains('\n') && !after.starts_with(|c: char| c == '*' || c.is_alphanumeric());
        ok.then_some((n, &inner[..e]))
    })
}
/// up to the bracket that closes the one `l` begins with
fn closed(l: &str, open: char, close: char) -> Option<usize> {
    let mut deep = 0;
    for (i, c) in l.char_indices() {
        if c == open {
            deep += 1;
        } else if c == close {
            deep -= 1;
            if deep == 0 {
                return Some(i);
            }
        } else if c == '\n' {
            return None;
        }
    }
    None
}
/// "[words](address)" at the beginning of `l`: the words, the address, and how long all of it is
fn linked(l: &str) -> Option<(&str, &str, usize)> {
    let a = closed(l, '[', ']').filter(|a| *a > 1)?;
    let to = l[a + 1..].strip_prefix('(').map(|_| &l[a + 1..])?;
    let b = closed(to, '(', ')')?;
    let u = to[1..b].trim();
    // (behind the address may stand what is said while the mouse is over it)
    let (u, more) = u.split_once(char::is_whitespace).unwrap_or((u, ""));
    (more.is_empty() || more.trim_start().starts_with(['"', '\''])).then_some((&l[1..a], u.trim_start_matches('<').trim_end_matches('>'), a + 1 + b + 1))
}
/// a web address at the beginning of `l`, without the marks that end the sentence it stands in
fn address(l: &str) -> Option<&str> {
    let begins = ["https://", "http://"].into_iter().find(|p| l.starts_with(p))?.len();
    let mut u = &l[..l.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '|' | '\\')).unwrap_or(l.len())];
    loop {
        let count = |c: char| u.chars().filter(|x| *x == c).count();
        let cut = match u.chars().next_back()? {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '~' | '\u{2026}' => true,
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            _ => false,
        };
        if !cut {
            break;
        }
        u = &u[..u.len() - u.chars().next_back().map_or(1, char::len_utf8)];
    }
    (u.len() > begins).then_some(u)
}
/// a text that is laid out and can be painted anywhere
pub struct Laid {
    galley: Arc<egui::Galley>,
    emoji: Vec<(usize, String, f32)>,
    links: Vec<(Range<usize>, String)>,
}
impl Laid {
    pub fn size(&self) -> Vec2 {
        self.galley.size()
    }
    /// a press at this place in it: a link opens
    fn press(&self, ui: &Ui, at: Vec2) {
        let n = self.galley.cursor_from_pos(at).index;
        if let Some((_, u)) = self.links.iter().find(|(x, _)| x.contains(&n.into())) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(u));
        }
    }
    pub fn paint(&self, p: &egui::Painter, at: egui::Pos2) {
        p.galley(at, self.galley.clone(), TEXT());
        self.pictures(p, at);
    }
    fn pictures(&self, p: &egui::Painter, at: egui::Pos2) {
        let n = self.galley.text().chars().count();
        for (i, e, h) in &self.emoji {
            // (cut off at the end of a line)
            if *i >= n {
                break;
            }
            let r = self.galley.pos_from_cursor(egui::text::CCursor::new(*i));
            let c = at + vec2(r.left() + h * 0.61, r.center().y);
            if let Some(t) = picture(p.ctx(), e, *h) {
                p.image(t, Rect::from_center_size(c, Vec2::splat(h * 1.16)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }
}
/// a field that is written in, with its emoji in colour; `lines`: more than one; `with`: how it should be
pub fn edit(ui: &mut Ui, text: &mut String, font: FontId, lines: bool, with: impl for<'t> FnOnce(egui::TextEdit<'t>) -> egui::TextEdit<'t>) -> Response {
    if EMOJI.get().is_none() && !lines {
        return ui.add(with(egui::TextEdit::singleline(text)).font(font));
    }
    let mut seen = vec![];
    let mut lay = |ui: &Ui, t: &dyn egui::TextBuffer, w: f32| {
        let mut x = if EMOJI.get().is_some() { Text::typed(t.as_str(), &font, TEXT()) } else { Text::new(t.as_str(), font.clone(), TEXT()) };
        if x.job.sections.is_empty() {
            // (an empty field is as high as one with a letter in it)
            x.job.append("", 0.0, fmt(font.clone(), TEXT(), Color32::TRANSPARENT));
        }
        if lines {
            x.job.sections.iter_mut().for_each(|s| s.format.line_height = Some(font.size * LEAD));
        }
        x.job.wrap.max_width = if lines { w } else { f32::INFINITY };
        x.job.break_on_newline = lines;
        seen = std::mem::take(&mut x.emoji);
        ui.painter().layout_job(x.job)
    };
    let te = if lines { egui::TextEdit::multiline(text) } else { egui::TextEdit::singleline(text) };
    let out = with(te).font(font.clone()).layouter(&mut lay).show(ui);
    // (typing.rs finds the letter under a finger with it)
    ui.data_mut(|d| d.insert_temp(crate::typing::letters(out.response.response.id), (out.galley.clone(), out.galley_pos)));
    Laid { galley: out.galley, emoji: seen, links: vec![] }.pictures(&ui.painter().with_clip_rect(out.text_clip_rect), out.galley_pos);
    out.response.response
}
/// one line, cut with dots where it does not fit
pub fn line(p: &egui::Painter, t: &str, font: FontId, col: Color32, w: f32) -> Laid {
    Text::new(&t.replace(['\n', '\r'], " "), font, col).lay(p, w, true)
}
/// several lines at most `w` wide
pub fn block(p: &egui::Painter, t: &str, font: FontId, col: Color32, w: f32) -> Laid {
    Text::new(t, font, col).lay(p, w, false)
}
/// into the clipboard, and say so (app.rs reads the word)
pub fn copy(ctx: &egui::Context, t: &str) {
    ctx.copy_text(t.to_string());
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with("copied"), true));
}

type Pictures = HashMap<(String, u32), Option<egui::TextureHandle>>;
fn picture(ctx: &egui::Context, e: &str, h: f32) -> Option<egui::TextureId> {
    let px = (h * 1.16 * ctx.pixels_per_point()).round().clamp(8.0, 256.0) as u32;
    let id = egui::Id::NULL.with("emoji");
    let all: Arc<egui::mutex::Mutex<Pictures>> = ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<egui::mutex::Mutex<Pictures>>>(id).clone());
    let key = (e.to_string(), px);
    if let Some(t) = all.lock().get(&key) {
        return t.as_ref().map(|t| t.id());
    }
    let t = EMOJI.get().and_then(|f| f(e, px)).map(|i| ctx.load_texture("emoji", i, egui::TextureOptions::LINEAR));
    let id = t.as_ref().map(|t| t.id());
    all.lock().insert(key, t);
    id
}

// ---------------------------------------------------------------- markdown, the part an agent's message uses
const SIZE: f32 = 16.0;

/// paragraphs, headings, lists, quotes, tables and fenced code
pub fn markdown(ui: &mut Ui, text: &str, col: Color32) {
    markdown_in(ui, text, col, SIZE);
}
/// what a model thought: words, and code as in an answer, only quieter and smaller
pub fn thought(ui: &mut Ui, text: &str) {
    let short: String = text.trim().chars().take(6000).collect();
    markdown_in(ui, &short, over(BG(), TEXT(), 0.62), 14.5);
}
/// ... in letters of another size
pub fn markdown_in(ui: &mut Ui, text: &str, col: Color32, size: f32) {
    let mut code: Option<(String, String)> = None;
    let (mut para, mut table) = (String::new(), Vec::<Vec<String>>::new());
    let flush = |ui: &mut Ui, para: &mut String, table: &mut Vec<Vec<String>>| {
        if !para.trim().is_empty() {
            Text::marked(para.trim_end(), sans(size), col).show(ui, text);
        }
        para.clear();
        if !table.is_empty() {
            grid(ui, table, col, text);
            table.clear();
        }
    };
    for l in text.lines() {
        if let Some((_, c)) = code.as_mut() {
            if l.trim_start().starts_with("```") {
                let (name, c) = code.take().unwrap_or_default();
                code_block(ui, &name, c.trim_end());
            } else {
                c.push_str(l);
                c.push('\n');
            }
            continue;
        }
        let t = l.trim_start();
        let ind = (l.len() - t.len()).min(12) as f32;
        if t.starts_with('|') && t.trim_end().len() > 1 {
            if !para.trim().is_empty() {
                flush(ui, &mut para, &mut table);
            }
            table.push(cells(t));
            continue;
        }
        if !table.is_empty() {
            flush(ui, &mut para, &mut table);
        }
        if let Some(name) = t.strip_prefix("```") {
            flush(ui, &mut para, &mut table);
            code = Some((name.trim().to_string(), String::new()));
        } else if t.is_empty() {
            flush(ui, &mut para, &mut table);
        } else if let Some(h) = heading_of(t) {
            flush(ui, &mut para, &mut table);
            ui.add_space(GAP);
            Text::marked(h, strong(size + 1.5), col).show(ui, text);
        } else if matches!(t.trim_end(), "---" | "***" | "___") {
            flush(ui, &mut para, &mut table);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, LINE()));
        } else if let Some(q) = t.strip_prefix('>') {
            flush(ui, &mut para, &mut table);
            ui.horizontal_top(|ui| {
                ui.add_space(EDGE);
                let r = Text::marked(q.trim_start(), sans(size), PRE_TEXT()).show(ui, text).rect;
                ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() - 14.0, r.top()), pos2(r.left() - 12.0, r.bottom())), 0.0, LINE());
            });
        } else if let Some((b, r)) = bullet(t) {
            flush(ui, &mut para, &mut table);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(ind * 4.0);
                ui.label(egui::RichText::new(b).font(strong(size - 0.5)).line_height(Some(size * LEAD)).color(MUTED()));
                Text::marked(r, sans(size), col).show(ui, text);
            });
        } else {
            para.push_str(l);
            para.push('\n');
        }
    }
    if let Some((name, c)) = code {
        code_block(ui, &name, c.trim_end());
    }
    flush(ui, &mut para, &mut table);
}
fn heading_of(t: &str) -> Option<&str> {
    let n = t.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&n).then(|| t[n..].strip_prefix(' ')).flatten()
}
fn bullet(t: &str) -> Option<(&str, &str)> {
    if let Some(r) = t.strip_prefix("- ").or(t.strip_prefix("* ")).or(t.strip_prefix("\u{2022} ")) {
        return Some(("\u{2022}", r));
    }
    let n = t.find(". ")?;
    (n > 0 && n < 4 && t[..n].bytes().all(|b| b.is_ascii_digit())).then(|| (&t[..n + 1], &t[n + 2..]))
}
fn cells(t: &str) -> Vec<String> {
    let t = t.trim().trim_start_matches('|');
    t.strip_suffix('|').unwrap_or(t).split('|').map(|c| c.trim().to_string()).collect()
}
/// a table as wide as the screen: each column gets room by what it holds, and what does not fit goes on below
fn grid(ui: &mut Ui, rows: &[Vec<String>], col: Color32, all: &str) {
    let rule = |r: &Vec<String>| r.iter().all(|c| !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':' | b' ')));
    let head = rows.get(1).is_some_and(rule);
    let rows: Vec<&Vec<String>> = rows.iter().filter(|r| !rule(r)).collect();
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if n == 0 {
        return;
    }
    let w = ui.available_width();
    let gap = 14.0;
    let room = (w - 24.0 - gap * (n as f32 - 1.0)).max(40.0);
    let want: Vec<f32> = (0..n).map(|i| rows.iter().map(|r| r.get(i).map_or(0, |c| c.chars().count())).max().unwrap_or(1).clamp(3, 40) as f32).collect();
    let sum: f32 = want.iter().sum();
    let widths: Vec<f32> = want.iter().map(|x| room * x / sum).collect();
    egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(w - 24.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (y, r) in rows.iter().enumerate() {
            let laid: Vec<Laid> = (0..n)
                .map(|i| {
                    let t = r.get(i).map(String::as_str).unwrap_or("");
                    let x = if head && y == 0 { Text::marked(t, strong(14.0), MUTED()) } else { Text::marked(t, sans(14.5), col) };
                    x.lay(ui.painter(), widths[i], false)
                })
                .collect();
            let h = laid.iter().map(|l| l.size().y).fold(0.0, f32::max) + 14.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(w - 24.0, h), Sense::click());
            if y > 0 {
                ui.painter().line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, LINE()));
            }
            let mut x = rect.left();
            for (i, l) in laid.iter().enumerate() {
                let at = pos2(x, rect.top() + 7.0);
                l.paint(ui.painter(), at);
                if let Some(p) = resp.interact_pointer_pos().filter(|p| resp.clicked() && Rect::from_min_size(at, l.size()).contains(*p)) {
                    l.press(ui, p - at);
                }
                x += widths[i] + gap;
            }
            if resp.long_touched() || resp.secondary_clicked() {
                copy(ui.ctx(), all);
            }
        }
    });
}
/// code with its name and a way to take it along
pub fn code_block(ui: &mut Ui, name: &str, t: &str) {
    code_as(ui, name, name, t)
}
/// the same with a heading of its own, and `of`: the language it is in (ink.rs)
pub fn code_as(ui: &mut Ui, name: &str, of: &str, t: &str) {
    code_frame().show(ui, |ui| {
        let w = ui.available_width();
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = TIGHT;
        let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        if !name.is_empty() {
            line(ui.painter(), name, sans(12.5), MUTED(), w - 50.0).paint(ui.painter(), pos2(r.left(), r.top() + 2.0));
        }
        let hit = Rect::from_center_size(pos2(r.right() - 9.0, r.center().y), vec2(40.0, 34.0));
        let c = ui.interact(hit, ui.scope_id().with(("copy", t.len(), r.top() as i32)), Sense::click());
        c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Copy the code"));
        icon(ui.painter(), Ic::Copy, pos2(r.right() - 9.0, r.center().y), 17.0, if c.is_pointer_button_down_on() || c.hovered() { TEXT() } else { MUTED() });
        if c.clicked() {
            copy(ui.ctx(), t);
        }
        ui.add(egui::Label::new(coloured(of, t, 13.0)).wrap());
    });
}
/// a piece of code in the colours of the look (ink.rs)
pub fn coloured(name: &str, t: &str, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (r, k) in crate::ink::pieces(name, t) {
        let (font, c) = match k {
            Some(Ink::Word) => (mono(size), ACCENT()),
            Some(Ink::Text) => (mono(size), CODE_TEXT()),
            Some(Ink::Number) => (mono(size), CODE_NUM()),
            Some(Ink::Note) => (mono_note(size), MUTED()),
            Some(Ink::Place) => (mono(size), MUTED()),
            None => (mono(size), PRE_TEXT()),
        };
        job.append(&t[r], 0.0, egui::TextFormat { line_height: Some(size * LEAD), ..fmt(font, c, Color32::TRANSPARENT) });
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_is_found_whole() {
        let l = |t: &str| emoji(t).into_iter().map(|r| t[r].to_string()).collect::<Vec<_>>();
        assert_eq!(l("Done! \u{1F389} Next \u{1F44D}\u{1F3FD}."), ["\u{1F389}", "\u{1F44D}\u{1F3FD}"]);
        // a family, a flag, a key, a heart that asks to be a picture
        assert_eq!(l("a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b"), ["\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"]);
        assert_eq!(l("\u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7}"), ["\u{1F1E9}\u{1F1EA}", "\u{1F1EB}\u{1F1F7}"]);
        assert_eq!(l("1\u{FE0F}\u{20E3} and \u{2764}\u{FE0F}"), ["1\u{FE0F}\u{20E3}", "\u{2764}\u{FE0F}"]);
        // plain signs stay letters
        assert_eq!(l("5 # 3 * \u{2713} \u{2192} \u{2764} \u{26BD}\u{FE0E} \u{20AC}"), Vec::<String>::new());
    }
    /// in a field every place in the text must stay the same place, or the cursor goes astray
    #[test]
    fn a_field_with_emoji_has_as_many_letters_as_its_text() {
        for t in ["", "plain", "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b", "\u{1F1E9}\u{1F1EA}x 1\u{FE0F}\u{20E3}", "\u{1F389}\u{1F389}\nnext \u{1F44D}\u{1F3FD}"] {
            let x = Text::typed(t, &sans(16.0), TEXT());
            assert_eq!(x.job.text.chars().count(), t.chars().count(), "{:?}", t);
            for (at, e, _) in &x.emoji {
                assert_eq!(t.chars().skip(*at).take(e.chars().count()).collect::<String>(), *e);
            }
        }
    }
    /// the owner found the lines "a bit cramped" (26 Dec 2026): a text of several lines has room between them, also with an emoji or a
    /// bold word in it, and its letters are the ones the owner chose
    #[test]
    fn lines_of_a_text_have_room_between_them() {
        let ctx = egui::Context::default();
        crate::theme::setup(&ctx, true);
        let mut rows = vec![];
        let _ = ctx.run_ui(Default::default(), |ui| {
            let t = "The first words, **some of them bold**, then more and more \u{1F389} until there are several lines of them to look at.";
            let l = Text::marked(t, sans(16.0), TEXT()).lay(ui.painter(), 200.0, false);
            rows = l.galley.rows.iter().map(|r| r.pos.y).collect();
        });
        assert!(rows.len() > 3, "{:?}", rows);
        assert!(rows.windows(2).all(|w| (w[1] - w[0] - 16.0 * LEAD).abs() < 1.0), "{:?}", rows);
        assert!(LEAD >= 1.4);
        assert_eq!(ctx.fonts(|f| f.definitions().families[&egui::FontFamily::Proportional][0].clone()), "letters");
    }
    /// the owner's picture of 26 Dec 2026: code in a model's thoughts stood there as words, with its "```rust"
    #[test]
    fn code_in_a_thought_has_its_box_and_its_colours() {
        let ctx = egui::Context::default();
        crate::theme::setup(&ctx, true);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 850.0))), ..Default::default() };
        let o = ctx.run_ui(input, |ui| thought(ui, "And landing:\n```rust\n    // back on the ground\n    let y = 0.0;\n```\nThat is it."));
        fn texts(s: &egui::Shape, l: &mut Vec<(String, usize)>) {
            match s {
                egui::Shape::Text(t) => l.push((t.galley.job.text.clone(), t.galley.job.sections.iter().map(|s| s.format.color).collect::<std::collections::HashSet<_>>().len())),
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, l)),
                _ => {}
            }
        }
        let mut l = vec![];
        o.shapes.iter().for_each(|s| texts(&s.shape, &mut l));
        let code = l.iter().find(|t| t.0.contains("let y")).unwrap();
        assert!(!code.0.contains("landing") && !code.0.contains("rust") && code.1 >= 3, "{:?}", l);
        assert!(l.iter().any(|t| t.0 == "rust") && !l.iter().any(|t| t.0.contains("```")), "{:?}", l);
    }
    #[test]
    fn tables_lists_and_headings_are_known() {
        assert_eq!(cells("| a | b c |"), ["a", "b c"]);
        assert_eq!(cells("| a | |"), ["a", ""]);
        assert_eq!(bullet("12. twelve"), Some(("12.", "twelve")));
        assert_eq!(bullet("2026. a year"), None);
        assert_eq!((heading_of("### Three"), heading_of("#tag"), heading_of("####### seven")), (Some("Three"), None, None));
    }
    #[test]
    fn links_are_words_to_press() {
        let t = Text::marked("see [the docs](https://example.com/a) and [1] or [x](file:///c)", sans(16.0), TEXT());
        assert_eq!(t.job.text, "see the docs and [1] or x");
        assert_eq!(t.links, [(4..12, "https://example.com/a".to_string())]);
    }

    /// marks that models write: an address by itself, one with brackets in it, slanted words, a sign that is meant as itself, and
    /// marks inside of others. And what only looks like one stays as it was written
    #[test]
    fn marks_are_read_and_the_rest_stays() {
        let of = |t: &str| {
            let x = Text::marked(t, sans(16.0), TEXT());
            let l: Vec<String> = x.links.iter().map(|(r, u)| format!("{}={}", x.job.text.chars().skip(r.start).take(r.len()).collect::<String>(), u)).collect();
            let slanted: String = x.job.sections.iter().filter(|s| s.format.italics).map(|s| &x.job.text[s.byte_range.start.0..s.byte_range.end.0]).collect();
            (x.job.text.clone(), l.join(" "), slanted)
        };
        let is = |t: &str, text: &str, links: &str, slanted: &str| assert_eq!(of(t), (text.to_string(), links.to_string(), slanted.to_string()), "{}", t);
        is("See https://a.example/x_(y), then go.", "See https://a.example/x_(y), then go.", "https://a.example/x_(y)=https://a.example/x_(y)", "");
        is("(http://a.example)", "(http://a.example)", "http://a.example=http://a.example", "");
        is("<https://a.example/b>.", "https://a.example/b.", "https://a.example/b=https://a.example/b", "");
        is("[the (big) map](https://a.example/m_(1)) here", "the (big) map here", "the (big) map=https://a.example/m_(1)", "");
        is("[a [b]](https://a.example \"title\")", "a [b]", "a [b]=https://a.example", "");
        is("this is *not so* bad", "this is not so bad", "", "not so");
        is("***both*** and **bold *with* it**", "both and bold with it", "", "bothwith");
        is(r"\[1\] and 1\. and a\_b", "[1] and 1. and a_b", "", "");
        for raw in ["2*3*4 = 24", "5 * 3 * 2", "*.txt, *.rs and *", r"D:\shop\html", "the http:// part", "a [b] c", "[ ](x", "h*", "`open", "** alone"] {
            is(raw, raw, "", "");
        }
        assert_eq!(of("**`npm test`** and `a*b*c`").0, "npm test and a*b*c");
    }

    /// what every picture of a long chat costs (a list that runs is drawn anew for each): `-- --ignored --nocapture a_long_chat`
    #[test]
    #[ignore]
    fn a_long_chat_costs_this_much_a_picture() {
        let ctx = egui::Context::default();
        crate::theme::setup(&ctx, true);
        let one = "The **parser** reads `tokens` one by one, and what it cannot read it leaves as it is.\n\n- first the words\n- then the *numbers*\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\nA second paragraph that is long enough to fill three lines of a phone's screen, so that there is something to break and to lay out, as in a real answer.";
        let chat: Vec<String> = (0..300).map(|n| format!("Answer {}. {}", n, one)).collect();
        let frame = |t: f64| {
            let input = egui::RawInput { time: Some(t), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 850.0))), ..Default::default() };
            let t0 = std::time::Instant::now();
            let mut o = ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical().vertical_scroll_offset(20000.0 + t as f32 * 1000.0).show(ui, |ui| chat.iter().for_each(|c| markdown(ui, c, egui::Color32::WHITE)));
            });
            let a = t0.elapsed();
            let n = ctx.tessellate(std::mem::take(&mut o.shapes), 2.6).len();
            (a, t0.elapsed() - a, n)
        };
        frame(0.0);
        let l: Vec<_> = (1..30).map(|i| frame(i as f64 / 60.0)).collect();
        let mid = |f: &dyn Fn(&(std::time::Duration, std::time::Duration, usize)) -> std::time::Duration| {
            let mut v: Vec<_> = l.iter().map(f).collect();
            v.sort();
            v[v.len() / 2]
        };
        println!("300 answers: laid out in {:?}, made into triangles in {:?}, {} parts", mid(&|x| x.0), mid(&|x| x.1), l[0].2);
    }
}
