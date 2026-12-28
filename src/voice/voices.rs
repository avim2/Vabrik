// The voices to choose from: the small voice model's own (they come with Vabrik and run on the processor), the natural ones
// (natural.rs), voices the owner made from a description, and the robot. Without a choice Vabrik takes the best one this PC can run.
use super::natural::Where;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const ROBOT: &str = "robot";
/// (the program's name for it, what the page says, the small voice that stands in while the card is busy)
const NATURAL: [(&str, &str, &str); 4] = [
    ("US_James", "James, American", "am_michael"),
    ("US_Emma", "Emma, American", "af_heart"),
    ("UK_George", "George, British", "bm_george"),
    ("UK_Charlotte", "Charlotte, British", "bf_emma"),
];
const SMALL: &str = "am_michael";

/// a voice the owner made (state\voice\own\<id>\voice.json and voice.wav)
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mine {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub about: String,
    /// the words of the recording
    pub text: String,
    #[serde(skip)]
    pub wav: PathBuf,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Speaker {
    Ready(String),
    Mine(Mine),
}
/// who speaks: a small voice (also the stand-in of a natural one), and the natural one if that was chosen
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// None: the robot, a blend of four small voices with its effects
    pub small: Option<String>,
    pub natural: Option<Speaker>,
}
pub struct Voice {
    pub id: String,
    pub name: String,
    pub group: &'static str,
}

/// "am_michael" -> "Michael, American"
pub fn small_name(stem: &str) -> String {
    let (k, n) = stem.split_once('_').unwrap_or(("", stem));
    let mut c = n.chars();
    let n = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    format!("{}, {}", n, if k.starts_with('b') { "British" } else { "American" })
}
fn small_here(models: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(models.join("voices")).into_iter().flatten().flatten().filter_map(|f| f.file_name().to_str()?.strip_suffix(".bin").map(String::from)).filter(|s| s.contains('_')).collect();
    v.sort_by_key(|s| (s != SMALL, s.clone()));
    v
}
pub fn mine(state: &Path) -> Vec<Mine> {
    let mut v: Vec<Mine> = std::fs::read_dir(state.join("own")).into_iter().flatten().flatten().filter_map(|d| {
        let id = d.file_name().to_str().filter(|n| !n.starts_with('~'))?.to_string();
        let m: Mine = serde_json::from_str(&std::fs::read_to_string(d.path().join("voice.json")).ok()?).ok()?;
        let wav = d.path().join("voice.wav");
        wav.is_file().then_some(Mine { id, wav, ..m })
    }).collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}
/// every voice that can be chosen here, the best first
pub fn list(models: &Path, w: &Where) -> Vec<Voice> {
    let mut v = vec![];
    if w.speaks() {
        v.extend(mine(&w.state).into_iter().map(|m| Voice { id: format!("mine:{}", m.id), name: m.name, group: "Yours" }));
        v.extend(NATURAL.iter().map(|n| Voice { id: format!("natural:{}", n.0), name: n.1.into(), group: "Natural" }));
    }
    v.extend(small_here(models).into_iter().map(|s| Voice { id: format!("small:{}", s), name: small_name(&s), group: "Small" }));
    v.push(Voice { id: ROBOT.into(), name: "Robot".into(), group: "Effects" });
    v
}
/// what the owner is told where they choose a voice that needs the graphics card; None: this one takes none
pub fn cost(id: &str, models: &Path, w: &Where) -> Option<String> {
    // (measured on 27 Dec 2026; a made voice is spoken after its sample, and the part that listens to the sample takes room too)
    let gb = match (pick(id, models, w).natural?, w.file().1) {
        (Speaker::Ready(_), true) => "1.3 GB",
        (Speaker::Ready(_), false) => "2.3 GB",
        (Speaker::Mine(_), true) => "1.9 GB",
        (Speaker::Mine(_), false) => "3.3 GB",
    };
    let all = super::natural::card_total();
    let of = if all > 0 { format!("{:.0} GB", all as f64 / 1e9) } else { "memory".into() };
    Some(format!("This voice takes about {} of your graphics card's {} while it talks, and your models cannot use that then. It gives it back after 3 quiet minutes, or as soon as the card is nearly full; the small voice speaks then. The small voices never take any.", gb, of))
}
/// the voice a setting stands for. "" and a voice that is not here any more: the best one this PC has
pub fn pick(id: &str, models: &Path, w: &Where) -> Pick {
    let small = small_here(models);
    let or = |s: &str| small.iter().find(|x| *x == s).or(small.first()).cloned().unwrap_or(SMALL.into());
    let ready = |n: &(&str, &str, &str)| Pick { small: Some(or(n.2)), natural: Some(Speaker::Ready(n.0.into())) };
    if id == ROBOT {
        return Pick { small: None, natural: None };
    }
    if let Some(s) = id.strip_prefix("small:").filter(|s| small.iter().any(|x| x == s)) {
        return Pick { small: Some(s.into()), natural: None };
    }
    if w.speaks() {
        if let Some(m) = id.strip_prefix("mine:").and_then(|i| mine(&w.state).into_iter().find(|m| m.id == i)) {
            return Pick { small: Some(or(SMALL)), natural: Some(Speaker::Mine(m)) };
        }
        return ready(id.strip_prefix("natural:").and_then(|i| NATURAL.iter().find(|n| n.0 == i)).unwrap_or(&NATURAL[0]));
    }
    Pick { small: Some(or(SMALL)), natural: None }
}
/// keep a voice that was just made, under a name
pub fn keep(state: &Path, m: &Mine, name: &str) -> Result<String, String> {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(40).collect();
    if name.is_empty() {
        return Err("Give the voice a name first.".into());
    }
    let id = crate::util::rand_hex(6);
    let d = state.join("own").join(&id);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::copy(&m.wav, d.join("voice.wav")).map_err(|e| e.to_string())?;
    std::fs::write(d.join("voice.json"), serde_json::to_string_pretty(&Mine { name, ..m.clone() }).unwrap_or_default()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(state.join("own").join("~new"));
    Ok(format!("mine:{}", id))
}
/// delete one of the owner's voices
pub fn forget(state: &Path, id: &str) -> Result<(), String> {
    let id = id.strip_prefix("mine:").filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric())).ok_or("That is not a voice of yours.")?;
    std::fs::remove_dir_all(state.join("own").join(id)).map_err(|e| e.to_string())
}

/// what the natural voice reads: numbers and signs as words, and the owner's own spellings
pub fn spoken(text: &str, respell: &str) -> String {
    let mut t = super::g2p::normalize(text).split_whitespace().collect::<Vec<_>>().join(" ");
    for p in [" ,", " .", " ?", " !", " :", " ;"] {
        t = t.replace(p, &p[1..]);
    }
    for l in respell.lines() {
        if let Some((a, b)) = l.split_once('=').map(|(a, b)| (a.trim(), b.trim())).filter(|(a, b)| !a.is_empty() && !b.is_empty()) {
            t = super::replace_words(&t, a, b);
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_words() {
        assert_eq!((small_name("am_michael"), small_name("bf_emma")), ("Michael, American".into(), "Emma, British".into()));
        assert_eq!(spoken("It took 12 minutes, 100% done.", "Mythos = mith oss"), "It took twelve minutes, one hundred percent done.");
        assert_eq!(spoken("Mythos is here.", "Mythos = mith oss"), "mith oss is here.");
        assert!(forget(Path::new("x"), "mine:../y").is_err() && forget(Path::new("x"), "small:am_michael").is_err());
    }
}
