// Models that make pictures. The engine is stable-diffusion.cpp's server (sd-server): a second program beside llama.cpp's, started,
// waited for and stopped by the same scheduler (sched.rs), so a picture model and a model that answers in words take turns on the
// graphics card like two of the latter. A chat with one is an ordinary chat; its child is extensions\pictures-rpc.mjs.
//
// It answers in chats without a project, and in nothing else: it reads no files, runs no commands and has no tools, so it can hold
// no role in a team, answer no research question and lead no project.
//
// Models that make videos (30 Dec 2026) run on the same engine and hold to the same rules. Their card has a block `video`. The server starts without a model; the script of extensions\films.mjs names its files, and the
// clip comes back as bytes. One picture can go along with the words: the clip begins with it.
//
// Most kinds of both have no script or switches of Vabrik's own: they are set up by the engine's recipes (updates\recipes.py). Such a card names its `recipe`,
// and its parts have that recipe's own names for them; extensions\recipes.mjs puts them together. The server of such a model starts without one, too.
//
// The server listens on this PC only and wants a key, a new one for every start (it also refuses requests that a web page makes).
// Only the switches of `MAY` can stand in a card; where it listens, its key and its files are set here, and it downloads nothing.
use crate::cards::{is_int, name_ok};
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const KIND: &str = "picture-server";
/// the parts of a model that lie in files of their own, by the server's names for them
pub const PARTS: [&str; 7] = ["llm", "vae", "tae", "clip_l", "clip_g", "t5xxl", "llm_vision"];
/// (switch, takes a value)
const MAY: [(&str, bool); 13] = [
    ("--offload-to-cpu", false), ("--force-sdxl-vae-conv-scale", false), ("--eager-load", false), ("--mmap", false), ("--backend", true), ("--params-backend", true), ("--max-vram", true),
    ("--max-ram", true), ("--threads", true), ("--attn-type", true), ("--conv-direct", true), ("--prediction", true), ("--weight-residency-ttl", true),
];
/// seconds without work after which the graphics card is given back; the server stays and loads again by itself
const IDLE: &str = "600";
const ONLY_CHATS: &str = "It answers in chats without a project; it cannot read files, use tools or hold a role.";
/// the files of a model that makes videos, by the names of films.mjs
pub const FILM_PARTS: [&str; 4] = ["text", "vae", "audio", "upscaler"];

/// the engine's recipe that a card goes by
pub fn recipe(card: &Value) -> Option<&str> {
    let v = &card[if card["video"].is_object() { "video" } else { "pictures" }]["recipe"];
    v.as_str().filter(|_| draws(card))
}
pub fn draws(card: &Value) -> bool {
    card["kind"] == json!(KIND)
}
/// ... and what it makes are videos
pub fn films(card: &Value) -> bool {
    draws(card) && card["video"].is_object()
}
/// "Z-Image Turbo makes pictures."
pub fn makes(card: &Value) -> String {
    format!("{} makes {}.", str_of(card, "label"), if films(card) { "videos" } else { "pictures" })
}
pub fn only_chats(card: &Value) -> String {
    format!("{} {}", makes(card), ONLY_CHATS)
}
/// "" when the picture part of a card is right (cards.rs looked at its name and its api block)
pub fn card_error(c: &Value) -> String {
    let sv = &c["server"];
    let known: &[&str] = if films(c) { &FILM_PARTS } else { &PARTS };
    if !sv.is_object() {
        return "server block is missing".into();
    }
    if !is_int(sv.get("port"), 1024.0, 65535.0) {
        return "server.port must be a whole number from 1024 to 65535".into();
    }
    let text = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    if sv["command"].is_null() {
        if !sv["build"].as_str().is_some_and(name_ok) {
            return "server.build must be a folder name under the main folder".into();
        }
        if !text(&sv["model"]) {
            return "server.model (the file of the model) is missing".into();
        }
    } else if !text(&sv["command"]) {
        return "server.command must be a string".into();
    }
    let by = &c[if films(c) { "video" } else { "pictures" }]["recipe"];
    if !by.is_null() {
        let plain = |s: &str, more: &str| !s.is_empty() && s.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || more.contains(x));
        if !by.as_str().is_some_and(|s| plain(s, "-")) {
            return "recipe must be the name of one of the engine's recipes".into();
        }
        if !sv["parts"].as_object().is_some_and(|m| m.iter().all(|(k, v)| k.ends_with("_path") && plain(k, "_") && text(v))) {
            return "server.parts must map the recipe's names (like vae_path) to files".into();
        }
    } else if !sv["parts"].is_null() && !sv["parts"].as_object().is_some_and(|m| m.iter().all(|(k, v)| known.contains(&k.as_str()) && text(v))) {
        return format!("server.parts must map {} to files", known.join(", "));
    }
    if !sv["args"].is_null() && sv["command"].is_null() {
        let Some(a) = sv["args"].as_array().filter(|a| a.iter().all(|x| x.is_string() || x.is_number())) else { return "server.args must be a list of strings".into() };
        let mut it = a.iter().map(js_string);
        while let Some(x) = it.next() {
            match MAY.iter().find(|m| m.0 == x) {
                None => return format!("server.args may not contain {}", x),
                Some((_, true)) if it.next().is_none_or(|v| v.starts_with('-') && v.parse::<f64>().is_err()) => return format!("server.args: {} needs a value", x),
                _ => {}
            }
        }
    }
    if films(c) {
        let v = &c["video"];
        if by.is_null() && sv["command"].is_null() && FILM_PARTS.iter().any(|k| !text(&sv["parts"][*k])) {
            return format!("server.parts must name {}", FILM_PARTS.join(", "));
        }
        for (k, most) in [("fps", 60.0), ("seconds", 30.0), ("most", 30.0)] {
            if !is_int(v.get(k), 1.0, most) {
                return format!("video.{} must be a whole number from 1 to {}", k, most);
            }
        }
        let side = |n: &Value| is_int(Some(n), 256.0, 1920.0) && n.as_u64().is_some_and(|n| n % if by.is_null() { 64 } else { 32 } == 0);
        if !v["shapes"].is_null() && !v["shapes"].as_object().is_some_and(|m| m.iter().all(|(k, v)| ["square", "wide", "tall"].contains(&k.as_str()) && v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(side)))) {
            return "video.shapes must give square, wide and tall as [width, height], in steps of 64 (with a recipe: 32) from 256 to 1920".into();
        }
        if ["words", "first"].iter().any(|k| !v[*k].is_null() && !v[*k].is_boolean()) {
            return "video.words and video.first must be true or false".into();
        }
        return String::new();
    }
    let p = &c["pictures"];
    if !is_int(p.get("steps"), 1.0, 100.0) {
        return "pictures.steps must be a whole number from 1 to 100".into();
    }
    if !p["cfg"].as_f64().is_some_and(|x| (0.0..=30.0).contains(&x)) {
        return "pictures.cfg must be a number from 0 to 30".into();
    }
    if !p["shapes"].is_null() && !p["shapes"].as_object().is_some_and(|m| m.iter().all(|(k, v)| ["square", "wide", "tall"].contains(&k.as_str()) && v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(|n| is_int(Some(n), 256.0, 2048.0) && n.as_f64().is_some_and(|n| n % 16.0 == 0.0))))) {
        return "pictures.shapes must give square, wide and tall as [width, height], in steps of 16 from 256 to 2048".into();
    }
    String::new()
}
/// the files of a picture model: the model, and the parts beside it
pub fn files(card: &Value) -> Vec<String> {
    let sv = &card["server"];
    let parts = sv["parts"].as_object().into_iter().flatten().filter_map(|(_, v)| v.as_str());
    sv["model"].as_str().into_iter().chain(parts).filter(|p| !p.is_empty()).map(String::from).collect()
}
/// where a server says that it is up
pub fn health(card: &Value, port: u64) -> String {
    format!("http://127.0.0.1:{}{}", port, if draws(card) { "/" } else { "/health" })
}
fn key_file(cfg: &Config, card: &str) -> PathBuf {
    cfg.state_dir.join("pictures").join(format!("{}.key", card))
}
/// the server's program and arguments, with a new key
pub fn server(cfg: &Config, card: &Value, port: u64, abs: &dyn Fn(&str) -> String) -> Result<(String, Vec<String>), String> {
    let sv = &card["server"];
    let kf = key_file(cfg, str_of(card, "id"));
    let dir = kf.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&dir).map_err(|e| format!("The folder for the picture server could not be made: {}", e))?;
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    std::fs::write(&kf, b.iter().map(|x| format!("{:02x}", x)).collect::<String>()).map_err(|e| format!("The picture server's key could not be written: {}", e))?;
    let listed: Vec<String> = sv["args"].as_array().into_iter().flatten().map(js_string).collect();
    let own = vec!["--listen-port".into(), port.to_string(), "--api-key-file".into(), kf.to_string_lossy().into_owned()];
    if let Some(cmd) = sv["command"].as_str() {
        return Ok((cmd.into(), listed.into_iter().chain(own).collect()));
    }
    let exe = cfg.llm_root.join(str_of(sv, "build")).join(format!("sd-server{}", crate::os::EXE));
    if !exe.is_file() {
        return Err(format!("missing {}", exe.display()));
    }
    let mut a: Vec<String> = vec!["--listen-ip".into(), "127.0.0.1".into()];
    a.extend(own);
    a.extend(["--autodl", "off", "--no-media-view", "--output-dir"].map(String::from));
    a.push(dir.to_string_lossy().into_owned());
    if films(card) || recipe(card).is_some() {
        // (its files go in with each clip: missing ones are said now, not after a minute)
        for f in files(card) {
            if !Path::new(&abs(&f)).is_file() {
                return Err(format!("missing {}", abs(&f)));
            }
            if in_models(&cfg.llm_root, &f).is_none() {
                return Err(format!("The files of {} have to lie in the folder {}.", str_of(card, "label"), cfg.llm_root.join("models").display()));
            }
        }
        a.extend(["--weight-residency-ttl".into(), IDLE.into()]);
        a.extend(listed);
        return Ok((exe.to_string_lossy().into_owned(), a));
    }
    // (a file with everything in it, or only the part that paints)
    a.extend([if sv["whole"] == json!(true) { "--model" } else { "--diffusion-model" }.into(), abs(str_of(sv, "model"))]);
    for (k, v) in sv["parts"].as_object().into_iter().flatten() {
        a.extend([format!("--{}", k), abs(v.as_str().unwrap_or(""))]);
    }
    if !listed.iter().any(|x| x == "--weight-residency-ttl") {
        a.extend(["--weight-residency-ttl".into(), IDLE.into()]);
    }
    a.extend(listed);
    Ok((exe.to_string_lossy().into_owned(), a))
}
/// where a file lies, as the engine's scripts name it: it reads models only from its folder "models", by places that begin there
fn in_models(root: &Path, f: &str) -> Option<String> {
    let p = PathBuf::from(abs_in(root, f));
    let l: Vec<String> = p.strip_prefix(root).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    (l.len() > 1 && l[0].eq_ignore_ascii_case("models") && !l.iter().any(|x| x == "..")).then(|| l.join("/"))
}
/// files cannot go to a model that only reads what is asked for
pub fn no_files(card: Option<&Value>, files: &[Value]) -> Result<(), String> {
    match card.filter(|c| !files.is_empty() && draws(c)) {
        Some(c) if films(c) => {
            if recipe(c).is_some() && c["video"]["first"] != json!(true) {
                return Err(format!("{} makes clips from words alone. Send your words without a file.", str_of(c, "label")));
            }
            let one = files.len() == 1 && str_of(&files[0], "kind") == "picture";
            if one { Ok(()) } else { Err(format!("{} can begin a clip with one picture, and takes no other files. Send one picture, and say what happens in the clip.", str_of(c, "label"))) }
        }
        Some(c) => Err(format!("{} makes pictures from words and cannot look at a file. Send the words alone.", str_of(c, "label"))),
        None => Ok(()),
    }
}

impl Shared {
    /// the child of a chat with a picture model
    pub(crate) fn picture_command(&self, card: &Value, cwd: &str, file: Option<&str>) -> Result<Command, String> {
        let cfg = &self.cfg;
        let shim = crate::projects::ext_dir(cfg).join("pictures-rpc.mjs");
        if !shim.is_file() {
            return Err(format!("missing {}", shim.display()));
        }
        let p = &card["pictures"];
        // (a script names the files itself)
        let at = |f: &Value| in_models(&cfg.llm_root, f.as_str().unwrap_or("")).unwrap_or_default();
        let mut places = json!({"model": at(&card["server"]["model"])});
        for (k, v) in card["server"]["parts"].as_object().into_iter().flatten() {
            places[k] = json!(at(v));
        }
        let film = films(card).then(|| {
            let v = &card["video"];
            json!({"files": places, "recipe": v["recipe"], "words": v["words"], "first": v["first"], "fps": v["fps"], "seconds": v["seconds"], "most": v["most"], "shapes": v["shapes"], "takes": card["measured"]["film_s"]})
        });
        let conf = json!({"film": film, "recipe": p["recipe"], "files": places, "cwd": cwd, "sessionDir": cfg.sessions_dir, "sessionFile": file, "port": card["server"]["port"], "keyFile": key_file(cfg, str_of(card, "id")),
            "model": card["api"]["modelId"], "label": card["label"], "contextWindow": card["api"]["contextWindow"], "steps": p["steps"], "cfg": p["cfg"],
            "distilled": p["distilled"], "sampler": p["sampler"], "negative": p["negative"], "shapes": p["shapes"]});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_PICTURES_CONF", conf.to_string());
        hidden(&mut cmd);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn card() -> Value {
        json!({"id": "p1", "label": "Painter", "description": "D", "kind": KIND, "server": {"port": 8112, "build": "sd.cpp-vulkan-b1", "model": "models/a.gguf", "parts": {"vae": "models/v.safetensors", "llm": "models/t.gguf"}, "args": ["--max-vram", "-1"]},
            "api": {"modelId": "p1", "contextWindow": 4096, "maxTokens": 1, "reasoning": false}, "guard": {"budgetChars": 1000}, "pictures": {"steps": 8, "cfg": 1.0, "shapes": {"wide": [1344, 768]}}})
    }
    fn with(at: &str, v: Value) -> String {
        let mut c = card();
        *c.pointer_mut(at).unwrap() = v;
        crate::cards::card_error(&c, "p1", false)
    }
    /// a model that was set up by one of the engine's recipes: its parts go by the recipe's names, and the server starts without a file
    #[test]
    fn a_card_with_a_recipe_names_its_parts_as_the_recipe_does() {
        let mut c = card();
        c["server"]["parts"] = json!({"vae_path": "models/v.safetensors", "text_path": "models/t.gguf"});
        assert!(!crate::cards::card_error(&c, "p1", false).is_empty());
        c["pictures"]["recipe"] = json!("krea2-turbo-txt2img");
        assert_eq!(crate::cards::card_error(&c, "p1", false), "");
        for (at, v) in [("/pictures/recipe", json!("../x")), ("/pictures/recipe", json!("")), ("/server/parts", json!({"vae": "models/v"})), ("/server/parts", json!({"x\"; go()_path": "models/v"}))] {
            let mut b = c.clone();
            *b.pointer_mut(at).unwrap() = v;
            assert!(!crate::cards::card_error(&b, "p1", false).is_empty(), "{}", at);
        }
        assert_eq!(recipe(&c), Some("krea2-turbo-txt2img"));
        let mut f = c.clone();
        f["video"] = json!({"recipe": "wan2-2-ti2v-5b-txt2video", "fps": 16, "seconds": 2, "most": 5, "shapes": {"wide": [832, 480]}, "words": true, "first": false});
        assert_eq!((crate::cards::card_error(&f, "p1", false).as_str(), films(&f), recipe(&f)), ("", true, Some("wan2-2-ti2v-5b-txt2video")));
        let one = [json!({"kind": "picture"})];
        assert!(no_files(Some(&f), &one).is_err_and(|e| e.contains("words alone")));
        f["video"]["first"] = json!(true);
        assert!(no_files(Some(&f), &one).is_ok());
        f["video"]["shapes"]["wide"] = json!([840, 480]);
        assert!(crate::cards::card_error(&f, "p1", false).contains("video.shapes"));
    }
    #[test]
    fn a_picture_card_says_what_is_wrong_with_it() {
        assert_eq!(crate::cards::card_error(&card(), "p1", false), "");
        for (at, v, want) in [
            ("/server/port", json!(80), "server.port"),
            ("/server/build", json!("..\\x"), "server.build"),
            ("/server/model", json!(" "), "server.model"),
            ("/server/parts", json!({"lora": "x"}), "server.parts"),
            ("/pictures/steps", json!(0), "pictures.steps"),
            ("/pictures/cfg", json!("1"), "pictures.cfg"),
            ("/pictures/shapes", json!({"wide": [1000, 768]}), "pictures.shapes"),
            ("/api/contextWindow", json!(1), "api.contextWindow"),
        ] {
            assert!(with(at, v).starts_with(want), "{}", at);
        }
    }
    /// the cards that "Add a model" writes (updates\pictures.py, `card`), with everything that it may put on one
    #[test]
    fn the_cards_that_the_setup_writes_are_right() {
        let mut c = json!({"id": "pic-mix", "label": "Mix", "description": "Makes pictures (Stable Diffusion XL). About 9 seconds each on this PC.", "kind": KIND,
            "server": {"port": 8150, "build": "sd.cpp-vulkan-master-1339-75c49f8", "model": "models\\x\\mix.safetensors", "parts": {}, "args": ["--offload-to-cpu", "--force-sdxl-vae-conv-scale"], "whole": true},
            "api": {"modelId": "pic-mix", "contextWindow": 4096, "maxTokens": 1, "reasoning": false}, "guard": {"budgetChars": 4000}, "pictures": {"steps": 25, "cfg": 6.0}, "measured": {"picture_s": 9.1, "first_s": 20.4, "size": [1024, 1024]}});
        assert_eq!(crate::cards::card_error(&c, "pic-mix", false), "");
        c["server"]["parts"] = json!({"clip_l": "a", "t5xxl": "b", "vae": "c", "llm": "d"});
        c["pictures"] = json!({"steps": 4, "cfg": 1.0, "distilled": 3.5, "shapes": {"square": [512, 512], "wide": [768, 448], "tall": [448, 768]}});
        assert_eq!(crate::cards::card_error(&c, "pic-mix", false), "");
        c["pictures"]["shapes"] = json!({"square": [768, 768], "wide": [1024, 576], "tall": [576, 1024]});
        // (on a PC with two graphics cards: which one)
        c["server"]["env"] = json!({"GGML_VK_VISIBLE_DEVICES": "1"});
        assert_eq!(crate::cards::card_error(&c, "pic-mix", false), "");
    }
    fn clips() -> Value {
        json!({"id": "f1", "label": "LTX-2.5", "description": "D", "kind": KIND, "server": {"port": 8151, "build": "sd.cpp-vulkan-b1", "model": "models/l/a.gguf",
            "parts": {"text": "models/l/t.gguf", "vae": "models/l/v.safetensors", "audio": "models/l/s.safetensors", "upscaler": "models/l/u.safetensors"}, "args": []},
            "api": {"modelId": "f1", "contextWindow": 4096, "maxTokens": 1, "reasoning": false}, "guard": {"budgetChars": 8000},
            "video": {"family": "ltx-2.5", "fps": 24, "seconds": 5, "most": 10}, "measured": {"film_s": 143.0, "seconds": 5, "size": [1280, 704]}})
    }
    /// ... and the one of a model that makes videos (updates\films.py)
    #[test]
    fn a_video_card_says_what_is_wrong_with_it() {
        let err = |c: &Value| crate::cards::card_error(c, "f1", false);
        assert_eq!(err(&clips()), "");
        assert!(films(&clips()) && draws(&clips()) && !films(&card()));
        for (at, v, want) in [
            ("/server/parts", json!({"vae": "a"}), "server.parts"),
            ("/server/parts/audio", json!(""), "server.parts"),
            ("/server/parts", json!({"llm": "a"}), "server.parts"),
            ("/video/fps", json!(0), "video.fps"),
            ("/video/most", json!(300), "video.most"),
            ("/video/seconds", json!("5"), "video.seconds"),
        ] {
            let mut c = clips();
            *c.pointer_mut(at).unwrap() = v;
            assert!(err(&c).starts_with(want), "{}: {}", at, err(&c));
        }
        let mut c = clips();
        c["video"]["shapes"] = json!({"wide": [1000, 704]});
        assert!(err(&c).starts_with("video.shapes"));
        c["video"]["shapes"] = json!({"wide": [1280, 704]});
        assert_eq!(err(&c), "");
        // what a card may not say of the server holds here too
        c["server"]["args"] = json!(["--listen-ip", "0.0.0.0"]);
        assert!(!err(&c).is_empty());
    }
    /// the engine's scripts read models from the folder "models" and from nowhere else
    #[test]
    fn the_files_of_a_video_model_lie_in_models() {
        let root = if cfg!(windows) { Path::new("D:\\r") } else { Path::new("/r") };
        assert_eq!(in_models(root, "models/l/a.gguf").as_deref(), Some("models/l/a.gguf"));
        assert_eq!(in_models(root, &root.join("models").join("l").join("a.gguf").to_string_lossy()).as_deref(), Some("models/l/a.gguf"));
        for f in ["state/a.gguf", "models", "models/../x.gguf", if cfg!(windows) { "E:\\models\\a.gguf" } else { "/other/models/a.gguf" }] {
            assert_eq!(in_models(root, f), None, "{}", f);
        }
    }
    /// SECURITY.md: where it listens, its key, its files and downloads are not a card's to say
    #[test]
    fn a_card_cannot_open_the_picture_server_to_others() {
        for a in [
            json!(["--listen-ip", "0.0.0.0"]), json!(["-l", "0.0.0.0"]), json!(["--api-key", "x"]), json!(["--api-key-file", "x"]), json!(["--cors-origins", "*"]), json!(["--autodl", "on"]),
            json!(["--allow-download-host", "x"]), json!(["--model-dir", "C:/"]), json!(["--output-dir", "C:/"]), json!(["--serve-html-path", "x"]), json!(["--max-vram"]), json!(["--max-vram", "--listen-ip"]), json!(["--listen-ip=0.0.0.0"]),
        ] {
            assert!(with("/server/args", a.clone()).starts_with("server.args"), "{}", a);
        }
        let mut c = card();
        c["server"]["command"] = json!("x");
        assert!(crate::cards::card_error(&c, "p1", false).contains("test mode"));
    }
    #[test]
    fn the_server_gets_a_new_key_and_stays_on_this_pc() {
        let root = std::env::temp_dir().join(format!("od-pictures-rs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sd.cpp-vulkan-b1")).unwrap();
        let mut cfg = Config::from_env();
        cfg.llm_root = root.clone();
        cfg.state_dir = root.join("state");
        let abs = |p: &str| format!("ABS/{}", p);
        assert!(server(&cfg, &card(), 8112, &abs).unwrap_err().starts_with("missing"));
        std::fs::write(root.join("sd.cpp-vulkan-b1").join(format!("sd-server{}", crate::os::EXE)), "").unwrap();
        let (_, a) = server(&cfg, &card(), 8112, &abs).unwrap();
        let at = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone()).unwrap_or_default();
        assert_eq!((at("--listen-ip"), at("--listen-port"), at("--autodl")), ("127.0.0.1".into(), "8112".into(), "off".into()));
        assert_eq!((at("--diffusion-model"), at("--vae"), at("--llm")), ("ABS/models/a.gguf".into(), "ABS/models/v.safetensors".into(), "ABS/models/t.gguf".into()));
        assert!(!a.iter().any(|x| x == "--api-key"), "the key is not on the command line");
        let one = std::fs::read_to_string(at("--api-key-file")).unwrap();
        server(&cfg, &card(), 8112, &abs).unwrap();
        let two = std::fs::read_to_string(at("--api-key-file")).unwrap();
        assert!(one.len() == 48 && one != two);
        let _ = std::fs::remove_dir_all(&root);
    }
}
