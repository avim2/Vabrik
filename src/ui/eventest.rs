// Gaps and corners come from the named values in theme.rs and from nowhere else: this test reads the pages' own source and
// names every bare number. Where one is right for a reason, the line says so in a comment that starts with "uneven:".
fn literal(t: &str) -> bool {
    // a number that stands for itself (one that scales something, "h * 0.17", is a calculation)
    let c: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let word = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_' || c[i - 1] == '.');
        if !c[i].is_ascii_digit() || word {
            i += 1;
            continue;
        }
        let a = i;
        while i < c.len() && (c[i].is_ascii_digit() || (c[i] == '.' && c.get(i + 1).is_some_and(|n| n.is_ascii_digit()))) {
            i += 1;
        }
        let n: f64 = c[a..i].iter().collect::<String>().parse().unwrap_or(1.0);
        let (l, r) = (c[..a].iter().rev().find(|x| !x.is_whitespace()).copied(), c[i..].iter().find(|x| !x.is_whitespace()).copied());
        let calc = |x: Option<char>| matches!(x, Some('*' | '/' | '<' | '>'));
        if n != 0.0 && !calc(l) && !calc(r) && l != Some('=') {
            return true;
        }
    }
    false
}
/// what stands between the bracket at `open` and the one that closes it
fn inside(s: &str, open: usize) -> &str {
    let mut deep = 0;
    for (i, ch) in s[open..].char_indices() {
        match ch {
            '(' | '{' | '[' => deep += 1,
            ')' | '}' | ']' => {
                deep -= 1;
                if deep == 0 {
                    return &s[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    &s[open + 1..]
}
/// the n-th argument
fn arg(s: &str, n: usize) -> &str {
    let (mut deep, mut from, mut at) = (0, 0, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '{' | '[' => deep += 1,
            ')' | '}' | ']' => deep -= 1,
            ',' if deep == 0 => {
                if at == n {
                    return &s[from..i];
                }
                (at, from) = (at + 1, i + 1);
            }
            _ => {}
        }
    }
    if at == n { &s[from..] } else { "" }
}
/// the lines with a bare gap or corner: (line, what)
fn bare(src: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut before = false;
    for (n, line) in src.lines().enumerate() {
        let above = std::mem::replace(&mut before, line.trim_start().starts_with("// uneven:"));
        let excused = above || line.contains("// uneven:");
        if excused || line.trim_start().starts_with("//") {
            continue;
        }
        let mut hit = |what: &str| out.push((n + 1, what.trim().chars().take(70).collect::<String>()));
        for f in ["add_space(", "Margin::same(", "Margin::symmetric(", "pad(", "pad4(", "inner_margin(", "outer_margin(", ".margin(", "corner_radius(", "CornerRadius::same(", "CornerRadius::from(", "Margin {", "CornerRadius {"] {
            for (i, _) in line.match_indices(f) {
                let open = i + f.len() - 1;
                let named = !line[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
                // (a margin made by a function is looked at under that function's own name)
                if named && !line[..i].ends_with("fn ") && literal(inside(line, open)) {
                    hit(&line[i..]);
                }
            }
        }
        for f in ["rect_filled(", "rect_stroke(", ".rect(", "RectShape::filled(", "RectShape::stroke("] {
            for (i, _) in line.match_indices(f) {
                if literal(arg(inside(line, i + f.len() - 1), 1)) {
                    hit(&line[i..]);
                }
            }
        }
        for f in ["item_spacing", "button_padding"] {
            if let Some((_, v)) = line.split_once(f).and_then(|(_, r)| r.split_once(" = ")) {
                if literal(v) {
                    hit(line);
                }
            }
        }
    }
    out.dedup_by_key(|x| x.0);
    out
}

#[test]
fn a_bare_gap_or_corner_is_found() {
    for (line, bad) in [
        ("ui.add_space(6.0);", true),
        ("ui.add_space(TIGHT);", false),
        ("ui.add_space(0.0);", false),
        ("ui.add_space(if first { GAP } else { 7.0 });", true),
        ("ui.add_space(h * 0.17);", false),
        ("ui.spacing_mut().item_spacing.y = 5.0;", true),
        ("ui.spacing_mut().item_spacing = egui::vec2(GAP, TIGHT);", false),
        ("Frame::new().corner_radius(10).show(ui, add)", true),
        ("Frame::new().corner_radius(BOX).inner_margin(pad(WIDE, 9.0))", true),
        ("p.rect_filled(Rect::from_min_size(a, vec2(3.0, 9.0)), 3.0, col);", true),
        ("p.rect_filled(Rect::from_min_size(a, vec2(3.0, 9.0)), SMALL, col);", false),
        ("ui.painter().rect(sheet, 16.0, BG(), Stroke::NONE, StrokeKind::Inside);", true),
        ("Margin { left: 3, ..Default::default() }", true),
        ("ui.add_space(6.0); // uneven: the picture is six points short", false),
        ("// uneven: the picture is six points short\nui.add_space(6.0);", false),
        ("// uneven: the picture is six points short\nui.add_space(6.0);\nui.add_space(6.0);", true),
    ] {
        assert_eq!(!bare(line).is_empty(), bad, "{}", line);
    }
}

#[test]
fn every_page_uses_the_named_gaps_and_corners() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let mut found = vec![];
    for f in std::fs::read_dir(&dir).unwrap().flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        // (theme.rs holds the values; the tests draw nothing the owner sees)
        if !name.ends_with(".rs") || name == "theme.rs" || name.ends_with("test.rs") {
            continue;
        }
        found.extend(bare(&std::fs::read_to_string(f.path()).unwrap()).into_iter().map(|(n, l)| format!("src/ui/{}:{}  {}", name, n, l)));
    }
    assert!(found.is_empty(), "use the names in theme.rs (HAIR TIGHT GAP PAD WIDE APART, SMALL BOX ROUND SHEET), or say why not in a comment that starts with \"uneven:\"\n{}", found.join("\n"));
}
