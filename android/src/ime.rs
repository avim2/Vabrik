// The one real text field of the app (class Field, an EditText): it stands in the window without ever being seen, because a
// NativeActivity draws everything itself, but it can hold the focus, so the keyboard talks to it and has all it needs to suggest,
// correct, swipe and dictate. typing.rs says how it and the drawn fields are kept alike; here are the orders to it and what
// Android tells it. Its class is made by ../pack/src/dex.rs, and so are:
//
//   - Keys: what the keyboard writes through. Some keyboards send the Backspace or Enter key instead of a change of the text;
//     Android would give such a key to the window, and the app draws that itself. It goes to the field instead.
//   - Glide: tells how high the keyboard stands while it moves (Android 11 and later).
//
// What is written is never logged, and Android's autofill and content capture are told to leave the field alone.
use crate::jvm::{self, i, l, on_ui, z, Droid, Env, Res, NONE};
use crate::typing::{self, from_java, to_java, Heard, Kind, Line, Order, Shared};
use jni_sys::*;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

struct Field {
    app: Droid,
    shared: Arc<Shared>,
    /// Java's object, kept (0: not made yet)
    it: usize,
    act: usize,
    /// the last order carried out
    n: u64,
    kind: Kind,
    /// an order is being carried out: what Android tells meanwhile is half of it
    busy: bool,
    /// the keyboard should be there
    show: bool,
}
static FIELD: Mutex<Option<Field>> = Mutex::new(None);

/// what the phone's bars and its keyboard cover, in pixels
#[derive(Clone, Copy, Default, Debug)]
pub struct Bars {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// the keyboard, as high as it stands now, and as it will when it has stopped moving; 0 without one
    pub keys: f32,
    pub keys_end: f32,
    /// known at all
    pub ok: bool,
    moving: Option<Instant>,
    before: f32,
}
static BARS: Mutex<Option<Bars>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// (never held while Java is called: Java calls back into the functions below)
fn field<R>(f: impl FnOnce(&mut Field) -> R) -> Option<R> {
    lock(&FIELD).as_mut().map(f)
}
fn wake() {
    if let Some(s) = field(|f| f.shared.clone()) {
        s.wake();
    }
}

pub fn bars() -> Bars {
    let mut b = lock(&BARS).unwrap_or_default();
    // (an animation that never says its end)
    if b.moving.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
        b.moving = None;
        b.keys = b.keys_end;
        *lock(&BARS) = Some(b);
    }
    b
}

/// the text fields' other half on Android: makes the field behind
pub fn start(app: &Droid) -> typing::Typing {
    let shared: Arc<Shared> = Default::default();
    *lock(&FIELD) = Some(Field { app: app.clone(), shared: shared.clone(), it: 0, act: 0, n: 0, kind: Kind::Line, busy: false, show: false });
    on_ui(app, |e, act| unsafe { make(e, act) });
    let a = app.clone();
    let (c, p) = (app.clone(), app.clone());
    let clip = typing::Clip {
        copy: Box::new(move |t| {
            let _ = crate::droid::copy(&c, t);
        }),
        paste: Box::new(move || crate::droid::paste(&p).ok().filter(|t| !t.is_empty())),
    };
    typing::Typing::new(shared, clip, move |o| {
        let app = a.clone();
        on_ui(&a, move |e, _| {
            let r = unsafe { obey(e, &app, o) };
            field(|f| f.busy = false);
            r
        })
    })
}

unsafe fn make(e: &Env, act: jobject) -> Res<()> {
    unsafe {
        let v = e.new_mine(e.mine(act, "Field")?, "(Landroid/content/Context;)V", &[l(act)])?;
        // it holds the focus only while a drawn field is written in
        e.void(v, "android/view/View.setFocusable(Z)V", &[z(false)])?;
        e.void(v, "android/widget/TextView.setCursorVisible(Z)V", &[z(false)])?;
        e.void(v, "android/view/View.setLongClickable(Z)V", &[z(false)])?;
        e.void(v, "android/view/View.setSaveEnabled(Z)V", &[z(false)])?;
        // NO_EXCLUDE_DESCENDANTS, both
        e.void(v, "android/view/View.setImportantForAutofill(I)V", &[i(8)])?;
        let _ = e.void(v, "30:android/view/View.setImportantForContentCapture(I)V", &[i(8)]);
        let lp = e.new("android/view/ViewGroup$LayoutParams.<init>(II)V", &[i(-1), i(-1)])?;
        e.void(act, "android/app/Activity.addContentView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V", &[l(v), l(lp)])?;
        let keep = (e.keep(v), e.keep(act));
        let old = field(|f| (std::mem::replace(&mut f.it, keep.0), std::mem::replace(&mut f.act, keep.1)));
        if let Some((a, b)) = old {
            e.drop_ref(a);
            e.drop_ref(b);
        }
        if let Ok(k) = e.mine(act, "30:Glide") {
            // (a window that keeps clear of the bars by itself keeps the keyboard's movement to itself too. Here the app does it)
            let w = e.obj(act, "android/app/Activity.getWindow()Landroid/view/Window;", &[])?;
            e.void(w, "30:android/view/Window.setDecorFitsSystemWindows(Z)V", &[z(false)])?;
            // DISPATCH_MODE_CONTINUE_ON_SUBTREE
            let g = e.new_mine(k, "(I)V", &[i(1)])?;
            e.void(v, "30:android/view/View.setWindowInsetsAnimationCallback(Landroid/view/WindowInsetsAnimation$Callback;)V", &[l(g)])?;
        }
        Ok(())
    }
}

/// what Android calls the kinds of text: (input type, keyboard's own key and other wishes)
fn kinds(k: Kind) -> (i32, i32) {
    const TEXT: i32 = 0x1;
    const CAP_CHARACTERS: i32 = 0x1000;
    const CAP_SENTENCES: i32 = 0x4000;
    const AUTO_CORRECT: i32 = 0x8000;
    const MULTI_LINE: i32 = 0x20000;
    const NO_SUGGESTIONS: i32 = 0x80000;
    const URI: i32 = 0x10;
    const PASSWORD: i32 = 0x80;
    const VISIBLE_PASSWORD: i32 = 0x90;
    // no full-screen text field in landscape: the drawn one is what is looked at
    const HERE: i32 = 0x1000_0000 | 0x0200_0000;
    const NO_LEARNING: i32 = 0x0100_0000;
    const NO_ENTER_ACTION: i32 = 0x4000_0000;
    const SEARCH: i32 = 3;
    const DONE: i32 = 6;
    match k {
        Kind::Message => (TEXT | CAP_SENTENCES | AUTO_CORRECT | MULTI_LINE, HERE | NO_ENTER_ACTION),
        Kind::Line => (TEXT | CAP_SENTENCES | AUTO_CORRECT, HERE | DONE),
        Kind::Search => (TEXT | AUTO_CORRECT, HERE | SEARCH),
        Kind::Address => (TEXT | URI | NO_SUGGESTIONS, HERE | DONE),
        Kind::Code => (TEXT | VISIBLE_PASSWORD | NO_SUGGESTIONS | CAP_CHARACTERS, HERE | DONE | NO_LEARNING),
        Kind::Secret => (TEXT | PASSWORD | NO_SUGGESTIONS, HERE | DONE | NO_LEARNING),
    }
}

/// on Android's thread, one after the other
unsafe fn obey(e: &Env, app: &Droid, o: Order) -> Res<()> {
    let Some((v, act)) = field(|f| {
        f.busy = true;
        (f.it as jobject, f.act as jobject)
    })
    .filter(|x| !x.0.is_null()) else {
        return Err("no field".into());
    };
    unsafe {
        match o {
            Order::Open { n, kind, line } => {
                let (ty, opts) = kinds(kind);
                e.void(v, "android/widget/TextView.setInputType(I)V", &[i(ty)])?;
                e.void(v, "android/widget/TextView.setImeOptions(I)V", &[i(opts)])?;
                // (capitals made here: made later by the app, every letter would be a change of the text behind the keyboard's back)
                let caps = kind == Kind::Code;
                let own = (e.f().v1_6.NewObjectArray)(e.0, caps as i32, e.class("android/text/InputFilter")?, NONE);
                e.check()?;
                if caps {
                    (e.f().v1_6.SetObjectArrayElement)(e.0, own, 0, e.new("android/text/InputFilter$AllCaps.<init>()V", &[])?);
                    e.check()?;
                }
                e.void(v, "android/widget/TextView.setFilters([Landroid/text/InputFilter;)V", &[l(own)])?;
                write(e, v, &line, true)?;
                let fresh = !e.yes(v, "android/view/View.isFocused()Z", &[])?;
                if fresh {
                    e.void(v, "android/view/View.setFocusable(Z)V", &[z(true)])?;
                    e.void(v, "android/view/View.setFocusableInTouchMode(Z)V", &[z(true)])?;
                    e.yes(v, "android/view/View.requestFocus()Z", &[])?;
                }
                // (Google's keyboard goes into its private mode for a code, and out of it after one, only when it is told to begin anew)
                if !fresh || field(|f| f.kind.private() != kind.private()).unwrap_or(false) {
                    let im = e.system_service(act, "input_method")?;
                    e.void(im, "android/view/inputmethod/InputMethodManager.restartInput(Landroid/view/View;)V", &[l(v)])?;
                }
                field(|f| {
                    f.n = n;
                    f.kind = kind;
                    f.busy = false;
                });
                say(e, v)?;
                show(e, app, v, act, 5)
            }
            Order::Set { n, base, line } => {
                let now = read(e, v)?;
                let want = typing::merge(&base, &line, &now);
                write(e, v, &want, want.text != now.text)?;
                field(|f| {
                    f.n = n;
                    f.busy = false;
                });
                say(e, v)
            }
            Order::Show => show(e, app, v, act, 5),
            Order::Hide => hide(e, v, act),
            // LONG_PRESS
            Order::Buzz => e.yes(v, "android/view/View.performHapticFeedback(I)Z", &[i(0)]).map(|_| ()),
            Order::Close => {
                hide(e, v, act)?;
                write(e, v, &Line::default(), true)?;
                // (without a field that can have the focus, the window has none)
                e.void(v, "android/view/View.setFocusable(Z)V", &[z(false)])
            }
        }
    }
}
unsafe fn hide(e: &Env, v: jobject, act: jobject) -> Res<()> {
    field(|f| f.show = false);
    unsafe {
        let im = e.system_service(act, "input_method")?;
        let token = e.obj(v, "android/view/View.getWindowToken()Landroid/os/IBinder;", &[])?;
        e.yes(im, "android/view/inputmethod/InputMethodManager.hideSoftInputFromWindow(Landroid/os/IBinder;I)Z", &[l(token), i(0)])?;
        Ok(())
    }
}
/// ask for the keyboard. Android refuses while the window has not got the focus yet: then again a little later
unsafe fn show(e: &Env, app: &Droid, v: jobject, act: jobject, tries: u32) -> Res<()> {
    field(|f| f.show = true);
    unsafe {
        let im = e.system_service(act, "input_method")?;
        let yes = e.yes(im, "android/view/inputmethod/InputMethodManager.showSoftInput(Landroid/view/View;I)Z", &[l(v), i(0)])?;
        if !yes && tries > 0 {
            show_later(app, tries - 1);
        }
        Ok(())
    }
}
fn show_later(app: &Droid, tries: u32) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        let a = app.clone();
        on_ui(&app, move |e, _| {
            let Some((v, act)) = field(|f| (f.it as jobject, f.act as jobject, f.show)).filter(|x| x.2).map(|x| (x.0, x.1)) else { return Ok(()) };
            unsafe { show(e, &a, v, act, tries) }
        });
    });
}

/// the field's text and selection
unsafe fn read(e: &Env, v: jobject) -> Res<Line> {
    unsafe {
        let text = e.text_of(v, "android/widget/EditText.getText()Landroid/text/Editable;", &[])?;
        let from = e.int(v, "android/widget/TextView.getSelectionStart()I", &[])?;
        let to = e.int(v, "android/widget/TextView.getSelectionEnd()I", &[])?;
        let n = text.chars().count();
        let at = |x: i32| if x < 0 { n } else { from_java(&text, x as usize) };
        Ok(Line { from: at(from), to: at(to), text })
    }
}
/// put a text and a selection into the field; a new text makes the keyboard begin anew, a new selection does not
unsafe fn write(e: &Env, v: jobject, line: &Line, text: bool) -> Res<()> {
    unsafe {
        if text {
            e.void(v, "android/widget/TextView.setText(Ljava/lang/CharSequence;)V", &[l(e.string(&line.text))])?;
        }
        // (a field of one line may have cut a very long text)
        let most = e.int(v, "android/widget/TextView.length()I", &[])?;
        let at = |x: usize| (to_java(&line.text, x) as i32).min(most);
        let (from, to) = (at(line.from), at(line.to));
        if from != e.int(v, "android/widget/TextView.getSelectionStart()I", &[])? || to != e.int(v, "android/widget/TextView.getSelectionEnd()I", &[])? {
            e.void(v, "android/widget/EditText.setSelection(II)V", &[i(from), i(to)])?;
        }
        Ok(())
    }
}
/// tell the drawn field how the field behind stands now
unsafe fn say(e: &Env, v: jobject) -> Res<()> {
    if field(|f| f.busy || f.it == 0).unwrap_or(true) {
        return Ok(());
    }
    let line = unsafe { read(e, v)? };
    if let Some((s, n)) = field(|f| (f.shared.clone(), f.n)) {
        {
            let mut h = lock(&s.heard);
            if h.n == n && h.line == line {
                return Ok(());
            }
            *h = Heard { n, line, enters: h.enters };
        }
        s.wake();
    }
    Ok(())
}
/// the keyboard's own key (Done, Search)
fn enter() {
    if let Some(s) = field(|f| f.shared.clone()) {
        lock(&s.heard).enters += 1;
        s.wake();
    }
}

/// what the bars and the keyboard cover, as Android has it now
unsafe fn read_bars(e: &Env, v: jobject) -> Res<()> {
    unsafe {
        let w = e.obj(v, "android/view/View.getRootWindowInsets()Landroid/view/WindowInsets;", &[])?;
        if w.is_null() { Ok(()) } else { take_bars(e, w) }
    }
}
unsafe fn take_bars(e: &Env, w: jobject) -> Res<()> {
    let b = unsafe {
        if jvm::sdk() >= 30 {
            let bars = e.s_int("30:android/view/WindowInsets$Type.systemBars()I", &[])? | e.s_int("30:android/view/WindowInsets$Type.displayCutout()I", &[])?;
            let n = e.obj(w, "30:android/view/WindowInsets.getInsets(I)Landroid/graphics/Insets;", &[i(bars)])?;
            Bars {
                top: e.field_int(n, "29:android/graphics/Insets.top:I")? as f32,
                bottom: e.field_int(n, "29:android/graphics/Insets.bottom:I")? as f32,
                left: e.field_int(n, "29:android/graphics/Insets.left:I")? as f32,
                right: e.field_int(n, "29:android/graphics/Insets.right:I")? as f32,
                keys_end: keys(e, w)?,
                ..Default::default()
            }
        } else {
            let all = e.int(w, "android/view/WindowInsets.getSystemWindowInsetBottom()I", &[])? as f32;
            let bar = e.int(w, "android/view/WindowInsets.getStableInsetBottom()I", &[])? as f32;
            Bars {
                top: e.int(w, "android/view/WindowInsets.getSystemWindowInsetTop()I", &[])? as f32,
                bottom: bar,
                left: e.int(w, "android/view/WindowInsets.getSystemWindowInsetLeft()I", &[])? as f32,
                right: e.int(w, "android/view/WindowInsets.getSystemWindowInsetRight()I", &[])? as f32,
                keys_end: if all > bar { all } else { 0.0 },
                ..Default::default()
            }
        }
    };
    {
        let mut g = lock(&BARS);
        let old = g.unwrap_or_default();
        // while the keyboard moves, Glide says where it stands
        let keys = if old.moving.is_some() { old.keys } else { b.keys_end };
        *g = Some(Bars { keys, moving: old.moving, before: old.before, ok: true, ..b });
    }
    wake();
    Ok(())
}
unsafe fn keys(e: &Env, w: jobject) -> Res<f32> {
    unsafe {
        let ime = e.s_int("30:android/view/WindowInsets$Type.ime()I", &[])?;
        let n = e.obj(w, "30:android/view/WindowInsets.getInsets(I)Landroid/graphics/Insets;", &[i(ime)])?;
        Ok(e.field_int(n, "29:android/graphics/Insets.bottom:I")? as f32)
    }
}
unsafe fn is_keys(e: &Env, anim: jobject) -> bool {
    unsafe {
        let ime = e.s_int("30:android/view/WindowInsets$Type.ime()I", &[]).unwrap_or(0);
        e.int(anim, "30:android/view/WindowInsetsAnimation.getTypeMask()I", &[]).unwrap_or(0) & ime != 0
    }
}
/// `keys`: where the keyboard stands (none: it only begins to move)
fn glide(moving: bool, keys: Option<f32>) {
    {
        let mut g = lock(&BARS);
        let mut b = g.unwrap_or_default();
        if let Some(k) = keys {
            // the picture made from this is seen one picture later: say where the keyboard will be then
            let ahead = if moving && b.moving.is_some() { k + (k - b.before) } else { k };
            // (never back, which would look like a tremble)
            b.keys = if b.keys_end > 0.0 { ahead.min(b.keys_end).max(b.keys) } else { ahead.max(0.0).min(b.keys) };
            b.before = k;
        } else {
            b.before = b.keys;
        }
        b.moving = moving.then(Instant::now);
        if !moving {
            b.keys = b.keys_end;
        }
        *g = Some(b);
    }
    wake();
}

// ---------------------------------------------------------------- what Android calls (the native methods of our classes)
/// (each does first what the class above does)
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onTextChanged(env: *mut JNIEnv, me: jobject, text: jobject, a: jint, b: jint, c: jint) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/widget/EditText.onTextChanged(Ljava/lang/CharSequence;III)V", &[l(text), i(a), i(b), i(c)]);
        let _ = e.frame(|e| say(e, me));
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onSelectionChanged(env: *mut JNIEnv, me: jobject, from: jint, to: jint) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/widget/EditText.onSelectionChanged(II)V", &[i(from), i(to)]);
        let _ = e.frame(|e| say(e, me));
    }
}
/// the room for the app changed: the keyboard comes or goes, or the phone was turned
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onSizeChanged(env: *mut JNIEnv, me: jobject, w: jint, h: jint, ow: jint, oh: jint) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/widget/EditText.onSizeChanged(IIII)V", &[i(w), i(h), i(ow), i(oh)]);
        let _ = e.frame(|e| read_bars(e, me));
    }
}
/// the bars or the keyboard come or go (before Android 11 this does not get here, and the change of size above tells it)
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onApplyWindowInsets(env: *mut JNIEnv, _: jobject, w: jobject) -> jobject {
    let e = Env(env);
    if jvm::sdk() >= 30 {
        let _ = unsafe { e.frame(|e| take_bars(e, w)) };
    }
    w
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onWindowFocusChanged(env: *mut JNIEnv, me: jobject, has: jboolean) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/widget/EditText.onWindowFocusChanged(Z)V", &[z(has)]);
        let _ = e.frame(|e| read_bars(e, me));
    }
    if let Some(app) = field(|f| (has && f.show).then(|| f.app.clone())).flatten() {
        show_later(&app, 3);
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onEditorAction(_: *mut JNIEnv, _: jobject, _: jint) {
    enter();
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Field_onCreateInputConnection(env: *mut JNIEnv, me: jobject, about: jobject) -> jobject {
    let e = Env(env);
    unsafe {
        let up = e.above_obj(me, "android/widget/EditText.onCreateInputConnection(Landroid/view/inputmethod/EditorInfo;)Landroid/view/inputmethod/InputConnection;", &[l(about)]);
        let Ok(up) = up.map(|u| if u.is_null() { NONE } else { u }) else { return NONE };
        if up.is_null() {
            return NONE;
        }
        let act = field(|f| f.act as jobject).unwrap_or(NONE);
        let own = || e.new_mine(e.mine(act, "Keys")?, "(Landroid/view/inputmethod/InputConnection;Z)V", &[l(up), z(true)]);
        if act.is_null() { up } else { own().unwrap_or(up) }
    }
}
/// a key from the keyboard itself: to the field, not to the window
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Keys_sendKeyEvent(env: *mut JNIEnv, me: jobject, key: jobject) -> jboolean {
    const BACK: i32 = 4;
    const ENTER: i32 = 66;
    const PAD_ENTER: i32 = 160;
    let e = Env(env);
    let Some((v, kind)) = field(|f| (f.it as jobject, f.kind)) else { return false };
    let go = |e: &Env| unsafe {
        let code = e.int(key, "android/view/KeyEvent.getKeyCode()I", &[])?;
        // (Back and the volume are the window's)
        if matches!(code, BACK | 24 | 25 | 164) {
            return e.above_yes(me, "android/view/inputmethod/InputConnectionWrapper.sendKeyEvent(Landroid/view/KeyEvent;)Z", &[l(key)]);
        }
        if matches!(code, ENTER | PAD_ENTER) && !kind.lines() {
            // ACTION_DOWN
            if e.int(key, "android/view/KeyEvent.getAction()I", &[])? == 0 {
                enter();
            }
            return Ok(true);
        }
        e.yes(v, "android/view/View.dispatchKeyEvent(Landroid/view/KeyEvent;)Z", &[l(key)])?;
        Ok(true)
    };
    unsafe { e.frame(go) }.unwrap_or(false)
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Glide_onPrepare(env: *mut JNIEnv, _: jobject, anim: jobject) {
    if unsafe { is_keys(&Env(env), anim) } {
        glide(true, None);
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Glide_onStart(env: *mut JNIEnv, _: jobject, anim: jobject, bounds: jobject) -> jobject {
    if unsafe { is_keys(&Env(env), anim) } {
        glide(true, None);
    }
    bounds
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Glide_onProgress(env: *mut JNIEnv, _: jobject, insets: jobject, _: jobject) -> jobject {
    let e = Env(env);
    if lock(&BARS).is_some_and(|b| b.moving.is_some()) {
        if let Ok(k) = unsafe { e.frame(|e| keys(e, insets)) } {
            glide(true, Some(k));
        }
    }
    insets
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Glide_onEnd(env: *mut JNIEnv, _: jobject, anim: jobject) {
    let e = Env(env);
    if unsafe { is_keys(&e, anim) } {
        glide(false, None);
        if let Some(v) = field(|f| f.it as jobject).filter(|v| !v.is_null()) {
            let _ = unsafe { e.frame(|e| read_bars(e, v)) };
        }
    }
}
