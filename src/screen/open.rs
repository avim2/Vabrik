// Opening a program by the name the Start menu has for it, or a file with the program Windows opens it with. What runs by being opened
// (a program file, a script, a shortcut) is not opened as a file: programs go by their name.
use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// (its name, what Windows opens it by)
pub type Program = (String, String);

/// everything the Start menu has
pub fn programs() -> Vec<Program> {
    unsafe {
        let read = || -> windows::core::Result<Vec<Program>> {
            let apps: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let l: IEnumShellItems = apps.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
            let name = |i: &IShellItem, how| -> windows::core::Result<String> {
                let p = i.GetDisplayName(how)?;
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                Ok(s)
            };
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if l.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                if let Some(i) = &one[0] {
                    out.push((name(i, SIGDN_NORMALDISPLAY)?, name(i, SIGDN_PARENTRELATIVEPARSING)?));
                }
            }
            Ok(out)
        };
        read().unwrap_or_default()
    }
}
/// the one a name means: exactly, then the shortest that has all of its words
pub fn which<'a>(l: &'a [Program], name: &str) -> Option<&'a Program> {
    let low = name.trim().to_lowercase();
    let low = low.strip_prefix("microsoft ").unwrap_or(&low).trim_end_matches(".exe");
    let bare = |s: &str| s.to_lowercase().trim_start_matches("microsoft ").to_string();
    let words: Vec<&str> = low.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    l.iter().find(|p| bare(&p.0) == low).or_else(|| {
        l.iter().filter(|p| !bare(&p.0).contains("uninstall")).filter(|p| {
            let n = bare(&p.0);
            let has: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).collect();
            words.iter().all(|w| has.contains(w))
        }).min_by_key(|p| p.0.len())
    })
}
/// a program that takes commands, or keeps passwords, by what stands behind its name
pub fn shut(p: &Program) -> Option<&'static str> {
    let id = p.1.to_lowercase();
    let exe = id.rsplit('\\').next().unwrap_or("").to_string();
    let exe = if exe.ends_with(".exe") { exe } else { String::new() };
    let of = |exe: &str, class: &str| super::shut::closed(&super::shut::Win { exe: exe.into(), class: class.into(), title: p.0.clone(), ..Default::default() }, false);
    of(&exe, "").or_else(|| if ["windowsterminal", "powershell", "\\cmd.exe", "wsl", "ubuntu", "debian", "mmc.exe", ".msc", "regedit"].iter().any(|x| id.contains(x)) { of("cmd.exe", "") } else { None })
        .or_else(|| if ["1password", "bitwarden", "keepass", "lastpass", "dashlane", "protonpass", "nordpass", "enpass"].iter().any(|x| id.contains(x) || p.0.to_lowercase().contains(x)) { of("keepass.exe", "") } else { None })
}
fn go(what: &str) -> Result<(), String> {
    unsafe {
        let w = HSTRING::from(what);
        let r = ShellExecuteW(None, windows::core::w!("open"), &w, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        // (a number above 32 is a yes)
        if r.0 as isize > 32 { Ok(()) } else { Err(format!("Windows did not open it (error {}).", r.0 as isize)) }
    }
}
pub fn program(p: &Program) -> Result<(), String> {
    match shut(p) {
        Some(why) => Err(why.into()),
        None => go(&format!("shell:AppsFolder\\{}", p.1)),
    }
}
/// what Windows would run instead of showing it
const RUNS: [&str; 44] = [
    "exe", "com", "bat", "cmd", "ps1", "psm1", "ps1xml", "vbs", "vbe", "js", "jse", "wsf", "wsh", "wsc", "msi", "msp", "mst", "msix", "msixbundle", "appx", "appxbundle", "appinstaller", "scr", "hta", "reg", "lnk", "url", "cpl", "jar", "py", "pyw",
    "pyz", "rb", "pl", "sh", "inf", "msc", "application", "appref-ms", "gadget", "chm", "settingcontent-ms", "library-ms", "website",
];
pub fn runs(p: &Path) -> bool {
    // ("a.exe." and "a.exe " are a.exe to Windows, and "a.exe:x" is a part of it)
    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let n = n.trim_end_matches(['.', ' ']);
    n.contains(':') || n.rsplit_once('.').is_some_and(|x| RUNS.contains(&x.1.trim()))
}
/// a file or a folder that is there
pub fn file(p: &Path) -> Result<(), String> {
    if !p.is_absolute() {
        return Err("Say the whole path of the file.".into());
    }
    if !p.is_dir() && runs(p) {
        return Err("Opening this would run it. Programs are opened by their name, and scripts go through your tool for commands.".into());
    }
    if !p.exists() {
        return Err(format!("There is no {}.", p.display()));
    }
    go(&p.to_string_lossy())
}
/// a page on the web, in the person's own browser
pub fn page(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.chars().any(|c| c.is_control() || c == '"' || c == ' ') {
        return Err("This is no web address.".into());
    }
    go(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_goes_by_its_name() {
        let l: Vec<Program> = [("Word", "Microsoft.Office.WINWORD.EXE.15"), ("WordPad", "x"), ("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"), ("Firefox Private Browsing", "b"), ("Firefox", "c"), ("Uninstall Paint Shop", "d"), ("Command Prompt", "{1AC1}\\cmd.exe"), ("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), ("Bitwarden", "com.bitwarden.desktop"), ("Registry Editor", "{F38B}\\regedit.exe")]
            .iter().map(|x| (x.0.to_string(), x.1.to_string())).collect();
        let n = |s: &str| which(&l, s).map(|p| p.0.as_str());
        assert_eq!(n("word"), Some("Word"));
        assert_eq!(n("Microsoft Word"), Some("Word"));
        assert_eq!(n("firefox"), Some("Firefox"));
        assert_eq!(n("private firefox"), Some("Firefox Private Browsing"));
        assert_eq!(n("excel"), None);
        assert_eq!(n("shop"), None);
        for (s, closed) in [("word", false), ("paint", false), ("command prompt", true), ("terminal", true), ("bitwarden", true), ("registry editor", true)] {
            assert_eq!(shut(which(&l, s).unwrap()).is_some(), closed, "{}", s);
        }
    }
    #[test]
    fn what_runs_is_not_opened_as_a_file() {
        for (p, r) in [("C:\\a\\b.docx", false), ("C:\\a\\b.EXE", true), ("C:\\a\\b.exe. ", true), ("C:\\a\\b.txt:x.exe", true), ("C:\\a\\b.pdf.lnk", true), ("C:\\a\\b", false), ("C:\\a\\setup.msi", true), ("C:\\a\\b.html", false)] {
            assert_eq!(runs(Path::new(p)), r, "{}", p);
        }
        assert!(file(Path::new("b.docx")).is_err());
        assert!(page("file:///c:/a.exe").is_err() && page("ms-settings:x").is_err() && page("https://a.b/\" c").is_err());
    }
}
