// Which address belongs to which site, and which ones no model gets to see.
use url::{Host, Url};

/// the address of a step: "github.com/a" is as good as "https://github.com/a"
pub fn read(what: &str) -> Result<Url, String> {
    let w = what.trim().trim_matches(['"', '<', '>']).trim();
    if w.is_empty() || w.contains(char::is_whitespace) {
        return Err(format!("\"{}\" is no address. Such as: open example.com", w));
    }
    let local = w.starts_with("localhost") || w.starts_with("127.0.0.1") || w.starts_with("[::1]");
    let has = w.contains("://") || w.split_once(':').is_some_and(|(s, r)| s.chars().all(|c| c.is_ascii_alphabetic()) && !r.starts_with(|c: char| c.is_ascii_digit()));
    let u = Url::parse(&if has { w.to_string() } else { format!("{}://{}", if local { "http" } else { "https" }, w) }).map_err(|_| format!("\"{}\" is no address. Such as: open example.com", w))?;
    of(u.as_str()).map(|_| u)
}
/// the site of an address, for the cards and for what a yes covers: "github.com", "localhost:3000". Err: nothing a model works in
pub fn of(url: &str) -> Result<String, String> {
    let u = Url::parse(url).map_err(|_| "This is no address.".to_string())?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(if u.scheme() == "about" { "No page is open yet. Use open with an address.".into() } else { "Only pages of the web can be used here (http and https).".into() });
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("An address with a name or a password in it is not opened.".into());
    }
    let h = match u.host() {
        Some(Host::Domain(d)) => d.trim_end_matches('.').to_lowercase(),
        Some(h) => h.to_string(),
        None => return Err("This address names no site.".into()),
    };
    let h = h.strip_prefix("www.").map(String::from).unwrap_or(h);
    Ok(match u.port() {
        Some(p) => format!("{}:{}", h, p),
        None => h,
    })
}
/// a yes to github.com also covers gist.github.com, and nothing the other way round
pub fn covers(yes: &str, site: &str) -> bool {
    yes == site || (yes.contains('.') && !yes.contains(':') && !yes.chars().all(|c| c.is_ascii_digit() || c == '.') && site.strip_suffix(yes).is_some_and(|r| r.ends_with('.')))
}
/// where nothing but keys and passwords stands
const KEYS: [&str; 13] = [
    "passwords.google.com", "vault.bitwarden.com", "vault.bitwarden.eu", "1password.com", "1password.eu", "1password.ca", "lastpass.com", "app.dashlane.com", "keepersecurity.com", "keepersecurity.eu", "pass.proton.me", "app.nordpass.com",
    "app.enpass.io",
];
/// the ports on which something of Vabrik listens on this PC: its speech, its library, the way to a paid service, the answer of a sign-in
static OURS: std::sync::Mutex<std::collections::BTreeSet<u16>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
/// whoever opens such a port says so here, so that no model's browser goes there
pub fn ours(port: u16) -> u16 {
    OURS.lock().unwrap_or_else(|e| e.into_inner()).insert(port);
    port
}
/// closed in every mode, Auto+ too. `ours`: the ports on which Vabrik itself listens on this PC
pub fn closed(site: &str, ours: &[u16]) -> Option<&'static str> {
    if KEYS.iter().any(|k| *k == site || site.strip_suffix(k).is_some_and(|r| r.ends_with('.'))) {
        return Some("This site keeps passwords, so it is closed to models.");
    }
    // (whatever the name in front of it: any name can lead to this PC)
    if site.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).is_some_and(|p| ours.contains(&p) || OURS.lock().unwrap_or_else(|e| e.into_inner()).contains(&p)) {
        return Some("Vabrik itself uses this port, so it is closed to models.");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_address_is_read_as_people_write_it() {
        assert_eq!(read("github.com/a").unwrap().as_str(), "https://github.com/a");
        assert_eq!(read(" \"http://Example.com\" ").unwrap().as_str(), "http://example.com/");
        assert_eq!(read("localhost:3000/x").unwrap().as_str(), "http://localhost:3000/x");
        assert_eq!(read("example.com:8443").unwrap().as_str(), "https://example.com:8443/");
        for no in ["", "two words", "file:///C:/a.txt", "javascript:alert(1)", "data:text/html,a", "chrome://settings", "edge://settings", "view-source:https://a.b", "https://me:pass@a.b/", "about:blank", "C:\\a.txt"] {
            assert!(read(no).is_err(), "{no}");
        }
    }
    #[test]
    fn a_yes_covers_the_site_and_what_is_below_it() {
        let s = |u: &str| of(u).unwrap();
        assert_eq!((s("https://www.github.com/x"), s("http://localhost:3000/"), s("https://A.example.com./")), ("github.com".into(), "localhost:3000".into(), "a.example.com".into()));
        assert!(covers("github.com", "gist.github.com") && covers("github.com", "github.com"));
        assert!(!covers("gist.github.com", "github.com") && !covers("github.com", "notgithub.com") && !covers("localhost:3000", "localhost:3001") && !covers("github.com", "github.com:8080") && !covers("0.0.1", "127.0.0.1"));
    }
    #[test]
    fn what_keeps_passwords_and_vabrik_itself_are_closed() {
        assert!(closed("passwords.google.com", &[]).is_some() && closed("my.1password.com", &[]).is_some() && closed("google.com", &[]).is_none() && closed("not1password.com", &[]).is_none());
        for h in ["localhost:8123", "127.0.0.1:8123", "127.1.2.3:8123", "[::1]:8123", "a.localhost:8123", "0.0.0.0:8123", "127.0.0.1.nip.io:8123", "192.168.0.7:8123", "my-pc:8123"] {
            assert!(closed(h, &[8123]).is_some(), "{h}");
        }
        assert!(closed("localhost:49152", &[]).is_none());
        super::ours(49152);
        assert!(closed("localhost:49152", &[]).is_some());
        assert!(closed("localhost:3000", &[8123]).is_none() && closed("example.com:8443", &[8123]).is_none());
        // (as the browser itself writes such numbers)
        assert_eq!(of("http://2130706433:8123/").unwrap(), "127.0.0.1:8123");
        assert_eq!(of("http://0x7f.1:8123/").unwrap(), "127.0.0.1:8123");
    }
}
