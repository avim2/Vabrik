// A model asks, and the owner taps an answer (28 Dec 2026, on cards with choices: "absolutely needed"). One tool of the toolbox,
// `ask_owner`: a question, two to six choices, and always room for words of one's own and for "You decide". Until now a model could
// only write its question at the end of an answer, and the work stood still without saying so.
//
// It is no permission. So no rule and no mode answers it, Auto+ neither: only the owner does, by a tap or in words, on the PC, on a
// phone, in a terminal, or by voice where "Answer cards by voice" is on. What they answer goes to the model as the owner's word, and
// nothing else: it opens no folder and allows no command.
//
// Offered to the model of a chat and to a project's architect. A role of a team, a step of a chain and a subagent have nobody who
// looks at them: they tell the architect or decide themselves.
use crate::core::{LiveKind, Shared};
use crate::toolbox::{Answer, Here, Part, Tool};
use crate::util::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const NAME: &str = "ask_owner";
/// the numbers of such cards (egress.rs, waits_here)
pub const REQ: &str = "own-ask-";
const CHOICES: usize = 6;
/// the longest question, choice, and what a choice means, in letters
const LONG: (usize, usize, usize) = (600, 60, 200);
/// ... and what the owner may write: every message goes in as the answer while the question is open, also one with a long text in it
const WORDS: usize = 40_000;

pub const TOOL: Tool = Tool {
    name: NAME,
    label: "Questions with answers to tap",
    about: "Ask the owner one question and wait for the answer: a card with choices to tap, and room for own words. For what changes your work and you cannot find out yourself: which of two ways, a name, a limit. Not for leave to go on, and not where a sensible default does. For several questions call it several times at once.",
    parts: &[
        Part { name: "question", kind: "string", about: "One short question in plain words, with what the owner has to know to answer it", must: true, only: &[] },
        Part { name: "choices", kind: "array", about: "2 to 6 answers, your pick first. Each a few words; after a colon what it means", must: true, only: &[] },
        Part { name: "several", kind: "boolean", about: "true: more than one may be chosen", must: false, only: &[] },
    ],
    writes: "",
    fits: |_: &Here| false,
    run: |_: &Value, _: &Here| -> Result<Answer, String> { Err("Only the model of a chat can ask the owner. Decide it yourself, and say in your report what you decided.".into()) },
};

fn cut(t: &str, n: usize) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n { t } else { t.chars().take(n - 1).chain(['\u{2026}']).collect() }
}
/// what the card shows: { question, choices: [{label, note}], several }
pub fn card(p: &Value) -> Result<Value, String> {
    let q = str_of(p, "question").trim().to_string();
    if q.is_empty() {
        return Err("The call has no question.".into());
    }
    if q.chars().count() > LONG.0 {
        return Err(format!("The question is too long for a card: at most {} letters. Write what the owner has to know into the chat first, then ask in one sentence.", LONG.0));
    }
    // (models write a choice as text, as {label, description}, or all of them in one text)
    let mut l: Vec<(String, String)> = match &p["choices"] {
        Value::Array(a) => a
            .iter()
            .map(|c| match c {
                Value::Object(_) => (js_string(&c["label"]), c["description"].as_str().or(c["note"].as_str()).unwrap_or("").to_string()),
                c => {
                    let t = js_string(c);
                    match t.split_once(": ").filter(|x| x.0.chars().count() <= LONG.1) {
                        Some((a, b)) => (a.to_string(), b.to_string()),
                        None => (t, String::new()),
                    }
                }
            })
            .collect(),
        Value::String(s) => s.lines().map(|x| (x.trim_start_matches(['-', '*', ' ']).to_string(), String::new())).collect(),
        _ => vec![],
    };
    l.retain(|c| !c.0.trim().is_empty());
    // (two with the same words are one, and "something else" is on every card anyway)
    let mut seen = std::collections::HashSet::new();
    l.retain(|c| seen.insert(c.0.trim().to_lowercase()) && !matches!(c.0.trim().trim_end_matches('.').to_lowercase().as_str(), "other" | "something else"));
    if l.len() < 2 {
        return Err("Give at least two choices. A question that has none goes into your answer, in words.".into());
    }
    if l.len() > CHOICES {
        return Err(format!("{} choices are too many for a card. At most {}.", l.len(), CHOICES));
    }
    // (one that is too long for a button stands whole beneath it)
    let l: Vec<Value> = l.iter().map(|(a, b)| if a.chars().count() > LONG.1 { json!({"label": cut(a, LONG.1), "note": cut(&format!("{} {}", a, b), LONG.2)}) } else { json!({"label": cut(a, LONG.1), "note": cut(b, LONG.2)}) }).collect();
    Ok(json!({"question": q, "choices": l, "several": p["several"] == json!(true)}))
}
/// an answer that fits the card: { picks: [number of the choice], words } ; both empty: "You decide"
pub fn answer(card: &Value, a: &Value) -> Result<Value, String> {
    let n = card["choices"].as_array().map_or(0, |c| c.len() as u64);
    let mut picks: Vec<u64> = a["picks"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    picks.sort();
    picks.dedup();
    if picks.iter().any(|p| *p >= n) {
        return Err("That choice is not on the card.".into());
    }
    if picks.len() > 1 && card["several"] != json!(true) {
        return Err("Only one of them can be chosen.".into());
    }
    let mut words = a["words"].as_str().unwrap_or("").trim();
    // (somebody wrote, or said, one of the choices)
    let is = |c: &Value| str_of(c, "label").to_lowercase() == words.trim_end_matches(['.', '!']).to_lowercase();
    if let Some(i) = card["choices"].as_array().into_iter().flatten().position(is).filter(|_| picks.is_empty()) {
        picks.push(i as u64);
        words = "";
    }
    if words.chars().count() > WORDS {
        return Err("That is too long for an answer. Answer the question first, then send this as a message.".into());
    }
    Ok(json!({"picks": picks, "words": words}))
}
/// the answer in one line, for the chat, a phone and the terminal
pub fn in_words(card: &Value, a: &Value) -> String {
    let mut l: Vec<String> = a["picks"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|i| str_of(&card["choices"][i as usize], "label").to_string()).collect();
    l.extend(a["words"].as_str().filter(|w| !w.is_empty()).map(String::from));
    if l.is_empty() { "You decide".into() } else { l.join(", ") }
}
/// ... and what the model is told
fn told(card: &Value, a: Option<&Value>) -> String {
    let Some(a) = a else {
        return "The owner did not answer. Do not ask again. Go on with what you think is best where that is safe, and say in your answer what you assumed.".into();
    };
    let picks: Vec<String> = a["picks"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|i| format!("\"{}\"", str_of(&card["choices"][i as usize], "label"))).collect();
    let words = str_of(a, "words");
    match (picks.is_empty(), words.is_empty()) {
        (true, true) => "The owner leaves it to you. Decide yourself, and say in your answer what you chose.".into(),
        (false, true) => format!("The owner chose {}.", picks.join(" and ")),
        (true, false) => format!("The owner chose none of them and wrote: {}", words),
        (false, false) => format!("The owner chose {} and wrote: {}", picks.join(" and "), words),
    }
}

impl Shared {
    /// may the model of this chat ask? (one that works on another PC may not: its cards are answered there)
    pub(crate) fn may_ask(kind: &LiveKind) -> bool {
        matches!(kind, LiveKind::Plain | LiveKind::Orch { .. })
    }
    /// one call of the tool, on a thread of its own: the card goes up, and this waits for it
    pub(crate) fn question_run(self: &Arc<Self>, lid: u64, p: &Value) -> Value {
        let card = match card(p) { Ok(c) => c, Err(e) => return json!({"text": e, "isError": true}) };
        let req = format!("{}{}", REQ, rand_hex(8));
        let d = self.own_card(lid, &json!({"id": req, "tool": NAME, "input": card, "at": now_ms()}), None);
        // (a phone app from before has only Allow and Deny under it: its Allow leaves it to the model)
        let a = if d == "allow" { Some(json!({"picks": [], "words": ""})) } else { d.strip_prefix("said:").and_then(|t| serde_json::from_str::<Value>(t).ok()) };
        if let Some(a) = &a {
            let sid = self.lock().lives.get(&lid).and_then(|l| l.id.clone()).unwrap_or_default();
            crate::byword::answered(&sid, &card, a);
        }
        json!({"text": told(&card, a.as_ref()), "answer": a})
    }
    /// the question that is open in this chat, if there is one: its number. (Of several the oldest)
    pub(crate) fn question_open(&self, sid: &str) -> Option<String> {
        let c = self.lock();
        let l = c.by_sid.get(sid).and_then(|l| c.lives.get(l))?;
        l.pending.iter().find(|(r, _)| r.starts_with(REQ)).map(|(r, _)| r.clone())
    }
    /// the owner's answer, from the window, a phone or a terminal; `by` stands in the log
    pub fn question_answer(self: &Arc<Self>, sid: &str, req: &str, a: &Value) -> Result<Value, String> {
        let card = self.lock().lives.values().find(|l| sid.is_empty() || l.id.as_deref() == Some(sid)).and_then(|l| l.pending.iter().find(|(r, _)| r == req)).map(|(_, p)| p["input"].clone());
        let card = card.filter(|_| req.starts_with(REQ)).ok_or("That question is not open any more.")?;
        let a = answer(&card, a)?;
        self.sec_answer(sid, req, &format!("said:{}", a), None)?;
        Ok(json!({"ok": true, "said": in_words(&card, &a)}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_from_whatever_a_model_writes() {
        let c = card(&json!({"question": " Which one? ", "choices": ["SQLite: one file, nothing to install", "Postgres", "Other", "postgres"]})).unwrap();
        assert_eq!(c, json!({"question": "Which one?", "choices": [{"label": "SQLite", "note": "one file, nothing to install"}, {"label": "Postgres", "note": ""}], "several": false}));
        let c = card(&json!({"question": "Which?", "choices": [{"label": "A", "description": "first"}, {"label": "B"}], "several": true})).unwrap();
        assert_eq!((c["choices"][0]["note"].as_str(), c["several"].as_bool()), (Some("first"), Some(true)));
        assert_eq!(card(&json!({"question": "Which?", "choices": "- this\n- that"})).unwrap()["choices"][1]["label"], json!("that"));
        // a choice longer than a button is cut there and stands whole beneath
        let long = "x".repeat(80);
        let c = card(&json!({"question": "Which?", "choices": [long.clone(), "B"]})).unwrap();
        assert!(str_of(&c["choices"][0], "label").chars().count() == LONG.1 && str_of(&c["choices"][0], "note").starts_with(&long));
        for (p, why) in [(json!({"choices": ["a", "b"]}), "no question"), (json!({"question": "q", "choices": ["a", "Other"]}), "at least two"), (json!({"question": "q", "choices": ["1", "2", "3", "4", "5", "6", "7"]}), "too many"), (json!({"question": "q".repeat(601), "choices": ["a", "b"]}), "too long")] {
            assert!(card(&p).unwrap_err().contains(why), "{}", p);
        }
    }
    #[test]
    fn only_what_stands_on_the_card_can_be_chosen() {
        let c = card(&json!({"question": "Which?", "choices": ["A", "B"]})).unwrap();
        assert!(answer(&c, &json!({"picks": [2]})).is_err() && answer(&c, &json!({"picks": [0, 1]})).is_err() && answer(&c, &json!({"words": "y".repeat(WORDS + 1)})).is_err());
        assert_eq!(str_of(&answer(&c, &json!({"words": "y".repeat(5000)})).unwrap(), "words").len(), 5000, "a long text is an answer too");
        let a = answer(&c, &json!({"picks": [1], "words": " but later "})).unwrap();
        assert_eq!((in_words(&c, &a).as_str(), told(&c, Some(&a)).as_str()), ("B, but later", "The owner chose \"B\" and wrote: but later"));
        assert_eq!(answer(&c, &json!({"words": "b."})).unwrap(), json!({"picks": [1], "words": ""}), "a choice in words is that choice");
        let none = answer(&c, &json!({})).unwrap();
        assert!(in_words(&c, &none) == "You decide" && told(&c, Some(&none)).contains("leaves it to you") && told(&c, None).contains("did not answer"));
        let c = card(&json!({"question": "Which?", "choices": ["A", "B", "C"], "several": true})).unwrap();
        assert_eq!(in_words(&c, &answer(&c, &json!({"picks": [2, 0, 2]})).unwrap()), "A, C");
        // what every device shows of it is read out of what the model was told
        for a in [json!({}), json!({"picks": [1]}), json!({"picks": [0, 2]}), json!({"picks": [0, 2], "words": "in this order"}), json!({"words": "none, wait"})] {
            let a = answer(&c, &a).unwrap();
            let seen = vabrik_phone::steps::asked("mcp__vabrik__ask_owner", &json!({"question": "Which?"}), &told(&c, Some(&a)));
            assert_eq!(seen, Some(("Which?".to_string(), in_words(&c, &a))));
        }
        assert_eq!(vabrik_phone::steps::asked(NAME, &json!({"question": "Which?"}), &told(&c, None)).unwrap().1, "Not answered");
    }
}
