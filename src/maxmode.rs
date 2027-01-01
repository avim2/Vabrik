// Max mode: Windows started again with as little as possible beside Vabrik, so that the models here get the memory and the graphics card,
// and the way back to the PC as it was.
//
// What starts with Windows is switched off the way Task Manager's Startup page does it: a mark beside the entry. Nothing is deleted or
// uninstalled. How each one stood is written down before the first change, and only what is written down is put back, so an entry made
// meanwhile stays as it is. What starts for every user of the PC needs an administrator to be switched off: that is closed after signing
// in, by the exact place of its program. Protection against viruses is never touched and cannot be ticked. Only the owner starts it, at
// this PC: after a restart Windows waits for somebody to sign in, and no phone can do that.
//
// If Vabrik should not start any more, "Back to normal.cmd" beside it puts everything back without its window; so does taking it off.
use crate::store::write_json;
use crate::util::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Graphics::Gdi as gdi;
use windows_sys::Win32::System::Registry::{self as reg, HKEY};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const MARKS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const LOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const CHECK: &str = r"Software\VabrikCheck";
pub const BACK: &str = "Back to normal.cmd";

/// how an entry is started, and so how it is switched off
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// this user's list, and this user's Startup folder: a mark beside them
    Run,
    Folder,
    /// an app from the Store: its own switch
    Store,
    /// a task of this user's that runs at signing in
    Task,
    /// starts for everybody: closed after signing in
    All,
}
/// what starts with Windows
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Start {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// where it is switched: the name of the value, the file, the key, the task
    pub at: String,
    pub exe: String,
    /// "": goes off unless the owner unticks it; else why it stays by itself
    pub stays: String,
    /// never offered
    pub locked: bool,
}
/// how one switch stood before
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Was {
    Mark { sub: String, name: String, bytes: Option<Vec<u8>> },
    Store { key: String, state: u32 },
    Task { path: String },
    Reopen { value: Option<u32> },
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Screen {
    pub name: String,
    pub on: bool,
    pub main: bool,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub hz: u32,
}
/// what is written down (state\max.json) before anything is changed
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Record {
    pub at: u64,
    pub was: Vec<Was>,
    /// programs to close after signing in, by their place
    pub close: Vec<String>,
    /// Windows' own extras are closed too
    pub extras: bool,
    pub screens: Vec<Screen>,
    /// model mode was off and was switched on for this
    pub mode: bool,
    /// what was in use before (memory, graphics card), and after signing in
    pub before: (u64, u64),
    pub after: Option<(u64, u64)>,
    /// names of what was closed
    pub closed: Vec<String>,
    /// the start of Windows (when) after which that was done last
    #[serde(default)]
    pub boot: u64,
}
impl Record {
    /// is there something to close and to measure now? What starts for everybody comes up again after each start of Windows
    fn due(&self, boot: u64, now: u64) -> bool {
        self.after.is_none() || now.saturating_sub(boot) < SOON && self.boot.abs_diff(boot) > 60_000
    }
}
/// so long after its start Windows is still bringing up what starts with it, in ms
const SOON: u64 = 15 * 60 * 1000;
fn boot() -> u64 {
    now_ms().saturating_sub(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() })
}

// ---------------------------------------------------------------- where it looks. A test has a branch of the registry and folders of its own
#[derive(Clone)]
pub struct Place {
    base: String,
    pub state: PathBuf,
    exe: PathBuf,
    /// where "Back to normal.cmd" goes
    home: PathBuf,
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn said(c: u32) -> Result<(), String> {
    if c == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(c as i32).to_string()) }
}
/// the values of a key: (name, type, bytes)
pub(crate) fn values(root: HKEY, path: &str) -> Vec<(String, u32, Vec<u8>)> {
    let mut v = vec![];
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if reg::RegOpenKeyExW(root, wide(path).as_ptr(), 0, reg::KEY_READ, &mut k) != 0 {
            return v;
        }
        let mut data = vec![0u8; 64 * 1024];
        for i in 0.. {
            let (mut n, mut len, mut ty, mut size) = (vec![0u16; 16384], 16384u32, 0u32, data.len() as u32);
            match reg::RegEnumValueW(k, i, n.as_mut_ptr(), &mut len, std::ptr::null(), &mut ty, data.as_mut_ptr(), &mut size) {
                0 => v.push((String::from_utf16_lossy(&n[..len as usize]), ty, data[..size as usize].to_vec())),
                234 => continue, // (longer than any program's line)
                _ => break,
            }
        }
        reg::RegCloseKey(k);
    }
    v
}
fn keys(root: HKEY, path: &str) -> Vec<String> {
    use std::ptr::null_mut as nul;
    let mut v = vec![];
    unsafe {
        let mut k: HKEY = nul();
        if reg::RegOpenKeyExW(root, wide(path).as_ptr(), 0, reg::KEY_READ, &mut k) != 0 {
            return v;
        }
        for i in 0.. {
            let (mut n, mut len) = ([0u16; 256], 256u32);
            match reg::RegEnumKeyExW(k, i, n.as_mut_ptr(), &mut len, nul(), nul(), nul(), nul()) {
                0 => v.push(String::from_utf16_lossy(&n[..len as usize])),
                234 => continue,
                _ => break,
            }
        }
        reg::RegCloseKey(k);
    }
    v
}
pub(crate) fn text(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&w).trim_end_matches('\0').to_string()
}
fn number(b: &[u8]) -> Option<u32> {
    b.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
/// Task Manager's mark: an even first byte is on, and so is no mark at all
fn on(mark: Option<&Vec<u8>>) -> bool {
    mark.and_then(|m| m.first()).is_none_or(|b| b & 1 == 0)
}
/// the mark for "off": 3, and when
fn off_mark() -> Vec<u8> {
    let t = (now_ms() + 11_644_473_600_000) * 10_000;
    [3u8, 0, 0, 0].into_iter().chain(t.to_le_bytes()).collect()
}
/// the program in a line that starts one
pub fn program(line: &str) -> String {
    let l = expand(line.trim());
    if let Some(r) = l.strip_prefix('"') {
        return r.split('"').next().unwrap_or("").to_string();
    }
    match l.to_ascii_lowercase().find(".exe") {
        Some(i) => l[..i + 4].to_string(),
        None => l.split_whitespace().next().unwrap_or("").to_string(),
    }
}
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.split('%');
    out += it.next().unwrap_or("");
    let rest: Vec<&str> = it.collect();
    let mut i = 0;
    while i < rest.len() {
        match (i + 1 < rest.len()).then(|| std::env::var(rest[i]).ok()).flatten() {
            Some(v) => {
                out += &v;
                out += rest[i + 1];
                i += 2;
            }
            None => {
                out.push('%');
                out += rest[i];
                i += 1;
            }
        }
    }
    out
}

/// what protects the PC: never offered, never closed
const GUARDS: [&str; 24] = [
    "securityhealth", "windows security", "defender", "msmpeng", "malwarebytes", "bitdefender", "kaspersky", "norton", "avast", "avgui", "avira", "eset security", r"\eset\", "sophos", "mcafee", "trend micro", "f-secure", "crowdstrike", "sentinel", "gdata",
    "webroot", "panda", "comodo", "zonealarm",
];
/// what a PC may need to work as it should: stays unless the owner ticks it
const NEEDED: [(&str, &[&str]); 5] = [
    ("Looks after fans and hardware", &["afterburner", "rtss", "rivatuner", "fancontrol", "fan control", "speedfan", "argusmonitor", "icue", "nzxt", "liquidctl", "armoury", "throttlestop"]),
    ("Sound", &["rtkaud", "rthdvcpl", "realtek", "nahimic", "waves", "dolby", "dtsx", "voicemeeter", "focusrite"]),
    ("Keyboard, mouse or touchpad", &["synaptics", "syntp", "elantech", "etdctrl", "hotkey", "touchpad"]),
    ("A way into this PC, or its network", &["tailscale", "zerotier", "wireguard", "openvpn", "nordvpn", "protonvpn", "mullvad", "expressvpn", "cloudflare warp", "teamviewer", "anydesk", "rustdesk", "parsec"]),
    ("Helps with seeing or hearing", &["nvda", "jaws", "magnif", "narrator", "zoomtext", "eyegaze", "tobii"]),
];
fn why_stays(name: &str, exe: &str) -> (String, bool) {
    let t = format!("{} {}", name, exe).to_lowercase();
    if GUARDS.iter().any(|g| t.contains(g)) {
        return ("Protects this PC".into(), true);
    }
    (NEEDED.iter().find(|(_, l)| l.iter().any(|x| t.contains(x))).map(|(w, _)| w.to_string()).unwrap_or_default(), false)
}
/// a name to read: an entry named after its program or with a long number behind it says little
fn call(name: &str, exe: &str) -> String {
    let stem = |s: &str| Path::new(s).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut n = name.trim().trim_end_matches(".lnk").to_string();
    let coded = n.rsplit(['_', '-']).next().is_some_and(|l| l.len() >= 12 && l.chars().all(|c| c.is_ascii_hexdigit()));
    if n.is_empty() || coded || n.starts_with("com.") || n.starts_with("electron.app.") {
        n = n.strip_prefix("electron.app.").map(String::from).unwrap_or_else(|| stem(exe));
    }
    match n.to_lowercase().as_str() {
        "msedge" => "Microsoft Edge".into(),
        "firefox" => "Firefox".into(),
        "lghub" | "lghub_system_tray" => "Logitech G HUB".into(),
        _ => {
            let mut c = n.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(name.into())
        }
    }
}

/// asks Windows what the registry does not say: tasks at signing in, where the links of a Startup folder lead, which programs have a window
/// open; and whether what this program writes into the registry reaches Windows at all (a program started from within another app may have
/// a copy of its own)
const ASK: &str = r#"
$ErrorActionPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8
$a=$env:OD_ARG|ConvertFrom-Json; $me="$env:USERDOMAIN\$env:USERNAME"; $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value; $t=@(); $l=@()
foreach($x in Get-ScheduledTask){ if($x.TaskPath -like '\Microsoft\*' -or $x.State -eq 'Disabled'){continue}
 if(-not ($x.Triggers|?{$_.CimClass.CimClassName -eq 'MSFT_TaskLogonTrigger'})){continue}
 $u=$x.Principal.UserId; if($u -ne $env:USERNAME -and $u -ne $me -and $u -ne $sid){continue}
 $t+=[pscustomobject]@{at="$($x.TaskPath)$($x.TaskName)";exe="$(($x.Actions|select -First 1).Execute)"} }
$w=New-Object -ComObject WScript.Shell; foreach($f in $a.links){ $l+=[pscustomobject]@{file=$f;exe="$($w.CreateShortcut($f).TargetPath)"} }
$o=@(Get-Process|?{$_.MainWindowTitle -and $_.Id -ne $a.pid -and $_.Name -notmatch '^(explorer|TextInputHost|ApplicationFrameHost|SystemSettings|ShellExperienceHost|StartMenuExperienceHost|SearchHost)$'}|%{if($_.Description){$_.Description}else{$_.Name}}|sort -Unique)
$r=Invoke-CimMethod -Namespace root\default -ClassName StdRegProv -MethodName GetStringValue -Arguments @{hDefKey=[uint32]2147483651;sSubKeyName="$sid\$($a.key)";sValueName='v'}
ConvertTo-Json @{tasks=$t;links=$l;open=$o;real=($null -eq $r -or $r.sValue -eq $a.v)} -Depth 4 -Compress
"#;
const TASKS: &str = r#"
$a=$env:OD_ARG|ConvertFrom-Json; $bad=@()
foreach($x in $a.tasks){ $i=$x.LastIndexOf('\'); $p=$x.Substring(0,$i+1); $n=$x.Substring($i+1)
 # (a task that is gone, with the program it was of, has nothing to be switched on again)
 if($a.on -and -not (Get-ScheduledTask -TaskPath $p -TaskName $n -ErrorAction SilentlyContinue)){continue}
 try{ if($a.on){Enable-ScheduledTask -TaskPath $p -TaskName $n -ErrorAction Stop|Out-Null}else{Disable-ScheduledTask -TaskPath $p -TaskName $n -ErrorAction Stop|Out-Null} }catch{ $bad+=$x } }
ConvertTo-Json @{done=$true;bad=$bad} -Compress
"#;
fn shell(script: &str, arg: &Value) -> Value {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]).env("OD_ARG", arg.to_string());
    let t = run_out(&mut c, 60_000);
    t.lines().rev().find_map(|l| serde_json::from_str(l.trim()).ok()).unwrap_or(Value::Null)
}
fn run_out(c: &mut Command, ms: u64) -> String {
    use std::process::Stdio;
    let Ok(mut ch) = hidden(c).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return String::new() };
    let (pid, mut out) = (ch.id(), ch.stdout.take());
    let read = std::thread::spawn(move || {
        let mut s = vec![];
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut s);
        }
        String::from_utf8_lossy(&s).into_owned()
    });
    let t = std::time::Instant::now();
    while !matches!(ch.try_wait(), Ok(Some(_)) | Err(_)) {
        if t.elapsed().as_millis() as u64 > ms {
            kill_tree(pid);
            let _ = ch.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    read.join().unwrap_or_default()
}
/// a JSON list, also when it holds one thing only (PowerShell writes that one without the brackets)
fn many(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(l) => l.clone(),
        Value::Null => vec![],
        x => vec![x.clone()],
    }
}

impl Place {
    /// `test`: nothing of this PC's own settings is read or written
    pub fn new(cfg: &Config) -> Place {
        let exe = std::env::current_exe().unwrap_or_default();
        let base = if cfg.test_mode { format!(r"Software\VabrikTest\{:x}\", crc(&cfg.state_dir)) } else { String::new() };
        Place { base, state: cfg.state_dir.clone(), exe, home: if cfg.test_mode { cfg.state_dir.clone() } else { cfg.llm_root.clone() } }
    }
    pub fn test(&self) -> bool {
        !self.base.is_empty()
    }
    fn me(&self, p: &str) -> String {
        format!("{}{}", self.base, p)
    }
    /// what every user of the PC shares
    fn all(&self, p: &str) -> (HKEY, String) {
        if self.test() { (reg::HKEY_CURRENT_USER, format!(r"{}Machine\{}", self.base, p)) } else { (reg::HKEY_LOCAL_MACHINE, p.into()) }
    }
    fn set(&self, path: &str, name: &str, ty: u32, b: &[u8]) -> Result<(), String> {
        said(unsafe { reg::RegSetKeyValueW(reg::HKEY_CURRENT_USER, wide(&self.me(path)).as_ptr(), wide(name).as_ptr(), ty, b.as_ptr() as *const _, b.len() as u32) })
    }
    fn unset(&self, path: &str, name: &str) -> Result<(), String> {
        match unsafe { reg::RegDeleteKeyValueW(reg::HKEY_CURRENT_USER, wide(&self.me(path)).as_ptr(), wide(name).as_ptr()) } {
            2 => Ok(()),
            c => said(c),
        }
    }
    fn mine(&self, path: &str) -> Vec<(String, u32, Vec<u8>)> {
        values(reg::HKEY_CURRENT_USER, &self.me(path))
    }
    fn one(&self, path: &str, name: &str) -> Option<Vec<u8>> {
        self.mine(path).into_iter().find(|v| v.0.eq_ignore_ascii_case(name)).map(|v| v.2)
    }
    fn folder(&self, all: bool) -> PathBuf {
        if self.test() {
            return self.state.join(if all { "startup-all" } else { "startup" });
        }
        let v = std::env::var(if all { "ProgramData" } else { "APPDATA" }).unwrap_or_default();
        PathBuf::from(v).join(crate::os::rel(r"Microsoft\Windows\Start Menu\Programs\Startup"))
    }
    fn ask(&self, script: &str, arg: &Value) -> Value {
        if self.test() {
            // (what the tests' PC answers, and what it was asked to do)
            if script == TASKS {
                let _ = append(&self.state.join("max-test.log"), &arg.to_string());
                return json!({"done": true, "bad": []});
            }
            return read_json(&self.state.join("max-test.json")).unwrap_or(json!({"real": true}));
        }
        shell(script, arg)
    }
    pub fn record(&self) -> Option<Record> {
        serde_json::from_value(read_json(&self.state.join("max.json"))?).ok()
    }
    fn write(&self, r: &Record) -> Result<(), String> {
        write_json(&self.state.join("max.json"), &json!(r)).map_err(|e| format!("What is switched off could not be written down, so nothing was changed: {}", e))
    }

    /// what starts with Windows and is switched on, what else is open, and whether changes made here reach Windows
    pub fn look(&self) -> (Vec<Start>, Vec<String>, bool) {
        let files = |d: PathBuf| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file() && p.file_name().is_some_and(|n| !n.eq_ignore_ascii_case("desktop.ini"))).collect() };
        let (own, all) = (files(self.folder(false)), files(self.folder(true)));
        let v = rand_hex(8);
        let _ = self.set(CHECK, "v", reg::REG_SZ, &wide(&v).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>());
        let a = self.ask(ASK, &json!({"links": own.iter().chain(&all).map(|p| p.to_string_lossy()).collect::<Vec<_>>(), "pid": std::process::id(), "key": CHECK, "v": v}));
        unsafe { reg::RegDeleteTreeW(reg::HKEY_CURRENT_USER, wide(&self.me(CHECK)).as_ptr()) };
        let leads = |p: &Path| many(&a["links"]).iter().find(|l| Path::new(str_of(l, "file")) == p).map(|l| str_of(l, "exe").to_string()).filter(|e| !e.is_empty()).unwrap_or(p.to_string_lossy().into_owned());
        let mut l: Vec<Start> = vec![];
        let us = self.exe.to_string_lossy().to_lowercase();
        let mut add = |kind: Kind, at: &str, name: &str, exe: String| {
            // (Vabrik itself is what this is for)
            if exe.to_lowercase() == us || [r"\vabrik.exe", r"\open-desk.exe"].iter().any(|n| exe.to_lowercase().ends_with(n)) {
                return;
            }
            // (what starts for everybody is closed by its place: a program of Windows itself is started by much else too)
            let (stays, locked) = if kind == Kind::All && of_windows(&exe) && why_stays(name, &exe).0.is_empty() { ("Part of Windows".into(), true) } else { why_stays(name, &exe) };
            let id = format!("{}:{}", json!(kind).as_str().unwrap_or(""), at);
            l.push(Start { id, name: call(name, &exe), kind, at: at.into(), exe, stays, locked });
        };
        let marks = |s: &str| -> std::collections::HashMap<String, Vec<u8>> { self.mine(&format!(r"{}\{}", MARKS, s)).into_iter().map(|v| (v.0, v.2)).collect() };
        let m = marks("Run");
        for (n, _, b) in self.mine(RUN).iter().filter(|v| !v.0.is_empty() && on(m.get(&v.0))) {
            add(Kind::Run, n, n, program(&text(b)));
        }
        let m = marks("StartupFolder");
        for p in &own {
            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if on(m.get(&n)) {
                add(Kind::Folder, &n, &n, leads(p));
            }
        }
        for pkg in keys(reg::HKEY_CURRENT_USER, &self.me(STORE)) {
            for t in keys(reg::HKEY_CURRENT_USER, &format!(r"{}\{}", self.me(STORE), pkg)) {
                let at = format!(r"{}\{}", pkg, t);
                // (2: switched on by its user; 4: by a rule of the PC's administrator, which is not ours to change)
                if self.one(&format!(r"{}\{}", STORE, at), "State").and_then(|b| number(&b)) == Some(2) {
                    let n = pkg.split('_').next().unwrap_or(&pkg).rsplit('.').next().unwrap_or(&pkg).to_string();
                    add(Kind::Store, &at, &n, String::new());
                }
            }
        }
        for t in many(&a["tasks"]) {
            let at = str_of(&t, "at").to_string();
            add(Kind::Task, &at, at.rsplit('\\').next().unwrap_or(&at), program(str_of(&t, "exe")));
        }
        for (path, sub) in [(RUN, "Run"), (RUN32, "Run32")] {
            let (root, p) = self.all(path);
            let (mr, mp) = self.all(&format!(r"{}\{}", MARKS, sub));
            let m: std::collections::HashMap<String, Vec<u8>> = values(mr, &mp).into_iter().map(|v| (v.0, v.2)).collect();
            for (n, _, b) in values(root, &p).iter().filter(|v| !v.0.is_empty() && on(m.get(&v.0))) {
                add(Kind::All, &format!(r"{}\{}", sub, n), n, program(&text(b)));
            }
        }
        for p in &all {
            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            add(Kind::All, &format!(r"Folder\{}", n), &n, leads(p));
        }
        l.sort_by_key(|s| s.name.to_lowercase());
        let open = many(&a["open"]).iter().filter_map(|x| x.as_str().map(String::from)).collect();
        (l, open, a["real"] != json!(false))
    }

    /// writes down how it stands, then switches off what `off` names. What went wrong is undone
    pub fn enter(&self, off: &[String], extras: bool, one_screen: bool, mode: bool) -> Result<Record, String> {
        if self.record().is_some() {
            return Err("Max mode is on already.".into());
        }
        let (l, _, real) = self.look();
        if !real {
            return Err("Vabrik was started from inside another app, and what it changes in Windows' settings would stay in that app. Close Vabrik, start it from the Start menu, and try again.".into());
        }
        let l: Vec<Start> = l.into_iter().filter(|s| !s.locked && off.contains(&s.id)).collect();
        let mut r = Record { at: now_ms(), extras, mode, before: in_use(), ..Default::default() };
        let mut tasks = vec![];
        for s in &l {
            match s.kind {
                Kind::Run | Kind::Folder => {
                    let sub = if s.kind == Kind::Run { "Run" } else { "StartupFolder" };
                    r.was.push(Was::Mark { sub: sub.into(), name: s.at.clone(), bytes: self.one(&format!(r"{}\{}", MARKS, sub), &s.at) });
                }
                Kind::Store => r.was.push(Was::Store { key: s.at.clone(), state: 2 }),
                Kind::Task => {
                    tasks.push(s.at.clone());
                    r.was.push(Was::Task { path: s.at.clone() });
                }
                Kind::All => r.close.push(s.exe.clone()),
            }
        }
        // (Windows opening again what was open before a restart)
        r.was.push(Was::Reopen { value: self.one(LOGON, "RestartApps").and_then(|b| number(&b)) });
        if one_screen {
            r.screens = screens();
        }
        self.write(&r)?;
        let go = || -> Result<Vec<String>, String> {
            // the way back without a window, before the first change
            let line = format!("@echo off\r\nrem Puts back what Vabrik's max mode switched off. Restart Windows afterwards.\r\nchcp 65001 >nul\r\n\"{}\" --normal\r\n", self.exe.display());
            std::fs::write(self.home.join(BACK), line).map_err(|e| e.to_string())?;
            for w in &r.was {
                match w {
                    Was::Mark { sub, name, .. } => self.set(&format!(r"{}\{}", MARKS, sub), name, reg::REG_BINARY, &off_mark())?,
                    Was::Store { key, .. } => self.set(&format!(r"{}\{}", STORE, key), "State", reg::REG_DWORD, &1u32.to_le_bytes())?,
                    Was::Task { .. } => {}
                    Was::Reopen { .. } => self.set(LOGON, "RestartApps", reg::REG_DWORD, &0u32.to_le_bytes())?,
                }
            }
            let mut stay = vec![];
            if !tasks.is_empty() {
                let a = self.ask(TASKS, &json!({"tasks": tasks, "on": false}));
                stay = if a["done"] == json!(true) { many(&a["bad"]).iter().filter_map(|x| x.as_str().map(String::from)).collect() } else { tasks.clone() };
            }
            self.next("--max-start")?;
            Ok(stay)
        };
        match go() {
            Ok(stay) => {
                // a task that only an administrator may switch goes on starting: its program is closed like those of every user
                r.close.extend(l.iter().filter(|s| stay.contains(&s.at) && !s.exe.is_empty()).map(|s| s.exe.clone()));
                r.was.retain(|w| !matches!(w, Was::Task { path } if stay.contains(path)));
                self.write(&r)?;
                if one_screen && !self.test() {
                    main_only(&r.screens);
                }
                Ok(r)
            }
            Err(e) => {
                let back = self.leave().err().unwrap_or_else(|| "Everything is as it was.".into());
                Err(format!("Windows did not take the change: {}. {}", e.trim_end_matches('.'), back))
            }
        }
    }
    /// what Windows starts once at the next signing in
    fn next(&self, how: &str) -> Result<(), String> {
        let line = format!("\"{}\" {}", self.exe.display(), how);
        self.set(ONCE, "VabrikMax", reg::REG_SZ, &wide(&line).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>())
    }
    /// everything back as it was written down. The record stays until all of it is
    pub fn leave(&self) -> Result<(), String> {
        let Some(r) = self.record() else { return Ok(()) };
        let mut bad = vec![];
        let mut tasks = vec![];
        for w in &r.was {
            let (what, e) = match w {
                Was::Mark { sub, name, bytes } => {
                    let p = format!(r"{}\{}", MARKS, sub);
                    (name.clone(), match bytes {
                        Some(b) => self.set(&p, name, reg::REG_BINARY, b),
                        None => self.unset(&p, name),
                    })
                }
                // (an app that was taken off meanwhile has no switch any more, and gets none)
                Was::Store { key, state } => (key.clone(), if self.one(&format!(r"{}\{}", STORE, key), "State").is_some() { self.set(&format!(r"{}\{}", STORE, key), "State", reg::REG_DWORD, &state.to_le_bytes()) } else { Ok(()) }),
                Was::Task { path } => {
                    tasks.push(path.clone());
                    continue;
                }
                Was::Reopen { value } => ("opening apps again".into(), match value {
                    Some(n) => self.set(LOGON, "RestartApps", reg::REG_DWORD, &n.to_le_bytes()),
                    None => self.unset(LOGON, "RestartApps"),
                }),
            };
            if let Err(e) = e {
                bad.push(format!("{} ({})", what, e));
            }
        }
        if !tasks.is_empty() {
            let a = self.ask(TASKS, &json!({"tasks": tasks, "on": true}));
            if a["done"] != json!(true) {
                bad.push("the tasks at signing in".into());
            }
            bad.extend(many(&a["bad"]).iter().filter_map(|x| x.as_str().map(String::from)));
        }
        if !r.screens.is_empty() && !self.test() {
            screens_back(&r.screens);
        }
        let _ = self.unset(ONCE, "VabrikMax");
        if !bad.is_empty() {
            return Err(format!("Not everything could be put back: {}. Try again.", bad.join(", ")));
        }
        let _ = std::fs::remove_file(self.home.join(BACK));
        std::fs::remove_file(self.state.join("max.json")).map_err(|e| format!("Everything is back, but the note about it could not be removed: {}", e))
    }
    /// has Windows started since it was switched?
    pub fn started_since(&self, r: &Record) -> bool {
        if self.test() {
            return self.state.join("max-test-started").exists();
        }
        boot() > r.at
    }
    /// Windows starts again. A program with something unsaved may still say so: nothing is forced
    pub fn restart(&self) -> Result<(), String> {
        if self.test() {
            return append(&self.state.join("max-test.log"), "restart");
        }
        let o = hidden(Command::new("shutdown.exe").args(["/r", "/t", "0"])).output().map_err(|e| e.to_string())?;
        if o.status.success() { Ok(()) } else { Err(format!("Windows did not restart: {}", String::from_utf8_lossy(&o.stderr).trim())) }
    }
    /// after signing in: closes what still started and was to stay off, and writes down what that brought
    pub fn settle(&self) {
        let Some(mut r) = self.record() else { return };
        if self.test() {
            r.closed = r.close.iter().map(|e| call("", e)).collect();
        } else {
            // (only what came up with signing in: started hours later, Vabrik finds programs that the owner opened)
            let first = std::env::args().any(|a| a == "--max");
            if first || now_ms().saturating_sub(boot()) < SOON {
                for n in close(&r.close, r.extras) {
                    if !r.closed.contains(&n) { r.closed.push(n) }
                }
            }
            r.boot = boot();
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        // (measured once: how much the switch itself brought)
        r.after = r.after.or_else(|| Some(in_use()));
        // (the owner may have gone back meanwhile)
        if self.record().is_some_and(|n| n.at == r.at) {
            let _ = self.write(&r);
        }
    }
}
fn append(p: &Path, line: &str) -> Result<(), String> {
    use std::io::Write;
    std::fs::OpenOptions::new().create(true).append(true).open(p).and_then(|mut f| writeln!(f, "{}", line)).map_err(|e| e.to_string())
}
fn crc(p: &Path) -> u64 {
    p.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
/// (memory in use, graphics memory in use), in bytes
fn in_use() -> (u64, u64) {
    (crate::sched::used_ram().unwrap_or(0), card_memory_used().unwrap_or(0))
}

/// a program in Windows' own folder
fn of_windows(exe: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase();
    exe.to_lowercase().starts_with(&format!(r"{}\", root.trim_end_matches('\\')))
}
/// which of what runs (number, place) is to be closed. A program with a window open is in use: then none of its parts is, for a browser
/// has one part with the window and many without. What belongs to Windows or protects the PC stays, whatever was written down
fn to_close(runs: &[(u32, String)], want: &[String], extras: bool, shown: &std::collections::HashSet<u32>) -> Vec<(u32, String)> {
    let used: std::collections::HashSet<&String> = runs.iter().filter(|r| shown.contains(&r.0)).map(|r| &r.1).collect();
    let name = |p: &str| p.rsplit('\\').next().unwrap_or("").to_string();
    let asked = |p: &String| want.contains(p) || (extras && EXTRAS.contains(&name(p).as_str()));
    runs.iter().filter(|(_, p)| asked(p) && !used.contains(p) && !of_windows(p) && !why_stays(&name(p), p).1).cloned().collect()
}
/// Windows' own extras that come up by themselves. Closed only while none of their windows is open
const EXTRAS: [&str; 12] = ["widgets.exe", "widgetservice.exe", "phoneexperiencehost.exe", "msedge.exe", "gamebar.exe", "gamebarftserver.exe", "xboxpcappft.exe", "copilot.exe", "ms-teams.exe", "onedrive.exe", "crossdeviceservice.exe", "yourphone.exe"];
fn close(exes: &[String], extras: bool) -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading as thr;
    let want: Vec<String> = exes.iter().filter(|e| !e.is_empty()).map(|e| e.to_lowercase()).collect();
    // (by its number and its place, both read again before it is closed: a number may belong to another program by then)
    let place = |h| {
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        (unsafe { thr::QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) } != 0).then(|| String::from_utf16_lossy(&b[..n as usize]).to_lowercase())
    };
    let mut runs = vec![];
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = all != INVALID_HANDLE_VALUE && Process32FirstW(all, &mut e) != 0;
        while more {
            let h = thr::OpenProcess(thr::PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
            if !h.is_null() {
                runs.extend(place(h).map(|p| (e.th32ProcessID, p)));
                CloseHandle(h);
            }
            more = Process32NextW(all, &mut e) != 0;
        }
        CloseHandle(all);
    }
    let mut v = vec![];
    for (pid, p) in to_close(&runs, &want, extras, &with_window()) {
        unsafe {
            let h = thr::OpenProcess(thr::PROCESS_QUERY_LIMITED_INFORMATION | thr::PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                if place(h).as_ref() == Some(&p) && thr::TerminateProcess(h, 0) != 0 {
                    v.push(call("", &p));
                }
                CloseHandle(h);
            }
        }
    }
    v.sort();
    v.dedup();
    v
}
/// the programs with a window that can be seen
fn with_window() -> std::collections::HashSet<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    unsafe extern "system" fn each(h: windows_sys::Win32::Foundation::HWND, l: isize) -> i32 {
        unsafe {
            if wm::IsWindowVisible(h) != 0 && wm::GetWindowTextLengthW(h) > 0 {
                let mut p = 0;
                wm::GetWindowThreadProcessId(h, &mut p);
                (*(l as *mut std::collections::HashSet<u32>)).insert(p);
            }
        }
        1
    }
    let mut s = std::collections::HashSet::new();
    unsafe { wm::EnumWindows(Some(each), &mut s as *mut _ as isize) };
    s
}

// ---------------------------------------------------------------- screens
fn mode_of(name: &[u16], which: u32) -> Option<gdi::DEVMODEW> {
    let mut d = gdi::DEVMODEW { dmSize: std::mem::size_of::<gdi::DEVMODEW>() as u16, ..Default::default() };
    (unsafe { gdi::EnumDisplaySettingsExW(name.as_ptr(), which, &mut d, 0) } != 0).then_some(d)
}
/// every screen that is plugged in, and how it is set
pub fn screens() -> Vec<Screen> {
    let mut v = vec![];
    for i in 0..32 {
        let mut d: gdi::DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = std::mem::size_of::<gdi::DISPLAY_DEVICEW>() as u32;
        if unsafe { gdi::EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            break;
        }
        if d.StateFlags & gdi::DISPLAY_DEVICE_MIRRORING_DRIVER != 0 || d.StateFlags & gdi::DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&d.DeviceName).trim_end_matches('\0').split('\0').next().unwrap_or("").to_string();
        if let Some(m) = mode_of(&wide(&name), gdi::ENUM_CURRENT_SETTINGS) {
            let p = unsafe { m.Anonymous1.Anonymous2.dmPosition };
            v.push(Screen { name, on: true, main: d.StateFlags & gdi::DISPLAY_DEVICE_PRIMARY_DEVICE != 0, x: p.x, y: p.y, w: m.dmPelsWidth, h: m.dmPelsHeight, hz: m.dmDisplayFrequency });
        }
    }
    v
}
fn put(s: &Screen, extra: u32) -> i32 {
    let mut d = gdi::DEVMODEW { dmSize: std::mem::size_of::<gdi::DEVMODEW>() as u16, ..Default::default() };
    d.dmFields = gdi::DM_POSITION | gdi::DM_PELSWIDTH | gdi::DM_PELSHEIGHT | if s.hz > 0 { gdi::DM_DISPLAYFREQUENCY } else { 0 };
    d.Anonymous1.Anonymous2.dmPosition = windows_sys::Win32::Foundation::POINTL { x: s.x, y: s.y };
    (d.dmPelsWidth, d.dmPelsHeight, d.dmDisplayFrequency) = (s.w, s.h, s.hz);
    let how = if extra == gdi::CDS_TEST { extra } else { gdi::CDS_UPDATEREGISTRY | gdi::CDS_NORESET | extra | if s.main { gdi::CDS_SET_PRIMARY } else { 0 } };
    unsafe { gdi::ChangeDisplaySettingsExW(wide(&s.name).as_ptr(), &d, std::ptr::null_mut(), how, std::ptr::null()) }
}
fn apply() {
    unsafe { gdi::ChangeDisplaySettingsExW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), 0, std::ptr::null()) };
}
/// the main screen at 1920 x 1080 and 60 pictures a second if it can show that, the others off
fn plan(now: &[Screen], offers: &dyn Fn(&str) -> Vec<(u32, u32, u32)>) -> Vec<Screen> {
    let Some(m) = now.iter().find(|s| s.main) else { return vec![] };
    let mut v = vec![Screen { x: 0, y: 0, ..m.clone() }];
    // (a screen that is smaller already stays as it is)
    if m.w * m.h > 1920 * 1080 {
        if let Some(o) = offers(&m.name).into_iter().filter(|o| (o.0, o.1) == (1920, 1080)).min_by_key(|o| o.2.abs_diff(60)) {
            (v[0].w, v[0].h, v[0].hz) = o;
        }
    }
    v.extend(now.iter().filter(|s| !s.main).map(|s| Screen { on: false, x: 0, y: 0, w: 0, h: 0, hz: 0, ..s.clone() }));
    v
}
fn main_only(now: &[Screen]) {
    let offers = |n: &str| (0..4000).map_while(|i| mode_of(&wide(n), i)).map(|m| (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency)).collect();
    let p = plan(now, &offers);
    // (asked first: a setting that the screen does not take is not left half done)
    if p.first().is_some_and(|s| put(s, gdi::CDS_TEST) == 0) {
        p.iter().for_each(|s| drop(put(s, 0)));
        apply();
    }
}
fn screens_back(l: &[Screen]) {
    l.iter().filter(|s| s.main).chain(l.iter().filter(|s| !s.main)).for_each(|s| drop(put(s, 0)));
    apply();
}

// ---------------------------------------------------------------- for the window, the phone and the command line
impl crate::core::Shared {
    /// for the page: what would go off, what stays, what is open; or how it stands while it is on
    pub fn max_view(&self) -> Value {
        let p = Place::new(&self.cfg);
        if let Some(r) = p.record() {
            return json!({"on": true, "started": p.started_since(&r), "at": r.at, "off": r.was.len().saturating_sub(1) + r.close.len(), "closed": r.closed,
                "before": [r.before.0, r.before.1], "after": r.after.map(|a| json!([a.0, a.1]))});
        }
        let (l, open, real) = p.look();
        let busy = { let c = self.lock(); c.lives.values().filter(|l| l.streaming).count() };
        json!({"on": false, "starts": l, "open": open, "real": real, "busy": busy, "screens": screens().len(), "stops": self.mode_stops(), "keeps": read_json(&p.state.join("max-keep.json")).unwrap_or(json!({}))})
    }
    /// is it on? (asked at each start and after each switch: the flame)
    pub fn max_on(&self) -> bool {
        Place::new(&self.cfg).record().is_some()
    }
    /// everything is switched and ready; the restart comes by itself when the owner lets it (max_restart)
    pub fn max_enter(&self, off: &[String], keep: &[String], extras: bool, one_screen: bool) -> Result<Value, String> {
        let p = Place::new(&self.cfg);
        // a test session in its harness is never ended from here (mode.rs)
        let mode = self.mode_has() && !self.cfg.mode_on();
        if self.mode_has() {
            self.mode_quiet()?;
        }
        // what they left on is remembered for the next time
        let _ = write_json(&p.state.join("max-keep.json"), &json!({"keep": keep, "extras": extras, "oneScreen": one_screen}));
        p.enter(off, extras, one_screen, mode)?;
        if mode {
            let _ = self.mode_flag(true);
        }
        self.emit(json!({"t": "max", "on": true}));
        self.look_changed();
        Ok(json!({}))
    }
    pub fn max_restart(&self) -> Result<Value, String> {
        self.stop_model();
        Place::new(&self.cfg).restart().map(|_| json!({}))
    }
    pub fn max_leave(&self, open_again: bool) -> Result<Value, String> {
        let p = Place::new(&self.cfg);
        let mode = p.record().is_some_and(|r| r.mode);
        p.leave()?;
        if mode && self.mode_has() && self.cfg.mode_on() {
            let _ = self.mode_flag(false);
        }
        if open_again {
            let _ = p.next("--back-start");
        }
        self.emit(json!({"t": "max", "on": false}));
        self.look_changed();
        Ok(json!({}))
    }
}
/// `--normal`: everything back without a window of Vabrik's; also what taking Vabrik off does first. `dir`: Vabrik's folder
pub fn normal(dir: &Path) -> Result<bool, String> {
    let p = Place { base: String::new(), state: dir.join(crate::os::rel(r"app\state")), exe: std::env::current_exe().unwrap_or_default(), home: dir.into() };
    let was = p.record();
    p.leave()?;
    // (model mode was switched on for it, and goes off with it, as in max_leave)
    let cfg = Config::from_env();
    if was.as_ref().is_some_and(|r| r.mode) && crate::util::same_path(&cfg.llm_root, dir) && cfg.mode_script().is_some() && cfg.mode_on() {
        let _ = crate::mode::run(&cfg, &["off"], 240_000);
    }
    Ok(was.is_some())
}
/// is there such a mode on this system?
pub const HERE: bool = cfg!(windows);
/// started by Windows at signing in: Windows waits for such a program before it goes on, so this one only starts Vabrik and ends
pub fn start_again(how: &str) {
    if let Ok(e) = std::env::current_exe() {
        let _ = Command::new(e).arg(how).spawn();
    }
}
/// Vabrik is up. After the restart into max mode there is still something to close and to measure
pub fn settle_later(cfg: &Config, done: impl FnOnce() + Send + 'static) {
    let p = Place::new(cfg);
    if !p.record().is_some_and(|r| if p.test() { r.after.is_none() } else { r.due(boot(), now_ms()) } && p.started_since(&r)) {
        return;
    }
    std::thread::spawn(move || {
        // (what starts for everybody comes up during the first minute)
        std::thread::sleep(std::time::Duration::from_secs(if p.test() { 0 } else { 60 }));
        p.settle();
        done();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(name: &str) -> Place {
        let state = std::env::temp_dir().join(format!("od-max-{}-{}", name, rand_hex(4)));
        std::fs::create_dir_all(state.join("startup")).unwrap();
        std::fs::create_dir_all(state.join("startup-all")).unwrap();
        Place { base: format!(r"Software\VabrikTest\{}\", rand_hex(6)), exe: r"C:\Vabrik\desk\vabrik.exe".into(), home: state.clone(), state }
    }
    #[test]
    fn what_starts_for_everybody_is_closed_after_each_start() {
        let m = 60_000;
        let new = Record { at: 1, ..Default::default() };
        let done = Record { after: Some((1, 1)), boot: 100 * m, ..Default::default() };
        assert!(new.due(100 * m, 900 * m) && !done.due(100 * m + 900, 105 * m), "once after one start");
        assert!(done.due(500 * m, 502 * m) && !done.due(500 * m, 530 * m), "again after the next, but not hours later");
        // (one that was written before this was known)
        let old = json!({"at": 1, "was": [], "close": [], "extras": false, "screens": [], "mode": false, "before": [0, 0], "after": [1, 1], "closed": []});
        assert_eq!(serde_json::from_value::<Record>(old).unwrap().boot, 0);
    }
    fn sz(s: &str) -> Vec<u8> {
        wide(s).iter().flat_map(|c| c.to_le_bytes()).collect()
    }
    fn clear(p: &Place) {
        unsafe { reg::RegDeleteTreeW(reg::HKEY_CURRENT_USER, wide(p.base.trim_end_matches('\\')).as_ptr()) };
        let _ = std::fs::remove_dir_all(&p.state);
    }
    /// all of the test's branch, to compare
    fn whole(p: &Place) -> Vec<(String, Vec<(String, u32, Vec<u8>)>)> {
        fn walk(at: &str, v: &mut Vec<(String, Vec<(String, u32, Vec<u8>)>)>) {
            let mut l = values(reg::HKEY_CURRENT_USER, at);
            l.sort();
            // (a key that came up empty is no difference: Windows keeps the marks in one that may not exist)
            if !l.is_empty() {
                v.push((at.into(), l));
            }
            let mut k = keys(reg::HKEY_CURRENT_USER, at);
            k.sort();
            k.iter().for_each(|k| walk(&format!(r"{}\{}", at, k), v));
        }
        let mut v = vec![];
        walk(p.base.trim_end_matches('\\'), &mut v);
        v
    }
    fn pc(p: &Place) {
        for (n, l) in [("Discord", r#""C:\Apps\Discord\Update.exe" --processStart Discord.exe"#), ("SecurityHealth", r"%windir%\system32\SecurityHealthSystray.exe"), ("Old", r"C:\old.exe"), ("Steam", r"C:\Steam\steam.exe -silent"), ("Vabrik", r#""D:\x\vabrik.exe""#)] {
            p.set(RUN, n, reg::REG_SZ, &sz(l)).unwrap();
        }
        p.set(&format!(r"{}\Run", MARKS), "Old", reg::REG_BINARY, &[3, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1]).unwrap();
        p.set(&format!(r"{}\Run", MARKS), "Steam", reg::REG_BINARY, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        p.set(&format!(r"{}\Maker.MusicApp_abc123\Startup", STORE), "State", reg::REG_DWORD, &2u32.to_le_bytes()).unwrap();
        p.set(&format!(r"{}\Maker.Quiet_abc123\Startup", STORE), "State", reg::REG_DWORD, &1u32.to_le_bytes()).unwrap();
        p.set(LOGON, "RestartApps", reg::REG_DWORD, &1u32.to_le_bytes()).unwrap();
        p.set(&format!(r"Machine\{}", RUN), "RtkAudUService", reg::REG_SZ, &sz(r#""C:\Windows\System32\RtkAudUService64.exe" -background"#)).unwrap();
        p.set(&format!(r"Machine\{}", RUN32), "Launcher", reg::REG_SZ, &sz(r"C:\Program Files (x86)\Launcher\launch.exe /tray")).unwrap();
        std::fs::write(p.state.join(crate::os::rel(r"startup\ShareX.lnk")), "x").unwrap();
        std::fs::write(p.state.join(crate::os::rel(r"startup\desktop.ini")), "x").unwrap();
        write_json(&p.state.join("max-test.json"), &json!({"real": true, "tasks": {"at": r"\PowerToys\Autorun", "exe": r"C:\PT\PowerToys.exe"}, "open": ["Firefox"], "links": []})).unwrap();
    }

    #[test]
    fn what_starts_with_windows_is_found_and_what_protects_the_pc_is_never_offered() {
        let p = place("look");
        pc(&p);
        let (l, open, real) = p.look();
        let id: Vec<&str> = l.iter().map(|s| s.id.as_str()).collect();
        // (what is off already, and Vabrik itself, are not in it)
        assert_eq!(id, [r"task:\PowerToys\Autorun", "run:Discord", r"all:Run32\Launcher", r"store:Maker.MusicApp_abc123\Startup", r"all:Run\RtkAudUService", "run:SecurityHealth", "folder:ShareX.lnk", "run:Steam"], "{:?}", l);
        let of = |i: &str| l.iter().find(|s| s.id == i).unwrap();
        assert!(of("run:SecurityHealth").locked && !of("run:Steam").locked && of("run:Steam").stays.is_empty());
        assert_eq!((of(r"all:Run\RtkAudUService").stays.as_str(), of(r"all:Run32\Launcher").exe.as_str()), ("Sound", r"C:\Program Files (x86)\Launcher\launch.exe"));
        assert_eq!((open, real), (vec!["Firefox".to_string()], true));
        clear(&p);
    }
    #[test]
    fn going_in_and_coming_back_leaves_everything_as_it_was() {
        let p = place("back");
        pc(&p);
        let before = whole(&p);
        let every: Vec<String> = p.look().0.iter().map(|s| s.id.clone()).collect();
        let r = p.enter(&every, true, false, false).unwrap();
        // the protection was asked for as well, and stays on
        assert!(!r.was.iter().any(|w| matches!(w, Was::Mark { name, .. } if name == "SecurityHealth")));
        let (l, ..) = p.look();
        assert_eq!(l.iter().filter(|s| s.kind != Kind::All && s.kind != Kind::Task).map(|s| s.id.as_str()).collect::<Vec<_>>(), ["run:SecurityHealth"]);
        assert_eq!(r.close, [r"C:\Program Files (x86)\Launcher\launch.exe", r"C:\Windows\System32\RtkAudUService64.exe"]);
        assert_eq!(text(&p.one(ONCE, "VabrikMax").unwrap()), r#""C:\Vabrik\desk\vabrik.exe" --max-start"#);
        assert!(p.home.join(BACK).is_file() && p.enter(&every, true, false, false).is_err());
        // an entry that came meanwhile stays as it is
        p.set(RUN, "New", reg::REG_SZ, &sz(r"C:\new.exe")).unwrap();
        p.leave().unwrap();
        p.unset(RUN, "New").unwrap();
        assert_eq!(whole(&p), before);
        assert!(p.record().is_none() && !p.home.join(BACK).exists());
        let log = std::fs::read_to_string(p.state.join("max-test.log")).unwrap();
        assert_eq!(log.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["on"].clone()).collect::<Vec<_>>(), [json!(false), json!(true)]);
        // a second time there is nothing to put back, and nothing happens
        p.leave().unwrap();
        assert_eq!(whole(&p), before);
        clear(&p);
    }
    #[test]
    fn nothing_is_switched_when_the_settings_would_not_reach_windows() {
        let p = place("copy");
        pc(&p);
        let before = whole(&p);
        write_json(&p.state.join("max-test.json"), &json!({"real": false})).unwrap();
        assert!(p.enter(&["run:Steam".into()], true, false, false).unwrap_err().contains("Start menu"));
        assert_eq!(whole(&p), before);
        assert!(p.record().is_none());
        clear(&p);
    }
    #[test]
    fn what_is_in_use_or_belongs_to_windows_is_never_closed() {
        let root = std::env::var("SystemRoot").unwrap().to_lowercase();
        let edge = r"c:\program files (x86)\microsoft\edge\application\msedge.exe".to_string();
        let (steam, cmd, guard) = (r"c:\games\steam.exe".to_string(), format!(r"{}\system32\cmd.exe", root), r"c:\program files\avast\avastui.exe".to_string());
        let runs = [(1, edge.clone()), (2, edge.clone()), (3, steam.clone()), (4, cmd.clone()), (5, guard.clone()), (6, r"c:\games\other.exe".into())];
        let want = [steam.clone(), cmd.clone(), guard.clone()];
        let ids = |extras: bool, shown: &[u32]| to_close(&runs, &want, extras, &shown.iter().copied().collect()).iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(ids(true, &[]), [1, 2, 3]);
        assert_eq!(ids(false, &[]), [3]);
        // one window of the browser is open: none of its parts goes
        assert_eq!(ids(true, &[1]), [3]);
        assert!(ids(true, &[1, 3]).is_empty());
        assert!(of_windows(&cmd) && of_windows(r"C:\WINDOWS\explorer.exe") && !of_windows(r"C:\WindowsApps\x.exe"));
    }
    #[test]
    fn the_program_in_a_line_and_its_name() {
        for (l, e) in [(r#""C:\A b\c.exe" /x"#, r"C:\A b\c.exe"), (r"C:\A b\c.exe /x", r"C:\A b\c.exe"), ("rundll32 x,y", "rundll32"), ("", "")] {
            assert_eq!(program(l), e);
        }
        assert!(!program(r"%windir%\x.exe").contains('%') && program(r"C:\100%\x.exe") == r"C:\100%\x.exe");
        assert_eq!(call("MicrosoftEdgeAutoLaunch_927B5FECCF30F107F8508F4F212BE8A1", r"C:\E\msedge.exe"), "Microsoft Edge");
        assert_eq!((call("electron.app.CurseForge", ""), call("ShareX.lnk", ""), call("", r"c:\x\launch.exe")), ("CurseForge".into(), "ShareX".into(), "Launch".into()));
    }
    #[test]
    fn one_screen_is_the_main_one_and_a_small_one_keeps_its_size() {
        let s = |n: &str, main, w, h, hz| Screen { name: n.into(), on: true, main, x: if main { 0 } else { -1920 }, y: 0, w, h, hz };
        let offers = |_: &str| vec![(3840, 2160, 60), (1920, 1080, 144), (1920, 1080, 59), (1280, 720, 60)];
        let p = plan(&[s("1", false, 1920, 1080, 60), s("2", true, 3840, 2160, 120)], &offers);
        assert_eq!(p.iter().map(|s| (s.name.as_str(), s.on, s.w, s.h, s.hz)).collect::<Vec<_>>(), [("2", true, 1920, 1080, 59), ("1", false, 0, 0, 0)]);
        assert_eq!(plan(&[s("1", true, 1366, 768, 60)], &offers)[0].w, 1366);
        assert!(plan(&[], &offers).is_empty());
    }
}
