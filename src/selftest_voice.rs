// Voice chat checks (part of --selftest; alone with --selftest-voice). No window, no devices: a fixture microphone and a
// null speaker. Test speech is made with our own Desk voice (Kokoro blend + effects), recognised with Whisper (the GPU
// only when no llama-server runs, else the CPU), so every check is a round trip through the real models. Nothing is sent
// anywhere. A child module of selftest.rs (its T).
use super::*;
use crate::voice::engine::{Cmd, Engine, Opts};
use crate::voice::{analysis, fx, g2p, keep, route, stt, text, tool, tts, Event, Mode, SttDevice, Settings};
use std::sync::atomic::Ordering::Relaxed;

/// what this program has taken of the PC's memory, in MB
fn own_mb() -> usize {
    crate::os::own_mb()
}

fn wait_ev(e: &Engine, ms: u64, log: &mut Vec<Event>, f: impl Fn(&Event) -> bool) -> Option<Event> {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if let Ok(ev) = e.ev.recv_timeout(Duration::from_millis(50)) {
            log.push(ev.clone());
            if f(&ev) {
                return Some(ev);
            }
        }
    }
    None
}

fn silence(s: f32) -> Vec<f32> {
    vec![0.0; (s * 16000.0) as usize]
}

pub(super) fn voice_e2e(t: &mut T, llm: &Path, base: &Path) {
    let models = crate::voice::models_dir(llm);
    let paths = tts::Paths { models: models.clone(), dll: crate::voice::ort_dll(llm) };
    // ---- the downloads are where the plan says, with their sizes
    let want: [(&str, u64); 9] = [
        ("ggml-large-v3-turbo-q5_0.bin", 574041195),
        ("ggml-silero-v6.2.0.bin", 885098),
        ("model.onnx", 325532232),
        ("config.json", 2351),
        ("us_gold.json", 3000469),
        ("us_silver.json", 3099517),
        ("voices/am_michael.bin", 522240),
        ("voices/am_fenrir.bin", 522240),
        ("voices/bm_george.bin", 522240),
    ];
    let bad: Vec<String> = want.iter().filter(|(f, n)| std::fs::metadata(models.join(f)).map(|m| m.len()).unwrap_or(0) != *n).map(|(f, _)| f.to_string()).collect();
    t.check("voice: the approved model files are present with their recorded sizes", bad.is_empty() && paths.dll.is_file(), format!("{:?} dll {}", bad, paths.dll.display()));
    if !bad.is_empty() {
        return;
    }
    // ---- the Desk voice is a blend, never one voice: the saved blend equals the weighted average, and differs from each
    let blend = tts::blend(&models.join("voices"), tts::BLEND_V1).unwrap_or_default();
    let saved = tts::read_voice(&models.join(tts::BLEND_FILE)).unwrap_or_default();
    let same = !saved.is_empty() && blend.iter().zip(&saved).all(|(a, b)| (a - b).abs() < 1e-6);
    let far = tts::BLEND_V1.iter().all(|(n, _)| {
        let v = tts::read_voice(&models.join("voices").join(format!("{}.bin", n))).unwrap_or_default();
        v.iter().zip(&blend).map(|(a, b)| (a - b).abs()).sum::<f32>() > 1.0
    });
    t.check("voice: the Desk voice is the 4-voice weighted blend (equal to none of them)", (saved.is_empty() || same) && far, format!("same {} far {}", same, far));
    t.check("voice: a single voice is refused as the Desk voice", tts::blend(&models.join("voices"), &[("am_michael", 1.0)]).is_err(), "");
    // ---- G2P
    let g = match g2p::G2p::load(&models) {
        Ok(g) => g,
        Err(e) => {
            t.check("voice: lexicons load", false, e);
            return;
        }
    };
    let ph = g.phonemize("Hello owner, the GPU finished 42 tests in 2026.");
    t.check("voice: G2P reads words, acronyms, numbers and years", ph.contains("həlˈO") && ph.contains("ʤˌipˌijˈu") && ph.contains("fˈɔɹɾi") && ph.contains("twˈɛnti"), &ph);
    let unk = g.phonemize("Zorblax llamaserver");
    t.check("voice: unknown words go through compound splitting and letter rules (no espeak)", unk.split(' ').count() == 2 && unk.contains("lˈɑmə") && unk.contains('z'), &unk);
    // ---- TTS, effects, and the numbers the clip was measured with
    let mut tts = match tts::Tts::load(&paths, 6) {
        Ok(x) => x,
        Err(e) => {
            t.check("voice: Kokoro loads through ONNX Runtime", false, e);
            return;
        }
    };
    let para = "Good morning. I read the task board and there are three jobs waiting for you. The coder finished the parser change overnight, and all of its hidden checks passed on the first try! The reader is still working through the log files. Do you want me to apply the parser change now, or should the judge look at it first?";
    let t0 = Instant::now();
    let mut raw = vec![];
    for s in text::split_sentences(para) {
        raw.extend(tts.synth(&s, 1.0).unwrap_or_default());
        raw.extend(std::iter::repeat(0.0).take(3000));
    }
    let synth_ms = t0.elapsed().as_millis() as f64;
    let dur = raw.len() as f64 / tts::SR as f64;
    t.check(&format!("voice: Kokoro on the CPU is faster than real time ({:.1} s of speech in {:.0} ms)", dur, synth_ms), dur > 10.0 && synth_ms < dur * 1000.0 / 2.0, "");
    let y = fx::chain(&raw, &tool::base_fx(0.0));
    let a = analysis::analyze(&y, fx::OUT_SR);
    let r = analysis::analyze(&fx::chain(&raw, &fx::FxParams { on: false, ..Default::default() }), fx::OUT_SR);
    println!("       desk voice: {}", a.line());
    println!("       raw blend:  {}", r.line());
    t.check("voice: plain style: pitch median 125-145 Hz", (125.0..=145.0).contains(&a.pitch_median), a.line());
    t.check("voice: plain style: expressive, pitch spread at least 6.5 semitones (the raw blend: about 4.5)", a.pitch_sd_st >= 6.5 && a.pitch_sd_st > r.pitch_sd_st + 1.5, a.line());
    t.check("voice: energy mid-forward, the 400-1000 Hz band within 1 dB of the strongest", a.bands[2] >= a.bands.iter().cloned().fold(-99.0, f32::max) - 1.0 && a.bands[2] > r.bands[2] + 2.0, a.line());
    t.check("voice: full bandwidth, the -60 dB edge at 15 kHz or above (the raw 24 kHz model stops near 11 kHz)", a.edge60 >= 15000.0 && r.edge60 < 12500.0, format!("{} / raw {}", a.edge60, r.edge60));
    t.check("voice: no steady spectral lines (no ring mod / carrier)", a.lines == 0, a.line());
    // ---- Whisper: our own speech round trip
    let gpu = !crate::voice::engine::llama_server_running();
    let t1 = Instant::now();
    let mut s = match stt::Stt::load(&models, gpu, 8) {
        Ok(x) => x,
        Err(e) => {
            t.check("voice: Whisper loads", false, e);
            return;
        }
    };
    t.check(&format!("voice: Whisper large-v3-turbo loads on the {} ({} ms)", if gpu { "GPU (Vulkan)" } else { "CPU (a llama-server is running)" }, t1.elapsed().as_millis()), true, "");
    let lines = ["Please ask the coder to run the parser tests again.", "What did the judge say about the second report?", "Stop the reader and show me the timeline for today."];
    // the robot styles: understood word for word, and made in a fraction of the time they take to say
    for (st, name, _) in crate::voice::Style::ALL {
        let text = "Please ask the coder to run the parser tests again.";
        let (pace, apart) = st.delivery();
        let one = tts.synth_paced(text, pace, apart).unwrap_or_default();
        let mut p = tool::base_fx(0.0);
        p.robot = st.stack(0.0, 0.7, 0.1, 1.0);
        let t2 = Instant::now();
        let y = fx::chain(&one, &p);
        let ms = t2.elapsed().as_millis() as f64;
        let heard = s.transcribe(&fx::resample(&y, fx::OUT_SR, stt::SR), "").unwrap_or_default();
        let len = y.len() as f64 / fx::OUT_SR as f64 * 1000.0;
        t.check(&format!("voice: the {} voice is understood (word errors {:.2}) and its effects take {:.0} ms for {:.0} ms of speech", name, text::wer(text, &heard), ms, len), text::wer(text, &heard) <= 0.1 && ms < len / 3.0 && y.iter().all(|v| v.abs() <= 1.0), &heard);
    }
    let mut worst = 0.0f64;
    let mut times = vec![];
    let mut heard_all = vec![];
    for l in lines {
        let x = fx::chain(&tts.synth(l, 1.0).unwrap_or_default(), &tool::base_fx(0.0));
        let x16 = fx::resample(&x, fx::OUT_SR, stt::SR);
        let tt = Instant::now();
        let h = s.transcribe(&x16, "").unwrap_or_default();
        times.push(tt.elapsed().as_millis() as u64);
        worst = worst.max(text::wer(l, &h));
        heard_all.push(h);
    }
    t.check(&format!("voice: Desk voice -> Whisper round trip, 3 sentences, worst word error {:.0}% (STT {:?} ms)", worst * 100.0, times), worst <= 0.12, format!("{:?}", heard_all));
    // ---- VAD on a fixture: silence, speech, silence, speech, silence
    let sa = fx::resample(&fx::chain(&tts.synth("The first part of the fixture.", 1.0).unwrap_or_default(), &tool::base_fx(0.0)), fx::OUT_SR, stt::SR);
    let sb = fx::resample(&fx::chain(&tts.synth("And here is the second part.", 1.0).unwrap_or_default(), &tool::base_fx(0.0)), fx::OUT_SR, stt::SR);
    let mut fixture = silence(1.0);
    let a0 = fixture.len() as f32 / 16000.0;
    fixture.extend(&sa);
    let a1 = fixture.len() as f32 / 16000.0;
    fixture.extend(silence(1.5));
    let b0 = fixture.len() as f32 / 16000.0;
    fixture.extend(&sb);
    let b1 = fixture.len() as f32 / 16000.0;
    fixture.extend(silence(1.0));
    let _ = crate::voice::wav::write(&base.join("vad-fixture.wav"), &fixture, 16000);
    match stt::Vad::load(&models).and_then(|mut v| v.segments(&fixture, 500)) {
        Ok(segs) => {
            let ok = segs.len() == 2 && (segs[0].start_s - a0).abs() < 0.4 && (segs[0].end_s - a1).abs() < 0.5 && (segs[1].start_s - b0).abs() < 0.4 && (segs[1].end_s - b1).abs() < 0.5;
            t.check("voice: Silero VAD finds the 2 speech parts of the fixture where they are", ok, format!("{:?} truth {:.2}-{:.2}, {:.2}-{:.2}", segs, a0, a1, b0, b1));
        }
        Err(e) => {
            t.check("voice: Silero VAD loads", false, e);
        }
    }
    drop(s);
    drop(tts);
    // ---- the engine: hands-free turn, text to first audio, barge-in, push-to-talk (fixture mic, null speaker)
    // (the natural voice's stand-in is there, but the robot was chosen; the end of this part picks the best voice)
    let fake = base.join("voice-fake");
    let _ = std::fs::create_dir_all(&fake);
    let _ = std::fs::write(fake.join("natural.gguf"), "x");
    let was = std::env::var_os("QD_FAKE_VOICE");
    unsafe { std::env::set_var("QD_FAKE_VOICE", &fake) };
    let state = base.join("voice-natural").to_string_lossy().into_owned();
    let natural = crate::voice::natural::Where::new(&Config::load(&|k| match k {
        "QD_TEST" => Some("1".into()),
        "QD_STATE" => Some(state.clone()),
        _ => None,
    }));
    let mut set = Settings { enabled: true, mode: Mode::HandsFree, voice: "robot".into(), ..Default::default() };
    let e = Engine::start(Opts { models: models.clone(), dll: paths.dll.clone(), test_audio: true, qwen_flag: base.join("no-qwen-flag"), natural: natural.clone(), card_taken: Box::new(|| false), rest: crate::voice::engine::REST, notify: std::sync::Arc::new(|| {}) }, set.clone());
    let mut log = vec![];
    let ready = wait_ev(&e, 60000, &mut log, |v| matches!(v, Event::Ready | Event::Error(_)));
    let ear = wait_ev(&e, 60000, &mut log, |v| matches!(v, Event::Loaded { ear: true, .. } | Event::Error(_)));
    t.check("voice engine: hands-free, Whisper comes into memory at once; the small voice waits for something to say", matches!((&ready, &ear), (Some(Event::Ready), Some(Event::Loaded { .. }))) && !e.live.small_in.load(Relaxed), format!("{:?} {:?}", ready, ear));
    let feed = e.feed.clone().unwrap();
    let speech = |txt: &str| -> Vec<f32> {
        let mut tt = tts::Tts::load(&paths, 4).unwrap();
        fx::resample(&fx::chain(&tt.synth(txt, 1.0).unwrap_or_default(), &tool::base_fx(0.0)), fx::OUT_SR, stt::SR)
    };
    let q = speech("Please read the board to me.");
    std::thread::sleep(Duration::from_millis(600));
    feed.play(&silence(0.5));
    feed.play(&q);
    feed.play(&silence(1.5));
    let st = wait_ev(&e, 8000, &mut log, |v| matches!(v, Event::TurnStart));
    let heard = wait_ev(&e, 15000, &mut log, |v| matches!(v, Event::Heard { .. }));
    let (htext, hms) = match &heard {
        Some(Event::Heard { text, stt_ms, .. }) => (text.clone(), *stt_ms),
        _ => (String::new(), 0),
    };
    t.check(&format!("voice engine: hands-free VAD opens a turn on speech, closes it after the pause, Whisper hears it (end of speech to text {} ms, incl. the {} ms pause)", hms, set.silence_ms), st.is_some() && text::wer("Please read the board to me.", &htext) <= 0.2, format!("{:?}", htext));
    // text -> first audio
    e.say(7, 0, "Here is the first sentence of a long reply, read out loud for the barge in check.");
    e.say(7, 1, "This second sentence should never be heard, because the owner speaks over the first one.");
    e.say(7, 2, "Nor this third sentence.");
    let sp = wait_ev(&e, 10000, &mut log, |v| matches!(v, Event::Speaking { idx: 0, .. }));
    let fa = match sp {
        Some(Event::Speaking { first_audio_ms, .. }) => first_audio_ms.unwrap_or(0),
        _ => 0,
    };
    t.check(&format!("voice engine: text to first audio {} ms (one sentence through Kokoro and the effects)", fa), fa > 0 && fa < 2000, "");
    std::thread::sleep(Duration::from_millis(700));
    let playing_before = e.playing();
    let cap_before = e.captured().len();
    feed.play(&speech("Wait, stop there."));
    feed.play(&silence(1.4));
    let t_barge = Instant::now();
    let intr = wait_ev(&e, 6000, &mut log, |v| matches!(v, Event::Interrupted { .. }));
    let barge_ms = t_barge.elapsed().as_millis();
    std::thread::sleep(Duration::from_millis(200));
    let stopped = !e.playing();
    t.check(&format!("voice engine: barge-in, speech stops playback ({} ms after the owner starts) and drops the queued sentences", barge_ms), playing_before && matches!(intr, Some(Event::Interrupted { id: 7, idx: 0 })) && stopped, format!("before {} intr {:?} stopped {}", playing_before, intr, stopped));
    let h2 = wait_ev(&e, 15000, &mut log, |v| matches!(v, Event::Heard { .. }));
    t.check("voice engine: the interrupting words become the next turn", matches!(&h2, Some(Event::Heard { text, .. }) if text::wer("Wait, stop there.", text) <= 0.34), format!("{:?}", h2));
    std::thread::sleep(Duration::from_millis(1500));
    let cap = e.captured();
    let tail = &cap[cap.len().saturating_sub(48000)..];
    let quiet = tail.iter().all(|v| v.abs() < 1e-4);
    let played_s = (cap.len().saturating_sub(cap_before)) as f32 / 48000.0;
    t.check("voice engine: after the barge-in nothing more is played (the second sentence never sounds)", quiet && e.captured().iter().rev().take(4800).all(|v| v.abs() < 1e-4), format!("played {:.1} s since", played_s));
    // push-to-talk
    set.mode = Mode::PushToTalk;
    e.cmd(Cmd::Configure(set.clone()));
    std::thread::sleep(Duration::from_millis(300));
    e.cmd(Cmd::PttDown(1));
    let p = speech("Open the board for the parser project.");
    feed.play(&p);
    std::thread::sleep(Duration::from_millis((p.len() as u64 * 1000 / 16000) + 250));
    let up = Instant::now();
    e.cmd(Cmd::PttUp);
    let h3 = wait_ev(&e, 15000, &mut log, |v| matches!(v, Event::Heard { .. }));
    let up_ms = up.elapsed().as_millis();
    t.check(&format!("voice engine: push-to-talk turn, key up to text {} ms", up_ms), matches!(&h3, Some(Event::Heard { text, .. }) if text::wer("Open the board for the parser project.", text) <= 0.15), format!("{:?}", h3));
    // a long one with a pause for thought: the words come while it is spoken, the first phrase is settled before the second is over
    e.cmd(Cmd::PttDown(2));
    let q = speech("Then give the coder the first task.");
    feed.play(&p);
    feed.play(&silence(1.6));
    feed.play(&q);
    let m = log.len();
    let whole = wait_ev(&e, 20000, &mut log, |v| matches!(v, Event::Part { turn: 2, n: 0, whole: true, .. }));
    std::thread::sleep(Duration::from_millis(((p.len() + q.len()) as u64 * 1000 / 16000) + 1600));
    e.cmd(Cmd::PttUp);
    let h4 = wait_ev(&e, 30000, &mut log, |v| matches!(v, Event::Heard { .. }));
    let parts: Vec<&Event> = log[m.min(log.len())..].iter().filter(|v| matches!(v, Event::Part { .. })).collect();
    let fine = |x: &Option<Event>, w: &str| matches!(x, Some(Event::Heard { text, .. } | Event::Part { text, .. }) if text::wer(w, text) <= 0.2);
    t.check(
        "voice engine: what is said comes as words while it is spoken, phrase by phrase, and all of it at the end",
        fine(&whole, "Open the board for the parser project.") && fine(&h4, "Open the board for the parser project. Then give the coder the first task.") && matches!(h4, Some(Event::Heard { turn: 2, .. })),
        format!("{:?} | {:?} | {:?}", whole.as_ref().map(|_| "whole"), h4.as_ref().map(|h| if let Event::Heard { text, .. } = h { text.clone() } else { String::new() }), parts),
    );
    // let go and not wanted any more: no words come of it
    e.cmd(Cmd::PttDown(3));
    feed.play(&q);
    std::thread::sleep(Duration::from_millis(1500));
    e.cmd(Cmd::PttDrop);
    t.check("voice engine: a turn that is dropped ends without words", wait_ev(&e, 5000, &mut log, |v| matches!(v, Event::Heard { .. })).is_none() && !e.live.in_turn.load(Relaxed), String::new());
    // the best voice of this PC: the natural one speaks, through the same speaker
    set.voice.clear();
    e.cmd(Cmd::Configure(set.clone()));
    std::thread::sleep(Duration::from_millis(300));
    let from = e.captured().len();
    e.say(9, 0, "The natural voice reads this.");
    let sp = wait_ev(&e, 20000, &mut log, |v| matches!(v, Event::Speaking { id: 9, .. }));
    std::thread::sleep(Duration::from_millis(1200));
    let cap = e.captured();
    let part = &cap[from.min(cap.len())..];
    let on: Vec<f32> = part.iter().copied().skip_while(|v| v.abs() < 1e-3).take(24000).collect();
    t.check("voice engine: with the natural voice here, Automatic speaks with it", sp.is_some() && super::natural_t::tone(&on, 48000, 300.0) > 0.8, format!("{:?} {:.2}", e.natural(), super::natural_t::tone(&on, 48000, 300.0)));
    drop(e);
    // in memory only while it is used (push-to-talk; a rest of 3 seconds in place of 15 minutes)
    let start = |voice: &str| {
        let set = Settings { enabled: true, mode: Mode::PushToTalk, speak: true, voice: voice.into(), stt: SttDevice::Cpu, ..Default::default() };
        Engine::start(Opts { models: models.clone(), dll: paths.dll.clone(), test_audio: true, qwen_flag: base.join("no-qwen-flag"), natural: natural.clone(), card_taken: Box::new(|| false), rest: Duration::from_secs(3), notify: std::sync::Arc::new(|| {}) }, set)
    };
    let until = |ms: u64, f: &dyn Fn() -> bool| {
        let t0 = Instant::now();
        while !f() && t0.elapsed() < Duration::from_millis(ms) {
            std::thread::sleep(Duration::from_millis(20));
        }
        f()
    };
    let e = start("robot");
    let mut log = vec![];
    let ready = wait_ev(&e, 5000, &mut log, |v| matches!(v, Event::Ready | Event::Error(_)));
    std::thread::sleep(Duration::from_millis(400));
    let (ear, small) = (|| e.live.ear_in.load(Relaxed), || e.live.small_in.load(Relaxed));
    let (none, before) = (!ear() && !small(), own_mb());
    let feed = e.feed.clone().unwrap();
    let turns = std::cell::Cell::new(0);
    let turn = |log: &mut Vec<Event>| {
        turns.set(turns.get() + 1);
        e.cmd(Cmd::PttDown(turns.get()));
        feed.play(&p);
        std::thread::sleep(Duration::from_millis((p.len() as u64 * 1000 / 16000) + 250));
        e.cmd(Cmd::PttUp);
        let h = wait_ev(&e, 30000, log, |v| matches!(v, Event::Heard { .. } | Event::Error(_)));
        matches!(&h, Some(Event::Heard { text, .. }) if text::wer("Open the board for the parser project.", text) <= 0.15)
    };
    let first = turn(&mut log);
    e.wake();
    let both = until(20000, &|| ear() && small());
    let during = own_mb();
    t.check("voice engine: ready with nothing in memory; the talk key fetches Whisper, an answer on its way the small voice", matches!(ready, Some(Event::Ready)) && none && first && both, format!("{:?} {} {} {}", ready, none, first, both));
    let gone = until(15000, &|| !ear() && !small());
    std::thread::sleep(Duration::from_millis(300));
    let after = own_mb();
    t.check(&format!("voice engine: put away after its rest ({} MB before, {} MB in use, {} MB after)", before, during, after), gone && during > before + 700 && after < before + (during - before) / 4, format!("{}", gone));
    let again = turn(&mut log);
    e.say(3, 0, "Here I am again.");
    let sp = wait_ev(&e, 20000, &mut log, |v| matches!(v, Event::Speaking { id: 3, .. } | Event::Error(_)));
    t.check("voice engine: put away, it hears and speaks again when it is asked", again && matches!(sp, Some(Event::Speaking { .. })), format!("{} {:?}", again, sp));
    drop(e);
    let e = start("");
    let mut log = vec![];
    let _ = wait_ev(&e, 5000, &mut log, |v| matches!(v, Event::Ready | Event::Error(_)));
    e.wake();
    e.say(4, 0, "The natural voice reads this.");
    let sp = wait_ev(&e, 20000, &mut log, |v| matches!(v, Event::Speaking { id: 4, .. } | Event::Error(_)));
    t.check("voice engine: with a natural voice the small one is never fetched", matches!(sp, Some(Event::Speaking { .. })) && !e.live.small_in.load(Relaxed), format!("{:?} {:?}", sp, e.natural()));
    drop(e);
    unsafe {
        match was {
            Some(v) => std::env::set_var("QD_FAKE_VOICE", v),
            None => std::env::remove_var("QD_FAKE_VOICE"),
        }
    }
    // ---- what is kept: transcripts as text; audio only with the owner's setting and never for a private folder
    let st_dir = base.join("voice-state");
    let a16 = vec![0.1f32; 16000];
    t.check("voice: no audio is kept by default (keep 0 days)", keep::keep_turn(&st_dir, "s1", 0, false, &a16).is_none(), "");
    t.check("voice: a private (local-only) folder keeps no audio even with keep-audio on", keep::keep_turn(&st_dir, "s1", 7, true, &a16).is_none() && !keep::audio_dir(&st_dir, "s1").exists(), "");
    let kept = keep::keep_turn(&st_dir, "s2", 7, false, &a16);
    t.check("voice: an ordinary folder keeps the turn's audio only when the owner asked (and prune removes it)", kept.as_ref().map(|f| f.is_file()).unwrap_or(false) && keep::prune(&st_dir, 0) == 1, format!("{:?}", kept));
    keep::mark_spoken(&st_dir, "s3", "Open the board.", 120);
    t.check("voice: the spoken message is marked in the transcript as text", keep::spoken(&st_dir, "s3") == vec!["Open the board.".to_string()], "");
    // ---- who speaks: only the open conversation's agent; cards are announced; an approval word is never a message
    let mut r = route::Router::default();
    r.attach(Some("arch".into()));
    let mut roles = HashMap::new();
    roles.insert("sub-coder".to_string(), "coder".to_string());
    let mut said = vec![];
    for ev in [
        json!({"t": "msg_start", "sid": "sub-coder"}),
        json!({"t": "delta", "sid": "sub-coder", "kind": "text", "delta": "I am the coder and I must not speak. Really."}),
        json!({"t": "msg_end", "sid": "sub-coder"}),
        json!({"t": "msg_start", "sid": "arch"}),
        json!({"t": "delta", "sid": "arch", "kind": "thinking", "delta": "Private thoughts are not read."}),
        json!({"t": "delta", "sid": "arch", "kind": "text", "delta": "The coder is done. Here is the code:\n```\nfn main() {}\n```\nAll good."}),
        json!({"t": "msg_end", "sid": "arch"}),
        json!({"t": "approval", "sid": "sub-coder", "reqId": "q1", "tool": "bash", "input": {"command": "cargo test"}}),
    ] {
        said.extend(r.on_event(&ev, &roles));
    }
    let texts: Vec<String> = said.iter().map(|s| match s {
        route::Say::Sentence { text, .. } => text.clone(),
        route::Say::Announce(a) | route::Say::Card { text: a, .. } => format!("ANNOUNCE {}", a),
        route::Say::Forget(_) => "FORGET".into(),
    }).collect();
    t.check(
        "voice: only the architect speaks (no sub-agent, no thinking), code is summarised, the card is announced",
        texts == vec!["The coder is done.".to_string(), "Here is the code:".into(), "A code block of 1 line is on screen.".into(), "All good.".into(), "ANNOUNCE A card is waiting: the coder wants to run cargo test.".into()],
        format!("{:?}", texts),
    );
    let card = said.iter().find_map(|s| match s {
        route::Say::Card { id, .. } => Some(*id),
        _ => None,
    });
    let after = r.on_event(&json!({"t": "approval_done", "sid": "sub-coder", "reqId": "q1", "allow": true}), &roles);
    let gone = after.iter().any(|s| matches!(s, route::Say::Forget(id) if Some(*id) == card));
    t.check("voice: a card that is answered takes back what is said about it", card.is_some() && gone, format!("{} lines", after.len()));
    r.on_event(&json!({"t": "approval", "sid": "sub-coder", "reqId": "q2", "tool": "bash", "input": {"command": "cargo test"}}), &roles);
    t.check("voice: \"allow\" while a card waits is refused (cards are clicked), and is a normal message otherwise", text::command("Allow.", r.card_waiting()) == text::Command::CardWord && text::command("Allow.", false) == text::Command::Message("Allow.".into()), "");
}
