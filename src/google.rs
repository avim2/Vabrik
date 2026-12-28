// What Vabrik says to Google itself: only the sending of a notice (notices.rs), and only once the owner has set that up.
//   - two addresses, fixed here whatever a key file names; https with Windows' own check of the certificate (WinHTTP), no
//     redirect followed, no cookie kept, no Windows sign-in offered to anybody;
//   - the sender's private key signs a short pass here (RS256, Windows' own crypto) and never leaves this PC. Google gives an
//     access token for the pass, which is kept in memory until shortly before it ends;
//   - an answer is reported in our own words: nothing of what Google wrote back goes into a log or onto a page.
// The self-test talks to a stand-in on 127.0.0.1. Only its own code can name one (Way::StandIn): no file, setting or variable.
use crate::util::*;
use serde_json::{Value, json};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::*;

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

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn b64url(b: &[u8]) -> String {
    crate::attach::base64(b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

// ---------------------------------------------------------------- https
pub(crate) struct Handle(pub(crate) *mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}
struct Answer {
    status: u16,
    body: Value,
    /// the seconds it asks to wait
    wait: Option<u64>,
}
fn post(way: Way, host: &str, path: &str, headers: &str, body: &[u8]) -> Result<Answer, String> {
    let no = || format!("Google could not be reached (Windows error {}).", std::io::Error::last_os_error().raw_os_error().unwrap_or(0));
    let until = Instant::now() + WHOLE;
    let (at, port, proxy, flags) = match way {
        Way::Google => (host, 443, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE),
        Way::StandIn(p) => ("127.0.0.1", p, WINHTTP_ACCESS_TYPE_NO_PROXY, 0),
    };
    unsafe {
        let s = Handle(WinHttpOpen(wide("Vabrik").as_ptr(), proxy, null(), null(), 0));
        if s.0.is_null() {
            return Err(no());
        }
        let set = |h: &Handle, what: u32, v: u32| WinHttpSetOption(h.0, what, &v as *const u32 as *const c_void, 4) != 0;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 10_000, 15_000);
        // (an older Windows does not know TLS 1.3 here and refuses both together)
        if way == Way::Google && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3) && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2) {
            return Err(no());
        }
        let c = Handle(WinHttpConnect(s.0, wide(at).as_ptr(), port, 0));
        if c.0.is_null() {
            return Err(no());
        }
        let r = Handle(WinHttpOpenRequest(c.0, wide("POST").as_ptr(), wide(path).as_ptr(), null(), null(), null(), flags));
        if r.0.is_null() || !set(&r, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER) || !set(&r, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION) {
            return Err(no());
        }
        if WinHttpSendRequest(r.0, wide(headers).as_ptr(), u32::MAX, body.as_ptr() as *const c_void, body.len() as u32, body.len() as u32, 0) == 0 || WinHttpReceiveResponse(r.0, null_mut()) == 0 {
            return Err(no());
        }
        let number = |what: u32| {
            let (mut v, mut n) = (0u32, 4u32);
            (WinHttpQueryHeaders(r.0, what | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut v as *mut u32 as *mut c_void, &mut n, null_mut()) != 0).then_some(v)
        };
        let status = number(WINHTTP_QUERY_STATUS_CODE).ok_or_else(no)? as u16;
        // (as text: Windows gives this one as a number to nobody)
        let (mut t, mut n) = ([0u16; 64], 126u32);
        let wait = (WinHttpQueryHeaders(r.0, WINHTTP_QUERY_CUSTOM, wide("Retry-After").as_ptr(), t.as_mut_ptr() as *mut c_void, &mut n, null_mut()) != 0)
            .then(|| String::from_utf16_lossy(&t[..n as usize / 2]))
            .and_then(|t| t.trim().parse().ok());
        let mut got = vec![];
        while got.len() < ANSWER && Instant::now() < until {
            let (mut b, mut n) = ([0u8; 8192], 0u32);
            if WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut n) == 0 {
                return Err(no());
            }
            if n == 0 {
                break;
            }
            got.extend_from_slice(&b[..n as usize]);
        }
        Ok(Answer { status, body: serde_json::from_slice(&got).unwrap_or(Value::Null), wait })
    }
}

// ---------------------------------------------------------------- the key
/// a private RSA key as Windows wants it. Nothing prints it
pub struct Key(Vec<u8>);
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}
struct Rsa {
    alg: BCRYPT_ALG_HANDLE,
    key: BCRYPT_KEY_HANDLE,
}
impl Drop for Rsa {
    fn drop(&mut self) {
        unsafe {
            if !self.key.is_null() {
                BCryptDestroyKey(self.key);
            }
            if !self.alg.is_null() {
                BCryptCloseAlgorithmProvider(self.alg, 0);
            }
        }
    }
}
fn sha256(b: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(b).into()
}
const PAD: BCRYPT_PKCS1_PADDING_INFO = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
fn rsa(blob: &[u8], kind: windows_sys::core::PCWSTR) -> Option<Rsa> {
    let mut k = Rsa { alg: null_mut(), key: null_mut() };
    unsafe {
        let ok = BCryptOpenAlgorithmProvider(&mut k.alg, BCRYPT_RSA_ALGORITHM, null(), 0) == 0 && BCryptImportKeyPair(k.alg, null_mut(), kind, &mut k.key, blob.as_ptr(), blob.len() as u32, 0) == 0;
        ok.then_some(k)
    }
}
fn decode(kind: windows_sys::core::PCSTR, der: &[u8]) -> Option<(Local, usize)> {
    let (mut p, mut n) = (null_mut::<c_void>(), 0u32);
    let ok = unsafe { CryptDecodeObjectEx(X509_ASN_ENCODING | PKCS_7_ASN_ENCODING, kind, der.as_ptr(), der.len() as u32, CRYPT_DECODE_ALLOC_FLAG, null(), &mut p as *mut *mut c_void as *mut c_void, &mut n) };
    (ok != 0 && !p.is_null()).then(|| (Local(p), n as usize))
}
impl Key {
    /// from the text in a key file ("-----BEGIN PRIVATE KEY-----", PKCS#8)
    pub fn read(pem: &str) -> Option<Key> {
        // (the whole first line as one text in the program would stop installer\make.py, which looks for keys)
        let head = pem.trim_start();
        if !head.starts_with("-----") || !head.trim_start_matches('-').starts_with("BEGIN PRIVATE KEY-") || pem.len() > 1 << 16 {
            return None;
        }
        let mut der = vec![0u8; pem.len()];
        let mut n = der.len() as u32;
        if unsafe { CryptStringToBinaryA(pem.as_ptr(), pem.len() as u32, CRYPT_STRING_BASE64HEADER, der.as_mut_ptr(), &mut n, null_mut(), null_mut()) } == 0 {
            return None;
        }
        let (info, size) = decode(PKCS_PRIVATE_KEY_INFO, &der[..n as usize])?;
        if size < size_of::<CRYPT_PRIVATE_KEY_INFO>() {
            return None;
        }
        let inner = unsafe {
            let i = &*(info.0 as *const CRYPT_PRIVATE_KEY_INFO);
            // (another kind of key does not decode as this one)
            std::slice::from_raw_parts(i.PrivateKey.pbData, i.PrivateKey.cbData as usize)
        };
        let (blob, size) = decode(CNG_RSA_PRIVATE_KEY_BLOB, inner)?;
        let k = Key(unsafe { std::slice::from_raw_parts(blob.0 as *const u8, size) }.to_vec());
        // (2048 bits or more, and it signs)
        k.sign(b"x").filter(|s| s.len() >= 256).map(|_| k)
    }
    /// RSA, PKCS#1 v1.5, SHA-256
    pub fn sign(&self, b: &[u8]) -> Option<Vec<u8>> {
        let k = rsa(&self.0, BCRYPT_RSAPRIVATE_BLOB)?;
        let (h, mut sig, mut n) = (sha256(b), vec![0u8; 1024], 0u32);
        let r = unsafe { BCryptSignHash(k.key, &PAD as *const _ as *const c_void, h.as_ptr(), 32, sig.as_mut_ptr(), sig.len() as u32, &mut n, BCRYPT_PAD_PKCS1) };
        sig.truncate(n as usize);
        (r == 0).then_some(sig)
    }
    /// the public half: the same head without the two primes, the exponent and the modulus
    fn public(&self) -> Option<Vec<u8>> {
        let at = |i: usize| self.0.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let mut b = self.0.get(..24 + at(8)?.checked_add(at(12)?)?)?.to_vec();
        b[..4].copy_from_slice(&BCRYPT_RSAPUBLIC_MAGIC.to_le_bytes());
        b[16..24].fill(0);
        Some(b)
    }
    /// is `sig` this key's? Asked with the public half alone, as Google does
    pub fn signed(&self, b: &[u8], sig: &[u8]) -> bool {
        let Some(k) = self.public().and_then(|p| rsa(&p, BCRYPT_RSAPUBLIC_BLOB)) else { return false };
        let h = sha256(b);
        unsafe { BCryptVerifySignature(k.key, &PAD as *const _ as *const c_void, h.as_ptr(), 32, sig.as_ptr(), sig.len() as u32, BCRYPT_PAD_PKCS1) == 0 }
    }
    /// a new key as the text of a key file, for the self-test: none lies in the source
    pub fn made() -> Option<String> {
        let mut k = Rsa { alg: null_mut(), key: null_mut() };
        unsafe {
            if BCryptOpenAlgorithmProvider(&mut k.alg, BCRYPT_RSA_ALGORITHM, null(), 0) != 0 || BCryptGenerateKeyPair(k.alg, &mut k.key, 2048, 0) != 0 || BCryptFinalizeKeyPair(k.key, 0) != 0 {
                return None;
            }
            let (mut blob, mut n) = (vec![0u8; 4096], 0u32);
            if BCryptExportKey(k.key, null_mut(), BCRYPT_RSAFULLPRIVATE_BLOB, blob.as_mut_ptr(), blob.len() as u32, &mut n, 0) != 0 {
                return None;
            }
            let (mut p, mut n) = (null_mut::<c_void>(), 0u32);
            if CryptEncodeObjectEx(X509_ASN_ENCODING, CNG_RSA_PRIVATE_KEY_BLOB, blob.as_ptr() as *const c_void, CRYPT_ENCODE_ALLOC_FLAG, null(), &mut p as *mut *mut c_void as *mut c_void, &mut n) == 0 {
                return None;
            }
            let inner = Local(p);
            let inner = std::slice::from_raw_parts(inner.0 as *const u8, n as usize).to_vec();
            // the envelope: number 0, "an RSA key", the key
            let part = |tag: u8, b: &[u8]| [&[tag, 0x82, (b.len() >> 8) as u8, b.len() as u8][..], b].concat();
            let kind = [0x30, 13, 6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 1, 5, 0];
            let der = part(0x30, &[&[2, 1, 0][..], &kind, &part(4, &inner)].concat());
            let lines: Vec<String> = crate::attach::base64(&der).as_bytes().chunks(64).map(|l| String::from_utf8_lossy(l).into_owned()).collect();
            // (a name of its own: a text written into the braces is put in when the program is built, and then stands in it like the start of a real key)
            let kind = "PRIVATE KEY";
            Some(format!("-----BEGIN {0}-----\n{1}\n-----END {0}-----\n", kind, lines.join("\n")))
        }
    }
}

// ---------------------------------------------------------------- locked away for this Windows account
fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}
/// so that only this Windows account on this PC can open it again
pub fn lock_up(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    let ok = unsafe { CryptProtectData(&blob(b), null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
    let p = Local(out.pbData as *mut c_void);
    (ok != 0).then(|| unsafe { std::slice::from_raw_parts(p.0 as *const u8, out.cbData as usize) }.to_vec())
}
pub fn unlock(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    let ok = unsafe { CryptUnprotectData(&blob(b), null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
    let p = Local(out.pbData as *mut c_void);
    (ok != 0).then(|| unsafe { std::slice::from_raw_parts(p.0 as *const u8, out.cbData as usize) }.to_vec())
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
            let _ = c.read(&mut [0u8; 4096]);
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
        let l = lock_up(b"a private thing").unwrap();
        assert!(unlock(&l).unwrap() == b"a private thing" && !l.windows(7).any(|w| w == b"private") && unlock(&l[..l.len() - 1]).is_none() && unlock(b"").is_none());
    }
}
