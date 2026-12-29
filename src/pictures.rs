// Models that make pictures. The engine is stable-diffusion.cpp's server (sd-server): a second program beside llama.cpp's, started,
// waited for and stopped by the same scheduler (sched.rs), so a picture model and a model that answers in words take turns on the
// graphics card like two of the latter. A chat with one is an ordinary chat; its child is extensions\pictures-rpc.mjs.
//
// It answers in chats without a project, and in nothing else: it reads no files, runs no commands and has no tools, so it can hold
// no role in a team, answer no research question and lead no project.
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
pub const ONLY_CHATS: &str = "makes pictures. It answers in chats without a project; it cannot read files, use tools or hold a role.";

pub fn draws(card: &Value) -> bool {
    card["kind"] == json!(KIND)
}
/// "" when the picture part of a card is right (cards.rs looked at its name and its api block)
pub fn card_error(c: &Value) -> String {
    let sv = &c["server"];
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
    if !sv["parts"].is_null() && !sv["parts"].as_object().is_some_and(|m| m.iter().all(|(k, v)| PARTS.contains(&k.as_str()) && text(v))) {
        return format!("server.parts must map {} to files", PARTS.join(", "));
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
/// files cannot go to a model that only reads what is asked for
pub fn no_files(card: Option<&Value>, files: usize) -> Result<(), String> {
    match card.filter(|c| files > 0 && draws(c)) {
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
        let conf = json!({"cwd": cwd, "sessionDir": cfg.sessions_dir, "sessionFile": file, "port": card["server"]["port"], "keyFile": key_file(cfg, str_of(card, "id")),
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
        assert_eq!(crate::cards::card_error(&c, "pic-mix", false), "");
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
