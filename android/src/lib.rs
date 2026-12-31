// Vabrik on the owner's phone. A controller for the owner's PC, not a compute
// node: it pairs with the PC's My PCs code (odlink: SPAKE2 -> Noise XXpsk3, keys pinned), then talks to it over a Noise XX
// link only. It opens on a message box: write and send, and a chat begins (compose.rs). Around it: the start and the menu (home.rs),
// a chat (chat.rs, talk.rs, rich.rs, pics.rs), a project's pages, changes, team and plan (work.rs), what waits for the owner, the
// board, the timeline and the PC (views.rs). The same code runs in a phone-sized window on the PC (src\main.rs), for the walk
// with a test PC (shots.rs) and for the show-room, every screen with made-up content and no PC (show.rs).
mod app;
#[cfg(any(target_os = "android", test))]
mod cutoff;
mod doing;
#[cfg(target_os = "android")]
mod droid;
mod flick;
pub mod flame;
pub mod flow;
pub mod follow;
pub mod ink;
pub mod lines;
pub mod plain;
#[cfg(target_os = "android")]
mod google;
#[cfg(target_os = "android")]
mod ime;
#[cfg(target_os = "android")]
mod jvm;
#[cfg(all(target_os = "android", feature = "lab"))]
mod lab;
mod net;
mod part;
mod platform;
pub mod push;
pub mod rich;
pub mod steps;
mod sound;
/// the PC app's own file: what is read out of an answer, sentence by sentence
#[path = "../../src/voice/text.rs"]
#[allow(dead_code)]
mod spoken;
mod store;
mod talk;
mod theme;
/// the PC app's own file: palettes, textures, the logo
#[path = "../../src/ui/palette.rs"]
#[allow(dead_code)]
mod palette;
mod typing;
#[cfg(target_os = "android")]
mod viewer;
#[cfg(any(target_os = "android", test))]
mod worn;
pub mod zoom;

pub use app::{PhoneApp, Shots};
pub use app::fit::{APP_FILE, Fit, VERSION, fit};
pub use theme::{CODE, CODE_SLANTED, LETTERS, WEIGHT};
pub use platform::Platform;
#[cfg(not(target_os = "android"))]
pub use platform::{Keeper, Pager, Picker};
/// how the window is to be drawn (the PC's program says it, src/ui/again.rs)
#[cfg(not(target_os = "android"))]
pub type Tune = fn(&mut eframe::NativeOptions);

/// Android entry point (NativeActivity, `android.app.lib_name` = vabrik_phone)
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let plat = Platform::android(app.clone());
    let opts = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let _ = eframe::run_native(
        "Vabrik",
        opts,
        Box::new(move |cc| {
            theme::setup(&cc.egui_ctx, false);
            plat.attach(&cc.egui_ctx);
            let p = plat.clone();
            let _ = rich::EMOJI.set(Box::new(move |e, px| p.emoji(e, px).map(|(w, h, l)| eframe::egui::ColorImage::from_rgba_unmultiplied([w, h], &l))));
            #[cfg(feature = "lab")]
            return Ok(Box::new(lab::Lab::new(plat, &cc.egui_ctx)));
            #[cfg(not(feature = "lab"))]
            Ok(Box::new(PhoneApp::new(cc.egui_ctx.clone(), plat, None)))
        }),
    );
}

/// this PC as a controller of another PC's desk (Vabrik starts itself with --control for it): the same client as the phone's, in
/// a window with room for the lists beside the page. `state` keeps this PC's own key for it and the PCs it is paired with.
#[cfg(not(target_os = "android"))]
/// `pick`: Windows' own window for choosing files, `page`: the window without a network for pages, `keep`: where files of the other
/// PC go; this crate has none of them
pub fn controller_main(state: std::path::PathBuf, name: &str, shots: Option<Shots>, pick: platform::Picker, page: platform::Pager, keep: platform::Keeper, tune: Tune) -> i32 {
    let mut plat = Platform::desktop(state.clone());
    plat.pc = true;
    plat.picker = Some(pick);
    plat.pager = Some(page);
    plat.keeper = Some(keep);
    if !state.join("settings.json").exists() {
        store::Store::new(state).set_name(name);
    }
    run(plat, shots, "Vabrik: another PC's desk", [1180.0, 800.0], None, tune)
}

/// `--pick "<file>;<file>"`: what the picker answers in the simulator and in the tests, which have none of their own
#[cfg(not(target_os = "android"))]
pub fn stand_in_picker(list: &str) -> platform::Picker {
    let l: Vec<std::path::PathBuf> = list.split(';').filter(|p| !p.is_empty()).map(Into::into).collect();
    std::sync::Arc::new(move || l.clone())
}

/// the phone simulator: `vabrik-phone.exe [--state <dir>] [--pick <files>] [--shots <dir> --addr <host:port> --code <code>]`;
/// `--show <dir>`: every screen with made-up content, no PC (show.rs)
#[cfg(not(target_os = "android"))]
pub fn desktop_main(args: &[String]) -> i32 {
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let state = get("--state").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("phone-state"))).unwrap_or_else(|| std::path::PathBuf::from("phone-state"))
    });
    let shots = get("--show").map(|dir| Shots::show(dir.into())).or(get("--shots").map(|dir| Shots::new(std::path::PathBuf::from(dir), get("--addr").unwrap_or_default(), get("--code").unwrap_or_default())));
    let w: f32 = get("--width").and_then(|x| x.parse().ok()).unwrap_or(412.0);
    let h: f32 = get("--height").and_then(|x| x.parse().ok()).unwrap_or(915.0);
    let mut plat = Platform::desktop(state);
    plat.picker = get("--pick").map(|l| stand_in_picker(&l));
    let look = get("--look").map(|p| palette::Look::from_json(&serde_json::json!({"palette": p, "light": args.iter().any(|a| a == "--light")})));
    run(plat, shots, "Vabrik phone (simulator)", [w, h], look, |_| {})
}
#[cfg(not(target_os = "android"))]
fn run(plat: Platform, shots: Option<Shots>, title: &str, size: [f32; 2], look: Option<palette::Look>, tune: Tune) -> i32 {
    let mut opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([360.0, 480.0]).with_resizable(true),
        ..Default::default()
    };
    tune(&mut opts);
    let done = shots.as_ref().map(|s| s.result.clone());
    let r = eframe::run_native(
        title,
        opts,
        Box::new(move |cc| {
            theme::setup(&cc.egui_ctx, true);
            let app = PhoneApp::new(cc.egui_ctx.clone(), plat, shots);
            // the show-room in another look: `--look kyoto-dusk`, or `--look fuji-morning --light`
            if let Some(l) = look {
                theme::wear(&cc.egui_ctx, l);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = r {
        eprintln!("window error: {}", e);
        return 1;
    }
    match done.map(|d| d.lock().unwrap_or_else(|e| e.into_inner()).clone()) {
        Some(Some(Ok(n))) => {
            println!("shots: {} saved", n);
            0
        }
        Some(Some(Err(e))) => {
            eprintln!("shots failed: {}", e);
            1
        }
        Some(None) => {
            eprintln!("shots did not finish");
            1
        }
        None => 0,
    }
}
