// What Vabrik says to Google itself: only the sending of a notice (notices.rs), and only once the owner has set that up.
//   - two addresses, fixed here whatever a key file names; https with Windows' own check of the certificate (WinHTTP), no
//     redirect followed, no cookie kept, no Windows sign-in offered to anybody;
//   - the sender's private key signs a short pass here (RS256, Windows' own crypto) and never leaves this PC. Google gives an
//     access token for the pass, which is kept in memory until shortly before it ends;
//   - an answer is reported in our own words: nothing of what Google wrote back goes into a log or onto a page.
// The self-test talks to a stand-in on 127.0.0.1. Only its own code can name one (Way::StandIn): no file, setting or variable.
use crate::util::*;
use crate::service::Place;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const TOKEN: (&str, &str) = ("oauth2.googleapis.com", "/token");
const SEND: &str = "fcm.googleapis.com";
/// who the pass is for; with the real service and with the stand-in alike
pub const AUD: &str = "https://oauth2.googleapis.com/token";
pub const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// of an answer no more than this is read
const ANSWER: usize = 64 << 10;
const WHOLE: Duration = Duration::from_secs(30);

/// where the two addresses are
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Google,
    /// the self-test's own server, on 127.0.0.1 at this port
    StandIn(u16),
}

pub fn b64url(b: &[u8]) -> String {
    crate::attach::base64(b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

// ---------------------------------------------------------------- https
struct Answer {
    status: u16,
    body: Value,
    /// the seconds it asks to wait
    wait: Option<u64>,
}
fn post(way: Way, host: &str, path: &str, headers: &str, body: &[u8]) -> Result<Answer, String> {
    let at = match way {
        Way::Google => Place { host: host.into(), port: 443, path: String::new(), secure: true },
        Way::StandIn(p) => Place { host: "127.0.0.1".into(), port: p, path: String::new(), secure: false },
    };
    let until = Instant::now() + WHOLE;
    let (mut a, mut got) = (Answer { status: 0, body: Value::Null, wait: None }, vec![]);
    crate::service::send(&at, "POST", path, headers, body, Duration::from_secs(15), &mut |h, b| {
        (a.status, a.wait) = (h.status, h.wait.as_deref().and_then(|t| t.trim().parse().ok()));
        got.extend_from_slice(b);
        got.len() < ANSWER && Instant::now() < until
    })?;
    a.body = serde_json::from_slice(&got).unwrap_or(Value::Null);
    Ok(a)
}

// ---------------------------------------------------------------- the key
pub use crate::os::{Key, lock_up, unlock};

/// a file of keys that is locked for this account (paid services, connected ones, sign-ins for programs). None there: none. One that is there and does
/// not open is an error, so that nobody writes a new one over the keys in it
pub fn keys_in(f: &std::path::Path) -> Result<serde_json::Map<String, Value>, String> {
    let b = match std::fs::read(f) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        b => b.ok(),
    };
    b.and_then(|b| unlock(&b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v.as_object().cloned()).ok_or_else(|| format!("The file with the saved keys cannot be opened, so nothing was changed. If it came from another PC or account, delete it and enter the keys again: {}", f.display()))
}
/// ... written whole or not at all: half a file would lose all of them
pub fn keys_to(f: &std::path::Path, m: &serde_json::Map<String, Value>, not_kept: &str) -> Result<(), String> {
    if m.is_empty() {
        return if f.exists() { std::fs::remove_file(f).map_err(|e| e.to_string()) } else { Ok(()) };
    }
    let b = lock_up(json!(m).to_string().as_bytes()).ok_or(not_kept)?;
    let t = f.with_extension("new");
    std::fs::create_dir_all(f.parent().unwrap_or(f)).and_then(|_| std::fs::write(&t, b)).and_then(|_| std::fs::rename(&t, f)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- the two requests
/// who sends: the address of the sender at Google, the number of its key, and the key
pub struct Sender {
    pub project: String,
    pub email: String,
    pub kid: String,
    pub key: Key,
}
/// the signed pass that is given for an access token
pub fn pass(s: &Sender, now_s: u64) -> Option<String> {
    let head = b64url(json!({"alg": "RS256", "typ": "JWT", "kid": s.kid}).to_string().as_bytes());
    let claims = b64url(json!({"iss": s.email, "scope": SCOPE, "aud": AUD, "iat": now_s, "exp": now_s + 3600}).to_string().as_bytes());
    let t = format!("{}.{}", head, claims);
    let sig = s.key.sign(t.as_bytes())?;
    Some(format!("{}.{}", t, b64url(&sig)))
}
/// an access token, and until when it is used
pub fn access(way: Way, s: &Sender) -> Result<(String, Instant), Said> {
    let p = pass(s, now_ms() / 1000).ok_or(Said::No("The key file cannot be used any more. Choose it again.".into()))?;
    let body = format!("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}", p);
    let a = post(way, TOKEN.0, TOKEN.1, "Content-Type: application/x-www-form-urlencoded\r\n", body.as_bytes()).map_err(Said::Later0)?;
    match (a.status, a.body["access_token"].as_str().filter(|t| !t.is_empty() && t.len() < 8192 && t.bytes().all(|b| b.is_ascii_graphic()))) {
        (200, Some(t)) => {
            let secs = a.body["expires_in"].as_u64().unwrap_or(0).min(3600);
            Ok((t.to_string(), Instant::now() + Duration::from_secs(secs.saturating_sub(120))))
        }
        // (Google's own sentence can name the account: only what it is about is taken from it)
        (400 | 401 | 403, _) => {
            let why = str_of(&a.body, "error_description").to_lowercase();
            Err(Said::No(
                if why.contains("signature") || why.contains("key") {
                    "Google does not know this key any more. Make a new one and choose its file."
                } else if why.contains("account not found") || why.contains("disabled") {
                    "Google does not know the sender of this key any more. Make a new key in the project's settings and choose its file."
                } else if why.contains("short-lived") || why.contains("iat") {
                    "This PC's clock is not right, and Google takes a key only when it is."
                } else {
                    "Google does not take the key file. Is this PC's clock right? Else make a new key and choose its file."
                }
                .into(),
            ))
        }
        (429 | 500..=599, _) => Err(Said::Later(a.wait.unwrap_or(60), "Google asks to wait.".into())),
        (n, _) => Err(Said::No(format!("Google gave no pass for sending (answer {}).", n))),
    }
}

/// what became of a notice, when it did not go out
#[derive(Debug, PartialEq, Clone)]
pub enum Said {
    /// the phone's address is no good any more: it gives a new one when it connects
    Gone,
    /// the access token was not taken: once more with a new one
    Pass,
    /// again after so many seconds
    Later(u64, String),
    /// it was not reached: again soon
    Later0(String),
    No(String),
}
/// how a notice goes
#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// the owner is to see it now
    Wake,
    /// when the phone is awake anyway. (Google lowers an app that wakes a phone for nothing)
    Quiet,
    /// Google looks at it and delivers nothing
    Check,
}
/// one notice to one phone. `name` = under what the phone gave its address ("fid" or "token")
pub fn send(way: Way, project: &str, access: &str, (name, addr): (&str, &str), data: &Value, how: How) -> Result<(), Said> {
    let mut m = json!({"message": {name: addr, "data": data, "android": {"priority": if how == How::Quiet { "NORMAL" } else { "HIGH" }, "ttl": "86400s"}}});
    if how == How::Check {
        m["validate_only"] = json!(true);
    }
    let h = format!("Content-Type: application/json\r\nAuthorization: Bearer {}\r\n", access);
    let a = post(way, SEND, &format!("/v1/projects/{}/messages:send", project), &h, m.to_string().as_bytes()).map_err(Said::Later0)?;
    if a.status == 200 {
        return Ok(());
    }
    let e = &a.body["error"];
    let more: Vec<&Value> = e["details"].as_array().into_iter().flatten().collect();
    let code = more.iter().find_map(|d| d["errorCode"].as_str()).unwrap_or(str_of(e, "status")).to_string();
    // (a wrong address is told as a wrong field, like any other fault of the message)
    let field = more.iter().flat_map(|d| d["fieldViolations"].as_array().into_iter().flatten()).any(|f| [format!("message.{}", name), name.to_string()].contains(&str_of(f, "field").to_string()));
    let by_name = str_of(e, "message").to_lowercase().contains("registration token") || str_of(e, "message").to_lowercase().contains("installation id");
    Err(match (a.status, code.as_str()) {
        (404, "UNREGISTERED") | (403, "SENDER_ID_MISMATCH") => Said::Gone,
        (400, _) if field || by_name => Said::Gone,
        (401, _) => Said::Pass,
        (429, _) => Said::Later(a.wait.unwrap_or(60).max(60), "Google asks to wait: too many notices at once.".into()),
        (500..=599, _) => Said::Later(a.wait.unwrap_or(10), "Google's service does not work at the moment.".into()),
        (403, _) if more.iter().any(|d| d["reason"] == json!("SERVICE_DISABLED")) => {
            Said::No("The service for notices is switched off in this project: at Google, open the project's settings, \"Cloud Messaging\", the three dots beside \"Firebase Cloud Messaging API (V1)\", \"Manage API\", and press \"Enable\".".into())
        }
        (403, _) => Said::No("This key may not send notices for the project. Make a new one under \"Service accounts\" in the project's settings and choose its file.".into()),
        (404, _) => Said::No("Google does not know the project of these files any more.".into()),
        (n, _) => Said::No(format!("Google did not take the notice (answer {}).", n)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_key_signs_and_only_its_own_signature_counts() {
        let pem = Key::made().expect("a key");
        let k = Key::read(&pem).expect("it is read again");
        let s = k.sign(b"a pass").unwrap();
        assert!(s.len() == 256 && k.signed(b"a pass", &s) && !k.signed(b"another", &s));
        let other = Key::read(&Key::made().unwrap()).unwrap();
        assert!(!other.signed(b"a pass", &s));
        // (a key file may have its lines ended as Windows does)
        assert!(Key::read(&pem.replace('\n', "\r\n")).is_some());
        for bad in ["", "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n", &pem[..pem.len() / 2], &pem.replace("PRIVATE KEY", "RSA PRIVATE KEY")] {
            assert!(Key::read(bad).is_none());
        }
    }

    /// a server of its own on 127.0.0.1 says `answer` once
    fn once(answer: String) -> Answer {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            // (all of it: a connection that ends with something unread takes the answer along)
            let (mut all, mut b) = (vec![], [0u8; 4096]);
            while let Ok(n) = c.read(&mut b) {
                all.extend_from_slice(&b[..n]);
                if n == 0 || all.ends_with(b"{}") {
                    break;
                }
            }
            let _ = c.write_all(answer.as_bytes());
        });
        let a = post(Way::StandIn(port), SEND, "/x", "Content-Type: application/json\r\n", b"{}").unwrap();
        t.join().unwrap();
        a
    }
    #[test]
    fn what_an_answer_asks_for_is_read_and_another_address_is_not_gone_to() {
        let a = once("HTTP/1.1 503 X\r\nRetry-After: 7\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".into());
        assert_eq!((a.status, a.wait), (503, Some(7)));
        // (a date is allowed there too: then our own pause counts)
        let a = once("HTTP/1.1 503 X\r\nRetry-After: Fri, 25 Dec 2026 23:00:00 GMT\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".into());
        assert_eq!((a.status, a.wait), (503, None));
        let a = once("HTTP/1.1 302 X\r\nLocation: http://127.0.0.1:9/y\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into());
        assert!(a.status == 302 && a.wait.is_none() && a.body.is_null());
    }

    #[test]
    fn the_pass_says_who_what_for_and_until_when() {
        let s = Sender { project: "p".into(), email: "a@b".into(), kid: "k1".into(), key: Key::read(&Key::made().unwrap()).unwrap() };
        let p = pass(&s, 1000).unwrap();
        let part: Vec<&str> = p.split('.').collect();
        assert!(part.len() == 3 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
        assert_eq!(part[0], b64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#));
        assert_eq!(part[1], b64url(br#"{"iss":"a@b","scope":"https://www.googleapis.com/auth/firebase.messaging","aud":"https://oauth2.googleapis.com/token","iat":1000,"exp":4600}"#));
        assert_eq!(part[2], b64url(&s.key.sign(format!("{}.{}", part[0], part[1]).as_bytes()).unwrap()));
    }

    #[test]
    fn what_is_locked_up_opens_again_and_shows_nothing() {
        // (a file of them: one that does not open is not taken for an empty one)
        let f = std::env::temp_dir().join(format!("od-keys-{}.dat", rand_hex(6)));
        assert!(keys_in(&f).unwrap().is_empty());
        let m = json!({"a": "one", "b": "two"}).as_object().unwrap().clone();
        keys_to(&f, &m, "").unwrap();
        assert!(keys_in(&f).unwrap() == m && !f.with_extension("new").exists());
        std::fs::write(&f, b"half of a file").unwrap();
        assert!(keys_in(&f).unwrap_err().contains("cannot be opened"));
        keys_to(&f, &Default::default(), "").unwrap();
        assert!(!f.exists());
        let l = lock_up(b"a private thing").unwrap();
        assert!(unlock(&l).unwrap() == b"a private thing" && !l.windows(7).any(|w| w == b"private") && unlock(&l[..l.len() - 1]).is_none() && unlock(b"").is_none());
    }
}
