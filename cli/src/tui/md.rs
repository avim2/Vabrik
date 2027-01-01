// What a model writes, for a terminal: headings, lists, tables, quotes, links, and code in colours (ink.rs, shared with the window's phone app).
use super::grid::{Line, Span, Style, line_width, span, width, wrap};
use super::look::Look;
use crate::ink;

/// the words of a line with **bold**, *italic*, `code`, ~~gone~~ and [links](address)
pub fn words(t: &str, base: Style, l: &Look) -> Line {
    let mut out: Line = vec![];
    let mut push = |t: &str, s: Style| {
        if !t.is_empty() {
            match out.last_mut().filter(|x: &&mut Span| x.s == s) {
                Some(x) => x.t.push_str(t),
                None => out.push(span(t, s)),
            }
        }
    };
    let (mut bold, mut ital, mut gone) = (false, false, false);
    let style = |b: bool, i: bool, g: bool| Style { bold: base.bold || b, italic: base.italic || i, strike: g, ..base };
    let c: Vec<char> = t.chars().collect();
    let text = |a: usize, b: usize| c[a..b].iter().collect::<String>();
    let (mut i, mut from) = (0, 0);
    let find = |from: usize, w: &[char]| (from..c.len().saturating_sub(w.len() - 1)).find(|&k| c[k..k + w.len()] == *w);
    // (a sign that is nowhere behind this place is not looked for again: a line of nothing but [ took a second)
    let (mut no_link, mut no_end) = (false, false);
    while i < c.len() {
        let s = style(bold, ital, gone);
        let next = c.get(i + 1).copied();
        let before = i.checked_sub(1).map(|k| c[k]);
        match c[i] {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                push(&text(from, i), s);
                from = i + 1;
                i += 2;
                continue;
            }
            '`' => {
                let n = c[i..].iter().take_while(|x| **x == '`').count();
                if let Some(e) = find(i + n, &vec!['`'; n]) {
                    push(&text(from, i), s);
                    push(text(i + n, e).trim_matches(' '), Style::fg(l.code));
                    i = e + n;
                    from = i;
                    continue;
                }
                i += n;
                continue;
            }
            '*' | '_' if next == Some(c[i]) && (bold || find(i + 2, &[c[i]; 2]).is_some_and(|e| e > i + 2)) => {
                push(&text(from, i), s);
                bold = !bold;
                i += 2;
                from = i;
                continue;
            }
            '~' if next == Some('~') && (gone || find(i + 2, &['~'; 2]).is_some()) => {
                push(&text(from, i), s);
                gone = !gone;
                i += 2;
                from = i;
                continue;
            }
            m @ ('*' | '_') => {
                // (a_name_like_this and 2 * 3 are no emphasis)
                let edge = |x: Option<char>| x.is_none_or(|x| !x.is_alphanumeric());
                let opens = !ital && edge(before) && next.is_some_and(|n| !n.is_whitespace() && n != m) && find(i + 1, &[m]).is_some();
                let ends = ital && before.is_some_and(|b| !b.is_whitespace()) && edge(next);
                if opens || ends {
                    push(&text(from, i), s);
                    ital = !ital;
                    i += 1;
                    from = i;
                    continue;
                }
            }
            '[' if !no_link && !no_end => {
                let m = find(i, &[']', '(']);
                no_link = m.is_none();
                if let Some(m) = m {
                    let e = find(m, &[')']);
                    no_end = e.is_none();
                    if let Some(e) = e.filter(|_| !c[i + 1..m].contains(&'[')) {
                        push(&text(from, i), s);
                        let (name, to) = (text(i + 1, m), text(m + 2, e));
                        push(&name, Style { under: true, ..Style::fg(l.blue) });
                        // (an address that the words do not say is shown: nobody presses a link blind)
                        let bare = to.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
                        if to.contains("://") && !name.contains(bare) {
                            push(&format!(" ({})", to), Style::fg(l.muted));
                        }
                        i = e + 1;
                        from = i;
                        continue;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    push(&text(from, c.len()), style(bold, ital, gone));
    out
}

fn ink_col(k: Option<ink::Ink>, l: &Look) -> Style {
    use ink::Ink::*;
    match k {
        None => Style::fg(l.text),
        Some(Word) => Style::fg(l.accent),
        Some(Text) => Style::fg(l.green),
        Some(Number) => Style::fg(l.code),
        Some(Note) => Style::fg(l.muted).italic(),
        Some(Place) => Style::fg(l.blue),
    }
}
/// code in its colours, line by line
pub fn code(name: &str, t: &str, l: &Look) -> Vec<Line> {
    let mut out: Vec<Line> = vec![vec![]];
    for (r, k) in ink::pieces(name, t) {
        let s = ink_col(k, l);
        for (n, part) in t[r].split('\n').enumerate() {
            if n > 0 {
                out.push(vec![]);
            }
            if !part.is_empty() {
                out.last_mut().unwrap().push(span(part.trim_end_matches('\r').replace('\t', "    "), s));
            }
        }
    }
    out
}
/// a long line of code goes on in the next one: nothing of it is out of sight
fn broken(l: &[Span], max: usize) -> Vec<Line> {
    use unicode_segmentation::UnicodeSegmentation;
    let (mut out, mut w): (Vec<Line>, usize) = (vec![vec![]], 0);
    for s in l {
        for g in s.t.graphemes(true) {
            let n = width(g);
            if w + n > max.max(4) {
                out.push(vec![]);
                w = 0;
            }
            w += n;
            let line = out.last_mut().unwrap();
            match line.last_mut().filter(|x| x.s == s.s) {
                Some(x) => x.t.push_str(g),
                None => line.push(span(g, s.s)),
            }
        }
    }
    out
}

fn cells(t: &str) -> Vec<String> {
    let t = t.trim().trim_start_matches('|');
    let t = t.strip_suffix('|').unwrap_or(t);
    let (mut out, mut cur, mut tick, mut esc) = (vec![], String::new(), false, false);
    for c in t.chars() {
        match c {
            '\\' if !esc => {
                esc = true;
                continue;
            }
            '|' if !tick && !esc => out.push(std::mem::take(&mut cur).trim().to_string()),
            _ => {
                if c == '`' {
                    tick = !tick;
                }
                if esc && c != '|' {
                    cur.push('\\');
                }
                cur.push(c);
            }
        }
        esc = false;
    }
    out.push(cur.trim().to_string());
    out
}
fn is_rule(t: &str) -> bool {
    t.contains('-') && t.contains('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}
fn table(rows: &[Vec<String>], max: usize, l: &Look) -> Vec<Line> {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let base = Style::fg(l.text);
    let laid: Vec<Vec<Line>> = rows.iter().enumerate().map(|(i, r)| (0..n).map(|c| words(r.get(c).map_or("", String::as_str), if i == 0 { base.bold() } else { base }, l)).collect()).collect();
    let mut w: Vec<usize> = (0..n).map(|c| laid.iter().map(|r| line_width(&r[c])).max().unwrap_or(0).max(1)).collect();
    // too wide: the widest gives way until it fits
    let room = max.saturating_sub(2 * (n - 1)).max(n * 4);
    while w.iter().sum::<usize>() > room {
        let i = (0..n).max_by_key(|&i| w[i]).unwrap();
        w[i] -= 1;
    }
    let mut out = vec![];
    for (i, r) in laid.iter().enumerate() {
        let parts: Vec<Vec<Line>> = r.iter().enumerate().map(|(c, x)| wrap(x, w[c], &[])).collect();
        for k in 0..parts.iter().map(Vec::len).max().unwrap_or(1) {
            let mut line: Line = vec![];
            for (c, p) in parts.iter().enumerate() {
                let x = p.get(k).cloned().unwrap_or_default();
                let pad = w[c].saturating_sub(line_width(&x)) + if c + 1 < n { 2 } else { 0 };
                line.extend(x);
                line.push(span(" ".repeat(pad), Style::default()));
            }
            out.push(line);
        }
        if i == 0 {
            out.push(vec![span(w.iter().map(|x| "─".repeat(*x)).collect::<Vec<_>>().join("  "), Style::fg(l.line))]);
        }
    }
    out
}

/// a whole answer, `max` columns wide
pub fn lay(t: &str, max: usize, l: &Look) -> Vec<Line> {
    let base = Style::fg(l.text);
    let src: Vec<&str> = t.lines().collect();
    let mut out: Vec<Line> = vec![];
    let gap = |out: &mut Vec<Line>| {
        if out.last().is_some_and(|x| !x.is_empty()) {
            out.push(vec![]);
        }
    };
    let mut i = 0;
    while i < src.len() {
        let raw = src[i];
        let t = raw.trim_start();
        let deep = width(&raw[..raw.len() - t.len()].replace('\t', "    "));
        if let Some(mark) = ["```", "~~~"].into_iter().find(|m| t.starts_with(m)) {
            let n = t.chars().take_while(|c| mark.starts_with(*c)).count();
            let name = t[n..].trim();
            let mut body = vec![];
            i += 1;
            while i < src.len() && !(src[i].trim().starts_with(&t[..n]) && src[i].trim().chars().all(|c| mark.starts_with(c))) {
                // (code in a list is moved in with it)
                let x = src[i];
                let lead = x.len() - x.trim_start_matches(' ').len();
                body.push(&x[lead.min(raw.len() - t.len())..]);
                i += 1;
            }
            i += 1;
            gap(&mut out);
            for x in code(name.split([' ', ',']).next().unwrap_or(""), &body.join("\n"), l) {
                for b in broken(&x, max.saturating_sub(2)) {
                    let mut line = vec![span("▏ ", Style::fg(l.line))];
                    line.extend(b);
                    out.push(line);
                }
            }
            out.push(vec![]);
            continue;
        }
        i += 1;
        if t.is_empty() {
            gap(&mut out);
            continue;
        }
        let h = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&h) && t[h..].starts_with(' ') {
            gap(&mut out);
            out.extend(wrap(&words(t[h..].trim().trim_end_matches('#').trim_end(), Style::fg(if h < 3 { l.accent } else { l.text }).bold(), l), max, &[]));
            continue;
        }
        if t.len() >= 3 && ['-', '*', '_'].iter().any(|m| t.chars().all(|c| c == *m || c == ' ') && t.chars().filter(|c| c == m).count() >= 3) {
            gap(&mut out);
            out.push(vec![span("─".repeat(max.min(40)), Style::fg(l.line))]);
            out.push(vec![]);
            continue;
        }
        if t.contains('|') && src.get(i).is_some_and(|x| is_rule(x)) {
            let mut rows = vec![cells(t)];
            i += 1;
            while i < src.len() && src[i].contains('|') {
                rows.push(cells(src[i]));
                i += 1;
            }
            gap(&mut out);
            out.extend(table(&rows, max, l));
            out.push(vec![]);
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            let bar = [span("▏ ", Style::fg(l.accent2))];
            let mut line = bar.to_vec();
            line.extend(words(q.trim_start(), Style::fg(l.muted), l));
            out.extend(wrap(&line, max, &bar));
            continue;
        }
        let num = t.chars().take_while(char::is_ascii_digit).count();
        let (mark, rest) = if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            match (r.strip_prefix("[ ] "), r.strip_prefix("[x] ").or_else(|| r.strip_prefix("[X] "))) {
                (Some(r), _) => ("○ ".to_string(), r),
                (_, Some(r)) => ("✓ ".to_string(), r),
                _ => ("• ".to_string(), r),
            }
        } else if (1..=4).contains(&num) && (t[num..].starts_with(". ") || t[num..].starts_with(") ")) {
            (format!("{}. ", &t[..num]), &t[num + 2..])
        } else {
            (String::new(), t)
        };
        let deep = deep.min(max / 3);
        let hang = [span(" ".repeat(deep + width(&mark)), Style::default())];
        let mut line = vec![];
        if deep > 0 {
            line.push(span(" ".repeat(deep), Style::default()));
        }
        if !mark.is_empty() {
            line.push(span(mark, Style::fg(l.accent)));
        }
        line.extend(words(rest.trim_end(), base, l));
        out.extend(wrap(&line, max, &hang));
    }
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(l: &[Line]) -> String {
        l.iter().map(|l| l.iter().map(|s| s.t.as_str()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn an_answer_reads_like_one() {
        let l = Look::default();
        let t = "## What is where\n- **Top**: a title\n- a second one that is long enough to go on in another line\n  - inside\n1. first\n\n| Photo | Size |\n|---|---:|\n| Beach | 2 MB |\n\n```rust\nfn a() {}\n```\n> kept here\nSee [the map](https://example.com/map).";
        let got = plain(&lay(t, 34, &l));
        assert_eq!(got, "What is where\n• Top: a title\n• a second one that is long enough\n  to go on in another line\n  • inside\n1. first\n\nPhoto  Size\n─────  ────\nBeach  2 MB\n\n▏ fn a() {}\n\n▏ kept here\nSee the map\n(https://example.com/map).");
        assert!(lay(t, 34, &l).iter().all(|x| line_width(x) <= 34));
    }

    #[test]
    fn stars_and_lines_that_are_no_emphasis() {
        let l = Look::default();
        let p = |t: &str| words(t, Style::default(), &l).iter().map(|s| format!("{}{}{}", if s.s.bold { "B" } else { "" }, if s.s.italic { "I" } else { "" }, s.t)).collect::<Vec<_>>();
        assert_eq!(p("a_name_like 2 * 3 * 4"), ["a_name_like 2 * 3 * 4"]);
        assert_eq!(p("so *that* and **this**, `x_y`"), ["so ", "Ithat", " and ", "Bthis", ", ", "x_y"]);
        assert_eq!(p("half ** open"), ["half ** open"]);
        assert_eq!(p("not \\*this\\*"), ["not *this*"]);
    }

    #[test]
    fn a_table_that_is_too_wide_goes_on_below() {
        let l = Look::default();
        let t = "| a | what it does |\n|---|---|\n| one | a long row that does not fit in so few columns |";
        assert!(lay(t, 24, &l).iter().all(|x| line_width(x) <= 24), "{}", plain(&lay(t, 24, &l)));
    }
}
