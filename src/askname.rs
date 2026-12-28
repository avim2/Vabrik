// Where the program for a terminal (cli) finds a running Vabrik: a pipe of this PC whose name is worked out from Vabrik's own folder.
// Both programs include this file.
pub fn pipe_name(state: &std::path::Path) -> String {
    let t = state.to_string_lossy().replace('/', "\\").to_lowercase();
    let h = t.trim_end_matches('\\').bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("\\\\.\\pipe\\vabrik-{:016x}", h)
}
