// What only Android does for the app, each a few calls into Java (jvm.rs): choosing files, photos, or taking one; the clipboard,
// sharing and opening an address; emoji drawn by Android; notices. platform.rs offers them to the app's screens.
//
// Android's pickers and its camera answer to an activity's onActivityResult, which a NativeActivity does not pass on: a second,
// invisible activity of this app (Pick) asks and gets the answer. It is told in its Intent what to ask for. Another one (Tap)
// is what a tapped notice opens.
use crate::jvm::{self, attached, f, i, j, l, with, z, Droid, Env, Res, NONE};
use crate::platform::{Found, Picked};
use jni_sys::*;
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub const NO_PICKER: &str = "This phone did not open its file picker.";
/// what the picker was opened for, where its answer goes, and how to say so. One picker is open at a time
#[allow(clippy::type_complexity)]
pub static ASKED: Mutex<Option<(String, Arc<Mutex<Found>>, Arc<dyn Fn() + Send + Sync>)>> = Mutex::new(None);
/// Android ended the app behind the picker (short of memory) and started it again: nobody remembers what the files were for
pub static LATE: AtomicBool = AtomicBool::new(false);
/// where the camera puts the photo it was asked for (a kept Uri)
static PHOTO: AtomicUsize = AtomicUsize::new(0);

pub fn answer(r: Result<Picked, String>) {
    match &*ASKED.lock().unwrap_or_else(|e| e.into_inner()) {
        Some((place, found, wake)) => {
            found.lock().unwrap_or_else(|e| e.into_inner()).push((place.clone(), r));
            wake();
        }
        None => LATE.store(true, Ordering::SeqCst),
    }
}

// ---------------------------------------------------------------- choosing files and photos
/// what Pick asks for
#[derive(Clone, Copy, PartialEq)]
pub enum Ask {
    Files = 1,
    Photos = 2,
    Camera = 3,
}
const WHAT: &str = "app.vabrik.phone.what";
/// how many photos at once
const MOST: i32 = 20;

/// open the picker's activity over this one
pub fn pick(app: &Droid, what: Ask) -> Res<()> {
    with(app, |e, act| unsafe {
        let it = e.new("android/content/Intent.<init>()V", &[])?;
        e.obj(it, "android/content/Intent.setClassName(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;", &[l(act), l(e.string("app.vabrik.phone.Pick"))])?;
        e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;I)Landroid/content/Intent;", &[l(e.string(WHAT)), i(what as i32)])?;
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)])
    })
}
pub(crate) unsafe fn intent(e: &Env, action: &str) -> Res<jobject> {
    unsafe { e.new("android/content/Intent.<init>(Ljava/lang/String;)V", &[l(e.string(action))]) }
}
unsafe fn extra(e: &Env, it: jobject, key: &str, on: bool) -> Res<()> {
    unsafe { e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Z)Landroid/content/Intent;", &[l(e.string(key)), z(on)]).map(|_| ()) }
}
unsafe fn ask(e: &Env, me: jobject, it: jobject, what: Ask) -> Res<()> {
    unsafe { e.void(me, "android/app/Activity.startActivityForResult(Landroid/content/Intent;I)V", &[l(it), i(what as i32)]) }
}
/// the file picker, for files of any kind or for pictures and films
unsafe fn ask_files(e: &Env, me: jobject, what: Ask) -> Res<()> {
    unsafe {
        let it = intent(e, "android.intent.action.OPEN_DOCUMENT")?;
        e.obj(it, "android/content/Intent.addCategory(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("android.intent.category.OPENABLE"))])?;
        e.obj(it, "android/content/Intent.setType(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("*/*"))])?;
        extra(e, it, "android.intent.extra.ALLOW_MULTIPLE", true)?;
        if what == Ask::Photos {
            let l2 = (e.f().v1_6.NewObjectArray)(e.0, 2, e.class("java/lang/String")?, e.string("image/*"));
            e.check()?;
            (e.f().v1_6.SetObjectArrayElement)(e.0, l2, 1, e.string("video/*"));
            e.check()?;
            e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("android.intent.extra.MIME_TYPES")), l(l2)])?;
        }
        ask(e, me, it, what)
    }
}
/// the photo picker (Android 13; some older phones have it too): it shows photos and films, and the app may read only those tapped
unsafe fn ask_photos(e: &Env, me: jobject) -> Res<()> {
    unsafe {
        let it = intent(e, "android.provider.action.PICK_IMAGES")?;
        let most = e.s_int("33:android/provider/MediaStore.getPickImagesMaxLimit()I", &[]).unwrap_or(MOST).min(MOST);
        if most > 1 {
            e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;I)Landroid/content/Intent;", &[l(e.string("android.provider.extra.PICK_IMAGES_MAX")), i(most)])?;
        }
        ask(e, me, it, Ask::Photos)
    }
}
/// the phone's own camera app takes a photo into a place this app made among the phone's pictures (Android 10 and later let an app
/// do that without a permission). From there it is copied, and nothing stays behind
unsafe fn ask_camera(e: &Env, me: jobject) -> Res<()> {
    unsafe {
        let cv = e.new("android/content/ContentValues.<init>()V", &[])?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let when = e.s_obj("android/text/format/DateFormat.format(Ljava/lang/CharSequence;J)Ljava/lang/CharSequence;", &[l(e.string("yyyy-MM-dd HH.mm.ss")), j(now)])?;
        let when = e.text_of(when, "java/lang/Object.toString()Ljava/lang/String;", &[])?;
        for (k, v) in [("_display_name", format!("Photo {}.jpg", when)), ("mime_type", "image/jpeg".into())] {
            e.void(cv, "android/content/ContentValues.put(Ljava/lang/String;Ljava/lang/String;)V", &[l(e.string(k)), l(e.string(&v))])?;
        }
        let place = e.s_field_obj("android/provider/MediaStore$Images$Media.EXTERNAL_CONTENT_URI:Landroid/net/Uri;")?;
        let uri = e.obj(resolver(e, me)?, "android/content/ContentResolver.insert(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;", &[l(place), l(cv)])?;
        if uri.is_null() {
            return Err("no place for a photo".into());
        }
        forget_photo(e, me, PHOTO.swap(e.keep(uri), Ordering::SeqCst));
        let it = intent(e, "android.media.action.IMAGE_CAPTURE")?;
        e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;", &[l(e.string("output")), l(uri)])?;
        // FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION: this one picture, for the camera
        e.obj(it, "android/content/Intent.addFlags(I)Landroid/content/Intent;", &[i(3)])?;
        ask(e, me, it, Ask::Camera)
    }
}
/// places for photos that were never given back, because the app ended behind the camera
pub fn tidy(app: &Droid) {
    if jvm::sdk() >= 29 {
        let _ = with(app, |e, act| unsafe {
            let place = e.s_field_obj("android/provider/MediaStore$Images$Media.EXTERNAL_CONTENT_URI:Landroid/net/Uri;")?;
            let own = (e.f().v1_6.NewObjectArray)(e.0, 1, e.class("java/lang/String")?, e.string("app.vabrik.phone"));
            e.check()?;
            // (a picture that the owner saved is among the pictures too, and it stays: those lie in Download)
            let which = "owner_package_name=? AND relative_path NOT LIKE 'Download/%'";
            e.int(resolver(e, act)?, "android/content/ContentResolver.delete(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I", &[l(place), l(e.string(which)), l(own)])
        });
    }
}
/// the place among the phone's pictures is given back
unsafe fn forget_photo(e: &Env, act: jobject, kept: usize) {
    if kept != 0 {
        unsafe {
            if let Ok(cr) = resolver(e, act) {
                let _ = e.int(cr, "android/content/ContentResolver.delete(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I", &[l(kept as jobject), l(NONE), l(NONE)]);
            }
            e.drop_ref(kept);
        }
    }
}
unsafe fn resolver(e: &Env, act: jobject) -> Res<jobject> {
    unsafe { e.obj(act, "android/content/Context.getContentResolver()Landroid/content/ContentResolver;", &[]) }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Pick_onCreate(env: *mut JNIEnv, me: jobject, state: jobject) {
    let e = Env(env);
    let mut what = 0;
    let mut go = || unsafe {
        e.above(me, "android/app/Activity.onCreate(Landroid/os/Bundle;)V", &[l(state)])?;
        // (made again after the phone was turned: the picker is still open, and its answer comes here)
        if !state.is_null() {
            return Ok(());
        }
        let it = e.obj(me, "android/app/Activity.getIntent()Landroid/content/Intent;", &[])?;
        what = e.int(it, "android/content/Intent.getIntExtra(Ljava/lang/String;I)I", &[l(e.string(WHAT)), i(1)])?;
        match what {
            2 => ask_photos(&e, me).or_else(|_| ask_files(&e, me, Ask::Photos)),
            3 => ask_camera(&e, me),
            _ => ask_files(&e, me, Ask::Files),
        }
    };
    let r: Res<()> = go();
    if r.is_err() {
        answer(Err(if what == 3 { "This phone did not open its camera.".into() } else { NO_PICKER.into() }));
        unsafe {
            forget_photo(&e, me, PHOTO.swap(0, Ordering::SeqCst));
            finish(&e, me)
        };
    }
}
/// the files that were tapped are opened while this activity may read them (its right to them ends with it), off the UI
/// thread, because one from a cloud drive is fetched first
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Pick_onActivityResult(env: *mut JNIEnv, me: jobject, asked: jint, result: jint, data: jobject) {
    let e = Env(env);
    // RESULT_OK
    let ok = result == -1;
    let camera = asked == Ask::Camera as i32;
    let uris = || unsafe {
        if camera {
            let kept = PHOTO.swap(0, Ordering::SeqCst);
            if !ok || kept == 0 {
                forget_photo(&e, me, kept);
                // (the app was ended behind the camera: the photo is gone, and the owner should hear it)
                return if ok { Err("late".into()) } else { Ok(vec![]) };
            }
            return Ok(vec![kept]);
        }
        if !ok || data.is_null() {
            return Ok(vec![]);
        }
        let clip = e.obj(data, "android/content/Intent.getClipData()Landroid/content/ClipData;", &[])?;
        let mut out = vec![];
        if clip.is_null() {
            out.push(e.obj(data, "android/content/Intent.getData()Landroid/net/Uri;", &[])?);
        } else {
            for n in 0..e.int(clip, "android/content/ClipData.getItemCount()I", &[])? {
                let item = e.obj(clip, "android/content/ClipData.getItemAt(I)Landroid/content/ClipData$Item;", &[i(n)])?;
                out.push(e.obj(item, "android/content/ClipData$Item.getUri()Landroid/net/Uri;", &[])?);
                (e.f().v1_6.DeleteLocalRef)(e.0, item);
            }
        }
        // (kept beyond this call, for the thread below)
        Ok(out.into_iter().filter(|u| !u.is_null()).map(|u| e.keep(u)).collect())
    };
    let r: Res<Vec<usize>> = uris();
    match r {
        Ok(uris) if !uris.is_empty() => {
            let (act, vm) = unsafe { (e.keep(me), e.vm()) };
            std::thread::spawn(move || {
                let _ = attached(vm, |e| unsafe {
                    for u in uris {
                        // (what one file needs of the VM is given back before the next)
                        let got = e.frame(|e| open(e, act as jobject, u as jobject));
                        if camera {
                            answer(got.and_then(|p| own_copy(e, act as jobject, p)));
                            forget_photo(e, act as jobject, u);
                        } else {
                            answer(got);
                            e.drop_ref(u);
                        }
                    }
                    finish(e, act as jobject);
                    e.drop_ref(act);
                    Ok(())
                });
            });
        }
        Ok(_) => unsafe { finish(&e, me) },
        Err(w) => {
            answer(Err(if w == "late" { "The photo did not come through. Take it again.".into() } else { "The phone did not say which files were chosen.".into() }));
            unsafe { finish(&e, me) }
        }
    }
}
unsafe fn finish(e: &Env, act: jobject) {
    unsafe {
        let _ = e.void(act, "android/app/Activity.finish()V", &[]);
    }
}
/// one chosen file: its name as its place calls it, and the file itself
unsafe fn open(e: &Env, act: jobject, uri: jobject) -> Result<Picked, String> {
    unsafe {
        let cr = resolver(e, act)?;
        let (name, about) = about(e, cr, uri).unwrap_or_default();
        let name = if name.is_empty() { "file".to_string() } else { name };
        let bad = |_| format!("{} could not be opened on this phone.", name);
        let pfd = e
            .obj(cr, "android/content/ContentResolver.openFileDescriptor(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;", &[l(uri), l(e.string("r"))])
            .map_err(bad)?;
        if pfd.is_null() {
            return Err(bad(String::new()));
        }
        let fd = e.int(pfd, "android/os/ParcelFileDescriptor.detachFd()I", &[]).map_err(bad)?;
        let file = std::fs::File::from_raw_fd(fd);
        let bytes = file.metadata().ok().filter(|m| m.is_file() && m.len() > 0).map(|m| m.len()).or(about);
        Ok(Picked { name, bytes, file })
    }
}
/// a taken photo in a file of this app's own, which has no name any more as soon as it is open
unsafe fn own_copy(e: &Env, act: jobject, mut p: Picked) -> Result<Picked, String> {
    let bad = |_| "The photo could not be read. Take it again.".to_string();
    unsafe {
        let dir = e.obj(act, "android/content/Context.getCacheDir()Ljava/io/File;", &[])?;
        let dir = e.text_of(dir, "java/io/File.getPath()Ljava/lang/String;", &[])?;
        let to = std::path::Path::new(&dir).join("photo.tmp");
        let bytes = std::fs::File::create(&to).and_then(|mut f| std::io::copy(&mut p.file, &mut f));
        let file = std::fs::File::open(&to);
        let _ = std::fs::remove_file(&to);
        let (bytes, file) = (bytes.map_err(bad)?, file.map_err(bad)?);
        if bytes == 0 {
            return Err("The camera gave no photo. Take it again.".into());
        }
        Ok(Picked { bytes: Some(bytes), file, ..p })
    }
}
unsafe fn about(e: &Env, cr: jobject, uri: jobject) -> Res<(String, Option<u64>)> {
    unsafe {
        let none = l(NONE);
        let c = e.obj(
            cr,
            "android/content/ContentResolver.query(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            &[l(uri), none, none, none, none],
        )?;
        if c.is_null() {
            return Ok(Default::default());
        }
        let col = |n: &str| e.int(c, "android/database/Cursor.getColumnIndex(Ljava/lang/String;)I", &[l(e.string(n))]);
        let mut out = (String::new(), None);
        if e.yes(c, "android/database/Cursor.moveToFirst()Z", &[])? {
            let (n, b) = (col("_display_name")?, col("_size")?);
            if n >= 0 {
                out.0 = e.text_of(c, "android/database/Cursor.getString(I)Ljava/lang/String;", &[i(n)])?;
            }
            if b >= 0 && !e.yes(c, "android/database/Cursor.isNull(I)Z", &[i(b)])? {
                out.1 = Some(e.long(c, "android/database/Cursor.getLong(I)J", &[i(b)])?).filter(|v| *v > 0).map(|v| v as u64);
            }
        }
        e.void(c, "android/database/Cursor.close()V", &[])?;
        Ok(out)
    }
}

// ---------------------------------------------------------------- clipboard, share, addresses
pub fn copy(app: &Droid, text: &str) -> Res<()> {
    with(app, |e, act| unsafe {
        let cm = e.system_service(act, "clipboard")?;
        let clip = e.s_obj("android/content/ClipData.newPlainText(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;", &[l(e.string("Vabrik")), l(e.string(text))])?;
        e.void(cm, "android/content/ClipboardManager.setPrimaryClip(Landroid/content/ClipData;)V", &[l(clip)])
    })
}
/// (Android gives it only to the app that is on the screen, and shows the owner that it did)
pub fn paste(app: &Droid) -> Res<String> {
    with(app, |e, act| unsafe {
        let cm = e.system_service(act, "clipboard")?;
        let clip = e.obj(cm, "android/content/ClipboardManager.getPrimaryClip()Landroid/content/ClipData;", &[])?;
        if clip.is_null() || e.int(clip, "android/content/ClipData.getItemCount()I", &[])? == 0 {
            return Err("empty".into());
        }
        let item = e.obj(clip, "android/content/ClipData.getItemAt(I)Landroid/content/ClipData$Item;", &[i(0)])?;
        e.text_of(item, "android/content/ClipData$Item.coerceToText(Landroid/content/Context;)Ljava/lang/CharSequence;", &[l(act)])
    })
}
/// Android's list of apps that can take a text
pub fn share(app: &Droid, text: &str) -> Res<()> {
    with(app, |e, act| unsafe {
        let it = intent(e, "android.intent.action.SEND")?;
        e.obj(it, "android/content/Intent.setType(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("text/plain"))])?;
        e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("android.intent.extra.TEXT")), l(e.string(text))])?;
        let ask = e.s_obj("android/content/Intent.createChooser(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;", &[l(it), l(NONE)])?;
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(ask)])
    })
}
/// what a file of this name is, in Android's words
unsafe fn mime(e: &Env, name: &str) -> Res<String> {
    unsafe {
        let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
        let map = e.s_obj("android/webkit/MimeTypeMap.getSingleton()Landroid/webkit/MimeTypeMap;", &[])?;
        let m = e.obj(map, "android/webkit/MimeTypeMap.getMimeTypeFromExtension(Ljava/lang/String;)Ljava/lang/String;", &[l(e.string(&ext))])?;
        Ok(if m.is_null() { "application/octet-stream".into() } else { e.text(m) })
    }
}
/// a file of the app's own as a new one in the phone's Downloads (Android 10 and later: no permission is needed for that)
pub fn keep(app: &Droid, from: &std::path::Path, name: &str) -> Result<String, String> {
    const DEL: &str = "android/content/ContentResolver.delete(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I";
    let mut why = "This phone did not take it into its Downloads.".to_string();
    let r = with(app, |e, act| unsafe {
        let cr = resolver(e, act)?;
        let flag = |cv: jobject, on: i32| {
            let n = e.s_obj("java/lang/Integer.valueOf(I)Ljava/lang/Integer;", &[i(on)])?;
            e.void(cv, "android/content/ContentValues.put(Ljava/lang/String;Ljava/lang/Integer;)V", &[l(e.string("is_pending")), l(n)])
        };
        let cv = e.new("android/content/ContentValues.<init>()V", &[])?;
        for (k, v) in [("_display_name", name.to_string()), ("mime_type", mime(e, name)?), ("relative_path", "Download/Vabrik".into())] {
            e.void(cv, "android/content/ContentValues.put(Ljava/lang/String;Ljava/lang/String;)V", &[l(e.string(k)), l(e.string(&v))])?;
        }
        // (no other app sees it before it is whole)
        flag(cv, 1)?;
        let place = e.s_field_obj("29:android/provider/MediaStore$Downloads.EXTERNAL_CONTENT_URI:Landroid/net/Uri;")?;
        let uri = e.obj(cr, "android/content/ContentResolver.insert(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;", &[l(place), l(cv)])?;
        if uri.is_null() {
            return Err("no place".into());
        }
        let mut fill = || -> Res<()> {
            let pfd = e.obj(cr, "android/content/ContentResolver.openFileDescriptor(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;", &[l(uri), l(e.string("w"))])?;
            if pfd.is_null() {
                return Err("no file".into());
            }
            let mut to = std::fs::File::from_raw_fd(e.int(pfd, "android/os/ParcelFileDescriptor.detachFd()I", &[])?);
            let r = std::fs::File::open(from).and_then(|mut f| std::io::copy(&mut f, &mut to)).and_then(|_| to.sync_all());
            r.map_err(|x| {
                if x.kind() == std::io::ErrorKind::StorageFull {
                    why = crate::platform::NO_ROOM.into();
                }
                x.to_string()
            })?;
            let cv = e.new("android/content/ContentValues.<init>()V", &[])?;
            flag(cv, 0)?;
            e.int(cr, "android/content/ContentResolver.update(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I", &[l(uri), l(cv), l(NONE), l(NONE)])?;
            Ok(())
        };
        if let Err(x) = fill() {
            let _ = e.int(cr, DEL, &[l(uri), l(NONE), l(NONE)]);
            return Err(x);
        }
        e.text_of(uri, "java/lang/Object.toString()Ljava/lang/String;", &[])
    });
    r.map_err(|_| why)
}
/// a saved file (`at` is what `keep` gave) for the app of this phone that opens such files, or for one the owner chooses. That
/// app may read this one file and nothing else of ours. An app file is shown in its folder, in the phone's own Files app: the
/// owner taps it there, and Files and Android's installer ask them. To start the installer from here this app would need the
/// right to bring apps onto the phone (REQUEST_INSTALL_PACKAGES), and Google Play Protect called 0.7.0, which had it, harmful
pub fn hand_on(app: &Droid, at: &str, name: &str, share: bool) -> Result<(), String> {
    let mut why = if share { "This phone did not open its list of apps." } else { "No app on this phone opens this kind of file. Share it to one, or find it in Downloads." };
    let r = with(app, |e, act| unsafe {
        let uri = e.s_obj("android/net/Uri.parse(Ljava/lang/String;)Landroid/net/Uri;", &[l(e.string(at))])?;
        // is it still there?
        let there = e.obj(resolver(e, act)?, "android/content/ContentResolver.openFileDescriptor(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;", &[l(uri), l(e.string("r"))]);
        match there {
            Ok(p) if !p.is_null() => e.void(p, "android/os/ParcelFileDescriptor.close()V", &[])?,
            _ => {
                why = crate::platform::GONE;
                return Err("gone".into());
            }
        }
        if !share && crate::platform::is_app(name) {
            why = "This phone did not open its Files app. The file is in Downloads, in the folder Vabrik.";
            let go = |it: jobject| e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)]);
            let dir = e.s_obj("android/net/Uri.parse(Ljava/lang/String;)Landroid/net/Uri;", &[l(e.string("content://com.android.externalstorage.documents/document/primary%3ADownload%2FOpen%20Desk"))])?;
            let it = intent(e, "android.intent.action.VIEW")?;
            e.obj(it, "android/content/Intent.setDataAndType(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[l(dir), l(e.string("vnd.android.document/directory"))])?;
            // (a phone whose Files app does not know folders by name: all of Downloads)
            return go(it).or_else(|_| go(intent(e, "android.intent.action.VIEW_DOWNLOADS")?));
        }
        let kind = l(e.string(&mime(e, name)?));
        let it = intent(e, if share { "android.intent.action.SEND" } else { "android.intent.action.VIEW" })?;
        // FLAG_GRANT_READ_URI_PERMISSION: this one file, for the app that gets it
        e.obj(it, "android/content/Intent.addFlags(I)Landroid/content/Intent;", &[i(1)])?;
        let it = if share {
            e.obj(it, "android/content/Intent.setType(Ljava/lang/String;)Landroid/content/Intent;", &[kind])?;
            e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;", &[l(e.string("android.intent.extra.STREAM")), l(uri)])?;
            e.s_obj("android/content/Intent.createChooser(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;", &[l(it), l(NONE)])?
        } else {
            e.obj(it, "android/content/Intent.setDataAndType(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[l(uri), kind])?
        };
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)])
    });
    r.map_err(|_| why.to_string())
}
/// (`url` was looked at by platform.rs)
pub fn open_url(app: &Droid, url: &str) -> Res<()> {
    with(app, |e, act| unsafe {
        let uri = e.s_obj("android/net/Uri.parse(Ljava/lang/String;)Landroid/net/Uri;", &[l(e.string(url))])?;
        let it = e.new("android/content/Intent.<init>(Ljava/lang/String;Landroid/net/Uri;)V", &[l(e.string("android.intent.action.VIEW")), l(uri)])?;
        e.obj(it, "android/content/Intent.addCategory(Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("android.intent.category.BROWSABLE"))])?;
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)])
    })
}

// ---------------------------------------------------------------- emoji
/// one emoji as Android draws it, `px` high, in colour: (width, height, its pixels as red green blue alpha, not multiplied)
pub fn emoji(app: &Droid, cluster: &str, px: u32) -> Res<(usize, usize, Vec<u8>)> {
    // where a face stands, for a text of 100: from the top of the face to the line it stands on, and how high it is
    static FACE: Mutex<Option<(f32, f32)>> = Mutex::new(None);
    let px = px.clamp(4, 512) as f32;
    with(app, |e, _| unsafe {
        // ANTI_ALIAS_FLAG | FILTER_BITMAP_FLAG | SUBPIXEL_TEXT_FLAG
        let paint = e.new("android/graphics/Paint.<init>(I)V", &[i(1 | 2 | 128)])?;
        let known = *FACE.lock().unwrap_or_else(|e| e.into_inner());
        let (up, high) = match known {
            Some(x) => x,
            None => {
                e.void(paint, "android/graphics/Paint.setTextSize(F)V", &[f(100.0)])?;
                let r = e.new("android/graphics/Rect.<init>()V", &[])?;
                let face = "\u{1F600}";
                e.void(paint, "android/graphics/Paint.getTextBounds(Ljava/lang/String;IILandroid/graphics/Rect;)V", &[l(e.string(face)), i(0), i(2), l(r)])?;
                let (top, bottom) = (e.field_int(r, "android/graphics/Rect.top:I")? as f32, e.field_int(r, "android/graphics/Rect.bottom:I")? as f32);
                let x = if bottom - top > 10.0 { (-top, bottom - top) } else { (95.0, 117.0) };
                *FACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(x);
                x
            }
        };
        let t = e.string(cluster);
        // a sign the phone does not know is a box, as it is without this (what is put together from several shows its parts)
        let signs = cluster.chars().filter(|c| !matches!(c, '\u{FE0F}' | '\u{FE0E}')).count();
        if signs < 2 && !e.yes(paint, "android/graphics/Paint.hasGlyph(Ljava/lang/String;)Z", &[l(t)])? {
            return Err("not on this phone".into());
        }
        let size = 100.0 * px / high;
        e.void(paint, "android/graphics/Paint.setTextSize(F)V", &[f(size)])?;
        let wide = e.float(paint, "android/graphics/Paint.measureText(Ljava/lang/String;)F", &[l(t)])?;
        let (w, h) = (wide.ceil().clamp(1.0, px * 8.0) as i32, px as i32);
        let config = e.s_field_obj("android/graphics/Bitmap$Config.ARGB_8888:Landroid/graphics/Bitmap$Config;")?;
        let bmp = e.s_obj("android/graphics/Bitmap.createBitmap(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;", &[i(w), i(h), l(config)])?;
        let canvas = e.new("android/graphics/Canvas.<init>(Landroid/graphics/Bitmap;)V", &[l(bmp)])?;
        e.void(canvas, "android/graphics/Canvas.drawText(Ljava/lang/String;FFLandroid/graphics/Paint;)V", &[l(t), f(0.0), f(up / high * px), l(paint)])?;
        let n = w * h;
        let a = (e.f().v1_6.NewIntArray)(e.0, n);
        e.check()?;
        e.void(bmp, "android/graphics/Bitmap.getPixels([IIIIIII)V", &[l(a), i(0), i(w), i(0), i(0), i(w), i(h)])?;
        let mut v = vec![0i32; n as usize];
        (e.f().v1_6.GetIntArrayRegion)(e.0, a, 0, n, v.as_mut_ptr());
        e.check()?;
        e.void(bmp, "android/graphics/Bitmap.recycle()V", &[])?;
        if v.iter().all(|p| (*p as u32) >> 24 == 0) {
            return Err("nothing to see".into());
        }
        Ok((w as usize, h as usize, v.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect()))
    })
}

// ---------------------------------------------------------------- the window, notices
pub fn to_back(app: &Droid) -> Res<()> {
    with(app, |e, act| unsafe { e.yes(act, "android/app/Activity.moveTaskToBack(Z)Z", &[z(true)]).map(|_| ()) })
}

/// Android 13+: the notification permission, asked once (the system shows its own dialog)
pub fn ask_permission(app: &Droid) -> Res<()> {
    with(app, |e, act| unsafe {
        if jvm::sdk() < 33 {
            return Ok(());
        }
        let perm = e.string("android.permission.POST_NOTIFICATIONS");
        if e.int(act, "android/content/Context.checkSelfPermission(Ljava/lang/String;)I", &[l(perm)])? == 0 {
            return Ok(());
        }
        let arr = (e.f().v1_6.NewObjectArray)(e.0, 1, e.class("java/lang/String")?, perm);
        e.check()?;
        e.void(act, "android/app/Activity.requestPermissions([Ljava/lang/String;I)V", &[l(arr), i(7)])
    })
}

/// Android shows this app's notices
pub fn notices_on(app: &Droid) -> Res<bool> {
    with(app, |e, act| unsafe {
        let nm = e.system_service(act, "notification")?;
        e.yes(nm, "android/app/NotificationManager.areNotificationsEnabled()Z", &[])
    })
}
/// the page of Android's settings with the notices of this app
pub fn notices_page(app: &Droid) -> Res<()> {
    with(app, |e, act| unsafe {
        let it = e.new("android/content/Intent.<init>(Ljava/lang/String;)V", &[l(e.string("android.settings.APP_NOTIFICATION_SETTINGS"))])?;
        let pkg = e.obj(act, "android/content/Context.getPackageName()Ljava/lang/String;", &[])?;
        e.obj(it, "android/content/Intent.putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;", &[l(e.string("android.provider.extra.APP_PACKAGE")), l(pkg)])?;
        e.void(act, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(it)])
    })
}

/// what is done with a notice, by its name
pub enum Bell {
    Up { name: String, title: String, text: String },
    Down(String),
}
/// (Android tells notices apart by name and number: the number is always this one)
pub(crate) const ONE: i32 = 1;

pub fn ring(app: &Droid, b: Bell) -> Res<()> {
    with(app, |e, act| unsafe {
        let nm = e.system_service(act, "notification")?;
        match b {
            Bell::Down(name) => e.void(nm, "android/app/NotificationManager.cancel(Ljava/lang/String;I)V", &[l(e.string(&name)), i(ONE)]),
            Bell::Up { name, title, text } => post(e, act, nm, &name, &title, &text),
        }
    })
}
/// the names of this app's notices that hang now
pub fn hanging(app: &Droid) -> Res<Vec<String>> {
    with(app, |e, act| unsafe {
        let nm = e.system_service(act, "notification")?;
        let all = e.obj(nm, "android/app/NotificationManager.getActiveNotifications()[Landroid/service/notification/StatusBarNotification;", &[])?;
        let mut out = vec![];
        for n in 0..if all.is_null() { 0 } else { (e.f().v1_6.GetArrayLength)(e.0, all) } {
            let one = (e.f().v1_6.GetObjectArrayElement)(e.0, all, n);
            e.check()?;
            out.push(e.text_of(one, "android/service/notification/StatusBarNotification.getTag()Ljava/lang/String;", &[])?);
            (e.f().v1_6.DeleteLocalRef)(e.0, one);
        }
        Ok(out.into_iter().filter(|n| !n.is_empty()).collect())
    })
}
/// `act`: the app, or whatever else Android gave this program to act with
pub(crate) unsafe fn post(e: &Env, act: jobject, nm: jobject, name: &str, title: &str, text: &str) -> Res<()> {
    unsafe {
        let chan = e.string("vabrik");
        // IMPORTANCE_HIGH = 4: shows as a heads-up notification
        let ch = e.new("android/app/NotificationChannel.<init>(Ljava/lang/String;Ljava/lang/CharSequence;I)V", &[l(chan), l(e.string("Vabrik")), i(4)])?;
        e.void(nm, "android/app/NotificationManager.createNotificationChannel(Landroid/app/NotificationChannel;)V", &[l(ch)])?;
        let b = e.new("android/app/Notification$Builder.<init>(Landroid/content/Context;Ljava/lang/String;)V", &[l(act), l(chan)])?;
        // the mark, as pack\src\res.rs puts it into the APK (its NOTE id)
        e.obj(b, "android/app/Notification$Builder.setSmallIcon(I)Landroid/app/Notification$Builder;", &[i(0x7f01_0001)])?;
        e.obj(b, "android/app/Notification$Builder.setContentTitle(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;", &[l(e.string(title))])?;
        e.obj(b, "android/app/Notification$Builder.setContentText(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;", &[l(e.string(text))])?;
        e.obj(b, "android/app/Notification$Builder.setAutoCancel(Z)Landroid/app/Notification$Builder;", &[z(true)])?;
        // tapping it opens Tap, which is told the notice's name. The name is the Intent's action, because Android tells the
        // Intents of two notices apart by that and not by what is put into them
        let it = intent(e, name)?;
        e.obj(it, "android/content/Intent.setClassName(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;", &[l(act), l(e.string("app.vabrik.phone.Tap"))])?;
        // FLAG_ACTIVITY_NEW_TASK
        e.obj(it, "android/content/Intent.addFlags(I)Landroid/content/Intent;", &[i(0x1000_0000)])?;
        // FLAG_IMMUTABLE (0x04000000) | FLAG_UPDATE_CURRENT (0x08000000)
        let pi = e.s_obj("android/app/PendingIntent.getActivity(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;", &[l(act), i(0), l(it), i(0x0c00_0000)])?;
        if !pi.is_null() {
            e.obj(b, "android/app/Notification$Builder.setContentIntent(Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;", &[l(pi)])?;
        }
        let n = e.obj(b, "android/app/Notification$Builder.build()Landroid/app/Notification;", &[])?;
        e.void(nm, "android/app/NotificationManager.notify(Ljava/lang/String;ILandroid/app/Notification;)V", &[l(e.string(name)), i(ONE), l(n)])
    }
}

/// the notice that was tapped last, until the app asks; and how to make it ask. (Kept here and not in the app: a tap can come
/// before the app itself is there)
static TAPPED: Mutex<Option<String>> = Mutex::new(None);
#[allow(clippy::type_complexity)]
static WAKE: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

pub fn tapped() -> Option<String> {
    TAPPED.lock().unwrap_or_else(|e| e.into_inner()).take()
}
/// the app, if it runs, looks what is new
pub fn wake() {
    if let Some(f) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        f();
    }
}
pub fn tapped_wakes(f: impl Fn() + Send + 'static) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
}
/// A NativeActivity that runs already is not told what it was called for. So a notice opens this activity, which shows nothing:
/// it keeps the notice's name, brings the app to the front (or starts it) and is gone
#[unsafe(no_mangle)]
unsafe extern "system" fn Java_app_vabrik_phone_Tap_onCreate(env: *mut JNIEnv, me: jobject, state: jobject) {
    let e = Env(env);
    let go = || unsafe {
        e.above(me, "android/app/Activity.onCreate(Landroid/os/Bundle;)V", &[l(state)])?;
        let it = e.obj(me, "android/app/Activity.getIntent()Landroid/content/Intent;", &[])?;
        let name = e.text_of(it, "android/content/Intent.getAction()Ljava/lang/String;", &[])?;
        *TAPPED.lock().unwrap_or_else(|e| e.into_inner()) = Some(name);
        let pm = e.obj(me, "android/content/Context.getPackageManager()Landroid/content/pm/PackageManager;", &[])?;
        let pkg = e.obj(me, "android/content/Context.getPackageName()Ljava/lang/String;", &[])?;
        let app = e.obj(pm, "android/content/pm/PackageManager.getLaunchIntentForPackage(Ljava/lang/String;)Landroid/content/Intent;", &[l(pkg)])?;
        e.void(me, "android/app/Activity.startActivity(Landroid/content/Intent;)V", &[l(app)])
    };
    let _: Res<()> = go();
    wake();
    unsafe { finish(&e, me) }
}
