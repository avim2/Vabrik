// Where the program for a terminal (cli) finds a running Vabrik: a pipe of this PC whose name is worked out from Vabrik's own folder; on Linux a
// socket in that folder. Both programs include this file.
#[cfg(windows)]
pub fn pipe_name(state: &std::path::Path) -> String {
    let t = state.to_string_lossy().replace('/', "\\").to_lowercase();
    format!("\\\\.\\pipe\\vabrik-{:016x}", number(t.trim_end_matches('\\')))
}
fn number(t: &str) -> u64 {
    t.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
/// (a socket's place may have 107 letters at most: from a folder further down it lies in this account's own one for such things)
#[cfg(unix)]
pub fn pipe_name(state: &std::path::Path) -> String {
    let t = state.to_string_lossy();
    let t = t.trim_end_matches('/');
    let own = format!("{}/door/ask", t);
    if own.len() <= 100 {
        return own;
    }
    let run = std::env::var("XDG_RUNTIME_DIR").ok().filter(|d| d.starts_with('/') && d.len() < 60);
    match run.or_else(|| std::env::var("HOME").ok().filter(|h| h.len() < 70).map(|h| format!("{}/.cache", h))) {
        Some(d) => format!("{}/vabrik-{:016x}/ask", d, number(t)),
        None => own,
    }
}
