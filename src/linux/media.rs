// Pictures, PDFs, sound and video on Linux: the same functions as ../media.rs, which asks Windows for all of it. Here pictures are read by the
// crate `image`, PDFs drawn by `hayro`, sound taken apart by `symphonia`: all in this program, so that the closed process that reads files
// (toolbox/apart.rs) needs nothing from outside. Moving pictures and the words in a picture need a program of this PC's own (ffmpeg,
// tesseract), and say so where it is missing. Each of them runs in a closed room of its own (os/linux_room.rs): no network, no other program,
// nothing to write, and of the owner's files only the one it was started for. The windows to pick files are the desktop's own (zenity or kdialog).
use crate::toolbox::opened::{self, Opened};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// a picture in memory: 4 bytes a point, red first
#[derive(Clone, Default)]
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}
/// `w` x `h` made to fit in `max` on its longer side; never made larger
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    let long = w.max(h).max(1);
    if long <= max {
        return (w, h);
    }
    let f = max as f64 / long as f64;
    (((w as f64 * f).round() as u32).max(1), ((h as f64 * f).round() as u32).max(1))
}

/// the file this process was given to read, else the one at that place
enum Source {
    Given(Opened),
    Here(std::fs::File),
}
impl Read for Source {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self { Source::Given(f) => f.read(b), Source::Here(f) => f.read(b) }
    }
}
impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match self { Source::Given(f) => f.seek(to), Source::Here(f) => f.seek(to) }
    }
}
fn source(p: &Path) -> std::io::Result<Source> {
    match opened::given() {
        Some(f) => Ok(Source::Given(f)),
        None => std::fs::File::open(p).map(Source::Here),
    }
}

// ---------------------------------------------------------------- pictures
type Reader = image::ImageReader<std::io::BufReader<Source>>;
const NO: &str = "Vabrik cannot open this picture";
fn reader(p: &Path) -> Result<Reader, String> {
    let r = source(p).map_err(|e| format!("{} ({})", NO, e))?;
    let mut r = image::ImageReader::new(std::io::BufReader::new(r)).with_guessed_format().map_err(|e| format!("{} ({})", NO, e))?;
    // (a small file can say that it is a huge picture)
    let mut l = image::Limits::default();
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    Ok(r)
}
fn decoder(p: &Path) -> Result<impl image::ImageDecoder, String> {
    reader(p)?.into_decoder().map_err(|e| format!("{} ({})", NO, e))
}
/// how the camera was held (Exif's 1 to 8)
fn turn(d: &mut impl image::ImageDecoder) -> u16 {
    d.orientation().map(|o| o.to_exif() as u16).unwrap_or(1)
}
/// a picture as it lies in the file, and how the camera was held
fn all(p: &Path, most: u64) -> Result<(image::DynamicImage, u16), String> {
    let mut d = decoder(p)?;
    let (w, h) = image::ImageDecoder::dimensions(&d);
    if w == 0 || h == 0 {
        return Err("this picture has no size".into());
    }
    if w as u64 * h as u64 > most {
        return Err(format!("it has {} x {} points, and a picture with more than {} million is not opened", w, h, most / 1_000_000));
    }
    let t = turn(&mut d);
    Ok((image::DynamicImage::from_decoder(d).map_err(|e| format!("{} ({})", NO, e))?, t))
}
/// any picture this program can open (its first one, for one that moves), upright, at most `max` points on its longer side; the size it really
/// has; and whether it was turned (a camera held on its side writes that beside the picture)
pub fn picture(p: &Path, max: u32) -> Result<(Pix, u32, u32, bool), String> {
    let (i, t) = all(p, POINTS)?;
    let (w, h) = (i.width(), i.height());
    let (sw, sh) = fit(w, h, max);
    let i = if (sw, sh) == (w, h) { i.into_rgba8() } else { image::imageops::thumbnail(&i.into_rgba8(), sw, sh) };
    let pix = upright(Pix { w: sw, h: sh, rgba: i.into_raw() }, t);
    Ok(if (5..=8).contains(&t) { (pix, h, w, true) } else { (pix, w, h, t > 1) })
}
/// how wide and high a picture is as one sees it. Only the head of the file is read
pub fn picture_size(p: &Path) -> Option<(u32, u32)> {
    let mut d = decoder(p).ok()?;
    let (w, h) = image::ImageDecoder::dimensions(&d);
    let t = turn(&mut d);
    (w > 0 && h > 0).then_some(if (5..=8).contains(&t) { (h, w) } else { (w, h) })
}
/// a picture with more points than this is not opened
pub const POINTS: u64 = 250_000_000;
/// a part of a picture, given by its left and top edge, its width and height, each from 0 to 1 of the picture as one sees it
pub type Area = [f64; 4];
pub const WHOLE: Area = [0.0, 0.0, 1.0, 1.0];
/// how many pictures there are in a file: the pages of a scan as TIFF, the steps of a moving GIF
pub fn how_many(p: &Path) -> usize {
    let Ok(r) = reader(p) else { return 1 };
    let kind = r.format();
    let b = r.into_inner();
    match kind {
        Some(image::ImageFormat::Gif) => image::codecs::gif::GifDecoder::new(b).map(|d| image::AnimationDecoder::into_frames(d).take(10_000).take_while(Result::is_ok).count()).unwrap_or(1).max(1),
        Some(image::ImageFormat::Tiff) => tiff_pages(b).unwrap_or(1).max(1),
        _ => 1,
    }
}
/// a TIFF is a chain of pages: each says where the next one lies
fn tiff_pages(mut b: impl Read + Seek) -> Option<usize> {
    let mut h = [0u8; 8];
    b.seek(SeekFrom::Start(0)).ok()?;
    b.read_exact(&mut h).ok()?;
    let little = h[0] == b'I';
    let two = |x: [u8; 2]| if little { u16::from_le_bytes(x) } else { u16::from_be_bytes(x) };
    let four = |x: [u8; 4]| if little { u32::from_le_bytes(x) } else { u32::from_be_bytes(x) };
    if two([h[2], h[3]]) != 42 {
        return None;
    }
    let (mut at, mut n) = (four([h[4], h[5], h[6], h[7]]), 0);
    while at != 0 && n < 10_000 {
        let (mut k, mut next) = ([0u8; 2], [0u8; 4]);
        b.seek(SeekFrom::Start(at as u64)).ok()?;
        b.read_exact(&mut k).ok()?;
        b.seek(SeekFrom::Current(two(k) as i64 * 12)).ok()?;
        b.read_exact(&mut next).ok()?;
        (at, n) = (four(next), n + 1);
    }
    Some(n)
}
/// a part of a picture, its longer side `edge` points long (made larger too, up to eight times), and the size of the whole picture
pub fn part(p: &Path, area: Area, edge: u32) -> Result<(Pix, u32, u32), String> {
    let (i, t) = all(p, POINTS)?;
    let i = i.into_rgba8();
    let whole = upright(Pix { w: i.width(), h: i.height(), rgba: i.into_raw() }, t);
    let (w, h) = (whole.w, whole.h);
    let span = |a: f64, b: f64, n: u32| -> (u32, u32) {
        let from = ((a.clamp(0.0, 1.0) * n as f64).round() as u32).min(n - 1);
        (from, ((b.clamp(0.0, 1.0) * n as f64).round() as u32).saturating_sub(from).max(1))
    };
    let ((l, cw), (o, ch)) = (span(area[0], area[0] + area[2], w), span(area[1], area[1] + area[3], h));
    let by = (edge as f64 / cw.max(ch) as f64).min(8.0);
    let (sw, sh) = (((cw as f64 * by).round() as u32).max(1), ((ch as f64 * by).round() as u32).max(1));
    let img = image::RgbaImage::from_raw(w, h, whole.rgba).ok_or(NO)?;
    let cut = image::imageops::crop_imm(&img, l, o, cw, ch).to_image();
    let out = if (sw, sh) == (cw, ch) { cut } else if by > 1.0 { image::imageops::resize(&cut, sw, sh, image::imageops::FilterType::CatmullRom) } else { image::imageops::thumbnail(&cut, sw, sh) };
    Ok((Pix { w: sw, h: sh, rgba: out.into_raw() }, w, h))
}
/// a photo as it was seen, from how the camera was held (Exif's 1 to 8)
fn upright(p: Pix, t: u16) -> Pix {
    if !(2..=8).contains(&t) {
        return p;
    }
    let (w, h) = (p.w as usize, p.h as usize);
    let (nw, nh) = if t >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; p.rgba.len()];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match t {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (a, b) = ((sy * w + sx) * 4, (y * nw + x) * 4);
            out[b..b + 4].copy_from_slice(&p.rgba[a..a + 4]);
        }
    }
    Pix { w: nw as u32, h: nh as u32, rgba: out }
}

/// write it as a PNG
pub fn save_png(p: &Pix, to: &Path) -> Result<(), String> {
    std::fs::write(to, png(p)?).map_err(|e| e.to_string())
}
pub fn png(p: &Pix) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, p.w, p.h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(&p.rgba)).map_err(|e| e.to_string())?;
    Ok(out)
}
/// as a model is given it: a drawing or a screen as it is, a photo (which would weigh many times as much) as a JPEG
pub fn for_model(p: &Pix) -> Result<(&'static str, Vec<u8>), String> {
    let b = png(p)?;
    Ok(if b.len() > 1_500_000 { ("image/jpeg", jpeg(p)?) } else { ("image/png", b) })
}
/// write it as a JPEG (see-through parts become white)
pub fn save_jpeg(p: &Pix, to: &Path) -> Result<(), String> {
    std::fs::write(to, jpeg(p)?).map_err(|e| e.to_string())
}
pub fn jpeg(p: &Pix) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(p.w as usize * p.h as usize * 3);
    for c in p.rgba.chunks_exact(4) {
        let a = c[3] as u32;
        rgb.extend([c[0], c[1], c[2]].map(|v| ((v as u32 * a + 255 * (255 - a)) / 255) as u8));
    }
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode(&rgb, p.w, p.h, image::ExtendedColorType::Rgb8).map_err(|e| format!("the picture could not be written ({})", e))?;
    Ok(out)
}

/// a program of this PC's, by its full place (toolbox/run.rs asks for one); None: it is not here
fn own(name: &str) -> Option<PathBuf> {
    ["/usr/bin", "/usr/local/bin", "/bin"].iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file())
}
/// what a program of this PC's says to `to` within `secs`, in a closed room; None: it failed, said too much or took too long. `one`: the file
/// it may read, which it finds at ONE_FILE
fn said(exe: &Path, args: &[&std::ffi::OsStr], to: &[u8], secs: u64, one: Option<&std::fs::File>) -> Option<Vec<u8>> {
    let mut c = super::os::closed_on(exe, args, true, 1_500, &[], one).ok()?;
    let (mut i, mut o, to) = (c.to.take()?, c.out.take()?, to.to_vec());
    // (what it says about errors goes nowhere; read, so that it never waits for a reader)
    if let Some(mut e) = c.err.take() {
        std::thread::spawn(move || std::io::copy(&mut e, &mut std::io::sink()));
    }
    let w = std::thread::spawn(move || i.write_all(&to));
    let r = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = (&mut o).take(1 << 30).read_to_end(&mut b);
        b
    });
    let end = Instant::now() + Duration::from_secs(secs);
    let ok = loop {
        match c.ended() {
            Some(s) => break s == 0,
            _ if Instant::now() > end => break false,
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    drop(c);
    let _ = w.join();
    r.join().ok().filter(|_| ok)
}

/// the words in a picture, line by line (tesseract, in the languages it has here). It reads twice: its usual way looks for blocks of text
/// first and sees nothing at all on a page with a single line, so whatever it finds when it looks for scattered words comes behind that.
/// The search for keys in a picture lives on this (SECURITY.md, rule 22)
pub fn words(p: &Pix) -> Result<String, String> {
    let exe = own("tesseract").ok_or("the words in a picture are read by the program tesseract, which is not on this PC (sudo apt install tesseract-ocr)")?;
    let b = png(p)?;
    let read = |way: &str| said(&exe, &["-", "-", "--psm", way].map(std::ffi::OsStr::new), &b, 40, None).map(|t| String::from_utf8_lossy(&t).into_owned());
    let (blocks, apart) = std::thread::scope(|s| {
        let a = s.spawn(|| read("11"));
        (read("3"), a.join().ok().flatten())
    });
    if blocks.is_none() && apart.is_none() {
        return Err("tesseract could not look for text in the picture".into());
    }
    Ok(both(&blocks.unwrap_or_default(), &apart.unwrap_or_default()))
}
/// what the first reading says, and behind it the lines that only the second one has
fn both(first: &str, second: &str) -> String {
    let bare = |s: &str| s.split_whitespace().collect::<String>();
    let clean = |s: &str| -> Vec<String> { s.lines().map(|l| l.trim_end_matches([' ', '\u{c}']).to_string()).collect() };
    let (mut l, has) = (clean(first), bare(first));
    l.dedup_by(|a, b| a.is_empty() && b.is_empty());
    let mut l: Vec<String> = vec![l.join("\n").trim().to_string()];
    l.extend(clean(second).into_iter().filter(|x| !bare(x).is_empty() && !has.contains(&bare(x))));
    l.join("\n").trim().to_string()
}
#[cfg(test)]
mod two_readings {
    #[test]
    fn a_line_that_only_the_second_reading_has_is_not_lost() {
        assert_eq!(super::both("Invoice 4711\n\n\nof 3 May\n\u{c}", "Invoice\n4711\nof 3 May\ntoken = x\n"), "Invoice 4711\n\nof 3 May\ntoken = x");
        assert_eq!(super::both("", "-----\nBEGIN\n\u{c}"), "-----\nBEGIN");
        assert_eq!(super::both("a b\n", ""), "a b");
    }
}

// ---------------------------------------------------------------- PDFs
use hayro::hayro_interpret::InterpreterSettings;
use hayro::vello_cpu::{RenderContext, Resources, color::palette::css::WHITE};
pub struct Pdf(hayro::hayro_syntax::Pdf);
impl Pdf {
    pub fn open(p: &Path, _secs: u64) -> Result<Pdf, String> {
        let mut b = vec![];
        let no = "Vabrik cannot open this PDF";
        source(p).and_then(|mut s| s.read_to_end(&mut b)).map_err(|e| format!("{} ({})", no, e))?;
        hayro::hayro_syntax::Pdf::new(b).map(Pdf).map_err(|e| format!("{} ({})", no, match e { hayro::hayro_syntax::LoadPdfError::Decryption(_) => "it is locked with a password", _ => "it is damaged" }))
    }
    pub fn pages(&self) -> usize {
        self.0.pages().len()
    }
    /// a part of page `n` (the first is 0), its longer side `edge` points long, and the size of the page in points of 1/72 inch
    pub fn draw(&self, n: usize, area: Area, edge: u32, _secs: u64) -> Result<(Pix, f64, f64), String> {
        let l = self.0.pages();
        let pg = l.get(n).ok_or("this page is not there")?;
        let (pw, ph) = pg.render_dimensions();
        let (pw, ph) = (pw as f64, ph as f64);
        let (w, h) = (pw * area[2], ph * area[3]);
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
            return Err("this page has no size".into());
        }
        let by = edge as f64 / w.max(h);
        let size = |v: f64| ((v * by).round() as u32).clamp(1, edge.min(16_000)) as u16;
        let mut ctx = RenderContext::new(size(w), size(h));
        let at = hayro::kurbo::Affine::translate((-pw * area[0] * by, -ph * area[1] * by)) * hayro::kurbo::Affine::scale(by) * hayro::hayro_interpret::util::TransformExt::to_kurbo(&pg.initial_transform(true));
        hayro::render_into(pg, &hayro::RenderCache::new(), &InterpreterSettings::default(), &hayro::RenderSettings::default(), &mut ctx, at);
        ctx.flush();
        let mut to = hayro::vello_cpu::Pixmap::new(ctx.width(), ctx.height());
        ctx.render_with(&mut to, &mut Resources::default(), hayro::vello_cpu::RasterizerSettings { target_init: hayro::vello_cpu::TargetInit::Clear(WHITE), ..Default::default() });
        Ok((Pix { w: to.width() as u32, h: to.height() as u32, rgba: to.data_as_u8_slice().to_vec() }, pw, ph))
    }
}

// ---------------------------------------------------------------- sound
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions, well_known as codec};
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType, probe::Hint};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::units::Time;

/// how the sound in a file is kept
#[derive(Clone, Debug, Default)]
pub struct SoundKind {
    pub ch: usize,
    pub sr: u32,
    /// how it is packed ("MP3"); empty when there is no short name for it
    pub packed: &'static str,
    pub secs: f64,
}
struct Whole(std::sync::Mutex<Source>, u64);
impl Read for Whole {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.get_mut().unwrap_or_else(|e| e.into_inner()).read(b)
    }
}
impl Seek for Whole {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.get_mut().unwrap_or_else(|e| e.into_inner()).seek(to)
    }
}
impl MediaSource for Whole {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.1)
    }
}
struct Hearing {
    from: Box<dyn FormatReader>,
    by: Box<dyn AudioDecoder>,
    track: u32,
    kind: SoundKind,
}
/// a reader that gives the sound as numbers; None when the file has no sound
fn hearing(p: &Path) -> Result<Option<Hearing>, String> {
    hearing_of(p, 0)
}
/// (`said`: how many channels it has, where only its first piece told so)
fn hearing_of(p: &Path, said: usize) -> Result<Option<Hearing>, String> {
    let no = |e: &dyn std::fmt::Display| format!("Vabrik cannot open this file ({})", e);
    let mut s = source(p).map_err(|e| no(&e))?;
    let long = s.seek(SeekFrom::End(0)).and_then(|n| s.seek(SeekFrom::Start(0)).map(|_| n)).map_err(|e| no(&e))?;
    if long == 0 {
        return Err("this file is empty".into());
    }
    let mut hint = Hint::new();
    if let Some(e) = p.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let from = symphonia::default::get_probe().probe(&hint, MediaSourceStream::new(Box::new(Whole(std::sync::Mutex::new(s), long)), Default::default()), Default::default(), Default::default()).map_err(|e| match e {
        symphonia::core::errors::Error::Unsupported(_) => "Vabrik does not know this kind of sound file. It reads MP3, WAV, FLAC, OGG and M4A".into(),
        e => no(&e),
    })?;
    let Some(t) = from.default_track(TrackType::Audio) else { return Ok(None) };
    let a = t.codec_params.as_ref().and_then(|c| c.audio()).ok_or("this sound is packed in a way that Vabrik does not know")?;
    let by = symphonia::default::get_codecs().make_audio_decoder(a, &AudioDecoderOptions::default()).map_err(|_| "this sound is packed in a way that Vabrik does not know".to_string())?;
    let c = a.codec;
    let packed = [(codec::CODEC_ID_MP3, "MP3"), (codec::CODEC_ID_AAC, "AAC"), (codec::CODEC_ID_FLAC, "FLAC"), (codec::CODEC_ID_ALAC, "ALAC"), (codec::CODEC_ID_OPUS, "Opus"), (codec::CODEC_ID_VORBIS, "Vorbis")].into_iter().find(|k| k.0 == c).map(|k| k.1);
    let packed = packed.unwrap_or(if c.to_string().contains("pcm") || [codec::CODEC_ID_PCM_S16LE, codec::CODEC_ID_PCM_S24LE, codec::CODEC_ID_PCM_S32LE, codec::CODEC_ID_PCM_F32LE, codec::CODEC_ID_PCM_U8].contains(&c) { "PCM" } else { "" });
    // (a file that says 0 of them a second has no length, and would be worked on for ever)
    let sr = a.sample_rate.unwrap_or(48_000);
    if sr == 0 {
        return Err("this file is damaged: it says that its sound has no speed".into());
    }
    let ch = a.channels.as_ref().map(|c| c.count()).filter(|n| *n > 0).unwrap_or(said);
    let secs = match (t.time_base, t.duration, t.num_frames) {
        (Some(b), Some(d), _) => b.calc_duration(d).map(|t| t.as_secs_f64()).unwrap_or(0.0),
        (_, _, Some(n)) => n as f64 / sr as f64,
        _ => 0.0,
    };
    let track = t.id;
    let mut h = Hearing { from, by, track, kind: SoundKind { ch, sr, packed, secs } };
    if h.kind.ch == 0 {
        // (some kinds say it only in their first piece: then the file is begun again)
        let Some((_, _, ch)) = h.next()? else { return Ok(None) };
        return hearing_of(p, ch.max(1));
    }
    Ok(Some(h))
}
impl Hearing {
    /// the next piece: when it plays (seconds), its samples with all channels of a moment side by side, and how many channels
    fn next(&mut self) -> Result<Option<(f64, Vec<f32>, usize)>, String> {
        use symphonia::core::errors::Error;
        loop {
            let k = match self.from.next_packet() {
                Ok(Some(k)) => k,
                Ok(None) | Err(Error::ResetRequired) => return Ok(None),
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(e) => return Err(format!("the file broke off ({})", e)),
            };
            if k.track_id != self.track {
                continue;
            }
            let base = self.from.tracks().iter().find(|t| t.id == self.track).and_then(|t| t.time_base);
            let at = base.and_then(|b| b.calc_time(k.pts)).map(|t| t.as_secs_f64()).unwrap_or(0.0);
            match self.by.decode(&k) {
                Ok(b) => {
                    let (mut x, ch) = (vec![], b.spec().channels().count().max(1));
                    b.copy_to_vec_interleaved(&mut x);
                    return Ok(Some((at, x, ch)));
                }
                Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
                Err(e) => return Err(format!("the file broke off ({})", e)),
            }
        }
    }
}
pub fn sound_kind(p: &Path) -> Result<Option<SoundKind>, String> {
    Ok(hearing(p)?.map(|h| h.kind))
}
/// the sound of a file piece by piece, from `from` seconds on, so that a long one never lies in memory: `each` gets the samples
/// with all channels of a moment side by side, until it says stop (false)
pub fn sound_in(p: &Path, from: f64, each: &mut dyn FnMut(&[f32]) -> bool) -> Result<Option<SoundKind>, String> {
    let Some(mut h) = hearing(p)? else { return Ok(None) };
    if from > 0.0 {
        let to = SeekTo::Time { time: Time::try_from_secs_f64(from).unwrap_or_default(), track_id: Some(h.track) };
        match h.from.seek(SeekMode::Accurate, to) {
            Ok(_) => h.by.reset(),
            // (behind the end that the file names, and that may be wrong: from the beginning on to that place)
            Err(_) if from >= h.kind.secs => match hearing(p)? {
                Some(again) => h = again,
                None => return Ok(None),
            },
            Err(e) => return Err(format!("Vabrik cannot jump to that place in the file ({})", e)),
        }
    }
    // (a jump lands a little before: up to the place that was asked for, samples are left out)
    let mut skip: Option<usize> = None;
    'all: while let Some((at, x, _)) = h.next()? {
        // (the sound of a film may begin later than its pictures: until then it is silent, so that each moment has the film's time)
        if skip.is_none() && at - from > 0.1 {
            let mut n = ((at - from) * h.kind.sr as f64).round() as usize;
            while n > 0 {
                let some = n.min(h.kind.sr as usize);
                if !each(&vec![0.0; some * h.kind.ch]) {
                    break 'all;
                }
                n -= some;
            }
        }
        let left = skip.get_or_insert_with(|| ((from - at).max(0.0) * h.kind.sr as f64).round() as usize * h.kind.ch);
        let n = (*left).min(x.len());
        *left -= n;
        if n < x.len() && !each(&x[n..]) {
            break;
        }
    }
    Ok(Some(h.kind))
}
/// the sound of a file as one channel, and its rate; None when it has none
pub fn sound(p: &Path) -> Result<Option<(Vec<f32>, u32)>, String> {
    let (mut out, mut ch) = (vec![], 0);
    if let Some(k) = sound_kind(p)? {
        ch = k.ch;
    }
    Ok(sound_in(p, 0.0, &mut |x| {
        out.extend(x.chunks_exact(ch.max(1)).map(|f| f.iter().sum::<f32>() / f.len() as f32));
        true
    })?.map(|k| (out, k.sr)))
}

// ---------------------------------------------------------------- moving pictures (ffmpeg of this PC)
const FF: &str = "the pictures of a video are shown by the program ffmpeg, which is not on this PC (sudo apt install ffmpeg)";
/// how long, how wide and how high; the numbers ffprobe gives
fn video(f: &std::fs::File) -> Result<(f64, u32, u32), String> {
    let exe = own("ffprobe").ok_or(FF)?;
    let a = ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height:format=duration", "-of", "default=nw=1", "-i", super::os::ONE_FILE].map(std::ffi::OsStr::new);
    let t = said(&exe, &a, &[], 30, Some(f)).ok_or("ffmpeg cannot open this video")?;
    let t = String::from_utf8_lossy(&t);
    let n = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')?.trim().parse::<f64>().ok());
    match (n("width"), n("height")) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Ok((n("duration").unwrap_or(0.0), w as u32, h as u32)),
        _ => Err("there is no picture in this file".into()),
    }
}
/// `n` pictures from a video, evenly spread, each with its time in seconds, and how long the video is
pub fn stills(p: &Path, n: usize, max: u32) -> Result<(Vec<(f64, Pix)>, f64), String> {
    frames(&std::fs::File::open(p).map_err(|e| e.to_string())?, max, &|secs| (0..n.max(1)).map(|i| secs * (i as f64 + 0.5) / n.max(1) as f64).collect())
}
/// the picture at one moment (its own time beside it) and the length of the video
pub fn moment(p: &Path, at: f64, max: u32) -> Result<(f64, Pix, f64), String> {
    moment_of(&std::fs::File::open(p).map_err(|e| e.to_string())?, at, max)
}
/// the same of a file that is open already
pub fn moment_of(f: &std::fs::File, at: f64, max: u32) -> Result<(f64, Pix, f64), String> {
    let (mut l, secs) = frames(f, max, &|_| vec![at])?;
    let (t, pix) = l.remove(0);
    Ok((t, pix, secs))
}
/// how long a film is; an error: it has no moving pictures
pub fn film(f: &std::fs::File) -> Result<f64, String> {
    video(f).map(|v| v.0)
}
fn frames(f: &std::fs::File, max: u32, times: &dyn Fn(f64) -> Vec<f64>) -> Result<(Vec<(f64, Pix)>, f64), String> {
    let (secs, ..) = video(f)?;
    let exe = own("ffmpeg").ok_or(FF)?;
    let (mut out, small) = (vec![], format!("scale='min({m},iw)':'min({m},ih)':force_original_aspect_ratio=decrease", m = max));
    for at in times(secs) {
        let at = at.clamp(0.0, (secs - 0.05).max(0.0));
        let t = format!("{:.3}", at);
        let (first, last) = (["-v", "error", "-nostdin", "-filter_threads", "1", "-threads", "1", "-ss", &t, "-i"], ["-frames:v", "1", "-threads", "1", "-vf", &small, "-f", "image2pipe", "-c:v", "png", "-"]);
        let a: Vec<&std::ffi::OsStr> = first.iter().map(std::ffi::OsStr::new).chain([std::ffi::OsStr::new(super::os::ONE_FILE)]).chain(last.iter().map(std::ffi::OsStr::new)).collect();
        let Some(b) = said(&exe, &a, &[], 60, Some(f)).filter(|b| !b.is_empty()) else { continue };
        let Ok(i) = image::load_from_memory_with_format(&b, image::ImageFormat::Png) else { continue };
        let i = i.into_rgba8();
        out.push((at, Pix { w: i.width(), h: i.height(), rgba: i.into_raw() }));
    }
    if out.is_empty() { Err("ffmpeg cannot show this video".into()) } else { Ok((out, secs)) }
}

// ---------------------------------------------------------------- picking files
/// is there a window to pick files in? It comes from a small program of the desktop's
pub fn can_pick() -> Result<(), String> {
    ["zenity", "kdialog"].iter().any(|n| own(n).is_some()).then_some(()).ok_or_else(|| "This desktop has no window for choosing files. The package zenity brings one.".into())
}
/// the desktop's own "Open" window: the files that were picked, none when it was closed
pub fn pick(_owner: isize) -> Vec<PathBuf> {
    open_files("Attach files", &["--multiple", "--separator=\n"], &["--multiple", "--separate-output"], None)
}
/// the same for one file; `title` says which
pub fn pick_one(_owner: isize, title: &'static str) -> Option<PathBuf> {
    open_files(title, &[], &[], None).pop()
}
/// the same for a folder; it opens at `from`, or at the nearest folder above it that is there
pub fn pick_folder(_owner: isize, title: &'static str, from: &Path) -> Option<PathBuf> {
    let at = from.ancestors().find(|p| p.is_absolute() && p.is_dir()).map(Path::to_path_buf);
    open_files(title, &["--directory"], &[], Some(at.unwrap_or("/".into()))).pop()
}
fn open_files(title: &str, zenity: &[&str], kdialog: &[&str], folder: Option<PathBuf>) -> Vec<PathBuf> {
    let mut c;
    if let Some(z) = own("zenity") {
        c = Command::new(z);
        c.args(["--file-selection", "--title", title]).args(zenity);
        if let Some(d) = &folder {
            c.arg(format!("--filename={}/", d.display()));
        }
    } else if let Some(k) = own("kdialog") {
        c = Command::new(k);
        c.args(["--title", title]).args(kdialog).arg(if folder.is_some() { "--getexistingdirectory" } else { "--getopenfilename" }).arg(folder.unwrap_or_else(|| super::os::home().unwrap_or("/".into())));
    } else {
        return vec![];
    }
    let o = c.stdin(Stdio::null()).stderr(Stdio::null()).output();
    o.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.starts_with('/')).map(PathBuf::from).collect()).unwrap_or_default()
}
/// files that were copied in the desktop's file manager, from the clipboard
pub fn copied_files() -> Vec<PathBuf> {
    arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).unwrap_or_default()
}

// ---------------------------------------------------------------- for the tests
/// a short video with a sound, made by ffmpeg: `n` seconds, each a plain colour of its own (red, green, blue, white, as on Windows)
pub fn test_video(to: &Path, n: u32, tone: &[f32], sr: u32) -> Result<(), String> {
    let exe = own("ffmpeg").ok_or(FF)?;
    let wav = to.with_extension("tone.wav");
    let b: Vec<u8> = tone.iter().flat_map(|s| s.to_le_bytes()).collect();
    std::fs::write(&wav, &b).map_err(|e| e.to_string())?;
    let one: Vec<String> = (0..n as usize).map(|i| format!("color=c={}:s=320x240:r=10:d=1[c{}]", ["0xdc0000", "0x00c800", "0x0000dc", "0xdcdcdc"][i % 4], i)).collect();
    let (pic, rate) = (format!("{};{}concat=n={}:v=1:a=0", one.join(";"), (0..n).map(|i| format!("[c{}]", i)).collect::<String>(), n), sr.to_string());
    let mut c = Command::new(exe);
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", &pic]);
    // (without a sound there is none to go with it: "the shorter of the two" would be a film of no length)
    if !tone.is_empty() {
        c.args(["-f", "f32le", "-ar", &rate, "-ac", "1", "-i"]).arg(&wav).arg("-shortest");
    }
    let ok = c.args(["-pix_fmt", "yuv420p"]).arg(to).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&wav);
    if ok { Ok(()) } else { Err("ffmpeg could not make it".into()) }
}
/// does a file have a picture that moves, does it have sound, and how long is it?
pub fn plays(p: &Path) -> Option<(bool, bool, f64)> {
    let (s, v) = (sound_kind(p).ok().flatten(), std::fs::File::open(p).ok().and_then(|f| video(&f).ok()));
    (s.is_some() || v.is_some()).then(|| (v.is_some(), s.is_some(), v.map(|v| v.0).or(s.map(|s| s.secs)).unwrap_or(0.0)))
}
