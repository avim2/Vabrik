// The phone's side of Google's push service without Google's library (push.rs has the rest): an https question to their service for
// installations; a request to Play services for an address, by a broadcast that takes along a Messenger for the answer (Reply); and
// Push, which Android calls with what came, also when the app is not running. Where that way is written down: Google's own
// firebase-android-sdk (GmsRpc.java, FirebaseInstallationServiceClient.java) and microG's InstanceIdRpc.java.
use crate::droid::{intent, post, ONE};
use crate::jvm::{i, l, with, z, Droid, Env, Res, NONE};
use crate::push::{self, Book, Came, Facts, Phone, Said, NO_PLAY};
use jni_sys::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;

const GMS: &str = "com.google.android.gms";
/// the only place this app asks over the internet, beside the owner's own PC and relay
const FIS: &str = "https://firebaseinstallations.googleapis.com/v1/";
/// an answer is a few hundred letters
const MOST: usize = 100_000;

pub struct Play {
    pub app: Droid,
}
impl Phone for Play {
    fn ask(&self, how: &str, path: &str, head: &[(&str, &str)], body: Option<&serde_json::Value>) -> Result<(u16, String), String> {
        with(&self.app, |e, _| unsafe { https(e, how, &format!("{}{}", FIS, path), head, body.map(|b| b.to_string())) })
    }
    fn register(&self, extras: &[(&str, &str)]) -> Result<String, String> {
        // Play services answer the first time with a Messenger of their own, to be asked through that (seen with 23.18)
        for _ in 0..2 {
            static N: AtomicU32 = AtomicU32::new(1);
            let n = N.fetch_add(1, Ordering::SeqCst).to_string();
            let (tx, rx) = channel();
            *WAITS.lock().unwrap_or_else(|e| e.into_inner()) = Some((n.clone(), tx));
            with(&self.app, |e, act| unsafe { request(e, act, &n, extras) })?;
            match rx.recv_timeout(Duration::from_secs(30)).map_err(|_| "TIMEOUT")? {
                Said::Address(a) => return Ok(a),
                Said::No(why) => return Err(why),
                Said::AskThere => {}
            }
        }
        Err("SERVICE_NOT_AVAILABLE".into())
    }
    fn facts(&self) -> Result<Facts, String> {
        with(&self.app, |e, act| unsafe {
            let pm = e.obj(act, "android/content/Context.getPackageManager()Landroid/content/pm/PackageManager;", &[])?;
            // (Google's own programs alone have this permission)
            let may = e.int(pm, "android/content/pm/PackageManager.checkPermission(Ljava/lang/String;Ljava/lang/String;)I", &[l(e.string("com.google.android.c2dm.permission.SEND")), l(e.string(GMS))])?;
            let of = |name: &str, what: i32| e.obj(pm, "android/content/pm/PackageManager.getPackageInfo(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;", &[l(e.string(name)), i(what)]);
            let play = of(GMS, 0).ok().filter(|p| may == 0 && !p.is_null()).ok_or(NO_PLAY)?;
            let package = e.text_of(act, "android/content/Context.getPackageName()Ljava/lang/String;", &[])?;
            // GET_SIGNATURES: the certificate this app is signed with
            let me = of(&package, 0x40)?;
            let signs = e.field_obj(me, "android/content/pm/PackageInfo.signatures:[Landroid/content/pm/Signature;")?;
            if signs.is_null() || (e.f().v1_6.GetArrayLength)(e.0, signs) == 0 {
                return Err("The app's certificate could not be read.".into());
            }
            let sign = (e.f().v1_6.GetObjectArrayElement)(e.0, signs, 0);
            e.check()?;
            let cert = e.obj(sign, "android/content/pm/Signature.toByteArray()[B", &[])?;
            let sha = e.s_obj("java/security/MessageDigest.getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;", &[l(e.string("SHA-1"))])?;
            let cert = e.obj(sha, "java/security/MessageDigest.digest([B)[B", &[l(cert)])?;
            Ok(Facts {
                play: e.field_int(play, "android/content/pm/PackageInfo.versionCode:I")?.to_string(),
                android: crate::jvm::sdk().to_string(),
                code: e.field_int(me, "android/content/pm/PackageInfo.versionCode:I")?.to_string(),
                version: e.text(e.field_obj(me, "android/content/pm/PackageInfo.versionName:Ljava/lang/String;")?),
                cert: odlink::hex(&e.bytes_of(cert)).to_uppercase(),
                package,
            })
        })
    }
}

unsafe fn https(e: &Env, how: &str, url: &str, head: &[(&str, &str)], body: Option<String>) -> Res<(u16, String)> {
    unsafe {
        let u = e.new("java/net/URL.<init>(Ljava/lang/String;)V", &[l(e.string(url))])?;
        let c = e.obj(u, "java/net/URL.openConnection()Ljava/net/URLConnection;", &[])?;
        if !(e.f().v1_6.IsInstanceOf)(e.0, c, e.class("javax/net/ssl/HttpsURLConnection")?) {
            return Err("not https".into());
        }
        e.void(c, "java/net/HttpURLConnection.setRequestMethod(Ljava/lang/String;)V", &[l(e.string(how))])?;
        e.void(c, "java/net/HttpURLConnection.setInstanceFollowRedirects(Z)V", &[z(false)])?;
        e.void(c, "java/net/URLConnection.setUseCaches(Z)V", &[z(false)])?;
        e.void(c, "java/net/URLConnection.setConnectTimeout(I)V", &[i(15_000)])?;
        e.void(c, "java/net/URLConnection.setReadTimeout(I)V", &[i(15_000)])?;
        for (k, v) in head.iter().chain(&[("Content-Type", "application/json"), ("Accept", "application/json")]) {
            e.void(c, "java/net/URLConnection.setRequestProperty(Ljava/lang/String;Ljava/lang/String;)V", &[l(e.string(k)), l(e.string(v))])?;
        }
        if let Some(b) = body {
            e.void(c, "java/net/URLConnection.setDoOutput(Z)V", &[z(true)])?;
            let o = e.obj(c, "java/net/URLConnection.getOutputStream()Ljava/io/OutputStream;", &[])?;
            e.void(o, "java/io/OutputStream.write([B)V", &[l(e.bytes(b.as_bytes())?)])?;
            e.void(o, "java/io/OutputStream.close()V", &[])?;
        }
        let status = e.int(c, "java/net/HttpURLConnection.getResponseCode()I", &[])?;
        let from = if status < 400 { e.obj(c, "java/net/URLConnection.getInputStream()Ljava/io/InputStream;", &[])? } else { e.obj(c, "java/net/HttpURLConnection.getErrorStream()Ljava/io/InputStream;", &[])? };
        let mut all = vec![];
        if !from.is_null() {
            let buf = e.bytes(&[0; 8192])?;
            loop {
                let n = e.int(from, "java/io/InputStream.read([B)I", &[l(buf)])?;
                if n <= 0 || all.len() > MOST {
                    break;
                }
                all.extend_from_slice(&e.bytes_of(buf)[..n as usize]);
            }
        }
        e.void(c, "java/net/HttpURLConnection.disconnect()V", &[])?;
        Ok((status as u16, String::from_utf8_lossy(&all).into_owned()))
    }
}

// ---------------------------------------------------------------- Play services
/// the request that is out: its number, and who waits. (push.rs asks one thing at a time)
static WAITS: Mutex<Option<(String, Sender<Said>)>> = Mutex::new(None);
/// Play services' own Messenger, where they gave one (a kept object)
static THEIRS: AtomicUsize = AtomicUsize::new(0);

unsafe fn request(e: &Env, act: jobject, n: &str, extras: &[(&str, &str)]) -> Res<()> {
    unsafe {
        let it = intent(e, "com.google.iid.TOKEN_REQUEST")?;
        e.obj(it, "android/content/Intent.setPackage(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string(GMS))])?;
        let kid = format!("|ID|{}|", n);
        for (k, v) in extras.iter().chain(&[("kid", kid.as_str())]) {
            e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string(k)), l(e.string(v))])?;
        }
        // who asks: Android vouches for the maker of a PendingIntent. This one leads nowhere, as in Google's library (FLAG_IMMUTABLE)
        let nowhere = intent(e, "app.vabrik.phone.NOWHERE")?;
        e.obj(nowhere, "android/content/Intent.setPackage(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("com.google.example.invalidpackage"))])?;
        let who = e.s_obj("android/app/PendingIntent.getBroadcast(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;", &[l(act), i(0), l(nowhere), i(0x0400_0000)])?;
        let main = e.s_obj("android/os/Looper.getMainLooper()Landroid/os/Looper;", &[])?;
        let hears = e.new_mine(e.mine(act, "Reply")?, "(Landroid/os/Looper;)V", &[l(main)])?;
        let back = e.new("android/os/Messenger.<init>(Landroid/os/Handler;)V", &[l(hears)])?;
        for (k, o) in [("app", who), ("google.messenger", back)] {
            e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;", &[l(e.string(k)), l(o)])?;
        }
        let there = THEIRS.swap(0, Ordering::SeqCst);
        if there == 0 {
            return e.void(act, "android/content/Context.sendBroadcast(Landroid/content/Intent;)V", &[l(it)]);
        }
        let m = e.s_obj("android/os/Message.obtain()Landroid/os/Message;", &[])?;
        e.set_field_obj(m, "android/os/Message.obj:Ljava/lang/Object;", it)?;
        let r = e.void(there as jobject, "android/os/Messenger.send(Landroid/os/Message;)V", &[l(m)]);
        e.drop_ref(there);
        r
    }
}
/// the answer, on Android's main thread
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Reply_handleMessage(env: *mut JNIEnv, _: jobject, m: jobject) {
    let e = Env(env);
    let _ = unsafe { e.frame(|e| heard(e, m)) };
}
unsafe fn heard(e: &Env, m: jobject) -> Res<()> {
    unsafe {
        let it = e.field_obj(m, "android/os/Message.obj:Ljava/lang/Object;")?;
        if it.is_null() || !(e.f().v1_6.IsInstanceOf)(e.0, it, e.class("android/content/Intent")?) {
            return Ok(());
        }
        let get = |k: &str| e.text_of(it, "android/content/Intent.getStringExtra(Ljava/lang/String;)Ljava/lang/String;", &[l(e.string(k))]);
        let (address, error) = (get("registration_id")?, get("error")?);
        let mut waits = WAITS.lock().unwrap_or_else(|e| e.into_inner());
        let theirs = e.obj(it, "android/content/Intent.getParcelableExtra(Ljava/lang/String;)Landroid/os/Parcelable;", &[l(e.string("google.messenger"))]).unwrap_or(NONE);
        let there = !theirs.is_null() && (e.f().v1_6.IsInstanceOf)(e.0, theirs, e.class("android/os/Messenger")?);
        let Some(said) = waits.as_ref().and_then(|(id, _)| push::said(id, &address, &error, there)) else { return Ok(()) };
        if said == Said::AskThere {
            THEIRS.store(e.keep(theirs), Ordering::SeqCst);
        }
        if let Some((_, tx)) = waits.take() {
            let _ = tx.send(said);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- what comes
/// Android calls this with what Google brought, on the main thread, and starts the app's program for it if need be (without its
/// window: nothing of the app itself runs then). Only a holder of Google's permission may send here (the packer's manifest)
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Push_onReceive(env: *mut JNIEnv, me: jobject, ctx: jobject, it: jobject) {
    let e = Env(env);
    let _ = unsafe { e.frame(|e| brought(e, me, ctx, it)) };
}
unsafe fn brought(e: &Env, me: jobject, ctx: jobject, it: jobject) -> Res<()> {
    unsafe {
        // Play services wait for this (RESULT_OK), whatever it was
        if e.yes(me, "android/content/BroadcastReceiver.isOrderedBroadcast()Z", &[])? {
            e.void(me, "android/content/BroadcastReceiver.setResultCode(I)V", &[i(-1)])?;
        }
        let get = |k: &str| e.text_of(it, "android/content/Intent.getStringExtra(Ljava/lang/String;)Ljava/lang/String;", &[l(e.string(k))]);
        // (the folder of the app's own files: store.rs)
        let dir = e.obj(ctx, "android/content/Context.getFilesDir()Ljava/io/File;", &[])?;
        let book = Book::new(&PathBuf::from(e.text_of(dir, "java/io/File.getAbsolutePath()Ljava/lang/String;", &[])?));
        let Some(c) = push::brought(&book, |k| get(k).unwrap_or_default(), push::now_ms()) else { return Ok(()) };
        let nm = e.system_service(ctx, "notification")?;
        let (name, up) = match c {
            Came::Show(name, title, text) => {
                post(e, ctx, nm, &name, &title, &text)?;
                (name, true)
            }
            Came::Gone(name) => {
                e.void(nm, "android/app/NotificationManager.cancel(Ljava/lang/String;I)V", &[l(e.string(&name)), i(ONE)])?;
                (name, false)
            }
        };
        // the app, if it runs, takes the notice down when it is done
        HUNG.lock().unwrap_or_else(|e| e.into_inner()).push((name, up));
        crate::droid::wake();
        Ok(())
    }
}
/// the notices that were put up (true) or taken down here since the app asked last
static HUNG: Mutex<Vec<(String, bool)>> = Mutex::new(vec![]);
pub fn hung() -> Vec<(String, bool)> {
    std::mem::take(&mut *HUNG.lock().unwrap_or_else(|e| e.into_inner()))
}
