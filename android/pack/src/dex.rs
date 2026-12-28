// classes.dex, written byte by byte: the few Java classes that Android insists on. Each takes the place of one of Android's own
// classes, has no fields and no code but a constructor that passes on what it is given, and answers with native methods, which are
// Rust (../../src: platform.rs, ime.rs, viewer.rs). In Java, one of them would be
//
//   public class Field extends android.widget.EditText {
//       static { System.loadLibrary("vabrik_phone"); }
//       public Field(Context c) { super(c); }
//       protected native void onTextChanged(CharSequence text, int start, int before, int after);
//       ...
//   }
//
// `classes` lists them all. Layout and rules: source.android.com, "Dalvik executable format" (version 035). `check` reads the
// finished file back the way the phone's own verifier does (sizes, order of the tables, map, checksums, code) and lists what is in it.
use std::collections::BTreeMap;

const PUBLIC: u32 = 0x1;
const PROTECTED: u32 = 0x4;
const STATIC: u32 = 0x8;
const NATIVE: u32 = 0x100;
const CONSTRUCTOR: u32 = 0x10000;
const NONE: u32 = 0xffff_ffff;
const HEAD: usize = 0x70;

fn p16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn p32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn uleb(o: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            o.push(b);
            return;
        }
        o.push(b | 0x80);
    }
}
fn align(o: &mut Vec<u8>) {
    while !o.len().is_multiple_of(4) {
        o.push(0);
    }
}
fn adler32(b: &[u8]) -> u32 {
    let (mut x, mut y) = (1u32, 0u32);
    for c in b {
        x = (x + *c as u32) % 65521;
        y = (y + x) % 65521;
    }
    y << 16 | x
}
fn sha1(b: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let mut m = b.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&(b.len() as u64 * 8).to_be_bytes());
    for c in m.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, x) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => (b & c | !b & d, 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => (b & c | b & d | c & d, 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*x);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (x, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(v);
        }
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

/// "app.x.Pick" or "app/x/Pick" -> "Lapp/x/Pick;"
fn of(class: &str) -> String {
    format!("L{};", class.replace('.', "/"))
}

/// one class of ours
pub struct Class {
    pub name: String,
    /// Android's class it stands in for
    pub parent: &'static str,
    /// what its constructor takes and passes on
    pub init: &'static str,
    /// its native methods: "name(arguments)result", as Java writes them down, and whether anyone may call them (as in the parent)
    pub natives: &'static [(&'static str, bool)],
}
/// the app's classes. A method's name and types must be the parent's to the letter (japi.rs compares them with the SDK)
pub fn classes(pkg: &str) -> Vec<Class> {
    let c = |n: &str, parent, init, natives| Class { name: format!("{}.{}", pkg, n), parent, init, natives };
    vec![
        // asks the system's file picker, photo picker or camera (platform.rs)
        c("Pick", "android/app/Activity", "", &[("onCreate(Landroid/os/Bundle;)V", false), ("onActivityResult(IILandroid/content/Intent;)V", false)]),
        // what a tapped notice opens: it tells the app which one it was and brings it to the front (droid.rs)
        c("Tap", "android/app/Activity", "", &[("onCreate(Landroid/os/Bundle;)V", false)]),
        // what Google's push service brings, and Play services' answer when the app asks for an address there (google.rs)
        c("Push", "android/content/BroadcastReceiver", "", &[("onReceive(Landroid/content/Context;Landroid/content/Intent;)V", true)]),
        c("Reply", "android/os/Handler", "Landroid/os/Looper;", &[("handleMessage(Landroid/os/Message;)V", true)]),
        // the real text field behind the drawn one, and what the keyboard sees of it (ime.rs)
        c(
            "Field",
            "android/widget/EditText",
            "Landroid/content/Context;",
            &[
                ("onTextChanged(Ljava/lang/CharSequence;III)V", false),
                ("onSelectionChanged(II)V", false),
                ("onSizeChanged(IIII)V", false),
                ("onApplyWindowInsets(Landroid/view/WindowInsets;)Landroid/view/WindowInsets;", true),
                ("onWindowFocusChanged(Z)V", true),
                ("onEditorAction(I)V", true),
                ("onCreateInputConnection(Landroid/view/inputmethod/EditorInfo;)Landroid/view/inputmethod/InputConnection;", true),
            ],
        ),
        c("Keys", "android/view/inputmethod/InputConnectionWrapper", "Landroid/view/inputmethod/InputConnection;Z", &[("sendKeyEvent(Landroid/view/KeyEvent;)Z", true)]),
        // how high the keyboard stands while it moves (Android 11 and later; never touched before that)
        c(
            "Glide",
            "android/view/WindowInsetsAnimation$Callback",
            "I",
            &[
                ("onPrepare(Landroid/view/WindowInsetsAnimation;)V", true),
                ("onProgress(Landroid/view/WindowInsets;Ljava/util/List;)Landroid/view/WindowInsets;", true),
                ("onStart(Landroid/view/WindowInsetsAnimation;Landroid/view/WindowInsetsAnimation$Bounds;)Landroid/view/WindowInsetsAnimation$Bounds;", true),
                ("onEnd(Landroid/view/WindowInsetsAnimation;)V", true),
            ],
        ),
        // the window for pages a model made, in a process of its own without a network (viewer.rs)
        c(
            "Page",
            "android/app/Activity",
            "",
            &[("onCreate(Landroid/os/Bundle;)V", false), ("onPause()V", false), ("onResume()V", false), ("onDestroy()V", false), ("onNavigateUp()Z", true)],
        ),
        c(
            "PageLinks",
            "android/webkit/WebViewClient",
            "",
            &[
                ("shouldOverrideUrlLoading(Landroid/webkit/WebView;Landroid/webkit/WebResourceRequest;)Z", true),
                ("onRenderProcessGone(Landroid/webkit/WebView;Landroid/webkit/RenderProcessGoneDetail;)Z", true),
            ],
        ),
        c("PageWords", "android/webkit/WebChromeClient", "", &[("onConsoleMessage(Landroid/webkit/ConsoleMessage;)Z", true)]),
    ]
}

/// "IILandroid/x/Y;[I" -> its types, one by one
pub fn types_of(s: &str) -> Vec<String> {
    let (mut out, mut from) = (vec![], 0);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'[' => {}
            b'L' => {
                while i < b.len() && b[i] != b';' {
                    i += 1;
                }
                out.push(s[from..(i + 1).min(b.len())].to_string());
                from = i + 1;
            }
            _ => {
                out.push(s[from..=i].to_string());
                from = i + 1;
            }
        }
        i += 1;
    }
    out
}
/// a method as it is called: its class, its name, what it takes, what it gives back
type M = (String, String, Vec<String>, String);
/// "name(arguments)result" of a class
fn method(class: &str, m: &str) -> M {
    let (name, rest) = m.split_once('(').unwrap();
    let (args, ret) = rest.split_once(')').unwrap();
    (class.to_string(), name.to_string(), types_of(args), ret.to_string())
}

pub fn write(classes: &[Class], lib: &str) -> Vec<u8> {
    let load = method(&of("java.lang.System"), "loadLibrary(Ljava/lang/String;)V");
    // of each class: itself, its parent, and its methods (made ready, made, the parent's made, native ones)
    struct Mine {
        me: String,
        above: String,
        clinit: M,
        init: M,
        up: M,
        natives: Vec<(M, u32)>,
    }
    let mine: Vec<Mine> = classes
        .iter()
        .map(|c| {
            let (me, above) = (of(&c.name), of(c.parent));
            let init = format!("<init>({})V", c.init);
            Mine {
                clinit: method(&me, "<clinit>()V"),
                init: method(&me, &init),
                up: method(&above, &init),
                natives: c.natives.iter().map(|(m, all)| (method(&me, m), NATIVE | if *all { PUBLIC } else { PROTECTED })).collect(),
                me,
                above,
            }
        })
        .collect();
    let mut methods: Vec<M> = vec![load.clone()];
    for c in &mine {
        methods.extend([c.clinit.clone(), c.init.clone(), c.up.clone()]);
        methods.extend(c.natives.iter().map(|n| n.0.clone()));
    }

    // the tables are sorted, and everything names a thing by its place in its table
    let short = |t: &str| if t.starts_with(['L', '[']) { "L".to_string() } else { t.to_string() };
    let shorty = |p: &[String], r: &str| format!("{}{}", short(r), p.iter().map(|t| short(t)).collect::<String>());
    let mut types: Vec<String> = mine.iter().flat_map(|c| [c.me.clone(), c.above.clone()]).collect();
    types.extend(methods.iter().flat_map(|m| m.2.iter().chain([&m.0, &m.3]).cloned().collect::<Vec<_>>()));
    types.sort();
    types.dedup();
    let mut strings: Vec<String> = types.clone();
    strings.extend(methods.iter().flat_map(|m| [m.1.clone(), shorty(&m.2, &m.3)]));
    strings.push(lib.to_string());
    strings.sort();
    strings.dedup();
    let s = |x: &str| strings.binary_search_by(|y| y.as_str().cmp(x)).unwrap() as u32;
    let t = |x: &str| types.binary_search_by(|y| y.as_str().cmp(x)).unwrap() as u32;
    // what methods take and give back, in the order of the result, then of the arguments
    let mut protos: Vec<(String, Vec<String>)> = methods.iter().map(|m| (m.3.clone(), m.2.clone())).collect();
    protos.sort_by_key(|(r, p)| (t(r), p.iter().map(|x| t(x)).collect::<Vec<_>>()));
    protos.dedup();
    let pr = |m: &M| protos.iter().position(|(r, p)| *r == m.3 && *p == m.2).unwrap() as u32;
    methods.sort_by_key(|m| (t(&m.0), s(&m.1), pr(m)));
    methods.dedup();
    let mi = |x: &M| methods.iter().position(|m| m == x).unwrap() as u32;

    // where the tables stand
    let at_strings = HEAD;
    let at_types = at_strings + 4 * strings.len();
    let at_protos = at_types + 4 * types.len();
    let at_methods = at_protos + 12 * protos.len();
    let at_class = at_methods + 8 * methods.len();
    let at_data = at_class + 32 * mine.len();

    // the data behind them; every list of one kind stands together, and the map at the end names them all
    let mut d: Vec<u8> = vec![];
    let here = |d: &Vec<u8>| (at_data + d.len()) as u32;
    let mut lists: BTreeMap<Vec<String>, u32> = BTreeMap::new();
    let mut first_list = 0;
    for (_, p) in protos.iter().filter(|(_, p)| !p.is_empty()) {
        if lists.contains_key(p) {
            continue;
        }
        align(&mut d);
        if first_list == 0 {
            first_list = here(&d);
        }
        lists.insert(p.clone(), here(&d));
        p32(&mut d, p.len() as u32);
        p.iter().for_each(|x| p16(&mut d, t(x) as u16));
    }
    // code: registers, of them arguments, the most a call takes, no handlers, no debug information, the instructions
    let code = |d: &mut Vec<u8>, args: u16, ins: &[u16]| -> u32 {
        align(d);
        let at = here(d);
        [args.max(1), args, args.max(1), 0].iter().for_each(|v| p16(d, *v));
        p32(d, 0);
        p32(d, ins.len() as u32);
        ins.iter().for_each(|v| p16(d, *v));
        at
    };
    let codes: Vec<(u32, u32)> = mine
        .iter()
        .map(|c| {
            // const-string v0, lib; invoke-static {v0}, System.loadLibrary; return-void
            let a = code(&mut d, 0, &[0x001a, s(lib) as u16, 0x1071, mi(&load) as u16, 0x0000, 0x000e]);
            // invoke-direct {v0, v1, ...}, the parent's <init>; return-void (at most three arguments of one register each)
            let n = 1 + c.init.2.len() as u16;
            assert!(n <= 4 && c.init.2.iter().all(|x| x != "J" && x != "D"));
            (a, code(&mut d, n, &[0x0070 | n << 12, mi(&c.up) as u16, 0x3210 & ((1u32 << (4 * n as u32)) - 1) as u16, 0x000e]))
        })
        .collect();
    let mut at_text = vec![];
    for x in &strings {
        at_text.push(here(&d));
        uleb(&mut d, x.encode_utf16().count() as u32);
        d.extend_from_slice(x.as_bytes());
        d.push(0);
    }
    // the classes: no fields, two methods of its own each, then those that take the place of the parent's
    let group = |d: &mut Vec<u8>, mut l: Vec<(u32, u32, u32)>| {
        l.sort();
        let mut before = 0;
        for (i, flags, code) in l {
            uleb(d, i - before);
            uleb(d, flags);
            uleb(d, code);
            before = i;
        }
    };
    let mut members = vec![];
    for (c, (c_clinit, c_init)) in mine.iter().zip(&codes) {
        members.push(here(&d));
        [0, 0, 2, c.natives.len() as u32].iter().for_each(|v| uleb(&mut d, *v));
        group(&mut d, vec![(mi(&c.clinit), STATIC | CONSTRUCTOR, *c_clinit), (mi(&c.init), PUBLIC | CONSTRUCTOR, *c_init)]);
        group(&mut d, c.natives.iter().map(|(m, f)| (mi(m), *f, 0)).collect());
    }
    align(&mut d);
    let at_map = here(&d);
    let map: [(u16, usize, u32); 11] = [
        (0x0000, 1, 0),
        (0x0001, strings.len(), at_strings as u32),
        (0x0002, types.len(), at_types as u32),
        (0x0003, protos.len(), at_protos as u32),
        (0x0005, methods.len(), at_methods as u32),
        (0x0006, mine.len(), at_class as u32),
        (0x1001, lists.len(), first_list),
        (0x2001, 2 * mine.len(), codes[0].0),
        (0x2002, strings.len(), at_text[0]),
        (0x2000, mine.len(), members[0]),
        (0x1000, 1, at_map),
    ];
    p32(&mut d, map.len() as u32);
    for (kind, n, at) in map {
        p16(&mut d, kind);
        p16(&mut d, 0);
        p32(&mut d, n as u32);
        p32(&mut d, at);
    }

    let mut o = b"dex\n035\0".to_vec();
    o.resize(32, 0);
    let end = (at_data + d.len()) as u32;
    for v in [end, HEAD as u32, 0x12345678, 0, 0, at_map] {
        p32(&mut o, v);
    }
    for (n, at) in [(strings.len(), at_strings), (types.len(), at_types), (protos.len(), at_protos), (0, 0), (methods.len(), at_methods), (mine.len(), at_class), (d.len(), at_data)] {
        p32(&mut o, n as u32);
        p32(&mut o, at as u32);
    }
    at_text.iter().for_each(|v| p32(&mut o, *v));
    types.iter().for_each(|x| p32(&mut o, s(x)));
    for (r, p) in &protos {
        [s(&shorty(p, r)), t(r), lists.get(p).copied().unwrap_or(0)].iter().for_each(|v| p32(&mut o, *v));
    }
    for m in &methods {
        p16(&mut o, t(&m.0) as u16);
        p16(&mut o, pr(m) as u16);
        p32(&mut o, s(&m.1));
    }
    for (c, at) in mine.iter().zip(&members) {
        for v in [t(&c.me), PUBLIC, t(&c.above), 0, NONE, 0, *at, 0] {
            p32(&mut o, v);
        }
    }
    o.extend(d);
    let sig = sha1(&o[32..]);
    o[12..32].copy_from_slice(&sig);
    let sum = adler32(&o[12..]);
    o[8..12].copy_from_slice(&sum.to_le_bytes());
    o
}

/// reads a dex file back and gives its methods in words ("class: name(arguments) flags code"), or what is wrong with it
pub fn check(b: &[u8]) -> Result<Vec<String>, String> {
    let bad = |w: &str| Err::<(), String>(format!("classes.dex: {}", w));
    let u16at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).ok_or("classes.dex: short");
    let u32at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).ok_or("classes.dex: short");
    let num = |o: &mut usize| -> Result<u32, String> {
        let (mut v, mut n) = (0u32, 0);
        loop {
            let c = *b.get(*o).ok_or("classes.dex: short")?;
            *o += 1;
            v |= ((c & 0x7f) as u32) << n;
            n += 7;
            if c < 0x80 {
                return Ok(v);
            }
            if n > 28 {
                return Err("classes.dex: a number is too long".into());
            }
        }
    };
    if b.get(..8) != Some(&b"dex\n035\0"[..]) || u32at(32)? as usize != b.len() || u32at(36)? != 0x70 || u32at(40)? != 0x12345678 || u32at(44)? != 0 {
        bad("its head")?;
    }
    if u32at(8)? != adler32(&b[12..]) || b[12..32] != sha1(&b[32..]) {
        bad("its checksums")?;
    }
    let map = u32at(52)? as usize;
    let table = |i: usize| -> Result<(usize, usize), String> { Ok((u32at(56 + i * 8)? as usize, u32at(60 + i * 8)? as usize)) };
    let (ns, os) = table(0)?;
    let (nt, ot) = table(1)?;
    let (np, op) = table(2)?;
    let (nf, _) = table(3)?;
    let (nm, om) = table(4)?;
    let (nc, oc) = table(5)?;
    let (nd, od) = table(6)?;
    if nf != 0 || nc == 0 || od + nd != b.len() || [os, os + ns * 4, ot + nt * 4, op + np * 12, om + nm * 8, oc + nc * 32] != [0x70, ot, op, om, oc, od] {
        bad("its tables do not follow each other")?;
    }
    // the map: every part once, in the order it stands in the file, and as many as the head says
    let n = u32at(map)? as usize;
    let parts: Vec<(u16, usize, usize)> = (0..n).map(|i| Ok::<_, &str>((u16at(map + 4 + i * 12)?, u32at(map + 8 + i * 12)? as usize, u32at(map + 12 + i * 12)? as usize))).collect::<Result<_, _>>()?;
    if map % 4 != 0 || map + 4 + n * 12 != b.len() || parts.windows(2).any(|w| w[0].2 >= w[1].2) || parts.first() != Some(&(0, 1, 0)) || parts.last() != Some(&(0x1000, 1, map)) {
        bad("its map")?;
    }
    for want in [(1, ns, os), (2, nt, ot), (3, np, op), (5, nm, om), (6, nc, oc)] {
        if !parts.contains(&want) {
            bad("its map and its head differ")?;
        }
    }
    let part = |k: u16| parts.iter().find(|p| p.0 == k).copied().unwrap_or((k, 0, 0));
    let mut strings = vec![];
    let mut at = part(0x2002).2;
    for i in 0..ns {
        if u32at(os + i * 4)? as usize != at {
            bad("a text is not where the table says")?;
        }
        let len = num(&mut at)? as usize;
        let t = b.get(at..at + len).ok_or("classes.dex: short")?;
        if b.get(at + len) != Some(&0) || !t.is_ascii() || t.contains(&0) {
            bad("a text")?;
        }
        strings.push(String::from_utf8_lossy(t).into_owned());
        at += len + 1;
    }
    let sorted = |v: &[u32]| v.windows(2).all(|w| w[0] < w[1]);
    let tys: Vec<u32> = (0..nt).map(|i| u32at(ot + i * 4)).collect::<Result<_, _>>()?;
    if strings.windows(2).any(|w| w[0] >= w[1]) || !sorted(&tys) || tys.iter().any(|t| *t as usize >= ns) {
        bad("its texts or types are out of order")?;
    }
    let ty = |i: usize| tys.get(i).map(|t| strings[*t as usize].clone()).ok_or("classes.dex: no such type");
    let mut protos: Vec<(u32, Vec<u16>)> = vec![];
    for i in 0..np {
        let (sh, ret, args) = (u32at(op + i * 12)? as usize, u32at(op + i * 12 + 4)?, u32at(op + i * 12 + 8)? as usize);
        let l: Vec<u16> = if args == 0 { vec![] } else { (0..u32at(args)? as usize).map(|k| u16at(args + 4 + k * 2)).collect::<Result<_, _>>()? };
        let mut want = String::new();
        for a in [ret as usize].into_iter().chain(l.iter().map(|a| *a as usize)) {
            let t = ty(a)?;
            want.push(if t.starts_with(['L', '[']) { 'L' } else { t.chars().next().unwrap_or('?') });
        }
        if args % 4 != 0 || strings.get(sh) != Some(&want) {
            bad("what a method takes")?;
        }
        protos.push((ret, l));
    }
    if protos.windows(2).any(|w| w[0] >= w[1]) {
        bad("what methods take is out of order")?;
    }
    let (mut names, mut takes) = (vec![], vec![]);
    let mut order = vec![];
    for i in 0..nm {
        let (c, p, n) = (u16at(om + i * 8)? as usize, u16at(om + i * 8 + 2)? as usize, u32at(om + i * 8 + 4)? as usize);
        let proto = protos.get(p).ok_or("classes.dex: no such method type")?;
        let args: Vec<String> = proto.1.iter().map(|a| ty(*a as usize)).collect::<Result<_, _>>()?;
        // (how many registers it takes when it is called on something)
        takes.push(1 + args.iter().map(|a| if a == "J" || a == "D" { 2 } else { 1 }).sum::<usize>());
        names.push(format!("{}.{}({}){}", ty(c)?, strings.get(n).ok_or("classes.dex: no such name")?, args.concat(), ty(proto.0 as usize)?));
        order.push((c, n, p));
    }
    if order.windows(2).any(|w| w[0] >= w[1]) {
        bad("its methods are out of order")?;
    }
    // the classes, each where the one before it ends
    let mut at = part(0x2000).2;
    let mut out = vec![];
    let mut seen = vec![];
    for n in 0..nc {
        let head = oc + n * 32;
        let (me, parent) = (ty(u32at(head)? as usize)?, ty(u32at(head + 8)? as usize)?);
        if u32at(head + 24)? as usize != at {
            bad("a class is not where the table says")?;
        }
        if seen.contains(&me) || me == parent || u32at(head + 4)? != PUBLIC || [u32at(head + 12)?, u32at(head + 20)?, u32at(head + 28)?] != [0, 0, 0] {
            bad("the head of a class")?;
        }
        let count: Vec<u32> = (0..4).map(|_| num(&mut at)).collect::<Result<_, _>>()?;
        if count[..2] != [0, 0] {
            bad("fields")?;
        }
        out.push(format!("{} extends {}", me, parent));
        for k in 0..2 {
            let mut i = 0;
            for x in 0..count[2 + k] {
                let step = num(&mut at)?;
                i += step;
                let (flags, code) = (num(&mut at)?, num(&mut at)? as usize);
                let name = names.get(i as usize).ok_or("classes.dex: no such method")?;
                if x > 0 && step == 0 || !name.starts_with(&format!("{}.", me)) {
                    bad("a method that is not this class's own")?;
                }
                let what = if flags & NATIVE != 0 {
                    if code != 0 {
                        bad("a native method has code")?;
                    }
                    "native".to_string()
                } else {
                    let len = u32at(code + 12)? as usize;
                    let ins: Vec<u16> = (0..len).map(|i| u16at(code + 16 + i * 2)).collect::<Result<_, _>>()?;
                    let (regs, args, outs) = (u16at(code)? as usize, u16at(code + 2)? as usize, u16at(code + 4)? as usize);
                    let own = if flags & STATIC != 0 { 0 } else { takes[i as usize] };
                    if code % 4 != 0 || args != own || args > regs || u16at(code + 6)? != 0 || u32at(code + 8)? != 0 {
                        bad("the head of a method's code")?;
                    }
                    let (mut p, mut l) = (0, vec![]);
                    while p < ins.len() {
                        let arg = |k: usize| ins.get(p + k).map(|v| *v as usize).ok_or("classes.dex: code ends early");
                        let (w, step) = match ins[p] & 0xff {
                            0x1a => (format!("text \"{}\"", strings.get(arg(1)?).ok_or("classes.dex: no such text")?), 2),
                            op @ (0x70 | 0x71) => {
                                let (m, given) = (arg(1)?, (ins[p] >> 12) as usize);
                                let want = takes.get(m).ok_or("classes.dex: no such method")? - (op == 0x71) as usize;
                                // the registers in order, as many as the method takes
                                if given != want || given > outs || (0..given).any(|k| ins[p + 2] as usize >> (4 * k) & 15 != k || k >= regs) {
                                    bad("a call does not fit what it calls")?;
                                }
                                (format!("call {}", names[m]), 3)
                            }
                            0x0e => ("return".to_string(), 1),
                            x => return Err(format!("classes.dex: an instruction it should not have ({:#x})", x)),
                        };
                        l.push(w);
                        p += step;
                    }
                    if p != ins.len() || l.last().map(String::as_str) != Some("return") {
                        bad("code does not end with a return")?;
                    }
                    l.join("; ")
                };
                out.push(format!("{} {:#x}: {}", name, flags, what));
            }
        }
        seen.push(me);
    }
    let mut end = at;
    while end < map {
        if b[end] != 0 {
            bad("something stands between its parts")?;
        }
        end += 1;
    }
    Ok(out)
}
/// what the app's code must be called for each native method of ours: ("Java_app_x_Pick_onCreate", "app/x/Pick.onCreate...")
pub fn symbols(classes: &[Class]) -> Vec<String> {
    // (no name of ours has an underscore, and no class two native methods of one name, so nothing needs escaping)
    classes.iter().flat_map(|c| c.natives.iter().map(move |(m, _)| format!("Java_{}_{}", c.name.replace('.', "_"), m.split('(').next().unwrap_or("")))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksums_are_the_known_ones() {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{:02x}", x)).collect::<String>();
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(&[b'a'; 200])), "e61cfffe0d9195a525fc6cf06ca2d77119c24a40");
        assert_eq!(adler32(b"Wikipedia"), 0x11e60398);
    }
    #[test]
    fn the_classes_are_what_android_expects() {
        let l = classes("app.vabrik.phone");
        let b = write(&l, "vabrik_phone");
        let got = check(&b).unwrap();
        let me = "Lapp/vabrik/phone/Pick;";
        assert_eq!(
            got[..5],
            [
                format!("{} extends Landroid/app/Activity;", me),
                format!("{}.<clinit>()V 0x10008: text \"vabrik_phone\"; call Ljava/lang/System;.loadLibrary(Ljava/lang/String;)V; return", me),
                format!("{}.<init>()V 0x10001: call Landroid/app/Activity;.<init>()V; return", me),
                format!("{}.onActivityResult(IILandroid/content/Intent;)V 0x104: native", me),
                format!("{}.onCreate(Landroid/os/Bundle;)V 0x104: native", me),
            ]
        );
        // one that passes on what it is given, and one that gives something back
        assert!(got.contains(&"Lapp/vabrik/phone/Keys;.<init>(Landroid/view/inputmethod/InputConnection;Z)V 0x10001: call Landroid/view/inputmethod/InputConnectionWrapper;.<init>(Landroid/view/inputmethod/InputConnection;Z)V; return".to_string()));
        assert!(got.contains(&"Lapp/vabrik/phone/Page;.onNavigateUp()Z 0x101: native".to_string()));
        assert_eq!(got.iter().filter(|x| x.contains(" extends ")).count(), l.len());
        assert_eq!(got.iter().filter(|x| x.ends_with("native")).count(), l.iter().map(|c| c.natives.len()).sum::<usize>());
        for i in [40, 60, b.len() / 2, b.len() - 3] {
            let mut x = b.clone();
            x[i] ^= 1;
            assert!(check(&x).is_err(), "a changed byte at {} is not noticed", i);
        }
        assert_eq!(symbols(&l)[0], "Java_app_vabrik_phone_Pick_onCreate");
        assert!(l.iter().all(|c| !c.name.contains('_') && c.natives.iter().all(|(m, _)| !m.contains('_') && c.natives.iter().filter(|(x, _)| x.split('(').next() == m.split('(').next()).count() == 1)));
    }
    #[test]
    fn types_are_told_apart() {
        assert_eq!(types_of("I[Ljava/lang/String;ZLa/B;[[J"), ["I", "[Ljava/lang/String;", "Z", "La/B;", "[[J"]);
        assert!(types_of("").is_empty());
    }
}
