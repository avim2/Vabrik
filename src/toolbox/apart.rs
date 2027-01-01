// Files are opened in a process of their own: this same program, started with READ, which takes one file after the other. A file made
// to do harm, or only broken in a way nobody thought of, then costs that file and not Vabrik with all that is open in it: running
// out of memory or stack ends a program, and nothing inside it can stop that. The process is in a closed room (closed.rs): no network, none of the
// owner's files, an empty environment, MEMORY, the time each request names, no programs of its own. It is given one file that is open
// already and gives back words or the points of a picture. On Linux the words in a picture and moving pictures take a program of the PC's own
// (tesseract, ffmpeg). No reader may start one: it draws the page, and Vabrik starts that program in a closed room of its own (`beside`).
//
// It reads one file at a time, so which file broke it is always known. A file that broke a process that had read others before gets one
// more try in a new one. Starting costs about a tenth of a second (test: what_it_costs), so a process waits a moment for the next file.
use super::closed;
use super::opened::{self, Opened};
use super::papers::{self, Pages};
use super::run::Kid;
use crate::media::{self, Area, Pix, WHOLE};
use crate::util::*;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const READ: &str = "--read-files";
const MEMORY: usize = 1_500;
/// the longest answer: a picture of 4,096 x 4,096 points
const ANSWER: usize = 70 << 20;
/// how many wait for the next file, how long, and how many files one of them reads
const WAIT: usize = 4;
const WAIT_SECS: u64 = 3;
const FILES: usize = 200;

type Stop<'a> = &'a dyn Fn() -> bool;

// ------------------------------------------------------------------------------------------------ what one can ask for

/// a document of papers.rs: what it is, what its pages are called, the pages, what the reader should know. None: none of these
pub fn paper(p: &Path, stop: Stop) -> Result<Option<(String, String, Pages, Vec<String>)>, String> {
    let (v, b) = ask(json!({"do": "paper", "file": p.to_string_lossy()}), 40, stop)?;
    if v.is_null() {
        return Ok(None);
    }
    let list = |k: &str| v[k].as_array().into_iter().flatten().map(|n| n.as_str().unwrap_or_default().to_string()).collect::<Vec<_>>();
    let (names, mut at, mut pages) = (list("names"), 0usize, vec![]);
    for (n, l) in names.into_iter().zip(v["long"].as_array().into_iter().flatten()) {
        let to = at.saturating_add(l.as_u64().unwrap_or(0) as usize).min(b.len());
        pages.push((n, String::from_utf8_lossy(&b[at..to]).into_owned()));
        at = to;
    }
    Ok(Some((str_of(&v, "kind").into(), str_of(&v, "unit").into(), pages, list("notes"))))
}
/// how many pages a PDF has
pub fn pages(p: &Path, stop: Stop) -> Result<usize, String> {
    Ok(ask(json!({"do": "pages", "file": p.to_string_lossy()}), 25, stop)?.0.as_u64().unwrap_or(0) as usize)
}
/// the words that text recognition finds on a page of a PDF (the first is 0). `few`: how many letters the page has of its own; None
/// when there is nothing on it but those
pub fn page_words(p: &Path, n: usize, few: usize, stop: Stop) -> Result<Option<String>, String> {
    let (v, b) = ask(json!({"do": "page words", "file": p.to_string_lossy(), "page": n, "few": few}), 40, stop)?;
    Ok((!v.is_null()).then(|| String::from_utf8_lossy(&b).into_owned()))
}
/// the words in a picture, its size, and how many pictures the file has
pub fn picture_words(p: &Path, stop: Stop) -> Result<(String, u32, u32, usize), String> {
    let (v, b) = ask(json!({"do": "picture words", "file": p.to_string_lossy()}), 40, stop)?;
    Ok((String::from_utf8_lossy(&b).into_owned(), v["w"].as_u64().unwrap_or(0) as u32, v["h"].as_u64().unwrap_or(0) as u32, v["n"].as_u64().unwrap_or(1) as usize))
}
fn pix(v: &Value, rgba: Vec<u8>) -> Result<Pix, String> {
    let n = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
    let p = Pix { w: n("pw"), h: n("ph"), rgba };
    if p.w == 0 || p.h == 0 || p.w as usize * p.h as usize * 4 != p.rgba.len() { Err("it could not be drawn".into()) } else { Ok(p) }
}
/// a part of a picture, the size of the whole (media::part), and how many pictures the file has
pub fn picture(p: &Path, area: Area, edge: u32, stop: Stop) -> Result<(Pix, f64, f64, usize), String> {
    let (v, b) = ask(json!({"do": "picture", "file": p.to_string_lossy(), "area": area, "edge": edge}), 40, stop)?;
    Ok((pix(&v, b)?, v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0), v["n"].as_u64().unwrap_or(1) as usize))
}
/// a part of a page of a PDF, and the size of the page in points of 1/72 inch (media::Pdf::draw)
pub fn page(p: &Path, n: usize, area: Area, edge: u32, stop: Stop) -> Result<(Pix, f64, f64), String> {
    let (v, b) = ask(json!({"do": "page", "file": p.to_string_lossy(), "page": n, "area": area, "edge": edge}), 40, stop)?;
    Ok((pix(&v, b)?, v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0)))
}
/// what is in a recording: a film, sound, how long (media::plays)
pub fn plays(p: &Path, stop: Stop) -> Option<(bool, bool, f64)> {
    let v = ask(json!({"do": "plays", "file": p.to_string_lossy()}), 25, stop).ok()?.0;
    Some((v["film"].as_bool()?, v["sound"].as_bool()?, v["secs"].as_f64()?))
}
/// the picture at a moment of a film, and its time (media::moment)
pub fn moment(p: &Path, at: f64, edge: u32, stop: Stop) -> Result<(f64, Pix), String> {
    let (v, b) = ask(json!({"do": "moment", "file": p.to_string_lossy(), "at": at, "edge": edge}), 60, stop)?;
    Ok((v["at"].as_f64().unwrap_or(at), pix(&v, b)?))
}

// ------------------------------------------------------------------------------------------------ this side

struct Reader {
    kid: Kid,
    to: File,
    from: Receiver<(Value, Vec<u8>)>,
    read: usize,
    since: Instant,
}
/// those that wait for the next file, and whether somebody looks after them
static WAITING: Mutex<(Vec<Reader>, bool)> = Mutex::new((vec![], false));

fn new() -> Result<Reader, String> {
    let exe = crate::util::my_exe().map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let args = [READ];
    // (the tests are a program of their own, and this is the way to one of its functions)
    #[cfg(test)]
    let args = ["toolbox::apart::tests::the_other_side", "--exact", "--ignored", "--nocapture", "--test-threads=1"];
    let mut kid = closed::start(&exe, &args.map(std::ffi::OsStr::new), true, MEMORY)?;
    let (Some(to), Some(out)) = (kid.to.take(), kid.out.take()) else { return Err("it did not start".into()) };
    // (what it says about errors goes nowhere; read, so that it never waits for a reader)
    if let Some(mut e) = kid.err.take() {
        std::thread::spawn(move || std::io::copy(&mut e, &mut std::io::sink()));
    }
    let (give, from) = channel();
    std::thread::spawn(move || {
        let mut out = BufReader::new(out);
        loop {
            let mut l = vec![];
            if !(&mut out).take(16 << 20).read_until(b'\n', &mut l).is_ok_and(|n| n > 0) {
                break;
            }
            // (an answer begins with this sign; what a part of Windows may print does not)
            let Some(i) = l.iter().position(|b| *b == 1) else { continue };
            let Ok(v) = serde_json::from_slice::<Value>(&l[i + 1..]) else { break };
            let n = v["bytes"].as_u64().unwrap_or(0) as usize;
            let mut b = vec![];
            if n > ANSWER || !(&mut out).take(n as u64).read_to_end(&mut b).is_ok_and(|k| k == n) || give.send((v, b)).is_err() {
                break;
            }
        }
    });
    Ok(Reader { kid, to, from, read: 0, since: Instant::now() })
}
fn wait_for_more(mut r: Reader) {
    r.since = Instant::now();
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if r.read >= FILES || w.0.len() >= WAIT {
        drop(w);
        return;
    }
    w.0.push(r);
    if !std::mem::replace(&mut w.1, true) {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_millis(500));
            let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
            let (old, l): (Vec<_>, Vec<_>) = w.0.drain(..).partition(|r| r.since.elapsed().as_secs() >= WAIT_SECS);
            w.0 = l;
            if w.0.is_empty() {
                w.1 = false;
                break;
            }
            drop(w);
            drop(old);
        });
    }
}
fn ask(mut what: Value, secs: u64, stop: Stop) -> Result<(Value, Vec<u8>), String> {
    // (opened here: in there no file can be opened, and it gets this one alone)
    let f = match str_of(&what, "file") { "" => None, p => Some(opened::the(Path::new(p)).map_err(|e| e.to_string())?) };
    #[cfg(unix)]
    if let ("moment", Some(f)) = (str_of(&what, "do"), &f) {
        let (at, x, _) = media::moment_of(f, what["at"].as_f64().unwrap_or(0.0), what["edge"].as_u64().unwrap_or(1).clamp(1, 4096) as u32)?;
        return Ok((json!({"at": at, "pw": x.w, "ph": x.h}), x.rgba));
    }
    let r = ask_reader(&mut what, f.as_ref(), secs, stop);
    #[cfg(unix)]
    let r = beside(&what, f.as_ref(), r);
    r
}
/// Linux: what a program of the PC's own adds to what the reader found
#[cfg(unix)]
fn beside(what: &Value, f: Option<&File>, got: Result<(Value, Vec<u8>), String>) -> Result<(Value, Vec<u8>), String> {
    match (str_of(what, "do"), f) {
        ("page words" | "picture words", _) => {
            let (v, b) = got?;
            if v.is_null() {
                return Ok((v, b));
            }
            let t = media::words(&pix(&v, b)?)?;
            Ok((v, t.into_bytes()))
        }
        // (the reader knows the sound)
        ("plays", Some(f)) => match media::film(f) {
            Ok(secs) => Ok((json!({"film": true, "sound": got.is_ok_and(|g| g.0["sound"] == json!(true)), "secs": secs}), vec![])),
            Err(_) => got,
        },
        _ => got,
    }
}
fn ask_reader(what: &mut Value, f: Option<&File>, secs: u64, stop: Stop) -> Result<(Value, Vec<u8>), String> {
    loop {
        let old = WAITING.lock().unwrap_or_else(|e| e.into_inner()).0.pop();
        let fresh = old.is_none();
        let mut r = match old {
            Some(r) => r,
            None => new()?,
        };
        r.read += 1;
        let end = Instant::now() + Duration::from_secs(secs);
        what["handle"] = json!(f.and_then(|f| r.kid.give(f)));
        let sent = r.to.write_all(format!("{}\n", what).as_bytes()).and_then(|_| r.to.flush()).is_ok();
        let got = loop {
            match r.from.recv_timeout(Duration::from_millis(20)) {
                _ if !sent => break None,
                Ok(x) => break Some(x),
                Err(RecvTimeoutError::Disconnected) => break None,
                // (an end of its pipe can be held by another program that was started in the same moment)
                Err(_) if r.kid.ended().is_some() => break r.from.recv_timeout(Duration::from_millis(200)).ok(),
                Err(_) if stop() => return Err("it was stopped".into()),
                Err(_) if Instant::now() > end => return Err("it takes too much time".into()),
                Err(_) => {}
            }
        };
        match got {
            Some((mut v, b)) => {
                wait_for_more(r);
                return match v["no"].take() {
                    Value::String(e) => Err(e),
                    _ => Ok((v["ok"].take(), b)),
                };
            }
            None if fresh => return Err("it is damaged, or made to do harm: the program that reads it broke off".into()),
            // (what it read before may have been the reason)
            None => {}
        }
    }
}

// ------------------------------------------------------------------------------------------------ the other side

/// `vabrik.exe --read-files`: a request on each line it is given, until there are no more
pub fn serve() -> i32 {
    for l in std::io::stdin().lock().lines() {
        let Ok(l) = l else { break };
        let Ok(q) = serde_json::from_str::<Value>(&l) else { continue };
        let t0 = Instant::now();
        let f = q["handle"].as_u64().and_then(|h| Opened::new(crate::os::given(h as usize)?).ok());
        #[cfg(test)]
        let f = f.map(|f| tests::odd(f, &q));
        opened::hold(f);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&q))).unwrap_or_else(|_| Err("it is damaged in a way that cannot be read here".into()));
        opened::hold(None);
        let (v, b) = match r {
            Ok((v, b)) => (json!({"ok": v, "bytes": b.len()}), b),
            Err(e) => (json!({"no": e, "bytes": 0}), vec![]),
        };
        let mut o = std::io::stdout().lock();
        if o.write_all(format!("\u{1}{}\n", v).as_bytes()).and_then(|_| o.write_all(&b)).and_then(|_| o.flush()).is_err() || t0.elapsed().as_secs() >= 10 {
            // (after so long a time Windows may still be busy with that file: the next one gets a new process)
            break;
        }
    }
    0
}
fn work(q: &Value) -> Result<(Value, Vec<u8>), String> {
    let p = PathBuf::from(str_of(q, "file"));
    let what = str_of(q, "do");
    let n = q["page"].as_u64().unwrap_or(0) as usize;
    let edge = q["edge"].as_u64().unwrap_or(1).clamp(1, 4096) as u32;
    let mut area = WHOLE;
    (0..4).for_each(|i| area[i] = q["area"][i].as_f64().unwrap_or(area[i]).clamp(0.0, 1.0));
    let points = |x: Pix, more: Value| {
        let mut v = more;
        (v["pw"], v["ph"]) = (json!(x.w), json!(x.h));
        Ok((v, x.rgba))
    };
    // (the words in a picture: read here by Windows; on Linux Vabrik gets the picture and has them read, `beside`)
    let words = |x: Pix, more: Value| if cfg!(windows) { media::words(&x).map(|t| (more, t.into_bytes())) } else { points(x, more) };
    // (opened for each page: a file that stays open here could not be saved or deleted meanwhile)
    let pdf = if what.starts_with("page") { Some(media::Pdf::open(&p, 20)?) } else { None };
    match (what, &pdf) {
        ("paper", _) => {
            let mut head = vec![];
            opened::open(&p).and_then(|f| f.take(8192).read_to_end(&mut head)).map_err(|e| e.to_string())?;
            let Some(r) = papers::read(&p, &head) else { return Ok((Value::Null, vec![])) };
            let r = r?;
            let v = json!({"kind": r.kind, "unit": r.unit, "notes": r.notes, "names": r.pages.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), "long": r.pages.iter().map(|x| x.1.len()).collect::<Vec<_>>()});
            let mut b = Vec::with_capacity(r.pages.iter().map(|x| x.1.len()).sum());
            r.pages.iter().for_each(|x| b.extend(x.1.as_bytes()));
            Ok((v, b))
        }
        ("pages", Some(d)) => Ok((json!(d.pages()), vec![])),
        ("page words", Some(d)) => {
            let few = q["few"].as_u64().unwrap_or(0) as usize;
            if few > 0 && !more_than(few, &d.draw(n, WHOLE, 500, 15)?.0) {
                return Ok((Value::Null, vec![]));
            }
            words(d.draw(n, WHOLE, 2200, 15)?.0, json!({}))
        }
        ("page", Some(d)) => d.draw(n, area, edge, 15).and_then(|(x, w, h)| points(x, json!({"w": w, "h": h}))),
        ("picture words", _) => {
            let (x, w, h) = media::part(&p, WHOLE, 2400)?;
            words(x, json!({"w": w, "h": h, "n": media::how_many(&p)}))
        }
        ("picture", _) => media::part(&p, area, edge).and_then(|(x, w, h)| points(x, json!({"w": w, "h": h, "n": media::how_many(&p)}))),
        ("plays", _) => media::plays(&p).map(|(film, sound, secs)| (json!({"film": film, "sound": sound, "secs": secs}), vec![])).ok_or("This PC cannot play it".into()),
        ("moment", _) => media::moment(&p, q["at"].as_f64().unwrap_or(0.0), edge).and_then(|(at, x, _)| points(x, json!({"at": at}))),
        // (what a file could make happen here, for the tests)
        #[cfg(test)]
        ("break", _) => {
            fn deep(n: u64) -> u64 {
                let a = std::hint::black_box([n; 500]);
                if n == u64::MAX { 0 } else { deep(n + 1) + a[(n % 500) as usize] }
            }
            Ok((json!(deep(0)), vec![]))
        }
        #[cfg(test)]
        ("fill", _) => {
            let mut l = vec![];
            for i in 0..20_000u32 {
                l.push(vec![i as u8 | 1; 1 << 20]);
            }
            Ok((json!(l.len()), vec![]))
        }
        #[cfg(test)]
        ("panic", _) => panic!("as a test"),
        #[cfg(test)]
        ("wait", _) => {
            std::thread::sleep(Duration::from_secs(60));
            Ok((json!(true), vec![]))
        }
        #[cfg(test)]
        ("write", _) => std::fs::write(&p, "x").map(|_| (json!(true), vec![])).map_err(|e| e.to_string()),
        #[cfg(test)]
        ("read", _) => std::fs::read(&p).map(|b| (json!(b.len()), b)).map_err(|e| e.to_string()),
        #[cfg(test)]
        ("connect", _) => std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], n as u16).into(), Duration::from_secs(3)).map(|_| (json!(true), vec![])).map_err(|e| e.to_string()),
        #[cfg(all(test, windows))]
        ("runtime", _) => unsafe {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
            let (name, mut b) = ("vcruntime140.dll\0".encode_utf16().collect::<Vec<u16>>(), vec![0u16; 1000]);
            let n = GetModuleFileNameW(GetModuleHandleW(name.as_ptr()), b.as_mut_ptr(), 1000);
            Ok((json!(String::from_utf16_lossy(&b[..n as usize])), vec![]))
        },
        #[cfg(test)]
        ("start", _) => crate::util::hidden(&mut std::process::Command::new(crate::os::says("cmd.exe", "/bin/sh"))).args([crate::os::says("/c", "-c"), "exit"]).status().map(|_| (json!(true), vec![])).map_err(|e| e.to_string()),
        #[cfg(test)]
        ("env", _) => Ok((json!(std::env::vars().map(|v| v.0).collect::<Vec<_>>()), vec![])),
        #[cfg(test)]
        ("who", _) => Ok((json!(std::process::id()), vec![])),
        _ => Err("nobody knows how".into()),
    }
}
/// is there more on a page, drawn 500 points high, than so many letters: a scan with a stamped line, a picture with words in it. (A
/// letter of normal size colours about 12 points)
fn more_than(letters: usize, p: &Pix) -> bool {
    // (the paper: the colour most points have)
    let at = |c: &[u8]| (c[0] >> 4, c[1] >> 4, c[2] >> 4);
    let mut n = std::collections::HashMap::new();
    p.rgba.chunks_exact(4).for_each(|c| *n.entry(at(c)).or_insert(0usize) += 1);
    let most = n.values().copied().max().unwrap_or(0);
    let all = p.rgba.len() / 4;
    all - most > letters * 15 + all / 250
}

#[cfg(test)]
mod tests {
    use super::super::zip::made;
    use super::*;
    const NO: Stop = &|| false;
    fn one(what: &str, file: &Path, secs: u64) -> Result<Value, String> {
        ask(json!({"do": what, "file": file.to_string_lossy()}), secs, NO).map(|r| r.0)
    }
    #[test]
    #[ignore = "the other side of the tests"]
    fn the_other_side() {
        std::process::exit(serve());
    }
    #[test]
    fn a_file_that_breaks_its_reader_costs_only_itself() {
        let d = crate::toolbox::test_dir("apart");
        let good = d.join("a.docx");
        made(&good, &[("word/document.xml", "<w:document><w:p><w:r><w:t>Dear Ann</w:t></w:r></w:p></w:document>")], None);
        let reads = || paper(&good, NO).unwrap().unwrap().2[0].1.clone();
        for what in ["break", "fill"] {
            assert_eq!(reads(), "Dear Ann");
            let t0 = Instant::now();
            let e = one(what, &good, 40).unwrap_err();
            assert!(e.contains("broke off"), "{}: {}", what, e);
            eprintln!("{}: told after {:.1} s", what, t0.elapsed().as_secs_f64());
        }
        assert!(one("panic", &good, 20).unwrap_err().contains("damaged"));
        // too slow, or not wanted any more
        let t0 = Instant::now();
        assert!(one("wait", &good, 1).unwrap_err().contains("too much time"));
        assert_eq!(ask(json!({"do": "wait"}), 40, &|| t0.elapsed().as_millis() > 1500).unwrap_err(), "it was stopped");
        assert!(t0.elapsed().as_secs() < 10, "{:?}", t0.elapsed());
        assert_eq!(reads(), "Dear Ann");
        std::fs::remove_dir_all(d).unwrap();
    }
    /// what a reader may not write to it reads all the same, wherever it lies (the folder of the tests is one everybody may use)
    #[test]
    fn a_reader_reads_in_any_folder() {
        if !crate::os::reads_all() {
            return;
        }
        use crate::toolbox::docs::sample::{Page, pdf, words_in};
        let d = crate::toolbox::test_dir("apart_any");
        let own = std::env::current_exe().unwrap().parent().unwrap().join(format!("od-apart-{}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        let jpg = words_in(&own.join("w.png"), "Pay 500 euro", 600, 400);
        std::fs::write(own.join("a.pdf"), pdf(&[Page::Picture(&jpg, 600, 400)])).unwrap();
        made(&own.join("a.docx"), &[("word/document.xml", "<w:document><w:p><w:r><w:t>Dear Ann</w:t></w:r></w:p></w:document>")], None);
        assert_eq!((pages(&own.join("a.pdf"), NO), page_words(&own.join("a.pdf"), 0, 0, NO).unwrap().unwrap().trim()), (Ok(1), "Pay 500 euro"));
        assert_eq!((picture_words(&own.join("w.jpg"), NO).unwrap().0.trim(), paper(&own.join("a.docx"), NO).unwrap().unwrap().2[0].1.as_str()), ("Pay 500 euro", "Dear Ann"));
        media::test_video(&own.join("v.mp4"), 4, &[], 48_000).unwrap();
        assert!(plays(&own.join("v.mp4"), NO).is_some_and(|p| p.0) && moment(&own.join("v.mp4"), 1.0, 200, NO).unwrap().1.w > 0);
        assert!(one("write", &own.join("a.pdf"), 20).is_err());
        // (nothing holds the file any more)
        std::fs::write(own.join("a.pdf"), "x").unwrap();
        std::fs::remove_dir_all(own).unwrap();
        std::fs::remove_dir_all(d).unwrap();
    }
    /// an install for one account alone, with Microsoft's runtime files beside the program: a PC without its own has no others to fall back on
    #[cfg(windows)]
    #[test]
    fn a_reader_starts_from_a_private_folder() {
        let d = std::env::temp_dir().join(format!("od-private-{}", std::process::id()));
        crate::rights::private(&d).unwrap();
        let exe = d.join("vabrik.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let sys = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32");
        for f in ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
            // (not `copy`: that could take the rights of Windows' own files along)
            std::fs::write(d.join(f), std::fs::read(sys.join(f)).unwrap()).unwrap();
        }
        std::fs::write(d.join("chat.txt"), "private").unwrap();
        let args = ["toolbox::apart::tests::the_other_side", "--exact", "--ignored", "--nocapture", "--test-threads=1"];
        let mut kid = closed::start(&exe, &args.map(std::ffi::OsStr::new), true, MEMORY).unwrap();
        let (mut to, out) = (kid.to.take().unwrap(), kid.out.take().unwrap());
        let mut l = BufReader::new(out).split(b'\n');
        let mut ask = |q: Value| {
            to.write_all(format!("{}\n", q).as_bytes()).unwrap();
            loop {
                let t = String::from_utf8_lossy(&l.next().expect("it ended").unwrap()).into_owned();
                if let Some((_, v)) = t.split_once('\u{1}') {
                    return serde_json::from_str::<Value>(v).unwrap();
                }
            }
        };
        let (runtime, chat) = (ask(json!({"do": "runtime"})), ask(json!({"do": "read", "file": d.join("chat.txt").to_string_lossy()})));
        drop(kid);
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&d);
        assert!(str_of(&runtime, "ok").to_lowercase().contains("od-private-"), "{}", runtime);
        assert!(chat["no"].is_string(), "{}", chat);
    }
    #[test]
    fn a_reader_can_change_nothing() {
        let d = crate::toolbox::test_dir("apart_low");
        let f = d.join("a.txt");
        std::fs::write(&f, "mine").unwrap();
        assert!(one("write", &f, 20).is_err() && one("write", &d.join("new.txt"), 20).is_err());
        assert_eq!((std::fs::read_to_string(&f).unwrap().as_str(), d.join("new.txt").exists()), ("mine", false));
        assert!(one("start", &f, 20).is_err());
        // (it has the file it was given, and opens none by its place, not even that one)
        assert!(one("read", &f, 20).is_err());
        // (nothing of the owner's surroundings: only what Windows itself needs)
        let l = one("env", &f, 20).unwrap();
        let l: Vec<&str> = l.as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(!l.is_empty() && !l.iter().any(|n| { let n = n.to_uppercase(); n.contains("KEY") || n.contains("TOKEN") || n.contains("CARGO") || n == "USERPROFILE" || n == "PATH" }), "{:?}", l);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// what the tests ask for: a file as none should be, and time in which something happens to it
    pub(super) fn odd(mut f: Opened, q: &Value) -> Opened {
        if q["odd"] == json!("endless") {
            (f.odd, f.len) = (opened::Odd::Endless, 1 << 60);
        } else if let Some(n) = q["broken"].as_u64() {
            f.odd = opened::Odd::Broken(n);
        }
        std::thread::sleep(Duration::from_millis(q["late"].as_u64().unwrap_or(0)));
        f
    }
    /// one file of each kind that the process reads, and what is asked about it
    fn kinds(d: &Path) -> Vec<(PathBuf, &'static str)> {
        use crate::toolbox::docs::sample::{Page, pdf, words_in};
        let f = |n: &str| d.join(n);
        made(&f("a.docx"), &[("word/document.xml", "<w:document><w:p><w:r><w:t>Dear Ann</w:t></w:r></w:p></w:document>")], None);
        std::fs::write(f("a.pdf"), pdf(&[Page::Text(&["Dear Ann"])])).unwrap();
        std::fs::write(f("a.eml"), format!("Subject: x\r\nContent-Type: text/plain\r\n\r\n{}", "Dear Ann\r\n".repeat(300))).unwrap();
        words_in(&f("a.png"), "Dear Ann", 400, 120);
        words_in(&f("a.jpg"), "Dear Ann", 400, 120);
        crate::media::test_video(&f("a.mp4"), 4, &[], 48_000).unwrap();
        // (a recording without a table of what is in it: whoever wants its length reads it to the end)
        std::fs::write(f("a.mp3"), [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]].concat().repeat(200)).unwrap();
        [("a.docx", "paper"), ("a.eml", "paper"), ("a.pdf", "pages"), ("a.pdf", "page words"), ("a.pdf", "page"), ("a.png", "picture words"), ("a.jpg", "picture"), ("a.mp4", "plays"), ("a.mp4", "moment"), ("a.mp3", "plays")]
            // (on Linux a film has a room of its own: the test after next)
            .into_iter().filter(|(n, _)| cfg!(windows) || *n != "a.mp4").map(|(n, w)| (f(n), w)).collect()
    }
    /// no tool opens such a file in Vabrik itself (once a page was drawn there, even the end of the program is a crash: main.rs, end)
    #[test]
    fn no_tool_opens_a_file_in_the_app_itself() {
        for (n, t) in [
            ("docs", include_str!("docs.rs")),
            ("look", include_str!("look.rs")),
            ("make", include_str!("make.rs")),
            ("page", include_str!("page.rs")),
            ("subtitles", include_str!("subtitles.rs")),
            ("table", include_str!("table.rs")),
        ] {
            let own = t.replace('\r', "");
            let own = own.split("#[cfg(test)]").next().unwrap();
            // (what Vabrik drew itself is the one exception, and says so on the line before)
            let own = own.split("\n").collect::<Vec<_>>();
            let own = own.iter().enumerate().filter(|(i, _)| *i == 0 || !own[i - 1].contains("(drawn here:")).map(|(_, l)| *l).collect::<Vec<_>>().join("\n");
            for w in ["Pdf::open", "media::picture(", "media::part(", "media::moment(", "media::plays("] {
                assert!(!own.contains(w), "{n}.rs: {w}");
            }
        }
    }
    /// Linux: ffmpeg gets one open file and nothing else: not the file that has taken its name since, no other one it is told of, and no way out
    #[cfg(unix)]
    #[test]
    fn a_film_has_a_room_of_its_own() {
        if !crate::os::reads_all() {
            return;
        }
        let d = crate::toolbox::test_dir("apart_film");
        let (a, b) = (d.join("a.mp4"), d.join("b.mp4"));
        media::test_video(&a, 4, &[], 48_000).unwrap();
        let first = |f: &File| media::moment_of(f, 0.5, 64).map(|m| (m.1.w, m.1.h, m.1.rgba[..3].to_vec()));
        assert!(plays(&a, NO).is_some_and(|p| p.0 && p.2 > 3.0));
        let (w, h, c) = first(&File::open(&a).unwrap()).unwrap();
        assert!(w == 64 && h == 48 && c[0] > 150 && c[1] < 90, "{w} {h} {c:?}");
        // another file takes its name while it is open: what is shown is still the one that was opened
        let open = File::open(&a).unwrap();
        std::fs::rename(&a, &b).unwrap();
        std::fs::write(&a, "something else").unwrap();
        assert_eq!(first(&open).unwrap().2, c);
        // half of it, none of it, and one that is no film: an error, and soon
        for cut in [0, 60, std::fs::metadata(&b).unwrap().len() as usize / 3] {
            std::fs::write(&a, &std::fs::read(&b).unwrap()[..cut]).unwrap();
            let t0 = Instant::now();
            let _ = moment(&a, 1.0, 64, NO);
            assert!(t0.elapsed().as_secs() < 20 && (cut > 60 || moment(&a, 1.0, 64, NO).is_err()));
        }
        // a list that names another file, or an address: neither is opened
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        for to in [b.display().to_string(), format!("http://127.0.0.1:{}/x.ts", door.local_addr().unwrap().port())] {
            for list in [format!("#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n{to}\n#EXT-X-ENDLIST\n"), format!("ffconcat version 1.0\nfile '{to}'\n")] {
                std::fs::write(&a, list).unwrap();
                assert!(moment(&a, 1.0, 64, NO).is_err() && door.accept().is_err());
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    /// a file that never ends and one that breaks off anywhere: each ends within its time, and the next one is read
    #[test]
    fn a_file_without_an_end_or_with_a_hole() {
        if !crate::os::reads_all() {
            return;
        }
        let d = crate::toolbox::test_dir("apart_odd");
        for (f, what) in kinds(&d) {
            let long = std::fs::metadata(&f).unwrap().len();
            let mut said = vec![];
            for odd in [json!({"odd": "endless"}), json!({"broken": 0}), json!({"broken": long / 2}), json!({"broken": long - 1}), json!({})] {
                let mut q = json!({"do": what, "file": f.to_string_lossy(), "edge": 200});
                odd.as_object().unwrap().iter().for_each(|(k, v)| q[k] = v.clone());
                let t0 = Instant::now();
                let r = ask(q, 5, NO).map(|r| r.0.to_string().chars().take(60).collect::<String>());
                // (room for a PC that has much else to do: what counts is that it ends)
                assert!(t0.elapsed().as_secs() < 25, "{} {} {}", f.display(), what, odd);
                said.push((odd, t0.elapsed().as_millis(), r));
            }
            println!("{} {}: {:?}", basename(&f.to_string_lossy()), what, said);
            assert!(said[1].2.is_err() || said[1].2 == Ok("null".into()), "{:?}", said);
            assert!(said[4].2.as_ref().is_ok_and(|v| v != "null"), "{:?}", said);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    /// what happens to a file while it is read changes nothing: another one takes its place, or something is added to it. One that is cut off
    /// or written over ends the reading, no more
    #[test]
    fn a_file_that_is_swapped_or_grows() {
        if !crate::os::reads_all() {
            return;
        }
        let d = crate::toolbox::test_dir("apart_swap");
        let all = kinds(&d);
        for (f, what) in &all {
            let go = |late: u64, then: &dyn Fn()| {
                std::thread::scope(|s| {
                    let t = s.spawn(|| ask(json!({"do": what, "file": f.to_string_lossy(), "edge": 200, "late": late}), 10, NO));
                    std::thread::sleep(Duration::from_millis(late / 2));
                    then();
                    t.join().unwrap()
                })
            };
            let want = go(0, &|| {}).unwrap();
            let keep = std::fs::read(f).unwrap();
            let aside = f.with_extension("old");
            let swapped = go(600, &|| {
                std::fs::rename(f, &aside).unwrap();
                std::fs::write(f, "something else").unwrap();
            });
            assert!(swapped == Ok(want.clone()), "swapped: {} {}", f.display(), what);
            // (what was added before the process began is part of the file: on a busy PC it needs longer to begin)
            let grown = [600, 2400, 7000].iter().any(|late| {
                std::fs::write(f, &keep).unwrap();
                let r = go(*late, &|| {
                    std::fs::OpenOptions::new().append(true).open(f).unwrap().write_all(&b"more of it ".repeat(20_000)).unwrap();
                });
                r == Ok(want.clone())
            });
            assert!(grown, "grown: {} {}", f.display(), what);
            for left in [0, keep.len() / 2] {
                std::fs::write(f, &keep).unwrap();
                let t0 = Instant::now();
                let _ = go(600, &|| std::fs::OpenOptions::new().write(true).open(f).unwrap().set_len(left as u64).unwrap());
                assert!(t0.elapsed().as_secs() < 14);
            }
            std::fs::write(f, &keep).unwrap();
            assert!(go(0, &|| {}) == Ok(want), "after: {} {}", f.display(), what);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    /// not even to this PC: a door that opens from here does not from there
    #[test]
    fn a_reader_has_no_network() {
        let d = crate::toolbox::test_dir("apart_net");
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        let at = door.local_addr().unwrap();
        assert!(ask(json!({"do": "connect", "page": at.port()}), 20, NO).is_err() && door.accept().is_err());
        assert!(std::net::TcpStream::connect_timeout(&at, Duration::from_secs(3)).is_ok() && door.accept().is_ok());
        std::fs::remove_dir_all(d).unwrap();
    }
    /// files that name far more than they hold: read as far as a text goes, in little time and memory
    #[test]
    fn papers_that_would_fill_the_memory() {
        let d = crate::toolbox::test_dir("apart_big");
        let xlsx = |f: &Path, shared: &str, sheet: &str| made(f, &[("xl/workbook.xml", "<w><sheet name=\"S\" r:id=\"r1\"/></w>"), ("xl/_rels/workbook.xml.rels", "<R><Relationship Id=\"r1\" Target=\"worksheets/sheet1.xml\"/></R>"), ("xl/sharedStrings.xml", shared), ("xl/worksheets/sheet1.xml", sheet)], None);
        let ods = |f: &Path, rows: &str| made(f, &[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", &format!("<o><table:table table:name=\"A\">{}</table:table></o>", rows))], None);
        let row = |more: &str, cell: &str, t: &str| format!("<table:table-row {}><table:table-cell {}><text:p>{}</text:p></table:table-cell></table:table-row>", more, cell, t);
        let f = |n: &str| d.join(n);
        // one text that all cells share; the same through a cell that repeats; cells far to the right; rows that repeat
        xlsx(&f("a.xlsx"), &format!("<sst><si><t>{}</t></si></sst>", "x".repeat(20 << 20)), &format!("<w><row r=\"1\">{}</row></w>", "<c t=\"s\"><v>0</v></c>".repeat(16_000)));
        ods(&f("b.ods"), &row("", "table:number-columns-repeated=\"16384\"", &"x".repeat(60 << 20)));
        xlsx(&f("c.xlsx"), "<sst/>", &format!("<w>{}</w>", "<row><c r=\"XFD1\"></c></row>".repeat(2_300_000)));
        ods(&f("d.ods"), &row("table:number-rows-repeated=\"1048576\"", "", "x").repeat(480_000));
        for n in ["a.xlsx", "b.ods", "c.xlsx", "d.ods"] {
            let t0 = Instant::now();
            let r = paper(&f(n), NO).unwrap_or_else(|e| panic!("{}: {}", n, e)).unwrap();
            let long = r.2.iter().map(|p| p.1.len()).sum::<usize>();
            eprintln!("{}: {} letters after {:.1} s, {:?}", n, long, t0.elapsed().as_secs_f64(), r.3);
            assert!(long <= papers::MOST + 1000, "{}: {}", n, long);
            // (told, wherever something of it is not there)
            assert!(n == "c.xlsx" || long > 30_000 && r.3.iter().any(|n| n.contains("only its first")), "{}: {} {:?}", n, long, r.3);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    /// what a process of its own costs for each document (cargo test ... what_it_costs -- --ignored --nocapture)
    #[test]
    #[ignore = "a measurement"]
    fn what_it_costs() {
        let d = crate::toolbox::test_dir("apart_cost");
        let f = d.join("a.docx");
        made(&f, &[("word/document.xml", &format!("<w:document>{}</w:document>", "<w:p><w:r><w:t>Dear Ann, this is a line of a letter</w:t></w:r></w:p>".repeat(300)))], None);
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        (0..100).for_each(|_| drop(papers::read(&f, b"PK\x03\x04").unwrap().unwrap()));
        let here = ms(t) / 100.0;
        let mut fresh = 0.0;
        for _ in 0..10 {
            WAITING.lock().unwrap().0.clear();
            let t = Instant::now();
            paper(&f, NO).unwrap();
            fresh += ms(t) / 10.0;
        }
        let t = Instant::now();
        (0..100).for_each(|_| drop(paper(&f, NO).unwrap()));
        println!("a letter of 300 lines: {:.1} ms in this process, {:.1} ms in a new one, {:.1} ms in one that waits", here, fresh, ms(t) / 100.0);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// PDFs and pictures that are made to do harm, and files with random damage: Windows' own readers get them only in here
    #[test]
    fn what_windows_reads_may_break() {
        use crate::toolbox::docs::sample::{Page, pdf, pdf_of, stream, words_in};
        use crate::toolbox::zip::bomb;
        let d = crate::toolbox::test_dir("apart_pdf");
        let c = crate::toolbox::docs::sample::cfg(&d);
        let ws = d.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let zeros = [&[0x78, 0x9c][..], &bomb("", 2)].concat();
        let one = |page: &str, more: Vec<Vec<u8>>| pdf_of(&[vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(), format!("<< /Type /Page /Parent 2 0 R {} >>", page).into_bytes()], more].concat());
        let whole = "/MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /XObject << /P 5 0 R >> >>";
        let hostile = [
            ("draws_itself.pdf", one(whole, vec![stream("", b"/P Do"), stream("/Type /XObject /Subtype /Form /BBox [0 0 612 792] /Resources << /XObject << /P 5 0 R >> >>", b"/P Do /P Do /P Do")])),
            ("own_child.pdf", pdf_of(&[b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), b"<< /Type /Pages /Kids [2 0 R 2 0 R] /Count 2 >>".to_vec()])),
            ("endless_page.pdf", one("/MediaBox [0 0 612 792] /Contents 4 0 R", vec![stream("/Filter /FlateDecode", &zeros)])),
            ("huge_paper.pdf", one("/MediaBox [0 0 1000000000 1000000000] /Contents 4 0 R", vec![stream("", b"0 0 9 9 re f")])),
            ("no_paper.pdf", one("/MediaBox [0 0 0 0] /Contents 4 0 R", vec![stream("", b"0 0 9 9 re f")])),
            ("huge_picture.pdf", one(whole, vec![stream("", b"612 0 0 792 0 0 cm /P Do"), stream("/Type /XObject /Subtype /Image /Width 60000 /Height 60000 /ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /FlateDecode", &zeros)])),
            ("brackets.pdf", one("/MediaBox [0 0 612 792] /Contents 4 0 R", vec![stream("", &b"[".repeat(2_000_000))])),
            ("saves.pdf", one("/MediaBox [0 0 612 792] /Contents 4 0 R", vec![stream("", &b"q ".repeat(2_000_000))])),
        ];
        let read = |n: &str| {
            let t0 = Instant::now();
            let f = ws.join(n);
            let t = crate::toolbox::docs::text_of(&c, &f, NO).map(|l| l.0.len());
            let w = if n.ends_with("pdf") { page_words(&f, 0, 0, NO).map(|t| t.map(|t| t.len())) } else { picture(&f, WHOLE, 800, NO).map(|x| Some(x.0.rgba.len())) };
            (t0.elapsed().as_secs_f64(), t, w)
        };
        std::thread::scope(|s| {
            for (n, b) in &hostile {
                let (read, ws) = (&read, &ws);
                s.spawn(move || {
                    std::fs::write(ws.join(n), b).unwrap();
                    let (secs, t, w) = read(n);
                    println!("{}: {:.1} s, {:?}, {:?}", n, secs, t, w);
                    assert!(secs < 150.0, "{}: {}", n, secs);
                });
            }
        });
        // files with some bytes changed (FUZZ=2000 for more)
        let jpg = words_in(&ws.join("w.png"), "Pay 500 euro", 600, 400);
        let png = std::fs::read(ws.join("w.png")).unwrap();
        let kinds = [("pdf", pdf(&[Page::Text(&["Dear Ann, this is a line"]), Page::Picture(&jpg, 600, 400)])), ("jpg", jpg.clone()), ("png", png)];
        let much = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(24u32);
        let ends = Mutex::new(std::collections::BTreeMap::<String, usize>::new());
        std::thread::scope(|s| {
            for k in 0..4 {
                let (read, ws, kinds, ends) = (&read, &ws, &kinds, &ends);
                s.spawn(move || {
                    let mut n = 7u32 + k;
                    let mut next = |m: usize| { n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345); (n >> 8) as usize % m };
                    for i in (0..much).filter(|i| i % 4 == k) {
                        let (ext, b) = &kinds[(i / 4) as usize % kinds.len()];
                        let mut b = b.clone();
                        for _ in 0..=next(12) {
                            let at = next(b.len());
                            match next(4) { 0 => b.truncate(at.max(64)), 1 => { let e = (at + next(40)).min(b.len()); b.drain(at..e); } _ => b[at] = next(256) as u8 }
                        }
                        let name = format!("f{}.{}", i, ext);
                        std::fs::write(ws.join(&name), b).unwrap();
                        let (secs, t, w) = read(&name);
                        assert!(secs < 120.0, "{}: {}", name, secs);
                        let mut e = ends.lock().unwrap();
                        for r in [t.err(), w.err()] {
                            *e.entry(format!("{} {}", ext, r.unwrap_or_else(|| "read".into()))).or_insert(0) += 1;
                        }
                        let _ = std::fs::remove_file(ws.join(&name));
                    }
                });
            }
        });
        println!("{:#?}", ends.lock().unwrap());
        // a file with two pictures says so
        let gif = [&b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff"[..], &b",\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0".repeat(2), b";"].concat();
        std::fs::write(ws.join("two.gif"), gif).unwrap();
        assert_eq!(picture(&ws.join("two.gif"), WHOLE, 8, NO).unwrap().3, 2);
        // and the next one is read as if nothing had been
        std::fs::write(ws.join("good.pdf"), &kinds[0].1).unwrap();
        assert!(crate::toolbox::docs::text_of(&c, &ws.join("good.pdf"), NO).unwrap().0[0].1.contains("Dear Ann"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
