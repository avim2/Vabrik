// Microphone in (16 kHz mono) and speaker out (48 kHz mono, played at the device's rate) through cpal (WASAPI). Test
// stand-ins: a fixture microphone that plays a WAV into the pipeline in real time, and a null speaker that consumes
// samples in real time and keeps what it "played" for the checks. The phone seam (RemoteAudio, mod.rs) plugs in here.
use super::fx::{fade_len, Resampler, OUT_SR};
use super::stt::SR as IN_SR;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn dev_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| d.id().map(|i| i.to_string()).unwrap_or_else(|_| "?".into()))
}

/// (microphones, speakers) by name
pub fn list_devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let ins = host.input_devices().map(|d| d.map(|x| dev_name(&x)).collect()).unwrap_or_default();
    let outs = host.output_devices().map(|d| d.map(|x| dev_name(&x)).collect()).unwrap_or_default();
    (ins, outs)
}

fn find(input: bool, name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if !name.is_empty() {
        let list = if input { host.input_devices().ok() } else { host.output_devices().ok() };
        if let Some(mut l) = list {
            if let Some(d) = l.find(|d| dev_name(d) == name) {
                return Some(d);
            }
        }
    }
    if input { host.default_input_device() } else { host.default_output_device() }
}

/// a device that went away while it was in use: a headset that was switched off, a dock that was unplugged, a screen that sleeps. The stream says so once
/// and gives or takes nothing from then on; the engine opens another
#[derive(Clone, Default)]
struct Lost(Arc<AtomicBool>);
impl Lost {
    fn hears(&self, e: &cpal::Error) {
        use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
        // (after these the stream goes on)
        if !matches!(e.kind(), DeviceChanged | RealtimeDenied | Xrun) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    fn is(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------- speaker

#[derive(Default)]
struct PlayState {
    /// samples at the device rate, mono
    queue: VecDeque<f32>,
    /// samples left in a fade-out (barge-in)
    fade: usize,
    fade_total: usize,
    /// samples handed to the device since the start
    played: u64,
    /// samples ever queued (device rate)
    queued: u64,
    /// sentence starts: (queued position, reply id, sentence index)
    marks: VecDeque<(u64, u64, usize)>,
    /// the null speaker keeps what it played (tests)
    capture: Option<Vec<f32>>,
}

pub struct Player {
    st: Arc<Mutex<PlayState>>,
    rate: u32,
    stop: Arc<AtomicBool>,
    lost: Lost,
    pub name: String,
}

impl Player {
    /// the named speaker (or the Windows default) through a stream that lives in its own thread
    pub fn open(name: &str) -> Result<Player, String> {
        let st = Arc::new(Mutex::new(PlayState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<Result<(u32, String), String>>();
        let (st2, stop2, name2) = (st.clone(), stop.clone(), name.to_string());
        let lost = Lost::default();
        let lost2 = lost.clone();
        std::thread::Builder::new()
            .name("voice-speaker".into())
            .spawn(move || {
                let Some(dev) = find(false, &name2) else {
                    let _ = tx.send(Err("no speaker found".into()));
                    return;
                };
                let dname = dev_name(&dev);
                let cfg = match dev.default_output_config() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Err(format!("speaker {}: {}", dname, e)));
                        return;
                    }
                };
                let ch = cfg.channels() as usize;
                let rate = cfg.sample_rate();
                let sc: cpal::StreamConfig = cfg.config();
                let st3 = st2.clone();
                let stream = dev.build_output_stream::<f32, _, _>(
                    sc,
                    move |data: &mut [f32], _| {
                        let mut s = st3.lock().unwrap();
                        for frame in data.chunks_mut(ch) {
                            let v = next_sample(&mut s);
                            for x in frame.iter_mut() {
                                *x = v;
                            }
                        }
                    },
                    move |e: cpal::Error| lost2.hears(&e),
                    None,
                );
                let stream = match stream {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = tx.send(Err(format!("speaker {}: {}", dname, e)));
                        return;
                    }
                };
                if let Err(e) = stream.play() {
                    let _ = tx.send(Err(format!("speaker {}: {}", dname, e)));
                    return;
                }
                let _ = tx.send(Ok((rate, dname)));
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        let (rate, name) = rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "the speaker did not open".to_string())??;
        Ok(Player { st, rate, stop, lost, name })
    }

    /// a stand-in speaker: consumes samples in real time (48 kHz) and keeps them
    pub fn null() -> Player {
        let st = Arc::new(Mutex::new(PlayState { capture: Some(vec![]), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st2, stop2) = (st.clone(), stop.clone());
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let mut done: u64 = 0;
            while !stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let due = (t0.elapsed().as_secs_f64() * OUT_SR as f64) as u64;
                let mut s = st2.lock().unwrap();
                while done < due {
                    let v = next_sample(&mut s);
                    if let Some(c) = s.capture.as_mut() {
                        c.push(v);
                    }
                    done += 1;
                }
            }
        });
        Player { st, rate: OUT_SR, stop, lost: Lost::default(), name: "test speaker".into() }
    }
    /// its device went away: nothing that is queued here is played any more
    pub fn lost(&self) -> bool {
        self.lost.is()
    }

    /// queue one sentence (48 kHz) for reply `id`, sentence `idx`
    pub fn push(&self, x48: &[f32], id: u64, idx: usize) {
        let y = if self.rate == OUT_SR { x48.to_vec() } else { super::fx::resample(x48, OUT_SR, self.rate) };
        let mut s = self.st.lock().unwrap();
        let at = s.queued;
        s.marks.push_back((at, id, idx));
        s.queued += y.len() as u64;
        s.queue.extend(y);
    }
    /// stop at once with a 30 ms fade and drop everything queued; returns the (reply, sentence) that was playing
    pub fn stop_now(&self) -> Option<(u64, usize)> {
        let mut s = self.st.lock().unwrap();
        let cur = current_mark(&s);
        if s.queue.is_empty() {
            s.marks.clear();
            return None;
        }
        let f = fade_len(self.rate).min(s.queue.len());
        s.queue.truncate(f);
        s.fade = f;
        s.fade_total = f.max(1);
        s.queued = s.played + f as u64;
        s.marks.clear();
        cur
    }
    /// take what belongs to reply `id` out of the queue; if it is sounding just now, it fades out in 30 ms. The rest is played
    /// as it was. True: there was something to take
    pub fn cut(&self, id: u64) -> bool {
        let mut s = self.st.lock().unwrap();
        cut_out(&mut s, id, fade_len(self.rate))
    }
    pub fn playing(&self) -> bool {
        !self.st.lock().unwrap().queue.is_empty()
    }
    /// (reply, sentence) now playing
    pub fn current(&self) -> Option<(u64, usize)> {
        let s = self.st.lock().unwrap();
        if s.queue.is_empty() { None } else { current_mark(&s) }
    }
    /// the stand-in speaker's record (tests)
    pub fn captured(&self) -> Vec<f32> {
        self.st.lock().unwrap().capture.clone().unwrap_or_default()
    }
    /// recent output level, for the echo guard (0..1 peak of the next 100 ms)
    pub fn out_level(&self) -> f32 {
        let s = self.st.lock().unwrap();
        s.queue.iter().take(self.rate as usize / 10).fold(0f32, |m, v| m.max(v.abs()))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn current_mark(s: &PlayState) -> Option<(u64, usize)> {
    s.marks.iter().filter(|m| m.0 <= s.played).last().map(|m| (m.1, m.2))
}

fn cut_out(s: &mut PlayState, id: u64, fade: usize) -> bool {
    let (played, end) = (s.played, s.queued);
    let marks: Vec<(u64, u64, usize)> = s.marks.iter().copied().collect();
    let until = |i: usize| marks.get(i + 1).map_or(end, |m| m.0);
    if !marks.iter().enumerate().any(|(i, m)| m.1 == id && until(i) > played) {
        return false;
    }
    let old: Vec<f32> = std::mem::take(&mut s.queue).into();
    let at = |p: u64| (p.max(played) - played) as usize;
    // (what is before the first mark is the end of a fade)
    s.queue.extend(&old[..marks.first().map_or(0, |m| at(m.0))]);
    s.marks.clear();
    for (i, m) in marks.iter().enumerate() {
        let piece = &old[at(m.0)..at(until(i))];
        let sounding = m.0 < played && !piece.is_empty();
        if m.1 != id {
            let from = if m.0 < played { m.0 } else { played + s.queue.len() as u64 };
            s.marks.push_back((from, m.1, m.2));
            s.queue.extend(piece);
        } else if sounding {
            let f = fade.min(piece.len());
            s.marks.push_back(*m);
            s.queue.extend(&piece[..f]);
            s.fade = f;
            s.fade_total = f.max(1);
        }
    }
    s.queued = played + s.queue.len() as u64;
    true
}

fn next_sample(s: &mut PlayState) -> f32 {
    match s.queue.pop_front() {
        Some(v) => {
            s.played += 1;
            if s.fade > 0 {
                let g = s.fade as f32 / s.fade_total as f32;
                s.fade -= 1;
                v * g
            } else {
                v
            }
        }
        None => 0.0,
    }
}

// ---------------------------------------------------------------- microphone

#[derive(Default)]
struct MicState {
    buf: VecDeque<f32>,
    level: f32,
    /// total 16 kHz samples received
    total: u64,
}

pub struct Mic {
    st: Arc<Mutex<MicState>>,
    stop: Arc<AtomicBool>,
    lost: Lost,
    pub name: String,
}

const MIC_KEEP: usize = IN_SR as usize * 90;

fn mic_push(st: &Arc<Mutex<MicState>>, x: &[f32]) {
    let mut s = st.lock().unwrap();
    let pk = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    s.level = s.level * 0.6 + pk * 0.4;
    s.total += x.len() as u64;
    s.buf.extend(x.iter().copied());
    let n = s.buf.len();
    if n > MIC_KEEP {
        s.buf.drain(..n - MIC_KEEP);
    }
}

impl Mic {
    pub fn open(name: &str) -> Result<Mic, String> {
        let st = Arc::new(Mutex::new(MicState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
        let (st2, stop2, name2) = (st.clone(), stop.clone(), name.to_string());
        let lost = Lost::default();
        let lost2 = lost.clone();
        std::thread::Builder::new()
            .name("voice-mic".into())
            .spawn(move || {
                let Some(dev) = find(true, &name2) else {
                    let _ = tx.send(Err("no microphone found".into()));
                    return;
                };
                let dname = dev_name(&dev);
                let cfg = match dev.default_input_config() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Err(format!("microphone {}: {}", dname, e)));
                        return;
                    }
                };
                let ch = cfg.channels() as usize;
                let rate = cfg.sample_rate();
                let fmt = cfg.sample_format();
                let sc: cpal::StreamConfig = cfg.config();
                let rs = Arc::new(Mutex::new(Resampler::new(rate, IN_SR)));
                let st3 = st2.clone();
                let feed = move |mono: Vec<f32>| {
                    let y = rs.lock().unwrap().process(&mono);
                    mic_push(&st3, &y);
                };
                let err = move |e: cpal::Error| lost2.hears(&e);
                let stream = match fmt {
                    cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(sc, move |d: &[f32], _| feed(d.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect()), err, None),
                    cpal::SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(sc, move |d: &[i16], _| feed(d.chunks(ch).map(|f| f.iter().map(|v| *v as f32 / 32768.0).sum::<f32>() / ch as f32).collect()), err, None),
                    cpal::SampleFormat::I32 => dev.build_input_stream::<i32, _, _>(sc, move |d: &[i32], _| feed(d.chunks(ch).map(|f| f.iter().map(|v| *v as f32 / 2147483648.0).sum::<f32>() / ch as f32).collect()), err, None),
                    f => {
                        let _ = tx.send(Err(format!("microphone {}: sample format {:?} not supported", dname, f)));
                        return;
                    }
                };
                let stream = match stream {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = tx.send(Err(format!("microphone {}: {}", dname, e)));
                        return;
                    }
                };
                if let Err(e) = stream.play() {
                    let _ = tx.send(Err(format!("microphone {}: {}", dname, e)));
                    return;
                }
                let _ = tx.send(Ok(dname));
                while !stop2.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        let name = rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "the microphone did not open".to_string())??;
        Ok(Mic { st, stop, lost, name })
    }

    /// a stand-in microphone: silence, plus whatever `feed` plays into it, in real time (20 ms chunks)
    pub fn fixture() -> (Mic, FixtureFeed) {
        let st = Arc::new(Mutex::new(MicState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let pending: Arc<Mutex<VecDeque<f32>>> = Default::default();
        let (st2, stop2, p2) = (st.clone(), stop.clone(), pending.clone());
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let mut done: u64 = 0;
            while !stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
                let due = (t0.elapsed().as_secs_f64() * IN_SR as f64) as u64;
                let n = (due - done) as usize;
                if n == 0 {
                    continue;
                }
                let mut chunk = Vec::with_capacity(n);
                {
                    let mut p = p2.lock().unwrap();
                    for _ in 0..n {
                        chunk.push(p.pop_front().unwrap_or(0.0));
                    }
                }
                mic_push(&st2, &chunk);
                done = due;
            }
        });
        (Mic { st, stop, lost: Lost::default(), name: "test microphone".into() }, FixtureFeed { pending })
    }
    /// its device went away: nothing more comes from it
    pub fn lost(&self) -> bool {
        self.lost.is()
    }

    /// all samples from `from` (absolute 16 kHz index) on, and the absolute index of the first one returned
    pub fn since(&self, from: u64) -> (Vec<f32>, u64) {
        let s = self.st.lock().unwrap();
        let first = s.total - s.buf.len() as u64;
        let st = from.max(first);
        let skip = (st - first) as usize;
        (s.buf.iter().skip(skip).copied().collect(), st)
    }
    /// another handle on the same microphone (the fixture is shared; dropping this one does not stop it)
    pub fn share(&self) -> Mic {
        Mic { st: self.st.clone(), stop: Arc::new(AtomicBool::new(false)), lost: self.lost.clone(), name: self.name.clone() }
    }
    pub fn total(&self) -> u64 {
        self.st.lock().unwrap().total
    }
    pub fn level(&self) -> f32 {
        self.st.lock().unwrap().level
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// plays samples (16 kHz) into a fixture microphone
#[derive(Clone)]
pub struct FixtureFeed {
    pending: Arc<Mutex<VecDeque<f32>>>,
}

impl FixtureFeed {
    pub fn play(&self, x16: &[f32]) {
        self.pending.lock().unwrap().extend(x16.iter().copied());
    }
    pub fn busy(&self) -> bool {
        !self.pending.lock().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a stream that says it goes on is left alone; any other word of it means that nothing comes any more
    #[test]
    fn when_a_device_is_gone() {
        use cpal::ErrorKind::*;
        for (kind, gone) in [(DeviceNotAvailable, true), (StreamInvalidated, true), (BackendError, true), (Xrun, false), (DeviceChanged, false), (RealtimeDenied, false)] {
            let l = Lost::default();
            l.clone().hears(&kind.into());
            assert_eq!(l.is(), gone, "{:?}", kind);
        }
    }
    /// three replies wait (1, 2, 1 again, 3): each sample says whose it is
    fn queued() -> PlayState {
        let mut s = PlayState::default();
        for (id, n) in [(1u64, 100usize), (2, 50), (1, 40), (3, 60)] {
            let at = s.queued;
            s.marks.push_back((at, id, 0));
            s.queued += n as u64;
            s.queue.extend(std::iter::repeat_n(id as f32, n));
        }
        s
    }
    fn rest(s: &mut PlayState) -> Vec<f32> {
        (0..s.queue.len()).map(|_| next_sample(s)).collect()
    }

    #[test]
    fn a_reply_is_cut_out_and_the_others_stay() {
        // nothing sounds yet: only 2 and 3 are left, whole and in their order
        let mut s = queued();
        assert!(cut_out(&mut s, 1, 10));
        assert_eq!(current_mark(&s), Some((2, 0)));
        assert_eq!(rest(&mut s), [vec![2.0; 50], vec![3.0; 60]].concat());
        assert_eq!(s.played, s.queued);
        // it sounds: it fades out, then the next one comes at full strength
        let mut s = queued();
        (0..30).for_each(|_| drop(next_sample(&mut s)));
        assert!(cut_out(&mut s, 1, 10));
        assert_eq!(current_mark(&s), Some((1, 0)));
        let l = rest(&mut s);
        assert_eq!(l.len(), 10 + 110);
        assert!(l[..10].windows(2).all(|w| w[1] < w[0]) && l[9] < 0.2, "{:?}", &l[..10]);
        assert_eq!(l[10..], [vec![2.0; 50], vec![3.0; 60]].concat());
        assert_eq!(current_mark(&s), Some((3, 0)));
        // another one sounds: it goes on without a gap
        let mut s = queued();
        (0..30).for_each(|_| drop(next_sample(&mut s)));
        assert!(cut_out(&mut s, 2, 10));
        assert_eq!(rest(&mut s), [vec![1.0; 110], vec![3.0; 60]].concat());
        // what is not there, or was heard already, changes nothing
        let mut s = queued();
        (0..160).for_each(|_| drop(next_sample(&mut s)));
        let left = s.queue.len();
        assert!(!cut_out(&mut s, 7, 10) && !cut_out(&mut s, 2, 10) && s.queue.len() == left);
    }
}
