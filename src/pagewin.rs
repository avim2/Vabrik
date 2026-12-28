// The window an HTML page opens in (pages.rs): Microsoft Edge, or Google Chrome where there is no Edge, as a program window
// of its own that reaches nothing. A page is a model's work, and a browser's rules for a page (the policy and the sandbox
// in pages.rs) do not stop all of its ways out: connection hints, WebRTC and a click with Ctrl held go past them. So the
// browser itself is started without a network:
//   a proxy that cannot exist, also for this PC's own addresses, and no name is ever looked up;
//   WebRTC may use that proxy only;
//   it goes to no address but the page's own file, whatever the page or a click asks for, other programs' links included.
// What this leaves open is a picture or the like in a shared folder on another computer, which Windows fetches and no proxy
// sees: that one is stopped by the page's wrapper.
// Every page gets a new, empty profile folder. A browser start joins a browser that already runs on the same profile, with
// that one's settings, so a page never shares one: not with the owner's browser and not with another page.
use crate::util::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const NO_BROWSER: &str = "This page needs Microsoft Edge or Google Chrome: Vabrik opens it in a window of theirs that is cut off from the internet. Neither is on this PC, so the page was not opened. Save a copy puts it into the project's folder.";

fn windows_dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("pages-window")
}

/// Edge, else Chrome, from where they install themselves or where Windows has them registered; never searched for by name
pub fn find_browser() -> Option<PathBuf> {
    let known = |vars: &[&str], rest: &str| vars.iter().filter_map(|v| std::env::var_os(v)).map(|d| PathBuf::from(d).join(rest)).find(|p| usable(p));
    known(&["ProgramFiles(x86)", "ProgramFiles"], r"Microsoft\Edge\Application\msedge.exe")
        .or_else(|| registered("msedge.exe"))
        .or_else(|| known(&["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"], r"Google\Chrome\Application\chrome.exe"))
        .or_else(|| registered("chrome.exe"))
}
fn usable(p: &Path) -> bool {
    p.is_absolute() && !off_pc(p) && p.is_file()
}
/// the program's place in Windows' App Paths list (read only)
fn registered(exe: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", exe).encode_utf16().chain([0]).collect();
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
        let mut buf = [0u16; 1024];
        let mut n = std::mem::size_of_val(&buf) as u32;
        let r = unsafe { RegGetValueW(root, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut n) };
        if r != 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]);
        let p = PathBuf::from(s.trim_end_matches('\0').trim_matches('"'));
        (p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(exe)) && usable(&p)).then_some(p)
    })
}

pub fn file_url(file: &Path) -> Result<String, String> {
    url::Url::from_file_path(file).map(String::from).map_err(|_| format!("Not a full path: {}", file.display()))
}

/// the start flags, for one page and its own profile folder
pub fn start_args(profile: &Path, url: &str) -> Vec<String> {
    let mut a: Vec<String> = vec![format!("--app={}", url), format!("--user-data-dir={}", profile.display())];
    a.extend(
        [
            // no network: Windows cannot connect to 0.0.0.0, and nothing on this PC can stand in for it
            "--proxy-server=http://0.0.0.0:9",
            "--proxy-bypass-list=<-loopback>",
            "--host-resolver-rules=MAP * ~NOTFOUND",
            // the rule above cuts names off, and the browser warns of it with a bar as if it were a danger: this takes the bar away
            "--test-type",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--disable-quic",
            // nothing of the browser's own: no welcome pages, sign-in, sync, extensions, updates or background traffic
            "--no-first-run",
            "--no-default-browser-check",
            "--allow-browser-signin=false",
            "--disable-sync",
            "--disable-extensions",
            "--disable-component-extensions-with-background-pages",
            "--disable-default-apps",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-domain-reliability",
            "--disable-client-side-phishing-detection",
            "--disable-background-mode",
            "--disable-breakpad",
            "--no-pings",
            "--deny-permission-prompts",
            "--disable-features=MediaRouter,DialMediaRouteProvider,OptimizationHints,Translate,msImplicitSignin",
            "--window-size=1100,820",
        ]
        .map(String::from),
    );
    a
}

/// the new profile's settings: it goes to the page's file and nowhere else, fetches nothing ahead and keeps nothing
pub fn seed_profile(profile: &Path, url: &str) -> Result<(), String> {
    let d = profile.join("Default");
    let prefs = json!({
        "policy": {"url_blocklist": ["*"], "url_allowlist": [url, "about:*"]},
        "net": {"network_prediction_options": 2},
        "webrtc": {"ip_handling_policy": "disable_non_proxied_udp", "multiple_routes_enabled": false, "nonproxied_udp_enabled": false},
        "signin": {"allowed": false, "allowed_on_next_startup": false},
        "credentials_enable_service": false,
        "profile": {"password_manager_enabled": false},
        "alternate_error_pages": {"enabled": false},
        "search": {"suggest_enabled": false}
    });
    std::fs::create_dir_all(&d)
        .and_then(|_| std::fs::write(profile.join("First Run"), ""))
        .and_then(|_| std::fs::write(d.join("Preferences"), prefs.to_string()))
        .map_err(|e| format!("Could not set up the page's window: {}", e))
}

/// a profile's folder goes. A file that is still being read (a virus scanner on a busy PC) keeps only itself: the others go at
/// once, so that the next try has little left to do. (std's remove_dir_all ends at the first such file)
pub(crate) fn gone(dir: &Path) -> bool {
    if std::fs::remove_dir_all(dir).is_ok() {
        return true;
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // (a link is no folder here: it goes itself, not what it leads to)
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            gone(&e.path());
        } else if std::fs::remove_file(e.path()).is_err() {
            let _ = std::fs::remove_dir(e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
    !dir.exists()
}

/// profiles of windows that were closed (a running browser holds its profile's lockfile; a start takes a moment to make it)
pub(crate) fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let young = e.metadata().and_then(|m| m.created()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|t| t < Duration::from_secs(120));
        if !young && !e.path().join("lockfile").exists() {
            gone(&e.path());
        }
    }
}

/// open one page's file in its window. Tests only learn how it would be started
pub fn open(cfg: &Config, file: &Path) -> Result<Vec<String>, String> {
    let url = file_url(file)?;
    let dir = windows_dir(cfg);
    let profile = dir.join(format!("w-{}", rand_hex(8)));
    let args = start_args(&profile, &url);
    if cfg.test_mode {
        return Ok(args);
    }
    let exe = find_browser().ok_or(NO_BROWSER)?;
    sweep(&dir);
    seed_profile(&profile, &url)?;
    let mut cmd = Command::new(&exe);
    apply_clean_env(&mut cmd, cfg);
    cmd.args(&args).current_dir(&profile).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map_err(|e| format!("Could not open the page's window ({}): {}", exe.display(), e))?;
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    /// one file that somebody still reads keeps only itself, and what a link leads to stays
    #[test]
    fn a_file_in_use_keeps_only_itself() {
        let base = std::env::temp_dir().join(format!("od-pagewin-{}", rand_hex(8)));
        let (d, out) = (base.join("c-1"), base.join("beside"));
        for f in ["a/1", "a/b/2", "a/b/3", "c/4", "5"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("mine"), "x").unwrap();
        assert!(crate::util::hidden(&mut Command::new("cmd")).args(["/c", "mklink", "/J"]).arg(d.join("c").join("way")).arg(&out).output().unwrap().status.success());
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("a/1")).unwrap();
        assert!(!gone(&d));
        let mut left = vec![];
        let mut to = vec![d.clone()];
        while let Some(x) = to.pop() {
            for e in std::fs::read_dir(x).unwrap().flatten() {
                left.push(e.path().strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/"));
                if e.file_type().unwrap().is_dir() {
                    to.push(e.path());
                }
            }
        }
        left.sort();
        assert_eq!(left, ["a", "a/1"]);
        drop(held);
        assert!(gone(&d) && !d.exists() && out.join("mine").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
