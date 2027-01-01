// A page with its parts in files of their own (scripts, styles, pictures, sounds) as one text, so that it can be opened on the phone:
// what a team made is a folder, and the phone's reader takes one page and has no way to the files or to the internet (pages.rs wraps it).
//   in it     plain scripts, styles with what they name, pictures and sounds the page names, and those that a script loads by name
//   not in it modules and other pages of the folder (a browser refuses modules to a page opened as a file as well), anything outside of the
//             folder, anything that looks like a secret by its place
// The page on this PC stays as it is: "Open it" there opens the file itself.
use crate::util::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// all of it together: the phone holds the whole page in its memory
const MOST: usize = 12_000_000;
/// so many files of the folder are looked through for pictures and sounds that a script loads
const FILES: usize = 600;

fn kind(p: &Path) -> Option<&'static str> {
    Some(match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}
/// "a/../b/c.js?v=2" -> "b/c.js". None: an address, or a way out of the folder
fn tidy(at: &str, x: &str) -> Option<String> {
    let x = x.trim().split(['?', '#']).next()?;
    let scheme = x.split('/').next().is_some_and(|h| h.contains(':'));
    if x.is_empty() || scheme || x.starts_with("//") || x.contains('\\') {
        return None;
    }
    let mut o: Vec<&str> = if x.starts_with('/') { vec![] } else { at.split('/').filter(|p| !p.is_empty()).collect() };
    for p in x.split('/') {
        match p {
            "" | "." => {}
            ".." => _ = o.pop()?,
            p => o.push(p),
        }
    }
    Some(percent(&o.join("/")))
}
fn percent(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                o.push(c);
                i += 3;
            }
            (c, _) => {
                o.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(o).unwrap_or_else(|_| s.to_string())
}
/// the attributes of a tag: (name in small letters, value, where the whole of it stands)
fn attrs(tag: &str) -> Vec<(String, String, std::ops::Range<usize>)> {
    let (b, mut i, mut out) = (tag.as_bytes(), 0, vec![]);
    while i < b.len() && !b[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let from = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        if i == from {
            break;
        }
        let name = tag[from..i].to_lowercase();
        let mut j = i;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        let mut val = String::new();
        if b.get(j) == Some(&b'=') {
            j += 1;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let (a, z) = match b.get(j) {
                Some(q @ (b'"' | b'\'')) => (j + 1, tag[j + 1..].find(*q as char).map_or(b.len(), |n| j + 1 + n)),
                _ => (j, tag[j..].find(|c: char| c.is_ascii_whitespace() || c == '>').map_or(b.len(), |n| j + n)),
            };
            val = tag[a..z].replace("&amp;", "&");
            i = (z + usize::from(a > j)).min(b.len());
        }
        out.push((name, val, from..i));
    }
    out
}
/// where a tag that begins at `i` ends (behind its ">")
fn tag_end(h: &str, i: usize) -> Option<usize> {
    let (b, mut q, mut j) = (h.as_bytes(), 0u8, i + 1);
    while j < b.len() {
        match (q, b[j]) {
            (0, c @ (b'"' | b'\'')) => q = c,
            (0, b'>') => return Some(j + 1),
            (c, d) if c == d => q = 0,
            _ => {}
        }
        j += 1;
    }
    None
}
fn find_low(h: &str, from: usize, what: &str) -> Option<usize> {
    let (b, w) = (h.as_bytes(), what.as_bytes());
    (from..(b.len() + 1).checked_sub(w.len())?).find(|&i| b[i..i + w.len()].eq_ignore_ascii_case(w))
}

struct One<'a> {
    root: PathBuf,
    /// the page's own folder below it
    at: String,
    /// may this file be in it?
    may: &'a dyn Fn(&Path) -> bool,
    room: usize,
    /// what the page names and does not get
    out: Vec<String>,
    /// everything that is a script, for the names of files in it
    code: String,
}
impl One<'_> {
    fn bytes(&mut self, rel: &str) -> Option<(PathBuf, Vec<u8>)> {
        let f = normalize(&self.root.join(rel));
        let ok = link_off_pc(&f).is_none().then(|| realpath(&f).ok()).flatten().filter(|f| f.starts_with(&self.root) && f.is_file() && (self.may)(f));
        let got = ok.and_then(|f| Some((std::fs::metadata(&f).ok().filter(|m| m.len() as usize <= self.room).and_then(|_| std::fs::read(&f).ok())?, f)));
        match got {
            Some((b, f)) if b.len() <= self.room => {
                self.room -= b.len();
                Some((f, b))
            }
            _ => {
                self.miss(rel);
                None
            }
        }
    }
    fn miss(&mut self, what: &str) {
        let w = crate::projects::one_line(what, 120);
        if self.out.len() < 20 && !self.out.contains(&w) {
            self.out.push(w);
        }
    }
    fn data(&mut self, at: &str, x: &str) -> Option<String> {
        if x.trim_start().starts_with("data:") || x.trim_start().starts_with('#') {
            return None;
        }
        let Some(rel) = tidy(at, x) else {
            self.miss(x);
            return None;
        };
        let k = kind(Path::new(&rel))?;
        let (_, b) = self.bytes(&rel)?;
        Some(format!("data:{};base64,{}", k, crate::attach::base64(&b)))
    }
    /// a sheet that takes in others: they stand where they were named. One that does not come along is said
    fn sheets(&mut self, at: &str, t: &str, deep: usize) -> String {
        let (mut o, mut last) = (String::new(), 0);
        while let Some(i) = find_low(t, last, "@import") {
            o.push_str(&t[last..i]);
            last = i + 7;
            let commented = t[..i].rfind("/*").is_some_and(|c| t[c..i].find("*/").is_none());
            // (a quoted name may hold a ";")
            let (mut q, mut end) = (None, None);
            for (n, c) in t[last..].char_indices() {
                match (q, c) {
                    (None, '"' | '\'') => q = Some(c),
                    (Some(x), c) if x == c => q = None,
                    (None, ';') => { end = Some(last + n); break; }
                    _ => {}
                }
            }
            let Some(z) = end.filter(|_| !commented) else {
                o.push_str(&t[i..last]);
                continue;
            };
            let whole = t[last..z].trim();
            let (x, how) = if find_low(whole, 0, "url(") == Some(0) {
                whole[4..].split_once(')').unwrap_or((&whole[4..], ""))
            } else {
                whole.chars().next().filter(|c| ['"', '\''].contains(c)).and_then(|c| whole[1..].split_once(c)).unwrap_or((whole, ""))
            };
            let (x, how) = (x.trim().trim_matches(['"', '\'']), how.trim());
            let rel = tidy(at, x).filter(|_| deep < 5 && !["layer", "supports"].iter().any(|w| how.to_lowercase().starts_with(w)));
            match rel.as_ref().and_then(|r| self.bytes(r)) {
                Some((_, b)) => {
                    let its = rel.unwrap().rsplit_once('/').map_or(String::new(), |x| x.0.to_string());
                    let s = self.css(&its, String::from_utf8_lossy(&b).trim_start_matches('\u{feff}'), deep + 1);
                    o.push_str(&if how.is_empty() { format!("{}\n", s) } else { format!("@media {} {{ {}\n}}\n", how, s) });
                }
                // (one that is not there has said so)
                None if rel.is_none() => self.miss(x),
                None => {}
            }
            last = z + 1;
        }
        o + &t[last..]
    }
    fn css(&mut self, at: &str, t: &str, deep: usize) -> String {
        // (the others first: what they name is looked for beside them, and is data by the time this one is read)
        let t = &self.sheets(at, t, deep);
        let (mut o, mut last) = (String::new(), 0);
        while let Some(i) = find_low(t, last, "url(") {
            let a = i + 4;
            let Some(z) = t[a..].find(')').map(|n| a + n) else { break };
            o.push_str(&t[last..a]);
            let x = t[a..z].trim().trim_matches(['"', '\'']);
            match self.data(at, x) {
                Some(d) => o.push_str(&format!("\"{}\"", d)),
                None => o.push_str(&t[a..z]),
            }
            last = z;
        }
        o.push_str(&t[last..]);
        o
    }
}

/// what of a page did not come along, in the line above it
pub fn lacking(page: String, out: &[String]) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    if out.is_empty() {
        return page;
    }
    let l: Vec<String> = out.iter().take(5).map(|x| esc(x)).collect();
    page.replacen("</p><iframe", &format!(" Not shown here: {}{}.</p><iframe", l.join(", "), if out.len() > 5 { format!(" and {} more", out.len() - 5) } else { String::new() }), 1)
}
/// the page `rel` of the folder `root` as one text, and what it names that is not in it
pub fn whole(root: &Path, rel: &str, may: &dyn Fn(&Path) -> bool) -> Result<(String, Vec<String>), String> {
    let root = realpath(root).map_err(|_| "The project's folder is not there.")?;
    let rel = tidy("", rel).ok_or("That is no page of the project.")?;
    let at = rel.rsplit_once('/').map_or(String::new(), |x| x.0.to_string());
    let mut me = One { root, at: at.clone(), may, room: MOST, out: vec![], code: String::new() };
    let Some((_, b)) = me.bytes(&rel) else { return Err("The page is not there any more, or it is too large for the phone.".into()) };
    let h = String::from_utf8_lossy(&b).into_owned();
    let (mut o, mut last, mut i, mut late, mut head) = (String::with_capacity(h.len() * 2), 0, 0, String::new(), None);
    while let Some(n) = h[i..].find('<') {
        let a = i + n;
        if h[a..].starts_with("<!--") {
            i = h[a..].find("-->").map_or(h.len(), |n| a + n + 3);
            continue;
        }
        // ("Health < 10" begins no tag)
        if !h[a + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            i = a + 1;
            continue;
        }
        let Some(z) = tag_end(&h, a) else { break };
        let tag = &h[a + 1..z - 1];
        let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        i = z;
        let l = attrs(tag);
        let get = |k: &str| l.iter().find(|x| x.0 == k).map(|x| x.1.as_str());
        // the tag without some of its attributes, or with one changed
        let with = |gone: &[&str], new: &[(std::ops::Range<usize>, String)]| {
            let (mut t, mut p) = (String::from("<"), 0);
            for (k, _, r) in &l {
                let put = new.iter().find(|x| x.0 == *r).map(|x| x.1.as_str());
                if put.is_some() || gone.contains(&k.as_str()) {
                    t.push_str(&tag[p..r.start]);
                    t.push_str(put.unwrap_or(""));
                    p = r.end;
                }
            }
            t + &tag[p..] + ">"
        };
        match name.as_str() {
            "head" => {
                o.push_str(&h[last..z]);
                (last, head) = (z, Some(o.len()));
            }
            "script" => {
                let end = find_low(&h, z, "</script").unwrap_or(h.len());
                let close = tag_end(&h, end).unwrap_or(h.len());
                i = close;
                let Some(src) = get("src") else {
                    me.code.push_str(&h[z..end]);
                    continue;
                };
                if get("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("module")) {
                    me.miss(src);
                    continue;
                }
                let got = tidy(&me.at, src).and_then(|r| me.bytes(&r));
                o.push_str(&h[last..a]);
                last = close;
                let Some((_, b)) = got else {
                    me.miss(src);
                    continue;
                };
                let text = String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string();
                me.code.push_str(&text);
                // (a word "</script" in it would end it; "<\/script" is the same word to a script. "<!--" begins a mode of its own)
                let mut t = text;
                while let Some(n) = find_low(&t, 0, "</script") {
                    t.replace_range(n..n + 2, "<\\/");
                }
                let one = format!("{}{}\n</script>", with(&["src", "defer", "async", "integrity", "crossorigin"], &[]), t.replace("<!--", "<\\!--"));
                // (one that waits for the whole page still does)
                if get("defer").is_some() || get("async").is_some() { late.push_str(&one) } else { o.push_str(&one) }
            }
            "style" => {
                let end = find_low(&h, z, "</style").unwrap_or(h.len());
                o.push_str(&h[last..z]);
                let t = me.css(&at, &h[z..end], 0);
                o.push_str(&t);
                (last, i) = (end, end);
            }
            "link" => {
                let r = get("rel").unwrap_or("").to_lowercase();
                o.push_str(&h[last..a]);
                last = z;
                if r.split_whitespace().any(|w| w == "stylesheet") {
                    let href = get("href").unwrap_or("");
                    let rel = tidy(&me.at, href);
                    match rel.as_ref().and_then(|r| me.bytes(r)) {
                        Some((_, b)) => {
                            let its = rel.unwrap().rsplit_once('/').map_or(String::new(), |x| x.0.to_string());
                            let t = me.css(&its, String::from_utf8_lossy(&b).trim_start_matches('\u{feff}'), 0).replace("</style", "<\\/style");
                            let media = get("media").filter(|m| !m.contains('"')).map(|m| format!(" media=\"{}\"", m)).unwrap_or_default();
                            o.push_str(&format!("<style{}>{}\n</style>", media, t.trim_start_matches('\u{feff}')));
                        }
                        None => me.miss(href),
                    }
                }
            }
            "iframe" | "embed" | "object" => {
                if let Some(x) = get("src").or(get("data")).filter(|x| !x.is_empty() && !x.starts_with("about:")) {
                    me.miss(x);
                }
            }
            "img" | "audio" | "video" | "source" | "input" | "track" | "image" => {
                let mut new = vec![];
                for (k, v, r) in l.iter().filter(|x| matches!(x.0.as_str(), "src" | "poster") || name == "image" && matches!(x.0.as_str(), "href" | "xlink:href")) {
                    if let Some(d) = me.data(&at, v) {
                        new.push((r.clone(), format!("{}=\"{}\"", k, d)));
                    }
                }
                // (the same picture in several sizes: one is enough, and none where the picture itself is there)
                if let Some((_, v, r)) = l.iter().find(|x| x.0 == "srcset" && !x.1.trim_start().starts_with("data:")) {
                    let first = v.split(',').next().and_then(|v| v.split_whitespace().next()).unwrap_or("");
                    let own = new.is_empty().then(|| me.data(&at, first)).flatten();
                    new.push((r.clone(), own.map(|d| format!("srcset=\"{}\"", d)).unwrap_or_default()));
                }
                if !new.is_empty() {
                    o.push_str(&h[last..a]);
                    o.push_str(&with(&[], &new));
                    last = z;
                }
            }
            // (a drawing out of a file of drawings: a page can take it from nothing but a file, so it is only said)
            "use" => {
                if let Some(x) = get("href").or(get("xlink:href")).filter(|x| !x.trim_start().starts_with('#') && !x.trim().is_empty()) {
                    me.miss(x);
                }
            }
            "a" => {
                if let Some(x) = get("href").filter(|x| !x.starts_with('#')).and_then(|x| tidy(&at, x)).filter(|x| x.to_lowercase().ends_with(".html") && *x != rel) {
                    me.miss(&x);
                }
            }
            _ => {}
        }
        // a picture behind a part of the page, in the part itself. (Of a tag that was changed already, or that is gone, nothing is left to change)
        if last <= a && let Some((_, v, r)) = l.iter().find(|x| x.0 == "style" && find_low(&x.1, 0, "url(").is_some()) {
            let t = me.css(&at, &v.replace("&quot;", "\""), 0);
            o.push_str(&h[last..a]);
            o.push_str(&with(&[], &[(r.clone(), format!("style=\"{}\"", t.replace('"', "&quot;")))]));
            last = z;
        }
    }
    o.push_str(&h[last..]);
    if !late.is_empty() {
        let n = o.to_ascii_lowercase().rfind("</body").unwrap_or(o.len());
        o.insert_str(n, &late);
    }
    let help = helper(&mut me);
    let n = head.unwrap_or_else(|| if h.trim_start().to_ascii_lowercase().starts_with("<!doctype") { o.find('>').map_or(0, |n| n + 1) } else { 0 });
    o.insert_str(n, &help);
    Ok((o, me.out))
}
/// runs before everything of the page: gives it the pictures and sounds that its scripts load by name, and something to remember in
/// where the reader has no store (what it remembers is gone when it is closed)
fn helper(me: &mut One) -> String {
    let base = normalize(&me.root.join(&me.at));
    let mut todo = vec![base.clone()];
    let (mut seen, mut map) = (0, BTreeMap::new());
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (p, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let Ok(t) = e.file_type() else { continue };
            seen += 1;
            if seen > FILES {
                break;
            }
            if t.is_dir() && !n.starts_with('.') && n != "node_modules" {
                todo.push(p);
            } else if t.is_file() && kind(&p).is_some() && me.code.contains(&n) {
                let Ok(x) = p.strip_prefix(&base) else { continue };
                let key = x.to_string_lossy().replace('\\', "/");
                if let Some(d) = me.data(&me.at.clone(), &key.replace('%', "%25")) {
                    map.insert(key, d);
                }
            }
        }
    }
    let map = serde_json::to_string(&map).unwrap_or_else(|_| "{}".into()).replace("</", "<\\/");
    format!("<script>{}</script>", HELP.replace("/*files*/{}", &map))
}
const HELP: &str = r#"(()=>{const M=/*files*/{};
const K=u=>{try{const o=[];for(const p of decodeURI(String(u).split(/[?#]/)[0]).split('/')){if(p==='..')o.pop();else if(p&&p!=='.')o.push(p)}return M[o.join('/')]||u}catch(e){return u}};
if(Object.keys(M).length){for(const c of [HTMLImageElement,HTMLMediaElement,HTMLSourceElement]){const d=Object.getOwnPropertyDescriptor(c.prototype,'src');Object.defineProperty(c.prototype,'src',{...d,set(v){d.set.call(this,K(v))}})}
const S=Element.prototype.setAttribute;Element.prototype.setAttribute=function(n,v){return S.call(this,n,/^(src|poster)$/i.test(n)?K(v):v)};
const A=window.Audio;const B=function(u){const a=new A();if(u!==undefined)a.src=u;return a};B.prototype=A.prototype;window.Audio=B}
try{window.localStorage.length}catch(e){const m=()=>{const o=new Map();return{getItem:k=>o.has(String(k))?o.get(String(k)):null,setItem:(k,v)=>{o.set(String(k),String(v))},removeItem:k=>{o.delete(String(k))},clear:()=>o.clear(),key:n=>[...o.keys()][n]??null,get length(){return o.size}}};
for(const n of ['localStorage','sessionStorage'])Object.defineProperty(window,n,{value:m(),configurable:true})}})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &[u8])]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vabrik-onefile-{}", rand_hex(4)));
        for (f, t) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }
    #[test]
    fn a_page_with_its_parts_becomes_one_text() {
        let page = "<!doctype html><html><head><title>Pond</title><link rel=\"icon\" href=\"i.png\"><link rel=stylesheet href='css/a.css?v=2'>\n<script defer src=\"js/late.js\"></script></head><body><!-- <script src=\"no.js\"></script> -->\
<img alt=\"a > b\" src=\"art/frog.png\"><script src=\"js/now.js\"></script><a href=\"help.html\">Help</a></body></html>";
        let d = folder(&[
            ("web/index.html", page.as_bytes()),
            ("web/css/a.css", b"body{background:url(../art/pond.png)} i{background:url('https://a.b/c.png')}"),
            ("web/js/now.js", b"var a = '</script>'; new Audio('art/croak.mp3')"),
            ("web/js/late.js", b"document.body.id = 'x'"),
            ("web/art/frog.png", b"FROG"),
            ("web/art/pond.png", b"POND"),
            ("web/art/croak.mp3", b"CROAK"),
            ("web/art/unused.png", b"UNUSED"),
        ]);
        let (h, out) = whole(&d, "web/index.html", &|_| true).unwrap();
        let b = |t: &str| crate::attach::base64(t.as_bytes());
        assert!(h.contains(&format!("src=\"data:image/png;base64,{}\"", b("FROG"))) && h.contains("alt=\"a > b\""), "{}", h);
        assert!(h.contains(&format!("url(\"data:image/png;base64,{}\")", b("POND"))) && h.contains("url('https://a.b/c.png')"), "{}", h);
        assert!(h.contains("var a = '<\\/script>'") && h.contains(&format!("\"art/croak.mp3\":\"data:audio/mpeg;base64,{}\"", b("CROAK"))) && !h.contains(&b("UNUSED")), "{}", h);
        // what waits for the whole page stands behind it, the helper before all of it, and what is commented out stays so
        assert!(h.find("document.body.id").unwrap() > h.find("Help</a>").unwrap() && h.find("const M=").unwrap() < h.find("<title>").unwrap() && h.contains("<!-- <script src=\"no.js\"></script> -->"), "{}", h);
        assert!(!h.contains("src=\"js/") && !h.contains("a.css") && !h.contains("i.png"), "{}", h);
        assert_eq!(out, ["https://a.b/c.png", "web/help.html"]);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn pictures_in_every_place_and_words_with_a_sign() {
        let page = "<!doctype html><title>x</title><style>@import 'css/more.css' print; @import url(css/gone.css); b{color:red}</style><p>Health < 10? Don't panic</p><div class=a style=\"color:red; background: url('art/a.png')\">x</div><img srcset=\"art/b.png 1x, art/a.png 2x\"><img src=\"art/a.png\" srcset=\"art/b.png 2x\"><svg><image href=\"art/c.png\"/></svg><iframe src=\"other.html\"></iframe><script src=\"game.js\"></script>";
        let d = folder(&[("index.html", page.as_bytes()), ("css/more.css", b"i{background:url(../art/d.png)}"), ("art/a.png", b"AAA"), ("art/b.png", b"BBB"), ("art/c.png", b"CCC"), ("art/d.png", b"DDD"), ("game.js", b"play()")]);
        let (h, out) = whole(&d, "index.html", &|_| true).unwrap();
        let b = |t: &str| format!("data:image/png;base64,{}", crate::attach::base64(t.as_bytes()));
        assert!(h.contains(&format!("@media print {{ i{{background:url(\"{}\")}}", b("DDD"))) && h.contains("b{color:red}"), "{}", h);
        assert!(h.contains(&format!("<div class=a style=\"color:red; background: url(&quot;{}&quot;)\">x</div>", b("AAA"))), "{}", h);
        assert!(h.contains(&format!("<img srcset=\"{}\">", b("BBB"))) && h.contains(&format!("<img src=\"{}\" >", b("AAA"))) && h.contains(&format!("<image href=\"{}\"/>", b("CCC"))), "{}", h);
        assert!(h.contains("play()") && h.contains("Health < 10? Don't panic"), "{}", h);
        assert_eq!(out, ["css/gone.css", "other.html"]);
    }
    #[test]
    fn sheets_that_take_in_others_and_pictures_in_sizes_come_along() {
        let d = folder(&[
            ("i.html", b"<style>@import 'css/a.css'; b{c:d}</style><img src='p.png' srcset='p.png 1x, p2.png 2x'><picture><source srcset=\"p2.png 100w, p.png\"></picture>"),
            ("css/a.css", b"/* @import 'no.css'; */@import url(\"deep/b.css\") screen;@import \"gone.css\";@import url(https://a.b/f.css);@import 'a.css';i{background:url(x.png)}"),
            ("css/deep/b.css", b"u{background:url(y.png)}"), ("css/x.png", b"XX"), ("css/deep/y.png", b"YY"), ("p.png", b"PP"), ("p2.png", b"P2"),
        ]);
        let (h, out) = whole(&d, "i.html", &|_| true).unwrap();
        let b = |t: &str| format!("data:image/png;base64,{}", crate::attach::base64(t.as_bytes()));
        assert!(h.contains(&format!("@media screen {{ u{{background:url(\"{}\")}}", b("YY"))) && h.contains(&b("XX")) && h.contains("b{c:d}") && h.contains("/* @import 'no.css'; */"), "{}", h);
        assert!(h.contains(&format!("srcset=\"{}\"", b("P2"))) && h.contains(&b("PP")) && !h.contains("2x") && !h.contains("100w"), "{}", h);
        assert!(["css/gone.css", "https://a.b/f.css"].iter().all(|x| out.iter().any(|o| o == x)) && !out.iter().any(|o| o.contains("no.css")), "{:?}", out);
        let t = lacking(crate::pages::wrapped("P", "P", &h, false), &["<b>.css".into()]);
        assert!(t.contains("Not shown here: &lt;b&gt;.css.</p><iframe"), "{}", t);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn nothing_from_outside_and_nothing_closed_gets_in() {
        let d = folder(&[("in/index.html", b"<img src='../out.png'><img src='/../out.png'><img src='c:/out.png'><img src='key.png'><script src='//a.b/c.js'></script><script type=module src='m.js'></script>"), ("out.png", b"OUT"), ("in/key.png", b"KEY"), ("in/m.js", b"M")]);
        let own = folder(&[("a.html", b"<svg><use href='#x'/><use xlink:href='signs.svg#x'/></svg>")]);
        assert_eq!(whole(&own, "a.html", &|_| true).unwrap().1, ["signs.svg#x"]);
        let _ = std::fs::remove_dir_all(own);
        let (h, out) = whole(&d.join("in"), "index.html", &|f| !f.ends_with("key.png")).unwrap();
        for x in ["OUT", "KEY"] {
            assert!(!h.contains(&crate::attach::base64(x.as_bytes())), "{}", h);
        }
        assert_eq!(out, ["../out.png", "/../out.png", "c:/out.png", "key.png", "//a.b/c.js", "m.js"]);
        assert!(whole(&d.join("in"), "../in/index.html", &|_| true).is_err() && whole(&d.join("in"), "gone.html", &|_| true).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
    /// by hand: OD_PAGE = the page's file, OD_OUT = where the phone's text goes, to look at it in a browser
    #[test]
    #[ignore]
    fn a_real_page() {
        let (p, o) = (PathBuf::from(std::env::var("OD_PAGE").unwrap()), std::env::var("OD_OUT").unwrap());
        let (h, out) = whole(p.parent().unwrap(), p.file_name().unwrap().to_str().unwrap(), &|_| true).unwrap();
        println!("{} bytes, not in it: {:?}", h.len(), out);
        std::fs::write(o, crate::pages::wrapped("A project", "A page", &h, false)).unwrap();
    }
    #[test]
    fn odd_pages_end() {
        for t in ["<", "<script src=x", "<img src=\"", "<style>", "a <b", "<script src='a.js'>", "\u{e4}<\u{e4} src=\u{e4}>"] {
            let d = folder(&[("i.html", t.as_bytes())]);
            assert!(whole(&d, "i.html", &|_| true).is_ok(), "{}", t);
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
