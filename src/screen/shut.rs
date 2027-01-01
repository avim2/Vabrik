// What the screen assistant may never work in, whatever the mode, and which steps are asked about even in Auto. Nothing here touches the screen.

/// a window, as far as it matters here
#[derive(Clone, Debug, Default)]
pub struct Win {
    /// "winword.exe", in small letters
    pub exe: String,
    /// where its program file is
    pub path: String,
    pub title: String,
    /// its class
    pub class: String,
    /// it is one of Vabrik's own
    pub own: bool,
    /// its program runs as an administrator
    pub high: bool,
}
const VAULTS: [&str; 16] = [
    "1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "protonpass", "nordpass", "roboform", "enpass", "keeper", "keeperpasswordmanager", "authy desktop", "winauth", "credentialuibroker", "stickypassword",
];
const COMMANDS: [&str; 30] = [
    "cmd", "powershell", "pwsh", "powershell_ise", "windowsterminal", "wt", "openconsole", "conhost", "wsl", "wslhost", "ubuntu", "debian", "bash", "mintty", "git-bash", "putty", "kitty", "wezterm-gui", "alacritty", "tabby", "hyper", "warp", "regedit", "mmc",
    "taskmgr", "msconfig", "gpedit", "secpol", "diskpart", "processhacker",
];
const WINDOWS_OWN: [&str; 7] = ["consent", "logonui", "lockapp", "winlogon", "securityhealthhost", "securityhealthui", "windowssandbox"];
/// shells that open inside of other windows
const CLASSES: [&str; 4] = ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "Credential Dialog Xaml Host", "mintty"];

/// why this window is closed to the assistant; None: it may work there
pub fn closed(w: &Win, admin: bool) -> Option<&'static str> {
    let exe = w.exe.to_lowercase();
    let exe = exe.strip_suffix(".exe").unwrap_or(&exe);
    let has = |l: &[&str]| l.contains(&exe);
    if w.own || exe == "vabrik" {
        return Some("This is Vabrik's own window. It is the person's.");
    }
    if has(&WINDOWS_OWN) || w.class == "Credential Dialog Xaml Host" {
        return Some("This is a sign-in or permission window of Windows. Only the person answers it.");
    }
    if has(&VAULTS) {
        return Some("This program keeps passwords. It is closed to models.");
    }
    if has(&COMMANDS) || CLASSES.contains(&w.class.as_str()) {
        return Some("Commands are not typed into windows. Use your tool for commands: the rules of this chat hold there.");
    }
    if run_box(w, exe) {
        return Some("The Run box starts commands. Use open with the name of the program.");
    }
    if w.high && !admin {
        return Some("This program runs as an administrator. The person has not switched that on.");
    }
    None
}
/// Windows' own Run box is a dialog of Explorer without a picture of a folder in it: its class is that of every dialog
fn run_box(w: &Win, exe: &str) -> bool {
    exe == "explorer" && w.class == "#32770" && !w.title.is_empty() && !w.title.contains(['\\', ':']) && RUN.contains(&w.title.to_lowercase().as_str())
}
const RUN: [&str; 7] = ["run", "ausführen", "exécuter", "ejecutar", "esegui", "uitvoeren", "executar"];

/// which step sends, buys or deletes something, going by what the thing it presses is called: these are asked about even in Auto
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Last {
    Sends,
    Buys,
    Deletes,
    /// "Accept", "Agree", "Confirm", and nothing around it says to what
    Agrees,
    /// a button without a name
    Unknown,
}
impl Last {
    pub fn said(&self) -> &'static str {
        match self {
            Last::Sends => "This sends or publishes something.",
            Last::Buys => "This may spend money.",
            Last::Deletes => "This deletes or ends something.",
            Last::Agrees => "This agrees to or confirms something.",
            Last::Unknown => "This button has no name, so Vabrik cannot tell what it does.",
        }
    }
}
const SENDS: [&str; 21] = [
    "send", "send now", "submit", "publish", "post", "reply", "reply all", "share", "tweet", "upload", "forward", "invite", "schedule send", "send message", "send invitation", "apply now", "sign", "senden", "absenden",
    "veröffentlichen", "teilen",
];
const BUYS: [&str; 24] = [
    "buy", "buy now", "pay", "pay now", "order", "order now", "place order", "place your order", "checkout", "check out", "proceed to checkout", "purchase", "subscribe", "start trial", "start free trial", "donate", "transfer", "book now", "add funds", "upgrade", "kaufen",
    "jetzt kaufen", "bezahlen", "zahlungspflichtig bestellen",
];
const DELETES: [&str; 20] = [
    "delete", "delete permanently", "remove", "erase", "empty recycle bin", "empty trash", "format", "uninstall", "reset", "discard", "don't save", "clear all", "move to trash", "move to recycle bin", "wipe", "delete all", "deinstallieren", "löschen", "entfernen",
    "papierkorb leeren",
];
/// what does it by two words: a word for doing it at the beginning, and what is done behind it ("Complete your purchase", "Cancel subscription")
const PAIRS: [(&[&str], &[&str], Last); 3] = [
    (&["complete", "confirm", "make", "submit", "authorize", "authorise", "approve", "finish", "finalize", "finalise", "place", "send"], &["purchase", "order", "payment", "checkout", "booking", "reservation", "transfer", "donation", "money"], Last::Buys),
    (&["close", "deactivate", "terminate", "cancel"], &["account"], Last::Deletes),
    (&["cancel", "end", "stop"], &["subscription", "membership", "order", "plan", "booking", "reservation"], Last::Deletes),
];
/// ... and what is always called the same, in English and German
const PHRASES: [(&str, Last); 41] = [
    ("start subscription", Last::Buys), ("renew subscription", Last::Buys), ("renew now", Last::Buys), ("upgrade now", Last::Buys), ("transfer now", Last::Buys), ("transfer money", Last::Buys), ("transfer funds", Last::Buys),
    ("jetzt bezahlen", Last::Buys), ("jetzt bestellen", Last::Buys), ("jetzt buchen", Last::Buys), ("bestellung abschicken", Last::Buys), ("bestellung aufgeben", Last::Buys), ("bestellung abschließen", Last::Buys), ("kauf abschließen", Last::Buys),
    ("kauf bestätigen", Last::Buys), ("zahlung bestätigen", Last::Buys), ("zahlung abschließen", Last::Buys), ("überweisen", Last::Buys), ("jetzt überweisen", Last::Buys), ("geld senden", Last::Buys),
    ("konto löschen", Last::Deletes), ("konto schließen", Last::Deletes), ("account löschen", Last::Deletes), ("alles löschen", Last::Deletes), ("alle löschen", Last::Deletes), ("datei löschen", Last::Deletes), ("ordner löschen", Last::Deletes),
    ("abo kündigen", Last::Deletes), ("abonnement kündigen", Last::Deletes), ("mitgliedschaft kündigen", Last::Deletes), ("vertrag kündigen", Last::Deletes), ("jetzt kündigen", Last::Deletes), ("bestellung stornieren", Last::Deletes),
    ("nachricht senden", Last::Sends), ("jetzt senden", Last::Sends), ("jetzt absenden", Last::Sends), ("antwort senden", Last::Sends), ("anfrage senden", Last::Sends), ("abschicken", Last::Sends), ("jetzt abschicken", Last::Sends), ("jetzt veröffentlichen", Last::Sends),
];
/// a name of several words that says it without beginning with it. Ordinary labels that hold such a word ("Show deleted", "Payment settings", "Don't delete") are none
fn phrase(n: &str) -> Option<Last> {
    let w: Vec<&str> = n.split_whitespace().filter(|w| !["your", "my", "the", "this", "a", "an", "all"].contains(w)).collect();
    if w.is_empty() || w.len() > 6 || ["don't", "do", "not", "never", "undo", "show", "hide", "view", "how", "nicht"].contains(&w[0]) {
        return None;
    }
    let ends = |l: &[&str]| w.len() > 2 && l.contains(&w[w.len() - 1]) && ["and", "+"].contains(&w[w.len() - 2]);
    let whole = w.join(" ");
    if ends(&["pay", "buy", "order", "purchase", "subscribe"]) || w.iter().any(|x| ["kostenpflichtig", "zahlungspflichtig"].contains(x)) || whole == "confirm pay" {
        return Some(Last::Buys);
    }
    if w[0] == "permanently" || ["endgültig", "dauerhaft", "unwiderruflich"].contains(&w[0]) {
        return Some(Last::Deletes);
    }
    let two = || PAIRS.iter().find(|p| w.len() < 5 && p.0.contains(&w[0]) && w.get(1).is_some_and(|x| p.1.contains(x))).map(|p| p.2);
    PHRASES.iter().find(|p| p.0 == whole).map(|p| p.1).or_else(two).or_else(|| ends(&["send", "submit", "publish", "post"]).then_some(Last::Sends))
}
/// a name as it is compared: small letters, without the mark for a key, and a blank between two words. "Yes, delete it" says what "Delete it" says:
/// (did a yes stand in front of it, the rest)
fn plainly(name: &str) -> (bool, String) {
    let n = name.to_lowercase().replace('&', " ").replace('\u{2019}', "'").split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = ["yes", "ja"].iter().find_map(|y| n.strip_prefix(y)).filter(|r| r.starts_with([',', '.', ':', ' ', '-', '\u{2013}', '\u{2014}'])).map(|r| r.trim_start_matches(|c: char| !c.is_alphanumeric()));
    match rest.filter(|r| !r.is_empty() && *r != "to all") {
        Some(r) => (true, r.to_string()),
        None => (false, n),
    }
}
/// "Accept", "Agree" and "Confirm" say as little as "OK", but on their own they are asked about, unless it is only about cookies
pub fn agrees(name: &str) -> bool {
    ["accept", "agree", "confirm"].contains(&plainly(name).1.trim_end_matches(['.', '!']))
}
pub fn last(name: &str) -> Option<Last> {
    // ("Send (Ctrl+Enter)", "Pay $12.99", "&Delete", "Delete...")
    let mut n = plainly(&name.replace('&', "")).1;
    if let Some(i) = n.find(['(', '\t']) {
        n.truncate(i);
    }
    let n = n.trim_end_matches(['.', '\u{2026}', '!']).trim().to_string();
    let bare: String = n.trim_end_matches(|c: char| !c.is_alphabetic()).to_string();
    let first = n.split_whitespace().next().unwrap_or("");
    let is = |l: &[&str]| l.contains(&n.as_str()) || l.contains(&bare.as_str());
    let begins = |l: &[&str]| l.contains(&first) && n.split_whitespace().count() <= 6;
    if is(&BUYS) || begins(&["buy", "pay", "purchase", "order", "subscribe", "donate", "checkout", "bezahlen", "kaufen"]) || n.contains("place order") || n.contains("place your order") {
        return Some(Last::Buys);
    }
    if is(&SENDS) || begins(&["send", "submit", "publish", "post", "share", "upload", "forward", "senden"]) && !["send to back", "send backward", "post-it"].contains(&n.as_str()) {
        return Some(Last::Sends);
    }
    if is(&DELETES) || begins(&["delete", "erase", "remove", "uninstall", "wipe", "discard", "empty", "löschen"]) {
        return Some(Last::Deletes);
    }
    // ("Confirm & pay": the sign stands for a word there)
    phrase(&n).or_else(|| phrase(&bare)).or_else(|| phrase(&plainly(&name.replace(" & ", " and ")).1))
}
/// "Yes" and "OK" say nothing by themselves: what the window asks does
pub fn answer<'a>(name: &str, words: impl Iterator<Item = &'a str>) -> Option<Last> {
    let (yes, n) = plainly(&name.replace('&', ""));
    let agrees = agrees(name);
    if !yes && !agrees && !["yes", "ok", "okay", "continue", "proceed", "yes to all", "next", "finish", "ja", "weiter", "oui", "s\u{ed}"].contains(&n.trim()) {
        return None;
    }
    let mut r = agrees.then_some(Last::Agrees);
    for w in words {
        let w = w.to_lowercase();
        let has = |l: &[&str]| l.iter().any(|x| w.contains(x));
        if agrees && has(&["cookie"]) {
            return None;
        }
        if has(&["payment", "purchase", "will be charged", "place the order", "bezahlen"]) {
            return Some(Last::Buys);
        }
        if has(&["delete", "permanently", "erase", "recycle bin", "overwrite", "replace it", "already exists", "cannot be undone", "can't be undone", "uninstall", "l\u{f6}schen"]) {
            r = Some(Last::Deletes);
        } else if matches!(r, None | Some(Last::Agrees)) && has(&["send", "publish", "submit", "senden"]) {
            r = Some(Last::Sends);
        }
    }
    r
}
/// a question that a page asks in a small window of its own, before "OK" is pressed there: it is short, so any such word in it counts
pub fn question(text: &str) -> Option<Last> {
    answer("ok", std::iter::once(text)).or_else(|| last(text)).or_else(|| {
        let w = text.to_lowercase();
        let has = |l: &[&str]| w.split(|c: char| !c.is_alphabetic()).any(|x| l.contains(&x));
        if has(&["buy", "pay", "purchase", "order", "subscribe", "charge", "charged", "transfer"]) {
            Some(Last::Buys)
        } else if has(&["remove", "delete", "discard", "erase", "wipe", "reset", "lost", "lose"]) {
            Some(Last::Deletes)
        } else {
            has(&["send", "post", "publish", "share", "submit", "invite"]).then_some(Last::Sends)
        }
    })
}
/// keys that do the same without a button
pub fn last_keys(key: &str, ctrl: bool, shift: bool) -> Option<Last> {
    match (key, ctrl, shift) {
        // (in most programs that send something, this is the way without the mouse)
        ("enter", true, _) => Some(Last::Sends),
        ("delete", false, _) => Some(Last::Deletes),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(exe: &str, title: &str, class: &str) -> Win {
        Win { exe: exe.into(), title: title.into(), class: class.into(), ..Default::default() }
    }
    #[test]
    fn some_windows_are_closed_in_every_mode() {
        for (win, open) in [
            (w("WINWORD.EXE", "Letter.docx - Word", "OpusApp"), true),
            (w("explorer.exe", "Downloads", "CabinetWClass"), true),
            (w("explorer.exe", "Run", "#32770"), false),
            (w("explorer.exe", "Ausführen", "#32770"), false),
            (w("explorer.exe", "Confirm File Replace", "#32770"), true),
            (w("notepad.exe", "Run", "Notepad"), true),
            (w("cmd.exe", "x", "ConsoleWindowClass"), false),
            (w("myprogram.exe", "x", "ConsoleWindowClass"), false),
            (w("WindowsTerminal.exe", "x", "CASCADIA_HOSTING_WINDOW_CLASS"), false),
            (w("consent.exe", "", ""), false),
            (w("KeePassXC.exe", "", ""), false),
            (w("mmc.exe", "Task Scheduler", "MMCMainFrame"), false),
            (w("Vabrik.exe", "", ""), false),
            (Win { own: true, ..w("try.exe", "", "") }, false),
            (Win { high: true, ..w("setup.exe", "", "") }, false),
        ] {
            assert_eq!(closed(&win, false).is_none(), open, "{:?}", win);
        }
        assert!(closed(&Win { high: true, ..w("setup.exe", "", "") }, true).is_none());
        // (as an administrator the rest stays closed)
        assert!(closed(&Win { high: true, ..w("cmd.exe", "", "") }, true).is_some());
    }
    #[test]
    fn what_sends_buys_or_deletes_is_known_by_its_name() {
        for (n, want) in [
            ("Send", Some(Last::Sends)),
            ("&Send", Some(Last::Sends)),
            ("Send (Ctrl+Enter)", Some(Last::Sends)),
            ("Send Now\u{2026}", Some(Last::Sends)),
            ("Send to 3 people", Some(Last::Sends)),
            ("Send to back", None),
            ("Pay $12.99", Some(Last::Buys)),
            ("Place your order", Some(Last::Buys)),
            ("Order by name", Some(Last::Buys)),
            ("Buy now", Some(Last::Buys)),
            ("Delete", Some(Last::Deletes)),
            ("Delete this folder", Some(Last::Deletes)),
            ("Don\u{2019}t Save", Some(Last::Deletes)),
            ("Empty Recycle Bin", Some(Last::Deletes)),
            ("Save", None),
            ("Save As", None),
            ("Undo Delete", None),
            ("Sender", None),
            ("Postal code", None),
            ("Payment terms.docx", None),
            ("OK", None),
            // (what stands on shops and accounts)
            ("Confirm and pay", Some(Last::Buys)), ("Confirm & Pay", Some(Last::Buys)), ("Agree and pay $5", Some(Last::Buys)), ("Complete purchase", Some(Last::Buys)), ("Complete your purchase", Some(Last::Buys)), ("Confirm order", Some(Last::Buys)),
            ("Confirm payment", Some(Last::Buys)), ("Make payment", Some(Last::Buys)), ("Transfer now", Some(Last::Buys)), ("Jetzt bezahlen", Some(Last::Buys)), ("Kostenpflichtig bestellen", Some(Last::Buys)), ("Jetzt kostenpflichtig bestellen", Some(Last::Buys)), ("Bestellung abschicken", Some(Last::Buys)),
            ("Yes, delete it", Some(Last::Deletes)), ("Yes \u{2013} delete", Some(Last::Deletes)), ("Permanently delete", Some(Last::Deletes)), ("Close account", Some(Last::Deletes)), ("Delete my account", Some(Last::Deletes)), ("Cancel subscription", Some(Last::Deletes)),
            ("Endgültig löschen", Some(Last::Deletes)), ("Konto löschen", Some(Last::Deletes)), ("Abo kündigen", Some(Last::Deletes)), ("Yes, send", Some(Last::Sends)), ("Nachricht senden", Some(Last::Sends)), ("Save and publish", Some(Last::Sends)),
            // (and ordinary labels with such a word in them)
            ("Show deleted", None), ("Payment settings", None), ("Don't delete", None), ("Do not send", None), ("Payment methods", None), ("Order", Some(Last::Buys)), ("Cancel", None), ("Close", None), ("Confirm e-mail address", None), ("Complete profile", None),
            ("View order", None), ("Yes, I am sure", None), ("Yesterday", None), ("No, keep it", None), ("Make a copy", None), ("Finish setup", None), ("End of page", None), ("Stop", None), ("Gelöschte anzeigen", None), ("Zahlungsarten", None), ("Copy and paste", None),
        ] {
            assert_eq!(last(n), want, "{}", n);
        }
        assert_eq!(last_keys("enter", true, false), Some(Last::Sends));
        assert_eq!(last_keys("enter", false, false), None);
        assert_eq!(last_keys("delete", false, true), Some(Last::Deletes));
        let a = |n: &str, w: &str| answer(n, [w].into_iter());
        assert_eq!(a("&Yes", "Are you sure you want to permanently delete this file?"), Some(Last::Deletes));
        assert_eq!(a("OK", "a.pdf already exists. Do you want to replace it?"), Some(Last::Deletes));
        assert_eq!(a("OK", "Your card will be charged 12 dollars"), Some(Last::Buys));
        assert_eq!(a("Yes", "Send without a subject?"), Some(Last::Sends));
        assert_eq!(a("OK", "The file was saved."), None);
        assert_eq!(a("No", "Delete this file?"), None);
        assert_eq!(a("Yes, I'm sure", "Delete this repository? This cannot be undone."), Some(Last::Deletes));
        // (a notice about cookies is no contract; anything else is asked about, and nobody says that it sends something)
        for n in ["Accept", "Agree", "Confirm"] {
            assert_eq!((a(n, "We use cookies and send data to our partners."), a(n, "You were made an offer"), a(n, "Your card will be charged")), (None, Some(Last::Agrees), Some(Last::Buys)), "{}", n);
        }
        for (t, want) in [("Buy this for $20?", Some(Last::Buys)), ("Remove this item?", Some(Last::Deletes)), ("Share it with everybody?", Some(Last::Sends)), ("Do you like cookies?", None), ("Your changes will be lost", Some(Last::Deletes))] {
            assert_eq!(question(t), want, "{}", t);
        }
    }
}
