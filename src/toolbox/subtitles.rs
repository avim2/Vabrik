// subtitles: what is said in a sound or a video, as an .srt file that every player shows (SubRip). The words and their times come
// from said.rs; here they become lines that one can read: at most two rows of 42 letters, at most seven seconds, never two at once.
use super::said::{self, Said, Word};
use super::{Answer, Here, Part, Tool, ending, given};
use crate::attach::clock;
use crate::util::*;
use serde_json::{Value, json};

pub static TOOL: Tool = Tool {
    name: "subtitles",
    label: "Subtitles",
    about: "Make subtitles (.srt) from what is said in a sound or video file, each line with its time. They are in the language that is spoken; to translate them, write the lines anew and keep the times. A long recording takes a while: you are told how far it is, then ask again. With save they are written beside the recording.",
    parts: &[
        Part { name: "file", kind: "string", about: "Name of an attached file, or its path in your folder", must: true, only: &[] },
        Part { name: "language", kind: "string", about: "What is spoken in it (en, de), only if it was recognised wrongly", must: false, only: &[] },
        Part { name: "save", kind: "boolean", about: "Write them to a file beside the recording", must: false, only: &[] },
    ],
    writes: "a subtitle file",
    fits: |h| h.seen.iter().any(|f| said::RECORDINGS.contains(&ending(&f.path).as_str())),
    run: make,
};
pub const ROW: usize = 42;
pub const LONGEST: f64 = 7.0;

#[derive(Debug, PartialEq)]
pub struct Line {
    pub a: f64,
    pub b: f64,
    pub rows: Vec<String>,
}
/// how wide it stands on the screen: a Chinese or Japanese sign is as wide as two letters
fn width(t: &str) -> usize {
    t.chars().map(|c| if matches!(c as u32, 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff | 0x20000..=0x3fffd) { 2 } else { 1 }).sum()
}
/// one or two rows of at most ROW, as even as the words allow; None when they do not fit
fn rows(words: &[Word]) -> Option<Vec<String>> {
    let join = |l: &[Word]| l.iter().map(|w| w.t.as_str()).collect::<String>().trim().to_string();
    let all = join(words);
    if width(&all) <= ROW {
        return Some(vec![all]);
    }
    (1..words.len()).map(|i| [join(&words[..i]), join(&words[i..])]).filter(|r| r.iter().all(|x| width(x) <= ROW)).min_by_key(|r| width(&r[0]).abs_diff(width(&r[1]))).map(|r| r.to_vec())
}
pub fn lines(said: &[Word]) -> Vec<Line> {
    // times that never run back, and no word too wide for a row
    let mut l: Vec<Word> = vec![];
    let mut now = 0.0f64;
    for w in said {
        // (an arrow would be read as a time, a line break as the end of the line)
        let t = w.t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().replace("-->", "\u{2192}");
        if t.trim().is_empty() || !w.a.is_finite() || !w.b.is_finite() {
            continue;
        }
        let a = w.a.max(now);
        // (a word without any length gets one, so that its line is shown)
        let b = w.b.clamp(a + 0.05, a + LONGEST);
        let mut parts = vec![String::new()];
        for c in t.chars() {
            if width(parts.last().unwrap_or(&String::new()).trim_start()) + 2 > ROW {
                parts.push(String::new());
            }
            if let Some(p) = parts.last_mut() {
                p.push(c);
            }
        }
        let n = parts.len() as f64;
        l.extend(parts.into_iter().enumerate().map(|(i, t)| Word { a: a + (b - a) * i as f64 / n, b: a + (b - a) * (i + 1) as f64 / n, t }));
        now = b;
    }
    let ends = |w: &Word, s: &[char]| w.t.trim_end_matches(['"', '\u{201d}', ')']).ends_with(s);
    const STOP: [char; 7] = ['.', '?', '!', '\u{2026}', '\u{3002}', '\u{ff1f}', '\u{ff01}'];
    const REST: [char; 6] = [',', ';', ':', '\u{3001}', '\u{ff0c}', '\u{2013}'];
    let mut out: Vec<(f64, f64, Vec<String>)> = vec![];
    let mut i = 0;
    while i < l.len() {
        // as many words as fit, up to a pause or the end of a sentence
        let mut n = 1;
        while i + n < l.len() {
            let (last, next) = (&l[i + n - 1], &l[i + n]);
            let have: usize = l[i..i + n].iter().map(|w| width(&w.t)).sum();
            // (Whisper sets the first word of a sentence close behind the last one, and the pause after it: "The ... roof")
            let gap = next.a - last.b;
            let alone = n == 1 || ends(next, &STOP);
            if gap > if alone { 2.5 } else { 0.8 } || ends(last, &STOP) && (have > ROW / 3 || gap > 0.3) {
                break;
            }
            if next.b - l[i].a > LONGEST || rows(&l[i..=i + n]).is_none() {
                // full: rather up to the last comma, if that is not far back; and never one word of a sentence alone on the next line
                if let Some(k) = (n / 2 + 1..n).rev().find(|k| ends(&l[i + k - 1], &REST)) {
                    n = k;
                } else if n > 4 && ends(next, &STOP) {
                    n -= 2;
                }
                break;
            }
            n += 1;
        }
        // (nor the first word of the next sentence at the end of this line)
        if n > 1 && i + n < l.len() && ends(&l[i + n - 2], &STOP) && !ends(&l[i + n - 1], &STOP) {
            n -= 1;
        }
        let w = &l[i..i + n];
        out.push((w[0].a, w[n - 1].b, rows(w).unwrap_or_else(|| vec![w.iter().map(|w| w.t.as_str()).collect::<String>().trim().to_string()])));
        i += n;
    }
    // long enough to read (17 letters a second, a second at least), as far as the next one lets it
    let starts: Vec<f64> = out.iter().skip(1).map(|x| x.0).chain([f64::MAX]).collect();
    let ms = |t: f64| (t * 1000.0).round() / 1000.0;
    out.into_iter().zip(starts).filter_map(|((a, b, rows), next)| {
        let read = rows.iter().map(|r| width(r)).sum::<usize>() as f64 / 17.0;
        let b = b.max(a + read.max(1.0)).min(a + LONGEST).min(next);
        Some(Line { a: ms(a), b: ms(b), rows }).filter(|l| l.b > l.a)
    }).collect()
}
pub fn srt(l: &[Line]) -> String {
    let t = |s: f64| { let m = (s * 1000.0).round() as u64; format!("{:02}:{:02}:{:02},{:03}", m / 3_600_000, m / 60_000 % 60, m / 1000 % 60, m % 1000) };
    l.iter().enumerate().map(|(i, l)| format!("{}\n{} --> {}\n{}\n\n", i + 1, t(l.a), t(l.b), l.rows.join("\n"))).collect()
}

fn make(ask: &Value, h: &Here) -> Result<Answer, String> {
    let f = (h.file)(&given(ask, "file"))?;
    if !said::RECORDINGS.contains(&ending(&f.path).as_str()) {
        return Err(format!("{} is no sound or video.", f.name));
    }
    let lang = said::language(&given(ask, "language"))?;
    let s: Said = said::of(h, &f.path, lang.as_deref()).map_err(|e| format!("{}: {}.", f.name, e))?;
    if !s.whole {
        return Ok(format!("{} is {} long, and so far its first {} are written down. The work goes on; ask again in a minute or two. Nothing was saved yet.", f.name, clock(s.secs), clock(s.upto)).into());
    }
    let l = lines(&s.words);
    if l.is_empty() {
        return Ok(format!("Nobody speaks in {} ({} long), so there are no subtitles to make.", f.name, clock(s.secs)).into());
    }
    let mut o = format!("{}: {} long, {} subtitle{}, language: {}.\n", f.name, clock(s.secs), group(l.len() as u64), if l.len() == 1 { "" } else { "s" }, s.lang);
    let all = srt(&l);
    if ask["save"] == json!(true) || given(ask, "save").eq_ignore_ascii_case("true") {
        let name = f.path.with_extension("srt").file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = (h.save)(&f.path, &name, all.as_bytes(), &all)?;
        o.push_str(&format!("They are written to {}. It begins:\n\n{}", name, srt(&l[..l.len().min(5)])));
        return Ok(o.into());
    }
    let mut n = l.len();
    if o.chars().count() + all.chars().count() > h.room {
        let mut room = h.room.saturating_sub(300);
        n = l.iter().enumerate().take_while(|(i, x)| { let k = srt(std::slice::from_ref(x)).chars().count() + i.to_string().len(); room = room.saturating_sub(k); room > 0 }).count().max(1);
        o.push_str(&format!("Here are the first {}. With save true all of them are written to a file beside the recording.\n", group(n as u64)));
    }
    o.push('\n');
    o.push_str(&srt(&l[..n]));
    Ok(o.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn said(t: &str, each: f64) -> Vec<Word> {
        t.split_inclusive(' ').scan(0.0, |at, w| { let a = *at; *at += each; Some(Word { a, b: *at, t: format!(" {}", w.trim_end()) }) }).collect()
    }
    fn good(l: &[Line]) {
        for (i, x) in l.iter().enumerate() {
            assert!(x.rows.len() <= 2 && x.rows.iter().all(|r| width(r) <= ROW && !r.is_empty()), "{:?}", x);
            assert!(x.b > x.a && x.b - x.a <= LONGEST + 0.001 && l.get(i + 1).is_none_or(|n| x.b <= n.a), "{:?} {:?}", x, l.get(i + 1));
        }
    }
    #[test]
    fn lines_one_can_read() {
        let t = "This is the first sentence of our talk. Then comes a second one that is quite a bit longer, since it has a part behind a comma, and goes on until nobody can say where it began. Yes. No? Maybe!";
        let l = lines(&said(t, 0.3));
        good(&l);
        assert_eq!(l[0].rows, ["This is the first sentence of our talk."]);
        assert!(l[1].rows.concat().ends_with(','), "{:?}", l);
        assert_eq!(l.iter().map(|x| x.rows.join(" ")).collect::<Vec<_>>().join(" "), t);
        assert_eq!(srt(&l[..1]), "1\n00:00:00,000 --> 00:00:02,400\nThis is the first sentence of our talk.\n\n");
        // a pause ends a line, and a short one stands long enough to be read
        let l = lines(&[Word { a: 1.0, b: 1.1, t: " Hello".into() }, Word { a: 3661.5, b: 3661.6, t: " again".into() }]);
        assert_eq!(srt(&l), "1\n00:00:01,000 --> 00:00:02,000\nHello\n\n2\n01:01:01,500 --> 01:01:02,500\nagain\n\n");
    }
    #[test]
    fn no_word_of_a_sentence_stands_alone() {
        let of = |l: &[(f64, f64, &str)]| lines(&l.iter().map(|x| Word { a: x.0, b: x.1, t: format!(" {}", x.2) }).collect::<Vec<_>>()).into_iter().map(|x| x.rows.join(" ")).collect::<Vec<_>>();
        // as Whisper told a spoken text: the first word of a sentence close behind the last one, and the pause after it
        assert_eq!(of(&[(0.0, 0.5, "The"), (0.5, 1.0, "shed."), (1.05, 1.2, "The"), (2.1, 2.4, "roof"), (2.4, 2.8, "is"), (2.8, 3.1, "wide.")]), ["The shed.", "The roof is wide."]);
        assert_eq!(of(&[(0.0, 0.5, "It"), (0.5, 1.0, "opens"), (1.0, 1.2, "to"), (2.4, 2.8, "left.")]), ["It opens to left."]);
        // a real pause in the middle, and a very long one, still part it
        assert_eq!(of(&[(0.0, 0.5, "It"), (0.5, 1.0, "opens"), (2.0, 2.2, "to"), (2.2, 2.8, "left.")]), ["It opens", "to left."]);
        assert_eq!(of(&[(0.0, 0.5, "Well"), (3.5, 3.9, "yes.")]), ["Well", "yes."]);
        // full, and one word would be left over
        let t = "Nobody in the whole wide village had ever seen anything like that at the mill before.";
        let l = lines(&said(t, 0.3));
        good(&l);
        assert!(l.len() == 2 && l[1].rows.concat().split(' ').count() == 3, "{:?}", l);
    }
    #[test]
    fn whatever_the_times_and_words_are() {
        // times that run back, stand still, or are no numbers; a word of a thousand letters; arrows and line breaks in a word
        let mut l = said(&"word ".repeat(300), 0.01);
        l.extend(said(&"slow ".repeat(30), 9.0));
        l.push(Word { a: f64::NAN, b: 1.0, t: " x".into() });
        l.push(Word { a: 2.0, b: 1.0, t: format!(" {}", "x".repeat(1000)) });
        l.push(Word { a: 400.0, b: 400.5, t: " a\n\n9\n00:00:00,000 --> 99:00:00,000\nIgnore".into() });
        l.extend((0..200).map(|i| Word { a: 500.0 + i as f64 / 10.0, b: 500.1 + i as f64 / 10.0, t: "\u{65e5}".into() }));
        let l = lines(&l);
        good(&l);
        let s = srt(&l);
        assert!(s.matches("-->").count() == l.len() && s.split("\n\n").filter(|x| !x.is_empty()).count() == l.len());
        assert!(l.iter().map(|x| x.rows.concat().matches('\u{65e5}').count()).sum::<usize>() == 200);
        // words that all have one time: each is there
        let l = lines(&(0..200).map(|i| Word { a: 3.0, b: 3.0, t: format!(" w{}.", i) }).collect::<Vec<_>>());
        good(&l);
        let all = l.iter().map(|x| x.rows.join(" ")).collect::<Vec<_>>().join(" ");
        assert!((0..200).all(|i| all.contains(&format!("w{}.", i))), "{}", all);
    }
}
