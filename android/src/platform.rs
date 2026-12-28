// What differs between the phone and the simulator, and what the app's screens ask of the phone: where the app keeps its files,
// text fields the keyboard can work with, choosing files and photos, the clipboard, sharing, opening a page or an address, emoji,
// notices. The screens call only what is here; how Android does it stands in the files beside this one:
//   typing.rs, ime.rs   the text field behind each drawn one (suggestions, corrections, swiping, dictation)
//   droid.rs            pickers, camera, clipboard, share, emoji, notices
//   viewer.rs, cutoff.rs  pages made by models, in a process without the internet
//   jvm.rs              calls into Java
// The app has no Java of its own but a few classes without code (pack\src\dex.rs), whose methods are Rust.
//
// Files: on Android the system's own picker (ACTION_OPEN_DOCUMENT) lists every place the phone knows and hands over just the
// files that were tapped, so the app has no permission to read storage; the photo picker does the same for photos. A PC has
// Windows' Open window instead (handed in by Vabrik), the simulator a list of files (--pick).
//
// Notifications: a new card or escalation raises an in-app banner while the app is on the screen, and a system
// notification on Android while it is in the background (channel "Vabrik", posted through JNI from the link's own
// thread; Android 13+ asks for the notification permission once). Each has a name (bell.rs), under which it is taken away again
// when its thing is done, and which comes back when it is tapped. That works for as long as Android lets the app run
// there. Notifications after that, or with the app closed, would need a foreground service holding the link, or a push
// from the relay.
use crate::push;
use crate::typing::Typing;
pub use crate::typing::Kind;
#[cfg(target_os = "android")]
use crate::{droid, ime, viewer};
use eframe::egui;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// a file the owner chose, open for reading
pub struct Picked {
    pub name: String,
    /// how much it is, when that is known
    pub bytes: Option<u64>,
    pub file: std::fs::File,
}
/// chosen files, each with what it is for
pub(crate) type Found = Vec<(String, Result<Picked, String>)>;
/// asks the owner for files (not on the UI thread); none when they changed their mind
pub type Picker = Arc<dyn Fn() -> Vec<PathBuf> + Send + Sync>;
/// where a PC keeps files from another PC, and what shows one of them there
#[derive(Clone)]
pub struct Keeper {
    pub dir: PathBuf,
    pub show: Shower,
}
pub type Shower = Arc<dyn Fn(&std::path::Path) -> Result<(), String> + Send + Sync>;
pub const NO_ROOM: &str = "There is no room for it here.";
/// a saved file that is no longer where it was put
pub const GONE: &str = "It is not where it was saved any more. Save it once more.";
/// shows a page (its title, the whole wrapped page) in a window without a network
pub type Pager = Arc<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;
/// (an app for Android)
pub fn is_app(name: &str) -> bool {
    name.to_lowercase().ends_with(".apk")
}
#[cfg(not(target_os = "android"))]
pub fn open(p: &std::path::Path) -> Result<Picked, String> {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned());
    if p.is_dir() {
        return Err(format!("{} is a folder. Attach the files in it.", name));
    }
    let file = std::fs::File::open(p).map_err(|e| format!("{} could not be opened: {}", name, e))?;
    Ok(Picked { name, bytes: file.metadata().ok().map(|m| m.len()), file })
}

#[derive(Clone)]
pub struct Platform {
    pub data: PathBuf,
    pub sim: bool,
    /// this is a PC controlling another PC's desk, not a phone
    pub pc: bool,
    pub picker: Option<Picker>,
    /// what opens pages on a PC (Android has its own)
    pub pager: Option<Pager>,
    /// (a phone has its Downloads)
    pub keeper: Option<Keeper>,
    found: Arc<Mutex<Found>>,
    /// Android shows no notices of this app, and when that was looked at
    muted: Arc<Mutex<(bool, Option<std::time::Instant>)>>,
    typing: Typing,
    notes: Arc<Mutex<Notes>>,
    /// what can bring a notice while Android has put the app to sleep (push.rs): Google's push service, on a phone
    pub google: Option<Arc<dyn push::Phone>>,
    /// (the tests speak into the phone, and hear what it plays) what the microphone will have heard, and what was played
    #[cfg(not(target_os = "android"))]
    pub voice: Arc<Mutex<(Option<Vec<u8>>, Vec<Vec<u8>>)>>,
    /// what Android is to do with them, one after the other
    #[cfg(target_os = "android")]
    bell: std::sync::mpsc::Sender<droid::Bell>,
    /// (the tests play the phone) put away; the notice that was tapped
    #[cfg(not(target_os = "android"))]
    away: Arc<Mutex<(bool, Option<String>)>>,
    #[cfg(target_os = "android")]
    app: winit::platform::android::activity::AndroidApp,
}
/// the notices of this app, by name: those that hang (or did: the owner may have wiped one away), and those that wait a moment to
/// see whether the owner puts the phone away, with their words
#[derive(Default)]
struct Notes {
    up: BTreeSet<String>,
    late: HashMap<String, (String, String)>,
}

impl Platform {
    /// what to call this device
    pub fn this(&self) -> &'static str {
        if self.pc { "PC" } else { "phone" }
    }
    #[cfg(not(target_os = "android"))]
    pub fn desktop(data: PathBuf) -> Platform {
        Platform { data, sim: true, pc: false, picker: None, pager: None, keeper: None, found: Default::default(), muted: Default::default(), typing: Default::default(), notes: Default::default(), google: None, away: Default::default(), voice: Default::default() }
    }
    #[cfg(target_os = "android")]
    pub fn android(app: winit::platform::android::activity::AndroidApp) -> Platform {
        let data = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp/vabrik"));
        viewer::clean(&data);
        let typing = ime::start(&app);
        let (bell, rings) = std::sync::mpsc::channel();
        let p = Platform { data, sim: false, pc: false, picker: None, pager: None, keeper: None, found: Default::default(), muted: Default::default(), typing, notes: Default::default(), google: Some(Arc::new(crate::google::Play { app: app.clone() })), bell, app };
        let (a, notes) = (p.app.clone(), p.notes.clone());
        std::thread::spawn(move || {
            // (those from before the app was closed)
            if let Ok(l) = droid::hanging(&a) {
                notes.lock().unwrap_or_else(|e| e.into_inner()).up.extend(l);
            }
            while let Ok(b) = rings.recv() {
                let _ = droid::ring(&a, b);
            }
        });
        let a = p.app.clone();
        std::thread::spawn(move || droid::tidy(&a));
        p
    }
    /// once, when there is a window and before the first picture: text fields go the phone's way from then on
    pub fn attach(&self, ctx: &egui::Context) {
        self.typing.attach(ctx);
        #[cfg(target_os = "android")]
        {
            let c = ctx.clone();
            droid::tapped_wakes(move || c.request_repaint());
        }
    }

    // ---------------------------------------------------------------- writing
    /// Draw a text field so that the phone's keyboard works with it as with any app's: it suggests, corrects, swipes and
    /// dictates. `draw` draws it, with this `id`:
    ///     let id = egui::Id::unique("composer");
    ///     plat.text_field(ui, id, &mut self.composer, Kind::Message, |ui, t| ui.add(TextEdit::multiline(t).id(id)));
    /// The app may change the text at any time (clear it, put something in). In a field of one line the keyboard's own key
    /// (Done, Search) arrives as the Enter key: `r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))`.
    /// The keyboard comes when the field gets the focus, also by `request_focus`, and goes when it loses it. A press on a button
    /// takes the focus away; where the owner writes on after it (Send), ask for it again in the same picture, and the keyboard
    /// does not move: `ui.memory_mut(|m| m.request_focus(id))`. On a PC this only draws.
    pub fn text_field(&self, ui: &mut egui::Ui, id: egui::Id, text: &mut String, kind: Kind, draw: impl FnOnce(&mut egui::Ui, &mut String) -> egui::Response) -> egui::Response {
        self.typing.field(ui, id, text, kind, draw)
    }
    /// show or hide the keyboard of the field that is written in (it keeps the focus)
    pub fn keyboard(&self, show: bool) {
        self.typing.keyboard(show);
    }

    // ---------------------------------------------------------------- files and photos
    /// let the owner choose files for `place`; they come with `picked`, and `wake` says when
    pub fn pick(&self, place: &str, wake: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.ask(droid::Ask::Files, place, wake)
        }
        #[cfg(not(target_os = "android"))]
        {
            let ask = self.picker.clone().ok_or("This simulator has no file picker: start it with --pick \"<file>;<file>\".")?;
            let (place, found) = (place.to_string(), self.found.clone());
            std::thread::spawn(move || {
                let l: Found = ask().iter().map(|p| (place.clone(), open(p))).collect();
                found.lock().unwrap_or_else(|e| e.into_inner()).extend(l);
                wake();
            });
            Ok(())
        }
    }
    /// as `pick`, with the phone's photo picker: photos and films, the newest first
    pub fn pick_photos(&self, place: &str, wake: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.ask(droid::Ask::Photos, place, wake)
        }
        #[cfg(not(target_os = "android"))]
        {
            self.pick(place, wake)
        }
    }
    /// as `pick`, with a photo the owner takes now, in the phone's own camera app. It does not stay among the phone's pictures
    pub fn take_photo(&self, place: &str, wake: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            // (before that an app needs the permission to write among the phone's files)
            if crate::jvm::sdk() < 29 {
                return Err("Take the photo with the camera app first, then choose it under Photos.".into());
            }
            self.ask(droid::Ask::Camera, place, wake)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (place, wake);
            Err(format!("This {} takes no photos.", self.this()))
        }
    }
    /// whether `take_photo` can work here
    pub fn has_camera(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            crate::jvm::sdk() >= 29
        }
        #[cfg(not(target_os = "android"))]
        {
            false
        }
    }
    #[cfg(target_os = "android")]
    fn ask(&self, what: droid::Ask, place: &str, wake: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        *droid::ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some((place.to_string(), self.found.clone(), Arc::new(wake)));
        let app = self.app.clone();
        std::thread::spawn(move || {
            if droid::pick(&app, what).is_err() {
                droid::answer(Err(droid::NO_PICKER.into()));
            }
        });
        Ok(())
    }
    // ---------------------------------------------------------------- the microphone and the speaker
    /// whether the owner can speak into this device (a PC that controls another one has the voice of its own window)
    pub fn has_mic(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            true
        }
        #[cfg(not(target_os = "android"))]
        {
            self.voice.lock().unwrap_or_else(|e| e.into_inner()).0.is_some()
        }
    }
    pub fn listen(&self, wake: impl Fn() + Send + 'static) -> Result<crate::sound::Mic, String> {
        #[cfg(target_os = "android")]
        {
            Ok(crate::sound::droid::record(&self.app, wake))
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = wake;
            let v = self.voice.lock().unwrap_or_else(|e| e.into_inner()).0.clone().ok_or("This device has no microphone.")?;
            let m = crate::sound::Mic::default();
            m.tape().on = true;
            for b in v.chunks(crate::sound::RATE / 5) {
                m.tape().add(b);
            }
            Ok(m)
        }
    }
    /// play this after what is being played
    pub fn sound(&self, to: &crate::sound::Speaker, pcm: Vec<u8>, rate: u32, wake: impl Fn() + Send + 'static) {
        #[cfg(target_os = "android")]
        {
            to.q().next.push_back((pcm, rate));
            crate::sound::droid::play(&self.app, to, wake);
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (to, rate, wake);
            self.voice.lock().unwrap_or_else(|e| e.into_inner()).1.push(pcm);
        }
    }
    /// what was chosen since the last time this was asked
    pub fn picked(&self) -> Found {
        #[cfg(target_os = "android")]
        if droid::LATE.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return vec![(String::new(), Err("Android closed the app while you chose the files. Attach them again.".into()))];
        }
        std::mem::take(&mut *self.found.lock().unwrap_or_else(|e| e.into_inner()))
    }

    // ---------------------------------------------------------------- the screen
    /// what the phone's bars and its keyboard cover at the top and the bottom, in pixels. While the keyboard moves this moves
    /// with it, and every step asks for a new picture: what stands above the keyboard needs no easing of its own
    pub fn insets(&self) -> (f32, f32) {
        #[cfg(target_os = "android")]
        {
            let b = ime::bars();
            if b.ok {
                return (b.top, b.bottom.max(b.keys));
            }
            let r = self.app.content_rect();
            if let Some(w) = self.app.native_window() {
                if r.bottom > r.top {
                    return (r.top.max(0) as f32, (w.height() - r.bottom).max(0) as f32);
                }
            }
        }
        (0.0, 0.0)
    }
    /// what is cut off at the left and the right (a phone turned on its side), in pixels
    pub fn sides(&self) -> (f32, f32) {
        #[cfg(target_os = "android")]
        {
            let b = ime::bars();
            return (b.left, b.right);
        }
        #[cfg(not(target_os = "android"))]
        (0.0, 0.0)
    }
    /// the phone's own signs at the top (the clock) and at the bottom: dark ones on a light look, and light ones on a dark look.
    /// Whoever changes the look says so here
    pub fn light_look(&self, light: bool) {
        #[cfg(target_os = "android")]
        crate::jvm::on_ui(&self.app, move |e, act| unsafe {
            let w = e.obj(act, "android/app/Activity.getWindow()Landroid/view/Window;", &[])?;
            crate::jvm::dark_signs(e, w, light)
        });
        #[cfg(not(target_os = "android"))]
        let _ = light;
    }
    /// whether the phone is told not to animate (its settings for accessibility)
    pub fn look_for_motion(&self) {
        #[cfg(target_os = "android")]
        crate::jvm::on_ui(&self.app, |e, _| unsafe {
            let on = e.s_yes("android/animation/ValueAnimator.areAnimatorsEnabled()Z", &[])?;
            crate::theme::STILL.store(!on, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        });
    }
    /// how high the keyboard stands: now, and when it has stopped moving (known as soon as it starts); in pixels, 0 without one
    pub fn keyboard_height(&self) -> (f32, f32) {
        #[cfg(target_os = "android")]
        {
            let b = ime::bars();
            return (b.keys, b.keys_end);
        }
        #[cfg(not(target_os = "android"))]
        (0.0, 0.0)
    }

    // ---------------------------------------------------------------- clipboard, sharing, pages, addresses
    /// put a text on the phone's clipboard. (What egui itself is asked to copy or to open comes here too: `wishes` in app.rs)
    pub fn copy(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            droid::copy(&self.app, text).map_err(|_| "This phone did not take it into its clipboard.".into())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = text;
            Err("On a PC the window copies by itself.".into())
        }
    }
    /// the text on the phone's clipboard. Only on the owner's press: Android shows them that the app read it. On a PC none: there
    /// egui pastes by itself
    pub fn paste(&self) -> Option<String> {
        #[cfg(target_os = "android")]
        {
            droid::paste(&self.app).ok().filter(|t| !t.is_empty())
        }
        #[cfg(not(target_os = "android"))]
        {
            None
        }
    }
    /// let the owner send a text to another app of the phone
    pub fn share(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            droid::share(&self.app, text).map_err(|_| "This phone did not open its list of apps.".into())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = text;
            Err("Sharing works on the phone.".into())
        }
    }
    // ---------------------------------------------------------------- files from the PC
    /// whether files can be put among this phone's own, and if not, why
    pub fn can_keep(&self) -> Result<(), String> {
        #[cfg(target_os = "android")]
        if crate::jvm::sdk() < 29 {
            // (before that an app needs the permission to write among the phone's files)
            return Err("Saving files needs Android 10 or later.".into());
        }
        Ok(())
    }
    /// put a file that is whole into Downloads, as `name`: where it is then, for the two below. It takes as long as a copy does
    pub fn keep(&self, from: &std::path::Path, name: &str) -> Result<String, String> {
        #[cfg(target_os = "android")]
        {
            droid::keep(&self.app, from, name)
        }
        #[cfg(not(target_os = "android"))]
        {
            let dir = self.keeper.as_ref().map(|k| k.dir.clone()).unwrap_or_else(|| self.data.join("Downloads"));
            let bad = |e: std::io::Error| if e.kind() == std::io::ErrorKind::StorageFull { NO_ROOM.to_string() } else { format!("It could not be saved in {}.", dir.display()) };
            std::fs::create_dir_all(&dir).map_err(bad)?;
            let (stem, ext) = name.rsplit_once('.').map(|(a, b)| (a, format!(".{}", b))).unwrap_or((name, String::new()));
            for n in 1..1000 {
                let to = dir.join(if n == 1 { name.to_string() } else { format!("{} ({}){}", stem, n, ext) });
                // (never over a file that is there)
                let mut f = match std::fs::File::create_new(&to) {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(bad(e)),
                };
                if let Err(e) = std::fs::File::open(from).and_then(|mut r| std::io::copy(&mut r, &mut f)) {
                    drop(f);
                    let _ = std::fs::remove_file(&to);
                    return Err(bad(e));
                }
                drop(f);
                // Windows is told that it came from elsewhere, so that it asks before such a program starts
                let _ = std::fs::write(format!("{}:Zone.Identifier", to.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
                return Ok(to.to_string_lossy().into());
            }
            Err("There are too many files of this name in Downloads.".into())
        }
    }
    /// open a saved file with the app of this phone that can, show an app file in its folder; on a PC, show where it is
    pub fn kept_open(&self, at: &str, name: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            droid::hand_on(&self.app, at, name, false)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = name;
            let p = std::path::Path::new(at);
            if !p.is_file() {
                return Err(GONE.into());
            }
            self.keeper.as_ref().map_or(Ok(()), |k| (k.show)(p))
        }
    }
    /// let the owner send a saved file to another app of the phone
    pub fn kept_share(&self, at: &str, name: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            droid::hand_on(&self.app, at, name, true)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (at, name);
            Err("Sharing works on the phone.".into())
        }
    }
    pub fn can_share(&self) -> bool {
        !self.pc
    }
    /// open an address in the owner's own browser: http and https, nothing else
    pub fn open_url(&self, url: &str) -> Result<(), String> {
        let url = web_address(url)?;
        #[cfg(target_os = "android")]
        {
            droid::open_url(&self.app, url).map_err(|_| "No app on this phone opens web pages.".into())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = url;
            Err("Addresses open in the browser on the phone only.".into())
        }
    }
    /// show an HTML page a model made (the whole page, as the PC wrapped it) in a window that is cut off from the internet
    pub fn open_page(&self, title: &str, html: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            viewer::open(&self.app, &self.data, title, html)
        }
        #[cfg(not(target_os = "android"))]
        {
            match &self.pager {
                Some(f) => f(title, html),
                None if self.sim => Ok(()),
                None => Err("This window opens no pages. Open it on the PC.".into()),
            }
        }
    }
    /// One emoji as the phone draws it, in colour: (width, height = `px`, its pixels: red green blue alpha, not multiplied with
    /// alpha). `cluster`: all signs that make one picture (a flag, a family). None: the phone has no picture of it, or this is a PC.
    /// Ask once for each emoji and size and keep it: it takes about a millisecond. May be called from any thread.
    pub fn emoji(&self, cluster: &str, px: u32) -> Option<(usize, usize, Vec<u8>)> {
        #[cfg(target_os = "android")]
        {
            droid::emoji(&self.app, cluster, px).ok()
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (cluster, px);
            None
        }
    }

    // ---------------------------------------------------------------- the background, notices
    /// Back on a first screen: the app goes to the background, as any other app does (it stays connected while it can)
    pub fn leave(&self) {
        #[cfg(target_os = "android")]
        {
            let app = self.app.clone();
            std::thread::spawn(move || droid::to_back(&app));
        }
    }
    /// the app is not on the screen (Android takes its window away then)
    pub fn in_back(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            self.app.native_window().is_none()
        }
        #[cfg(not(target_os = "android"))]
        {
            self.away.lock().unwrap_or_else(|e| e.into_inner()).0
        }
    }
    /// Android's own question whether the app may show notices
    pub fn ask_notices(&self) {
        #[cfg(target_os = "android")]
        {
            let app = self.app.clone();
            std::thread::spawn(move || droid::ask_permission(&app));
        }
    }
    /// Android shows no notices of this app (somebody said no, or tapped beside its question, and it asks only once). Looked at
    /// again every other second, because the owner may just have come back from Android's settings
    pub fn muted(&self) -> bool {
        let mut m = self.muted.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(target_os = "android")]
        if m.1.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            m.1 = Some(std::time::Instant::now());
            let (app, muted) = (self.app.clone(), self.muted.clone());
            std::thread::spawn(move || {
                if let Ok(on) = droid::notices_on(&app) {
                    muted.lock().unwrap_or_else(|e| e.into_inner()).0 = !on;
                }
            });
        }
        m.1.get_or_insert_with(std::time::Instant::now);
        m.0
    }
    /// (for the show-room and the tests)
    #[cfg(not(target_os = "android"))]
    pub fn mute(&self, off: bool) {
        self.muted.lock().unwrap().0 = off;
    }
    /// Android's own page where the notices of this app are switched on
    pub fn open_notices(&self) {
        #[cfg(target_os = "android")]
        {
            let app = self.app.clone();
            std::thread::spawn(move || droid::notices_page(&app));
        }
    }
    /// A system notification (Android); the simulator only shows the in-app banner. A new one takes the place of an older one of
    /// this name. (What Android is asked to do is asked under the lock: it comes there in the order it was meant.)
    pub fn notify(&self, name: &str, title: &str, text: &str) {
        self.hang(&mut self.notes(), name, title, text);
    }
    fn notes(&self) -> std::sync::MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn hang(&self, n: &mut Notes, name: &str, title: &str, text: &str) {
        n.late.remove(name);
        n.up.insert(name.into());
        #[cfg(target_os = "android")]
        let _ = self.bell.send(droid::Bell::Up { name: name.into(), title: title.into(), text: text.into() });
        #[cfg(not(target_os = "android"))]
        let _ = (title, text);
    }
    fn take_down(&self, n: &mut Notes, name: &str) {
        n.late.remove(name);
        n.up.remove(name);
        #[cfg(target_os = "android")]
        let _ = self.bell.send(droid::Bell::Down(name.into()));
    }
    /// the app is on the screen now; `notify_late` looks whether it still is
    pub fn notify_soon(&self, name: &str, title: &str, text: &str) {
        self.notes().late.insert(name.into(), (title.into(), text.into()));
    }
    pub fn notify_late(&self, name: &str) {
        let mut n = self.notes();
        if let Some((title, text)) = n.late.remove(name).filter(|_| self.in_back()) {
            self.hang(&mut n, name, &title, &text);
        }
    }
    /// what the notice is about is done
    pub fn unnotify(&self, name: &str) {
        self.take_down(&mut self.notes(), name);
    }
    /// what the notice is about is in view (asked with every picture, so Android hears of it only when there is one)
    pub fn seen(&self, name: &str) {
        let mut n = self.notes();
        if n.up.contains(name) || n.late.contains_key(name) {
            self.take_down(&mut n, name);
        }
    }
    /// take away those that hang and that `keep` does not want
    pub fn keep_notices(&self, keep: impl Fn(&str) -> bool) {
        let mut n = self.notes();
        for x in n.up.iter().filter(|x| !keep(x)).cloned().collect::<Vec<_>>() {
            self.take_down(&mut n, &x);
        }
    }
    /// notices that did not come from the app itself but from the receiver of a push (google.rs), and those it took down
    pub fn hung(&self, l: Vec<(String, bool)>) {
        let mut n = self.notes();
        for (name, up) in l {
            if up { n.up.insert(name) } else { n.up.remove(&name) };
        }
    }
    pub fn book(&self) -> push::Book {
        push::Book::new(&self.data)
    }
    /// whether this notice of this PC, which came over the link, is still to be shown (one without a number does not come through
    /// Google as well)
    pub fn wanted(&self, pc: &str, name: &str, id: Option<u64>) -> bool {
        self.google.is_none() || id.is_none_or(|id| self.book().wanted(pc, name, id))
    }
    /// what the notice is about is done, on another device: one that is still on its way through Google is not shown
    pub fn done(&self, name: &str) {
        self.unnotify(name);
        if self.google.is_some() {
            self.book().done(name);
        }
    }
    /// the name of the notice that was tapped, once
    pub fn tapped(&self) -> Option<String> {
        #[cfg(target_os = "android")]
        {
            droid::tapped()
        }
        #[cfg(not(target_os = "android"))]
        {
            self.away.lock().unwrap_or_else(|e| e.into_inner()).1.take()
        }
    }
}
/// the tests play the phone and its owner
#[cfg(test)]
impl Platform {
    pub fn put_away(&self, away: bool) {
        self.away.lock().unwrap().0 = away;
    }
    pub fn tap(&self, name: &str) {
        self.away.lock().unwrap().1 = Some(name.into());
    }
    pub fn hanging(&self) -> Vec<String> {
        self.notes().up.iter().cloned().collect()
    }
}

/// `url` if it is an address of the web, written plainly
fn web_address(url: &str) -> Result<&str, String> {
    let u = url.trim();
    let rest = ["https://", "http://"].iter().find_map(|p| u.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &u[p.len()..]));
    let ok = rest.is_some_and(|r| r.starts_with(|c: char| c.is_alphanumeric() || c == '[')) && !u.contains(|c: char| c.is_whitespace() || c.is_control());
    if ok { Ok(u) } else { Err("That is not a web address (http or https), so it was not opened.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_web_addresses_are_opened() {
        for u in ["https://example.org/a?b=c#d", "http://10.0.0.1:80/", " HTTPS://Example.org ", "https://[::1]/"] {
            assert!(web_address(u).is_ok(), "{}", u);
        }
        for u in ["", "https://", "file:///sdcard/x", "intent://x#Intent;end", "javascript:alert(1)", "content://x/y", "https:/x", "tel:112", "https:///x", "https://a b", "https://a\nb", "market://details?id=x", "https\u{0}://x"] {
            assert!(web_address(u).is_err(), "{:?}", u);
        }
        let p = Platform::desktop("x".into());
        assert!(p.open_url("https://example.org").is_err() && p.copy("x").is_err() && p.emoji("x", 20).is_none() && p.paste().is_none());
    }
    #[test]
    fn a_page_goes_to_the_window_it_was_given() {
        let mut p = Platform::desktop("x".into());
        p.sim = false;
        assert!(p.open_page("Sales", "<p>1</p>").is_err());
        let seen = Arc::new(Mutex::new(String::new()));
        let s = seen.clone();
        p.pager = Some(Arc::new(move |t: &str, h: &str| {
            *s.lock().unwrap() = format!("{}|{}", t, h);
            Ok(())
        }));
        p.open_page("Sales", "<p>1</p>").unwrap();
        assert_eq!(*seen.lock().unwrap(), "Sales|<p>1</p>");
    }
}

/// the folder of this phone's Downloads that a saved file goes to, and that "Show" opens: one place says it
pub fn saved_in() -> String {
    "Download/Vabrik".into()
}
/// ... as the Files app knows it
pub fn saved_there() -> String {
    format!("content://com.android.externalstorage.documents/document/primary%3A{}", saved_in().replace('/', "%2F").replace(' ', "%20"))
}
#[test]
fn show_opens_the_folder_that_saving_fills() {
    assert_eq!(saved_there(), "content://com.android.externalstorage.documents/document/primary%3ADownload%2FVabrik");
}
