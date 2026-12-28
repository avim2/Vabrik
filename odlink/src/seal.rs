// A small message that goes through somebody else's hands: Google's push service carries a notice from the PC to the phone and must
// not be able to read it. One key for each pair of a PC and a phone, made by the PC and sent over their own encrypted link only.
// The cipher is the one the link itself uses (ChaCha20-Poly1305 of snow), so there is no second one to look after.
//
// Every sealed message has the same length: how long the words are is nobody's business either. What is sent is two texts of hex,
// "n" (a number used once) and "c" (the sealed message). That they came again, or late, only the message itself can tell.
use serde_json::Value;
use snow::params::CipherChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::Cipher;

/// what a message can hold, with two bytes for its length. (As hex, with its tag, that is 3104 letters; the push service takes 4096)
pub const ROOM: usize = 1536;
const TAG: usize = 16;
/// a sealed message of another kind, should there ever be one, does not pass for this one
const KIND: &[u8] = b"open-desk notice 1";

fn cipher(key: &[u8]) -> Result<Box<dyn Cipher>, String> {
    let k: &[u8; 32] = key.try_into().map_err(|_| "a key has 32 bytes")?;
    let mut c = DefaultResolver.resolve_cipher(&CipherChoice::ChaChaPoly).ok_or("no cipher")?;
    c.set(k);
    Ok(c)
}
pub fn new_key() -> Vec<u8> {
    let mut b = vec![0u8; 32];
    getrandom::fill(&mut b).expect("random bytes");
    b
}
/// (n, c)
pub fn seal(key: &[u8], v: &Value) -> Result<(String, String), String> {
    let t = v.to_string();
    if t.len() > ROOM - 2 {
        return Err(format!("the message is too long ({} bytes)", t.len()));
    }
    let mut plain = vec![0u8; ROOM];
    plain[..2].copy_from_slice(&(t.len() as u16).to_le_bytes());
    plain[2..2 + t.len()].copy_from_slice(t.as_bytes());
    let mut n = [0u8; 8];
    getrandom::fill(&mut n).map_err(|e| e.to_string())?;
    let mut out = vec![0u8; ROOM + TAG];
    cipher(key)?.encrypt(u64::from_le_bytes(n), KIND, &plain, &mut out);
    Ok((crate::hex(&n), crate::hex(&out)))
}
/// what was sealed with this key. An error says no more than that it was not
pub fn open(key: &[u8], n: &str, c: &str) -> Result<Value, String> {
    let bad = || "this message was not sealed for this device".to_string();
    let n: [u8; 8] = crate::unhex(n).and_then(|n| n.try_into().ok()).ok_or_else(bad)?;
    let c = crate::unhex(c).filter(|c| c.len() == ROOM + TAG).ok_or_else(bad)?;
    let mut plain = vec![0u8; ROOM + TAG];
    cipher(key)?.decrypt(u64::from_le_bytes(n), KIND, &c, &mut plain).map_err(|_| bad())?;
    let len = u16::from_le_bytes([plain[0], plain[1]]) as usize;
    plain.get(2..2 + len).and_then(|t| serde_json::from_slice(t).ok()).ok_or_else(bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_right_key_opens_it_and_nothing_can_be_changed() {
        let (key, other) = (new_key(), new_key());
        let v = json!({"id": 1_798_200_000_123u64, "k": "answered", "sid": "s-1", "about": "Gr\u{fc}\u{df}e \u{1F389}", "failed": false});
        let (n, c) = seal(&key, &v).unwrap();
        assert_eq!(open(&key, &n, &c).unwrap(), v);
        assert!(open(&other, &n, &c).is_err() && open(&key[..31], &n, &c).is_err());
        // one letter of it, its number, a part of it, nothing
        let turn = |t: &str, i: usize| t.char_indices().map(|(k, x)| if k == i { if x == '0' { '1' } else { '0' } } else { x }).collect::<String>();
        for i in [0, 700, c.len() - 1] {
            assert!(open(&key, &n, &turn(&c, i)).is_err());
        }
        assert!(open(&key, &turn(&n, 3), &c).is_err());
        for (n, c) in [(n.as_str(), &c[..c.len() - 2]), ("", &c), (&n, ""), ("zz", "zz"), (&n, "\u{fc}\u{fc}")] {
            assert!(open(&key, n, c).is_err());
        }
    }
    #[test]
    fn nothing_shows_from_outside() {
        let key = new_key();
        let (a, b) = (json!({"about": ""}), json!({"about": "x".repeat(1000)}));
        let (x, y, z) = (seal(&key, &a).unwrap(), seal(&key, &b).unwrap(), seal(&key, &a).unwrap());
        // one length for all, and the same words look different each time
        assert!(x.1.len() == y.1.len() && x.1.len() + x.0.len() < 3400 && x.0 != z.0 && x.1 != z.1);
        assert!(seal(&key, &json!({"about": "x".repeat(ROOM)})).is_err());
        // the longest one the PC makes: three times 80 letters of four bytes, and the names
        let l = "\u{1F389}".repeat(80);
        let id = "0123456789abcdef".repeat(3);
        let v = json!({"id": 1_798_200_000_123u64, "at": 1_798_200_000_123u64, "k": "escalation", "sid": id, "reqId": id, "about": l, "failed": false, "who": l, "what": l, "eid": id, "pid": id});
        assert!(seal(&key, &v).is_ok(), "{}", v.to_string().len());
    }
}
