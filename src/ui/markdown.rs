// Markdown for assistant text (headings, fences with a copy button, lists, quotes, tables, links, `code`, bold, italic),
// never raw HTML, plus search-word highlighting inside any text run.
use super::theme::*;
use crate::search::lower_keep;
use crate::util::clip;
use eframe::egui::{self, text::LayoutJob, Align, Color32, FontId, Frame, RichText, Stroke, TextFormat, Ui};
use std::ops::Range;
use std::sync::Arc;

/// ranges (char offsets) of every word in text, merged
pub fn hl_ranges(text: &str, words: &[Vec<char>]) -> Vec<(usize, usize)> {
    if words.is_empty() {
        return vec![];
    }
    let low = lower_keep(text);
    let mut raw = vec![];
    for w in words {
        if w.is_empty() || w.len() > low.len() {
            continue;
        }
        let mut i = 0;
        while i + w.len() <= low.len() {
            if low[i..i + w.len()] == w[..] {
                raw.push((i, i + w.len()));
                i += w.len();
            } else {
                i += 1;
            }
            if raw.len() > 500 {
                break;
            }
        }
    }
    raw.sort();
    let mut out: Vec<(usize, usize)> = vec![];
    for r in raw {
        match out.last_mut() {
            Some(l) if r.0 <= l.1 => l.1 = l.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

pub fn push_hl(job: &mut LayoutJob, text: &str, fmt: TextFormat, words: &[Vec<char>]) {
    let ranges = hl_ranges(text, words);
    if ranges.is_empty() {
        job.append(text, 0.0, fmt);
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut hf = fmt.clone();
    hf.background = hit_bg();
    hf.color = Color32::BLACK;
    let mut pos = 0;
    for (a, z) in ranges {
        if a > pos {
            job.append(&chars[pos..a].iter().collect::<String>(), 0.0, fmt.clone());
        }
        job.append(&chars[a..z].iter().collect::<String>(), 0.0, hf.clone());
        pos = z;
    }
    if pos < chars.len() {
        job.append(&chars[pos..].iter().collect::<String>(), 0.0, fmt);
    }
}

/// a piece of code in the colours of the look (the phone app's ink.rs), with the words that are searched for marked in it
pub fn code_job(lang: &str, code: &str, size: f32, words: &[Vec<char>]) -> LayoutJob {
    use vabrik_phone::ink::{pieces, Ink};
    let mut hits: Vec<Range<usize>> = vec![];
    let found = hl_ranges(code, words);
    if !found.is_empty() {
        let at: Vec<usize> = code.char_indices().map(|x| x.0).chain([code.len()]).collect();
        hits = found.into_iter().map(|(a, z)| at[a]..at[z]).collect();
    }
    let mut job = LayoutJob::default();
    let line = Some(size * 1.5);
    for (r, k) in pieces(lang, code) {
        let (font_id, color) = match k {
            Some(Ink::Word) => (mono(size), ACCENT()),
            Some(Ink::Text) => (mono(size), CODE_TEXT()),
            Some(Ink::Number) => (mono(size), CODE_NUM()),
            Some(Ink::Note) => (mono_note(size), MUTED()),
            Some(Ink::Place) => (mono(size), MUTED()),
            None => (mono(size), PRE_TEXT()),
        };
        let f = TextFormat { font_id, color, line_height: line, ..Default::default() };
        let mut pos = r.start;
        for h in hits.iter().filter(|h| h.start < r.end && h.end > r.start) {
            let (a, z) = (h.start.max(r.start), h.end.min(r.end));
            if a > pos {
                job.append(&code[pos..a], 0.0, f.clone());
            }
            job.append(&code[a..z], 0.0, TextFormat { background: hit_bg(), color: Color32::BLACK, ..f.clone() });
            pos = z;
        }
        if pos < r.end {
            job.append(&code[pos..r.end], 0.0, f);
        }
    }
    job
}

pub fn hl_job(text: &str, font: FontId, color: Color32, words: &[Vec<char>]) -> LayoutJob {
    let mut job = LayoutJob::default();
    push_hl(&mut job, text, TextFormat { font_id: font, color, ..Default::default() }, words);
    job
}

/// a run of text ready to lay out, and where its links are (char ranges)
struct Inline {
    job: LayoutJob,
    links: Vec<(Range<usize>, String)>,
}

/// how far a mark looks for its end, in bytes: a run or an address longer than this stays plain text. Without an end to it,
/// a text full of open marks would be read once more to its end for every one of them
const REACH: usize = 2000;

/// the end of a run opened by `mark`: not empty, no line break in it, and not opened or closed next to a space
fn closes(r: &str, mark: &str) -> Option<usize> {
    let e = clip(r, REACH).find(mark)?;
    let t = &r[..e];
    (!t.is_empty() && !t.contains('\n') && !t.starts_with(' ') && !t.ends_with(' ')).then_some(e)
}

/// where the bracket closes that was opened before `r`: pairs inside it are passed over
fn shuts(r: &str, open: u8, shut: u8) -> Option<usize> {
    let (mut deep, mut off) = (0usize, false);
    for (i, c) in r.bytes().enumerate() {
        if off || c == b'\\' {
            off = !off;
        } else if c == open {
            deep += 1;
        } else if c == shut {
            if deep == 0 {
                return Some(i);
            }
            deep -= 1;
        }
    }
    None
}
/// where an address ends that stands in brackets: at the bracket that nothing in it opened
fn address_end(u: &str) -> Option<usize> {
    // (each bracket in turn, and nothing between them: a page full of open ones is read quickly too)
    let mut open = 0;
    u.find(')')?;
    for (i, c) in u.match_indices(['(', ')']) {
        match c {
            "(" => open += 1,
            _ if open == 0 => return Some(i),
            _ => open -= 1,
        }
    }
    None
}

fn inline(text: &str, words: &[Vec<char>], size: f32, color: Color32, strong: bool) -> Inline {
    let line = Some(size * 1.55);
    let base = TextFormat { font_id: if strong { bold(size) } else { sans(size) }, color, line_height: line, ..Default::default() };
    let boldf = TextFormat { font_id: bold(size), color: TEXT(), line_height: line, ..Default::default() };
    let italicf = TextFormat { font_id: italic(size), color, line_height: line, ..Default::default() };
    let codef = TextFormat { font_id: mono(size - 1.5), color: TEXT(), background: BG3(), line_height: line, ..Default::default() };
    let linkf = TextFormat { font_id: base.font_id.clone(), color: ACCENT(), underline: Stroke::new(1.0, alpha(ACCENT(), 0.45)), line_height: line, ..Default::default() };
    let mut out = Inline { job: LayoutJob::default(), links: vec![] };
    // characters laid out so far
    let mut at = 0;
    let mut rest = text;
    let mut plain = String::new();
    let mut prev = ' ';
    // a backslash that was shown since the last space: this word is a path
    let mut path = false;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            path = false;
        } else if c == '\\' {
            // \[ is a bracket and not a link (an answer from the web marks its quotes this way); D:\Vabrik\_new and \\server stay as they are
            match rest[1..].chars().next() {
                Some(n) if matches!(n, '`' | '[' | ']' | '<' | '>') || (matches!(n, '*' | '_') && !path && prev != ':') => {
                    plain.push(n);
                    prev = n;
                    rest = &rest[2..];
                    continue;
                }
                _ => path = true,
            }
        }
        let mut hit: Option<(&str, &TextFormat, usize, Option<&str>)> = None;
        if c == '`' {
            if let Some(e) = clip(&rest[1..], REACH).find('`').filter(|&e| e > 0 && !rest[1..1 + e].contains('\n')) {
                hit = Some((&rest[1..1 + e], &codef, e + 2, None));
            }
        } else if rest.starts_with("**") {
            if let Some(e) = closes(&rest[2..], "**") {
                hit = Some((&rest[2..2 + e], &boldf, e + 4, None));
            }
        } else if (c == '*' || c == '_') && !prev.is_alphanumeric() {
            // *so* and _so_; snake_case names, 2 * 3 and *.rs stay as they are
            let m = if c == '*' { "*" } else { "_" };
            let open = rest[1..].chars().next().is_some_and(|x| x.is_alphanumeric() || matches!(x, '"' | '\'' | '(' | '`'));
            if let Some(e) = closes(&rest[1..], m).filter(|&e| open && !rest[e + 2..].starts_with(|n: char| n.is_alphanumeric())) {
                hit = Some((&rest[1..1 + e], &italicf, e + 2, None));
            }
        } else if c == '[' {
            // (first the quick look whether there is a link at all: a page may be full of "[")
            let near = clip(&rest[1..], REACH);
            let end = near.contains("](").then(|| shuts(near, b'[', b']')).flatten().filter(|&e| {
                let t = &near[..e];
                rest[e + 2..].starts_with('(') && !t.is_empty() && !t.contains('\n') && !t.starts_with(' ') && !t.ends_with(' ')
            });
            if let Some(e) = end {
                let u = &rest[e + 3..];
                // (with a title behind it: [text](address "title"))
                if let Some(z) = address_end(clip(u, REACH)) {
                    let (to, title) = u[..z].split_once(char::is_whitespace).unwrap_or((&u[..z], ""));
                    if title.is_empty() || title.trim().len() > 1 && ['"', '\''].iter().any(|q| title.trim().starts_with(*q) && title.trim().ends_with(*q)) {
                        hit = Some((&rest[1..1 + e], &linkf, e + 3 + z + 1, Some(to)));
                    }
                }
            }
        } else if (rest.starts_with("https://") || rest.starts_with("http://")) && !prev.is_alphanumeric() {
            // (Chinese and Japanese put no blank behind an address)
            let e = rest.find(|x: char| x.is_whitespace() || matches!(x, '>' | '"' | '\'' | '`' | '|' | '\u{3000}'..='\u{3002}' | '\u{3008}'..='\u{3011}' | '\u{ff01}' | '\u{ff08}' | '\u{ff09}' | '\u{ff0c}' | '\u{ff1a}' | '\u{ff1b}' | '\u{ff1f}')).unwrap_or(rest.len());
            // (a bracket that was opened in it belongs to it)
            let e = address_end(&rest[..e]).unwrap_or(e);
            let u = rest[..e].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            hit = Some((u, &linkf, u.len(), Some(u)));
        }
        // bold is read once more, for the links, the code and the slanted words in it
        if let Some((t, _, n, None)) = hit.filter(|h| !strong && std::ptr::eq(h.1, &boldf)) {
            push_hl(&mut out.job, &plain, base.clone(), words);
            at += plain.chars().count();
            plain.clear();
            let inner = inline(t, words, size, TEXT(), true);
            let from = out.job.text.len();
            out.job.text.push_str(&inner.job.text);
            out.job.sections.extend(inner.job.sections.into_iter().map(|mut s| {
                s.byte_range = s.byte_range.start + from..s.byte_range.end + from;
                s
            }));
            out.links.extend(inner.links.into_iter().map(|(r, u)| (r.start + at..r.end + at, u)));
            at += inner.job.text.chars().count();
            prev = t.chars().last().unwrap_or(' ');
            rest = &rest[n..];
            continue;
        }
        if let Some((t, f, n, url)) = hit {
            push_hl(&mut out.job, &plain, base.clone(), words);
            let a = at + plain.chars().count();
            at = a + t.chars().count();
            plain.clear();
            push_hl(&mut out.job, t, f.clone(), words);
            // only web addresses open: a model's text never starts a program or opens a local file
            if let Some(u) = url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
                out.links.push((a..at, u.to_string()));
            }
            prev = t.chars().last().unwrap_or(' ');
            rest = &rest[n..];
            continue;
        }
        plain.push(c);
        prev = c;
        rest = &rest[c.len_utf8()..];
    }
    push_hl(&mut out.job, &plain, base, words);
    out
}

/// `inline`, kept from one picture of the window to the next for every text that is still shown
#[derive(Default)]
struct Reader;
type Text<'a> = (&'a str, &'a [Vec<char>], u32, Color32, bool, [Color32; 4]);
impl egui::cache::ComputerMut<Text<'_>, Arc<Inline>> for Reader {
    fn compute(&mut self, (text, words, size, color, strong, _): Text<'_>) -> Arc<Inline> {
        Arc::new(inline(text, words, f32::from_bits(size), color, strong))
    }
}
fn read(ui: &Ui, text: &str, words: &[Vec<char>], size: f32, color: Color32, strong: bool) -> Arc<Inline> {
    let look = [TEXT(), ACCENT(), BG3(), hit_bg()];
    ui.memory_mut(|m| m.caches.cache::<egui::cache::FrameCache<Arc<Inline>, Reader>>().get((text, words, size.to_bits(), color, strong, look)).clone())
}

fn show(ui: &mut Ui, t: &Inline) -> egui::Response {
    let mut job = t.job.clone();
    job.wrap.max_width = ui.available_width();
    if t.links.is_empty() {
        return ui.add(egui::Label::new(job).wrap());
    }
    let galley = ui.painter().layout_job(job.clone());
    let r = ui.add(egui::Label::new(job).wrap());
    let Some(at) = r.hover_pos().filter(|p| r.rect.contains(*p)) else { return r };
    let i: usize = galley.cursor_from_pos(at - r.rect.min).index.into();
    let Some((_, url)) = t.links.iter().find(|(x, _)| x.contains(&i)) else { return r };
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    if r.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    r.on_hover_text_at_pointer(url)
}

fn list_marker(line: &str) -> Option<(String, &str)> {
    let t = line.trim_start();
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some(("•".into(), r.trim_start()));
        }
    }
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let r = &t[digits.len()..];
        if let Some(r2) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return Some((format!("{}.", digits), r2.trim_start()));
        }
    }
    None
}

fn heading_level(l: &str) -> Option<(usize, &str)> {
    let n = l.chars().take_while(|c| *c == '#').count();
    let r = l.get(n..)?.strip_prefix(' ')?;
    (1..=6).contains(&n).then(|| (n, r.trim().trim_end_matches('#').trim_end()))
}

fn is_rule(l: &str) -> bool {
    let t: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ['-', '*', '_'].iter().any(|m| t.chars().all(|c| c == *m))
}

/// the cells of a table row ("\|" is a bar inside a cell)
fn cells(l: &str) -> Vec<String> {
    let mut t = l.trim().replace("\\|", "\u{1}");
    // (a bar inside of code is no border)
    if t.contains('`') {
        let mut code = false;
        let closed = t.matches('`').count() % 2 == 0;
        t = t.chars().map(|c| { code ^= c == '`'; if code && closed && c == '|' { '\u{1}' } else { c } }).collect();
    }
    let t = t.strip_prefix('|').unwrap_or(&t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
}
/// the line under a table's head: how each column is aligned
fn table_rule(l: &str) -> Option<Vec<Align>> {
    if !l.contains('|') || !l.contains("--") {
        return None;
    }
    cells(l)
        .iter()
        .map(|c| {
            let bar = c.trim_start_matches(':').trim_end_matches(':');
            if bar.is_empty() || !bar.chars().all(|x| x == '-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Max,
                _ => Align::Min,
            })
        })
        .collect()
}

fn table(ui: &mut Ui, head: &[String], al: &[Align], rows: &[Vec<String>], words: &[Vec<char>]) {
    let n = al.len();
    let pad = 10.0;
    let cell = |ui: &Ui, r: &[String], c: usize, strong: bool| read(ui, r.get(c).map(String::as_str).unwrap_or(""), words, 13.0, if strong { TEXT() } else { PRE_TEXT() }, strong);
    // natural widths, then the widest columns give way until the table fits
    let mut w = vec![0f32; n];
    for (k, r) in std::iter::once(head).chain(rows.iter().map(|r| r.as_slice())).enumerate().take(200) {
        for (c, w) in w.iter_mut().enumerate() {
            let mut j = cell(ui, r, c, k == 0).job.clone();
            j.wrap.max_width = f32::INFINITY;
            *w = w.max(ui.painter().layout_job(j).size().x + 2.0 * pad + 1.0);
        }
    }
    let avail = ui.available_width();
    if w.iter().sum::<f32>() > avail {
        let fair = avail / n as f32;
        let small: f32 = w.iter().filter(|x| **x <= fair).sum();
        let wide: f32 = w.iter().filter(|x| **x > fair).sum();
        for x in w.iter_mut().filter(|x| **x > fair) {
            *x = (*x / wide * (avail - small)).max(48.0);
        }
    }
    let total = w.iter().sum::<f32>().min(avail);
    for (k, r) in std::iter::once(head).chain(rows.iter().map(|r| r.as_slice())).enumerate() {
        let top = ui.cursor().min;
        let mut x = top.x;
        let mut h: f32 = 0.0;
        for c in 0..n {
            let rect = egui::Rect::from_min_size(egui::pos2(x + pad, top.y + 5.0), egui::vec2((w[c] - 2.0 * pad).max(10.0), 10_000.0));
            let t = cell(ui, r, c, k == 0);
            let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(al[c])).id_salt((k, c)), |ui| show(ui, &t).rect.height()).inner;
            h = h.max(shown);
            x += w[c];
        }
        let rect = egui::Rect::from_min_size(top, egui::vec2(total, h + 10.0));
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, if k == 0 { alpha(MUTED(), 0.6) } else { LINE() }));
        ui.advance_cursor_after_rect(rect);
    }
}

/// is the code in answers folded? (nocode.rs) Said before a chat is drawn
pub fn fold_code(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("fold-code"), on));
}
/// for somebody who does not write code: one quiet line in its place, that opens it
fn folded(ui: &mut Ui, lang: &str, code: &str, words: &[Vec<char>]) -> bool {
    if !ui.data(|d| d.get_temp::<bool>(egui::Id::new("fold-code"))).unwrap_or(false) || !words.is_empty() {
        return false;
    }
    // (known by its first words, not by how many things stand above it: those change while the page fills, and a press would be lost)
    let id = egui::Id::new(("code", lang, code.chars().take(120).collect::<String>()));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let b = ui.push_id(id, |ui| super::theme::button(ui, true, if open { "Hide the code" } else { "Show the code" })).inner;
    super::uitest::probe("code:show", &b);
    if b.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    ui.scope(|ui| {
        if open {
            fence_open(ui, lang, code, words);
        }
    });
    true
}
/// a fenced block: its language, a copy button, the code
fn fence(ui: &mut Ui, lang: &str, code: &str, words: &[Vec<char>]) {
    if !folded(ui, lang, code, words) {
        fence_open(ui, lang, code, words);
    }
}
fn fence_open(ui: &mut Ui, lang: &str, code: &str, words: &[Vec<char>]) {
    let r = Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = TIGHT;
        if !lang.is_empty() {
            ui.label(RichText::new(lang).font(din(12.0)).color(MUTED()));
        }
        ui.add(egui::Label::new(code_job(lang, code, 12.5, words)).wrap());
    });
    let at = egui::Rect::from_min_size(egui::pos2(r.response.rect.right() - 31.0, r.response.rect.top() + 5.0), egui::vec2(26.0, 26.0));
    let id = r.response.id.with("copied");
    let t = ui.input(|i| i.time);
    let done = ui.data(|d| d.get_temp::<f64>(id)).filter(|x| t - x < 1.4).is_some();
    if ui.rect_contains_pointer(r.response.rect) || done {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt("copy"));
        if icon_button(&mut c, true, if done { ic::CHECK } else { ic::COPY }, false, "Copy").clicked() {
            c.ctx().copy_text(code.to_string());
            c.data_mut(|d| d.insert_temp(id, t));
        }
        if done {
            ui.ctx().request_repaint_after_secs(0.5);
        }
    }
}

/// render assistant markdown (mid-stream safe: an unclosed fence runs to the end)
pub fn md(ui: &mut Ui, text: &str, words: &[Vec<char>]) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        blocks(ui, &text.split('\n').map(|l| l.trim_end_matches('\r')).collect::<Vec<_>>(), words, TEXT(), 0);
    });
}

/// a list item's own words, and the quote that stands under them (a source with the words it was quoted for)
fn item_quote(t: &str) -> (&str, Option<&str>) {
    match t.find("\n>") {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    }
}

/// a line that begins a block of code: its sign, how many of them, and what stands behind
fn fence_of(l: &str) -> Option<(char, usize, &str)> {
    let t = l.trim_start();
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3 && !(c == '`' && t[n..].contains('`'))).then(|| (c, n, &t[n..]))
}
/// ... and the one that ends it: nothing but the same sign, at least as many of them
fn fence_ends(l: &str, c: char, n: usize) -> bool {
    let t = l.trim();
    t.len() >= n && t.chars().all(|x| x == c)
}

fn blocks(ui: &mut Ui, lines: &[&str], words: &[Vec<char>], color: Color32, depth: usize) {
    let mut i = 0;
    let mut para: Vec<&str> = vec![];
    let flush = |ui: &mut Ui, para: &mut Vec<&str>| {
        if !para.is_empty() {
            let t = read(ui, &para.join("\n"), words, 14.0, color, false);
            show(ui, &t);
            para.clear();
        }
    };
    while i < lines.len() {
        let l = lines[i];
        if let Some((sign, n, lang)) = fence_of(l) {
            flush(ui, &mut para);
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !fence_ends(lines[i], sign, n) {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            fence(ui, lang.split_whitespace().next().unwrap_or(""), &code.join("\n"), words);
            continue;
        }
        if let Some((n, t)) = heading_level(l) {
            flush(ui, &mut para);
            if i > 0 {
                ui.add_space(if n <= 2 { GAP } else { TIGHT });
            }
            let t = read(ui, t, words, [19.0, 17.0, 15.0, 14.0, 14.0, 14.0][n - 1], TEXT(), true);
            show(ui, &t);
            i += 1;
            continue;
        }
        if l.trim_start().starts_with('>') && depth < 4 {
            flush(ui, &mut para);
            let mut q = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let t = &lines[i].trim_start()[1..];
                q.push(t.strip_prefix(' ').unwrap_or(t));
                i += 1;
            }
            let r = Frame::new().inner_margin(pad4(WIDE, 0.0, HAIR, HAIR)).show(ui, |ui| blocks(ui, &q, words, MUTED(), depth + 1)).response.rect;
            ui.painter().vline(r.left() + 3.0, r.y_range(), Stroke::new(2.0, LINE()));
            continue;
        }
        if l.contains('|') && i + 1 < lines.len() {
            let head = cells(l);
            if let Some(al) = table_rule(lines[i + 1]).filter(|a| a.len() == head.len()) {
                flush(ui, &mut para);
                i += 2;
                let mut rows = vec![];
                while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                    rows.push(cells(lines[i]));
                    i += 1;
                }
                ui.push_id(("table", i), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    table(ui, &head, &al, &rows, words)
                });
                continue;
            }
        }
        if is_rule(l) {
            flush(ui, &mut para);
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 7.0), egui::Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, LINE()));
            i += 1;
            continue;
        }
        if let Some((mark, body)) = list_marker(l) {
            flush(ui, &mut para);
            let lead = l.len() - l.trim_start().len();
            // lines indented under an item belong to it
            let mut t = body.to_string();
            while i + 1 < lines.len() {
                let n = lines[i + 1];
                if n.trim().is_empty() || n.len() - n.trim_start().len() <= lead || list_marker(n).is_some() || n.trim_start().starts_with("```") {
                    break;
                }
                t.push('\n');
                t.push_str(n.trim_start());
                i += 1;
            }
            let (task, t) = match t.get(..4) {
                Some("[ ] ") => (Some(false), t[4..].to_string()),
                Some("[x] ") | Some("[X] ") => (Some(true), t[4..].to_string()),
                _ => (None, t),
            };
            let top = ui.cursor().min;
            let left = 4.0 + lead.min(12) as f32 * 7.0;
            let text_x = left + if mark == "•" { 16.0 } else { 24.0 };
            let y = top.y + 11.0;
            match task {
                Some(done) => {
                    let b = egui::Rect::from_center_size(egui::pos2(top.x + left + 5.0, y), egui::vec2(11.0, 11.0));
                    ui.painter().rect_stroke(b, TICK, Stroke::new(1.0, if done { OK() } else { MUTED() }), egui::StrokeKind::Inside);
                    if done {
                        ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, ic::CHECK, icons(8.0), OK());
                    }
                }
                None if mark == "•" => {
                    ui.painter().circle_filled(egui::pos2(top.x + left + 4.0, y), 2.0, MUTED());
                }
                None => {
                    ui.painter().text(egui::pos2(top.x + text_x - 7.0, y), egui::Align2::RIGHT_CENTER, &mark, din(13.5), MUTED());
                }
            }
            let next_is_item = lines.get(i + 1).is_some_and(|n| list_marker(n).is_some());
            let gap = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = if next_is_item { TIGHT } else { gap };
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(text_x);
                let (t, quote) = item_quote(&t);
                let t = read(ui, t, words, 14.0, color, false);
                ui.vertical(|ui| {
                    show(ui, &t);
                    if let Some(q) = quote {
                        blocks(ui, &q.split('\n').collect::<Vec<_>>(), words, color, depth + 1);
                    }
                });
            });
            ui.spacing_mut().item_spacing.y = gap;
            i += 1;
            continue;
        }
        if l.trim().is_empty() {
            flush(ui, &mut para);
        } else {
            para.push(l);
        }
        i += 1;
    }
    flush(ui, &mut para);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(t: &str) -> (String, Vec<(String, String)>) {
        let r = inline(t, &[], 14.0, TEXT(), false);
        let ch: Vec<char> = r.job.text.chars().collect();
        let l = r.links.iter().map(|(a, u)| (ch[a.clone()].iter().collect(), u.clone())).collect();
        (r.job.text, l)
    }

    #[test]
    fn a_backslash_takes_the_meaning_from_a_mark_but_paths_keep_theirs() {
        assert_eq!(runs("a \\`lazy\\` word, snake\\_case").0, "a `lazy` word, snake_case");
        // neither a page's own backslash nor a path before it brings a link in a quote to life
        for t in ["\\[here\\](https://x.example)", "\\\\[here\\](https://x.example)", "D:\\a\\_\\[here\\](https://x.example)"] {
            let (shown, links) = runs(t);
            assert!(links.iter().all(|(a, _)| a == "https://x.example"), "{} {:?}", shown, links);
        }
        for t in ["D:\\Vabrik\\_new\\*.rs", "C:\\*.rs", "\\\\server\\share"] {
            assert_eq!(runs(t).0, t);
        }
    }

    #[test]
    fn a_quote_under_a_list_item_is_read_as_a_quote() {
        assert_eq!(item_quote("[Tower](u) · site\n> It is tall\n> It opened"), ("[Tower](u) · site", Some("> It is tall\n> It opened")));
        assert_eq!(item_quote("a > b\nand more"), ("a > b\nand more", None));
    }

    #[test]
    fn inline_marks_are_read_and_code_names_are_left_alone() {
        assert_eq!(runs("a **b** and *c* in `d_e`").0, "a b and c in d_e");
        for t in ["snake_case_name", "2 * 3 * 4", "a ** b", "**open", "[x] done", "`open", "*.rs and *.py"] {
            assert_eq!(runs(t).0, t);
        }
        // every kind of broken mark, next to letters of more than one byte: never a panic
        for t in ["**", "[a](", "[é](https://x.y)", "`é", "*é*", "http://", "[]()", "_", "é_é_", "*", "[é](é)"] {
            runs(t);
        }
    }

    #[test]
    fn a_text_full_of_open_marks_is_read_quickly() {
        // a page of "[" once took seconds for every picture of the window: each mark was searched to the end of the text
        for t in ["[", "`", "*a", "**a", "[a](", "*a* ", "[a](https://b.c) ", "`a` "] {
            let text = t.repeat(crate::pages::SHOWN / t.len());
            let at = std::time::Instant::now();
            let n = inline(&text, &[], 14.0, TEXT(), false).job.text.len();
            assert!(n > 0 && at.elapsed().as_millis() < 1500, "{:?}: {:?}", t, at.elapsed());
        }
        // where links are is still counted in characters
        assert_eq!(runs("é *b* [c](https://d.e) é [f](https://g.h)").1, vec![("c".into(), "https://d.e".into()), ("f".into(), "https://g.h".into())]);
        assert_eq!(runs(&format!("[{}](https://x.y)", "a".repeat(REACH + 1))).1.iter().filter(|l| l.0 != "https://x.y").count(), 0);
    }

    #[test]
    fn an_address_ends_where_it_ends() {
        let one = |t: &str| runs(t).1.first().map(|l| l.1.clone()).unwrap_or_default();
        let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
        assert_eq!(one(&format!("[Rust]({}) is one", wiki)), wiki);
        assert_eq!(one(&format!("({})", wiki)), wiki);
        assert_eq!(one("(see https://a.b/c)."), "https://a.b/c");
        assert_eq!(one("\u{898b}\u{3066} https://a.b/c\u{3002}\u{6b21}"), "https://a.b/c");
        assert_eq!(runs("[a](https://b.c \"the title\") on"), ("a on".into(), vec![("a".into(), "https://b.c".into())]));
        assert_eq!(runs("[a](b c)").0, "[a](b c)");
        // inside of bold, counted from the beginning of the line
        assert_eq!(runs("\u{e9} **see [a](https://b.c) and `x`** [d](https://e.f)"), ("\u{e9} see a and x d".into(), vec![("a".into(), "https://b.c".into()), ("d".into(), "https://e.f".into())]));
        assert_eq!(cells("| `a|b` | c \\| d |"), ["`a|b`", "c | d"]);
        assert!(fence_of("````md").is_some_and(|f| f.1 == 4) && !fence_ends("```", '`', 4) && !fence_ends("```rust", '`', 3) && fence_ends("````", '`', 3) && fence_of("~~~").is_some() && fence_of("```a``` b").is_none());
    }
    #[test]
    fn only_web_links_can_be_opened() {
        let (t, l) = runs("see [the docs](https://a.b/c) and https://d.e/f, then [x](file:///c:/windows/system32/calc.exe) [y](ms-settings:)");
        assert_eq!(t, "see the docs and https://d.e/f, then x y");
        assert_eq!(l, vec![("the docs".into(), "https://a.b/c".into()), ("https://d.e/f".into(), "https://d.e/f".into())]);
    }

    #[test]
    fn a_link_may_have_brackets_in_it() {
        let one = |t: &str| runs(t).1.first().cloned().unwrap_or_default();
        let u = "https://a.b/Tower_(London)";
        for t in [format!("see {}.", u), format!("(see {})", u), format!("[the tower]({})", u), format!("([the tower]({}))", u)] {
            assert_eq!(one(&t).1, u, "{}", t);
        }
        assert_eq!(one("[a [b] c](https://a.b)"), ("a [b] c".into(), "https://a.b".into()));
        assert_eq!(runs("[1] see [this](https://a.b)"), ("[1] see this".into(), vec![("this".into(), "https://a.b".into())]));
        // (no bracket ends the link: the address counts for itself, whole)
        assert_eq!(one("[x](https://a.b/c_(d)").1, "https://a.b/c_(d)");
    }
    #[test]
    fn blocks_are_recognised() {
        assert_eq!(heading_level("## Two ##"), Some((2, "Two")));
        assert!(heading_level("#tag").is_none() && heading_level("####### x").is_none());
        assert!(is_rule("---") && is_rule("* * *") && !is_rule("- a"));
        assert_eq!(cells("| a | b \\| c |"), vec!["a", "b | c"]);
        assert_eq!(table_rule("|:--|--:|:-:|"), Some(vec![Align::Min, Align::Max, Align::Center]));
        assert!(table_rule("| a -- | b |").is_none());
    }
}
