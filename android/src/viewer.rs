// Shows an HTML page that a model made, in Android's own page viewer (WebView): Page, a second activity of this app in a process
// of its own (":page", ../pack/src/main.rs), whose methods are here. Before that process has a WebView it cuts itself off from the
// internet (cutoff.rs), and when that fails it shows no page. The page comes already wrapped by the PC (../../src/pages.rs): in a
// frame of its own that may load nothing. So three things stand in its way out, one behind the other: the frame's rules, WebView's
// settings (no network loads), and the kernel.
//
// The page goes there through a file in the app's own folder, which the viewer reads and deletes at once; only its name, made by
// chance, goes through Android. What a page writes to its console is not logged.
use crate::cutoff;
use crate::jvm::{f, i, l, with, z, Droid, Env, Res, NONE};
use jni_sys::*;
use crate::worn::{packed, unpacked, Worn};
use std::path::Path;
use std::sync::Mutex;

const EXTRA: &str = "app.vabrik.phone.page";
const NOT_CUT: &str = "This phone cannot cut the page off from the internet, so it was not opened. Open it on the PC.";
/// the WebView's number in its window
const WEB: i32 = 0x0d01;
/// Theme.Material.Light (../pack/src/main.rs has the packer look whether Android still calls it so)
const LIGHT_THEME: i32 = 0x0103_0237;

/// the look the app had when it opened this page (the viewer's side)
static LOOK: Mutex<Worn> = Mutex::new(Worn::OWN);
fn worn() -> Worn {
    *LOOK.lock().unwrap_or_else(|e| e.into_inner())
}
fn argb(rgb: u32) -> jvalue {
    i((0xff00_0000 | rgb) as i32)
}

/// what an earlier run left behind
pub fn clean(data: &Path) {
    let _ = std::fs::remove_dir_all(data.join("page"));
}
/// (the app's side)
pub fn open(app: &Droid, data: &Path, title: &str, html: &str) -> Result<(), String> {
    let bad = |_| "The page could not be opened on this phone.".to_string();
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut r| std::io::Read::read_exact(&mut r, &mut b)).map_err(|e| bad(e.to_string()))?;
    let name: String = b.iter().map(|x| format!("{:02x}", x)).collect();
    let dir = data.join("page");
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&name), packed(title, Worn::now(), html))).map_err(|e| bad(e.to_string()))?;
    with(app, |e, act| unsafe {
        let it = e.new("android/content/Intent.<init>()V", &[])?;
        e.obj(it, "android/content/Intent.setClassName(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;", &[l(act), l(e.string("app.vabrik.phone.Page"))])?;
        e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string(EXTRA)), l(e.string(&name))])?;
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)])
    })
    .map_err(|e| {
        let _ = std::fs::remove_file(dir.join(&name));
        bad(e)
    })
}

// ---------------------------------------------------------------- the viewer's side, in its own process
/// one line in the phone's log: only why something failed, never anything of a page
fn log(t: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(level: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    if let Ok(t) = std::ffi::CString::new(t) {
        // WARN
        unsafe { __android_log_write(5, c"vabrik".as_ptr(), t.as_ptr()) };
    }
}
/// the page that was left for this activity: (title, look, html); gone from the disk when this returns
unsafe fn take(e: &Env, me: jobject) -> Option<(String, Worn, String)> {
    unsafe {
        let it = e.obj(me, "android/app/Activity.getIntent()Landroid/content/Intent;", &[]).ok()?;
        let name = e.text_of(it, "android/content/Intent.getStringExtra(Ljava/lang/String;)Ljava/lang/String;", &[l(e.string(EXTRA))]).ok()?;
        if name.len() != 32 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let dir = e.obj(me, "android/content/Context.getFilesDir()Ljava/io/File;", &[]).ok()?;
        let dir = e.text_of(dir, "java/io/File.getPath()Ljava/lang/String;", &[]).ok()?;
        let p = Path::new(&dir).join("page").join(name);
        let t = std::fs::read_to_string(&p);
        let _ = std::fs::remove_file(&p);
        let t = t.ok()?;
        let (title, look, html) = unpacked(&t)?;
        Some((title.to_string(), look, html.to_string()))
    }
}
unsafe fn web(e: &Env, me: jobject) -> Option<jobject> {
    unsafe { e.obj(me, "android/app/Activity.findViewById(I)Landroid/view/View;", &[i(WEB)]).ok().filter(|v| !v.is_null()) }
}
/// a sentence where the page would be
unsafe fn words(e: &Env, me: jobject, t: &str) -> Res<()> {
    unsafe {
        let v = e.new("android/widget/TextView.<init>(Landroid/content/Context;)V", &[l(me)])?;
        e.void(v, "android/widget/TextView.setText(Ljava/lang/CharSequence;)V", &[l(e.string(t))])?;
        e.void(v, "android/widget/TextView.setTextColor(I)V", &[argb(worn().ink)])?;
        e.void(v, "android/widget/TextView.setTextSize(F)V", &[f(17.0)])?;
        e.void(v, "android/view/View.setBackgroundColor(I)V", &[argb(worn().back)])?;
        let p = (24.0 * density(e, me)) as i32;
        e.void(v, "android/widget/TextView.setPadding(IIII)V", &[i(p), i(p), i(p), i(p)])?;
        e.void(me, "android/app/Activity.setContentView(Landroid/view/View;)V", &[l(v)])
    }
}
unsafe fn density(e: &Env, me: jobject) -> f32 {
    unsafe {
        let d = || {
            let r = e.obj(me, "android/content/Context.getResources()Landroid/content/res/Resources;", &[])?;
            let m = e.obj(r, "android/content/res/Resources.getDisplayMetrics()Landroid/util/DisplayMetrics;", &[])?;
            e.field_float(m, "android/util/DisplayMetrics.density:F")
        };
        let d: Res<f32> = d();
        d.unwrap_or(2.5)
    }
}
/// the bar with the title and the way back, in the app's colours
unsafe fn bar(e: &Env, me: jobject, title: &str) -> Res<()> {
    unsafe {
        let look = worn();
        e.void(me, "android/app/Activity.setTitle(Ljava/lang/CharSequence;)V", &[l(e.string(title))])?;
        let w = e.obj(me, "android/app/Activity.getWindow()Landroid/view/Window;", &[])?;
        e.void(w, "android/view/Window.setStatusBarColor(I)V", &[argb(look.back)])?;
        e.void(w, "android/view/Window.setNavigationBarColor(I)V", &[argb(look.back)])?;
        crate::jvm::dark_signs(e, w, look.light)?;
        let a = e.obj(me, "android/app/Activity.getActionBar()Landroid/app/ActionBar;", &[])?;
        e.void(a, "android/app/ActionBar.setDisplayHomeAsUpEnabled(Z)V", &[z(true)])?;
        e.void(a, "android/app/ActionBar.setElevation(F)V", &[f(0.0)])?;
        let c = e.new("android/graphics/drawable/ColorDrawable.<init>(I)V", &[argb(look.back)])?;
        e.void(a, "android/app/ActionBar.setBackgroundDrawable(Landroid/graphics/drawable/Drawable;)V", &[l(c)])
    }
}
unsafe fn show(e: &Env, me: jobject, html: &str) -> Res<()> {
    unsafe {
        let v = e.new("android/webkit/WebView.<init>(Landroid/content/Context;)V", &[l(me)])?;
        e.void(v, "android/view/View.setId(I)V", &[i(WEB)])?;
        // NO_EXCLUDE_DESCENDANTS: what is typed into a page is not offered to be saved, nor looked at
        e.void(v, "android/view/View.setImportantForAutofill(I)V", &[i(8)])?;
        let _ = e.void(v, "30:android/view/View.setImportantForContentCapture(I)V", &[i(8)]);
        let s = e.obj(v, "android/webkit/WebView.getSettings()Landroid/webkit/WebSettings;", &[])?;
        // nothing from the network, from files or from other apps
        #[cfg(not(feature = "lab"))]
        let block = true;
        #[cfg(feature = "lab")]
        let block = !matches!(lab_mode(), 0 | 2);
        e.void(s, "android/webkit/WebSettings.setBlockNetworkLoads(Z)V", &[z(block)])?;
        e.void(s, "android/webkit/WebSettings.setBlockNetworkImage(Z)V", &[z(block)])?;
        e.void(s, "android/webkit/WebSettings.setAllowFileAccess(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setAllowContentAccess(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setAllowFileAccessFromFileURLs(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setAllowUniversalAccessFromFileURLs(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setGeolocationEnabled(Z)V", &[z(false)])?;
        // it keeps nothing
        e.void(s, "android/webkit/WebSettings.setDomStorageEnabled(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setDatabaseEnabled(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setCacheMode(I)V", &[i(2)])?;
        let ck = e.s_obj("android/webkit/CookieManager.getInstance()Landroid/webkit/CookieManager;", &[])?;
        e.void(ck, "android/webkit/CookieManager.setAcceptCookie(Z)V", &[z(false)])?;
        // no second window, and nothing asked of Google about what it shows
        e.void(s, "android/webkit/WebSettings.setSupportMultipleWindows(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setJavaScriptCanOpenWindowsAutomatically(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setSafeBrowsingEnabled(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setJavaScriptEnabled(Z)V", &[z(true)])?;
        // zoom with two fingers, without buttons
        e.void(s, "android/webkit/WebSettings.setSupportZoom(Z)V", &[z(true)])?;
        e.void(s, "android/webkit/WebSettings.setBuiltInZoomControls(Z)V", &[z(true)])?;
        e.void(s, "android/webkit/WebSettings.setDisplayZoomControls(Z)V", &[z(false)])?;
        e.void(s, "android/webkit/WebSettings.setUseWideViewPort(Z)V", &[z(true)])?;
        e.void(s, "android/webkit/WebSettings.setLoadWithOverviewMode(Z)V", &[z(true)])?;
        let c = e.new_mine(e.mine(me, "PageLinks")?, "()V", &[])?;
        e.void(v, "android/webkit/WebView.setWebViewClient(Landroid/webkit/WebViewClient;)V", &[l(c)])?;
        let c = e.new_mine(e.mine(me, "PageWords")?, "()V", &[])?;
        e.void(v, "android/webkit/WebView.setWebChromeClient(Landroid/webkit/WebChromeClient;)V", &[l(c)])?;
        e.void(me, "android/app/Activity.setContentView(Landroid/view/View;)V", &[l(v)])?;
        e.void(
            v,
            "android/webkit/WebView.loadDataWithBaseURL(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[l(NONE), l(e.string(html)), l(e.string("text/html")), l(e.string("utf-8")), l(NONE)],
        )
    }
}

/// what the lab leaves out, to see that a page's ways out are real ways without it: 0 both walls, 1 the kernel's, 2 WebView's own
/// settings; 4: as if the kernel had refused
#[cfg(feature = "lab")]
fn lab_mode() -> u32 {
    std::fs::read_to_string("/data/data/app.vabrik.phone/files/lab-mode").ok().and_then(|t| t.trim().parse().ok()).unwrap_or(3)
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Page_onCreate(env: *mut JNIEnv, me: jobject, state: jobject) {
    let e = Env(env);
    // The page's file is read and gone first: should this process end below, Android makes the window again, finds no page and closes
    // it, instead of ending again and again. Then the cut, before there is anything that could run a page
    let page = unsafe { take(&e, me) };
    #[cfg(not(feature = "lab"))]
    let cut = cutoff::cut();
    #[cfg(feature = "lab")]
    let cut = match lab_mode() {
        0 | 1 => Ok(()),
        4 => Err("the lab wants it so".into()),
        _ => cutoff::cut(),
    };
    let go = |e: &Env| unsafe {
        // (before there is a window: the title and the arrow take their colour from it)
        if let Some((_, look, _)) = &page {
            *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = *look;
        }
        if worn().light {
            e.void(me, "android/view/ContextThemeWrapper.setTheme(I)V", &[i(LIGHT_THEME)])?;
        }
        e.above(me, "android/app/Activity.onCreate(Landroid/os/Bundle;)V", &[l(state)])?;
        // (Android made the window again after it had ended the process: the page is no longer there)
        let Some((title, _, html)) = &page else { return e.void(me, "android/app/Activity.finish()V", &[]) };
        bar(e, me, title)?;
        match &cut {
            Ok(()) => show(e, me, html).or_else(|_| words(e, me, "This phone could not show the page. Open it on the PC.")),
            Err(w) => {
                log(&format!("page not opened, the cut-off failed: {}", w));
                words(e, me, NOT_CUT)
            }
        }
    };
    unsafe {
        if e.frame(go).is_err() {
            let _ = e.void(me, "android/app/Activity.finish()V", &[]);
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Page_onPause(env: *mut JNIEnv, me: jobject) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/app/Activity.onPause()V", &[]);
        if let Some(v) = web(&e, me) {
            let _ = e.void(v, "android/webkit/WebView.onPause()V", &[]);
            let _ = e.void(v, "android/webkit/WebView.pauseTimers()V", &[]);
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Page_onResume(env: *mut JNIEnv, me: jobject) {
    let e = Env(env);
    unsafe {
        let _ = e.above(me, "android/app/Activity.onResume()V", &[]);
        if let Some(v) = web(&e, me) {
            let _ = e.void(v, "android/webkit/WebView.resumeTimers()V", &[]);
            let _ = e.void(v, "android/webkit/WebView.onResume()V", &[]);
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Page_onDestroy(env: *mut JNIEnv, me: jobject) {
    let e = Env(env);
    unsafe {
        if let Some(v) = web(&e, me) {
            drop_web(&e, v);
        }
        let _ = e.above(me, "android/app/Activity.onDestroy()V", &[]);
    }
}
unsafe fn drop_web(e: &Env, v: jobject) {
    unsafe {
        if let Ok(p) = e.obj(v, "android/view/View.getParent()Landroid/view/ViewParent;", &[]) {
            let _ = e.void(p, "android/view/ViewGroup.removeView(Landroid/view/View;)V", &[l(v)]);
        }
        let _ = e.void(v, "android/webkit/WebView.destroy()V", &[]);
    }
}
/// the arrow beside the title
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Page_onNavigateUp(env: *mut JNIEnv, me: jobject) -> jboolean {
    let _ = unsafe { Env(env).void(me, "android/app/Activity.finish()V", &[]) };
    true
}
/// a link in the page: nothing happens, whatever it is
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_PageLinks_shouldOverrideUrlLoading(_: *mut JNIEnv, _: jobject, _: jobject, _: jobject) -> jboolean {
    true
}
/// the part of WebView that runs the page ended (a page can use up its memory): say so instead of ending the app
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_PageLinks_onRenderProcessGone(env: *mut JNIEnv, _: jobject, v: jobject, _: jobject) -> jboolean {
    let e = Env(env);
    unsafe {
        let me = e.obj(v, "android/view/View.getContext()Landroid/content/Context;", &[]);
        drop_web(&e, v);
        if let Ok(me) = me {
            let _ = words(&e, me, "The page stopped. Go back and open it again.");
        }
    }
    true
}
/// (without this, Android writes a page's console into the phone's log)
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_PageWords_onConsoleMessage(_: *mut JNIEnv, _: jobject, _: jobject) -> jboolean {
    true
}
