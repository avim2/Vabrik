// Where Vabrik meets the system it runs on: a file for each, with the same functions in it.
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod win_apps;
#[cfg(windows)]
mod win_net;
#[cfg(windows)]
mod win_room;
#[cfg(windows)]
mod win_try;
#[cfg(windows)]
pub use {win::*, win_apps::*, win_net::*, win_room::*, win_try::*};
#[cfg(unix)]
mod linux;
#[cfg(unix)]
mod linux_apps;
#[cfg(unix)]
mod linux_math;
#[cfg(unix)]
mod linux_net;
#[cfg(unix)]
mod linux_room;
#[cfg(unix)]
mod linux_try;
#[cfg(unix)]
pub use {linux::*, linux_apps::*, linux_net::*, linux_room::*, linux_try::*};

/// the button that shows a file where it lies
pub const SHOW: &str = says("Show in Explorer", "Show in the file manager");
/// a sentence that names the system: how it reads on Windows, and how on Linux
pub const fn says(windows: &'static str, linux: &'static str) -> &'static str {
    if cfg!(windows) { windows } else { linux }
}
