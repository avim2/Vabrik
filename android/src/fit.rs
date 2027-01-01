// Does this app fit the Vabrik of the PC? Both are made from one source, so each PC knows the one version of the app that belongs to it
// and says it in its first line ("app"); the phone says its own ("hello"). When they differ, the phone's first page says so in one row, and the
// page of the PC has what helps: the newer app out of the PC's own folder, saved among the phone's Downloads like any other file. Installing
// it is Android's own step: this app has no right to install anything, and asks for none.
use super::*;
use crate::talk::Att;
use crate::theme::*;
use egui::Ui;

/// this app's version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// the app's own file among those a device may ask a PC for ("file"): this and its version
pub const APP_FILE: &str = "phone-app-";

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fit {
    #[default]
    Same,
    /// the app is older than it should be
    Old,
    /// the PC is the older one
    New,
}
/// an app of this version beside the one that belongs to the PC. (A PC that says none is from before 0.11.0)
pub fn fit(app: &str, wants: &str) -> Fit {
    let n = |v: &str| -> Vec<u32> { (0..3).map(|i| v.split('.').nth(i).and_then(|x| x.parse().ok()).unwrap_or(0)).collect() };
    match n(app).cmp(&n(wants)) {
        std::cmp::Ordering::Less => Fit::Old,
        std::cmp::Ordering::Equal => Fit::Same,
        std::cmp::Ordering::Greater => Fit::New,
    }
}
/// what the open PC said about the app
#[derive(Clone, Default, Debug)]
pub(super) struct AppFit {
    pub fit: Fit,
    pub wants: String,
    /// how large the file is, when that PC has it
    pub bytes: Option<u64>,
}
impl AppFit {
    pub fn of(v: &Value) -> AppFit {
        let wants = s(v, "version").to_string();
        AppFit { fit: fit(VERSION, &wants), bytes: v["bytes"].as_u64().filter(|n| *n > 0), wants }
    }
}

impl PhoneApp {
    /// the PC said which app belongs to it; it hears which one this is. (A PC that controls another one is the PC program itself: no phone app)
    pub(super) fn on_app(&mut self, v: &Value) {
        if !self.plat.pc {
            self.app_fit = AppFit::of(v);
            self.net.call("hello", "hello", json!({"app": VERSION}));
        }
    }
    /// one row on the first page while the app is older than it should be
    pub(super) fn fit_row(&mut self, ui: &mut Ui) {
        // (only where it can be had: the PC may not have its file)
        let say = if self.app_fit.bytes.is_some() { "A new version of this app is ready" } else { "This app is older than Vabrik on your PC" };
        if self.app_fit.fit == Fit::Old && soft(ui, Some(Ic::Up), say, "", ACCENT()).clicked() {
            self.go(Screen::Pc);
        }
    }
    /// on the page of the PC: which version this is, and what to do when it is not the right one
    pub(super) fn fit_card(&mut self, ui: &mut Ui) {
        if self.plat.pc {
            return;
        }
        let f = self.app_fit.clone();
        let up = matches!(self.conn, Conn::Up { .. });
        heading(ui, "This app");
        match f.fit {
            _ if !up => {
                muted(ui, format!("Version {}.", VERSION), 13.5);
            }
            Fit::Same => {
                muted(ui, format!("Version {}, the right one for this PC.", VERSION), 13.5);
            }
            Fit::New => {
                muted(ui, format!("Version {}, newer than Vabrik on {}. Update Vabrik there.", VERSION, self.pc_name()), 13.5);
            }
            Fit::Old => {
                muted(ui, format!("This is version {}. {} goes with version {}.", VERSION, self.pc_name(), f.wants), 13.5);
                match f.bytes {
                    Some(bytes) => {
                        let a = Att { id: format!("{}{}", APP_FILE, f.wants), name: format!("Vabrik {}.apk", f.wants), kind: "file".into(), bytes, pic: false, size: (0, 0), secs: None, when: 0 };
                        let w = ui.available_width();
                        self.file_card(ui, "", false, &a, w);
                        muted(ui, "Save it, press Show, and open it there. Android puts it over this one; your PCs and settings stay.", 13.5);
                    }
                    None => {
                        muted(ui, "Its file is not on that PC. Get it where you got this app.", 13.5);
                    }
                }
            }
        }
        ui.add_space(GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn which_of_the_two_is_older() {
        for (a, b, f) in [("0.11.0", "0.11.0", Fit::Same), ("0.9.0", "0.11.0", Fit::Old), ("0.11.0", "0.9.0", Fit::New), ("0.11.0", "0.11.1", Fit::Old), ("1.0.0", "0.99.9", Fit::New), ("0.11.0", "", Fit::New), ("", "0.11.0", Fit::Old)] {
            assert_eq!(fit(a, b), f, "{} for {}", a, b);
        }
        // a PC from before says nothing: it is the older one
        assert_eq!(AppFit::of(&Value::Null).fit, Fit::New);
        let f = AppFit::of(&json!({"version": VERSION, "bytes": 5}));
        assert_eq!((f.fit, f.bytes), (Fit::Same, Some(5)));
        assert_eq!(AppFit::of(&json!({"version": "99.0.0", "bytes": 0})).bytes, None);
    }
}
