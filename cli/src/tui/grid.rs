// The screen as cells. Every picture is drawn whole into a Grid; only the cells that differ from the last one are written to the
// terminal, inside one "synchronized" write, so nothing flickers and a slow connection gets little to do.
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    /// None: the terminal's own
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub turned: bool,
}
impl Style {
    pub fn fg(c: [u8; 3]) -> Style {
        Style { fg: Some(c), ..Default::default() }
    }
    pub fn on(self, c: [u8; 3]) -> Style {
        Style { bg: Some(c), ..self }
    }
    pub fn bold(self) -> Style {
        Style { bold: true, ..self }
    }
    pub fn dim(self) -> Style {
        Style { dim: true, ..self }
    }
    pub fn italic(self) -> Style {
        Style { italic: true, ..self }
    }
    fn sgr(self, out: &mut String) {
        use std::fmt::Write;
        out.push_str("\x1b[0");
        for (on, n) in [(self.bold, 1), (self.dim, 2), (self.italic, 3), (self.under, 4), (self.turned, 7), (self.strike, 9)] {
            if on {
                let _ = write!(out, ";{}", n);
            }
        }
        if let Some([r, g, b]) = self.fg {
            let _ = write!(out, ";38;2;{};{};{}", r, g, b);
        }
        if let Some([r, g, b]) = self.bg {
            let _ = write!(out, ";48;2;{};{};{}", r, g, b);
        }
        out.push('m');
    }
}

/// a run of text in one style
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Span {
    pub t: String,
    pub s: Style,
}
pub type Line = Vec<Span>;
pub fn span(t: impl Into<String>, s: Style) -> Span {
    Span { t: t.into(), s }
}
/// how many columns a text takes
pub fn width(t: &str) -> usize {
    t.graphemes(true).map(cell_width).sum()
}
fn cell_width(g: &str) -> usize {
    // (a control character draws nothing and must never reach the terminal)
    if g.chars().next().is_some_and(char::is_control) { 0 } else { g.width().min(2) }
}
pub fn line_width(l: &[Span]) -> usize {
    l.iter().map(|s| width(&s.t)).sum()
}
/// at most `max` columns, with an ellipsis where something is missing
pub fn cut(t: &str, max: usize) -> String {
    if width(t) <= max {
        return t.to_string();
    }
    let (mut out, mut w) = (String::new(), 0);
    for g in t.graphemes(true) {
        if w + cell_width(g) + 1 > max {
            break;
        }
        w += cell_width(g);
        out.push_str(g);
    }
    if max > 0 {
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    out
}

/// break a line at its spaces so that it fits; a word that is too long is broken where it must be. `hang`: what stands before every line but the first
pub fn wrap(l: &[Span], max: usize, hang: &[Span]) -> Vec<Line> {
    let max = max.max(4);
    let hw = line_width(hang).min(max / 2);
    let mut out: Vec<Line> = vec![vec![]];
    let mut w = 0;
    let push = |line: &mut Line, t: &str, s: Style| match line.last_mut().filter(|x| x.s == s) {
        Some(x) => x.t.push_str(t),
        None => line.push(span(t, s)),
    };
    // (a word can go over the borders of the spans: it is a list of (piece, style))
    let mut words: Vec<(Vec<(String, Style)>, bool)> = vec![];
    for sp in l {
        for g in sp.t.graphemes(true) {
            let blank = g == " " || g == "\t";
            if words.last().is_none_or(|x| x.1 != blank) {
                words.push((vec![], blank));
            }
            let cur = &mut words.last_mut().unwrap().0;
            let g = if g == "\t" { "    " } else { g };
            match cur.last_mut().filter(|x| x.1 == sp.s) {
                Some(x) => x.0.push_str(g),
                None => cur.push((g.to_string(), sp.s)),
            }
        }
    }
    for (pieces, blank) in words {
        let n: usize = pieces.iter().map(|p| width(&p.0)).sum();
        if w + n > max && blank {
            // (a space at the end of a line is not carried over)
            w = max;
            continue;
        }
        if w + n > max && w > if out.len() > 1 { hw } else { 0 } {
            out.push(hang.to_vec());
            w = hw;
        }
        for (t, s) in pieces {
            for g in t.graphemes(true) {
                let c = cell_width(g);
                if w + c > max {
                    out.push(hang.to_vec());
                    w = hw;
                }
                w += c;
                push(out.last_mut().unwrap(), g, s);
            }
        }
    }
    out
}

#[derive(Clone, PartialEq, Debug)]
struct Cell {
    /// empty: the right half of a wide one
    g: String,
    s: Style,
}
#[derive(Clone)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    cells: Vec<Cell>,
    /// where the cursor stands; None: hidden
    pub cursor: Option<(usize, usize)>,
}
impl Grid {
    pub fn new(w: usize, h: usize) -> Grid {
        Grid { w, h, cells: vec![Cell { g: " ".into(), s: Style::default() }; w * h], cursor: None }
    }
    /// write a text; returns the column after it. What does not fit is left out
    pub fn put(&mut self, x: usize, y: usize, t: &str, s: Style) -> usize {
        self.put_to(x, y, self.w, t, s)
    }
    pub fn put_to(&mut self, mut x: usize, y: usize, end: usize, t: &str, s: Style) -> usize {
        if y >= self.h {
            return x;
        }
        for g in t.graphemes(true) {
            let n = cell_width(g);
            if n == 0 {
                continue;
            }
            if x + n > end.min(self.w) {
                break;
            }
            let i = y * self.w + x;
            // (half of a wide sign that is written over is not left standing)
            if self.cells[i].g.is_empty() && x > 0 {
                self.cells[i - 1].g = " ".into();
            }
            if x + n < self.w && self.cells[i + n].g.is_empty() {
                self.cells[i + n].g = " ".into();
            }
            // (a style without a ground keeps the one that is there)
            let s = Style { bg: s.bg.or(self.cells[i].s.bg), ..s };
            self.cells[i] = Cell { g: g.into(), s };
            if n == 2 {
                self.cells[i + 1] = Cell { g: String::new(), s };
            }
            x += n;
        }
        x
    }
    pub fn line(&mut self, x: usize, y: usize, end: usize, l: &[Span]) -> usize {
        l.iter().fold(x, |x, sp| self.put_to(x, y, end, &sp.t, sp.s))
    }
    /// the ground of a box, with whatever stood there gone
    pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, s: Style) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                self.cells[yy * self.w + xx] = Cell { g: " ".into(), s };
            }
        }
    }
    /// change how cells look and leave their text
    pub fn restyle(&mut self, x: usize, y: usize, w: usize, f: impl Fn(Style) -> Style) {
        if y < self.h {
            for xx in x..(x + w).min(self.w) {
                let c = &mut self.cells[y * self.w + xx];
                c.s = f(c.s);
            }
        }
    }
    /// the text of a row, for tests and for copying
    pub fn text(&self, y: usize, from: usize, to: usize) -> String {
        if y >= self.h {
            return String::new();
        }
        self.cells[y * self.w + from.min(self.w)..y * self.w + to.min(self.w)].iter().map(|c| c.g.as_str()).collect()
    }
    /// the column where these words begin in a row
    pub fn find(&self, y: usize, words: &str) -> Option<usize> {
        (0..self.w).find(|x| self.text(y, *x, self.w).starts_with(words))
    }
    /// every cell with its colours, for a picture of a test: [sign, colour, ground, bold, italic, under, strike]
    pub fn dump(&self, bg: [u8; 3], fg: [u8; 3]) -> serde_json::Value {
        let c = |c: &Cell| {
            let (mut f, mut b) = (c.s.fg.unwrap_or(fg), c.s.bg.unwrap_or(bg));
            if c.s.turned {
                std::mem::swap(&mut f, &mut b);
            }
            if c.s.dim {
                f = [0, 1, 2].map(|i| ((f[i] as u16 * 6 + b[i] as u16 * 4) / 10) as u8);
            }
            serde_json::json!([c.g, f, b, c.s.bold, c.s.italic, c.s.under, c.s.strike])
        };
        serde_json::json!({"w": self.w, "h": self.h, "bg": bg, "cursor": self.cursor, "cells": self.cells.iter().map(c).collect::<Vec<_>>()})
    }
    pub fn all(&self) -> String {
        (0..self.h).map(|y| self.text(y, 0, self.w).trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }
    /// what has to be written so that a terminal that shows `was` shows this
    pub fn diff(&self, was: Option<&Grid>) -> String {
        use std::fmt::Write;
        let was = was.filter(|o| o.w == self.w && o.h == self.h);
        let mut out = String::from("\x1b[?2026h\x1b[?25l");
        if was.is_none() {
            out.push_str("\x1b[0m\x1b[2J");
        }
        let mut style: Option<Style> = None;
        for y in 0..self.h {
            let row = y * self.w;
            let mut at: Option<usize> = None; // where the terminal's cursor is in this row
            for x in 0..self.w {
                let c = &self.cells[row + x];
                if c.g.is_empty() || was.is_some_and(|o| o.cells[row + x] == *c && !(x + 1 < self.w && self.cells[row + x + 1].g.is_empty() && o.cells[row + x + 1] != self.cells[row + x + 1])) {
                    continue;
                }
                if at != Some(x) {
                    let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1);
                }
                if style != Some(c.s) {
                    c.s.sgr(&mut out);
                    style = Some(c.s);
                }
                out.push_str(&c.g);
                at = Some(x + cell_width(&c.g));
            }
        }
        out.push_str("\x1b[0m");
        if let Some((x, y)) = self.cursor {
            let _ = write!(out, "\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
        }
        out.push_str("\x1b[?2026l");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(l: &[Line]) -> Vec<String> {
        l.iter().map(|l| l.iter().map(|s| s.t.as_str()).collect()).collect()
    }

    #[test]
    fn words_stay_whole_and_what_hangs_stands_before_the_next_lines() {
        let a = Style::fg([1, 2, 3]);
        let l = vec![span("one two ", Style::default()), span("three", a), span("four five", Style::default())];
        assert_eq!(plain(&wrap(&l, 12, &[])), ["one two ", "threefour ", "five"]);
        assert_eq!(plain(&wrap(&[span("- a list of words", Style::default())], 10, &[span("  ", Style::default())])), ["- a list ", "  of words"]);
        // a word longer than the line is broken, a wide sign is never cut in half
        assert_eq!(plain(&wrap(&[span("abcdefghij", Style::default())], 4, &[])), ["abcd", "efgh", "ij"]);
        assert_eq!(plain(&wrap(&[span("日本語", Style::default())], 5, &[])), ["日本", "語"]);
        assert_eq!(plain(&wrap(&[], 5, &[])), [""]);
    }

    #[test]
    fn only_what_changed_is_written() {
        let mut a = Grid::new(20, 3);
        a.put(0, 0, "hello there", Style::default());
        let first = a.diff(None);
        assert!(first.contains("\x1b[2J") && first.contains("hello there"));
        let mut b = a.clone();
        b.put(6, 0, "world", Style::fg([9, 8, 7]));
        let d = b.diff(Some(&a));
        assert!(!d.contains("hello") && d.contains("\x1b[1;7H") && d.contains("38;2;9;8;7") && d.contains("world"), "{:?}", d);
        assert!(!b.diff(Some(&b.clone())).contains('H'));
    }

    #[test]
    fn wide_signs_and_control_characters() {
        let mut g = Grid::new(6, 1);
        g.put(0, 0, "a日b\x1b[31m\u{7}", Style::default());
        assert_eq!(g.text(0, 0, 6), "a日b[3");
        g.put(2, 0, "x", Style::default());
        assert_eq!(g.text(0, 0, 6), "a xb[3");
        assert_eq!((width("日本"), cut("a long word", 6), cut("short", 9)), (4, "a lon…".into(), "short".into()));
    }
}
