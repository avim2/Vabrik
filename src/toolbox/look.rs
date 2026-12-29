// look_closer: a part of a picture made larger, and two pictures side by side with the places where they differ. A model gets a
// picture in the size it takes, so small print in a screenshot, a plan or a scan is lost on the way; here it asks for the part.
// The same for a page of a PDF and a moment of a video. A model that sees no pictures gets the words and the measurements.
use super::{Answer, Found, Here, Part, Tool, apart, docs, ending, given};
use crate::media::{self, Area, Pix, WHOLE};
use crate::util::*;
use serde_json::Value;
use std::path::Path;

pub static TOOL: Tool = Tool {
    name: "look_closer",
    label: "Look closer",
    about: "See a part of a picture enlarged, to read small print or check a detail; also a page of a PDF or a moment of a video. Without area you get the whole and its size. With file2 you get the same area of both side by side and the places where they differ. If you cannot see pictures you get the words in it, its colours and the places.",
    parts: &[
        Part { name: "file", kind: "string", about: "Name of an attached file, or its path in your folder", must: true, only: &[] },
        Part { name: "area", kind: "string", about: "left,top,width,height in percent: 50,0,50,50 is the upper right quarter", must: false, only: &[] },
        Part { name: "part", kind: "string", about: "The page of a PDF (3) or the time in a video (1:05)", must: false, only: &[] },
        Part { name: "file2", kind: "string", about: "A second file to compare with", must: false, only: &[] },
    ],
    writes: "",
    fits: |h| h.seen.iter().any(|f| { let e = ending(&f.path); docs::PICTURES.contains(&e.as_str()) || h.sees() && (e == "pdf" || FILMS.contains(&e.as_str())) }),
    run: look,
};
pub const FILMS: [&str; 10] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "3gp"];

/// how many places of difference are told
const PLACES: usize = 12;

/// something one can look at a part of
enum View {
    Picture,
    Page(usize),
    Film(Pix),
}
struct Seen {
    name: String,
    /// "picture, 800 x 600 points"
    what: String,
    pix: Pix,
    /// how large the whole of it is, in points or mm
    size: (f64, f64),
}

fn open(h: &Here, f: &Found, part: &str, area: Area, edge: u32) -> Result<Seen, String> {
    let mut head = vec![0u8; 8192];
    let n = super::opened::the(&f.path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).map_err(|e| format!("{}: {}", f.name, e))?;
    head.truncate(n);
    let no = |e: String| format!("{} could not be opened: {}.", f.name, e);
    let (view, mut what) = match crate::attach::kind_of(&f.path, &head) {
        "picture" => (View::Picture, "picture".to_string()),
        "pdf" => {
            let all = apart::pages(&f.path, h.stop).map_err(no)?;
            let n = if part.is_empty() { 1 } else { part.split(|c: char| !c.is_ascii_digit()).find(|n| !n.is_empty()).and_then(|n| n.parse().ok()).unwrap_or(0) };
            if n == 0 || n > all {
                return Err(format!("There is no page \"{}\" in {}: it has {} page{}.", part.chars().take(40).collect::<String>(), f.name, group(all as u64), if all == 1 { "" } else { "s" }));
            }
            (View::Page(n - 1), format!("page {} of {}", group(n as u64), group(all as u64)))
        }
        "media" => {
            let Some((video, _, secs)) = apart::plays(&f.path, h.stop) else { return Err(format!("This PC cannot play {}.", f.name)) };
            if !video {
                return Err(format!("{} is a sound: there is nothing to see in it.", f.name));
            }
            let at = if part.is_empty() { 0.0 } else { seconds(part).ok_or_else(|| format!("\"{}\" is no time. Give it like 1:05 (one minute and five seconds).", part.chars().take(40).collect::<String>()))? };
            if secs > 0.0 && at > secs {
                return Err(format!("{} is only {} long.", f.name, crate::attach::clock(secs)));
            }
            let (t, pix) = apart::moment(&f.path, at, 4096, h.stop).map_err(no)?;
            (View::Film(pix), format!("video, {} long, the picture at {}", crate::attach::clock(secs), time(t)))
        }
        "text" => return Err(format!("{} is text: read it as text.", f.name)),
        "office" => return Err(format!("{} cannot be looked at as a picture. open_document gives the words in it.", f.name)),
        _ => return Err(format!("{} is no picture, PDF or video.", f.name)),
    };
    let (pix, w, h, unit) = match &view {
        View::Picture => apart::picture(&f.path, area, edge, h.stop).map(|(x, w, h, n)| {
            if n > 1 { what.push_str(&format!(", the first of {} in this file", group(n as u64))) }
            (x, w, h, "points")
        }),
        View::Page(n) => apart::page(&f.path, *n, area, edge, h.stop).map(|(x, w, h)| (x, w / 72.0 * 25.4, h / 72.0 * 25.4, "mm")),
        View::Film(p) => Ok((cut(p, area, edge), p.w as f64, p.h as f64, "points")),
    }.map_err(no)?;
    what.push_str(&format!(", {} x {} {}", group(w.round() as u64), group(h.round() as u64), unit));
    if area != WHOLE {
        what.push_str(&format!(". Shown: {} ({} x {} {})", place(area), group((w * area[2]).round() as u64), group((h * area[3]).round() as u64), unit));
        let by = pix.w as f64 / (w * area[2]);
        if unit == "points" && by > 1.05 {
            what.push_str(&format!(", {:.1} times as large", by));
        }
    }
    Ok(Seen { name: f.name.clone(), what, pix, size: (w, h) })
}
/// "1:05", "1:02:03", "65", "65.5 s", "2 min"
fn seconds(t: &str) -> Option<f64> {
    let all = t.trim();
    let t = all.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    let unit = match all[t.len()..].trim() { u if u.starts_with('m') && !t.contains(':') => 60.0, u if u.starts_with('h') && !t.contains(':') => 3600.0, _ => 1.0 };
    let mut s = 0.0;
    for p in t.split(':') {
        s = s * 60.0 + p.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)?;
    }
    Some(s * unit)
}
fn time(s: f64) -> String {
    format!("{}{}", crate::attach::clock(s.floor()), if s.fract() >= 0.05 { format!(".{}", ((s.fract() * 10.0) as u32).min(9)) } else { String::new() })
}
/// "10% to 30% from the left, 20% to 40% from the top"
fn place(a: Area) -> String {
    let p = |v: f64| format!("{}%", (v * 1000.0).round() / 10.0);
    format!("{} to {} from the left, {} to {} from the top", p(a[0]), p(a[0] + a[2]), p(a[1]), p(a[1] + a[3]))
}
/// an area as a model writes it: four numbers in percent
fn area(t: &str) -> Result<Area, String> {
    let how = "Give area as left,top,width,height in percent of the picture, for example 50,0,50,50 for the upper right quarter.";
    if t.is_empty() {
        return Ok(WHOLE);
    }
    let n: Vec<f64> = t.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    let [mut l, mut u, mut w, mut h] = n[..] else { return Err(how.into()) };
    // (0.5,0,0.5,0.5: a hundredth of a picture is never meant)
    if n.iter().all(|v| *v <= 1.0) {
        [l, u, w, h] = [l, u, w, h].map(|v| v * 100.0);
    }
    if [l, u, w, h].iter().any(|v| !(0.0..=100.0).contains(v)) || l > 99.5 || u > 99.5 || w <= 0.0 || h <= 0.0 {
        return Err(format!("\"{}\" is not a part of the picture. {}", t.chars().take(60).collect::<String>(), how));
    }
    Ok([l / 100.0, u / 100.0, w.max(0.5).min(100.0 - l) / 100.0, h.max(0.5).min(100.0 - u) / 100.0])
}

/// a part of a picture that is already open, its longer side `edge` points long (at most eight times as large)
fn cut(p: &Pix, a: Area, edge: u32) -> Pix {
    let (x0, y0) = ((a[0] * p.w as f64) as u32, (a[1] * p.h as f64) as u32);
    let (x0, y0) = (x0.min(p.w - 1), y0.min(p.h - 1));
    let (w, h) = (((a[2] * p.w as f64).round() as u32).clamp(1, p.w - x0), ((a[3] * p.h as f64).round() as u32).clamp(1, p.h - y0));
    let by = (edge as f64 / w.max(h) as f64).min(8.0);
    let (nw, nh) = (((w as f64 * by).round() as u32).max(1), ((h as f64 * by).round() as u32).max(1));
    let mut rgba = Vec::with_capacity(nw as usize * nh as usize * 4);
    let at = |x: u32, y: u32, k: usize| p.rgba[((y0 + y.min(h - 1)) as usize * p.w as usize + (x0 + x.min(w - 1)) as usize) * 4 + k] as f64;
    for y in 0..nh {
        for x in 0..nw {
            for k in 0..4 {
                rgba.push(if by > 1.0 {
                    // between the four points around it
                    let (fx, fy) = (((x as f64 + 0.5) / by - 0.5).max(0.0), ((y as f64 + 0.5) / by - 0.5).max(0.0));
                    let (ix, iy, dx, dy) = (fx as u32, fy as u32, fx.fract(), fy.fract());
                    ((at(ix, iy, k) * (1.0 - dx) + at(ix + 1, iy, k) * dx) * (1.0 - dy) + (at(ix, iy + 1, k) * (1.0 - dx) + at(ix + 1, iy + 1, k) * dx) * dy).round() as u8
                } else {
                    // the mean of the points that fall together
                    let r = |i: u32, n: u32, all: u32| { let a = (i as u64 * all as u64 / n as u64) as u32; (a, (((i + 1) as u64 * all as u64 / n as u64) as u32).max(a + 1)) };
                    let ((ax, bx), (ay, by)) = (r(x, nw, w), r(y, nh, h));
                    let s: f64 = (ay..by).flat_map(|j| (ax..bx).map(move |i| (i, j))).map(|(i, j)| at(i, j, k)).sum();
                    (s / ((bx - ax) * (by - ay)) as f64).round() as u8
                });
            }
        }
    }
    Pix { w: nw, h: nh, rgba }
}
/// the same picture in exactly this size
fn stretched(p: &Pix, w: u32, h: u32) -> Pix {
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        let (y0, y1) = (y * p.h / h, ((y + 1) * p.h).div_ceil(h).min(p.h).max(y * p.h / h + 1));
        for x in 0..w {
            let (x0, x1) = (x * p.w / w, ((x + 1) * p.w).div_ceil(w).min(p.w).max(x * p.w / w + 1));
            let mut c = [0u32; 4];
            for j in y0..y1 {
                for i in x0..x1 {
                    let q = (j as usize * p.w as usize + i as usize) * 4;
                    (0..4).for_each(|k| c[k] += p.rgba[q + k] as u32);
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            rgba.extend(c.map(|v| (v / n) as u8));
        }
    }
    Pix { w, h, rgba }
}

/// where two pictures of the same size differ: boxes from 0 to 1 of them, the largest first, and how much of the picture differs
fn differences(a: &Pix, b: &Pix) -> (Vec<Area>, f64) {
    const CELL: u32 = 8;
    let (cw, ch) = (a.w.div_ceil(CELL) as usize, a.h.div_ceil(CELL) as usize);
    // (how many points, the sum of their differences, how many differ clearly, and the box around those)
    let mut cells = vec![([0u32; 3], [u32::MAX, u32::MAX, 0, 0]); cw * ch];
    for (i, (p, q)) in a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).enumerate() {
        let (x, y) = (i as u32 % a.w, i as u32 / a.w);
        // (what is see-through has no colour of its own)
        let d = (0..3).map(|k| (p[k] as i32 * p[3] as i32 - q[k] as i32 * q[3] as i32).unsigned_abs() / 255).max().unwrap_or(0).max((p[3] as i32 - q[3] as i32).unsigned_abs());
        let c = &mut cells[(y / CELL) as usize * cw + (x / CELL) as usize];
        c.0[0] += 1;
        c.0[1] += d;
        c.0[2] += (d > 48) as u32;
        if d > 24 {
            c.1 = [c.1[0].min(x), c.1[1].min(y), c.1[2].max(x + 1), c.1[3].max(y + 1)];
        }
    }
    // (a photo saved twice differs a little everywhere: that is no difference)
    let on: Vec<bool> = cells.iter().map(|(c, _)| c[1] / c[0].max(1) > 12 || c[2] * 20 > c[0]).collect();
    let mut done = vec![false; on.len()];
    let mut out: Vec<(usize, Area)> = vec![];
    for s in 0..on.len() {
        if !on[s] || done[s] {
            continue;
        }
        // (cells that touch, or have one other between them, are one place: the letters of a word)
        let (mut l, mut n) = (vec![s], 0);
        done[s] = true;
        let mut b = [u32::MAX, u32::MAX, 0, 0];
        while let Some(i) = l.pop() {
            let (x, y) = (i % cw, i / cw);
            n += 1;
            let c = match cells[i].1 { c if c[2] > 0 => c, _ => [x as u32 * CELL, y as u32 * CELL, ((x + 1) as u32 * CELL).min(a.w), ((y + 1) as u32 * CELL).min(a.h)] };
            b = [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[2]), b[3].max(c[3])];
            for j in y.saturating_sub(2)..(y + 3).min(ch) {
                for k in x.saturating_sub(2)..(x + 3).min(cw) {
                    if on[j * cw + k] && !done[j * cw + k] {
                        done[j * cw + k] = true;
                        l.push(j * cw + k);
                    }
                }
            }
        }
        let (w, h) = (a.w as f64, a.h as f64);
        out.push((n, [b[0] as f64 / w, b[1] as f64 / h, (b[2] - b[0]) as f64 / w, (b[3] - b[1]) as f64 / h]));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    (out.into_iter().map(|x| x.1).collect(), on.iter().filter(|x| **x).count() as f64 / on.len().max(1) as f64)
}
/// two pictures in one, beside each other or, when they are wide, above each other; the places in red on both
fn together(a: &Pix, b: &Pix, boxes: &[Area], edge: u32) -> Pix {
    const GAP: u32 = 12;
    let wide = a.w > a.h;
    let half = (edge - GAP) / 2;
    let by = (half as f64 / if wide { a.h } else { a.w } as f64).min(edge as f64 / a.w.max(a.h) as f64).min(1.0);
    let (w, h) = (((a.w as f64 * by) as u32).max(1), ((a.h as f64 * by) as u32).max(1));
    let (fw, fh) = if wide { (w, 2 * h + GAP) } else { (2 * w + GAP, h) };
    let mut out = Pix { w: fw, h: fh, rgba: [128, 128, 128, 255].repeat(fw as usize * fh as usize) };
    for (n, p) in [a, b].into_iter().enumerate() {
        let (ox, oy) = if wide { (0, n as u32 * (h + GAP)) } else { (n as u32 * (w + GAP), 0) };
        let p = stretched(p, w, h);
        for y in 0..h {
            let (from, to) = ((y as usize * w as usize) * 4, ((oy + y) as usize * fw as usize + ox as usize) * 4);
            out.rgba[to..to + w as usize * 4].copy_from_slice(&p.rgba[from..from + w as usize * 4]);
        }
        for b in boxes {
            // (around the place, not over it)
            let (x0, y0) = (((b[0] * w as f64) as u32).saturating_sub(3), ((b[1] * h as f64) as u32).saturating_sub(3));
            let (x1, y1) = ((((b[0] + b[2]) * w as f64) as u32 + 3).min(w - 1), (((b[1] + b[3]) * h as f64) as u32 + 3).min(h - 1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if x < x0 + 2 || x + 2 > x1 || y < y0 + 2 || y + 2 > y1 {
                        let i = ((oy + y) as usize * fw as usize + (ox + x) as usize) * 4;
                        out.rgba[i..i + 4].copy_from_slice(&[230, 20, 20, 255]);
                    }
                }
            }
        }
    }
    out
}

/// the main colours of a picture, in plain words with their share
fn colours(p: &Pix) -> String {
    let mut n = std::collections::HashMap::new();
    let step = (p.rgba.len() / 4 / 200_000).max(1);
    let mut all = 0;
    for c in p.rgba.chunks_exact(4).step_by(step) {
        all += 1;
        let k = if c[3] < 32 { [255, 255, 255, 0] } else { [c[0] & 0xe0, c[1] & 0xe0, c[2] & 0xe0, 255] };
        let e = n.entry(k).or_insert(([0u64; 3], 0u64));
        (0..3).for_each(|i| e.0[i] += c[i] as u64);
        e.1 += 1;
    }
    let mut l: Vec<_> = n.into_iter().collect();
    l.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(a.0.cmp(&b.0)));
    let l: Vec<String> = l.iter().take(5).filter(|x| x.1.1 * 50 >= all).map(|(k, (s, m))| {
        let share = (100 * m + all / 2) / all;
        if k[3] == 0 { format!("see-through {}%", share) } else { let c = [s[0] / m, s[1] / m, s[2] / m].map(|v| v as u8); format!("{} (#{:02x}{:02x}{:02x}) {}%", colour(c), c[0], c[1], c[2], share) }
    }).collect();
    l.join(", ")
}
fn colour(c: [u8; 3]) -> &'static str {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    if hi - lo < 0.1 {
        return match hi { 0.92.. => "white", 0.7.. => "light grey", 0.35.. => "grey", 0.15.. => "dark grey", _ => "black" };
    }
    if hi < 0.15 {
        return "black";
    }
    let hue = 60.0 * if hi == r { ((g - b) / (hi - lo)).rem_euclid(6.0) } else if hi == g { (b - r) / (hi - lo) + 2.0 } else { (r - g) / (hi - lo) + 4.0 };
    match hue {
        20.0..45.0 if hi < 0.65 => "brown",
        20.0..45.0 => "orange",
        45.0..70.0 => "yellow",
        70.0..165.0 => "green",
        165.0..200.0 => "turquoise",
        200.0..255.0 => "blue",
        255.0..290.0 => "purple",
        290.0..340.0 => "pink",
        _ if lo > 0.55 => "pink",
        _ => "red",
    }
}

fn look(ask: &Value, h: &Here) -> Result<Answer, String> {
    let a = area(&given(ask, "area"))?;
    let part = given(ask, "part");
    let f = (h.file)(&given(ask, "file"))?;
    // (as large as Windows' text recognition takes, for a model that does not see)
    let edge = if h.sees() { h.edge.clamp(256, 2576) } else { 2400 };
    let one = open(h, &f, &part, a, edge)?;
    let second = given(ask, "file2");
    if second.is_empty() {
        let mut t = format!("{}: {}.", one.name, one.what);
        if h.sees() {
            return Ok(Answer { text: t, pictures: vec![media::for_model(&one.pix)?] });
        }
        t.push_str(&format!("\nYou cannot see pictures, so here is what programs found in it. Colours: {}.\n{}", colours(&one.pix), words(&one.pix)));
        return Ok(t.into());
    }
    let g = (h.file)(&second)?;
    if (h.stop)() {
        return Err("It was stopped.".into());
    }
    let two = open(h, &g, &part, a, edge)?;
    let (x, y) = (&one.pix, &two.pix);
    let mut t = format!("First: {}: {}.\nSecond: {}: {}.\n", one.name, one.what, two.name, two.what);
    let (rx, ry) = (x.w as f64 / x.h as f64, y.w as f64 / y.h as f64);
    if (rx / ry - 1.0).abs() > 0.02 {
        t.push_str("They have different shapes; the second was stretched to the first for comparing, so places can be off.\n");
    } else if (one.size.0 / two.size.0 - 1.0).abs() > 0.002 {
        t.push_str("They have different sizes, so fine lines and edges can count as a difference where nothing was changed.\n");
    }
    let (w, hh) = media::fit(x.w.min(y.w).max(64), ((x.w.min(y.w).max(64)) as f64 / rx).round().max(1.0) as u32, 1600);
    let (p, q) = (stretched(x, w, hh), stretched(y, w, hh));
    let (boxes, share) = differences(&p, &q);
    let few = &boxes[..boxes.len().min(PLACES)];
    if boxes.is_empty() {
        t.push_str("No difference that one could see.");
    } else {
        let pc = match share * 100.0 { s if s < 1.0 => "less than 1%".to_string(), s => format!("{:.0}%", s) };
        t.push_str(&format!("They differ in {} place{}, together {} of {}{}:\n", group(boxes.len() as u64), if boxes.len() == 1 { "" } else { "s" }, pc, if a == WHOLE { "the picture" } else { "this area" }, if boxes.len() > PLACES { format!(" (the {} largest)", PLACES) } else { String::new() }));
        for b in few {
            // in percent of the whole picture, so that it can be given as area
            let r = [a[0] + b[0] * a[2], a[1] + b[1] * a[3], b[2] * a[2], b[3] * a[3]].map(|v| (v * 1000.0).round() / 10.0);
            t.push_str(&format!("- area {},{},{},{}", r[0], r[1], r[2], r[3]));
            if !h.sees() {
                let at = |p: &Pix| { let s = cut(p, *b, 1200); media::words(&s).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect::<String>() };
                let (m, n) = (at(&p), at(&q));
                if !m.is_empty() || !n.is_empty() {
                    t.push_str(&format!(": first \"{}\", second \"{}\"", m, n));
                }
            }
            t.push('\n');
        }
    }
    if h.sees() {
        t.push_str(&format!("The picture shows the first {} the second{}.", if p.w > p.h { "above" } else { "to the left of" }, if boxes.is_empty() { "" } else { ", these places framed in red on both" }));
        return Ok(Answer { text: t, pictures: vec![media::for_model(&together(&p, &q, few, edge))?] });
    }
    Ok(t.into())
}
fn words(p: &Pix) -> String {
    match media::words(p) {
        Ok(t) if t.trim().is_empty() => "No words were found in it.".into(),
        Ok(t) => format!("Words in it:\n{}", t),
        Err(e) => format!("{}.", e),
    }
}

/// the words in the pictures of an answer, for the check before they go to a company
pub fn words_in(b: &[u8], cfg: &Config) -> Result<String, String> {
    let f = cfg.state_dir.join(format!("look-{}.tmp", rand_hex(6)));
    std::fs::write(&f, b).map_err(|e| e.to_string())?;
    // (drawn here: a picture of ours, not a file of somebody)
    let r = media::picture(Path::new(&f), 2576).and_then(|p| media::words(&p.0));
    let _ = std::fs::remove_file(&f);
    r
}

#[cfg(test)]
mod tests {
    use super::super::docs::sample::{Page, cfg, pdf, words_in as drawn};
    use super::*;
    use serde_json::json;

    fn plain(w: u32, h: u32, c: [u8; 4]) -> Pix {
        Pix { w, h, rgba: c.repeat((w * h) as usize) }
    }
    fn fill(p: &mut Pix, x: u32, y: u32, w: u32, h: u32, c: [u8; 4]) {
        for j in y..y + h {
            for i in x..x + w {
                let k = ((j * p.w + i) * 4) as usize;
                p.rgba[k..k + 4].copy_from_slice(&c);
            }
        }
    }
    fn at(p: &Pix, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.w + x) * 4) as usize;
        [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
    }
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];
    fn ask(c: &Config, ws: &Path, edge: u32, q: Value) -> Result<Answer, String> {
        super::super::in_folder(c, ws, |h| super::super::as_model(h, edge, false, h.room, |h| (TOOL.run)(&q, h)))
    }
    fn back(a: &Answer, d: &Path) -> Pix {
        let f = d.join("back.png");
        std::fs::write(&f, &a.pictures[0].1).unwrap();
        media::picture(&f, 4000).unwrap().0
    }

    #[test]
    fn an_area_as_a_model_writes_it() {
        assert_eq!(area("50,0,50,50").unwrap(), [0.5, 0.0, 0.5, 0.5]);
        assert_eq!(area("50%, 0%, 50%, 50%").unwrap(), area("0.5 0 0.5 0.5").unwrap());
        assert_eq!(area("left 90, top 90, width 30, height 30").unwrap().map(|v| (v * 100.0).round()), [90.0, 90.0, 10.0, 10.0]);
        assert_eq!(area("").unwrap(), WHOLE);
        for t in ["50,0,50", "800,600,400,300", "10,10,0,10", "-5,0,10,10", "top left", "100,0,10,10"] {
            assert!(area(t).is_err(), "{}", t);
        }
        assert_eq!([seconds("1:05"), seconds("65.5 s"), seconds("1:00:01"), seconds("soon"), seconds("-1"), seconds("2 min"), seconds("1:05 min")], [Some(65.0), Some(65.5), Some(3601.0), None, None, Some(120.0), Some(65.0)]);
    }
    fn near(t: &str, want: [f64; 4]) -> bool {
        let l: Vec<f64> = t.split_once("- area ").map(|x| x.1.split(['\n', ':']).next().unwrap().split(',').map(|v| v.parse().unwrap()).collect()).unwrap_or_default();
        l.len() == 4 && l.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.6)
    }
    #[test]
    fn a_part_enlarged_and_two_compared() {
        let d = crate::toolbox::test_dir("look");
        let ws = d.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(d.join("state")).unwrap();
        let c = cfg(&d);
        let mut p = plain(800, 400, WHITE);
        fill(&mut p, 600, 100, 80, 40, RED);
        media::save_png(&p, &ws.join("a.png")).unwrap();
        // the part is in its place, and larger
        let a = ask(&c, &ws, 1000, json!({"file": "a.png", "area": "75,25,10,10"})).unwrap();
        let q = back(&a, &d);
        assert!(a.text.contains("picture, 800 x 400 points. Shown: 75% to 85% from the left, 25% to 35% from the top (80 x 40 points), 8.0 times as large") && (q.w, q.h) == (640, 320) && at(&q, 5, 5) == [255, 0, 0] && at(&q, 635, 315) == [255, 0, 0], "{} {}x{}", a.text, q.w, q.h);
        let a = ask(&c, &ws, 400, json!({"file": "a.png"})).unwrap();
        assert!((back(&a, &d).w, a.text.as_str()) == (400, "a.png: picture, 800 x 400 points."), "{}", a.text);
        // two that differ in one place: the box fits, and both stand in the answer with it in red
        fill(&mut p, 80, 320, 40, 40, [0, 0, 255, 255]);
        media::save_png(&p, &ws.join("b.png")).unwrap();
        let a = ask(&c, &ws, 1000, json!({"file": "a.png", "file2": "b.png"})).unwrap();
        assert!(a.text.contains("They differ in 1 place, together less than 1%") || a.text.contains("together 1%"), "{}", a.text);
        assert!(near(&a.text, [10.0, 80.0, 5.0, 10.0]) && a.text.contains("first above the second"), "{}", a.text);
        let q = back(&a, &d);
        assert!(q.w <= 1000 && q.h <= 1000 && q.rgba.chunks_exact(4).filter(|c| c[0] == 230 && c[1] == 20).count() > 200);
        // the same area of both, told in percent of the whole
        let a = ask(&c, &ws, 0, json!({"file": "a.png", "file2": "b.png", "area": "0,50,50,50"})).unwrap();
        assert!(a.pictures.is_empty() && near(&a.text, [10.0, 80.0, 5.0, 10.0]), "{}", a.text);
        assert!(ask(&c, &ws, 0, json!({"file": "a.png", "file2": "a.png"})).unwrap().text.ends_with("No difference that one could see."));
        // the same picture in another size is said to be one
        assert!(!a.text.contains("different sizes"));
        media::save_png(&stretched(&p, 700, 350), &ws.join("c.png")).unwrap();
        let a = ask(&c, &ws, 0, json!({"file": "b.png", "file2": "c.png"})).unwrap();
        assert!(a.text.contains("They have different sizes, so fine lines"), "{}", a.text);
        // a photo saved again as a JPEG is the same picture
        let mut soft = plain(400, 300, WHITE);
        soft.rgba.chunks_exact_mut(4).enumerate().for_each(|(i, c)| c[..3].copy_from_slice(&[(i % 400 / 2) as u8, (i / 400 / 2) as u8, 90]));
        media::save_png(&soft, &ws.join("s.png")).unwrap();
        media::save_jpeg(&soft, &ws.join("s.jpg")).unwrap();
        assert!(ask(&c, &ws, 0, json!({"file": "s.png", "file2": "s.jpg"})).unwrap().text.contains("No difference"));
        // no picture
        std::fs::write(ws.join("t.txt"), "x").unwrap();
        assert!(ask(&c, &ws, 0, json!({"file": "t.txt"})).err().unwrap().contains("read it as text"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn small_print_pages_and_moments() {
        if !crate::os::reads_all() {
            return;
        }
        let d = crate::toolbox::test_dir("look2");
        let ws = d.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(d.join("state")).unwrap();
        let c = cfg(&d);
        let j = drawn(&ws.join("w.png"), "Invoice 4711 total", 1600, 700);
        // without eyes: the words and the colours
        let a = ask(&c, &ws, 0, json!({"file": "w.png", "area": "0,20,100,50"})).unwrap();
        assert!(a.pictures.is_empty() && a.text.contains("You cannot see pictures") && a.text.contains("4711") && a.text.contains("white (#"), "{}", a.text);
        // the words in a picture that goes out, for the check
        let a = ask(&c, &ws, 1200, json!({"file": "w.png"})).unwrap();
        assert!(words_in(&a.pictures[0].1, &c).unwrap().contains("4711") && std::fs::read_dir(d.join("state")).unwrap().count() == 0);
        // a page of a PDF
        std::fs::write(ws.join("p.pdf"), pdf(&[Page::Text(&["one"]), Page::Picture(&j, 1600, 700)])).unwrap();
        let a = ask(&c, &ws, 1600, json!({"file": "p.pdf", "part": "page 2", "area": "0,30,100,50"})).unwrap();
        assert!(a.text.contains("page 2 of 2, 216 x 279 mm. Shown:") && words_in(&a.pictures[0].1, &c).unwrap().contains("4711"), "{}", a.text);
        assert!(ask(&c, &ws, 0, json!({"file": "p.pdf", "part": "7"})).err().unwrap().contains("it has 2 pages"));
        // a moment of a video: red, green, blue, white, a second each
        media::test_video(&ws.join("v.mp4"), 8, &[], 48_000).unwrap();
        for (t, k) in [("0:01.5", 1), ("6.5", 2), ("0", 0)] {
            let a = ask(&c, &ws, 320, json!({"file": "v.mp4", "part": t})).unwrap();
            let m = at(&back(&a, &d), 100, 100);
            assert!((0..3).all(|i| (m[i] > 120) == (i == k)), "{} {:?} {}", t, m, a.text);
        }
        assert!(ask(&c, &ws, 0, json!({"file": "v.mp4", "part": "9:00"})).err().unwrap().contains("only 0:08 long"));
        let _ = std::fs::remove_dir_all(d);
    }
}
