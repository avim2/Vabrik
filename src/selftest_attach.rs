// Files that go along with a message (attach.rs, media.rs): every kind of file is read, each kind of model gets what it can
// take (the fake local model, and the stand-in Claude, Codex and Gemini programs), Vabrik's check sees what leaves, a chat
// opens its own files without a card and nobody else's, files of the private folders stay in chats of those folders, and
// the files go with a deleted chat. Nothing is sent anywhere; no speech is recognized here (selftest_voice.rs does that).
use super::arch_t::{runs_log, turn, turn_with};
use super::{Ev, T};
use crate::attach::{self, Give};
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::media;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// a PDF with one line of text on each page
pub(super) fn pdf(lines: &[&str]) -> Vec<u8> {
    let n = lines.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    let mut objs = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n), "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into()];
    for (i, l) in lines.iter().enumerate() {
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + i * 2));
        let s = format!("BT /F1 24 Tf 72 700 Td ({}) Tj ET", l);
        objs.push(format!("<< /Length {} >>\nstream\n{}\nendstream", s.len(), s));
    }
    let mut out = "%PDF-1.4\n".to_string();
    let mut at = vec![];
    for (i, o) in objs.iter().enumerate() {
        at.push(out.len());
        out.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, o));
    }
    let x = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
    at.iter().for_each(|a| out.push_str(&format!("{:010} 00000 n \n", a)));
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, x));
    out.into_bytes()
}
/// an Office file: a zip archive with these parts in it
fn zip(dir: &Path, name: &str, parts: &[(&str, &str)]) -> PathBuf {
    let d = dir.join(format!("{}-parts", name));
    for (p, t) in parts {
        let f = d.join(p);
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&d));
        let _ = std::fs::write(f, t);
    }
    let z = dir.join(format!("{}.zip", name));
    crate::os::packed(&z, &d, &parts.iter().map(|p| p.0.to_string()).collect::<Vec<_>>());
    let to = dir.join(name);
    let _ = std::fs::rename(&z, &to);
    to
}
/// a white picture with these words in it, in big letters
pub(super) fn draw(to: &Path, words: &str, w: u32, h: u32) {
    crate::os::draw(to, words, w, h);
}
fn lines(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn cards(evs: &[Value]) -> usize {
    evs.iter().filter(|v| v["t"] == json!("approval")).count()
}

pub fn attach_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("attach");
    let (ws, src) = (ab.join("ws"), ab.join("files"));
    let forced = ws.join("h1like").join("programs");
    let (chome, ahome) = (ab.join("codex-home"), ab.join("agy-home"));
    for d in [&ab.join("cards"), &ws.join("claude"), &ws.join("codex"), &ws.join("gemini"), &forced.join("prog1"), &src, &chome, &ahome, &ab.join("claude-config")] {
        let _ = std::fs::create_dir_all(d);
    }
    let test = crate::util::desk_dir(llm).join("test");
    let logs = [("FAKE_CLAUDE_LOG", ab.join("claude.jsonl")), ("FAKE_CODEX_LOG", ab.join("codex.jsonl")), ("FAKE_AGY_LOG", ab.join("agy.jsonl")), ("FAKE_AGY_HOME", ahome.clone())];
    unsafe { logs.iter().for_each(|(k, v)| std::env::set_var(k, v)) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "default-ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config"), ("QD_CODEX_HOME", "codex-home")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    for (k, f) in [("QD_CLAUDE_BIN", "fake-claude.mjs"), ("QD_CODEX_BIN", "fake-codex.mjs"), ("QD_AGY_BIN", "fake-agy.mjs")] {
        over.insert(k, test.join(f).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced.to_string_lossy().into());
    // two cards for the fake local model: one that sees pictures, one that does not
    let mut card: Value = super::fake_card(llm);
    for (id, sees) in [("blind", false), ("seeing", true)] {
        card["id"] = json!(id);
        card["label"] = json!(format!("Fake {}", id));
        card["api"]["pictures"] = json!(sees);
        let _ = std::fs::write(ab.join("cards").join(format!("{}.json", id)), card.to_string());
    }
    for f in [ab.join("claude-config"), chome.clone()] {
        let _ = std::fs::write(f.join("fake-signed-in"), "test");
    }
    let _ = std::fs::write(ahome.join("signed-in"), "x");
    let cfg = Config::load(&|k| over.get(k).cloned());
    for d in ["claude", "codex", "gemini"] {
        let r = ws.join(d);
        let _ = std::fs::write(r.join("inside.txt"), "inside\n");
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
            let _ = git(&cfg, a, &r);
        }
    }
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab, base)));
    if res.is_err() {
        t.check("attachments end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    unsafe { logs.iter().for_each(|(k, _)| std::env::remove_var(k)) };
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path, base: &Path) {
    let (ws, src) = (ab.join("ws"), ab.join("files"));
    let forced = ws.join("h1like").join("programs").join("prog1");
    let take = |p: &Path| attach::take(cfg, p, false, &|_| {});
    let text = |v: &Value| std::fs::read_to_string(str_of(v, "text")).unwrap_or_default();
    let id = |v: &Value| str_of(v, "id").to_string();

    // ================================================================ A. what is in a file
    let w = |n: &str, b: &[u8]| {
        let p = src.join(n);
        let _ = std::fs::write(&p, b);
        p
    };
    let note = take(&w("note.txt", b"NOTE-WORD-17 a small file\n")).unwrap_or_default();
    let long: String = (0..4000).map(|i| format!("line {:05} of it\n", i)).collect();
    let big = take(&w("big.log", long.as_bytes())).unwrap_or_default();
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("caf\u{e9} 42".encode_utf16().flat_map(|c| c.to_le_bytes())).collect();
    let utf16 = take(&w("wide.txt", &wide)).unwrap_or_default();
    t.check(
        "files: a text is taken as it is, and one in another alphabet is written again for the models",
        note["kind"] == json!("text") && note["chars"] == json!(26) && big["chars"] == json!(long.len()) && text(&utf16) == "caf\u{e9} 42" && PathBuf::from(str_of(&note, "path")).starts_with(attach::dir(cfg)),
        format!("{} {} {}", note, big["chars"], utf16),
    );
    let pages = take(&w("two.pdf", &pdf(&["First page ALPHA-31", "Second page BETA-32"]))).unwrap_or_default();
    t.check("files: a PDF's pages are counted and its text is taken out", pages["kind"] == json!("pdf") && pages["pages"] == json!(2) && text(&pages).contains("ALPHA-31") && text(&pages).contains("BETA-32"), format!("{} {}", pages, text(&pages)));
    let word = take(&zip(&src, "letter.docx", &[("word/document.xml", "<w:document><w:body><w:p><w:r><w:t>Dear GAMMA &amp; Co</w:t></w:r></w:p><w:p><w:r><w:t>Bye</w:t></w:r></w:p></w:body></w:document>")])).unwrap_or_default();
    let xl = take(&zip(&src, "sums.xlsx", &[
        ("xl/sharedStrings.xml", "<sst><si><t>Item</t></si><si><t>DELTA</t></si></sst>"),
        ("xl/worksheets/sheet1.xml", "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row><row r=\"2\"><c r=\"A2\" t=\"s\"><v>1</v></c><c r=\"C2\"><v>12.5</v></c></row></sheetData></worksheet>"),
    ])).unwrap_or_default();
    let ppt = take(&zip(&src, "talk.pptx", &[("ppt/slides/slide1.xml", "<p:sld><a:p><a:r><a:t>EPSILON</a:t></a:r></a:p></p:sld>"), ("ppt/slides/slide2.xml", "<p:sld><a:p><a:r><a:t>ZETA</a:t></a:r></a:p></p:sld>")])).unwrap_or_default();
    t.check(
        "files: the text of Word, Excel and PowerPoint files is taken out, cells in their columns, slides in order",
        text(&word) == "Dear GAMMA & Co\nBye" && text(&xl).contains("DELTA\t\t12.5") && text(&ppt).find("EPSILON").zip(text(&ppt).find("ZETA")).is_some_and(|(a, b)| a < b),
        format!("{:?} {:?} {:?}", text(&word), text(&xl), text(&ppt)),
    );
    // a picture with words in it, bigger than any model takes
    let shot = src.join("screen.png");
    draw(&shot, "Invoice 4711 total", 3000, 1000);
    let pic = take(&shot).unwrap_or_default();
    t.check(
        "files: a picture is measured, made small for the window, and the words in it are read on this PC",
        pic["kind"] == json!("picture") && pic["w"] == json!(3000) && pic["h"] == json!(1000) && Path::new(str_of(&pic, "small")).is_file() && text(&pic).contains("4711"),
        format!("{} {:?}", pic, text(&pic)),
    );
    let film = src.join("film.mp4");
    let quiet = vec![0f32; 48000 * 4];
    let made = media::test_video(&film, 4, &quiet, 48000);
    let clip = take(&film).unwrap_or_default();
    let stills = clip["stills"].as_array().cloned().unwrap_or_default();
    let col = |i: usize| -> [u8; 3] {
        stills.get(i).and_then(|s| media::picture(Path::new(str_of(s, "path")), 64).ok()).map(|(p, ..)| [0, 1, 2].map(|k| p.rgba[((p.h / 2 * p.w + p.w / 2) * 4) as usize + k])).unwrap_or([7; 3])
    };
    let reds = |c: [u8; 3]| c[0] > 180 && c[1] < 90 && c[2] < 90;
    let blues = |c: [u8; 3]| c[2] > 180 && c[0] < 90 && c[1] < 90;
    t.check(
        "files: a video gives still pictures from its whole length, in order, with their times",
        made.is_ok() && clip["kind"] == json!("video") && (4..=5).contains(&stills.len()) && reds(col(0)) && blues(col(2)) && stills.windows(2).all(|w| w[0]["at"].as_f64() < w[1]["at"].as_f64()) && stills.last().and_then(|s| s["at"].as_f64()).is_some_and(|a| a > 3.0) && clip["secs"].as_f64().is_some_and(|s| (3.5..4.6).contains(&s)),
        format!("{:?} {} {:?} {:?}", made, clip, col(0), col(2)),
    );
    let odd = take(&w("thing.bin", &[0, 1, 2, 3, 0, 200])).unwrap_or_default();
    let dir_no = take(&src);
    t.check("files: a kind nobody reads is still taken, a folder is not, and says what to do", odd["kind"] == json!("other") && dir_no.as_ref().is_err_and(|e| e.contains("is a folder")), format!("{} {:?}", odd, dir_no));

    // ================================================================ B. what each kind of model gets
    let model = |p: &str, ctx: u64| json!({"provider": p, "label": p, "api": {"contextWindow": ctx}});
    let all = [note.clone(), pages.clone(), pic.clone(), clip.clone()];
    let gives = |c: &attach::Can| attach::plan(&all, c).into_iter().map(|x| x.0).collect::<Vec<_>>();
    let claude = attach::can(Some(&model("claude", 1_000_000)), true);
    let small = attach::can(Some(&model("claude", 200_000)), true);
    let codex = attach::can(Some(&model("codex", 400_000)), true);
    let gemini = attach::can(Some(&model("gemini", 1_000_000)), true);
    let local = attach::can(Some(&json!({"label": "Local", "server": {"model": "x.gguf"}, "api": {"contextWindow": 131072}})), true);
    let eyes = attach::can(Some(&json!({"label": "Local", "server": {"model": "x.gguf", "mmproj": "eyes.gguf"}, "api": {"contextWindow": 131072}})), true);
    use Give::*;
    t.check(
        "limits: Claude gets the picture, the PDF and the video's pictures; Codex the pictures; Gemini opens pictures itself; a local model without eyes the texts; a local model with its picture part the pictures",
        gives(&claude) == [Text, Pdf, Picture, Video] && gives(&codex) == [Text, Text, Picture, Video] && gives(&gemini) == [Text, Text, Look, Look] && gives(&local) == [Text, Text, Text, Name] && gives(&eyes) == [Text, Text, Picture, Video],
        format!("{:?} {:?} {:?} {:?} {:?}", gives(&claude), gives(&codex), gives(&gemini), gives(&local), gives(&eyes)),
    );
    let mut fat = pages.clone();
    fat["pages"] = json!(250);
    let many = vec![pic.clone(); 101];
    let (p1, p2) = (attach::plan(std::slice::from_ref(&fat), &small), attach::plan(std::slice::from_ref(&fat), &claude));
    let l = attach::plan(&many, &small);
    t.check(
        "limits: 250 pages go as a PDF to the big window and as text to the small one, the 101st picture as text, each with its reason",
        p1[0].0 == Text && p1[0].1.contains("takes 100 pages") && !p1[0].2 && p2[0].0 == Pdf && l[99].0 == Picture && l[100].0 == Text && l[100].1.contains("takes 100 pictures"),
        format!("{:?} {:?} {:?}", p1, p2, l[100]),
    );
    let blind = attach::can(Some(&json!({"label": "Research", "api": {"contextWindow": 32768}})), false);
    let (m1, _) = attach::compose("q", std::slice::from_ref(&big), &blind).unwrap_or_default();
    let (m2, _) = attach::compose("q", std::slice::from_ref(&big), &local).unwrap_or_default();
    t.check(
        "limits: a long text is named by its place where the model can open it, and cut (and said to be) where it cannot, to a third of a small window",
        m2.contains(str_of(&big, "path")) && !m2.contains("line 00001") && m1.contains("line 00001") && m1.contains("(cut here:") && !m1.contains(str_of(&big, "path")) && m1.len() < 41_000,
        format!("{} {}", m1.len(), m2),
    );
    let mut heavy = pages.clone();
    let hf = w("heavy.pdf", &vec![b'%'; 95_000_000]);
    heavy["path"] = json!(hf.to_string_lossy());
    let e = attach::compose("q", &[heavy], &claude);
    let _ = std::fs::remove_file(hf);
    t.check("limits: more than one message of Claude's may weigh is refused with the numbers, before anything is sent", e.as_ref().is_err_and(|e| e.contains("95.0 MB") && e.contains("90.0 MB")), format!("{:?}", e.map(|x| x.0.len())));

    // ================================================================ C. a local model (Pi)
    let reqs = |from: usize| lines(&base.join("fake").join("requests.jsonl")).into_iter().skip(from).collect::<Vec<Value>>();
    let seen = |r: &[Value]| -> (String, usize) {
        let parts: Vec<Value> = r.last().and_then(|r| r["messages"].as_array()?.iter().rev().find(|m| m["role"] == json!("user")).cloned()).map(|m| if let Some(s) = m["content"].as_str() { vec![json!({"type": "text", "text": s})] } else { m["content"].as_array().cloned().unwrap_or_default() }).unwrap_or_default();
        let t = parts.iter().map(|p| str_of(p, "text")).collect::<Vec<_>>().join("\n");
        (t, parts.iter().filter(|p| str_of(&p["image_url"], "url").starts_with("data:image/png;base64,iVBOR")).count())
    };
    let _ = std::fs::write(ab.join("qwen-mode.on"), "");
    let s0 = reqs(0).len();
    let r = be.start_model("seeing");
    super::wait_until(8000, || be.lock().model.phase == "ready");
    let s = be.session_new(Some(&ws.join("claude").to_string_lossy()), None).unwrap_or_default();
    let sid = id(&s);
    let ids = [id(&note), id(&pic)];
    let (ok, evs) = turn_with(be, ev, &sid, "What is on it?", &ids, 60000);
    let (txt, n) = seen(&reqs(s0));
    t.check("local: a model with eyes gets the picture itself beside the words, and the small text in the message", ok && n == 1 && txt.starts_with("What is on it?") && txt.contains("NOTE-WORD-17") && !txt.contains("You cannot see"), format!("{:?} {} {} {}", r, ok, n, txt));
    let u = evs.iter().find(|v| v["t"] == json!("user")).cloned().unwrap_or_default();
    let title = be.list_sessions().iter().find(|r| id(r) == sid).map(|r| str_of(r, "title").to_string()).unwrap_or_default();
    let told = attach::told(&u);
    t.check(
        "the conversation shows the owner's words and the files, the chat is named after the words, and the phone reads the names",
        u["text"] == json!("What is on it?") && u["files"].as_array().is_some_and(|f| f.len() == 2 && f[1]["name"] == json!("screen.png")) && title.starts_with("What is on it?") && str_of(&told, "text").ends_with("Attached: note.txt, screen.png"),
        format!("{} {:?} {}", u, title, told["text"]),
    );
    let hits = be.search("NOTE-WORD-17", "all", None, true).unwrap_or_default();
    t.check("search: what stands in an attached file is not taken for the owner's words", hits["hits"].as_array().is_some_and(|h| h.is_empty()), hits.to_string().chars().take(300).collect::<String>());
    let _ = be.session_abort(&sid);
    be.stop_model();
    super::wait_until(8000, || !be.lock().running());
    let _ = be.start_model("blind");
    super::wait_until(8000, || be.lock().model.phase == "ready");
    let s1 = reqs(0).len();
    let s = be.session_new(Some(&ws.join("claude").to_string_lossy()), None).unwrap_or_default();
    let sid2 = id(&s);
    // (files alone are a message too)
    let (ok, evs) = turn_with(be, ev, &sid2, "", &[id(&pic)], 60000);
    let (txt, n) = seen(&reqs(s1));
    let title = be.list_sessions().iter().find(|r| id(r) == sid2).map(|r| str_of(r, "title").to_string()).unwrap_or_default();
    t.check("local: a model without eyes gets the words read from the picture, and is told so; files alone are a message, named after them", ok && n == 0 && txt.contains("You cannot see this picture") && txt.contains("4711") && title == "screen.png", format!("{} {} {:?} {}", ok, n, title, txt));
    drop(evs);
    let bad = be.session_prompt_with(&sid2, "x", &["0123456789ab".into()]);
    t.check("a file that is gone is refused, and nothing is sent", bad.as_ref().is_err_and(|e| e.contains("no longer there")), format!("{:?}", bad));

    // ================================================================ D. the three companies' programs
    let cloud = json!({"mode": "cloud-ok", "providers": ["claude", "codex", "gemini"]});
    be.claude_check();
    be.codex_check();
    be.gemini_check();
    let chat = |t: &mut T, name: &str, folder: &str, m: Value| -> String {
        let p = be.project_create(name, &ws.join(folder).to_string_lossy(), &m, Some(&cloud));
        let s = p.as_ref().map_err(|e| e.clone()).and_then(|p| be.project_session_new(str_of(p, "id")));
        t.check(&format!("(setup) a chat with {}", name), s.is_ok(), format!("{:?} {:?}", p.as_ref().map(|p| p["id"].clone()), s));
        s.map(|s| str_of(&s, "id").to_string()).unwrap_or_default()
    };
    let foreign = take(&w("other.txt", b"FOREIGN-88\n")).unwrap_or_default();
    // ---- Claude
    let sid = chat(t, "Claude", "claude", json!({"provider": "claude", "id": "claude-opus-5-5"}));
    let (ok, evs) = turn_with(be, ev, &sid, "@say seen", &[id(&pic), id(&pages), id(&note)], 60000);
    let log = |n: &str| lines(&ab.join(n));
    let p = log("claude.jsonl.prompts").last().cloned().unwrap_or_default();
    let kinds: Vec<(String, String)> = p["blocks"].as_array().into_iter().flatten().map(|b| (str_of(b, "type").into(), str_of(b, "media").into())).collect();
    let args = runs_log(&ab.join("claude.jsonl")).last().map(|r| r["argv"].to_string()).unwrap_or_default();
    t.check(
        "Claude: the picture and the PDF go as themselves, in the order the message names them, the small text in the message",
        ok && kinds == [("image".into(), "image/png".into()), ("document".into(), "application/pdf".into())] && args.contains("\"--input-format\",\"stream-json\"") && str_of(&p, "prompt").contains("NOTE-WORD-17") && str_of(&p, "prompt").contains("(number 1)"),
        format!("{} {:?} {}", ok, kinds, args),
    );
    let sent = attach::dir(cfg).join(id(&pic)).join("for-2576.png");
    let size = media::picture(&sent, 9999).map(|x| (x.1, x.2)).unwrap_or_default();
    t.check("Claude: a picture bigger than it takes is made smaller first", size == (2576, 859), format!("{:?} {}", size, sent.display()));
    let (_, evs2) = turn(be, ev, &sid, &format!("@readask {}", str_of(&note, "path")), 60000);
    let (_, evs3) = turn(be, ev, &sid, &format!("@readask {}", str_of(&foreign, "path")), 60000);
    t.check(
        "a film is never opened, what was made from it is",
        !attach::mine(cfg, &[id(&clip)], "read", &json!({"path": clip["path"]}), &ws.to_string_lossy()) && attach::mine(cfg, &[id(&clip)], "read", &json!({"path": stills[0]["path"]}), &ws.to_string_lossy()),
        "",
    );
    t.check("a chat opens the files that were attached to it without a card; a file of another chat asks", cards(&evs2) == 0 && cards(&evs3) == 1 && cards(&evs) == 0, format!("{} {}", cards(&evs2), cards(&evs3)));
    let args = runs_log(&ab.join("claude.jsonl")).last().map(|r| r["argv"].to_string()).unwrap_or_default();
    let p = log("claude.jsonl.prompts").last().cloned().unwrap_or_default();
    let words = str_of(&p, "prompt").contains("@readask") && p["blocks"].as_array().is_none_or(|b| b.is_empty());
    t.check("Claude: a message of words alone has no file in it, and its input stays open for what the owner writes meanwhile", words && args.contains("\"--replay-user-messages\""), format!("{} {}", p, args));
    // a secret in an attached text stops the send like one in the message
    let key = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5");
    // (in a text, which stands in the message, and in a PDF, which goes as it is)
    let in_text = take(&w("config.txt", format!("token = {}\n", key).as_bytes())).unwrap_or_default();
    let in_pdf = take(&w("config.pdf", &pdf(&[&format!("token = {}", key)]))).unwrap_or_default();
    for leak in [&in_text, &in_pdf] {
    let before = log("claude.jsonl.prompts").len();
    let m = ev.mark();
    let _ = be.session_prompt_with(&sid, "@say with the config", &[id(leak)]);
    let c = ev.wait(30000, |v| v["t"] == json!("approval"));
    let is = c.as_ref().is_some_and(|c| c["tool"] == json!("secrets") && !c.to_string().contains(&key));
    if let Some(c) = &c {
        let _ = be.session_approval(str_of(c, "sid"), str_of(c, "reqId"), false);
    }
    ev.wait(30000, |v| v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(false));
    t.check(&format!("the secrets scan reads attached files: a key in {} stops the message, and Keep blocked sends nothing", str_of(leak, "name")), is && log("claude.jsonl.prompts").len() == before, format!("{:?} {}", c, ev.since(m).len()));
    }
    // ---- after a restart of the chat the files are still its own
    let lid = be.lock().by_sid.get(&sid).copied();
    if let Some(l) = lid {
        crate::core::close_live(&mut be.lock(), l);
    }
    let o = be.session_open(&sid, None).unwrap_or_default();
    let h = o["history"].as_array().and_then(|h| h.iter().find(|m| m["role"] == json!("user")).cloned()).unwrap_or_default();
    let (_, evs2) = turn(be, ev, &sid, &format!("@readask {}", str_of(&note, "path")), 60000);
    t.check("a chat that is opened again shows its files and may still open them", h["files"].as_array().is_some_and(|f| f.len() == 3) && h["text"] == json!("@say seen") && cards(&evs2) == 0, format!("{} {}", h, cards(&evs2)));
    // ---- Codex
    let sid = chat(t, "Codex", "codex", json!({"provider": "codex", "id": "gpt-6.3-astra"}));
    let (ok, evs) = turn_with(be, ev, &sid, &format!("@call read {}", json!({"path": str_of(&pages, "path")})), &[id(&pic), id(&pages)], 60000);
    let start = log("codex.jsonl.rpc").into_iter().map(|v| v["m"].clone()).filter(|m| m["method"] == json!("turn/start")).last().unwrap_or_default();
    let input = start["params"]["input"].as_array().cloned().unwrap_or_default();
    t.check(
        "Codex: the picture goes along by its place, the PDF as text; it opens its own file without a card",
        ok && input.len() == 2 && input[1]["type"] == json!("localImage") && str_of(&input[1], "path").ends_with("for-2048.png") && str_of(&input[0], "text").contains("ALPHA-31") && cards(&evs) == 0,
        format!("{} {} {}", ok, cards(&evs), start.to_string().chars().take(900).collect::<String>()),
    );
    // ---- Gemini
    let sid = chat(t, "Gemini", "gemini", json!({"provider": "gemini", "id": "gemini-4-neon-high"}));
    let own = attach::dir(cfg);
    let (still, small) = (str_of(&stills[1], "path").to_string(), own.join(id(&pic)).join("for-2048.png"));
    let ask: Vec<String> = [str_of(&note, "path"), &small.to_string_lossy(), &still, str_of(&foreign, "path"), str_of(&clip, "path")].iter().map(|p| format!("@read {}", p)).collect();
    let (ok, evs) = turn_with(be, ev, &sid, &ask.join("\n"), &[id(&pic), id(&note), id(&clip)], 60000);
    let said: String = evs.iter().filter(|v| v["t"] == json!("delta") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect();
    let no = said.matches("read refused").count();
    t.check("Gemini: the gate lets it open what was attached to its chat, pictures of a video too; not the video itself, and nothing else outside its folder", ok && said.contains("NOTE-WORD-17") && no == 2 && !said.contains("FOREIGN-88"), format!("{} {} {}", ok, no, said.chars().filter(|c| !c.is_control()).take(1500).collect::<String>()));

    // (one model, four efforts: what is chosen in the middle of a chat holds from the next message on)
    let started = || -> Vec<String> { log("agy.jsonl").iter().filter_map(|l| l["argv"].as_array().and_then(|a| a.iter().position(|x| x == &json!("--model")).map(|i| a[i + 1].as_str().unwrap_or("").to_string()))).collect() };
    let rows: Vec<Value> = be.catalogue().iter().filter(|r| r["provider"] == json!("gemini")).cloned().collect();
    let first = started().last().cloned().unwrap_or_default();
    let less = be.chat_set(&sid, None, Some("low"), None);
    let (ok1, _) = turn_with(be, ev, &sid, "hello", &[], 60000);
    let low = started().last().cloned().unwrap_or_default();
    let set = be.chat_set(&sid, None, Some("xhigh"), None);
    let (ok2, _) = turn_with(be, ev, &sid, "hello again", &[], 60000);
    let most = started().last().cloned().unwrap_or_default();
    t.check(
        "Gemini: one model with four efforts; each message goes to the model with the chat's effort, also after a change in the middle",
        rows.len() == 1 && rows[0]["levels"] == json!(["low", "medium", "high", "xhigh"]) && first == "gemini-4-neon-high" && less.is_ok() && ok1 && low == "gemini-4-neon-low" && set.is_ok() && ok2 && most == "gemini-4-neon-xhigh",
        format!("{} {} {} {} {} {} {:?}", json!(rows), first, ok1, low, ok2, most, set.map(|v| v["thinking"].clone())),
    );

    // ================================================================ E. what stays, and what goes
    let hush = forced.join("notes.txt");
    let _ = std::fs::write(&hush, "PRIVATE-55\n");
    let held = take(&hush).unwrap_or_default();
    let before = log("claude.jsonl.prompts").len();
    let free = be.session_prompt_with(&sid2, "x", &[id(&held)]);
    let own = be.attach_take(&[id(&held)], &forced.to_string_lossy());
    // (this one holds the folder that stays here, so it stays here itself)
    let out = be.attach_take(&[id(&held)], &ws.to_string_lossy());
    let far = be.attach_take(&[id(&held)], &ws.join("claude").to_string_lossy());
    t.check(
        "a file from a folder that stays on this PC goes only into a chat that stays here itself, not into one beside it",
        held["stays"] == json!(true) && note["stays"] == json!(false) && free.as_ref().is_err_and(|e| e.contains("stays on this PC")) && own.is_ok() && out.is_ok() && far.is_err() && log("claude.jsonl.prompts").len() == before,
        format!("{:?} {:?} {:?} {:?} {}", free, own.map(|o| o.len()), out.map(|o| o.len()), far.map(|o| o.len()), held),
    );
    let there = |v: &Value| attach::dir(cfg).join(id(v)).exists();
    let had = there(&pic);
    attach::sweep(cfg, &json!({}));
    let kept = there(&pic) && there(&foreign);
    attach::drop_one(cfg, &id(&foreign));
    attach::drop_one(cfg, &id(&pic));
    t.check("a file taken off a message is deleted, one that was sent is not, and one of today is not swept away", had && kept && !there(&foreign) && there(&pic), "");
    // (the same picture went into other chats too: it goes with the last of them)
    let has = |r: &Value| std::fs::read_to_string(str_of(r, "file")).is_ok_and(|t| t.contains(&id(&pic)));
    let _ = be.session_delete(&sid2, true);
    let others: Vec<Value> = be.list_sessions().into_iter().filter(|r| has(r)).collect();
    let stays = there(&pic);
    for r in &others {
        let _ = be.session_delete(&id(r), true);
    }
    t.check("the files of a deleted chat go with it, once no other chat has them", !others.is_empty() && stays && !there(&pic), format!("{} {}", others.len(), stays));
}

/// Files in chain mode (chain.rs) with the stand-in chain program (test\fake-qchain.mjs), which writes down what it is asked.
/// That the program shows them to the model in the planning, the steps and the review is checked by test\qchain_test.py
pub fn chain_files(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let cb = base.join("chain-files");
    let forced = cb.join("ws").join("h1like").join("programs");
    let (proj, held, src) = (cb.join("ws").join("proj"), forced.join("prog1"), cb.join("files"));
    for d in [&proj.join("src"), &held.join("src"), &src, &cb.join("cards")] {
        let _ = std::fs::create_dir_all(d);
    }
    for d in [&proj, &held] {
        let _ = std::fs::write(d.join("qchain.json"), r#"{"test_cmd":"node test/smoke.mjs","test_files":["test/smoke.mjs"]}"#);
        let _ = std::fs::write(d.join("src").join("a.txt"), "alpha\n");
        let _ = std::fs::write(d.join("src").join("old.txt"), "old\n");
    }
    let mut card: Value = super::fake_card(llm);
    for (id, sees) in [("blind", false), ("seeing", true)] {
        card["id"] = json!(id);
        card["label"] = json!(format!("Fake {}", id));
        card["api"]["pictures"] = json!(sees);
        let _ = std::fs::write(cb.join("cards").join(format!("{}.json", id)), card.to_string());
    }
    let log = cb.join("asked.jsonl");
    unsafe { std::env::set_var("QD_STUB_LOG", &log) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "default-ws"), ("QD_QWEN_FLAG", "qwen-mode.on")] {
        over.insert(k, cb.join(d).to_string_lossy().into());
    }
    over.insert("QD_CHAIN_CMD", desk_dir(llm).join(crate::os::rel(r"test\fake-qchain.mjs")).to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced.to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, _rx) = Shared::new(cfg.clone());
    be.start_timers();

    let id = |v: &Value| str_of(v, "id").to_string();
    let take = |p: &Path| attach::take(&cfg, p, false, &|_| {}).unwrap_or_default();
    let w = |p: PathBuf, s: &str| {
        let _ = std::fs::write(&p, s);
        p
    };
    let there = |v: &Value| attach::dir(&cfg).join(id(v)).is_dir();
    let sent = |v: &Value| attach::dir(&cfg).join(id(v)).join("sent").is_file();
    let asked = |mode: &str| lines(&log).into_iter().filter(|x| x["mode"] == json!(mode)).last().unwrap_or_default();
    let wait = |be: &Backend, c: &str, st: &str| {
        super::wait_until(25000, || be.chain_full(c).is_ok_and(|r| r["state"] == json!(st)));
        be.chain_full(c).unwrap_or_default()
    };
    let up = |card: &str| {
        be.stop_model();
        let _ = be.start_model(card);
        super::wait_until(15000, || be.model_view()["phase"] == json!("ready") && be.model_view()["cardId"] == json!(card))
    };
    let (ps, hs) = (proj.to_string_lossy().into_owned(), held.to_string_lossy().into_owned());

    // a long text, a picture with words in it, and a text from a folder that stays on this PC
    let long: String = (0..2000).map(|i| format!("line {:05} of \"it\"\n", i)).collect::<String>() + "LAST-WORD-88\n";
    let notes = take(&w(src.join("notes.txt"), "NOTE-WORD-17 a small file\n"));
    let big = take(&w(src.join("big.log"), &long));
    draw(&src.join("screen.png"), "Invoice 4711 total", 3000, 1000);
    let pic = take(&src.join("screen.png"));
    let hush = take(&w(held.join("hush.txt"), "PRIVATE-55\n"));
    let ready = up("blind");

    // ---- what is refused leaves nothing behind
    let all = [id(&notes), id(&big), id(&pic)];
    let n0 = lines(&log).len();
    let out = be.chain_plan(Some(&ps), "do it", &[id(&hush)]);
    let gone = be.chain_plan(Some(&ps), "do it", &["0123456789ab".into()]);
    let path = be.chain_plan(Some(&ps), "do it", &[r"..\..\cards".into()]);
    let left = std::fs::read_dir(cfg.sessions_dir.join("chains")).map(|d| d.count()).unwrap_or(0);
    t.check(
        "chain files: one from a folder that stays on this PC, an unknown one and a path are refused in words, and nothing starts",
        ready && out.as_ref().is_err_and(|e| e.contains("stays on this PC")) && [&gone, &path].iter().all(|r| r.as_ref().is_err_and(|e| e.contains("no longer there"))) && lines(&log).len() == n0 && left == 0 && !sent(&hush) && be.list_sessions().is_empty(),
        format!("{} {:?} {:?} {:?} {}", ready, out, gone, path, left),
    );
    let words = "w".repeat(7_990);
    let over8 = be.chain_plan(Some(&ps), &format!("{}{}", words, "x".repeat(11)), &all);
    let c1 = be.chain_plan(Some(&ps), &words, &all).map(|v| id(&v)).unwrap_or_default();
    let r1 = wait(&be, &c1, "plan_ready");
    let a = asked("plan");
    let q = str_of(&a, "request").to_string();
    t.check(
        "chain files: the limit of 8,000 characters counts the owner's words, not the files",
        over8.is_err_and(|e| e.contains("8000")) && r1["state"] == json!("plan_ready") && q.chars().count() > 30_000,
        format!("{} {}", r1["state"], q.chars().count()),
    );
    t.check(
        "chain files: the text of the files goes in whole, as far as there is room, and a long request stays off the command line",
        q.starts_with(&words) && q.contains("NOTE-WORD-17") && q.contains("line 00900 of \"it\"") && !q.contains("LAST-WORD-88") && q.contains("(cut here: 24,000 of") && q.ends_with("</attached>") && a["args"].to_string().len() < 3000,
        format!("{} letters, {}", q.chars().count(), a["args"]),
    );
    let f = r1["files"].as_array().cloned().unwrap_or_default();
    t.check(
        "chain files: a model that cannot see gets the words in the picture, and no picture",
        q.contains("You cannot see this picture. The text in it, read by a program:\nInvoice 4711") && a["pictures"] == json!([]),
        format!("{}", a["pictures"]),
    );
    t.check(
        "chain files: the chain keeps its files, each with what the model gets of it; the owner's words stay as typed",
        str_of(&r1, "request") == words && f.len() == 3 && str_of(&f[0], "say").contains("gets it with the message") && f[0]["good"] == json!(true) && str_of(&f[1], "say").contains("it cannot open files here") && str_of(&f[2], "say").contains("cannot see pictures") && [&notes, &big, &pic].iter().all(|x| sent(x)),
        format!("{:?}", f),
    );

    // ---- a model with eyes, and an instruction more
    let ready = up("seeing");
    let _ = be.chain_replan(&c1, "keep it small");
    super::wait_until(10000, || lines(&log).iter().filter(|x| x["mode"] == json!("plan")).count() >= 2);
    let r2 = wait(&be, &c1, "plan_ready");
    let a = asked("plan");
    let (q, p) = (str_of(&a, "request").to_string(), a["pictures"].as_array().cloned().unwrap_or_default());
    t.check(
        "chain files: planned again, the files are still there; a model that sees pictures gets the picture itself, small enough for it",
        ready && q.starts_with(&format!("{}\n\nAdditional instruction: keep it small\n\n<attached files=", words)) && q.contains("NOTE-WORD-17") && q.contains("The picture is with this message (number 1).") && p.len() == 1 && p[0]["mime"] == json!("image/png") && p[0]["bytes"].as_u64().unwrap_or(0) > 500 && str_of(&p[0], "path").ends_with("for-2000.png") && str_of(&r2["files"][2], "say").contains("sees the picture"),
        format!("{} {} {:?} {}", ready, q.chars().count(), p, r2["files"]),
    );
    let _ = be.chain_run(&c1, true);
    let r3 = wait(&be, &c1, "done");
    let a = asked("run");
    t.check(
        "chain files: the steps and the review are asked the same, with the picture",
        r3["state"] == json!("done") && a["request"] == json!(q) && a["pictures"].as_array().is_some_and(|x| *x == p),
        format!("{} {}", r3["state"], a["pictures"]),
    );

    // ---- files alone, and a folder that stays on this PC
    let c2 = be.chain_plan(Some(&hs), "", &[id(&hush)]).map(|v| id(&v)).unwrap_or_default();
    let r4 = wait(&be, &c2, "plan_ready");
    let row = be.list_sessions().into_iter().find(|x| x["id"] == json!(c2)).unwrap_or_default();
    t.check(
        "chain files: a file without words is a request too, and gives the chain its name; a folder that stays on this PC takes its own files",
        r4["state"] == json!("plan_ready") && str_of(&asked("plan"), "request").contains("PRIVATE-55") && row["title"] == json!("Chain: hush.txt"),
        format!("{} {}", r4["state"], row["title"]),
    );

    // ---- a restart keeps them, and they go with the chain
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    let (be, _rx) = Shared::new(cfg.clone());
    let back = be.chain_full(&c1).unwrap_or_default();
    let kept = back["files"] == r3["files"] && back["files"].as_array().is_some_and(|f| f.len() == 3 && f.iter().all(|x| Path::new(str_of(x, "path")).is_file()));
    let _ = be.chain_delete(&c1);
    let rest: Vec<String> = std::fs::read_dir(cfg.sessions_dir.join("chains")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(&c1)).collect();
    t.check(
        "chain files: they are there after a restart, and go when the chain is discarded; another chain's stay",
        kept && !there(&notes) && !there(&big) && !there(&pic) && there(&hush) && rest.is_empty(),
        format!("{} {:?} {}", kept, rest, back["files"]),
    );
    pids.extend(lines(&log).iter().filter_map(|c| c["pid"].as_u64()).map(|p| p as u32));
    be.shutdown();
    unsafe { std::env::remove_var("QD_STUB_LOG") };
}

/// a real chain: planning, steps and review by the running model, in a program of two small files. Prints what became of it
fn try_chain(be: &Backend, ws: &Path, ask: &str, ids: &[String]) -> i32 {
    let p = ws.join("shop");
    let _ = std::fs::create_dir_all(p.join("src"));
    let _ = std::fs::create_dir_all(p.join("test"));
    let _ = std::fs::write(p.join("qchain.json"), r#"{"test_cmd":"node test/smoke.mjs","test_files":["test/smoke.mjs"],"pass_line":"PASS {name}","fail_line":"FAIL {name}","all_pass":"ALL PASS","map":["src/*.mjs","test/*.mjs"],"about":"A tiny Node module with constants, and its test."}"#);
    let _ = std::fs::write(p.join("src").join("order.mjs"), "// what the order sheet says\nexport const SHOP = \"Kite shop\";\n");
    let _ = std::fs::write(
        p.join("test").join("smoke.mjs"),
        "import * as order from \"../src/order.mjs\";\nlet bad = 0;\nconst check = (name, ok) => { console.log((ok ? \"PASS \" : \"FAIL \") + name); if (!ok) bad++; };\ncheck(\"shop name\", order.SHOP === \"Kite shop\");\nif (!bad) console.log(\"ALL PASS\");\nprocess.exit(bad ? 1 : 0);\n",
    );
    let t0 = now_ms();
    let took = || (now_ms() - t0) as f64 / 1000.0;
    let id = match be.chain_plan(Some(&p.to_string_lossy()), ask, ids) {
        Ok(v) => str_of(&v, "id").to_string(),
        Err(e) => {
            println!("not planned: {}", e);
            return 1;
        }
    };
    let wait = || {
        super::wait_until(900_000, || be.chain_full(&id).is_ok_and(|r| !["planning", "running"].contains(&str_of(&r, "state"))));
        be.chain_full(&id).unwrap_or_default()
    };
    let r = wait();
    println!("{:.1} s  {}: {}", took(), str_of(&r, "state"), r["plan"].to_string().chars().take(1800).collect::<String>());
    if let Err(e) = be.chain_run(&id, true) {
        println!("not run: {} {}", e, r["log"].to_string().chars().rev().take(900).collect::<String>().chars().rev().collect::<String>());
        return 1;
    }
    let r = wait();
    println!("{:.1} s  {}", took(), str_of(&r, "state"));
    let work = Path::new(str_of(&r["result"], "work"));
    for f in ["src/order.mjs", "test/smoke.mjs"] {
        println!("---- {}\n{}", f, std::fs::read_to_string(work.join(f)).unwrap_or_else(|e| e.to_string()));
    }
    (str_of(&r, "state") != "done") as i32
}

/// `--try-files <local|claude|codex|gemini> <card or model id> <question> <file> [<file> ...]`: one message with files to a real
/// model, in an empty folder of its own. `local` starts that card here; the others go to that company on the owner's sign-in:
/// only files that anybody may see. `chain` starts that card and gives it the question as a chain in a tiny made-up program.
pub fn try_real(args: &[String]) -> i32 {
    let [who, model, ask, files @ ..] = args else {
        println!("--try-files <local|chain|claude|codex|gemini> <card or model id> <question> <file> [<file> ...]");
        return 2;
    };
    crate::updates::HOLD.store(true, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("vabrik-try-{}", rand_hex(4)));
    let ws = base.join("ws");
    let _ = std::fs::create_dir_all(&ws);
    let real = Config::load(&|k| std::env::var(k).ok());
    let cfg = Config::load(&|k| match k {
        "QD_SESSIONS" => Some(base.join("sessions").to_string_lossy().into()),
        "QD_STATE" => Some(base.join("state").to_string_lossy().into()),
        "QD_WORKSPACE" => Some(ws.to_string_lossy().into()),
        "QD_LOCAL_ONLY_ROOTS" => Some(real.local_only_roots.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join(";")),
        _ => std::env::var(k).ok(),
    });
    let _ = std::fs::create_dir_all(&cfg.sessions_dir);
    let (be, rx) = Shared::new(cfg.clone());
    let mut ev = Ev { rx, log: vec![] };
    let mut ids = vec![];
    for f in files {
        match attach::take(&cfg, Path::new(f), false, &|_| {}) {
            Ok(a) => ids.push(str_of(&a, "id").to_string()),
            Err(e) => println!("{}", e),
        }
    }
    let state = match who.as_str() {
        "local" | "chain" => {
            if let Err(e) = be.start_model(model) {
                println!("the model did not start: {}", e);
            }
            let end = now_ms() + 600000;
            while !["ready", "stopped"].contains(&be.lock().model.phase.as_str()) && now_ms() < end {
                // (the program's own clock asks this; there is none here)
                be.health_tick();
                std::thread::sleep(Duration::from_millis(500));
            }
            json!({"state": be.lock().model.phase.clone()})
        }
        "claude" => be.claude_check(),
        "codex" => be.codex_check(),
        _ => be.gemini_check(),
    };
    println!("{}: {}", who, str_of(&state, "state"));
    if who == "chain" {
        let code = try_chain(&be, &ws, ask, &ids);
        let _ = be.stop_model();
        std::thread::sleep(Duration::from_secs(3));
        be.shutdown();
        std::thread::sleep(Duration::from_secs(2));
        let _ = std::fs::remove_dir_all(&base);
        return code;
    }
    let made = if who == "local" { be.session_new(Some(&ws.to_string_lossy()), None) } else { be
        .project_create("Files", &ws.to_string_lossy(), &json!({"provider": who, "id": model}), Some(&json!({"mode": "cloud-ok", "providers": [who]})))
        .and_then(|p| be.project_session_new(str_of(&p, "id"))) };
    let mut code = 1;
    match made {
        Err(e) => println!("{}", e),
        Ok(s) => {
            let sid = str_of(&s, "id").to_string();
            let t0 = now_ms();
            // (nothing is approved here: cards are printed and denied)
            let m = ev.mark();
            if let Err(e) = be.session_prompt_with(&sid, ask, &ids) {
                println!("not sent: {}", e);
            } else {
                while let Some(v) = ev.wait(300000, |v| v["sid"] == json!(sid) && ["approval", "tool_start", "working"].contains(&str_of(v, "t"))) {
                    match str_of(&v, "t") {
                        "approval" => {
                            println!("a card for {}: denied", str_of(&v, "tool"));
                            let _ = be.session_approval(&sid, str_of(&v, "reqId"), false);
                        }
                        "tool_start" => println!("{} {}", str_of(&v, "name"), v["args"].to_string().chars().take(300).collect::<String>()),
                        _ if v["on"] == json!(false) => {
                            code = 0;
                            break;
                        }
                        _ => {}
                    }
                }
                let a: String = ev.since(m).iter().filter(|v| v["sid"] == json!(sid) && v["t"] == json!("delta") && v["kind"] == json!("text")).map(|v| str_of(v, "delta").to_string()).collect();
                let bad: Vec<&Value> = ev.since(m).iter().filter(|v| v["sid"] == json!(sid) && ["error", "notice"].contains(&str_of(v, "t"))).collect();
                println!("{:.1} s  ANSWER\n{}\n{:?}", (now_ms() - t0) as f64 / 1000.0, a.trim(), bad);
            }
        }
    }
    if who == "local" {
        let _ = be.stop_model();
        std::thread::sleep(Duration::from_secs(3));
    }
    be.shutdown();
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&base);
    code
}
