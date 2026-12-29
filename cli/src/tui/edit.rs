// The box one writes in: several lines, the cursor's ways, words, undo, and what was written before.
use super::grid::{cut, width};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default, Clone)]
pub struct Edit {
    pub text: String,
    /// where the cursor is, in bytes, always between two signs
    pub at: usize,
    was: Vec<(String, usize)>,
    /// what is typed in one go is undone in one go
    typing: bool,
    /// the column the cursor wants to be in while it goes up and down
    want: Option<usize>,
    /// messages from before, and which of them stands here (with what stood here before it)
    past: Vec<String>,
    old: Option<(usize, String)>,
}
/// a line as it is shown: the bytes from..to of the text
struct Row {
    from: usize,
    to: usize,
}
impl Edit {
    pub fn set(&mut self, t: &str) {
        self.keep(false);
        self.text = t.into();
        self.at = self.text.len();
        self.want = None;
    }
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// what stands here goes out; it can be fetched again with Up
    pub fn take(&mut self) -> String {
        let t = std::mem::take(&mut self.text);
        if !t.trim().is_empty() && self.past.last() != Some(&t) {
            self.past.push(t.clone());
        }
        *self = Edit { past: std::mem::take(&mut self.past), ..Default::default() };
        t
    }
    pub fn remember(&mut self, l: impl IntoIterator<Item = String>) {
        self.past = l.into_iter().filter(|t| !t.trim().is_empty()).collect();
        self.old = None;
    }
    fn keep(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.was.push((self.text.clone(), self.at));
            if self.was.len() > 200 {
                self.was.remove(0);
            }
        }
        self.typing = typing;
    }
    pub fn undo(&mut self) {
        if let Some((t, at)) = self.was.pop() {
            (self.text, self.at, self.typing, self.want) = (t, at, false, None);
        }
    }
    pub fn put(&mut self, t: &str) {
        let blank = t.chars().all(char::is_whitespace);
        self.keep(!blank && t.chars().count() == 1);
        // (no sign that would do something in a terminal)
        let t: String = t.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).collect();
        self.text.insert_str(self.at, &t);
        self.at += t.len();
        self.want = None;
    }
    fn before(&self) -> usize {
        self.text[..self.at].graphemes(true).next_back().map_or(self.at, |g| self.at - g.len())
    }
    fn after(&self) -> usize {
        self.text[self.at..].graphemes(true).next().map_or(self.at, |g| self.at + g.len())
    }
    fn word_before(&self) -> usize {
        let t = &self.text[..self.at];
        let kind = |c: char| if c.is_alphanumeric() || c == '_' { 1 } else { 2 };
        let s = t.trim_end_matches([' ', '\t']);
        // (a line's end is a word of its own)
        if s.ends_with('\n') && s.len() < t.len() {
            return s.len();
        }
        let Some(k) = s.chars().next_back().map(kind) else { return 0 };
        s.char_indices().rev().take_while(|(_, c)| kind(*c) == k && !c.is_whitespace()).last().map_or(s.len().saturating_sub(1), |x| x.0)
    }
    fn word_after(&self) -> usize {
        let t = &self.text[self.at..];
        let n = t.find(|c: char| c.is_alphanumeric()).unwrap_or(t.len());
        self.at + n + t[n..].find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(t.len() - n)
    }
    fn line_start(&self) -> usize {
        self.text[..self.at].rfind('\n').map_or(0, |i| i + 1)
    }
    fn line_end(&self) -> usize {
        self.text[self.at..].find('\n').map_or(self.text.len(), |i| self.at + i)
    }
    pub fn left(&mut self, word: bool) {
        self.go(if word { self.word_before() } else { self.before() });
    }
    pub fn right(&mut self, word: bool) {
        self.go(if word { self.word_after() } else { self.after() });
    }
    pub fn home(&mut self, all: bool) {
        self.go(if all { 0 } else { self.line_start() });
    }
    pub fn end(&mut self, all: bool) {
        self.go(if all { self.text.len() } else { self.line_end() });
    }
    fn go(&mut self, to: usize) {
        (self.at, self.want, self.typing) = (to, None, false);
    }
    fn cut_out(&mut self, a: usize, b: usize) {
        if a < b {
            self.keep(false);
            self.text.replace_range(a..b, "");
            (self.at, self.want) = (a, None);
        }
    }
    pub fn back(&mut self, word: bool) {
        self.cut_out(if word { self.word_before() } else { self.before() }, self.at);
    }
    pub fn del(&mut self, word: bool) {
        self.cut_out(self.at, if word { self.word_after() } else { self.after() });
    }
    /// everything before the cursor in its line, or after it
    pub fn kill(&mut self, before: bool) {
        if before { self.cut_out(self.line_start(), self.at) } else { self.cut_out(self.at, self.line_end()) }
    }
    /// replace the piece from `a` to the cursor
    pub fn swap(&mut self, a: usize, t: &str) {
        self.keep(false);
        self.text.replace_range(a..self.at, t);
        (self.at, self.want) = (a + t.len(), None);
    }

    /// the lines as they stand in a box `w` wide: broken at spaces where there are some
    fn rows(&self, w: usize) -> Vec<Row> {
        let w = w.max(2);
        let mut out = vec![];
        let mut from = 0;
        for l in self.text.split('\n') {
            let (mut a, mut x, mut blank) = (from, 0, None);
            for (i, g) in l.grapheme_indices(true) {
                let n = if g == "\t" { 4 } else { width(g) };
                if x + n > w {
                    let cut = blank.filter(|b| *b > a).unwrap_or(from + i);
                    out.push(Row { from: a, to: cut });
                    a = cut;
                    x = shown(&self.text[a..from + i]);
                    blank = None;
                }
                x += n;
                if g == " " {
                    blank = Some(from + i + 1);
                }
            }
            out.push(Row { from: a, to: from + l.len() });
            from += l.len() + 1;
        }
        out
    }
    fn row_of(&self, rows: &[Row]) -> usize {
        rows.iter().rposition(|r| r.from <= self.at).unwrap_or(0)
    }
    /// up or down a line; false: there is none that way
    pub fn updown(&mut self, w: usize, down: bool) -> bool {
        let rows = self.rows(w);
        let r = self.row_of(&rows);
        let Some(to) = (if down { Some(r + 1).filter(|x| *x < rows.len()) } else { r.checked_sub(1) }) else { return false };
        let want = self.want.unwrap_or_else(|| shown(&self.text[rows[r].from..self.at]));
        self.at = self.at_col(&rows[to], want, rows.get(to + 1).is_some_and(|n| n.from == rows[to].to));
        (self.want, self.typing) = (Some(want), false);
        true
    }
    fn at_col(&self, r: &Row, col: usize, goes_on: bool) -> usize {
        let (mut x, mut at) = (0, r.from);
        for g in self.text[r.from..r.to].graphemes(true) {
            let n = shown(g);
            if x + n > col || goes_on && at + g.len() >= r.to {
                break;
            }
            x += n;
            at += g.len();
        }
        at
    }
    /// an older or newer message in place of what stands here
    pub fn older(&mut self) -> bool {
        let n = self.old.as_ref().map_or(self.past.len(), |o| o.0);
        let Some(n) = n.checked_sub(1) else { return false };
        let mine = self.old.take().map_or_else(|| self.text.clone(), |o| o.1);
        let t = self.past[n].clone();
        self.set(&t);
        self.old = Some((n, mine));
        true
    }
    pub fn newer(&mut self) -> bool {
        let Some((n, mine)) = self.old.take() else { return false };
        match self.past.get(n + 1).cloned() {
            Some(t) => {
                self.set(&t);
                self.old = Some((n + 1, mine));
            }
            None => self.set(&mine),
        }
        true
    }
    /// what of it is shown in `h` lines: the lines, and where the cursor is among them
    pub fn show(&self, w: usize, h: usize) -> (Vec<String>, (usize, usize)) {
        let rows = self.rows(w);
        let r = self.row_of(&rows);
        let from = (r + 1).saturating_sub(h.max(1)).min(rows.len().saturating_sub(h.max(1)));
        let l = rows.iter().skip(from).take(h.max(1)).map(|r| self.text[r.from..r.to].replace('\t', "    ")).collect();
        (l, (shown(&self.text[rows[r].from..self.at]).min(w.saturating_sub(1)), r - from))
    }
    pub fn high(&self, w: usize) -> usize {
        self.rows(w).len()
    }
    /// a press in the box: the cursor goes there
    pub fn press(&mut self, w: usize, h: usize, x: usize, y: usize) {
        let rows = self.rows(w);
        let from = (self.row_of(&rows) + 1).saturating_sub(h.max(1)).min(rows.len().saturating_sub(h.max(1)));
        if let Some(r) = rows.get(from + y) {
            let goes_on = rows.get(from + y + 1).is_some_and(|n| n.from == r.to);
            let at = self.at_col(r, x, goes_on);
            self.go(at);
        }
    }
    /// the word being written that begins with `sign` ("/" only at the very beginning), and where it begins
    pub fn word(&self, sign: char) -> Option<(usize, &str)> {
        let t = &self.text[..self.at];
        let a = t.rfind(|c: char| c.is_whitespace()).map_or(0, |i| i + t[i..].chars().next().unwrap().len_utf8());
        (t[a..].starts_with(sign) && (sign != '/' || a == 0)).then(|| (a, &t[a + sign.len_utf8()..]))
    }
    /// ... also one in quotation marks, whose words may have spaces between them
    pub fn named(&self, sign: char) -> Option<(usize, String)> {
        crate::atnames::word_at(&self.text, self.at, sign).map(|(a, w)| (a, w.to_string()))
    }
    pub fn first_line(&self, max: usize) -> String {
        cut(self.text.trim().lines().next().unwrap_or(""), max)
    }
}
fn shown(t: &str) -> usize {
    width(t) + 4 * t.matches('\t').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(t: &str) -> Edit {
        let mut e = Edit::default();
        e.set(t);
        e
    }

    #[test]
    fn the_cursor_goes_by_signs_words_and_lines() {
        let mut e = of("one two.three\nfour");
        e.home(true);
        e.right(true);
        assert_eq!(e.at, 3);
        e.right(true);
        assert_eq!(e.at, 7);
        e.end(false);
        assert_eq!(e.at, 13);
        e.left(true);
        assert_eq!(&e.text[e.at..e.at + 5], "three");
        e.back(true);
        e.back(true);
        assert_eq!(e.text, "one three\nfour");
        e.undo();
        assert_eq!(e.text, "one twothree\nfour");
        let mut e = of("a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}b");
        e.left(false);
        e.back(false);
        assert_eq!(e.text, "ab");
    }

    #[test]
    fn typed_in_one_go_is_undone_in_one_go() {
        let mut e = Edit::default();
        ["h", "e", "y"].into_iter().for_each(|c| e.put(c));
        e.put(" ");
        ["y", "o"].into_iter().for_each(|c| e.put(c));
        e.undo();
        assert_eq!(e.text, "hey ");
        e.undo();
        e.undo();
        assert_eq!(e.text, "");
        e.put("a\r\nb\x1b[31m");
        assert_eq!(e.text, "a\nb[31m");
    }

    #[test]
    fn long_lines_break_at_spaces_and_the_cursor_follows() {
        let mut e = of("the quick brown fox jumps");
        let (l, c) = e.show(10, 9);
        assert_eq!(l, ["the quick ", "brown fox ", "jumps"]);
        assert_eq!(c, (5, 2));
        assert!(e.updown(10, false));
        assert_eq!(e.show(10, 9).1, (5, 1));
        assert!(e.updown(10, false) && !e.updown(10, false));
        assert!(e.updown(10, true) && e.updown(10, true) && !e.updown(10, true));
        assert_eq!(e.at, e.text.len());
        // only the last lines fit: those with the cursor
        assert_eq!(e.show(10, 2).0, ["brown fox ", "jumps"]);
        e.press(10, 9, 4, 0);
        assert_eq!(e.at, 4);
        // the end of a broken line is still that line
        e.press(10, 9, 40, 0);
        assert_eq!(e.show(10, 9).1 .1, 0);
        assert_eq!(of("abcdefghijkl").show(5, 9).0, ["abcde", "fghij", "kl"]);
    }

    #[test]
    fn what_was_written_before_comes_back() {
        let mut e = of("first");
        e.take();
        e.put("second");
        e.take();
        e.put("half");
        assert!(e.older() && e.text == "second");
        assert!(e.older() && e.text == "first");
        assert!(!e.older());
        assert!(e.newer() && e.newer() && e.text == "half" && !e.newer());
    }

    #[test]
    fn a_word_that_asks_for_a_list() {
        assert_eq!(of("/co").word('/'), Some((0, "co")));
        assert_eq!(of("see /co").word('/'), None);
        assert_eq!(of("look at @src/ma").word('@'), Some((8, "src/ma")));
        assert_eq!(of("a@b").word('@'), None);
    }
}
