// Single commands beside `ask`: what waits, a yes or a no to it, who is at work, the board. Printed and done; --json for programs.
use super::*;
use std::io::{IsTerminal, Write as _};

pub fn single(p: crate::Place, what: &str, args: &[String]) -> i32 {
    let (mut json, mut project, mut words) = (false, None, vec![]);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--project" => {
                i += 1;
                project = args.get(i).cloned();
            }
            w => words.push(w.to_string()),
        }
        i += 1;
    }
    match done(&p, what, json, project.or_else(|| Some(words.join(" ")).filter(|w| !w.is_empty())), &words) {
        Ok(t) => {
            crate::put(&format!("{}\n", if json { t } else { crate::safe(t.trim_end()) }));
            0
        }
        Err(e) => {
            eprintln!("{}", crate::safe(&e));
            1
        }
    }
}
fn done(p: &crate::Place, what: &str, as_json: bool, project: Option<String>, words: &[String]) -> Result<String, String> {
    let (d, _open) = Desk::brief(p)?;
    let ask = |op: &str, mut v: Value| {
        v["op"] = json!(op);
        d.once(v)
    };
    if matches!(what, "team" | "board") {
        let ps = ask("projects", json!({}))?;
        let l = list(&ps, "list");
        let p = match &project {
            Some(w) => {
                let low = w.to_lowercase();
                l.iter().find(|p| s(p, "name").to_lowercase() == low).or_else(|| l.iter().find(|p| s(p, "name").to_lowercase().contains(&low))).ok_or_else(|| format!("There is no project called \"{}\".", w))?
            }
            None if l.len() == 1 => &l[0],
            None => return Err(format!("Which project? {}", l.iter().map(|p| format!("--project \"{}\"", s(p, "name"))).collect::<Vec<_>>().join("  "))),
        };
        let v = ask(what, json!({"pid": p["id"]}))?;
        return Ok(if as_json { plain(v) } else if what == "team" { team(&v) } else { board(&v) });
    }
    let needs = ask("needs", json!({}))?;
    let cards = list(&needs, "cards");
    if what == "cards" {
        if as_json {
            return Ok(json!({"cards": cards, "escalations": needs["escalations"]}).to_string());
        }
        let mut o: Vec<String> = cards.iter().enumerate().map(|(i, c)| format!("{}  {}", i + 1, card(c))).collect();
        o.extend(list(&needs, "escalations").iter().map(|e| format!("{}  {}  ({})", if s(e, "kind") == "checkin" { "Can be tried:" } else { "?" }, one(s(e, "text")), s(e, "projectName"))));
        return Ok(if o.is_empty() { "Nothing waits for you.".into() } else { o.join("\n") });
    }
    // a yes is a person's: a program that has no terminal of its own has none to give
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err("A card is answered by a person at a terminal, not by a program.".into());
    }
    let n = match words.first() {
        Some(w) => w.parse::<usize>().ok().filter(|n| *n >= 1).ok_or("Which one? \"vabrik cards\" shows them with their numbers.")?,
        None if cards.len() == 1 => 1,
        None if cards.is_empty() => return Err("Nothing waits for you.".into()),
        None => return Err("More than one waits. \"vabrik cards\" shows them with their numbers.".into()),
    };
    let c = cards.get(n - 1).ok_or("There is no card with that number any more.")?;
    if s(c, "tool") == "ask_owner" {
        return Err("This one is a question, not a yes or no. Open it: vabrik, then For you.".into());
    }
    // (what would change Vabrik itself, or lets out what looks secret, needs all of what it says: that is not one line)
    if what == "yes" && (c["own"].is_object() || c["secrets"] == json!(true)) {
        return Err("This one has more to it than fits here. Open it: vabrik, then For you.".into());
    }
    // (its number can be another card's by now: what is allowed is what stands here, and is said yes to)
    if what == "yes" {
        println!("{}", whole(c));
        print!("Allow this once? y/N ");
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        let _ = std::io::stdin().read_line(&mut l);
        if !matches!(l.trim().to_lowercase().as_str(), "y" | "yes") {
            return Ok("Nothing was answered. It still waits.".into());
        }
    }
    ask("answer", json!({"sid": c["sid"], "reqId": c["reqId"], "choice": if what == "yes" { "once" } else { "deny" }}))?;
    Ok(if what == "yes" { "Allowed.".into() } else { format!("Refused: {}", card(c)) })
}
/// for a program: without what only the way here needed
fn plain(mut v: Value) -> String {
    v.as_object_mut().map(|m| (m.remove("ok"), m.remove("t")));
    v.to_string()
}
/// all of a card, line by line
fn whole(c: &Value) -> String {
    let mut o = vec![format!("{} wants to use {}{}:", if s(c, "role").is_empty() { "A chat" } else { s(c, "role") }, s(c, "tool"), if s(c, "projectName").is_empty() { String::new() } else { format!(" ({})", s(c, "projectName")) })];
    o.extend(s(c, "what").lines().map(|l| format!("    {}", l)));
    o.extend(list(c, "warn").iter().filter_map(Value::as_str).map(|w| format!("Look closely: {}", w)));
    o.extend(changed(&c["input"]));
    crate::safe(&o.join("\n"))
}
/// what a file would become, every place of it, as far as it fits
pub(crate) fn changed(input: &Value) -> Vec<String> {
    let l = chat::change(input).map(|x| x.1).unwrap_or_default();
    let mut o: Vec<String> = l.iter().take(30).map(|(k, t)| if *k == '~' { "  ...".into() } else { format!("  {} {}", k, t) }).collect();
    if l.len() > 30 {
        o.push(format!("  and {} more lines: \"vabrik\" shows them all", l.len() - 30));
    }
    o
}
fn card(c: &Value) -> String {
    let wh = if s(c, "projectName").is_empty() { String::new() } else { format!("  ({}, {})", s(c, "projectName"), s(c, "role")) };
    let warn: String = list(c, "warn").iter().filter_map(Value::as_str).map(|w| format!("\n   Look closely: {}", one(w))).collect();
    let short = |t: &str| {
        let n = t.chars().count();
        if n > 300 { format!("{}... ({} more letters)", t.chars().take(300).collect::<String>(), n - 300) } else { t.to_string() }
    };
    format!("{} {}{}{}", s(c, "tool"), short(&one(s(c, "what"))), wh, warn)
}
fn team(v: &Value) -> String {
    let row = |n: &str, m: &Value, t: &str, st: &str| format!("{:<16} {:<28} {:<8} {}", cut(n, 16), cut(s(m, "label"), 28), t, st).trim_end().to_string();
    let mut o = vec![row("architect", &v["architect"], s(&v["architect"], "thinking"), "")];
    if v["dispatcher"].is_object() {
        o.push(row("dispatcher", &v["dispatcher"], s(&v["dispatcher"], "thinking"), ""));
    }
    o.extend(list(v, "roles").iter().map(|r| row(s(r, "role"), &r["model"], s(r, "thinking"), if s(r, "state") == "working" { "at work" } else { s(r, "state") })));
    o.join("\n")
}
fn board(v: &Value) -> String {
    let o: Vec<String> = list(v, "tasks").iter().map(|t| format!("{:<9} {:<14} {}", s(t, "status"), cut(s(t, "owner"), 14), one(s(t, "title")))).collect();
    if o.is_empty() { "The board is empty.".into() } else { o.join("\n") }
}
