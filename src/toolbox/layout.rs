// The text of a page of a PDF as pdftotext lays it out, put into the order in which it is read. Its lines go across the whole page,
// which keeps the columns of a table, and mixes two columns of a newspaper or a contract: "The rent is 500    Pets are allowed".
// Hebrew and Arabic come with marks for a screen and with letters that already have the form of their place in the word.
use std::collections::HashMap;
use std::ops::Range;

/// a longer page is no page of a newspaper
const MOST: usize = 200_000;
/// so many lines side by side, and so many letters on each side of them (the middle of all), are two columns of text
const LINES: usize = 5;
const WIDE: usize = 20;

pub fn page(t: &str) -> String {
    let t = letters(t);
    if t.len() > MOST {
        return t;
    }
    let l: Vec<Vec<char>> = t.lines().map(|l| l.chars().collect()).collect();
    let mut o = vec![];
    columns(l, 0, &mut o);
    o.iter().map(|l| l.iter().collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n").trim_end().to_string()
}

/// without the marks for the direction, and with the plain letters in place of their forms
fn letters(t: &str) -> String {
    if !t.contains(|c| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fb00}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')) {
        return t.to_string();
    }
    let mut o = String::with_capacity(t.len());
    // (a number in a Hebrew line comes as " 500": what stands before it on the screen is read after it)
    let mut left = None;
    for c in t.chars() {
        match c {
            '\u{202a}' => left = Some(o.len()),
            '\u{202c}' => if let Some(at) = left.take() {
                let s = o.split_off(at);
                let core = s.trim();
                let i = s.find(core).unwrap_or(0);
                o.push_str(&s[i + core.len()..]);
                o.push_str(core);
                o.push_str(&s[..i]);
            },
            '\u{200e}' | '\u{200f}' | '\u{202b}' | '\u{202d}' | '\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            '\u{fb00}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => o.push_str(&plain(c)),
            c => o.push(c),
        }
        if c == '\n' {
            left = None;
        }
    }
    o
}
use crate::os::plain;

/// the lines of a page, or of one of its columns, with columns that stand side by side one after the other
fn columns(l: Vec<Vec<char>>, deep: usize, o: &mut Vec<Vec<char>>) {
    // where words begin after a gap, and in how many lines
    let mut at: HashMap<usize, usize> = HashMap::new();
    for c in l.iter().filter(|_| deep < 4) {
        let first = c.iter().position(|c| *c != ' ').unwrap_or(c.len());
        // (a line of the right side alone: its neighbour on the left stands a little higher or lower)
        if (WIDE..c.len()).contains(&first) {
            *at.entry(first).or_insert(0) += 1;
        }
        for i in first + 3..c.len() {
            if c[i] != ' ' && c[i - 1] == ' ' && c[i - 2] == ' ' {
                *at.entry(i).or_insert(0) += 1;
            }
        }
    }
    let mut at: Vec<(usize, usize)> = at.into_iter().filter(|x| x.1 >= LINES).collect();
    at.sort_by_key(|x| (std::cmp::Reverse(x.1), x.0));
    let found = at.iter().take(6).find_map(|(at, _)| blocks(&l, *at).into_iter().find_map(|b| two(&l[b.clone()], *at).map(|apart| (*at, b, apart))));
    let Some((at, b, apart)) = found else {
        o.extend(l);
        return;
    };
    let part = |r: Range<usize>, c: Range<usize>| l[r].iter().map(|l| l[c.start.min(l.len())..c.end.min(l.len())].to_vec()).collect::<Vec<_>>();
    columns(part(0..b.start, 0..usize::MAX), deep + 1, o);
    let side = |c: Range<usize>| if apart { closed(part(b.clone(), c)) } else { part(b.clone(), c) };
    columns(side(0..at), deep + 1, o);
    o.push(vec![]);
    columns(side(at..usize::MAX), deep + 1, o);
    columns(part(b.end..l.len(), 0..usize::MAX), deep + 1, o);
}
/// one side of two whose lines stand at different heights: a single empty line is where the other side has one. More of them are a gap
fn closed(l: Vec<Vec<char>>) -> Vec<Vec<char>> {
    let none: Vec<bool> = l.iter().map(|l| l.iter().all(|c| *c == ' ')).collect();
    l.into_iter().enumerate().filter(|(i, _)| !none[*i] || *i > 0 && none[i - 1] || none.get(i + 1) == Some(&true)).map(|x| x.1).collect()
}
/// the lines that follow each other and leave the gap before `at` free
fn blocks(l: &[Vec<char>], at: usize) -> Vec<Range<usize>> {
    let (mut o, mut from) = (vec![], 0);
    for i in 0..=l.len() {
        if i == l.len() || l[i].iter().skip(at - 2).take(2).any(|c| *c != ' ') {
            if i > from {
                o.push(from..i);
            }
            from = i + 1;
        }
    }
    o
}
/// is this text on both sides, and no table: its lines are long, a sentence goes on in the next line, and the paragraphs of one side
/// do not begin where those of the other do, as the rows of a table would. Some(true): it is, and hardly a line of one side stands level with one of the other
fn two(l: &[Vec<char>], at: usize) -> Option<bool> {
    let text = |c: &[char]| c.iter().filter(|c| c.is_alphabetic()).count();
    // (each side counts on its own: their lines may stand at different heights)
    let (left, right): (Vec<&[char]>, Vec<&[char]>) = (l.iter().map(|l| &l[..at.min(l.len())]).filter(|c| text(c) > 0).collect(), l.iter().map(|l| &l[at.min(l.len())..]).filter(|c| text(c) > 0).collect());
    let both = l.iter().filter(|l| l.len() > at && text(&l[..at]) > 0 && text(&l[at..]) > 0).count();
    let side = |s: Vec<&[char]>| {
        let mut n: Vec<usize> = s.iter().map(|c| text(c)).collect();
        n.sort_unstable();
        // (a column that is itself a pair of columns has a gap in each line, and long lines all the same)
        let words = s.iter().filter(|c| c.split(|c| *c == ' ').filter(|w| w.len() > 1).count() >= 3).count();
        let on = s.iter().filter(|c| c.iter().find(|c| **c != ' ').is_some_and(|c| c.is_alphabetic() && !c.is_uppercase())).count();
        n[n.len() / 2] >= WIDE && words * 3 >= n.len() * 2 && on * 3 >= n.len()
    };
    let rows: Vec<&Vec<char>> = l.split(|l| l.iter().all(|c| *c == ' ')).filter_map(|r| r.first()).collect();
    let level = rows.iter().filter(|l| l.len() > at && text(&l[..at]) > 0 && text(&l[at..]) > 0).count();
    if rows.len() > 2 && level * 5 >= rows.len() * 4 {
        return None;
    }
    let apart = both * 3 < left.len().min(right.len());
    (left.len() >= LINES && right.len() >= LINES && side(left) && side(right)).then_some(apart)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn beside(l: &[&str], r: &[&str], w: usize) -> String {
        (0..l.len().max(r.len())).map(|i| format!("{:w$}{}", l.get(i).unwrap_or(&""), r.get(i).unwrap_or(&"")).trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }
    const L: [&str; 6] = ["The tenant pays the rent before the third", "working day of each month. The rent is 500", "euro. Heating and water are not part of it and", "are paid with a sum of 80 euro on account,", "which is settled once a year. If the tenant", "pays late, a fee of 5 euro is due."];
    const R: [&str; 7] = ["Pets are allowed only when the owner agrees", "in writing. Small animals in cages need no", "agreement. The tenant keeps the garden in", "order and clears the snow in front of the", "house before 7 in the morning. The contract", "ends three months after notice is given by", "either side."];
    #[test]
    fn columns_are_read_one_after_the_other() {
        let two = beside(&L, &R, 50);
        assert_eq!(page(&two), format!("{}\n\n\n{}", L.join("\n"), R.join("\n")));
        // a heading over both, a line over the whole width between two blocks
        let head = "Rules of the house and of the garden, and all that both sides have agreed on in this contract";
        assert_eq!(page(&format!("{}\n{}\n{}\n{}", head, two, head, two)), format!("{0}\n{1}\n\n\n{2}\n{0}\n{1}\n\n\n{2}", head, L.join("\n"), R.join("\n")));
        // three of them
        assert_eq!(page(&beside(&two.lines().collect::<Vec<_>>(), &L, 100)), format!("{}\n\n\n{}\n\n{}", L.join("\n"), R.join("\n"), L.join("\n")));
    }
    #[test]
    fn columns_whose_lines_stand_at_different_heights() {
        // each line of the right side a little lower than the one beside it; a paragraph ends on the left after two lines
        let l: Vec<&str> = L[..2].iter().chain(&[""]).chain(&L[2..]).copied().collect();
        let two = l.iter().zip(R).map(|(l, r)| format!("{}\n{:50}{}", l, "", r)).collect::<Vec<_>>().join("\n");
        let t = page(&two);
        let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(words(&t), format!("{} {}", words(&L.join(" ")), words(&R.join(" "))));
        assert!(t.starts_with(&L[..2].join("\n")) && t.contains(&L[2..].join("\n")) && t.contains(&R.join("\n")), "{}", t);
    }
    #[test]
    fn tables_stay_as_they_are() {
        for t in [
            // short words beside long ones, and numbers
            beside(&["Kitchen", "Bath", "Hall", "Roof", "Cellar", "Garden"], &["new worktop and sink, with fitting     1,200", "tiles on the wall behind the shower    850", "paint, two coats in white              310", "gutter on the north side of the house  95", "a new door with a lock and two keys    240", "a fence of 12 m along the street       780"], 12),
            // names on the left, numbers on the right
            beside(&["Rent of the flat without heating", "Heating and warm water for the year", "Cleaning of the stairs and the yard", "Insurance of the building and glass", "Lift, with its yearly examination", "Taxes on the ground and the street"], &["6,000    6,000    0", "1,212    960      252", "300      300      0", "181      200      -19", "95       100      -5", "77       80       -3"], 45),
            // an address beside the numbers of a bill
            beside(&["Ann Example", "Long Street 5", "12345 Town", "", "Dear Ann,"], &["Invoice number: 4711", "Date: 1 March 2026", "Customer: 88", "Pay before: 15 March 2026", "Tax number: 12/345"], 60),
            // long words on both sides: a row each, and rows of several lines
            beside(&["The window in the kitchen does not close", "Water comes through the roof of the shed", "The bell at the front door is broken", "One of the keys for the cellar is lost", "The heating in the bath stays cold", "A step of the stairs to the attic is loose"], &["A new handle was ordered on 3 March", "The roofer comes in the second week of May", "Repaired by the owner on 5 March", "The tenant pays for a new one, 12 euro", "The valve was changed, it works again", "Will be looked at with the roof in May"], 50),
            beside(&["The window in the kitchen does not close", "when it rains, and the handle is loose", "", "Water comes through the roof of the shed", "and runs down the wall behind the bikes", "", "The bell at the front door is broken", "since the storm in January"], &["A new handle was ordered on 3 March and", "comes with the next delivery", "", "The roofer comes in the second week of", "May if the weather allows it", "", "Repaired by the owner on 5 March, and", "tried out together with the tenant"], 50),
            // only four lines
            beside(&L[..4], &R[..4], 50),
        ] {
            assert_eq!(page(&t), t);
        }
    }
    #[test]
    fn hebrew_and_arabic() {
        // "the rent is 500 euro": the marks go, the number keeps its distance; a joined letter is two
        assert_eq!(page("\u{202b}\u{5d4}\u{5d5}\u{5d0} \u{202a} 500\u{202c}\u{5d0}\u{5d9}\u{5e8}\u{5d5}\u{202c}"), "\u{5d4}\u{5d5}\u{5d0} 500 \u{5d0}\u{5d9}\u{5e8}\u{5d5}");
        assert_eq!(page("\u{202b}\u{627}\u{fef9}\u{64a}\u{62c}\u{202c} \u{fb03}ce"), "\u{627}\u{644}\u{625}\u{64a}\u{62c} ffice");
    }
    #[test]
    fn whatever_a_page_holds() {
        let t0 = std::time::Instant::now();
        let mut n = 7u32;
        let mut next = |k: u32| { n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345); (n >> 16) % k };
        for _ in 0..3_000 {
            let t: String = (0..next(400)).map(|_| match next(12) { 0 => '\n', 1..=5 => ' ', 6 => '\u{202a}', 7 => '\u{202c}', 8 => '\u{fdfa}', 9 => '5', _ => 'a' }).collect();
            // nothing is lost and nothing is added
            let sorted = |t: &str| { let mut l: Vec<char> = t.chars().filter(|c| c.is_ascii_alphanumeric()).collect(); l.sort_unstable(); l };
            assert_eq!(sorted(&page(&t)), sorted(&t), "{:?}", t);
        }
        page(&"a   ".repeat(49_000));
        page(&"a   b\n".repeat(33_000));
        page(&"\u{202a} \u{202c}".repeat(1_000_000));
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
}
