// od-relay: the owner's own relay server (odlink\src\relay.rs does the work).
//   od-relay setup --host <name or address>[:port] [--dir <folder>]   make the key and the secret, print the setup line
//   od-relay line [--dir <folder>]                                    print the setup line again
//   od-relay run [--bind <address>] [--dir <folder>]                  serve (the port is the one in the setup line)
// The folder holds one file, relay.json (readable by its owner only): the relay's key, the secret and its public name.
use odlink::relay::{with_port, RelayInfo, Server, ServerCfg};
use odlink::{hex, keypair, unhex, Keys};
use serde_json::{json, Value};
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

fn write_private(f: &Path, t: &str) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(f)?.write_all(t.as_bytes())
}
fn load(dir: &Path) -> Result<(RelayInfo, Keys), String> {
    let f = dir.join("relay.json");
    let v: Value = std::fs::read_to_string(&f).map_err(|e| format!("{}: {} (run `od-relay setup --host <name>` first)", f.display(), e)).and_then(|t| serde_json::from_str(&t).map_err(|e| format!("{}: {}", f.display(), e)))?;
    let get = |k: &str| v[k].as_str().and_then(unhex).filter(|b| b.len() == 32).ok_or(format!("{}: no {}", f.display(), k));
    let keys = Keys { public: get("public")?, private: get("private")? };
    Ok((RelayInfo { addr: v["addr"].as_str().unwrap_or("").to_string(), key: keys.public.clone(), secret: Some(get("secret")?) }, keys))
}
fn setup(dir: &Path, host: &str) -> Result<RelayInfo, String> {
    let f = dir.join("relay.json");
    if f.exists() {
        return Err(format!("{} exists already: `od-relay line` prints its setup line. Remove the file to start over (every PC then needs the new line).", f.display()));
    }
    let (public, private) = keypair();
    // the secret is a second fresh private key: 32 random bytes
    let secret = keypair().1;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
    let v = json!({"addr": with_port(host), "public": hex(&public), "private": hex(&private), "secret": hex(&secret)});
    write_private(&f, &serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("{}: {}", f.display(), e))?;
    load(dir).map(|x| x.0)
}
fn run(dir: &Path, bind: Option<String>) -> Result<(), String> {
    let (info, keys) = load(dir)?;
    let port: u16 = info.addr.rsplit_once(':').and_then(|(_, p)| p.parse().ok()).ok_or("the setup has no port")?;
    let l = match &bind {
        Some(b) => TcpListener::bind((b.as_str(), port)),
        // both IPv6 and IPv4 where the system allows it
        None => TcpListener::bind(("::", port)).or_else(|_| TcpListener::bind(("0.0.0.0", port))),
    }
    .map_err(|e| format!("cannot listen on port {}: {}", port, e))?;
    let mut cfg = ServerCfg::new(keys, info.secret.clone().unwrap_or_default());
    cfg.log = true;
    let s = Server::start(l, cfg).map_err(|e| e.to_string())?;
    println!("od-relay on {} (key {})", s.addr, info.fp());
    loop {
        std::thread::park();
    }
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    let dir = get("--dir").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/var/lib/od-relay"));
    let r = match (a.first().map(String::as_str), get("--host")) {
        (Some("setup"), Some(h)) => setup(&dir, &h).map(|i| println!("{}", i.line())),
        (Some("line"), _) => load(&dir).map(|x| println!("{}", x.0.line())),
        (Some("run"), _) => run(&dir, get("--bind")),
        _ => Err("usage: od-relay setup --host <name or address>[:port] | line | run [--bind <address>]   (all: [--dir <folder>])".into()),
    };
    if let Err(e) = r {
        eprintln!("{}", e);
        std::process::exit(1);
    }
}
