// What the Desk voice reads out of a reply, and what a spoken turn means. Prose only: code blocks, tables, diffs, long
// paths and links are summarised ("a code block of 40 lines is on screen"), markdown is stripped. Replies are split into
// sentences while the model is still writing, so the first sentence can be spoken before the reply ends.

/// streaming splitter for one reply: feed the text as it grows, take finished sentences
#[derive(Default)]
pub struct Splitter {
    /// all text seen so far (the reply as shown)
    pub text: String,
    /// bytes of `text` already turned into sentences
    pos: usize,
    /// inside a ``` fence
    fence: bool,
    fence_lines: usize,
    /// paragraph count of spoken prose (the first paragraph is read; the rest waits for "more")
    pub para: usize,
    /// sentences handed out
    pub count: usize,
    /// prose held back because it is past the first paragraph
    pub held: Vec<String>,
    /// table rows seen in a row (one summary per table)
    table_rows: usize,
    /// the first paragraph has ended and nothing more will be read unless the owner says "more"
    pub capped: bool,
}

pub const MAX_FIRST_CHARS: usize = 700;

impl Splitter {
    /// add text; returns sentences ready to speak now
    pub fn push(&mut self, delta: &str) -> Vec<String> {
        self.text.push_str(delta);
        self.drain(false)
    }
    /// the reply ended: everything left, plus "the rest is on screen" when something was held back
    pub fn finish(&mut self) -> Vec<String> {
        let mut v = self.drain(true);
        if self.fence {
            v.extend(self.emit(format!("A code block of {} lines is on screen.", self.fence_lines.max(1))));
            self.fence = false;
        }
        if self.table_rows > 0 {
            self.table_rows = 0;
        }
        if !self.held.is_empty() {
            v.push("The rest is on screen.".into());
        }
        v
    }
    /// "more": the held-back sentences
    pub fn more(&mut self) -> Vec<String> {
        std::mem::take(&mut self.held)
    }

    fn emit(&mut self, s: String) -> Vec<String> {
        let s = s.trim().to_string();
        if s.is_empty() || !s.chars().any(|c| c.is_alphanumeric()) {
            return vec![];
        }
        if self.capped {
            self.held.push(s);
            return vec![];
        }
        self.count += 1;
        vec![s]
    }

    fn drain(&mut self, end: bool) -> Vec<String> {
        let mut out = vec![];
        loop {
            let rest = self.text[self.pos..].to_string();
            // work line by line for block structure (fences, tables, blank lines)
            let Some(nl) = rest.find('\n') else {
                if end && !rest.trim().is_empty() {
                    let line = rest.to_string();
                    self.pos = self.text.len();
                    out.extend(self.line(&line, true));
                }
                // inside a line: speak finished sentences of plain prose early
                if !end && !self.fence && !rest.trim_start().starts_with('|') && !rest.trim_start().starts_with("```") {
                    if let Some(cut) = sentence_cut(&rest) {
                        let s = rest[..cut].to_string();
                        self.pos += cut;
                        out.extend(self.prose(&s));
                        continue;
                    }
                }
                break;
            };
            let line = rest[..nl].to_string();
            self.pos += nl + 1;
            out.extend(self.line(&line, false));
        }
        out
    }

    fn line(&mut self, line: &str, last: bool) -> Vec<String> {
        let t = line.trim();
        let mut out = vec![];
        if t.starts_with("```") || t.starts_with("~~~") {
            if self.fence {
                self.fence = false;
                let n = self.fence_lines;
                out.extend(self.emit(format!("A code block of {} line{} is on screen.", n, if n == 1 { "" } else { "s" })));
            } else {
                self.fence = true;
                self.fence_lines = 0;
            }
            return out;
        }
        if self.fence {
            self.fence_lines += 1;
            return out;
        }
        if t.starts_with('|') {
            if self.table_rows == 0 {
                out.extend(self.emit("A table is on screen.".into()));
            }
            self.table_rows += 1;
            return out;
        }
        self.table_rows = 0;
        if t.is_empty() {
            // a paragraph ends: after the first paragraph of prose (or a long one), the rest waits
            if self.count > 0 {
                self.para += 1;
                if self.para >= 1 {
                    self.capped = true;
                }
            }
            return out;
        }
        if looks_like_diff(t) {
            return out;
        }
        out.extend(self.prose(&format!("{}{}", t, if last { "" } else { " " })));
        if self.count > 0 && self.spoken_chars() > MAX_FIRST_CHARS {
            self.capped = true;
        }
        out
    }

    fn spoken_chars(&self) -> usize {
        self.text[..self.pos].len()
    }

    fn prose(&mut self, s: &str) -> Vec<String> {
        let clean = clean_markdown(s);
        let mut out = vec![];
        for sent in split_sentences(&clean) {
            out.extend(self.emit(sent));
        }
        out
    }
}

fn looks_like_diff(t: &str) -> bool {
    t.starts_with("@@") || t.starts_with("+++") || t.starts_with("---") || t.starts_with("diff --git")
}

/// end of the first finished sentence in a line still being written (after . ! ? followed by a space)
fn sentence_cut(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    for i in 0..b.len().saturating_sub(1) {
        if matches!(b[i], b'.' | b'!' | b'?') && b[i + 1] == b' ' {
            // not "e.g. " or a number like "3. "
            let before = &s[..i];
            let word = before.rsplit(' ').next().unwrap_or("");
            if matches!(word.to_lowercase().as_str(), "e.g" | "i.e" | "etc" | "vs" | "mr" | "dr" | "no") || word.chars().all(|c| c.is_ascii_digit()) && !word.is_empty() {
                continue;
            }
            if i + 2 >= 12 {
                return Some(i + 2);
            }
        }
    }
    None
}

pub fn split_sentences(s: &str) -> Vec<String> {
    let mut v = vec![];
    let mut rest = s;
    while let Some(c) = sentence_cut(rest) {
        v.push(rest[..c].trim().to_string());
        rest = &rest[c..];
    }
    if !rest.trim().is_empty() {
        v.push(rest.trim().to_string());
    }
    v
}

/// links and pictures as their words. A mere number before an address is a source, and those are not read out
fn without_links(s: &str) -> String {
    let close = |s: &str, open: char, shut: char| {
        let mut deep = 0;
        s.char_indices().take(4000).find_map(|(i, c)| {
            deep += (c == open) as i32 - (c == shut) as i32;
            (deep == 0).then_some(i)
        })
    };
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(a) = rest.find('[') {
        let t = &rest[a..];
        let hit = close(t, '[', ']').filter(|b| t[b + 1..].starts_with('(') && !rest[..a].ends_with(char::is_alphanumeric)).and_then(|b| close(&t[b + 1..], '(', ')').map(|e| (b, b + 1 + e)));
        let Some((b, e)) = hit else {
            out.push_str(&rest[..a + 1]);
            rest = &rest[a + 1..];
            continue;
        };
        let words = t[1..b].trim();
        out.push_str(rest[..a].strip_suffix('!').unwrap_or(&rest[..a]));
        if words.chars().all(|c| c.is_ascii_digit()) {
            out.truncate(out.trim_end().len());
        } else {
            out.push_str(words);
        }
        rest = &t[e + 1..];
    }
    out.push_str(rest);
    out
}

/// markdown and machine text out of one line of prose
pub fn clean_markdown(s: &str) -> String {
    let mut t = without_links(s.trim_start());
    // headings, quotes, list bullets
    for p in ["###### ", "##### ", "#### ", "### ", "## ", "# ", "> ", "- ", "* ", "+ "] {
        if let Some(x) = t.strip_prefix(p) {
            t = x.to_string();
            break;
        }
    }
    let mut out = String::with_capacity(t.len());
    for w in t.split(' ') {
        let bare = w.trim_matches(|c: char| "`*_()[]<>\"',.;:!?".contains(c));
        let tail: String = w.chars().rev().take_while(|c| ".,;:!?".contains(*c)).collect::<Vec<_>>().into_iter().rev().collect();
        let word = if bare.starts_with("http://") || bare.starts_with("https://") {
            format!("a link{}", tail)
        } else if is_long_path(bare) {
            match file_name(bare) {
                Some(f) => format!("{}{}", f, tail),
                None => format!("a path{}", tail),
            }
        } else if bare.len() > 28 && !bare.contains(' ') && bare.chars().any(|c| c.is_ascii_digit()) && bare.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            format!("a long id{}", tail)
        } else {
            w.to_string()
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word);
    }
    // inline markup
    let mut r = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' | '_' if !r.ends_with(|x: char| x.is_alphanumeric()) || chars.peek().map(|n| !n.is_alphanumeric()).unwrap_or(true) => {}
            '`' => {}
            '[' => {}
            ']' => {
                // [text](link): drop the link part
                if chars.peek() == Some(&'(') {
                    for x in chars.by_ref() {
                        if x == ')' {
                            break;
                        }
                    }
                }
            }
            _ => r.push(c),
        }
    }
    r.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_long_path(w: &str) -> bool {
    let seps = w.matches(['\\', '/']).count();
    seps >= 2 || (w.len() > 2 && w.as_bytes().get(1) == Some(&b':') && seps >= 1)
}

fn file_name(w: &str) -> Option<String> {
    let f = w.rsplit(['\\', '/']).next()?;
    if f.contains('.') && f.len() <= 32 {
        Some(f.to_string())
    } else {
        None
    }
}

/// what a whole spoken turn means before it becomes a message
#[derive(Debug, PartialEq, Clone)]
pub enum Command {
    /// "stop" / "cancel": stop the model's run (and the voice)
    Stop,
    /// "more": read on
    More,
    /// an approval word while a card waits: a card is clicked, unless the owner let the voice answer it (cards.rs)
    CardWord,
    /// nothing usable (noise, a blank or a Whisper filler like "[BLANK_AUDIO]")
    Empty,
    Message(String),
}

const APPROVAL_WORDS: &[&str] = &["allow", "allow once", "allow it", "always allow", "always", "approve", "approved", "yes", "yes allow", "yeah", "yep", "ok", "okay", "go ahead", "do it", "accept", "deny", "no", "reject", "denied", "decline", "sure", "fine"];

/// one phrase said over and over is that phrase: on a short word the recogniser can fall into a loop ("Allow. Allow. Allow. ...",
/// heard 25 Dec 2026), and its last round may be cut off. Only for the decision below; a message keeps its words
pub(super) fn once(norm: &str) -> String {
    let w: Vec<&str> = norm.split(' ').collect();
    for p in 1..=w.len() / 3 {
        let last = w.len() - 1;
        if w.iter().enumerate().all(|(i, x)| *x == w[i % p] || i == last && w[i % p].starts_with(x)) {
            return w[..p].join(" ");
        }
    }
    norm.to_string()
}

pub fn command(text: &str, card_waiting: bool) -> Command {
    let t = text.trim();
    let norm: String = t.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let norm = norm.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm.is_empty() || is_filler(t) {
        return Command::Empty;
    }
    let norm = once(&norm);
    match norm.as_str() {
        "stop" | "cancel" | "stop it" | "stop stop" => return Command::Stop,
        "more" | "read more" | "go on" | "continue reading" | "keep reading" => return Command::More,
        _ => {}
    }
    if card_waiting && (APPROVAL_WORDS.contains(&norm.as_str()) || norm.split(' ').count() <= 3 && norm.split(' ').any(|w| matches!(w, "allow" | "approve" | "deny" | "reject" | "always"))) {
        return Command::CardWord;
    }
    Command::Message(t.to_string())
}

/// Whisper's non-speech outputs
pub fn is_filler(t: &str) -> bool {
    let l = t.trim().to_lowercase();
    l.is_empty() || l.starts_with('[') && l.ends_with(']') || l.starts_with('(') && l.ends_with(')') || matches!(l.as_str(), "you" | "." | "thank you." | "thanks for watching!" | "bye.")
}

/// word error rate between two texts (normalised words)
pub fn wer(reference: &str, hyp: &str) -> f64 {
    let norm = |s: &str| -> Vec<String> {
        s.to_lowercase().replace('-', " ").chars().filter(|c| c.is_alphanumeric() || c.is_whitespace() || *c == '\'').collect::<String>().split_whitespace().map(String::from).collect()
    };
    let (r, h) = (norm(reference), norm(hyp));
    if r.is_empty() {
        return if h.is_empty() { 0.0 } else { 1.0 };
    }
    let mut d: Vec<Vec<usize>> = vec![vec![0; h.len() + 1]; r.len() + 1];
    for i in 0..=r.len() {
        d[i][0] = i;
    }
    for j in 0..=h.len() {
        d[0][j] = j;
    }
    for i in 1..=r.len() {
        for j in 1..=h.len() {
            let sub = if r[i - 1] == h[j - 1] { 0 } else { 1 };
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + sub);
        }
    }
    d[r.len()][h.len()] as f64 / r.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splitter_streams_and_summarises() {
        let mut s = Splitter::default();
        let mut got = s.push("Hello there, owner. This is the second sen");
        assert_eq!(got, vec!["Hello there, owner.".to_string()]);
        got = s.push("tence.\n```rust\nfn a() {}\nfn b() {}\n```\n");
        assert!(got.iter().any(|x| x == "This is the second sentence."), "{:?}", got);
        assert!(got.iter().any(|x| x.contains("code block of 2 lines")), "{:?}", got);
        let _ = s.push("\nSecond paragraph waits.\n");
        let fin = s.finish();
        assert_eq!(fin.last().map(|x| x.as_str()), Some("The rest is on screen."));
        assert_eq!(s.more(), vec!["Second paragraph waits.".to_string()]);
    }
    #[test]
    fn a_link_is_its_words() {
        for (s, want) in [
            ("The tower is 330 m high [1](https://example.org/a_(b)/c).", "The tower is 330 m high."),
            ("Two of them [1](https://a.example/x) [2](https://b.example/y), at least.", "Two of them, at least."),
            ("See [the manual of the tool](https://example.org/docs/a/b.html), page 3", "See the manual of the tool, page 3"),
            ("![A cat](pictures/cats/one.png) sleeps", "A cat sleeps"),
            ("[https://example.org/a/b](https://example.org/a/b) has it", "a link has it"),
            ("Use list[0](x) and [this", "Use list0 and this"),
        ] {
            assert_eq!(clean_markdown(s), want);
        }
    }
    #[test]
    fn commands() {
        assert_eq!(command("Allow.", true), Command::CardWord);
        // the recogniser's loop on a short word: still a card word, and still the word "stop"
        let loops = "Allow. ".repeat(10);
        assert_eq!(command(&loops, true), Command::CardWord);
        assert_eq!(command("Allow it. Allow it. Allow it. Allow it. Al", true), Command::CardWord);
        assert_eq!(command("Allow. Allow. Allow. Allow. All", true), Command::CardWord);
        assert_eq!(command("Stop. Stop. Stop. Stop.", false), Command::Stop);
        assert_eq!(command(&loops, false), Command::Message(loops.trim().into()));
        assert_eq!(command("Allow the tests to run twice and tell me what they say", true), Command::Message("Allow the tests to run twice and tell me what they say".into()));
        assert_eq!(command("Allow.", false), Command::Message("Allow.".into()));
        assert_eq!(command("Stop.", false), Command::Stop);
        assert_eq!(command("[BLANK_AUDIO]", false), Command::Empty);
        assert!(wer("the quick brown fox", "the quick brown fox.") < 0.01);
    }
}
