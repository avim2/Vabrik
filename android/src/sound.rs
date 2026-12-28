// The phone's microphone and its speaker, for speech.rs: what is said is taken down as 16 kHz samples (16 bits, one channel),
// and the sentences the PC sends are played one after the other. Both work on threads of their own.
//
// The microphone is on only between the owner's tap and their next one. It goes off by itself when the app is put away and
// after five minutes, and what it took down is held in memory only.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub const RATE: usize = 16_000;
/// what the PC takes at once (phonevoice.rs), a little less
pub const LONGEST: usize = 290;

#[derive(Default)]
pub struct Tape {
    pub pcm: Vec<u8>,
    /// it listens
    pub on: bool,
    /// it ended by itself: "" for the longest time, or why there is nothing
    pub over: Option<String>,
    /// how loud it was, ten times a second, 0 to 1
    pub loud: VecDeque<f32>,
}
impl Tape {
    pub fn secs(&self) -> f32 {
        self.pcm.len() as f32 / 2.0 / RATE as f32
    }
    /// a tenth of a second more. False: that is enough
    pub fn add(&mut self, b: &[u8]) -> bool {
        self.pcm.extend_from_slice(b);
        let n = (b.len() / 2).max(1) as f32;
        let sum: f32 = b.chunks_exact(2).map(|c| (i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).powi(2)).sum();
        // (as the ear hears it: a quiet voice is seen too)
        self.loud.push_back(((sum / n).sqrt() * 6.0).sqrt().min(1.0));
        while self.loud.len() > 400 {
            self.loud.pop_front();
        }
        self.secs() < LONGEST as f32
    }
}
/// one recording
#[derive(Default)]
pub struct Mic {
    pub tape: Arc<Mutex<Tape>>,
    pub stop: Arc<AtomicBool>,
}
impl Mic {
    pub fn tape(&self) -> MutexGuard<'_, Tape> {
        self.tape.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn end(&self) -> Vec<u8> {
        self.stop.store(true, Ordering::SeqCst);
        std::mem::take(&mut self.tape().pcm)
    }
}
impl Drop for Mic {
    /// (the thread holds a tape and a stop of its own; when the app lets go, the microphone goes off)
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// what is still to be played
#[derive(Default)]
pub struct Queue {
    pub next: VecDeque<(Vec<u8>, u32)>,
    /// something sounds
    pub on: bool,
    /// counts up when all of it is to fall silent
    pub cut: u64,
}
#[derive(Clone, Default)]
pub struct Speaker(pub Arc<Mutex<Queue>>);
impl Speaker {
    pub fn q(&self) -> MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// how many sentences are here and not yet begun; None: it is quiet
    pub fn left(&self) -> Option<usize> {
        let q = self.q();
        (q.on || !q.next.is_empty()).then(|| q.next.len())
    }
    pub fn hush(&self) {
        let mut q = self.q();
        q.next.clear();
        q.cut += 1;
    }
}

#[cfg(target_os = "android")]
pub mod droid {
    use super::*;
    use crate::jvm::{self, Droid, Env, NONE, Res, i, l};
    use std::time::{Duration, Instant};

    const PERM: &str = "android.permission.RECORD_AUDIO";
    const NO: &str = "Vabrik may not use the microphone. Allow it in Android's settings, under Apps, Vabrik, Permissions.";

    fn allowed(app: &Droid) -> Res<bool> {
        jvm::with(app, |e, act| unsafe { Ok(e.int(act, "android/content/Context.checkSelfPermission(Ljava/lang/String;)I", &[l(e.string(PERM))])? == 0) })
    }
    fn looked_at(app: &Droid) -> bool {
        jvm::with(app, |e, act| unsafe { e.yes(act, "android/app/Activity.hasWindowFocus()Z", &[]) }).unwrap_or(false)
    }
    /// Android's own question, the first time. It says nothing back to a program without Java, so it is looked at: its window
    /// takes the focus, and gives it back when the owner has answered
    fn ask(app: &Droid, stop: &AtomicBool) -> Result<(), String> {
        if allowed(app).unwrap_or(false) {
            return Ok(());
        }
        jvm::with(app, |e, act| unsafe {
            let arr = (e.f().v1_6.NewObjectArray)(e.0, 1, e.class("java/lang/String")?, e.string(PERM));
            e.check()?;
            e.void(act, "android/app/Activity.requestPermissions([Ljava/lang/String;I)V", &[l(arr), i(8)])
        })?;
        let (t, mut asked, mut back) = (Instant::now(), false, None::<Instant>);
        while t.elapsed() < Duration::from_secs(120) && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(120));
            if allowed(app).unwrap_or(false) {
                return Ok(());
            }
            match looked_at(app) {
                false => (asked, back) = (true, None),
                // (answered with no, or Android did not ask at all: it does so only twice)
                true if asked || t.elapsed() > Duration::from_secs(2) => {
                    if back.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(600) {
                        break;
                    }
                }
                true => {}
            }
        }
        Err(NO.into())
    }

    pub fn record(app: &Droid, wake: impl Fn() + Send + 'static) -> Mic {
        let mic = Mic::default();
        let (app, tape, stop) = (app.clone(), mic.tape.clone(), mic.stop.clone());
        std::thread::spawn(move || {
            let r = ask(&app, &stop).and_then(|_| {
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                jvm::attached(app.vm_as_ptr() as usize, |e| unsafe { listen(e, &app, &tape, &stop, &wake) })
                    .map_err(|_| "This phone's microphone cannot be used now. Another app may have it.".to_string())
            });
            let mut t = tape.lock().unwrap_or_else(|e| e.into_inner());
            t.on = false;
            if !stop.load(Ordering::SeqCst) {
                t.over = Some(r.err().unwrap_or_default());
            }
            drop(t);
            wake();
        });
        mic
    }
    unsafe fn listen(e: &Env, app: &Droid, tape: &Mutex<Tape>, stop: &AtomicBool, wake: &dyn Fn()) -> Res<()> {
        unsafe {
            // CHANNEL_IN_MONO, ENCODING_PCM_16BIT
            let least = e.s_int("android/media/AudioRecord.getMinBufferSize(III)I", &[i(RATE as i32), i(16), i(2)])?;
            // VOICE_RECOGNITION: the sound as it is, without what a phone call does to it
            let r = e.new("android/media/AudioRecord.<init>(IIIII)V", &[i(6), i(RATE as i32), i(16), i(2), i(least.max(RATE as i32))])?;
            let mut go = || -> Res<()> {
                if e.int(r, "android/media/AudioRecord.getState()I", &[])? != 1 {
                    return Err("no microphone".into());
                }
                e.void(r, "android/media/AudioRecord.startRecording()V", &[])?;
                const TENTH: usize = RATE / 10 * 2;
                let buf = e.bytes(&[0; TENTH])?;
                tape.lock().unwrap_or_else(|e| e.into_inner()).on = true;
                wake();
                while !stop.load(Ordering::SeqCst) {
                    let n = e.int(r, "android/media/AudioRecord.read([BII)I", &[l(buf), i(0), i(TENTH as i32)])?;
                    if n < 0 {
                        return Err(format!("read {}", n));
                    }
                    let b = e.bytes_of(buf);
                    // (put away: nobody is spoken to any more)
                    if app.native_window().is_none() {
                        tape.lock().unwrap_or_else(|e| e.into_inner()).pcm.clear();
                        return Err("away".into());
                    }
                    if !stop.load(Ordering::SeqCst) && !tape.lock().unwrap_or_else(|e| e.into_inner()).add(&b[..(n as usize).min(b.len())]) {
                        break;
                    }
                    wake();
                }
                Ok(())
            };
            let x = go();
            let _ = e.void(r, "android/media/AudioRecord.stop()V", &[]);
            let _ = e.void(r, "android/media/AudioRecord.release()V", &[]);
            x
        }
    }

    /// (one thread for as long as something is to be said)
    pub fn play(app: &Droid, sp: &Speaker, wake: impl Fn() + Send + 'static) {
        {
            let mut q = sp.q();
            if q.on {
                return;
            }
            q.on = true;
        }
        let (app, sp) = (app.clone(), sp.clone());
        std::thread::spawn(move || {
            let _ = jvm::with(&app, |e, act| unsafe { speak(e, act, &sp, &wake) });
            let mut q = sp.q();
            q.on = false;
            q.next.clear();
            drop(q);
            wake();
        });
    }
    unsafe fn speak(e: &Env, act: jni_sys::jobject, sp: &Speaker, wake: &dyn Fn()) -> Res<()> {
        unsafe {
            let am = e.system_service(act, "audio")?;
            // (STREAM_MUSIC; other sound gets quieter meanwhile)
            let _ = e.int(am, "android/media/AudioManager.requestAudioFocus(Landroid/media/AudioManager$OnAudioFocusChangeListener;II)I", &[l(NONE), i(3), i(3)]);
            let mut made: Option<(jni_sys::jobject, u32)> = None;
            let mut go = || -> Res<()> {
                let mut quiet = Instant::now();
                loop {
                    let (next, cut) = {
                        let mut q = sp.q();
                        (q.next.pop_front(), q.cut)
                    };
                    let Some((b, rate)) = next else {
                        // (the next sentence may be a moment away)
                        if quiet.elapsed() > Duration::from_millis(400) {
                            return Ok(());
                        }
                        std::thread::sleep(Duration::from_millis(30));
                        continue;
                    };
                    wake();
                    let t = match made {
                        Some((t, r)) if r == rate => t,
                        _ => {
                            if let Some((t, _)) = made.take() {
                                let _ = e.void(t, "android/media/AudioTrack.release()V", &[]);
                            }
                            // CHANNEL_OUT_MONO, ENCODING_PCM_16BIT, MODE_STREAM; a quarter of a second
                            let least = e.s_int("android/media/AudioTrack.getMinBufferSize(III)I", &[i(rate as i32), i(4), i(2)])?;
                            let t = e.new("android/media/AudioTrack.<init>(IIIIII)V", &[i(3), i(rate as i32), i(4), i(2), i(least.max(rate as i32 / 2)), i(1)])?;
                            made = Some((t, rate));
                            e.void(t, "android/media/AudioTrack.play()V", &[])?;
                            t
                        }
                    };
                    for part in b.chunks(rate as usize / 5) {
                        if sp.q().cut != cut {
                            e.void(t, "android/media/AudioTrack.pause()V", &[])?;
                            e.void(t, "android/media/AudioTrack.flush()V", &[])?;
                            e.void(t, "android/media/AudioTrack.play()V", &[])?;
                            break;
                        }
                        // (hundreds of these in one answer: each lets go of what it needed)
                        e.frame(|e| {
                            let n = e.int(t, "android/media/AudioTrack.write([BII)I", &[l(e.bytes(part)?), i(0), i(part.len() as i32)])?;
                            if n < 0 { Err(format!("write {}", n)) } else { Ok(()) }
                        })?;
                    }
                    quiet = Instant::now();
                }
            };
            let r = go();
            if let Some((t, _)) = made {
                // (what was written is played to its end)
                let _ = e.void(t, "android/media/AudioTrack.stop()V", &[]);
                std::thread::sleep(Duration::from_millis(300));
                let _ = e.void(t, "android/media/AudioTrack.release()V", &[]);
            }
            let _ = e.int(am, "android/media/AudioManager.abandonAudioFocus(Landroid/media/AudioManager$OnAudioFocusChangeListener;)I", &[l(NONE)]);
            r
        }
    }
}
