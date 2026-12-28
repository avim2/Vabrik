// The same screen without a terminal, for the tests and their pictures: what a person would do comes as lines on the input, what they
// would see goes to the output. Only beside a Vabrik of a test (QD_SCREEN with QD_STATE, main.rs).
use super::sys::{Event, Key, Mods};
use super::*;
use std::io::BufRead;

fn key_of(t: &str) -> Option<(Key, Mods)> {
    let mut m = Mods::default();
    let mut w = t;
    while let Some((a, b)) = w.split_once('+').filter(|x| !x.1.is_empty()) {
        match a {
            "ctrl" => m.ctrl = true,
            "shift" => m.shift = true,
            "alt" => m.alt = true,
            _ => return None,
        }
        w = b;
    }
    let k = match w {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "esc" => Key::Esc,
        "back" => Key::Back,
        "del" => Key::Del,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Char(' '),
        _ => match w.strip_prefix('f').and_then(|n| n.parse().ok()) {
            Some(n) => Key::F(n),
            None => Key::Char(w.chars().next()?),
        },
    };
    Some((k, m))
}

/// "until <words>": waits for them on the screen, "gone <words>": until they are off it (both 15 s). "show": the screen as text.
/// "shot <file>": with its colours. Ends with the input
pub fn play(p: crate::Place, begin: Begin, size: (usize, usize)) -> i32 {
    let (tx, rx) = channel();
    let mut a = App::new(begin);
    a.desk = Some(Desk::start(p, tx));
    let mut size = size;
    let mut bad = 0;
    let mut go = |a: &mut App, size: (usize, usize), ms: u64, seen: &dyn Fn(&str) -> bool| -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            while let Ok(m) = rx.try_recv() {
                a.hear(m);
            }
            a.tick();
            let g = a.draw(size);
            let ok = seen(&g.all());
            a.last = Some(g);
            if ok || a.done || Instant::now() >= end {
                return ok;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
    };
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        let (op, of) = l.split_once(' ').unwrap_or((l.as_str(), ""));
        let n: Vec<usize> = of.split(' ').filter_map(|x| x.parse().ok()).collect();
        match op {
            "type" => of.chars().for_each(|c| a.hear(Msg::In(Event::Key(Key::Char(c), Mods::default())))),
            "paste" => a.hear(Msg::In(Event::Paste(of.replace("\\n", "\n")))),
            "key" => match key_of(of) {
                Some((k, m)) => a.hear(Msg::In(Event::Key(k, m))),
                None => println!("? {}", l),
            },
            "click" if n.len() == 2 => {
                a.hear(Msg::In(Event::Press(n[0], n[1])));
                a.hear(Msg::In(Event::Release(n[0], n[1])));
            }
            // on the first place where these words stand
            "press" => {
                let at = a.last.as_ref().and_then(|g| (0..size.1).find_map(|y| g.find(y, of).map(|x| (x, y))));
                match at {
                    Some((x, y)) => {
                        a.hear(Msg::In(Event::Press(x, y)));
                        a.hear(Msg::In(Event::Release(x, y)));
                    }
                    None => println!("? not on the screen: {}", of),
                }
            }
            "wheel" => a.hear(Msg::In(Event::Wheel(of.parse().unwrap_or(0), size.0 / 2, size.1 / 2))),
            "size" if n.len() == 2 => {
                size = (n[0], n[1]);
                a.hear(Msg::In(Event::Size));
            }
            "wait" => drop(go(&mut a, size, of.parse().unwrap_or(0), &|_| false)),
            "until" | "gone" => {
                let ok = go(&mut a, size, 15000, &|t| t.contains(of) == (op == "until"));
                println!("{} {}", if ok { "ok" } else { "MISSING" }, l);
                if !ok {
                    bad += 1;
                    println!("{}", a.last.as_ref().map(Grid::all).unwrap_or_default());
                }
            }
            "show" => {
                go(&mut a, size, 30, &|_| false);
                println!("{}", a.last.as_ref().map(Grid::all).unwrap_or_default());
            }
            "shot" => {
                go(&mut a, size, 30, &|_| false);
                if let Some(g) = &a.last {
                    let _ = std::fs::write(of, g.dump(a.look.bg, a.look.text).to_string());
                }
            }
            "copied" => println!("{}", a.copy.take().unwrap_or_default()),
            _ => println!("? {}", l),
        }
        if matches!(op, "type" | "key" | "paste" | "click" | "press" | "wheel" | "size") {
            go(&mut a, size, 30, &|_| false);
        }
        if a.done {
            println!("left: {}", a.farewell());
            break;
        }
    }
    i32::from(bad > 0)
}
