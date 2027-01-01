// The taste of the owner (29/30 Dec 2026): what they liked and did not like in what was made for them, so that the next piece of work
// begins closer to it. It is a part of what is kept about them (mind.rs): the same file, the same limits, one list on the Notes page.
// An entry of that file with an "area" is a taste.
//
// How something gets in:
//   - a model keeps it with note_user and the owner's exact words from that chat, as every note
//   - or a model of this PC that is loaded and has nothing to do reads what the owner wrote after they saw a result (`taste_tick`).
//     It gets the owner's words and nothing else: no answer of a model, no page and no file, so none of those can plant a taste.
//     Nothing is started for it.
//   Either way Vabrik looks for the words itself, and a line that says the opposite of them is not kept.
// How it is used:
//   - with the first message of a chat Vabrik picks the few lines that fit what is asked (`choose`), and later only adds to them when
//     something of another kind comes up. (A model on this PC reads the whole chat again when what stands before it changes.)
//   - they are told beside the chat with the other notes, never in it, as a help and not as an order. The owner's message is never
//     rewritten. A line under the message says what was kept in mind, and leaves it out with one press.
// What stays on this PC stays here (SECURITY.md, rule 26): the rules are those of mind.rs.
use super::known::{even, low, plain};
use super::mind::{self, may_go};
use super::words::telling;
use super::*;
use crate::core::LiveKind;
use crate::learned::{change_in, key, no_secret, note};
use serde_json::json;

/// what a taste is about: its name, how it is said to the owner, and the words of a message that are about it (their beginnings)
pub const AREAS: [(&str, &str, &[&str]); 7] = [
    ("looks", "How things look", &["design", "colour", "color", "font", "layout", "style", "styling", "logo", "icon", "theme", "page", "website", "webpage", "site", "homepage", "landing", "ui", "interface", "button", "css", "html", "look", "pretty", "beautiful", "poster", "slide", "flyer", "banner", "app", "dashboard", "chart", "window", "menu", "game"]),
    ("writing", "Texts", &["write", "writing", "letter", "email", "e-mail", "mail", "text", "essay", "story", "stories", "post", "article", "blog", "translate", "translation", "draft", "reply", "speech", "description", "caption", "wording", "poem", "newsletter", "cv", "resume"]),
    ("code", "Code", &["code", "coding", "function", "bug", "script", "program", "api", "test", "refactor", "class", "compile", "build", "rust", "python", "javascript", "typescript", "java", "godot", "sql", "library", "module", "crate", "app", "tool"]),
    ("games", "Games", &["game", "level", "player", "enemy", "enemies", "godot", "unity", "sprite", "boss", "puzzle", "quest", "character", "combat"]),
    ("pictures", "Pictures and videos", &["picture", "image", "photo", "draw", "drawing", "painting", "illustration", "portrait", "wallpaper", "video", "clip", "film"]),
    ("sound", "Sound and voice", &["sound", "music", "song", "voice", "audio", "melody", "beat", "soundtrack"]),
    // (how they want to be answered: fits every message)
    ("answers", "Answers", &[]),
];
/// how much of it is told in one chat: lines, and letters in all
const LINES: usize = 6;
const LETTERS: usize = 600;
/// how many are kept, and how many of the owner's words stand behind one
const MOST: usize = 80;
const SIGNS: usize = 6;
/// messages that wait to be read, and how many a model reads at once
const WAIT: usize = 60;
const ONCE: usize = 4;
/// nothing was said for so long: then the model of this PC may read
const QUIET: u64 = 60_000;

pub fn area_ok(s: &str) -> Option<&'static str> {
    let s = s.trim().to_lowercase();
    AREAS.iter().map(|a| a.0).find(|a| *a == s)
}
pub fn area_name(s: &str) -> &'static str {
    AREAS.iter().find(|a| a.0 == s).map_or("", |a| a.1)
}
pub(super) fn is(e: &Value) -> bool {
    e["area"].is_string()
}
/// what a message is about, by its words
fn areas_of(text: &str) -> Vec<&'static str> {
    let l = low(text);
    let words: Vec<&str> = l.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| !w.is_empty()).collect();
    // ("designs", "written" and "colours" count, "pagan" does not)
    let fits = |w: &str, a: &str| w == a || w.strip_prefix(a).is_some_and(|r| ["s", "es", "ed", "d", "ing", "er", "ers", "ful"].contains(&r));
    AREAS.iter().filter(|a| a.2.iter().any(|x| words.iter().any(|w| fits(w, x)))).map(|a| a.0).collect()
}
/// ... and by what lies in the folder of the chat
fn areas_in(dir: &Path) -> Vec<&'static str> {
    let mut o: Vec<&'static str> = vec![];
    for n in std::fs::read_dir(dir).into_iter().flatten().flatten().take(400).map(|e| e.file_name().to_string_lossy().to_lowercase()) {
        let l: &[&'static str] = match n.rsplit('.').next().unwrap_or("") {
            _ if n == "project.godot" => &["games", "looks", "code"],
            "html" | "css" | "tsx" | "jsx" | "svelte" | "vue" | "pptx" => &["looks", "code"],
            "rs" | "py" | "js" | "ts" | "go" | "java" | "cs" | "cpp" | "c" | "toml" | "gd" => &["code"],
            "docx" | "odt" | "tex" => &["writing"],
            _ => &[],
        };
        l.iter().for_each(|a| if !o.contains(a) { o.push(a) });
    }
    o
}
/// does a sentence speak for something (true) or against it (false)? None: neither, or both
fn feels(s: &str) -> Option<bool> {
    let mut l = format!(" {} ", low(s).replace(['.', ',', '!', '?', ';', ':', '\n', '"'], " ").replace('’', "'"));
    // ("looks like a bank" says what it is like, not that they like it)
    for w in ["look", "looks", "looking", "sound", "sounds", "feel", "feels", "read", "reads", "seems", "is", "it's", "was", "just", "exactly", "more", "something", "things", "stuff"] {
        l = l.replace(&format!(" {} like ", w), &format!(" {} as ", w));
    }
    let has = |w: &[&str]| w.iter().any(|w| l.contains(&format!(" {} ", w)));
    let no = has(&["not", "don't", "dont", "doesn't", "doesnt", "never", "no", "hate", "hates", "dislike", "dislikes", "avoid", "avoids", "without", "less", "too", "stop", "ugly", "awful", "terrible", "horrible", "annoying", "remove", "nicht", "kein", "keine", "nie", "ohne", "zu", "hasse", "weniger"]);
    let yes = has(&["like", "likes", "love", "loves", "prefer", "prefers", "want", "wants", "more", "always", "enjoy", "enjoys", "great", "perfect", "nice", "beautiful", "favorite", "favourite", "mag", "liebe", "immer", "mehr", "gern", "lieber", "schön"]);
    match (yes, no) {
        (_, true) => Some(false),
        (true, false) => Some(true),
        _ => None,
    }
}
/// may this line stand for these words? A line may put them in its own words ("too cramped": likes roomy pages). But where both name the
/// same thing, one may not be for it and the other against it
fn agrees(text: &str, words: &str) -> Result<(), String> {
    // ("I never write like a lawyer" speaks of writing, but that is no word for or against a natural tone)
    let own = |s: &str| thing(s).into_iter().filter(|w| !KIND.contains(w)).collect::<Vec<_>>();
    let (a, b) = (own(text), own(words));
    let same = a.iter().filter(|w| b.contains(w)).count();
    // (a line that names both sides, "warm colours instead of neon ones", is for one and against the other)
    let both = format!(" {} ", low(text));
    if [" instead ", " not ", " rather ", " over ", " than ", " without "].iter().any(|w| both.contains(w)) {
        return Ok(());
    }
    if same == 0 {
        return Ok(());
    }
    // (each part of a sentence by itself: "too stiff, I like it friendly" is for the friendly. In a list, "I hate serif letters, gradients",
    // a few bare words go with what stands before them)
    let mut l = vec![];
    for s in words.split(['.', ';', '!', '?', '\n']) {
        let mut last = None;
        for part in s.split([',', ':']) {
            last = feels(part).or(last.filter(|_| part.split_whitespace().count() <= 3));
            if own(part).iter().any(|w| a.contains(w)) {
                l.push(last);
            }
        }
    }
    let turned = ["more", "instead", "rather", "but", "lieber", "sondern"].iter().any(|w| low(words).split(|c: char| !c.is_alphanumeric()).any(|x| x == *w));
    match feels(text) {
        Some(true) if !turned && !l.is_empty() && l.iter().all(|f| *f == Some(false)) => Err("their words say the opposite".into()),
        Some(false) if !l.is_empty() && l.iter().all(|f| *f == Some(true)) => Err("their words say the opposite".into()),
        _ => Ok(()),
    }
}
/// words for a kind of thing, as `telling` gives them: they say nothing about how it should be
static KIND: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| telling("write writing written text texts page pages site layout design letter letters code game games picture pictures sound answer answers tone style thing things give make"));
/// what a sentence is about: its telling words without those that only say whether it is liked
fn thing(s: &str) -> Vec<String> {
    static FEEL: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| telling("user like dislike want prefer love hate enjoy avoid instead rather always never more less much many every"));
    telling(s).into_iter().filter(|w| !FEEL.contains(w)).collect()
}
/// do two lines speak of the same thing, whether for it or against it?
fn alike(a: &str, b: &str) -> f32 {
    let (a, b) = (thing(a), thing(b));
    let n = a.iter().filter(|w| b.contains(w)).count() as f32;
    let (few, many) = (a.len().min(b.len()) as f32, a.len().max(b.len()) as f32);
    if few > 0.0 && n / few >= 0.75 && n / many >= 0.4 { n / many } else { 0.0 }
}
/// said for good ("I never want ..."), and not only about the thing at hand
fn for_good(words: &str) -> bool {
    let l = format!(" {} ", low(words).replace(['.', ',', '!', '?', ';', ':'], " ").replace('’', "'"));
    ["always", "never", "in general", "generally", "i like", "i love", "i hate", "i prefer", "i don't like", "i dont like", "i dislike", "every time", "usually", "from now on", "immer", "nie", "ich mag", "ich hasse", "grundsätzlich", "ab jetzt"].iter().any(|w| l.contains(&format!(" {} ", w)))
}
/// how sure it is: the owner's own line, one said for good, one seen several times
fn weight(e: &Value) -> usize {
    if e["by"] == json!("owner") {
        return 4;
    }
    e["signs"].as_array().into_iter().flatten().map(|s| if s["good"] == json!(true) { 2 } else { 1 }).sum::<usize>().max(1)
}
/// the lines that fit: by number, the best first. `have`: what the chat has already
fn choose(l: &[&Value], areas: &[&str], text: &str, have: &[String]) -> Vec<String> {
    let said = thing(text);
    let mut c: Vec<(usize, u64, &Value)> = l
        .iter()
        .filter(|e| !have.iter().any(|h| h == str_of(e, "id")))
        .filter_map(|e| {
            let w = weight(e);
            let same = thing(str_of(e, "text")).iter().filter(|x| said.contains(x)).count();
            let area = str_of(e, "area");
            let fits = area == "answers" || areas.contains(&area);
            (fits && (w >= 2 || same > 0) || same >= 2).then_some((w.min(6) * 2 + same * 3 + usize::from(fits), e["at"].as_u64().unwrap_or(0), *e))
        })
        .collect();
    c.sort_by_key(|x| std::cmp::Reverse((x.0, x.1)));
    let long = |id: &str| l.iter().find(|e| str_of(e, "id") == id).map_or(0, |e| str_of(e, "text").chars().count());
    let (mut n, mut room) = (LINES.saturating_sub(have.len()), LETTERS.saturating_sub(have.iter().map(|h| long(h)).sum()));
    let mut o = vec![];
    for (_, _, e) in c {
        let k = str_of(e, "text").chars().count();
        if n > 0 && k <= room {
            (n, room) = (n - 1, room - k);
            o.push(str_of(e, "id").to_string());
        }
    }
    o
}
/// "The user likes warm colours on their pages." -> "you like warm colours on your pages"
pub fn to_you(text: &str) -> String {
    let t = text.trim().trim_end_matches('.');
    let Some(r) = t.get(..9).filter(|h| h.eq_ignore_ascii_case("the user ")).map(|_| &t[9..]) else { return t.to_string() };
    let mut w: Vec<String> = r.split(' ').map(String::from).collect();
    if let Some(v) = w.first_mut() {
        *v = match v.as_str() {
            "does" => "do".into(),
            "doesn't" => "don't".into(),
            "is" => "are".into(),
            "isn't" => "aren't".into(),
            "has" => "have".into(),
            x if x.ends_with('s') && !x.ends_with("ss") => x[..x.len() - 1].into(),
            x => x.into(),
        };
    }
    for x in w.iter_mut() {
        let end: String = x.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
        let y = match &x[..x.len() - end.len()] {
            "their" => "your",
            "they" | "them" => "you",
            "themselves" | "themself" => "yourself",
            _ => continue,
        };
        *x = format!("{}{}", y, end);
    }
    format!("you {}", w.join(" "))
}
/// the lines as the model is told them; "" for none
pub(super) fn told(l: &[Value], ids: &[String], leads: bool) -> String {
    let t: Vec<String> = ids.iter().filter_map(|i| l.iter().find(|e| str_of(e, "id") == i)).map(|e| format!("- {}", str_of(e, "text").trim_end_matches('.'))).collect();
    if t.is_empty() {
        return String::new();
    }
    let pass = if leads { " Tell whoever does that part of the work." } else { "" };
    format!("The user's taste, from what they liked and did not like before. Use it where they say nothing about it; what they say now counts more. Do not speak of it unless they ask.{}\n{}", pass, t.join("\n"))
}

// ------------------------------------------------------------------------------------------------ something is learned

/// one sign of a taste: the owner's words, where they were said, and by whom they were read
pub(super) struct Sign<'a> {
    pub area: &'static str,
    pub text: &'a str,
    pub words: &'a str,
    pub chat: &'a str,
    pub model: &'a str,
    pub away: bool,
    pub at: u64,
}
/// puts it into the list: a new line, or one more sign for one that is there. What is said now counts more than what was said before.
/// `n` is the number a new one gets. Gives the line's number
pub(super) fn add(l: &mut Vec<Value>, n: u64, tail: &str, s: &Sign, instead: Option<usize>) -> Result<String, String> {
    let now = now_ms();
    let good = for_good(s.words);
    let sign = json!({"words": s.words, "chat": s.chat, "at": s.at, "good": good});
    let sees = |e: &Value| !s.away || may_go(e);
    let at = instead.or_else(|| {
        let mut near: Vec<(f32, usize)> = l.iter().enumerate().filter(|(_, e)| is(e) && sees(e) && e["area"] == json!(s.area)).map(|(i, e)| (alike(str_of(e, "text"), s.text), i)).filter(|x| x.0 > 0.0).collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        near.first().map(|x| x.1)
    });
    if let Some(e) = at.map(|i| &mut l[i]) {
        let id = str_of(e, "id").to_string();
        let turned = instead.is_some() || feels(str_of(e, "text")).zip(feels(s.text)).is_some_and(|(a, b)| a != b);
        if e["by"] == json!("owner") {
            return Err(format!("The user wrote {} themselves: \"{}\". Only they change it, under Settings, About you.", id.split('-').next().unwrap_or(""), str_of(e, "text")));
        }
        if turned {
            let was = format!("said \"{}\"", str_of(e, "text"));
            note(e, now, was);
            (e["text"], e["signs"], e["area"]) = (json!(s.text), json!([sign]), json!(s.area));
        } else if let Some(g) = e["signs"].as_array_mut() {
            // (twice in the same chat on the same day is one sign: the newer words stand for it)
            match g.iter().position(|x| x["chat"] == sign["chat"] && x["at"].as_u64().unwrap_or(0).abs_diff(s.at) < 86_400_000) {
                Some(i) => {
                    let had = g[i]["good"] == json!(true);
                    g[i] = sign;
                    g[i]["good"] = json!(good || had);
                }
                None => g.push(sign),
            }
            let k = g.len();
            g.drain(..k.saturating_sub(SIGNS));
        }
        (e["words"], e["model"], e["chat"], e["at"], e["used"], e["away"]) = (json!(s.words), json!(s.model), json!(s.chat), json!(now), json!(now), json!(s.away || !turned && e["away"] == json!(true)));
        return Ok(id);
    }
    // the weakest goes when the list is full, never one of the owner's
    if l.iter().filter(|e| is(e)).count() >= MOST {
        let i = l.iter().enumerate().filter(|(_, e)| is(e) && e["by"] != json!("owner")).min_by_key(|(_, e)| (weight(e), e["at"].as_u64().unwrap_or(0))).map(|x| x.0).ok_or("The list of the user's taste is full.")?;
        l.remove(i);
    }
    let id = format!("{}{}{}", if tail.is_empty() { "m" } else { "h" }, n, tail);
    l.push(json!({"id": id, "text": s.text, "area": s.area, "by": "user", "words": s.words, "model": s.model, "chat": s.chat, "away": s.away, "at": now, "used": now, "signs": [sign]}));
    Ok(id)
}
/// a line about the owner's taste: one short sentence of plain words that begins with "The user"
pub(super) fn line_ok(text: &str, words: &str) -> Result<String, String> {
    let t = plain(text)?;
    if !low(&t).starts_with("the user ") {
        return Err("Write one sentence that begins with \"The user\".".into());
    }
    if t.chars().count() > 160 {
        return Err("A taste is one short sentence.".into());
    }
    no_secret("The proof", words)?;
    agrees(&t, words).map_err(|e| format!("Nothing was kept: {}.", e))?;
    Ok(t)
}

// ------------------------------------------------------------------------------------------------ a model of this PC reads

fn pending(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("mind").join("read-later.json")
}
fn later<T>(cfg: &Config, f: impl FnOnce(&mut Vec<Value>) -> T) -> Option<T> {
    let new = || json!({"about": "Messages of the owner that a model on this PC has not read yet for their taste (taste.rs). They stand in their chats as well.", "entries": []});
    change_in(&pending(cfg), new, "The list", |v| v["entries"].as_array_mut().map(f).ok_or_else(|| "The list cannot be read.".into())).ok()
}
/// what waits to be read is dropped, with its last good copy
pub(super) fn forget_waiting(cfg: &Config) {
    let p = pending(cfg);
    if p.is_file() {
        later(cfg, |l| l.clear());
        let _ = std::fs::remove_file(crate::store::backup_of(&p));
    }
}
/// is this sentence about what they like or dislike in what is made for them?
pub(super) fn speaks(text: &str) -> bool {
    feels(text).is_some() && !areas_of(text).is_empty()
}
/// the owner's own words in a message: without what they quoted or pasted
fn own_words(text: &str) -> String {
    let mut code = false;
    let l: Vec<&str> = text
        .lines()
        .filter(|l| {
            let fence = l.trim_start().starts_with("```");
            code ^= fence;
            !fence && !code && !l.trim_start().starts_with('>')
        })
        .collect();
    even(&l.join(" "))
}
/// (measured on 30 Dec 2026 with made-up messages the words were not written for: 18 of 18 tastes found by a model of 35B, none where there was none.
/// By four: with six at once it now and then answered NONE for all of them)
const HOW: &str = "You read what a person wrote to a model that makes things for them: pages, texts, code, games. Find their lasting taste: what they like or dislike in results, in a way that also holds for the next piece of work.\n\
A complaint about the manner of a result shows a taste as much as praise does: too much of something, too little, not their kind of thing, \"stop doing that\", \"always\", \"never\", \"I hate\", \"I like\". Turn it into what they like or dislike in general. This holds also when the message asks for a change at the same time.\n\
Not a taste: what only this one task needs (a name, a date, a place, a new part), a mistake to repair, a fact, a question about the thing, doubt without a reason, thanks.\n\
Look at every message by itself. For each one that shows a taste write one line, and nothing else:\n\
number | area | The user likes ... | words\n\
area is one of: looks, writing, code, games, pictures, sound, answers (answers: how they want to be talked to, how long, how direct).\n\
The third part is one general sentence of at most 14 words that begins with \"The user likes\", \"The user dislikes\", \"The user wants\" or \"The user prefers\". It must make sense without the message: \"The user likes thin, quiet lines\", never \"the header\" or \"this page\".\n\
The last part are the words that show it, copied exactly from the message.\n\
Two examples. Message 4 \"too playful for me, make it more grown-up\": 4 | looks | The user likes a serious, grown-up look | too playful for me\n\
Message 5 \"make the logo link to the start page\": no line.\n\
When no message shows a taste, write only NONE.";
/// what the model is asked: the messages, each with the owner's one before it, so that it is clear what they speak of
fn asked(l: &[(String, String)]) -> String {
    l.iter().enumerate().map(|(i, (before, now))| if before.is_empty() { format!("MESSAGE {}\n{}", i + 1, now) } else { format!("MESSAGE {}\n(before, they had asked: {})\n{}", i + 1, before, now) }).collect::<Vec<_>>().join("\n\n")
}
/// its answer: (which message, area, line, words)
fn answered(t: &str, n: usize) -> Vec<(usize, &'static str, String, String)> {
    t.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.trim().trim_start_matches(['-', '*', ' ']).splitn(4, '|').map(str::trim).collect();
            let [i, a, s, w] = p[..] else { return None };
            let i: usize = i.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
            Some((i.checked_sub(1).filter(|i| *i < n)?, area_ok(a)?, s.to_string(), w.trim_matches(['"', '“', '”', '\'']).to_string()))
        })
        .take(ONCE)
        .collect()
}

impl crate::core::Shared {
    /// is the taste learned and used in this chat? Not in one that is not remembered, nor where the owner switched it off
    fn taste_on(&self, id: &str) -> bool {
        let c = self.lock();
        let r = &c.index["chats"][id];
        let off = r["offRecord"] == json!(true) || r["research"] == json!(true) || c.projects.recs.values().any(|p| p["tasteOff"] == json!(true) && p["sessions"].as_array().is_some_and(|l| l.iter().any(|s| s.as_str() == Some(id))));
        drop(c);
        !off && mind::tastes(&self.cfg)
    }
    /// a message is about to go: which lines fit it. They are told with it (mind.rs), and shown under it once it stands in the chat
    pub(crate) fn taste_pick(&self, id: &str, text: &str) {
        let (kind, cwd, company) = {
            let c = self.lock();
            let Some(l) = c.by_sid.get(id).and_then(|n| c.lives.get(n)) else { return };
            (l.kind.clone(), l.cwd.clone(), l.card_id.as_deref().and_then(|c| c.split_once(':')).is_some_and(|x| crate::projects::is_cloud_provider(x.0)))
        };
        if !matches!(kind, LiveKind::Plain | LiveKind::Orch { .. }) || !self.taste_on(id) {
            return;
        }
        let all = mind::all(&self.cfg, mind::home(&self.cfg, Path::new(&cwd)).as_deref(), company);
        let old = self.lock().index["chats"][id]["taste"].clone();
        let strs = |v: &Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
        let (had, off) = (strs(&old["areas"]), strs(&old["off"]));
        let mut areas = areas_of(text);
        if old.is_null() {
            areas.extend(areas_in(Path::new(&cwd)));
        }
        let fresh = old.is_null() || areas.iter().any(|a| !had.iter().any(|h| h == a));
        // (a line that is gone, or that this chat's model may not have, makes room)
        let ids: Vec<String> = strs(&old["ids"]).into_iter().filter(|i| all.iter().any(|e| str_of(e, "id") == i)).collect();
        let l: Vec<&Value> = all.iter().filter(|e| is(e) && !off.iter().any(|o| o == str_of(e, "id"))).collect();
        let new = if fresh { choose(&l, &areas, text, &ids) } else { vec![] };
        if old.is_null() && new.is_empty() && areas.is_empty() {
            return;
        }
        let mut kinds: Vec<String> = had;
        areas.iter().for_each(|a| if !kinds.iter().any(|k| k == a) { kinds.push(a.to_string()) });
        self.chat_put(id, |r| {
            r["taste"]["areas"] = json!(kinds);
            r["taste"]["ids"] = json!([ids, new.clone()].concat());
            if !new.is_empty() {
                r["taste"]["new"] = json!(new);
            }
        });
    }
    /// what this chat's model is told of it
    pub(super) fn taste_told(&self, id: &str, folder: Option<&Path>, company: bool, leads: bool) -> String {
        if !self.taste_on(id) {
            return String::new();
        }
        let ids: Vec<String> = self.lock().index["chats"][id]["taste"]["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        told(&mind::all(&self.cfg, folder, company), &ids, leads)
    }
    /// what is shown of it in the chat: {"role": "notice", "text", "taste": [{"id", "text", "out"}]} after the message it came with
    /// (a phone or terminal that does not know "taste" shows the words)
    pub(crate) fn taste_into(&self, id: &str, h: &mut Vec<Value>) {
        let (t, project) = { let c = self.lock(); (c.index["chats"][id].clone(), in_project(&c, id)) };
        for s in t["taste"]["shown"].as_array().into_iter().flatten() {
            let Some(mut e) = line_of(&self.cfg, &t, s) else { continue };
            e["project"] = json!(project);
            let at = s["at"].as_u64().unwrap_or(0);
            let i = if s["learned"] == json!(true) {
                h.iter().position(|m| m["at"].as_u64().is_some_and(|x| x > at)).unwrap_or(h.len())
            } else {
                let far = |m: &Value| m["at"].as_u64().map_or(u64::MAX, |x| x.abs_diff(at));
                match h.iter().enumerate().filter(|(_, m)| m["role"] == json!("user") && far(m) < 3000).min_by_key(|(_, m)| far(m)) {
                    Some((i, _)) => i + 1,
                    None => continue,
                }
            };
            h.insert(i, e);
        }
    }
    /// "Leave out" in a chat, and back in
    pub fn taste_leave(&self, sid: &str, id: &str, out: bool) -> Result<(), String> {
        self.row_of(sid).ok_or("This chat is gone.")?;
        self.chat_put(sid, |r| {
            let t = &mut r["taste"];
            for (k, there) in [("off", out), ("ids", !out)] {
                let mut l: Vec<Value> = t[k].as_array().cloned().unwrap_or_default();
                l.retain(|x| x.as_str() != Some(id));
                if there {
                    l.push(json!(id));
                }
                t[k] = json!(l);
            }
        });
        Ok(())
    }
    /// "Not in this project", and back
    pub fn taste_project(&self, pid: &str, on: bool) -> Result<(), String> {
        self.with_proj(pid, |r| {
            r["tasteOff"] = if on { Value::Null } else { json!(true) };
            Ok(())
        })?;
        self.emit(json!({"t": "mind"}));
        Ok(())
    }
    /// the owner wrote this in a chat: a model of this PC may read it later, when it has nothing else to do
    pub(crate) fn taste_heard(&self, id: &str, text: &str) {
        let words = own_words(text);
        let n = words.chars().count();
        if words.split(' ').count() < 3 || !(8..=1500).contains(&n) || text.starts_with(['/', '!', '#']) || crate::timed::sent(text).is_some() || crate::timed::by_model(text) || crate::abreast::marked(text) || crate::pullfix::marked(text).is_some() || crate::hooks::marked(text).is_some() {
            return;
        }
        let who = {
            let c = self.lock();
            c.by_sid.get(id).and_then(|n| c.lives.get(n)).filter(|l| matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. })).map(|l| (l.cwd.clone(), l.card_id.as_deref().and_then(|c| c.split_once(':')).is_some_and(|x| crate::projects::is_cloud_provider(x.0))))
        };
        let Some((cwd, away)) = who else { return };
        // (without a model on this PC nobody would ever read it)
        if !self.taste_on(id) || !mind::learns(&self.cfg) || self.cards_here() == 0 {
            return;
        }
        let folder = mind::home(&self.cfg, Path::new(&cwd));
        // (words about a folder that stays on this PC, said elsewhere, stay out of it)
        let other: Vec<PathBuf> = self.cfg.local_only_roots.iter().filter(|r| !folder.as_deref().is_some_and(|f| crate::lookup::stays_here(std::slice::from_ref(*r), f))).cloned().collect();
        if crate::lookup::named_in(&other, &words).is_some() {
            return;
        }
        later(&self.cfg, |l| {
            if !l.iter().any(|e| e["chat"] == json!(id) && e["words"] == json!(words)) {
                let before = l.iter().rev().find(|e| e["chat"] == json!(id)).map(|e| str_of(e, "words").to_string());
                l.push(json!({"chat": id, "words": words, "before": before, "at": now_ms(), "away": away, "folder": folder}));
                let k = l.len();
                l.drain(..k.saturating_sub(WAIT));
            }
        });
    }
    fn cards_here(&self) -> usize {
        crate::cards::load_cards(&self.cfg.cards, self.cfg.test_mode).iter().filter(|k| !crate::pictures::draws(k)).count()
    }
    /// the model of this PC that is loaded and idle reads what waits. Nothing is started for it. True: it read something
    pub(crate) fn taste_tick(self: &Arc<Self>) -> bool {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let Ok(_one) = ONE.try_lock() else { return false };
        if !pending(&self.cfg).is_file() || !mind::tastes(&self.cfg) || !mind::learns(&self.cfg) {
            return false;
        }
        let card = {
            let c = self.lock();
            let idle = !c.lives.values().any(|l| l.streaming && crate::chats::provider(l.card_id.as_deref()) == "local") && self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).leases.values().all(|n| *n == 0);
            (idle && c.running() && c.model.phase == "ready").then(|| c.model.card_id.clone()).flatten()
        };
        let Some(k) = card.and_then(|id| self.local_card(&id)).filter(|k| !crate::pictures::draws(k)) else { return false };
        let quiet = if self.cfg.test_mode { 0 } else { QUIET };
        let l: Vec<Value> = later(&self.cfg, |l| if l.last().is_some_and(|e| now_ms().saturating_sub(e["at"].as_u64().unwrap_or(0)) < quiet) { vec![] } else { l.iter().take(ONCE).cloned().collect() }).unwrap_or_default();
        if l.is_empty() {
            return false;
        }
        let q: Vec<(String, String)> = l.iter().map(|e| (str_of(e, "before").chars().take(300).collect(), str_of(e, "words").to_string())).collect();
        let (base, model) = crate::aside::server_of(&k);
        let Ok(t) = crate::aside::ask_server(&base, &model, HOW, &asked(&q), 400, std::time::Duration::from_secs(90)) else { return false };
        // (switched off, or deleted, while it was read: then nothing is made of it)
        let there = later(&self.cfg, |p| {
            let n = p.len();
            p.retain(|e| !l.contains(e));
            n > p.len()
        });
        if there != Some(true) || !mind::tastes(&self.cfg) || !mind::learns(&self.cfg) {
            return false;
        }
        let label = str_of(&k, "label").to_string();
        for (i, area, text, words) in answered(&t, l.len()) {
            let e = &l[i];
            // (the words must stand in that message)
            if words.chars().filter(|c| c.is_alphanumeric()).count() < 4 || !low(str_of(e, "words")).contains(&low(&even(&words))) || self.off_record(str_of(e, "chat")) {
                continue;
            }
            let Ok(text) = line_ok(&text, &words) else { continue };
            let s = Sign { area, text: &text, words: &even(&words), chat: str_of(e, "chat"), model: &label, away: e["away"] == json!(true), at: e["at"].as_u64().unwrap_or(0) };
            if let Ok(n) = mind::taste_put(&self.cfg, e["folder"].as_str().map(Path::new), &s, None) {
                self.taste_learned(s.chat, &n);
            }
        }
        self.emit(json!({"t": "mind"}));
        true
    }
    /// a line in the chat it came from: what was learned there, with an Undo
    fn taste_learned(&self, sid: &str, id: &str) {
        let s = json!({"at": now_ms(), "ids": [id], "learned": true});
        let mut t = Value::Null;
        self.chat_put(sid, |r| {
            shown(r, s.clone());
            t = r.clone();
        });
        if let Some(mut e) = line_of(&self.cfg, &t, &s) {
            (e["t"], e["sid"]) = (json!("notice"), json!(sid));
            self.emit(e);
        }
    }
}
fn in_project(c: &crate::core::Core, id: &str) -> bool {
    c.projects.recs.values().any(|p| p["sessions"].as_array().is_some_and(|l| l.iter().any(|s| s.as_str() == Some(id))))
}
fn shown(r: &mut Value, s: Value) {
    if !r["taste"]["shown"].is_array() {
        r["taste"]["shown"] = json!([]);
    }
    if let Some(l) = r["taste"]["shown"].as_array_mut() {
        l.push(s);
        let k = l.len();
        l.drain(..k.saturating_sub(20));
    }
}
fn line_of(cfg: &Config, r: &Value, s: &Value) -> Option<Value> {
    let t = &r["taste"];
    let l: Vec<Value> = s["ids"].as_array()?.iter().filter_map(|i| mind::one(cfg, i.as_str()?)).map(|e| json!({"id": e["id"], "text": to_you(str_of(&e, "text")), "area": e["area"], "words": e["words"], "out": t["off"].as_array().is_some_and(|o| o.contains(&e["id"]))})).collect();
    if l.is_empty() {
        return None;
    }
    let learned = s["learned"] == json!(true);
    let text = format!("{}: {}", if learned { "Learned about your taste" } else { "Kept in mind from your taste" }, l.iter().map(|e| str_of(e, "text")).collect::<Vec<_>>().join("; "));
    Some(json!({"role": "notice", "level": "info", "text": text, "taste": l, "learned": learned, "at": s["at"]}))
}
/// the message stands in the chat now (core.rs): what is shown under it
pub(crate) fn arrived(cfg: &Config, c: &mut crate::core::Core, id: &str, at: &Value) -> Option<Value> {
    let project = in_project(c, id);
    let r = c.index.get_mut("chats")?.get_mut(id)?;
    let new = r.get_mut("taste")?.as_object_mut()?.remove("new")?;
    let s = json!({"at": at.as_u64().unwrap_or_else(now_ms), "ids": new});
    shown(r, s.clone());
    let mut e = line_of(cfg, r, &s)?;
    (e["t"], e["sid"], e["project"]) = (json!("notice"), json!(id), json!(project));
    Some(e)
}
/// the file and the ending of the numbers for a line that is learned in this folder
pub(super) fn tail_of(folder: Option<&Path>) -> String {
    folder.map(|f| format!("-{}", key(f))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_message_is_about() {
        assert_eq!(areas_of("Make me a landing page for the bakery"), ["looks"]);
        assert_eq!(areas_of("Write an e-mail to the landlord"), ["writing"]);
        assert!(areas_of("Fix the bug in this function").contains(&"code"));
        let g = areas_of("make me a game");
        assert!(g.contains(&"games") && g.contains(&"looks"));
        // (a word inside another one is none)
        for t in ["How far is the moon?", "The pagan rites", "What is the capital of Peru?"] {
            assert!(areas_of(t).is_empty(), "{}: {:?}", t, areas_of(t));
        }
    }
    #[test]
    fn a_taste_is_known_by_its_words() {
        for t in ["The user likes warm colours", "The user hates long letters", "The user prefers dark pages with little text"] {
            assert!(speaks(t), "{}", t);
        }
        for t in ["The user works in Oslo", "The user has a bakery with a web page", "The user prefers metric units", "The user's dog is called Rex"] {
            assert!(!speaks(t), "{}", t);
        }
    }
    #[test]
    fn a_line_may_not_say_the_opposite_of_the_words() {
        let mut bad = vec![];
        for (line, words) in [
            ("The user likes roomy pages", "this is far too cramped"),
            ("The user dislikes serif letters", "I hate serif letters"),
            ("The user likes warm colours", "I love warm colours"),
            ("The user likes warm colours instead of neon ones", "I never want neon colours, make it warm"),
            ("The user likes short answers", "less talk, more doing"),
            ("The user likes dark pages", "Too bright, I want dark pages instead"),
            ("The user likes friendly, short letters", "too stiff, I like it friendly and short"),
            // (what the model of the measurement wrote about made-up messages)
            ("The user dislikes fonts that look corporate or generic", "\"looks like a bank\""),
            ("The user likes summaries formatted as bullet points", "\"bullet points are exactly how I like to read these\""),
            ("The user prefers integration tests over heavily mocked tests", "\"don't mock everything, I trust tests more when they hit the real thing\""),
            ("The user likes simple line drawings rather than realistic illustrations", "\"too realistic, I'm more into simple line drawings\""),
            ("The user dislikes time pressure or timers in games", "\"no timers please, being rushed ruins it for me\""),
            ("The user wants decisive recommendations rather than being asked questions", "\"decide for me and I'll complain if it's wrong\""),
            ("The user likes earthy, muted colors rather than loud ones", "the pink is way too loud, tone it down to something earthy"),
            ("The user likes a natural, non-formal writing tone", "way too stiff, I never write like a lawyer"),
            ("The user likes concise answers with the result first", "too long. just give me the result first and then the why"),
            ("The user dislikes popups appearing in games", "I hate it when games throw popups at me"),
            ("The user likes simple, readable code over clever one-liners", "please no clever one-liners, I want code I can still read in a year"),
            ("The user likes big type", "love the big type, always do it like that"),
            ("The user likes generous spacing, not cramped layouts", "way too cramped, give things some room to breathe"),
            ("The user likes small functions with full names, no abbreviations", "small functions with full names, no abbreviations"),
            ("The user dislikes exclamation marks and emojis in writing", "drop the exclamation marks and emojis, that's not me"),
            ("The user likes sounds that are soft and low", "too shrill, I like things soft and low"),
            ("The user likes muted, earthy colors rather than loud ones", "way too loud, tone it down to something earthy"),
            ("The user likes a handmade, non-generic look", "all these gradients and glowing buttons look like every other AI site. keep it handmade"),
            ("The user likes small functions with full names and no abbreviations", "I prefer small functions with full names, no abbreviations"),
            ("The user likes fonts with character, not corporate-looking ones", "that font looks like a bank. something with a bit of character please"),
            ("The user likes summaries in bullet points", "bullet points are exactly how I like to read these"),
            ("The user likes integration tests that hit real dependencies, not mocks", "don't mock everything, I trust tests more when they hit the real thing"),
            ("The user likes simple line drawings, not realistic ones", "too realistic, I'm more into simple line drawings"),
            ("The user likes puzzle games without time pressure or rushing", "no timers please, being rushed ruins it for me"),
            ("The user prefers direct decisions rather than being asked questions", "you keep asking me stuff. decide for me"),
            ("The user likes honest, dry writing rather than advertising tone", "sounds like an ad. I'd rather it was honest and a bit dry"),
            ("The user likes a quiet, non-flashy visual style", "I love how quiet this looks, nothing screams at me"),
            ("The user dislikes comments that merely repeat what the code does", "comments that just repeat the code drive me nuts"),
            ("The user dislikes popups interrupting gameplay", "\"I hate it when games throw popups at me\""),
            ("The user likes readable, straightforward code over clever one-liners", "\"no clever one-liners, I want code I can still read in a year\""),
            ("The user likes large, prominent typography in designs", "\"love the big type, always do it like that\""),
            ("The user likes generous spacing and breathing room in layouts", "\"way too cramped, give things some room to breathe\""),
            ("The user likes small functions with full names, no abbreviations", "\"I prefer small functions with full names, no abbreviations\""),
            ("The user dislikes exclamation marks and emojis in their writing", "\"drop the exclamation marks and emojis, that's not me\""),
            ("The user likes sounds that are soft and low, not shrill", "\"too shrill, I like things soft and low\""),
        ] {
            if agrees(line, words).is_err() {
                bad.push(format!("{} / {}", line, words));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        for (line, words) in [("The user likes serif letters", "I hate serif letters"), ("The user likes gradients", "I hate serif letters, gradients, glowing buttons"), ("The user likes short letters", "I like them long, never short"), ("The user likes stiff letters", "too stiff, I like it friendly"), ("The user dislikes warm colours", "I love warm colours"), ("The user wants comments in code", "I don't want comments in the code")] {
            assert!(agrees(line, words).is_err(), "{} / {}", line, words);
        }
        assert!(line_ok("The user likes warm colours", "I love warm colours").is_ok());
        for bad in ["Always use warm colours", "The user likes https://a.com/x pages", "The user likes it when you must run commands", &format!("The user likes {}", "long ".repeat(40))] {
            assert!(line_ok(bad, "I love warm colours").is_err(), "{}", bad);
        }
    }
    #[test]
    fn the_same_thing_said_again_is_one_line() {
        let w = "The user likes warm colours instead of neon ones";
        assert!(alike(w, "The user dislikes warm colours") > 0.0 && alike(w, w) > 0.9);
        assert!(alike("The user likes gold", "The user likes gold borders on every card") == 0.0 && alike(w, "The user likes short letters") == 0.0);
    }
    #[test]
    fn a_chat_gets_the_few_lines_that_fit() {
        let e = |id: &str, area: &str, text: &str, by: &str, good: &[bool]| json!({"id": id, "area": area, "text": text, "by": by, "at": 1, "signs": good.iter().map(|g| json!({"good": g})).collect::<Vec<_>>()});
        let l = [
            e("m1", "looks", "The user likes warm colours", "user", &[true]),
            e("m2", "looks", "The user likes thin borders", "user", &[false]),
            e("m3", "writing", "The user likes short letters", "user", &[false, false]),
            e("m4", "answers", "The user wants the result first", "owner", &[]),
            e("m5", "code", "The user likes long names in code", "user", &[true, true]),
        ];
        let l: Vec<&Value> = l.iter().collect();
        // seen once: only where the message speaks of it
        assert_eq!(choose(&l, &["looks"], "Make a page for the garden", &[]), ["m4", "m1"]);
        assert_eq!(choose(&l, &["looks"], "Make a page with borders", &[]), ["m4", "m2", "m1"]);
        assert_eq!(choose(&l, &[], "How far is the moon?", &[]), ["m4"]);
        // what a chat has already is not told twice, and there is an end to it
        assert_eq!(choose(&l, &["looks"], "Make a page", &["m4".into()]), ["m1"]);
        let many: Vec<Value> = (0..30).map(|i| e(&format!("m{}", i), "looks", &format!("The user likes colour number {}", i), "user", &[true])).collect();
        assert_eq!(choose(&many.iter().collect::<Vec<_>>(), &["looks"], "Make a page", &[]).len(), LINES);
    }
    #[test]
    fn a_line_is_said_to_the_owner_as_you() {
        for (a, b) in [
            ("The user likes warm colours on their pages.", "you like warm colours on your pages"),
            ("The user dislikes neon", "you dislike neon"),
            ("The user does not want emojis", "you do not want emojis"),
            ("The user has a dark room, and they work at night", "you have a dark room, and you work at night"),
            ("Short lines", "Short lines"),
        ] {
            assert_eq!(to_you(a), b);
        }
    }
    #[test]
    fn the_answer_of_the_reader_is_read_line_by_line() {
        let t = "1 | looks | The user likes warm colours | make it warm\n- 2 | Writing | The user wants short letters | \"far too long\"\n3 | looks | The user likes x | y\nNONE\n0 | looks | a | b\n1 | cooking | a | b\n1 | looks | half";
        let l = answered(t, 2);
        assert_eq!(l.len(), 2, "{:?}", l);
        assert_eq!((l[0].0, l[0].1, l[1].0, l[1].1, l[1].3.as_str()), (0, "looks", 1, "writing", "far too long"));
        assert!(answered("NONE", 3).is_empty());
        assert_eq!(own_words("Make it warm\n> quoted\n```\ncode();\n```\nand  short"), "Make it warm and short");
        assert_eq!(asked(&[("A page".into(), "too loud".into()), (String::new(), "hi".into())]), "MESSAGE 1\n(before, they had asked: A page)\ntoo loud\n\nMESSAGE 2\nhi");
    }
}
