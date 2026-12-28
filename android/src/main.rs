// The phone simulator: the phone app in a phone-sized window on the PC (tests, screenshots). Android starts the library's
// android_main instead.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(vabrik_phone::desktop_main(&args));
}

#[cfg(target_os = "android")]
fn main() {}
