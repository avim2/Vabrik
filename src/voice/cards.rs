// A spoken yes or no for a card that waits: a setting that is off at first. Before
// that no voice ever answered one, because a word that was heard wrongly would let something happen. With the setting on:
//   - only plain words count, and none of those that a recogniser writes down for noise ("okay", "yeah", "you")
//   - one card has to wait, no more, and it was there before the owner began to speak
//   - "always" makes a rule, a card about a secret has choices of its own, and one that changes Vabrik itself has to be read: a click
use crate::core::Shared;
use crate::util::{now_ms, str_of};
use serde_json::{json, Value};
use std::sync::Arc;

const YES: [&str; 14] = ["yes", "yes please", "yes allow", "yes allow it", "yes do it", "yes go ahead", "allow", "allow it", "allow once", "allow that", "approve", "approved", "go ahead", "do it"];
const NO: [&str; 16] = ["no", "no deny", "no dont", "no do not", "deny", "deny it", "deny that", "denied", "reject", "decline", "dont", "dont allow", "dont allow it", "do not allow", "do not allow it", "dont do it"];

/// yes, no, or neither of them
pub fn yes_no(text: &str) -> Option<bool> {
    let t: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    let t = super::text::once(&t.split_whitespace().collect::<Vec<_>>().join(" "));
    if YES.contains(&t.as_str()) { Some(true) } else { NO.contains(&t.as_str()).then_some(false) }
}

/// a card must have been there this long before the owner began to speak
const SEEN: u64 = 800;

impl Shared {
    /// `text` was said in this chat, which `began` at that time. None: no card waits here, or the setting is off, and the words are a
    /// message. Ok: what was done; Err: why the card still waits
    pub(crate) fn voice_card(self: &Arc<Self>, chat: &str, text: &str, began: u64, by: Option<Value>) -> Option<Result<&'static str, String>> {
        if !super::Settings::load(&self.cfg.state_dir).cards {
            return None;
        }
        let cards: Vec<(String, String, Value)> = {
            let c = self.lock();
            let mine = |l: &&crate::core::Live| l.id.as_deref() == Some(chat) || crate::egress::chat_of(&l.kind, l.id.as_deref()).as_deref() == Some(chat);
            c.lives.values().filter(mine).filter_map(|l| l.id.clone().map(|s| (s, l))).flat_map(|(s, l)| l.pending.iter().map(move |(r, p)| (s.clone(), r.clone(), p.clone()))).filter(|x| !x.1.starts_with(crate::question::REQ)).collect()
        };
        if cards.is_empty() || super::text::command(text, true) != super::text::Command::CardWord && yes_no(text).is_none() {
            return None;
        }
        let [(sid, req, p)] = cards.as_slice() else { return Some(Err(format!("{} cards are waiting. Click the one you mean.", cards.len()))) };
        if crate::egress::waits_here(req) {
            return Some(Err("This card is about a secret, so it needs a click.".into()));
        }
        if p["own"].is_object() {
            return Some(Err("This would change Vabrik itself, so it needs a click.".into()));
        }
        let Some(yes) = yes_no(text) else { return Some(Err("I did not get that. Say yes or no.".into())) };
        if p["at"].as_u64().is_none_or(|at| at + SEEN > began) {
            return Some(Err("That card came while you spoke. Say it again.".into()));
        }
        let hint = by.or_else(|| Some(json!({"how": "voice"})));
        Some(self.session_approval_by(sid, req, yes, hint).map(|_| if yes { "Allowed." } else { "Denied." }))
    }
}
/// when a turn began that ended just now, after so many seconds of speech and so long in the recogniser
pub fn began(secs: f32, stt_ms: u64) -> u64 {
    now_ms().saturating_sub((secs * 1000.0) as u64 + stt_ms)
}
/// what is said about a card that came: with the setting on, how it can be answered
pub fn ending(ev: &Value) -> &'static str {
    if ev["own"].is_object() {
        " It would change Vabrik itself: read the card, and click."
    } else if crate::egress::waits_here(str_of(ev, "reqId")) {
        " It needs a click."
    } else {
        " Yes or no?"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_words_answer_a_card() {
        for t in ["Yes.", "Allow it!", "Yes, allow.", "Go ahead.", "Allow. Allow. Allow. Al"] {
            assert_eq!(yes_no(t), Some(true), "{}", t);
        }
        for t in ["No.", "Don't allow it.", "Don\u{2019}t.", "Do not allow.", "Deny."] {
            assert_eq!(yes_no(t), Some(false), "{}", t);
        }
        // what noise becomes, a rule, and whole sentences
        for t in ["Okay.", "Yeah.", "you", "Thank you.", "Always allow.", "Yes, but use the other file", "Allow the button to be blue", "", "Not yes"] {
            assert_eq!(yes_no(t), None, "{}", t);
        }
    }
}
