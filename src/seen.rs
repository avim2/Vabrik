// The pictures a model looked at. Its programs say "[image]" where one came back from a tool; here the very picture is kept, so that the
// owner sees in the opened step what the model saw, at the PC and on the phone. (The owner's friend, 28 Dec 2026: "can the image the
// model reads be shown? It's reviewing 3d scenes and I cant look at them unless I go to the directory".)
//
// A copy, because the file is often written again a minute later. Where the maker's program hands the picture on (Claude's, Pi) it is
// that one; where it only says that it read a file, the file is copied right then. They lie in state\seen\<chat>\, go with the chat, and
// the oldest go when there are too many. A device asks for one by its number in a chat it may see; one of a folder that stays on this PC
// is shown at the PC only.
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const KINDS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
/// one picture, and all of one chat
const LARGEST: usize = 20 << 20;
const ROOM: u64 = 150 << 20;
/// of one answer of a tool
const MOST: usize = 8;

/// what is to be kept of one step
pub enum Look {
    Data(Vec<(String, String)>),
    File(PathBuf),
}

pub fn dir(state: &Path, sid: &str) -> PathBuf {
    let s: String = sid.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(80).collect();
    state.join("seen").join(if s.is_empty() { "none".into() } else { s })
}
fn mark(call: &str) -> String {
    sha2::Sha256::digest(call.as_bytes()).iter().take(8).map(|b| format!("{:02x}", b)).collect()
}
/// the file of a call that reads a picture
pub fn file_of(tool: &str, args: &Value, cwd: &str) -> Option<PathBuf> {
    let t = tool.to_lowercase();
    if !matches!(t.as_str(), "read" | "view_file" | "view_image" | "read_file" | "look_at") {
        return None;
    }
    let p = ["file_path", "path", "AbsolutePath", "absolute_path", "file"].iter().find_map(|k| args[*k].as_str())?;
    let e = Path::new(p).extension()?.to_str()?.to_lowercase();
    KINDS.contains(&e.as_str()).then(|| resolve(Path::new(cwd), p))
}
/// the pictures in what a tool gave back
pub fn data_of(content: &Value) -> Vec<(String, String)> {
    let a = content.as_array().into_iter().flatten().filter(|b| b["type"] == json!("image"));
    a.filter_map(|b| {
        let e = match str_of(b, "mimeType") {
            "image/png" => "png",
            "image/jpeg" | "image/jpg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/bmp" => "bmp",
            _ => return None,
        };
        b["data"].as_str().filter(|d| !d.is_empty() && d.len() < LARGEST / 3 * 4).map(|d| (e.to_string(), d.to_string()))
    })
    .take(MOST)
    .collect()
}
/// "<call>-<n>-<width>x<height>.<kind>": all that is known of it is in its name
fn read_name(n: &str) -> Option<(&str, Value)> {
    let (stem, _) = n.rsplit_once('.')?;
    let mut p = stem.split('-');
    let (call, _, size) = (p.next()?, p.next()?.parse::<usize>().ok()?, p.next()?);
    let (w, h) = size.split_once('x')?;
    Some((call, json!({"id": n, "w": w.parse::<u32>().ok()?, "h": h.parse::<u32>().ok()?})))
}
fn all(d: &Path) -> Vec<String> {
    let mut l: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| read_name(n).is_some()).collect();
    l.sort();
    l
}
/// the picture of a chat that shows the most (its file is the largest): a first look at an empty page is a small one
pub fn fullest(state: &Path, sid: &str) -> Option<PathBuf> {
    let d = dir(state, sid);
    all(&d).iter().map(|n| d.join(n)).filter_map(|p| Some((std::fs::metadata(&p).ok()?.len(), p))).max().map(|x| x.1)
}
/// the last look of a chat at a page as a PC shows it (check_page: 1280 wide), not at a picture file
pub fn page(state: &Path, sid: &str) -> Option<PathBuf> {
    let d = dir(state, sid);
    let wide = |n: &String| read_name(n).is_some_and(|(_, v)| v["w"] == json!(1280));
    all(&d).iter().filter(|n| wide(n)).map(|n| d.join(n)).filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).max().map(|x| x.1)
}
/// one by its number, if it is one of this chat
pub fn path(state: &Path, sid: &str, id: &str) -> Option<PathBuf> {
    let ok = read_name(id).is_some() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.')) && !id.contains("..");
    Some(dir(state, sid).join(id)).filter(|p| ok && p.is_file())
}
fn room(d: &Path) {
    let mut l: Vec<(std::time::SystemTime, u64, PathBuf)> =
        all(d).iter().map(|n| d.join(n)).filter_map(|p| std::fs::metadata(&p).ok().and_then(|m| Some((m.modified().ok()?, m.len(), p)))).collect();
    let mut sum: u64 = l.iter().map(|x| x.1).sum();
    l.sort();
    for (_, n, p) in l {
        if sum <= ROOM {
            break;
        }
        if std::fs::remove_file(p).is_ok() {
            sum -= n;
        }
    }
}
pub(crate) fn keep(state: &Path, sid: &str, call: &str, what: Look) -> Vec<Value> {
    let l: Vec<(String, Vec<u8>)> = match what {
        Look::Data(l) => l.into_iter().filter_map(|(e, d)| Some((e, crate::prints::unbase64(&d)?))).collect(),
        Look::File(p) => {
            let small = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() as usize <= LARGEST);
            let e = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            small.then(|| std::fs::read(&p).ok()).flatten().map(|b| vec![(e, b)]).unwrap_or_default()
        }
    };
    let (d, m) = (dir(state, sid), mark(call));
    let mut out = vec![];
    for (n, (e, b)) in l.into_iter().enumerate() {
        let tmp = d.join(format!("new-{}.{}", rand_hex(6), e));
        if std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&tmp, &b)).is_err() {
            break;
        }
        // (what no reader here can open is not kept either)
        let name = crate::media::picture_size(&tmp).map(|(w, h)| format!("{}-{}-{}x{}.{}", m, n, w, h, e));
        match name.filter(|n| std::fs::rename(&tmp, d.join(n)).is_ok()).and_then(|n| read_name(&n).map(|x| x.1)) {
            Some(v) => out.push(v),
            None => _ = std::fs::remove_file(&tmp),
        }
    }
    room(&d);
    out
}
/// what an earlier look kept, on the steps of a chat's history
pub fn dress(state: &Path, sid: &str, h: &mut [Value]) {
    let l = all(&dir(state, sid));
    if l.is_empty() {
        return;
    }
    for e in h.iter_mut().filter(|e| e["role"] == json!("toolResult")) {
        let m = mark(str_of(e, "id"));
        let p: Vec<Value> = l.iter().filter_map(|n| read_name(n)).filter(|x| x.0 == m).map(|x| x.1).collect();
        if !p.is_empty() {
            e["pics"] = json!(p);
        }
    }
}

impl Shared {
    /// aside from the chat's own thread: a picture is read and written, and then the step hears of it
    pub(crate) fn seen_keep(self: &Arc<Self>, sid: String, call: String, what: Look) {
        let me = self.clone();
        std::thread::spawn(move || {
            let p = keep(&me.cfg.state_dir, &sid, &call, what);
            if !p.is_empty() {
                me.emit(json!({"t": "tool_pics", "sid": sid, "id": call, "pics": p}));
            }
        });
    }
    pub(crate) fn seen_drop(&self, sid: &str) {
        let _ = std::fs::remove_dir_all(dir(&self.cfg.state_dir, sid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // one red point
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    #[test]
    fn what_was_looked_at_is_kept_and_found_again() {
        let s = std::env::temp_dir().join(format!("vabrik-seen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&s);
        let c = json!([{"type": "text", "text": "Read it"}, {"type": "image", "mimeType": "image/png", "data": DOT}, {"type": "image", "mimeType": "text/html", "data": DOT}]);
        let l = data_of(&c);
        assert_eq!(l.len(), 1);
        let k = keep(&s, "chat-1", "toolu_01/x", Look::Data(l));
        assert_eq!((k.len(), k[0]["w"].as_u64(), k[0]["h"].as_u64()), (1, Some(1), Some(1)));
        let id = str_of(&k[0], "id").to_string();
        assert!(path(&s, "chat-1", &id).is_some() && path(&s, "chat-2", &id).is_none());
        for bad in ["", "../x-0-1x1.png", "a-0-1x1.png/../..", "C:x-0-1x1.png", "new-1.png"] {
            assert!(path(&s, "chat-1", bad).is_none(), "{}", bad);
        }
        // a file that a program only says it has read; and one that is no picture at all
        let f = s.join("Shot 1.PNG");
        std::fs::write(&f, crate::prints::unbase64(DOT).unwrap()).unwrap();
        assert_eq!(keep(&s, "chat-1", "c2", Look::File(f)).len(), 1);
        let t = s.join("t.png");
        std::fs::write(&t, "words").unwrap();
        assert!(keep(&s, "chat-1", "c3", Look::File(t)).is_empty());
        let mut h = vec![json!({"role": "toolResult", "id": "toolu_01/x"}), json!({"role": "toolResult", "id": "other"}), json!({"role": "user", "id": "c2"})];
        dress(&s, "chat-1", &mut h);
        assert!(h[0]["pics"][0]["id"] == json!(id) && h[1]["pics"].is_null() && h[2]["pics"].is_null());
        assert_eq!(all(&dir(&s, "chat-1")).len(), 2);
        let _ = std::fs::remove_dir_all(&s);
    }
    #[test]
    fn the_last_look_at_a_page_is_the_newest_wide_one() {
        let s = std::env::temp_dir().join(format!("vabrik-seen-p-{}", std::process::id()));
        let d = dir(&s, "c");
        std::fs::create_dir_all(&d).unwrap();
        assert!(page(&s, "c").is_none());
        let t = std::time::SystemTime::now();
        for (n, ago) in [("aa-0-1280x800.jpg", 40), ("bb-0-1280x2000.jpg", 20), ("cc-0-390x650.jpg", 5), ("dd-0-512x512.png", 1)] {
            std::fs::write(d.join(n), "x").unwrap();
            let f = std::fs::File::options().write(true).open(d.join(n)).unwrap();
            f.set_modified(t - std::time::Duration::from_secs(ago)).unwrap();
        }
        assert!(page(&s, "c").unwrap().ends_with("bb-0-1280x2000.jpg"));
        let _ = std::fs::remove_dir_all(&s);
    }
    #[test]
    fn only_a_look_at_a_picture_counts() {
        assert!(file_of("Read", &json!({"file_path": "out/Sheet.PNG"}), "/w").is_some_and(|p| p.ends_with("Sheet.PNG") && p.is_absolute() || cfg!(windows)));
        assert!(file_of("view_file", &json!({"AbsolutePath": "a.webp"}), ".").is_some());
        assert!(file_of("read", &json!({"path": "a.rs"}), ".").is_none() && file_of("write", &json!({"path": "a.png"}), ".").is_none() && file_of("bash", &json!({"command": "x.png"}), ".").is_none());
    }
}
