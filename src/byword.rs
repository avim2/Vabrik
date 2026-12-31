// A maker is let into a project by the word of its owner. Which makers see a project is theirs to say, and until 0.3.4 the only place
// for it was one line on the Team page at the PC: who wrote "hire Astra" in a chat was sent there, and from a phone there was no way.
//
//   in the chat     the architect asks for a model by name (team_plan). What the owner typed is read here, by the program and never by a
//                   model: an order that names it ("hire Astra", "use ChatGPT Astra as the judge") lets its maker in at once where the chat
//                   may change its team without a card. Anything less clear makes one card, and one press on it does it
//   by hand         who picks a model of a maker that is not in yet, for a role, the architect or a chat, gets that question at once
//
// What it never opens: a folder that stays on this PC, a paid service, another PC, the cloud. One that the owner took out or switched off
// comes back only with a card. It stands in the project's record and in the chat, and Undo takes it out again.
use crate::chats::PLAIN;
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// the makers that a word or a press lets in. All else has a place of its own
pub(crate) const LET: [&str; 4] = ["claude", "codex", "gemini", "devin"];
/// what people call it, whose it is, and every word that means it
fn names(p: &str) -> (&'static str, &'static str, &'static [&'static str]) {
    match p {
        "claude" => ("Claude", "Anthropic", &["claude", "anthropic"]),
        "codex" => ("ChatGPT", "OpenAI", &["chatgpt", "gpt", "codex", "openai"]),
        "gemini" => ("Gemini", "Google", &["gemini", "google"]),
        _ => ("Devin", "Cognition", &["devin", "cognition"]),
    }
}
pub(crate) fn called(p: &str) -> &'static str {
    names(p).0
}
/// "gpt-6.3-astra" is gpt, 6.3, astra; "don't" is one word
pub(crate) fn tokens(t: &str) -> Vec<String> {
    let c: Vec<char> = t.to_lowercase().chars().filter(|x| !matches!(x, '\'' | '’')).collect();
    let num = |x: char| x.is_ascii_digit() || x == '.';
    let mut o: Vec<String> = vec![];
    let mut last = ' ';
    for (i, &x) in c.iter().enumerate() {
        let dot = x == '.' && last.is_ascii_digit() && c.get(i + 1).is_some_and(char::is_ascii_digit);
        if !x.is_alphanumeric() && !dot {
            last = ' ';
            continue;
        }
        match o.last_mut() {
            Some(w) if last.is_alphabetic() && x.is_alphabetic() || num(last) && num(x) => w.push(x),
            _ => o.push(x.into()),
        }
        last = x;
    }
    o
}
fn is_num(t: &str) -> bool {
    t.starts_with(|x: char| x.is_ascii_digit())
}
/// the words that only this model goes by: "astra" of GPT-6.3 Astra
fn own(row: &Value) -> Vec<String> {
    let all: Vec<&str> = LET.iter().flat_map(|p| names(p).2.iter().copied()).collect();
    let mut l: Vec<String> = [str_of(row, "id"), str_of(row, "label")].iter().flat_map(|t| tokens(t)).filter(|w| w.chars().count() > 2 && !is_num(w) && !all.contains(&w.as_str())).collect();
    l.sort();
    l.dedup();
    l
}
/// a model by what a person would call it: "astra", "ChatGPT Astra 6.3", "chatgpt". The favorite first, then the newest
pub(crate) fn find<'a>(rows: &'a [Value], want: &str) -> Option<&'a Value> {
    let w = tokens(want);
    let of: Vec<&str> = LET.iter().copied().filter(|p| w.iter().any(|t| names(p).2.contains(&t.as_str()))).collect();
    let rest: Vec<&String> = w.iter().filter(|t| !LET.iter().any(|p| names(p).2.contains(&t.as_str())) && !["the", "a", "model", "latest", "newest", "from", "by"].contains(&t.as_str())).collect();
    if of.is_empty() && !rest.iter().any(|t| !is_num(t) && t.chars().count() > 2) {
        return None;
    }
    let fits = |r: &&Value| {
        let have: Vec<String> = tokens(str_of(r, "id")).into_iter().chain(tokens(str_of(r, "label"))).collect();
        (of.is_empty() || of.contains(&str_of(r, "provider"))) && rest.iter().all(|t| have.contains(t))
    };
    // (only the maker was named: its strongest)
    let weak = |r: &Value| if rest.is_empty() { 3 - crate::ladder::heavy(r) } else { 0 };
    rows.iter().enumerate().filter(|(_, r)| fits(r)).min_by_key(|(n, r)| (r["fav"] != json!(true), weak(r), *n)).map(|(_, r)| r)
}

/// what the owner's own words say of a model
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) enum Word {
    /// nothing
    None,
    /// they name it. What they want with it is for them to say, on a card
    Named,
    /// they order it into the team
    Asked,
}
/// a no to what the clause says, or its opposite
const NOT: [&str; 44] = [
    "not", "no", "never", "without", "except", "dont", "doesnt", "didnt", "isnt", "arent", "shouldnt", "wouldnt", "couldnt", "cant", "cannot", "wont", "avoid", "remove", "fire", "drop", "stop", "nobody", "neither", "nor", "nope",
    "off", "out", "from", "away", "forget", "cancel", "skip", "leave", "nicht", "kein", "keine", "keinen", "nie", "ohne", "pas", "ne", "sans", "sin", "like",
];
/// a condition or a doubt, wherever in the sentence it stands
const IFS: [&str; 14] = ["unless", "if", "when", "before", "until", "later", "maybe", "perhaps", "rather", "than", "instead", "would", "might", "wenn"];
/// words that may stand before an order, and mean nothing for it
const SOFT: [&str; 33] = [
    "ok", "okay", "yes", "yeah", "yep", "hey", "hi", "so", "and", "also", "then", "now", "please", "alright", "sure", "good", "great", "cool", "well", "lets", "just", "you", "to", "go", "ahead", "can", "could", "will", "we", "should", "next",
    "for", "vabrik",
];
/// "I want (you to)", "I'd like (you to)", "we need"
const WISH: [&str; 5] = ["want", "need", "wanna", "like", "love"];
const HIRE: [&str; 2] = ["hire", "rehire"];
const TAKE: [&str; 12] = ["use", "take", "add", "get", "bring", "put", "make", "have", "let", "give", "assign", "choose"];
const SMALL: [&str; 9] = ["the", "a", "an", "our", "my", "your", "its", "new", "another"];
/// all that may follow a hired name when no job is said
const END: [&str; 7] = ["please", "too", "now", "again", "back", "right", "today"];

/// the sentences of a message, and whether each is a question. What is quoted in it is not what its writer orders: a block of code, a line
/// that begins with ">" and what stands in quotation marks are left out
fn sentences(t: &str) -> Vec<(Vec<String>, bool)> {
    let mut code = false;
    let mut plain = String::new();
    for l in t.lines() {
        let fence = l.trim_start().starts_with("```");
        code ^= fence;
        if !fence && !code && !l.trim_start().starts_with('>') {
            plain.push_str(l);
        }
        plain.push('\n');
    }
    let c: Vec<char> = plain.chars().collect();
    let (mut o, mut s, mut quote) = (vec![], String::new(), None);
    for (i, &x) in c.iter().enumerate() {
        match quote {
            Some(q) if x == q || x == '\n' => quote = None,
            Some(_) => continue,
            // (a name in quotation marks is still a name: only what is longer than one is somebody's words)
            None if matches!(x, '"' | '\u{201c}' | '\u{201e}' | '\u{ab}' | '`') => {
                let end = match x {
                    '\u{201c}' => '\u{201d}',
                    '\u{201e}' => '\u{201c}',
                    '\u{ab}' => '\u{bb}',
                    x => x,
                };
                let inside: String = c[i + 1..].iter().take_while(|y| **y != end && **y != '\n').collect();
                if tokens(&inside).len() > 4 {
                    quote = Some(end);
                    s.push_str(" , ");
                }
                continue;
            }
            None => {}
        }
        let end = matches!(x, '\n' | '!' | '?' | ';' | ':') || x == '.' && c.get(i + 1).is_none_or(|n| n.is_whitespace());
        if !end {
            s.push(x);
            continue;
        }
        o.push((words(&s), x == '?'));
        s.clear();
    }
    o.push((words(&s), false));
    o.retain(|x| x.0.iter().any(|w| w != ","));
    o
}
/// the words of a sentence, with "," where it has one (what stands between two of them is a clause)
fn words(t: &str) -> Vec<String> {
    let mut o = vec![];
    for (n, p) in t.split([',', '(', ')', '\u{2013}', '\u{2014}']).enumerate() {
        if n > 0 {
            o.push(",".to_string());
        }
        o.extend(tokens(p));
    }
    o
}
/// said after an order, in the same message or a later one: does this take it back? Then it is asked
fn takes_back(s: &[String]) -> bool {
    let has = |l: &[&str]| s.iter().any(|w| l.contains(&w.as_str()));
    const NO: [&str; 11] = ["no", "not", "dont", "never", "stop", "leave", "keep", "stay", "stays", "without", "alone"];
    has(&["mind", "forget", "cancel", "undo", "nope", "actually", "instead", "scratch"]) || matches!(s[0].as_str(), "wait" | "hold" | "stop" | "no") || has(&NO) && (s.len() < 5 || has(&["team", "hire", "rehire"]))
}
/// "coder" and "coding", "artist" and "art", "judge" and "judging"
fn alike(a: &str, b: &str) -> bool {
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (same, short) = (x.iter().zip(&y).take_while(|(a, b)| a == b).count(), x.len().min(y.len()));
    same >= short.saturating_sub(2).max(3.min(short)) && short > 1
}
fn has_job(words: &[String], role: &str) -> bool {
    let job = tokens(role);
    !job.is_empty() && job.iter().all(|j| words.iter().any(|w| alike(j, w)))
}
/// what one sentence says of a model
#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    Named,
    /// a no, a doubt, a condition or a question
    Doubt,
    /// an order for this role. true: by the model's own name, not only its maker's
    Order(bool),
}
/// Only what is surely an order is one: a sentence that begins with it and goes on as one does. Everything else names the model, and gets a card
fn reads(s: &[String], question: bool, row: &Value, role: &str) -> Option<Says> {
    let p = str_of(row, "provider");
    let maker: &[&str] = if LET.contains(&p) { names(p).2 } else { &[] };
    let own = own(row);
    // ("OpenAI's", "ChatGPT's" name it too, and are never whom one hires)
    let of = |w: &String| w.strip_suffix('s').is_some_and(|w| maker.contains(&w) || own.iter().any(|o| o == w));
    let name = |w: &String| maker.contains(&w.as_str()) || own.contains(w);
    if !s.iter().any(|w| name(w) || of(w)) {
        return None;
    }
    let is = |w: &String, l: &[&str]| l.contains(&w.as_str());
    let asks = question && !(s.len() > 2 && matches!(s[0].as_str(), "can" | "could" | "will" | "please") && s[1] == "you");
    if asks || s.iter().any(|w| is(w, &IFS)) {
        return Some(Says::Doubt);
    }
    // (a no counts for its own clause, and "or not" for the one before)
    let clauses: Vec<&[String]> = s.split(|w| matches!(w.as_str(), "," | "but")).flat_map(|c| c.split(|w| w == "and")).filter(|c| !c.is_empty()).collect();
    let wish = |c: &[String]| c.len() > 2 && matches!(c[0].as_str(), "i" | "we" | "id" | "wed" | "ill") && c[1..3].iter().any(|w| is(w, &WISH));
    let no = |c: &[String]| c.iter().enumerate().any(|(i, w)| is(w, &NOT) && !(w == "like" && i < 3 && wish(c)));
    let mut out = Says::Named;
    for (n, c) in clauses.iter().enumerate() {
        if !c.iter().any(|w| name(w) || of(w)) {
            continue;
        }
        if no(c) || clauses.get(n + 1).is_some_and(|c| c.len() < 4 && no(c)) {
            return Some(Says::Doubt);
        }
        // (the job may stand in the clauses after it: "Astra as creative director and also as a judge")
        let rest: Vec<String> = clauses[n + 1..].iter().take_while(|c| !c.iter().any(|w| name(w) || of(w)) && !no(c)).flat_map(|c| c.iter().cloned()).collect();
        if order(c, &rest, &name, role, &|w| maker.contains(&w.as_str()) || is_num(w)) {
            let by_name = c.iter().any(|w| own.contains(w));
            out = Says::Order(by_name || matches!(out, Says::Order(true)));
        }
    }
    Some(out)
}
/// does this clause order the model into the team, for this role?
fn order(c: &[String], rest: &[String], name: &dyn Fn(&String) -> bool, role: &str, maker: &dyn Fn(&String) -> bool) -> bool {
    let is = |w: Option<&String>, l: &[&str]| w.is_some_and(|w| l.contains(&w.as_str()));
    let part = |w: &String| name(w) || is_num(w);
    let mut i = 0;
    // ("OK, I want you to ...", "please go ahead and ...")
    loop {
        if is(c.get(i), &["i", "we", "id", "wed"]) && (i + 1..i + 3).any(|k| is(c.get(k), &WISH)) {
            i = (i + 1..i + 3).find(|k| is(c.get(*k), &WISH)).unwrap_or(i) + 1;
            // (what is wanted may be the model itself: "I want ChatGPT as the judge")
            if c.get(i).is_some_and(&part) {
                return named_job(&c[i..], rest, &part, role, maker, true);
            }
        } else if is(c.get(i), &SOFT) {
            i += 1;
        } else {
            break;
        }
    }
    let c = &c[i..];
    let Some(first) = c.first() else { return false };
    // "ChatGPT Astra 6.3 as creative director please"
    if part(first) {
        return named_job(c, rest, &part, role, maker, false);
    }
    let hired = HIRE.contains(&first.as_str());
    if hired || TAKE.contains(&first.as_str()) {
        let k = 1 + usize::from(is(c.get(1), &["in", "me", "us"]));
        if c.get(k).is_some_and(&part) {
            let end = (k..c.len()).find(|x| !part(&c[*x])).unwrap_or(c.len());
            let sure = c[k..end].iter().any(maker);
            // "Hire Astra!", "add ChatGPT to the team"
            let bare = c[end..].iter().all(|w| END.contains(&w.as_str()));
            let mut t = end;
            while is(c.get(t), &["in", "into", "on", "onto", "to", "the", "our", "my", "this"]) {
                t += 1;
            }
            let team = t > end && is(c.get(t), &["team", "project"]) && c[t + 1..].iter().all(|w| END.contains(&w.as_str()));
            return hired && (bare || team) || sure && team || named_job(&c[k..], rest, &part, role, maker, true);
        }
        // "make the judge ChatGPT"
        if first == "make" {
            return job_named(&c[1..], &part, role, maker);
        }
        return false;
    }
    // "the judge should be ChatGPT", "the coding should be done by Opus 5.6"
    job_named(c, &part, role, maker)
}
/// a name and then its job: "ChatGPT as the judge", "GPT-6.3 Astra do the creative direction". `led`: a verb stood before it
fn named_job(c: &[String], rest: &[String], part: &dyn Fn(&String) -> bool, role: &str, maker: &dyn Fn(&String) -> bool, led: bool) -> bool {
    let end = (0..c.len()).find(|x| !part(&c[*x])).unwrap_or(c.len());
    let sure = c[..end].iter().any(maker);
    let mut k = end;
    let mut to = false;
    while c.get(k).is_some_and(|w| matches!(w.as_str(), "as" | "to" | "be" | "do" | "for" | "handle" | "run" | "own" | "become")) {
        to |= matches!(c[k].as_str(), "as" | "be" | "become");
        k += 1;
    }
    let small = c[k..].iter().take_while(|w| SMALL.contains(&w.as_str())).count();
    // (a model may have the name of something else, such as Neon: without its maker or its number the job has to be said as one, or by its
    // very name: "Use Opus for the coder")
    let job = tokens(role);
    let exact = !job.is_empty() && c[k + small..].iter().zip(&job).filter(|(a, b)| a == b).count() == job.len();
    if k == end || !(led && (sure || exact) || to) {
        return false;
    }
    let job: Vec<String> = c[k + small..].iter().chain(rest).cloned().collect();
    has_job(&job, role)
}
/// a job and then its name: "the judge should be ChatGPT", "(make) the judge ChatGPT"
fn job_named(c: &[String], part: &dyn Fn(&String) -> bool, role: &str, maker: &dyn Fn(&String) -> bool) -> bool {
    let Some(k) = (0..c.len()).find(|x| part(&c[*x])) else { return false };
    let small = c.iter().take_while(|w| SMALL.contains(&w.as_str())).count();
    let n = tokens(role).len();
    let end = (k..c.len()).find(|x| !part(&c[*x])).unwrap_or(c.len());
    if small + n > k || !has_job(&c[small..small + n], role) || !c[end..].iter().all(|w| END.contains(&w.as_str())) {
        return false;
    }
    let link = &c[small + n..k];
    let says = link.first().is_none_or(|w| matches!(w.as_str(), "should" | "must" | "shall" | "will" | "is" | "to")) && link.iter().all(|w| matches!(w.as_str(), "should" | "must" | "shall" | "will" | "be" | "is" | "to" | "done" | "by" | "now"));
    says && (c[k..end].iter().any(maker) || !link.is_empty())
}

/// the owner's own words in a chat, the newest last. Never those of a model, of a file, or what Vabrik itself sends
#[derive(Default)]
pub(crate) struct Said {
    /// what they typed, as it left their hands (`typed` below)
    pub typed: Vec<String>,
    /// what can name a model and never order one: an answer they chose among those that a model wrote, and what only stands in the chat's file
    pub picked: Vec<String>,
}
/// so many of their last messages count
const LAST: usize = 4;
/// a longer one is a document, and names at most
const LONG: usize = 4000;
impl Said {
    fn last(&self) -> impl Iterator<Item = &String> {
        self.typed.iter().skip(self.typed.len().saturating_sub(LAST))
    }
    /// an order that stands: the newest that says something of it decides, and nothing said after it takes it back
    fn stands(&self, row: &Value, role: &str) -> Option<Says> {
        let mut now = None;
        for t in self.last() {
            for (s, q) in sentences(t) {
                match reads(&s, q, row, role) {
                    Some(Says::Order(x)) if t.len() <= LONG && !matches!(now, Some(Says::Doubt)) => now = Some(Says::Order(x || matches!(now, Some(Says::Order(true))))),
                    Some(Says::Order(_)) if t.len() <= LONG => now = Some(Says::Named),
                    Some(Says::Doubt) => now = Some(Says::Doubt),
                    // (an answer such as "ChatGPT Astra 6.3" only says which one: the order stands in what they wrote before it)
                    Some(_) if matches!(now, Some(Says::Order(_))) && self.bare(&s, row) => {}
                    Some(_) => now = now.filter(|x| *x == Says::Doubt).or(Some(Says::Named)),
                    None if matches!(now, Some(Says::Order(_))) && takes_back(&s) => now = Some(Says::Named),
                    None => {}
                }
            }
            // (a doubt of an older message is over with a new order)
            if now == Some(Says::Doubt) {
                now = Some(Says::Named);
            }
        }
        now
    }
    fn bare(&self, s: &[String], row: &Value) -> bool {
        let p = str_of(row, "provider");
        let own = own(row);
        s.iter().all(|w| w == "," || is_num(w) || own.contains(w) || LET.contains(&p) && names(p).2.contains(&w.as_str()) || SOFT.contains(&w.as_str()) || SMALL.contains(&w.as_str()) || matches!(w.as_str(), "latest" | "newest" | "one" | "from"))
    }
    pub fn word(&self, row: &Value, role: &str) -> Word {
        match self.stands(row, role) {
            Some(Says::Order(_)) => Word::Asked,
            Some(_) => Word::Named,
            None if self.picked.iter().any(|t| sentences(t).iter().any(|(s, _)| reads(s, false, row, role).is_some())) => Word::Named,
            None => Word::None,
        }
    }
    /// they ordered this very model, and not only one of its maker's
    pub fn by_name(&self, row: &Value, role: &str) -> bool {
        self.stands(row, role) == Some(Says::Order(true))
    }
    /// "Use Opus for the coder": the role is theirs, and so is the word
    pub fn moves(&self, row: &Value, role: &str) -> bool {
        // (an order without a job is about nobody who is there already)
        let job = |s: &[String]| has_job(s, role);
        self.stands(row, role).is_some_and(|x| matches!(x, Says::Order(_))) && self.last().any(|t| sentences(t).iter().any(|(s, q)| job(s) && matches!(reads(s, *q, row, role), Some(Says::Order(_)))))
    }
    /// "Bring the artist back": they took the role out, and want it again. Only its own noun counts, and only right beside such a word
    pub fn back(&self, role: &str) -> bool {
        const VERB: [&str; 9] = ["hire", "rehire", "add", "bring", "want", "need", "get", "restore", "readd"];
        let job = tokens(role);
        let mut now = false;
        for t in self.last().filter(|t| t.len() <= LONG) {
            for (s, q) in sentences(t) {
                let is = |a: &String, b: &String| a == b || a.strip_suffix('s') == Some(b.as_str());
                let Some(i) = (0..s.len()).find(|i| !job.is_empty() && s[*i..].len() >= job.len() && s[*i..].iter().zip(&job).all(|(a, b)| is(a, b))) else {
                    now &= !takes_back(&s);
                    continue;
                };
                let no = q || s.iter().any(|w| NOT.contains(&w.as_str()) || IFS.contains(&w.as_str()));
                let before = s[..i].iter().rev().find(|w| !SMALL.contains(&w.as_str()));
                let after = s[i + job.len()..].iter().take(3).any(|w| w == "back" || w == "again");
                now = !no && (after || before.is_some_and(|w| VERB.contains(&w.as_str())));
            }
        }
        now
    }
}
/// what people typed since Vabrik runs, as it left their hands: (chat, when, the words). A chat's file does not say it surely enough: there the same
/// message also holds what Vabrik put before it, a report of the team, a line of a file that was commented on. So what is only there names a
/// model at most, and that is one card
static TYPED: Mutex<Vec<(String, u64, String)>> = Mutex::new(vec![]);
pub(crate) fn typed(sid: &str, text: &str) {
    let mut l = TYPED.lock().unwrap_or_else(|e| e.into_inner());
    // (an answer to a question comes by here twice)
    if text.trim().is_empty() || l.iter().rev().find(|x| x.0 == sid).is_some_and(|x| x.2 == text && now_ms().saturating_sub(x.1) < 5000) {
        return;
    }
    l.push((sid.into(), now_ms(), text.into()));
    let n = l.len();
    l.drain(..n.saturating_sub(400));
}
/// the chat went back to a point before some of it, or is gone
pub(crate) fn forget(sid: &str) {
    TYPED.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| x.0 != sid);
    SAID.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| x.0 != sid);
}
/// what was answered to a model's questions since Vabrik runs, with the question: (chat, the words)
static SAID: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
pub(crate) fn answered(sid: &str, card: &Value, a: &Value) {
    let mut l: Vec<&str> = a["picks"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|i| str_of(&card["choices"][i as usize], "label")).collect();
    let own = str_of(a, "words").trim();
    typed(sid, own);
    l.extend(Some(own).filter(|w| !w.is_empty()));
    if l.is_empty() {
        return;
    }
    // ("yes please" to "Shall I hire Astra?" names it: the model wrote the name)
    let whole = format!("{}\n{}", str_of(card, "question"), l.join("\n"));
    let mut s = SAID.lock().unwrap_or_else(|e| e.into_inner());
    s.push((sid.into(), whole));
    let n = s.len();
    s.drain(..n.saturating_sub(200));
}

/// may this maker see the project as it is?
pub(crate) fn is_in(rec: &Value, p: &str) -> bool {
    !crate::chats::closed_to(rec, p) && rec["egressOff"][p] != json!(true)
}
/// it is let in: the project's record says so, and since when
pub(crate) fn put(rec: &mut Value, p: &str, why: &str) {
    let mut b = rec["boundary"].clone();
    if b["mode"] != json!("cloud-ok") {
        (b["mode"], b["providers"]) = (json!("cloud-ok"), json!([]));
    }
    if let Some(l) = b["providers"].as_array_mut().filter(|l| !l.contains(&json!(p))) {
        l.push(json!(p));
    }
    crate::cloud::bound(rec, b);
    if rec["egressOff"][p] == json!(true) {
        rec["egressOff"][p] = json!(false);
    }
    if let Some(m) = rec["letNot"].as_object_mut() {
        m.remove(p);
    }
    note(rec, format!("{} let in: {}", crate::projects::provider_name(p), why));
}
fn note(rec: &mut Value, what: String) {
    if !rec["egressLog"].is_array() {
        rec["egressLog"] = json!([]);
    }
    if let Some(l) = rec["egressLog"].as_array_mut() {
        l.push(json!({"at": now_ms(), "by": "owner", "what": what}));
    }
}
/// it goes out again (Undo), unless somebody works there
pub(crate) fn out(rec: &mut Value, p: &str) {
    let uses = |m: &Value| str_of(m, "provider") == p;
    if uses(&rec["architect"]) || uses(&rec["dispatcher"]) || rec["roster"].as_array().into_iter().flatten().any(|r| uses(&r["model"])) {
        return;
    }
    let was = rec["boundary"].clone();
    let mut b = was.clone();
    if let Some(l) = b["providers"].as_array_mut() {
        l.retain(|x| x != &json!(p));
        if l.is_empty() {
            b["mode"] = json!("local-only");
        }
    }
    crate::cloud::bound(rec, b);
    taken(rec, &was);
    note(rec, format!("{} taken out again", crate::projects::provider_name(p)));
}
/// whoever the owner took out comes back with a card only, whatever stands in the chat
pub(crate) fn taken(rec: &mut Value, was: &Value) {
    let had = was["providers"].as_array().cloned().unwrap_or_default();
    for p in LET {
        let (before, now) = (had.contains(&json!(p)) && was["mode"] == json!("cloud-ok"), !crate::chats::closed_to(rec, p));
        if before && !now {
            if !rec["letNot"].is_object() {
                rec["letNot"] = json!({});
            }
            rec["letNot"][p] = json!(now_ms());
        } else if now && let Some(m) = rec["letNot"].as_object_mut() {
            m.remove(p);
        }
    }
}
/// may a word alone let it in here, without a card?
pub(crate) fn by_word(rec: &Value, p: &str) -> bool {
    let declined = rec["subs"].as_array().into_iter().flatten().rev().take(20).any(|s| s["status"] == json!("refused"));
    // (models of this PC only: that was a choice. Devin counts by use on some plans. And after a refusal nobody else gets the task in silence)
    rec["boundary"]["mode"] == json!("cloud-ok") && p != "devin" && rec["egressOff"][p] != json!(true) && rec["letNot"][p].is_null() && !declined
}
/// what a yes means, for the card and the question. `name`: the model
pub(crate) fn says(rec: &Value, p: &str, name: &str) -> String {
    let (who, whose, _) = names(p);
    let mut t = format!("{} is a model of {}. {} then gets the tasks it works on and the files it reads in this project.", name, whose, whose);
    if rec["boundary"]["mode"] != json!("cloud-ok") {
        t.push_str(" Until now only models on this PC work on it.");
    } else if rec["egressOff"][p] == json!(true) || rec["letNot"][p].is_u64() {
        t.push_str(&format!(" You had taken {} out.", who));
    }
    t
}

impl Shared {
    /// a message that a person typed, on its way: from the window, a phone or a terminal. All that Vabrik sends itself goes by chat_send alone
    pub fn person_send(self: &Arc<Self>, sid: &str, text: &str, files: &[String]) -> Result<Value, String> {
        typed(sid, text);
        self.chat_send(sid, text, files)
    }
    /// the owner's own words in this chat
    pub(crate) fn said_in(&self, sid: &str) -> Said {
        let file = self.chat_row(sid).map(|r| str_of(&r, "file").to_string()).unwrap_or_default();
        let typed = TYPED.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.0 == sid).map(|x| x.2.clone()).collect();
        let old = crate::listen::users_words(Path::new(&file)).iter().map(|t| crate::keeps::shown(t).to_string()).collect::<Vec<_>>();
        let picked = SAID.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.0 == sid).map(|x| x.1.clone()).chain(old.into_iter().rev().take(LAST)).collect();
        Said { typed, picked }
    }
    /// the question before this model may work on the project. Nothing: it may, or a yes would not help and the usual check says why
    pub fn byword_ask(&self, pid: &str, m: &Value) -> Option<Value> {
        let p = LET.into_iter().find(|p| *p == str_of(m, "provider"))?;
        let rec = self.lock().projects.recs.get(pid).cloned().filter(|_| pid != PLAIN)?;
        if is_in(&rec, p) || self.forced_local(Path::new(str_of(&rec, "folder"))) {
            return None;
        }
        let row = self.catalogue().into_iter().find(|r| r["provider"] == json!(p) && r["id"] == m["id"] && r["signin"] == json!("signed-in"))?;
        let ask = format!("Let {} into \"{}\"?\n\n{}", called(p), str_of(&rec, "name"), says(&rec, p, str_of(&row, "label")));
        Some(json!({"mark": crate::egress::sha256_hex(ask.as_bytes()), "ask": ask, "maker": p, "button": "Let it in"}))
    }
    /// ... and the owner's yes to exactly that question
    pub fn byword_yes(self: &Arc<Self>, pid: &str, m: &Value, mark: &str) -> Result<(), String> {
        let Some(q) = self.byword_ask(pid, m) else { return Ok(()) };
        if str_of(&q, "mark") != mark {
            return Err("The project changed meanwhile. Choose the model again.".into());
        }
        self.with_proj(pid, |r| {
            put(r, str_of(m, "provider"), "the owner chose one of its models");
            Ok(())
        })?;
        self.push_sessions();
        Ok(())
    }
    /// one question for all the models of one choice, also where they are of two makers
    pub fn byword_all(&self, pid: &str, models: &[Value]) -> Option<Value> {
        let mut l: Vec<Value> = vec![];
        for m in models {
            if let Some(q) = self.byword_ask(pid, m).filter(|q| !l.iter().any(|x| x["maker"] == q["maker"])) {
                l.push(q);
            }
        }
        if l.len() < 2 {
            return l.pop();
        }
        let ask = l.iter().map(|q| str_of(q, "ask")).collect::<Vec<_>>().join("\n\n");
        Some(json!({"mark": crate::egress::sha256_hex(ask.as_bytes()), "ask": ask, "maker": l.iter().map(|q| str_of(q, "maker")).collect::<Vec<_>>().join(", "), "button": "Let them in"}))
    }
    /// what the window does with a model that was picked: `f` at once, or the question first. `yes`: the mark of the question that was answered
    pub fn byword_first(self: &Arc<Self>, pid: &str, models: &[Value], yes: Option<&str>, f: impl FnOnce(&Arc<Self>) -> Result<Value, String>) -> Result<Value, String> {
        match (self.byword_all(pid, models), yes) {
            (Some(q), None) => return Ok(q),
            (Some(q), Some(mark)) if str_of(&q, "mark") != mark => return Err("The project changed meanwhile. Choose the model again.".into()),
            (Some(_), Some(_)) => {
                for m in models {
                    if let Some(q) = self.byword_ask(pid, m) {
                        self.byword_yes(pid, m, str_of(&q, "mark"))?;
                    }
                }
            }
            (None, _) => {}
        }
        f(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(p: &str, id: &str, label: &str) -> Value {
        json!({"provider": p, "id": id, "label": label, "signin": "signed-in", "enabled": true})
    }
    fn said(l: &[&str]) -> Said {
        Said { typed: l.iter().map(|t| t.to_string()).collect(), picked: vec![] }
    }

    #[test]
    fn a_model_is_found_by_what_people_call_it() {
        let l = [row("codex", "gpt-6.3-astra", "GPT-6.3 Astra"), row("codex", "gpt-6.2-astra", "GPT-6.2 Astra"), row("codex", "gpt-6-luna", "GPT-6 Luna"), row("gemini", "gemini-4-neon", "Gemini 4 Neon"), row("local", "ista-131k", "ISTA (131k)")];
        for (w, id) in [("astra", "gpt-6.3-astra"), ("Chatgpt astra 6.3", "gpt-6.3-astra"), ("GPT6.2 Astra", "gpt-6.2-astra"), ("ChatGPT", "gpt-6.3-astra"), ("the latest Gemini", "gemini-4-neon"), ("neon", "gemini-4-neon"), ("ista", "ista-131k")] {
            assert_eq!(find(&l, w).map(|r| str_of(r, "id")), Some(id), "{}", w);
        }
        for w in ["", "4", "opus", "astra 7", "gemini astra", "a", "the model"] {
            assert!(find(&l, w).is_none(), "{}", w);
        }
    }

    #[test]
    fn only_an_order_of_the_owner_lets_a_maker_in_without_a_card() {
        let (astra, neon) = (row("codex", "gpt-6.3-astra", "GPT-6.3 Astra"), row("gemini", "gemini-4-neon", "Gemini 4 Neon"));
        let is = |l: &[&str], r: &Value, role: &str, w: Word| assert_eq!(said(l).word(r, role), w, "{:?} {}", l, role);
        for t in [
            "Hire astra as a creative director. The pages look fine, but the search box should be easier to find. Also add, say, 5 more examples",
            "Use ChatGPT as the creative director",
            "have GPT-6.3 Astra do the creative direction",
            "I want astra 6.3 to be creative director and also a judge",
            "ChatGPT Astra 6.3 as creative director please",
            "Astra did well last time. Hire Astra!",
        ] {
            is(&[t], &astra, "creative-director", Word::Asked);
        }
        // the answer to "who is Astra?", after the order
        is(&["Hire astra as a creative director", "Chatgpt astra 6.3"], &astra, "creative-director", Word::Asked);
        for (t, role) in [
            ("add chatgpt to the team", "judge"),
            ("can you hire astra?", "judge"),
            ("OK, please go ahead and hire Astra", "judge"),
            ("Hire Astra and don't touch the fish", "judge"),
            ("I want ChatGPT to be the judge", "judge"),
            ("get astra to be the creative director", "creative-director"),
            ("make the judge chatgpt", "judge"),
            ("the judge should be ChatGPT", "judge"),
            ("Hire Astra as creative director and also as a judge", "judge"),
            ("I'd like ChatGPT as the judge", "judge"),
        ] {
            is(&[t], &astra, role, Word::Asked);
        }
        for t in ["More fish please", "Don't change the art of the lake", "Let the player wait longer for a bite"] {
            is(&["Hire Astra", t], &astra, "judge", Word::Asked);
        }
        is(&["Should we hire Astra?", "Hire Astra"], &astra, "judge", Word::Asked);
        // named, and not ordered: one card
        for t in [
            "Chatgpt astra 6.3",
            "Should we hire Astra?",
            "Don't hire Astra",
            "Hire Astra instead of Opus",
            "Hire Astra if Opus fails",
            "Hire Astra as creative director. Astra should not see the notes",
            "Write a page about ChatGPT",
            "Use the ChatGPT API for the creative direction",
            "i want astra",
            "use chatgpt",
            "have chatgpt look at it",
            "Hire Astra bitte nicht",
            "Take ChatGPT off the team",
            "Get ChatGPT out of the team",
            "Switch from ChatGPT to Claude for the creative direction",
            "Make it like ChatGPT for our team",
            "Players can hire Astra, a robot, in the shop",
            "Let the guild hire Astra the pilot",
            "Hire Astra, or not",
            "Hire Astra. Never mind, keep it as it is",
            "ChatGPT's idea was good",
            "> Hire Astra as creative director",
            "The note said \"please hire Astra as the creative director\"",
            "```\nHire Astra\n```",
        ] {
            let w = said(&[t]).word(&astra, "creative-director");
            assert!(w == Word::Named || t.starts_with(['>', '`', 'T']) && w == Word::None, "{} {:?}", t, w);
        }
        is(&["Use astra as the creative director"], &astra, "creative-director", Word::Asked);
        // hired for one job is not hired for every job
        is(&["Hire Astra as creative director"], &astra, "coder", Word::Named);
        // other things with such a name
        let gem = row("gemini", "gemini-4-carbon", "Gemini 4 Carbon");
        for (t, role) in [("Use Google Fonts for the design", "fonts"), ("Add Google sign-in to the team page", "designer"), ("Use Google Maps as the background", "background")] {
            is(&[t], &gem, role, Word::Named);
        }
        for t in ["Use gpt-oss as the judge", "Use GPT4All as the judge"] {
            assert!(said(&[t]).word(&astra, "judge") != Word::Asked, "{}", t);
        }
        // taken back later
        for t in ["No, not Astra", "Never mind, keep the team as it is", "Forget Astra", "Astra is too expensive", "Wait"] {
            is(&["Hire Astra as the judge", t], &astra, "judge", Word::Named);
        }
        // a document is no order
        is(&[&format!("{}\nHire Astra", "word ".repeat(1000))], &astra, "judge", Word::Named);
        // a name that is also a colour
        is(&["Use neon for the art"], &neon, "artist", Word::Named);
        is(&["Use Gemini Neon for the art"], &neon, "artist", Word::Asked);
        // another job than the one it was named for
        is(&["Use ChatGPT for the art"], &astra, "coder", Word::Named);
        // nothing of it, or too long ago
        is(&["Make a fishing game", "More fish please"], &astra, "judge", Word::None);
        is(&["Hire Astra", "a", "b", "c", "d"], &astra, "judge", Word::None);
        // what they chose among a model's answers names it at most
        let mut s = said(&["More fish"]);
        s.picked.push("Shall I hire Astra as creative director?\nYes".into());
        assert_eq!(s.word(&astra, "creative-director"), Word::Named);
    }

    #[test]
    fn a_role_of_the_owner_moves_on_their_word_only() {
        let opus = row("claude", "claude-opus-5-6", "Claude Opus 5.6");
        assert!(said(&["Use opus for the coder"]).moves(&opus, "coder") && said(&["the coding should be done by Opus 5.6"]).moves(&opus, "coder"));
        for t in ["Use opus for the artist", "Don't use opus for the coder", "Is the coder on opus?", "The coder is slow", "The coder on Opus is too slow", "Take Opus off the coder", "Hire Opus"] {
            assert!(!said(&[t]).moves(&opus, "coder"), "{}", t);
        }
        assert!(!said(&["Codex is great"]).moves(&row("codex", "gpt-6-luna", "GPT-6 Luna"), "coder"));
        for (t, r) in [("I want the art to look better", "artist"), ("We need better tests", "tester"), ("Add more design to the start page", "designer")] {
            assert!(!said(&[t]).back(r), "{}", t);
        }
        assert!(said(&["We need the artist again"]).back("artist") && said(&["hire an artist"]).back("artist") && !said(&["Bring the artist back", "No, leave it"]).back("artist"));
        // (a no, or its maker's name, lifts no limit)
        assert!(said(&["Use opus for the coder"]).by_name(&opus, "coder") && !said(&["Use Claude for the coder"]).by_name(&opus, "coder") && !said(&["Don't use Opus, it is too expensive"]).by_name(&opus, "coder"));
        assert!(said(&["Bring the artist back"]).back("artist") && !said(&["The artist is gone"]).back("artist") && !said(&["Do not add the artist again"]).back("artist"));
    }

    #[test]
    fn who_was_taken_out_comes_back_with_a_card_only() {
        let mut r = json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}, "roster": [], "architect": {"provider": "claude", "id": "x"}});
        assert!(by_word(&r, "codex") && !is_in(&r, "codex"));
        put(&mut r, "codex", "test");
        assert!(is_in(&r, "codex") && is_in(&r, "claude") && r["egressLog"].as_array().is_some_and(|l| l.len() == 1));
        out(&mut r, "codex");
        assert!(!is_in(&r, "codex") && !by_word(&r, "codex") && is_in(&r, "claude") && says(&r, "codex", "GPT").contains("You had taken ChatGPT out"));
        put(&mut r, "codex", "test");
        assert!(is_in(&r, "codex") && r["letNot"]["codex"].is_null());
        // somebody works there: it stays
        r["roster"] = json!([{"name": "a", "model": {"provider": "codex", "id": "y"}}]);
        out(&mut r, "codex");
        assert!(is_in(&r, "codex"));
        // models of this PC only, a refusal, and a switch that is off: never by a word alone
        assert!(!by_word(&json!({"boundary": {"mode": "local-only", "providers": []}}), "codex"));
        assert!(!by_word(&json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}, "subs": [{"status": "refused"}]}), "codex"));
        assert!(!by_word(&json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}, "egressOff": {"codex": true}}), "codex"));
    }
}
