// Packs the Vabrik phone app into an installable APK with no JDK and no Android build-tools:
//   - AndroidManifest.xml written directly as Android's binary XML: a NativeActivity, Pick, which asks the system's file
//     picker, and Page, which shows a page in a process of its own; the framework attribute ids it uses are checked against
//     the SDK's own platforms/android-NN/data/res/values/public*.xml
//   - classes.dex with the app's few Java classes (dex.rs), whose native methods must all be in the .so; the names of Android's
//     classes and methods in the app's code are compared with the SDK's android.jar (japi.rs)
//   - resources.arsc with the launcher icon and the theme (res.rs)
//   - a plain zip (the .so compressed; the phone extracts it, extractNativeLibs=true)
//   - APK Signature Scheme v2 with ECDSA P-256 / SHA-256 (algorithm 0x0201) and a self-signed debug certificate whose key
//     is made once and kept in <keys>\debug-key.json (never printed)
//   - then the written file is checked: every entry inflates with the right CRC, the v2 block's digest matches the file
//     and its signature verifies with the certificate's key.
// Usage: od-apk-pack --so <libvabrik_phone.so> --out <apk> --keys <dir> --platform <sdk>\platforms\android-34 --src <the app's src>
//        [--package app.vabrik.phone] [--version-code n] [--version-name x] [--label "Vabrik"]
// The version is the one in android\Cargo.toml, and Android's number for it is made from that (0.5.1 is 501), so that every new version is an update.
mod dex;
mod japi;
mod res;

use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("pack failed: {}", e);
            std::process::exit(1);
        }
    }
}

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned()
}

/// the app's version, from its Cargo.toml
fn own_version() -> &'static str {
    include_str!("../../Cargo.toml").lines().find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"')).expect("android/Cargo.toml has a version")
}
/// Android's number for a version: it has to grow with every one (0.5.0 was 5)
fn code_of(v: &str) -> u32 {
    v.split('.').fold(0, |n, x| n * 100 + x.parse::<u32>().expect("a version of three numbers"))
}

fn run(args: &[String]) -> Result<(), String> {
    let so = PathBuf::from(arg(args, "--so").ok_or("--so missing")?);
    let out = PathBuf::from(arg(args, "--out").ok_or("--out missing")?);
    let keys = PathBuf::from(arg(args, "--keys").ok_or("--keys missing")?);
    let platform = PathBuf::from(arg(args, "--platform").ok_or("--platform missing")?);
    let pkg = arg(args, "--package").unwrap_or_else(|| "app.vabrik.phone".into());
    let vcode: u32 = arg(args, "--version-code").and_then(|v| v.parse().ok()).unwrap_or(code_of(own_version()));
    let vname = arg(args, "--version-name").unwrap_or_else(|| own_version().into());
    let label = arg(args, "--label").unwrap_or_else(|| "Vabrik".into());

    check_ids(&platform)?;
    let manifest = manifest_axml(&pkg, vcode, &vname, &label);
    let so_bytes = std::fs::read(&so).map_err(|e| format!("{}: {}", so.display(), e))?;
    // the classes and the app's code must fit each other: the phone would only find out when the owner presses +
    let ours = dex::classes(&pkg);
    let classes = dex::write(&ours, "vabrik_phone");
    dex::check(&classes)?;
    for name in dex::symbols(&ours) {
        let symbol = format!("\0{}\0", name);
        if !so_bytes.windows(symbol.len()).any(|w| w == symbol.as_bytes()) {
            return Err(format!("{} has no {}", so.display(), name));
        }
    }
    // and so must the names of Android's own classes in the app's code
    match (japi::Sdk::open(&platform), arg(args, "--src")) {
        (Some(sdk), Some(src)) => {
            let (n, bad) = japi::check(&sdk, &ours, &japi::sources(Path::new(&src)));
            if !bad.is_empty() {
                return Err(format!("the app names things that Android does not have:\n{}", bad.join("\n")));
            }
            println!("java: {} names in the app's code are as the SDK has them", n);
        }
        _ => println!("java: the names in the app's code were NOT compared (no android.jar or no --src)"),
    }
    let entries: Vec<(String, Vec<u8>)> = vec![
        ("AndroidManifest.xml".into(), manifest),
        ("resources.arsc".into(), res::table(&pkg, THEME_MATERIAL_NOACTIONBAR, attr_id)),
        ("res/icon.xml".into(), icon_axml()),
        ("res/stays.xml".into(), stays_axml()),
        // (the licence of the letters goes wherever they go)
        ("assets/licences/GeistMono.txt".into(), include_bytes!("../../../assets/fonts/GeistMono-OFL.txt").to_vec()),
        ("assets/licences/HankenGrotesk.txt".into(), include_bytes!("../../../assets/fonts/HankenGrotesk-OFL.txt").to_vec()),
        // an adaptive icon is 108 dp, of which a launcher shows at most the middle 72 and every shape of it the middle 66
        ("res/fg.png".into(), res::threads_png(432, 300.0, [0x10, 0x13, 0x1a])),
        ("res/ground.png".into(), res::ground_png(216, 144.0, [0x7a, 0xa2, 0xff], [0xb5, 0x8c, 0xf5])),
        ("res/note.png".into(), res::logo_png(96, 88.0, true, [255; 3], [255; 3])),
        ("classes.dex".into(), classes),
        ("lib/arm64-v8a/libvabrik_phone.so".into(), so_bytes),
    ];
    let (sk, cert) = load_or_make_key(&keys)?;
    let unsigned = zip(&entries)?;
    let apk = sign_v2(&unsigned, &sk, &cert)?;
    if let Some(d) = out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&out, &apk).map_err(|e| format!("{}: {}", out.display(), e))?;
    // check what was written, from the file
    let back = std::fs::read(&out).map_err(|e| e.to_string())?;
    let n = verify_zip(&back)?;
    verify_v2(&back)?;
    let cert_fp: String = Sha256::digest(&cert).iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(":");
    println!("apk: {} ({} bytes, {} entries, package {}, version {} / {})", out.display(), back.len(), n, pkg, vcode, vname);
    println!("signature: APK Signature Scheme v2, ECDSA P-256 / SHA-256, verified from the written file");
    println!("certificate SHA-256: {}", cert_fp);
    Ok(())
}

// ---------------------------------------------------------------- framework ids, checked against the SDK
const ATTRS: [(&str, u32); 27] = [
    ("theme", 0x01010000),
    ("label", 0x01010001),
    ("name", 0x01010003),
    ("hasCode", 0x0101000c),
    ("exported", 0x01010010),
    ("launchMode", 0x0101001d),
    ("screenOrientation", 0x0101001e),
    ("configChanges", 0x0101001f),
    ("value", 0x01010024),
    ("minSdkVersion", 0x0101020c),
    ("versionCode", 0x0101021b),
    ("versionName", 0x0101021c),
    ("windowSoftInputMode", 0x0101022b),
    ("targetSdkVersion", 0x01010270),
    ("extractNativeLibs", 0x010104ea),
    ("debuggable", 0x0101000f),
    ("icon", 0x01010002),
    ("drawable", 0x01010199),
    ("windowBackground", 0x01010054),
    ("statusBarColor", 0x01010451),
    ("navigationBarColor", 0x01010452),
    ("process", 0x01010011),
    ("permission", 0x01010006),
    ("taskAffinity", 0x01010012),
    ("excludeFromRecents", 0x01010017),
    ("allowBackup", 0x01010280),
    ("dataExtractionRules", 0x0101063e),
];
const THEME_MATERIAL_NOACTIONBAR: u32 = 0x0103022e;
/// a window with a title and a way back
const THEME_MATERIAL: u32 = 0x01030224;
/// a window that shows what is behind it
const THEME_TRANSLUCENT: u32 = 0x01030010;

fn check_ids(platform: &Path) -> Result<(), String> {
    let dir = platform.join("data").join("res").join("values");
    let mut text = String::new();
    for e in std::fs::read_dir(&dir).map_err(|e| format!("{}: {}", dir.display(), e))?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with("public") && n.ends_with(".xml") {
            text.push_str(&std::fs::read_to_string(e.path()).unwrap_or_default());
        }
    }
    let mut want: Vec<(String, String, u32)> = ATTRS.iter().map(|(n, id)| ("attr".to_string(), n.to_string(), *id)).collect();
    want.push(("style".into(), "Theme.Material.NoActionBar".into(), THEME_MATERIAL_NOACTIONBAR));
    want.push(("style".into(), "Theme.Translucent.NoTitleBar".into(), THEME_TRANSLUCENT));
    want.push(("style".into(), "Theme.Material".into(), THEME_MATERIAL));
    // (../src/viewer.rs)
    want.push(("style".into(), "Theme.Material.Light".into(), 0x0103_0237));
    for (ty, name, id) in want {
        let needle = format!("type=\"{}\" name=\"{}\" id=\"0x{:08x}\"", ty, name, id);
        if !text.contains(&needle) {
            return Err(format!("the SDK's public.xml does not list {} {} as 0x{:08x}", ty, name, id));
        }
    }
    Ok(())
}
fn attr_id(n: &str) -> u32 {
    ATTRS.iter().find(|(a, _)| *a == n).map(|(_, id)| *id).unwrap()
}

// ---------------------------------------------------------------- binary XML (AXML)
enum Val {
    Str(String),
    Int(u32),
    Hex(u32),
    Bool(bool),
    Ref(u32),
}
struct Attr {
    android: bool,
    name: &'static str,
    v: Val,
}
enum Node {
    Start(&'static str, Vec<Attr>),
    End(&'static str),
}
fn a(name: &'static str, v: Val) -> Attr {
    Attr { android: true, name, v }
}

fn manifest_axml(pkg: &str, vcode: u32, vname: &str, label: &str) -> Vec<u8> {
    use Node::*;
    use Val::*;
    // configChanges: mcc|mnc|locale|touchscreen|keyboard|keyboardHidden|navigation|orientation|screenLayout|uiMode|screenSize|
    // smallestScreenSize|density|layoutDirection|colorMode|grammaticalGender|fontWeightAdjustment|fontScale: whatever changes, the
    // app goes on (winit cannot start a second time in one process, and what was typed would be gone)
    let config = 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x20 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x2000 | 0x4000 | 0x8000 | 0x1000_0000 | 0x4000_0000;
    let nodes = vec![
        Start("manifest", vec![a("versionCode", Int(vcode)), a("versionName", Str(vname.into())), Attr { android: false, name: "package", v: Str(pkg.into()) }]),
        Start("uses-sdk", vec![a("minSdkVersion", Int(japi::OLDEST)), a("targetSdkVersion", Int(34))]),
        End("uses-sdk"),
        Start("uses-permission", vec![a("name", Str("android.permission.INTERNET".into()))]),
        End("uses-permission"),
        Start("uses-permission", vec![a("name", Str("android.permission.POST_NOTIFICATIONS".into()))]),
        End("uses-permission"),
        // speaking to a chat: Android asks the owner at the first tap on the microphone
        Start("uses-permission", vec![a("name", Str("android.permission.RECORD_AUDIO".into()))]),
        End("uses-permission"),
        // what Google's push service brings, and Play services themselves, which an app does not see otherwise (Android 11 and later)
        Start("uses-permission", vec![a("name", Str("com.google.android.c2dm.permission.RECEIVE".into()))]),
        End("uses-permission"),
        Start("queries", vec![]),
        Start("package", vec![a("name", Str("com.google.android.gms".into()))]),
        End("package"),
        End("queries"),
        Start("application", vec![a("label", Str(label.into())), a("hasCode", Bool(true)), a("extractNativeLibs", Bool(true)), a("icon", Ref(res::ICON)), a("theme", Ref(res::THEME)), a("allowBackup", Bool(false)), a("dataExtractionRules", Ref(res::STAYS))]),
        Start(
            "activity",
            vec![
                a("name", Str("android.app.NativeActivity".into())),
                a("label", Str(label.into())),
                a("exported", Bool(true)),
                // singleTask
                a("launchMode", Int(2)),
                a("configChanges", Hex(config)),
                // adjustResize: the keyboard shrinks the window, so the composer stays visible
                a("windowSoftInputMode", Hex(0x10)),
            ],
        ),
        Start("meta-data", vec![a("name", Str("android.app.lib_name".into())), a("value", Str("vabrik_phone".into()))]),
        End("meta-data"),
        Start("intent-filter", vec![]),
        Start("action", vec![a("name", Str("android.intent.action.MAIN".into()))]),
        End("action"),
        Start("category", vec![a("name", Str("android.intent.category.LAUNCHER".into()))]),
        End("category"),
        End("intent-filter"),
        End("activity"),
        // no other app may open it, and it shows nothing of its own
        Start("activity", vec![a("name", Str(format!("{}.Pick", pkg))), a("exported", Bool(false)), a("configChanges", Hex(config)), a("theme", Ref(THEME_TRANSLUCENT))]),
        End("activity"),
        // the same for the one a tapped notice opens. It stands beside the app and not in it: otherwise the app, when it was not
        // running, would have that notice for its beginning, and go there again each time it is taken from the list of recent apps
        Start(
            "activity",
            vec![
                a("name", Str(format!("{}.Tap", pkg))),
                a("exported", Bool(false)),
                a("taskAffinity", Str(String::new())),
                a("excludeFromRecents", Bool(true)),
                a("configChanges", Hex(config)),
                a("theme", Ref(THEME_TRANSLUCENT)),
            ],
        ),
        End("activity"),
        // pages that models made: no other app may open it; its process cuts itself off from the internet (viewer.rs)
        Start(
            "activity",
            vec![
                a("name", Str(format!("{}.Page", pkg))),
                a("label", Str(label.into())),
                a("exported", Bool(false)),
                a("process", Str(":page".into())),
                a("configChanges", Hex(config)),
                a("theme", Ref(THEME_MATERIAL)),
            ],
        ),
        End("activity"),
        // notices that come through Google's push service: only who holds Google's own permission may send here
        Start("receiver", vec![a("name", Str(format!("{}.Push", pkg))), a("exported", Bool(true)), a("permission", Str("com.google.android.c2dm.permission.SEND".into()))]),
        Start("meta-data", vec![a("name", Str("com.google.android.gms.cloudmessaging.FINISHED_AFTER_HANDLED".into())), a("value", Bool(true))]),
        End("meta-data"),
        Start("intent-filter", vec![]),
        Start("action", vec![a("name", Str("com.google.android.c2dm.intent.RECEIVE".into()))]),
        End("action"),
        End("intent-filter"),
        End("receiver"),
        // Android's page viewer tells Google nothing about them
        Start("meta-data", vec![a("name", Str("android.webkit.WebView.MetricsOptOut".into())), a("value", Bool(true))]),
        End("meta-data"),
        Start("meta-data", vec![a("name", Str("android.webkit.WebView.EnableSafeBrowsing".into())), a("value", Bool(false))]),
        End("meta-data"),
        End("application"),
        End("manifest"),
    ];
    axml(&nodes)
}
/// the launcher icon: the threads over the logo's two colours; one-coloured where the phone themes its icons
fn icon_axml() -> Vec<u8> {
    use Node::*;
    let d = |id| vec![a("drawable", Val::Ref(id))];
    axml(&[
        Start("adaptive-icon", vec![]),
        Start("background", d(res::GROUND)),
        End("background"),
        Start("foreground", d(res::FG)),
        End("foreground"),
        Start("monochrome", d(res::FG)),
        End("monochrome"),
        End("adaptive-icon"),
    ])
}
/// nothing of the app goes into Android's backup, nor to a new phone when the owner moves to one (Android 12 and newer ask here for
/// that, older ones ask allowBackup): the pairing key is this phone's, and a second phone with it would be the same device to the PC
fn stays_axml() -> Vec<u8> {
    use Node::*;
    let plain = |name, v: &str| Attr { android: false, name, v: Val::Str(v.into()) };
    let mut l = vec![Start("data-extraction-rules", vec![])];
    for way in ["cloud-backup", "device-transfer"] {
        l.push(Start(way, vec![]));
        for d in ["root", "file", "database", "sharedpref", "external"] {
            l.extend([Start("exclude", vec![plain("domain", d), plain("path", ".")]), End("exclude")]);
        }
        l.push(End(way));
    }
    l.push(End("data-extraction-rules"));
    axml(&l)
}
fn axml(nodes: &[Node]) -> Vec<u8> {
    use Node::*;
    // strings: the android attribute names first (in the order of the resource map), then everything else
    let mut strings: Vec<String> = vec![];
    let mut attr_names: Vec<&str> = vec![];
    for n in nodes {
        if let Start(_, attrs) = n {
            for at in attrs {
                if at.android && !attr_names.contains(&at.name) {
                    attr_names.push(at.name);
                }
            }
        }
    }
    for n in &attr_names {
        strings.push(n.to_string());
    }
    let idx = |s: &str, strings: &mut Vec<String>| -> u32 {
        if let Some(i) = strings.iter().position(|x| x == s) {
            return i as u32;
        }
        strings.push(s.to_string());
        (strings.len() - 1) as u32
    };
    const NS: &str = "http://schemas.android.com/apk/res/android";
    let ns_uri = idx(NS, &mut strings);
    let ns_prefix = idx("android", &mut strings);
    let mut body: Vec<u8> = vec![];
    let none = 0xFFFF_FFFFu32;
    // start namespace
    node(&mut body, 0x0100, &[ns_prefix, ns_uri]);
    let mut line = 1u32;
    for n in nodes {
        line += 1;
        match n {
            Start(tag, attrs) => {
                let name = idx(tag, &mut strings);
                let mut list: Vec<(u32, u32, u32, u32, u8, u32)> = vec![];
                for at in attrs {
                    let nm = idx(at.name, &mut strings);
                    let ns = if at.android { ns_uri } else { none };
                    let (raw, ty, data) = match &at.v {
                        Val::Str(s) => {
                            let i = idx(s, &mut strings);
                            (i, 0x03u8, i)
                        }
                        Val::Int(v) => (none, 0x10, *v),
                        Val::Hex(v) => (none, 0x11, *v),
                        Val::Bool(b) => (none, 0x12, if *b { 0xFFFF_FFFF } else { 0 }),
                        Val::Ref(r) => (none, 0x01, *r),
                    };
                    let rid = if at.android { attr_id(at.name) } else { 0 };
                    list.push((rid, ns, nm, raw, ty, data));
                }
                // aapt's order: attributes with a resource id, by id; then the rest
                list.sort_by_key(|x| (x.0 == 0, x.0));
                let mut ext: Vec<u8> = vec![];
                for v in [none, name] {
                    ext.extend_from_slice(&v.to_le_bytes());
                }
                for v in [20u16, 20, list.len() as u16, 0, 0, 0] {
                    ext.extend_from_slice(&v.to_le_bytes());
                }
                for (_, ns, nm, raw, ty, data) in &list {
                    ext.extend_from_slice(&ns.to_le_bytes());
                    ext.extend_from_slice(&nm.to_le_bytes());
                    ext.extend_from_slice(&raw.to_le_bytes());
                    ext.extend_from_slice(&8u16.to_le_bytes());
                    ext.push(0);
                    ext.push(*ty);
                    ext.extend_from_slice(&data.to_le_bytes());
                }
                node_raw(&mut body, 0x0102, line, &ext);
            }
            End(tag) => {
                let name = idx(tag, &mut strings);
                let mut ext = vec![];
                ext.extend_from_slice(&none.to_le_bytes());
                ext.extend_from_slice(&name.to_le_bytes());
                node_raw(&mut body, 0x0103, line, &ext);
            }
        }
    }
    node(&mut body, 0x0101, &[ns_prefix, ns_uri]);
    let pool = res::pool(&strings);
    // resource map: ids of the first strings (the android attribute names)
    let mut rmap = vec![];
    rmap.extend_from_slice(&0x0180u16.to_le_bytes());
    rmap.extend_from_slice(&8u16.to_le_bytes());
    rmap.extend_from_slice(&((8 + 4 * attr_names.len()) as u32).to_le_bytes());
    for n in &attr_names {
        rmap.extend_from_slice(&attr_id(n).to_le_bytes());
    }
    let total = 8 + pool.len() + rmap.len() + body.len();
    let mut out = vec![];
    out.extend_from_slice(&0x0003u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend(pool);
    out.extend(rmap);
    out.extend(body);
    out
}
fn node(out: &mut Vec<u8>, ty: u16, ext: &[u32]) {
    let mut e = vec![];
    for v in ext {
        e.extend_from_slice(&v.to_le_bytes());
    }
    node_raw(out, ty, 1, &e);
}
fn node_raw(out: &mut Vec<u8>, ty: u16, line: u32, ext: &[u8]) {
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&((16 + ext.len()) as u32).to_le_bytes());
    out.extend_from_slice(&line.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(ext);
}

// ---------------------------------------------------------------- zip
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = ((2026 - 1980) << 9) | (12 << 5) | 21;

fn zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    let mut cd = vec![];
    for (name, data) in entries {
        let mut enc = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        enc.write_all(data).map_err(|e| e.to_string())?;
        let comp = enc.finish().map_err(|e| e.to_string())?;
        // Android 11+ maps the table straight from the file: it must not be compressed, and must start on a multiple of 4
        let stored = name == "resources.arsc";
        let (method, comp, pad) = if stored { (0u16, data.clone(), (4 - (out.len() + 30 + name.len()) % 4) % 4) } else { (8, comp, 0) };
        let crc = crc32fast::hash(data);
        let off = out.len() as u32;
        let n = name.as_bytes();
        // local file header
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        for v in [20u16, 0x0800, method, DOS_TIME, DOS_DATE] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, comp.len() as u32, data.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&(pad as u16).to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(&[0u8; 4][..pad]);
        out.extend_from_slice(&comp);
        // central directory entry
        cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
        for v in [20u16, 20, 0x0800, method, DOS_TIME, DOS_DATE] {
            cd.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, comp.len() as u32, data.len() as u32] {
            cd.extend_from_slice(&v.to_le_bytes());
        }
        for v in [n.len() as u16, 0, 0, 0, 0] {
            cd.extend_from_slice(&v.to_le_bytes());
        }
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(n);
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    out.extend(cd);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    for v in [0u16, 0, entries.len() as u16, entries.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}
fn u16at(b: &[u8], o: usize) -> Result<u16, String> {
    b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).ok_or_else(|| "short file".to_string())
}
fn u32at(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| "short file".to_string())
}
fn u64at(b: &[u8], o: usize) -> Result<u64, String> {
    Ok(u32at(b, o)? as u64 | ((u32at(b, o + 4)? as u64) << 32))
}
/// (EOCD offset, CD offset, CD length)
fn eocd(b: &[u8]) -> Result<(usize, usize, usize), String> {
    if b.len() < 22 {
        return Err("not a zip".into());
    }
    let mut i = b.len() - 22;
    loop {
        if u32at(b, i)? == 0x06054b50 {
            break;
        }
        if i == 0 || b.len() - i > 22 + 65535 {
            return Err("no end of central directory".into());
        }
        i -= 1;
    }
    Ok((i, u32at(b, i + 16)? as usize, u32at(b, i + 12)? as usize))
}
fn verify_zip(b: &[u8]) -> Result<usize, String> {
    let (_, cd_off, cd_len) = eocd(b)?;
    let mut p = cd_off;
    let mut n = 0;
    while p < cd_off + cd_len {
        if u32at(b, p)? != 0x02014b50 {
            return Err("bad central directory".into());
        }
        let crc = u32at(b, p + 16)?;
        let csize = u32at(b, p + 20)? as usize;
        let usize_ = u32at(b, p + 24)? as usize;
        let nl = u16at(b, p + 28)? as usize;
        let el = u16at(b, p + 30)? as usize;
        let cl = u16at(b, p + 32)? as usize;
        let lo = u32at(b, p + 42)? as usize;
        let name = String::from_utf8_lossy(&b[p + 46..p + 46 + nl]).to_string();
        if u32at(b, lo)? != 0x04034b50 {
            return Err(format!("{}: bad local header", name));
        }
        let d0 = lo + 30 + u16at(b, lo + 26)? as usize + u16at(b, lo + 28)? as usize;
        let mut data = vec![];
        if u16at(b, p + 10)? == 0 {
            if d0 % 4 != 0 {
                return Err(format!("{}: stored but not aligned", name));
            }
            data.extend_from_slice(&b[d0..d0 + csize]);
        } else {
            flate2::read::DeflateDecoder::new(&b[d0..d0 + csize]).read_to_end(&mut data).map_err(|e| format!("{}: {}", name, e))?;
        }
        if data.len() != usize_ || crc32fast::hash(&data) != crc {
            return Err(format!("{}: size or CRC differs", name));
        }
        n += 1;
        p += 46 + nl + el + cl;
    }
    Ok(n)
}

// ---------------------------------------------------------------- the debug key and its certificate
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}
fn json_field(t: &str, k: &str) -> Option<String> {
    let i = t.find(&format!("\"{}\"", k))?;
    let r = &t[i + k.len() + 2..];
    let q = r.find('"')?;
    let r = &r[q + 1..];
    let e = r.find('"')?;
    Some(r[..e].to_string())
}
fn load_or_make_key(dir: &Path) -> Result<(SigningKey, Vec<u8>), String> {
    let f = dir.join("debug-key.json");
    if let Ok(t) = std::fs::read_to_string(&f) {
        let sk = json_field(&t, "private").and_then(|h| unhex(&h)).and_then(|b| SigningKey::from_slice(&b).ok()).ok_or("debug-key.json: bad private key")?;
        let cert = json_field(&t, "cert").and_then(|h| unhex(&h)).ok_or("debug-key.json: bad certificate")?;
        return Ok((sk, cert));
    }
    let sk = loop {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        if let Ok(k) = SigningKey::from_slice(&b) {
            break k;
        }
    };
    let cert = make_cert(&sk)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let body = format!(
        "{{\n  \"note\": \"The Vabrik phone APK's debug signing key (ECDSA P-256). Keep it: an update must be signed with the same key, or the phone refuses it. Never share it.\",\n  \"private\": \"{}\",\n  \"cert\": \"{}\"\n}}\n",
        hex(&sk.to_bytes()),
        hex(&cert)
    );
    std::fs::write(&f, body).map_err(|e| e.to_string())?;
    Ok((sk, cert))
}

fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut o = vec![tag];
    let n = body.len();
    if n < 128 {
        o.push(n as u8);
    } else if n < 256 {
        o.extend_from_slice(&[0x81, n as u8]);
    } else {
        o.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]);
    }
    o.extend_from_slice(body);
    o
}
fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    der(0x30, &parts.concat())
}
const OID_EC_PUBKEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const OID_ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
const OID_CN: &[u8] = &[0x55, 0x04, 0x03];

fn spki(vk: &VerifyingKey) -> Vec<u8> {
    let point = vk.to_sec1_bytes();
    let mut bits = vec![0u8];
    bits.extend_from_slice(&point);
    seq(&[seq(&[der(0x06, OID_EC_PUBKEY), der(0x06, OID_P256)]), der(0x03, &bits)])
}
fn make_cert(sk: &SigningKey) -> Result<Vec<u8>, String> {
    let mut serial = [0u8; 8];
    getrandom::fill(&mut serial).map_err(|e| e.to_string())?;
    serial[0] &= 0x7f;
    serial[0] |= 0x01;
    let name = seq(&[der(0x31, &seq(&[der(0x06, OID_CN), der(0x0c, b"Vabrik phone (debug)")]))]);
    let alg = seq(&[der(0x06, OID_ECDSA_SHA256)]);
    let validity = seq(&[der(0x17, b"261221000000Z"), der(0x17, b"491231235959Z")]);
    let tbs = seq(&[der(0xa0, &der(0x02, &[2])), der(0x02, &serial), alg.clone(), name.clone(), validity, name, spki(sk.verifying_key())]);
    let sig: Signature = sk.sign(&tbs);
    let mut bits = vec![0u8];
    bits.extend_from_slice(sig.to_der().as_bytes());
    Ok(seq(&[tbs, alg, der(0x03, &bits)]))
}

// ---------------------------------------------------------------- APK Signature Scheme v2
const V2_ID: u32 = 0x7109871a;
const ECDSA_SHA256: u32 = 0x0201;
const MAGIC: &[u8; 16] = b"APK Sig Block 42";

fn lp(b: &[u8]) -> Vec<u8> {
    let mut o = (b.len() as u32).to_le_bytes().to_vec();
    o.extend_from_slice(b);
    o
}
/// the v2 content digest: 1 MiB chunks of the entries, the central directory and the end record (its CD offset
/// pointing at where the signing block starts)
fn content_digest(entries: &[u8], cd: &[u8], eocd_rec: &[u8]) -> Vec<u8> {
    let mut chunks: Vec<[u8; 32]> = vec![];
    for part in [entries, cd, eocd_rec] {
        for c in part.chunks(1 << 20) {
            let mut h = Sha256::new();
            h.update([0xa5u8]);
            h.update((c.len() as u32).to_le_bytes());
            h.update(c);
            chunks.push(h.finalize().into());
        }
    }
    let mut h = Sha256::new();
    h.update([0x5au8]);
    h.update((chunks.len() as u32).to_le_bytes());
    for c in &chunks {
        h.update(c);
    }
    h.finalize().to_vec()
}
fn sign_v2(zipb: &[u8], sk: &SigningKey, cert: &[u8]) -> Result<Vec<u8>, String> {
    let (eo, cd_off, cd_len) = eocd(zipb)?;
    let entries = &zipb[..cd_off];
    let cd = &zipb[cd_off..cd_off + cd_len];
    let eocd_rec = &zipb[eo..];
    // the CD offset in the digested end record is the signing block's start, which is where the CD is now
    let digest = content_digest(entries, cd, eocd_rec);
    let digests = lp(&lp(&[ECDSA_SHA256.to_le_bytes().to_vec(), lp(&digest)].concat()));
    let certs = lp(&lp(cert));
    let signed_data = [digests, certs, lp(&[])].concat();
    let sig: Signature = sk.sign(&signed_data);
    let sigs = lp(&lp(&[ECDSA_SHA256.to_le_bytes().to_vec(), lp(sig.to_der().as_bytes())].concat()));
    let signer = [lp(&signed_data), sigs, lp(&spki(sk.verifying_key()))].concat();
    let value = lp(&lp(&signer));
    // the block: size, (len, id, value) pairs, size, magic
    let pair_len = (4 + value.len()) as u64;
    let block_size = 8 + pair_len + 8 + 16;
    let mut block = vec![];
    block.extend_from_slice(&block_size.to_le_bytes());
    block.extend_from_slice(&pair_len.to_le_bytes());
    block.extend_from_slice(&V2_ID.to_le_bytes());
    block.extend_from_slice(&value);
    block.extend_from_slice(&block_size.to_le_bytes());
    block.extend_from_slice(MAGIC);
    let mut out = entries.to_vec();
    out.extend_from_slice(&block);
    out.extend_from_slice(cd);
    let mut e = eocd_rec.to_vec();
    e[16..20].copy_from_slice(&((cd_off + block.len()) as u32).to_le_bytes());
    out.extend_from_slice(&e);
    Ok(out)
}
fn take_lp(b: &[u8], p: &mut usize) -> Result<Vec<u8>, String> {
    let n = u32at(b, *p)? as usize;
    let v = b.get(*p + 4..*p + 4 + n).ok_or("short length-prefixed field")?.to_vec();
    *p += 4 + n;
    Ok(v)
}
/// what a phone checks: the block before the CD, the signature over signed data with the signer's key, the digest
/// against the file, the certificate's key equal to the signer's
fn verify_v2(b: &[u8]) -> Result<(), String> {
    let (eo, cd_off, cd_len) = eocd(b)?;
    if &b[cd_off - 16..cd_off] != MAGIC {
        return Err("no APK signing block before the central directory".into());
    }
    let size = u64at(b, cd_off - 24)? as usize;
    let start = cd_off - size - 8;
    if u64at(b, start)? as usize != size {
        return Err("signing block sizes differ".into());
    }
    let mut p = start + 8;
    let mut v2 = None;
    while p < cd_off - 24 {
        let len = u64at(b, p)? as usize;
        let id = u32at(b, p + 8)?;
        if id == V2_ID {
            v2 = Some(b[p + 12..p + 8 + len].to_vec());
        }
        p += 8 + len;
    }
    let v2 = v2.ok_or("no v2 signature in the block")?;
    let mut q = 0;
    let signers = take_lp(&v2, &mut q)?;
    let mut r = 0;
    let signer = take_lp(&signers, &mut r)?;
    let mut s = 0;
    let signed_data = take_lp(&signer, &mut s)?;
    let sigs = take_lp(&signer, &mut s)?;
    let pubkey = take_lp(&signer, &mut s)?;
    let mut t = 0;
    let sig1 = take_lp(&sigs, &mut t)?;
    if u32at(&sig1, 0)? != ECDSA_SHA256 {
        return Err("unexpected signature algorithm".into());
    }
    let mut u = 4;
    let sig_der = take_lp(&sig1, &mut u)?;
    let point = pubkey.get(pubkey.len().saturating_sub(65)..).ok_or("short public key")?;
    let vk = VerifyingKey::from_sec1_bytes(point).map_err(|_| "bad public key")?;
    let sig = Signature::from_der(&sig_der).map_err(|_| "bad signature encoding")?;
    vk.verify(&signed_data, &sig).map_err(|_| "the v2 signature does not verify")?;
    let mut w = 0;
    let digests = take_lp(&signed_data, &mut w)?;
    let certs = take_lp(&signed_data, &mut w)?;
    let mut x = 0;
    let d1 = take_lp(&digests, &mut x)?;
    let mut y = 4;
    let digest = take_lp(&d1, &mut y)?;
    let mut z = 0;
    let cert = take_lp(&certs, &mut z)?;
    if !cert.windows(pubkey.len()).any(|win| win == pubkey.as_slice()) {
        return Err("the certificate's key is not the signer's key".into());
    }
    let mut e = b[eo..].to_vec();
    e[16..20].copy_from_slice(&(start as u32).to_le_bytes());
    let want = content_digest(&b[..start], &b[cd_off..cd_off + cd_len], &e);
    if want != digest {
        return Err("the v2 content digest does not match the file".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the elements of a binary XML file: name, and its attributes as (name, type, value or text)
    fn read(b: &[u8]) -> Vec<(String, Vec<(String, u8, String)>)> {
        let u16_ = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
        let u32_ = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let (pool, n) = (8, u32_(16));
        let text = |i: usize| {
            let at = pool + u32_(pool + 20) + u32_(pool + 28 + 4 * i);
            String::from_utf16((0..u16_(at)).map(|k| u16_(at + 2 + 2 * k) as u16).collect::<Vec<_>>().as_slice()).unwrap()
        };
        assert!(n > 0);
        let (mut at, mut out) = (pool + u32_(pool + 4), vec![]);
        while at < b.len() {
            if u16_(at) == 0x0102 {
                let (ext, mut l) = (at + 16, vec![]);
                for k in 0..u16_(ext + 12) {
                    let a = ext + 20 + 20 * k;
                    let (ty, v) = (b[a + 15], u32_(a + 16));
                    l.push((text(u32_(a + 4)), ty, if ty == 3 { text(v) } else { format!("{:x}", v) }));
                }
                out.push((text(u32_(ext + 4)), l));
            }
            at += u32_(at + 4);
        }
        out
    }
    #[test]
    fn a_newer_version_has_a_greater_number() {
        assert_eq!((code_of("0.5.1"), code_of("0.6.0"), code_of("1.0.0")), (501, 600, 10000));
        assert!(code_of(own_version()) > 5 && own_version().split('.').count() == 3, "{}", own_version());
    }
    #[test]
    fn other_apps_can_open_nothing_but_the_app_itself() {
        let m = read(&manifest_axml("dev.test", 1, "1", "Test"));
        let all: Vec<_> = m.iter().filter(|e| ["activity", "service", "receiver", "provider"].contains(&e.0.as_str())).collect();
        let has = |e: &(String, Vec<(String, u8, String)>), n: &str| e.1.iter().find(|a| a.0 == n).map(|a| a.2.clone());
        let open: Vec<_> = all.iter().filter(|e| has(e, "exported") != Some("0".into())).map(|e| has(e, "name").unwrap()).collect();
        assert_eq!(open, ["android.app.NativeActivity", "dev.test.Push"]);
        // (and the second one only Google's own programs)
        let guard: Vec<_> = all.iter().filter(|e| e.0 == "receiver").map(|e| (has(e, "name").unwrap(), has(e, "permission").unwrap())).collect();
        assert_eq!(guard, [("dev.test.Push".to_string(), "com.google.android.c2dm.permission.SEND".to_string())]);
        // every own class that Android starts by itself is known to it, and only those
        let mut named: Vec<_> = all.iter().map(|e| has(e, "name").unwrap()).filter(|n| n.starts_with("dev.test.")).collect();
        let mut own: Vec<_> = dex::classes("dev.test").iter().filter(|c| ["android/app/Activity", "android/content/BroadcastReceiver"].contains(&c.parent)).map(|c| c.name.clone()).collect();
        (named.sort(), own.sort());
        assert_eq!(named, own);
        let tap = all.iter().find(|e| has(e, "name") == Some("dev.test.Tap".into())).unwrap();
        assert_eq!((has(tap, "taskAffinity"), has(tap, "excludeFromRecents")), (Some(String::new()), Some("ffffffff".into())));
    }
    /// what the app may do on the phone, and nothing else. A new line here is told to the owner. (Never the right to install
    /// apps: with it Google Play Protect stopped 0.7.0 on the owner's phone as harmful)
    #[test]
    fn it_asks_for_no_more_than_it_needs() {
        let m = read(&manifest_axml("dev.test", 1, "1", "Test"));
        let l: Vec<String> = m.iter().filter(|e| e.0 == "uses-permission").map(|e| e.1.iter().find(|a| a.0 == "name").unwrap().2.clone()).collect();
        assert_eq!(l, ["android.permission.INTERNET", "android.permission.POST_NOTIFICATIONS", "android.permission.RECORD_AUDIO", "com.google.android.c2dm.permission.RECEIVE"]);
    }
    #[test]
    fn the_pairing_key_goes_into_no_backup() {
        let m = read(&manifest_axml("dev.test", 1, "1", "Test"));
        let app = &m.iter().find(|e| e.0 == "application").unwrap().1;
        let has = |n: &str| app.iter().find(|a| a.0 == n).map(|a| (a.1, a.2.clone()));
        assert_eq!(has("allowBackup"), Some((0x12, "0".into())));
        assert_eq!(has("dataExtractionRules"), Some((0x01, format!("{:x}", res::STAYS))));
        assert_eq!(has("hasCode"), Some((0x12, "ffffffff".into())));
        let s = read(&stays_axml());
        for way in ["cloud-backup", "device-transfer"] {
            let i = s.iter().position(|e| e.0 == way).unwrap();
            let kept: Vec<&str> = s[i + 1..].iter().take_while(|e| e.0 == "exclude").map(|e| e.1[0].2.as_str()).collect();
            assert_eq!(kept, ["root", "file", "database", "sharedpref", "external"]);
        }
        // and the number leads to that file
        let t = res::table("dev.test", THEME_MATERIAL_NOACTIONBAR, attr_id);
        let wide: Vec<u8> = "res/stays.xml".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        assert!(t.windows(wide.len()).any(|w| w == wide));
    }
}
