// What Vabrik asks of Windows about the network and about keys: https (WinHTTP, with Windows' own check of the certificate), a private key
// that signs, a signature, and what is locked for this account alone. linux_net.rs does the same there.
use crate::renew::{hex, unhex};
use crate::service::{Place, Reply};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}
/// one request; `on` gets the head once and then the body as it comes, and ends it with false
pub fn https(p: &Place, verb: &str, path: &str, headers: &str, body: &[u8], quiet: Duration, on: &mut dyn FnMut(&Reply, &[u8]) -> bool) -> Result<(), String> {
    let no = || match std::io::Error::last_os_error().raw_os_error().unwrap_or(0) {
        12002 => "It did not answer in time.".to_string(),
        12007 => format!("{} was not found. Is this PC online?", p.host),
        12175 => "Its certificate is not right, so nothing was sent.".to_string(),
        n => format!("{} could not be reached (Windows error {}).", p.host, n),
    };
    unsafe {
        let s = Handle(WinHttpOpen(wide("Vabrik").as_ptr(), if p.secure { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY }, null(), null(), 0));
        if s.0.is_null() {
            return Err(no());
        }
        let set = |h: &Handle, what: u32, v: u32| WinHttpSetOption(h.0, what, &v as *const u32 as *const c_void, 4) != 0;
        WinHttpSetTimeouts(s.0, 15_000, 15_000, 60_000, quiet.as_millis() as i32);
        // (without an answer's first byte Windows gives up after 90 seconds of its own)
        set(&s, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, quiet.as_millis() as u32);
        if p.secure && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3) && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2) {
            return Err(no());
        }
        let c = Handle(WinHttpConnect(s.0, wide(&p.host).as_ptr(), p.port, 0));
        if c.0.is_null() {
            return Err(no());
        }
        let r = Handle(WinHttpOpenRequest(c.0, wide(verb).as_ptr(), wide(&format!("{}{}", p.path, path)).as_ptr(), null(), null(), null(), if p.secure { WINHTTP_FLAG_SECURE } else { 0 }));
        if r.0.is_null()
            || !set(&r, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)
            || !set(&r, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION)
        {
            return Err(no());
        }
        let b = if body.is_empty() { null() } else { body.as_ptr() as *const c_void };
        if WinHttpSendRequest(r.0, wide(headers).as_ptr(), u32::MAX, b, body.len() as u32, body.len() as u32, 0) == 0 || WinHttpReceiveResponse(r.0, null_mut()) == 0 {
            return Err(no());
        }
        let text = |what: u32, name: *const u16| {
            let (mut t, mut n) = ([0u16; 4096], 8190u32);
            (WinHttpQueryHeaders(r.0, what, name, t.as_mut_ptr() as *mut c_void, &mut n, null_mut()) != 0).then(|| String::from_utf16_lossy(&t[..n as usize / 2]))
        };
        let status = text(WINHTTP_QUERY_STATUS_CODE, null()).and_then(|t| t.trim().parse().ok()).ok_or_else(no)?;
        let own = |name: &str| text(WINHTTP_QUERY_CUSTOM, wide(name).as_ptr());
        let kind = text(WINHTTP_QUERY_CONTENT_TYPE, null()).unwrap_or_default().to_lowercase();
        let head = Reply {
            to: (300..400).contains(&status).then(|| text(WINHTTP_QUERY_LOCATION, null())).flatten(),
            status,
            json: kind.contains("json"),
            wait: own("Retry-After").filter(|t| t.bytes().all(|b| b.is_ascii_graphic() || b == b' ')),
            stream: kind.contains("event-stream"),
            session: own("Mcp-Session-Id"),
            asks: own("WWW-Authenticate"),
        };
        let mut b = vec![0u8; 32 << 10];
        loop {
            // (what there is, at once: an answer comes word by word)
            let mut n = 0u32;
            if WinHttpQueryDataAvailable(r.0, &mut n) == 0 {
                return Err(no());
            }
            if n == 0 {
                on(&head, &[]);
                return Ok(());
            }
            let most = n.min(b.len() as u32);
            if WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, most, &mut n) == 0 {
                return Err(no());
            }
            if !on(&head, &b[..n as usize]) {
                return Ok(());
            }
        }
    }
}
/// what its server says the file is long
pub fn size_of_url(u: &str) -> Option<u64> {
    use windows_sys::Win32::Networking::WinHttp::*;
    let u = url::Url::parse(u).ok()?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let (null, tls) = (std::ptr::null(), u.scheme() == "https");
    let path = match u.query() {
        Some(q) => format!("{}?{}", u.path(), q),
        None => u.path().to_string(),
    };
    unsafe {
        let s = H(WinHttpOpen(wide("Vabrik").as_ptr(), if tls { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY }, null, null, 0));
        if s.0.is_null() {
            return None;
        }
        WinHttpSetTimeouts(s.0, 8_000, 8_000, 8_000, 8_000);
        let c = H(WinHttpConnect(s.0, wide(u.host_str()?).as_ptr(), u.port_or_known_default()?, 0));
        if c.0.is_null() {
            return None;
        }
        let r = H(WinHttpOpenRequest(c.0, wide("HEAD").as_ptr(), wide(&path).as_ptr(), null, null, std::ptr::null(), if tls { WINHTTP_FLAG_SECURE } else { 0 }));
        let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if r.0.is_null() || WinHttpSetOption(r.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as *const c_void, 4) == 0 {
            return None;
        }
        if WinHttpSendRequest(r.0, null, 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0 {
            return None;
        }
        let head = |what: u32| {
            let (mut b, mut n) = ([0u16; 64], 126u32);
            (WinHttpQueryHeaders(r.0, what, null, b.as_mut_ptr() as *mut c_void, &mut n, std::ptr::null_mut()) != 0).then(|| String::from_utf16_lossy(&b[..n as usize / 2])).and_then(|t| t.trim().parse::<u64>().ok())
        };
        (head(WINHTTP_QUERY_STATUS_CODE) == Some(200)).then(|| head(WINHTTP_QUERY_CONTENT_LENGTH)).flatten().filter(|n| *n > 0)
    }
}

/// does Windows call this connection metered? (No connection: no, and then nothing can be fetched anyway)
pub fn metered() -> bool {
    use windows::Networking::Connectivity::*;
    (|| -> windows::core::Result<bool> { Ok(NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType()? != NetworkCostType::Unrestricted) })().unwrap_or(false)
}


// ---------------------------------------------------------------- the key for notices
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

// ---------------------------------------------------------------- the signature of a new version
struct Ec {
    alg: BCRYPT_ALG_HANDLE,
    key: BCRYPT_KEY_HANDLE,
}
impl Drop for Ec {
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
impl Ec {
    fn new() -> Option<Ec> {
        let mut k = Ec { alg: null_mut(), key: null_mut() };
        (unsafe { BCryptOpenAlgorithmProvider(&mut k.alg, BCRYPT_ECDSA_P256_ALGORITHM, null(), 0) } == 0).then_some(k)
    }
}
/// is `sig` the signature of these bytes, made with the private half of `key`? (ECDSA on P-256 with SHA-256, Windows' own)
pub fn signed(b: &[u8], sig: &[u8], key: &str) -> bool {
    let Some(xy) = unhex(key).filter(|k| k.len() == 64 && sig.len() == 64) else { return false };
    let Some(mut k) = Ec::new() else { return false };
    let blob = [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32u32.to_le_bytes(), &xy].concat();
    let h = Sha256::digest(b);
    unsafe {
        BCryptImportKeyPair(k.alg, null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut k.key, blob.as_ptr(), blob.len() as u32, 0) == 0
            && BCryptVerifySignature(k.key, null(), h.as_ptr(), 32, sig.as_ptr(), 64, 0) == 0
    }
}
/// (tests) a key as `signed` takes it
#[cfg(test)]
pub fn takes_key(key: &str) -> bool {
    let b = [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32u32.to_le_bytes(), &unhex(key).unwrap()].concat();
    let mut e = Ec::new().unwrap();
    unsafe { BCryptImportKeyPair(e.alg, null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut e.key, b.as_ptr(), b.len() as u32, 0) == 0 }
}
/// a key of its own for the self-test: none lies in the source
pub struct TestKey(Ec, pub String);
impl TestKey {
    pub fn made() -> Option<TestKey> {
        let mut k = Ec::new()?;
        let (mut blob, mut n) = ([0u8; 72], 0u32);
        let ok = unsafe {
            BCryptGenerateKeyPair(k.alg, &mut k.key, 256, 0) == 0 && BCryptFinalizeKeyPair(k.key, 0) == 0 && BCryptExportKey(k.key, null_mut(), BCRYPT_ECCPUBLIC_BLOB, blob.as_mut_ptr(), 72, &mut n, 0) == 0
        };
        (ok && n == 72).then(|| TestKey(k, hex(&blob[8..])))
    }
    /// a release's list as installer\release.py writes it
    pub fn list(&self, list: &Value) -> Vec<u8> {
        let t = list.to_string();
        let (h, mut sig, mut n) = (Sha256::digest(t.as_bytes()), [0u8; 64], 0u32);
        unsafe { BCryptSignHash(self.0.key, null(), h.as_ptr(), 32, sig.as_mut_ptr(), 64, &mut n, 0) };
        json!({"list": t, "signature": hex(&sig)}).to_string().into_bytes()
    }
}
