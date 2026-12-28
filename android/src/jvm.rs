// Calls into Android's Java classes from Rust (raw JNI, jni-sys), for the files beside this one. A Java method is one text:
//     e.void(view, "android/view/View.setEnabled(Z)V", &[z(true)])
// class, method, what it takes, what it gives back. In front stands the Android version it came with, when that is later than
// the oldest this app runs on ("30:..."): on an older phone the call is then refused, and the caller does without. Every such
// text is compared with the SDK when the app is packed (../pack/src/japi.rs). Every call looks for a Java exception and clears it.
use jni_sys::*;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::ptr::null_mut;
use std::sync::Mutex;

pub type Droid = winit::platform::android::activity::AndroidApp;
pub type Res<T> = Result<T, String>;

pub struct Env(pub *mut JNIEnv);

/// (a class, kept for good; the id of its member)
type Known = (usize, usize);
static KNOWN: Mutex<Option<HashMap<&'static str, Known>>> = Mutex::new(None);

pub fn sdk() -> i32 {
    Droid::sdk_version()
}
/// "30:android/..." -> the name, if this phone is new enough
fn plain(name: &'static str) -> Res<&'static str> {
    match name.split_once(':') {
        Some((v, rest)) if v.parse::<i32>().is_ok() => {
            if v.parse::<i32>().unwrap_or(0) > sdk() {
                return Err(format!("needs Android version {}", v));
            }
            Ok(rest)
        }
        _ => Ok(name),
    }
}

pub fn l(o: jobject) -> jvalue {
    jvalue { l: o }
}
pub fn i(v: jint) -> jvalue {
    jvalue { i: v }
}
pub fn j(v: jlong) -> jvalue {
    jvalue { j: v }
}
pub fn z(v: bool) -> jvalue {
    jvalue { z: v }
}
pub fn f(v: f32) -> jvalue {
    jvalue { f: v }
}
pub const NONE: jobject = null_mut();

// (every function here needs a valid Env, which only `with`, `on` and Java's own calls into the app give; hence `unsafe`)
#[allow(clippy::missing_safety_doc)]
impl Env {
    pub unsafe fn f(&self) -> &JNINativeInterface_ {
        unsafe { &**self.0 }
    }
    pub unsafe fn check(&self) -> Res<()> {
        unsafe {
            if (self.f().v1_6.ExceptionCheck)(self.0) {
                (self.f().v1_6.ExceptionClear)(self.0);
                return Err("java exception".into());
            }
        }
        Ok(())
    }
    pub unsafe fn class(&self, name: &'static str) -> Res<jclass> {
        let name = plain(name)?;
        if let Some(k) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(name) {
            return Ok(k.0 as jclass);
        }
        let c = CString::new(name).map_err(|e| e.to_string())?;
        unsafe {
            let k = (self.f().v1_6.FindClass)(self.0, c.as_ptr());
            self.check()?;
            if k.is_null() {
                return Err(format!("no class {}", name));
            }
            let g = (self.f().v1_6.NewGlobalRef)(self.0, k);
            (self.f().v1_6.DeleteLocalRef)(self.0, k);
            KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(name, (g as usize, 0));
            Ok(g)
        }
    }
    /// one of this app's own classes ("Field"); `ctx` is anything that knows the app (an activity)
    pub unsafe fn mine(&self, ctx: jobject, name: &'static str) -> Res<jclass> {
        let name = plain(name)?;
        unsafe {
            let cl = self.obj(ctx, "android/content/Context.getClassLoader()Ljava/lang/ClassLoader;", &[])?;
            let full = self.string(&format!("app.vabrik.phone.{}", name));
            self.obj(cl, "java/lang/ClassLoader.loadClass(Ljava/lang/String;)Ljava/lang/Class;", &[l(full)])
        }
    }
    /// "class.method(..)..", "class.FIELD:type" -> the class and the member's id, looked up once
    unsafe fn member(&self, name: &'static str, on_class: bool) -> Res<(jclass, *mut c_void)> {
        let name = plain(name)?;
        if let Some(k) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(name) {
            return Ok((k.0 as jclass, k.1 as *mut c_void));
        }
        let (class, m) = name.split_once('.').ok_or("not a member")?;
        let class = unsafe { self.class(class)? };
        let (n, sig, field) = match m.find('(') {
            Some(p) => (&m[..p], &m[p..], false),
            None => m.split_once(':').map(|(a, b)| (a, b, true)).ok_or("not a member")?,
        };
        let (n, s) = (CString::new(n).map_err(|e| e.to_string())?, CString::new(sig).map_err(|e| e.to_string())?);
        let id = unsafe {
            let v = &self.f().v1_6;
            match (field, on_class) {
                (false, false) => (v.GetMethodID)(self.0, class, n.as_ptr(), s.as_ptr()) as *mut c_void,
                (false, true) => (v.GetStaticMethodID)(self.0, class, n.as_ptr(), s.as_ptr()) as *mut c_void,
                (true, false) => (v.GetFieldID)(self.0, class, n.as_ptr(), s.as_ptr()) as *mut c_void,
                (true, true) => (v.GetStaticFieldID)(self.0, class, n.as_ptr(), s.as_ptr()) as *mut c_void,
            }
        };
        unsafe { self.check()? };
        if id.is_null() {
            return Err(format!("no {}", name));
        }
        KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(name, (class as usize, id as usize));
        Ok((class, id))
    }
    unsafe fn on(&self, o: jobject, name: &'static str) -> Res<jmethodID> {
        if o.is_null() {
            return Err(format!("nothing to call {} on", name));
        }
        Ok(unsafe { self.member(name, false)? }.1 as jmethodID)
    }

    /// a Java string (any letters, emoji too)
    pub unsafe fn string(&self, s: &str) -> jobject {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let o = (self.f().v1_6.NewString)(self.0, u.as_ptr(), u.len() as jsize);
            let _ = self.check();
            o
        }
    }
    /// a Java string's letters
    pub unsafe fn wide(&self, s: jobject) -> Vec<u16> {
        if s.is_null() {
            return vec![];
        }
        unsafe {
            let n = (self.f().v1_6.GetStringLength)(self.0, s).max(0);
            let mut v = vec![0u16; n as usize];
            (self.f().v1_6.GetStringRegion)(self.0, s, 0, n, v.as_mut_ptr());
            let _ = self.check();
            v
        }
    }
    pub unsafe fn text(&self, s: jobject) -> String {
        String::from_utf16_lossy(&unsafe { self.wide(s) })
    }

    pub unsafe fn new(&self, name: &'static str, args: &[jvalue]) -> Res<jobject> {
        unsafe {
            let (k, m) = self.member(name, false)?;
            let o = (self.f().v1_6.NewObjectA)(self.0, k, m as jmethodID, args.as_ptr());
            self.check()?;
            Ok(o)
        }
    }
    /// one of this app's own classes, made: `sig` is what its constructor takes
    pub unsafe fn new_mine(&self, k: jclass, sig: &str, args: &[jvalue]) -> Res<jobject> {
        let s = CString::new(sig).map_err(|e| e.to_string())?;
        unsafe {
            let m = (self.f().v1_6.GetMethodID)(self.0, k, c"<init>".as_ptr(), s.as_ptr());
            self.check()?;
            let o = (self.f().v1_6.NewObjectA)(self.0, k, m, args.as_ptr());
            self.check()?;
            Ok(o)
        }
    }
    pub unsafe fn obj(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<jobject> {
        unsafe {
            let r = (self.f().v1_6.CallObjectMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    /// a method that gives a text (String or CharSequence)
    pub unsafe fn text_of(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<String> {
        unsafe {
            let t = self.obj(o, name, args)?;
            if t.is_null() || name.ends_with(")Ljava/lang/String;") {
                return Ok(self.text(t));
            }
            Ok(self.text(self.obj(t, "java/lang/Object.toString()Ljava/lang/String;", &[])?))
        }
    }
    pub unsafe fn void(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<()> {
        unsafe {
            (self.f().v1_6.CallVoidMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check()
        }
    }
    pub unsafe fn int(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<jint> {
        unsafe {
            let r = (self.f().v1_6.CallIntMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn yes(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<bool> {
        unsafe {
            let r = (self.f().v1_6.CallBooleanMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn long(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<jlong> {
        unsafe {
            let r = (self.f().v1_6.CallLongMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn float(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<f32> {
        unsafe {
            let r = (self.f().v1_6.CallFloatMethodA)(self.0, o, self.on(o, name)?, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    /// the method as the class named has it, for a native method of ours that takes its place
    pub unsafe fn above(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<()> {
        unsafe {
            let (k, m) = self.member(name, false)?;
            (self.f().v1_6.CallNonvirtualVoidMethodA)(self.0, o, k, m as jmethodID, args.as_ptr());
            self.check()
        }
    }
    pub unsafe fn above_obj(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<jobject> {
        unsafe {
            let (k, m) = self.member(name, false)?;
            let r = (self.f().v1_6.CallNonvirtualObjectMethodA)(self.0, o, k, m as jmethodID, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn above_yes(&self, o: jobject, name: &'static str, args: &[jvalue]) -> Res<bool> {
        unsafe {
            let (k, m) = self.member(name, false)?;
            let r = (self.f().v1_6.CallNonvirtualBooleanMethodA)(self.0, o, k, m as jmethodID, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn s_obj(&self, name: &'static str, args: &[jvalue]) -> Res<jobject> {
        unsafe {
            let (k, m) = self.member(name, true)?;
            let r = (self.f().v1_6.CallStaticObjectMethodA)(self.0, k, m as jmethodID, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn s_yes(&self, name: &'static str, args: &[jvalue]) -> Res<bool> {
        unsafe {
            let (k, m) = self.member(name, true)?;
            let r = (self.f().v1_6.CallStaticBooleanMethodA)(self.0, k, m as jmethodID, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn s_int(&self, name: &'static str, args: &[jvalue]) -> Res<jint> {
        unsafe {
            let (k, m) = self.member(name, true)?;
            let r = (self.f().v1_6.CallStaticIntMethodA)(self.0, k, m as jmethodID, args.as_ptr());
            self.check().map(|_| r)
        }
    }
    pub unsafe fn field_int(&self, o: jobject, name: &'static str) -> Res<jint> {
        unsafe {
            let m = self.on(o, name)?;
            let r = (self.f().v1_6.GetIntField)(self.0, o, m as jfieldID);
            self.check().map(|_| r)
        }
    }
    pub unsafe fn field_obj(&self, o: jobject, name: &'static str) -> Res<jobject> {
        unsafe {
            let m = self.on(o, name)?;
            let r = (self.f().v1_6.GetObjectField)(self.0, o, m as jfieldID);
            self.check().map(|_| r)
        }
    }
    pub unsafe fn set_field_obj(&self, o: jobject, name: &'static str, v: jobject) -> Res<()> {
        unsafe {
            let m = self.on(o, name)?;
            (self.f().v1_6.SetObjectField)(self.0, o, m as jfieldID, v);
            self.check()
        }
    }
    /// bytes, as Java has them, and back
    pub unsafe fn bytes(&self, b: &[u8]) -> Res<jobject> {
        unsafe {
            let a = (self.f().v1_6.NewByteArray)(self.0, b.len() as jsize);
            self.check()?;
            (self.f().v1_6.SetByteArrayRegion)(self.0, a, 0, b.len() as jsize, b.as_ptr() as *const jbyte);
            self.check().map(|_| a)
        }
    }
    pub unsafe fn bytes_of(&self, a: jobject) -> Vec<u8> {
        if a.is_null() {
            return vec![];
        }
        unsafe {
            let n = (self.f().v1_6.GetArrayLength)(self.0, a).max(0);
            let mut v = vec![0u8; n as usize];
            (self.f().v1_6.GetByteArrayRegion)(self.0, a, 0, n, v.as_mut_ptr() as *mut jbyte);
            let _ = self.check();
            v
        }
    }
    pub unsafe fn field_float(&self, o: jobject, name: &'static str) -> Res<f32> {
        unsafe {
            let m = self.on(o, name)?;
            let r = (self.f().v1_6.GetFloatField)(self.0, o, m as jfieldID);
            self.check().map(|_| r)
        }
    }
    pub unsafe fn s_field_obj(&self, name: &'static str) -> Res<jobject> {
        unsafe {
            let (k, m) = self.member(name, true)?;
            let r = (self.f().v1_6.GetStaticObjectField)(self.0, k, m as jfieldID);
            self.check().map(|_| r)
        }
    }
    pub unsafe fn system_service(&self, ctx: jobject, name: &str) -> Res<jobject> {
        unsafe {
            let s = self.obj(ctx, "android/content/Context.getSystemService(Ljava/lang/String;)Ljava/lang/Object;", &[l(self.string(name))])?;
            if s.is_null() { Err(format!("no {} service", name)) } else { Ok(s) }
        }
    }
    /// kept beyond this call; `drop_ref` gives it back
    pub unsafe fn keep(&self, o: jobject) -> usize {
        unsafe { (self.f().v1_6.NewGlobalRef)(self.0, o) as usize }
    }
    pub unsafe fn drop_ref(&self, o: usize) {
        if o != 0 {
            unsafe { (self.f().v1_6.DeleteGlobalRef)(self.0, o as jobject) }
        }
    }
    /// what `f` makes in Java is given back when it ends
    pub unsafe fn frame<R>(&self, f: impl FnOnce(&Env) -> Res<R>) -> Res<R> {
        unsafe {
            if (self.f().v1_6.PushLocalFrame)(self.0, 48) != 0 {
                let _ = self.check();
                return Err("no room in Java".into());
            }
            let r = f(self);
            (self.f().v1_6.PopLocalFrame)(self.0, null_mut());
            r
        }
    }
    pub unsafe fn vm(&self) -> usize {
        let mut vm: *mut JavaVM = null_mut();
        unsafe { (self.f().v1_6.GetJavaVM)(self.0, &mut vm) };
        vm as usize
    }
}

/// run `f` on this thread, whether Java knows it already or not
pub fn attached<R>(vm: usize, f: impl FnOnce(&Env) -> Res<R>) -> Res<R> {
    let vm = vm as *mut JavaVM;
    if vm.is_null() {
        return Err("no VM".into());
    }
    let mut env: *mut c_void = null_mut();
    unsafe {
        let known = ((**vm).v1_2.GetEnv)(vm, &mut env, JNI_VERSION_1_6) == 0 && !env.is_null();
        if !known && (((**vm).v1_4.AttachCurrentThread)(vm, &mut env, null_mut()) != 0 || env.is_null()) {
            return Err("attach failed".into());
        }
        let e = Env(env as *mut JNIEnv);
        let r = e.frame(f);
        if !known {
            ((**vm).v1_4.DetachCurrentThread)(vm);
        }
        r
    }
}
/// `attached`, with the app's activity
pub fn with<R>(app: &Droid, f: impl FnOnce(&Env, jobject) -> Res<R>) -> Res<R> {
    let act = app.activity_as_ptr() as jobject;
    if act.is_null() {
        return Err("no activity".into());
    }
    attached(app.vm_as_ptr() as usize, |e| f(e, act))
}
/// `with`, later on Android's own thread, which alone may touch what is on the screen
pub fn on_ui(app: &Droid, f: impl FnOnce(&Env, jobject) -> Res<()> + Send + 'static) {
    let a = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let _ = with(&a, f);
    }));
}
/// (Android's thread) the clock and the other signs of the phone's own bars over this window: dark ones, or light ones
pub unsafe fn dark_signs(e: &Env, window: jobject, dark: bool) -> Res<()> {
    unsafe {
        let decor = e.obj(window, "android/view/Window.getDecorView()Landroid/view/View;", &[])?;
        if sdk() >= 30 {
            // APPEARANCE_LIGHT_STATUS_BARS and _NAVIGATION_BARS
            const BOTH: i32 = 8 | 16;
            let c = e.obj(window, "30:android/view/Window.getInsetsController()Landroid/view/WindowInsetsController;", &[])?;
            return e.void(c, "30:android/view/WindowInsetsController.setSystemBarsAppearance(II)V", &[i(if dark { BOTH } else { 0 }), i(BOTH)]);
        }
        // SYSTEM_UI_FLAG_LIGHT_STATUS_BAR and _NAVIGATION_BAR
        e.void(decor, "android/view/View.setSystemUiVisibility(I)V", &[i(if dark { 0x2000 | 0x10 } else { 0 })])
    }
}
