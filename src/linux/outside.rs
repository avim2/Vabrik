// What the owner sees of Vabrik while another window is in front, on Linux: how much waits, in the window's title, and a notice of the desktop's own
// (notify-send). A click on it opens the page where the desktop supports that (../ui/outside.rs does it through Windows).
use std::process::{Command, Stdio};

/// (the window library asks for no owner here)
pub fn front_window() -> isize {
    0
}
pub fn open_window() -> isize {
    0
}
pub fn covered_by() -> Option<String> {
    None
}
/// Vabrik is already open on these records: a desktop lets no program push another one's window to the front
pub fn show_open_window() -> bool {
    false
}
/// why no window opens
pub fn tell(text: &str) {
    show("Vabrik", text);
}
/// one notice; true = it was clicked. Within 20 seconds, as on Windows
pub fn show(title: &str, text: &str) -> bool {
    let mut c = Command::new("notify-send");
    c.args(["--app-name=Vabrik", "--icon=vabrik", "--expire-time=20000", "--action=default=Open", "--", title, text]);
    c.stdin(Stdio::null()).stderr(Stdio::null());
    crate::os::quiet(&mut c, false);
    c.output().is_ok_and(|o| o.stdout.starts_with(b"default"))
}
