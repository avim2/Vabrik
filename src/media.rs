// Pictures, video, sound and the words in a picture, read with what Windows itself brings (WIC, Media Foundation, its own
// text recognition): no program is started, nothing is downloaded and nothing leaves this PC. The toolbox uses it in a
// process of its own (toolbox/apart.rs).
// Everything here belongs on a worker thread. (For Linux and the Mac this is the file to write again.)
use crate::toolbox::opened::{self, Opened};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{E_NOTIMPL, GENERIC_READ, HWND, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION, STG_E_INVALIDPOINTER, STG_E_READFAULT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Com::{ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_SET};
use windows::Win32::System::WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOnFile, CreateRandomAccessStreamOverStream};
use windows::Win32::UI::Shell::{FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::core::{GUID, HRESULT, HSTRING, Interface, Ref, implement, w};

/// a picture in memory: 4 bytes a point, red first
#[derive(Clone, Default)]
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

fn say(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| match e.message().trim().trim_end_matches('.') { "" => what.to_string(), m => format!("{} ({})", what, m) }
}
/// Windows' own parts are ready on this thread. They also stay loaded for as long as this program runs: when no thread uses them
/// any more, Windows takes them out of memory after half a minute, while the `windows` crate still keeps where text recognition
/// was, and the next picture ended the whole program (25 Dec 2026; the tests below)
fn com() {
    static STAY: std::sync::Once = std::sync::Once::new();
    unsafe {
        STAY.call_once(|| {
            let _ = CoIncrementMTAUsage();
        });
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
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

/// any picture Windows can open (its first one, for one that moves), upright, at most `max` points on its longer side; the
/// size it really has; and whether it was turned (a camera held on its side writes that beside the picture)
pub fn picture(p: &Path, max: u32) -> Result<(Pix, u32, u32, bool), String> {
    com();
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(say("Windows' picture reader did not start"))?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(say("Windows cannot open this picture"))?;
        let fr = d.GetFrame(0).map_err(say("Windows cannot open this picture"))?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).map_err(say("this picture has no size"))?;
        // how the camera was held
        let turn = fr.GetMetadataQueryReader().ok().and_then(|q| {
            let mut v = PROPVARIANT::default();
            q.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v).ok()?;
            u16::try_from(&v).ok()
        });
        let (sw, sh) = fit(w, h, max);
        let sc = f.CreateBitmapScaler().map_err(say("the picture could not be made smaller"))?;
        sc.Initialize(&fr, sw, sh, WICBitmapInterpolationModeFant).map_err(say("the picture could not be made smaller"))?;
        let cv = f.CreateFormatConverter().map_err(say("the picture could not be read"))?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(say("the picture could not be read"))?;
        let mut rgba = vec![0u8; sw as usize * sh as usize * 4];
        cv.CopyPixels(std::ptr::null(), sw * 4, &mut rgba).map_err(say("the picture could not be read"))?;
        let t = turn.unwrap_or(1);
        let pix = upright(Pix { w: sw, h: sh, rgba }, t);
        Ok(if (5..=8).contains(&t) { (pix, h, w, true) } else { (pix, w, h, t > 1) })
    }
}

/// how wide and high a picture is as one sees it. Only the head of the file is read
pub fn picture_size(p: &Path) -> Option<(u32, u32)> {
    com();
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = d.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).ok()?;
        let turn = fr.GetMetadataQueryReader().ok().and_then(|q| {
            let mut v = PROPVARIANT::default();
            q.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v).ok()?;
            u16::try_from(&v).ok()
        });
        (w > 0 && h > 0).then_some(if turn.is_some_and(|t| (5..=8).contains(&t)) { (h, w) } else { (w, h) })
    }
}

/// a picture with more points than this is not opened for a model: 60,000 x 60,000 would take minutes (the owner's own attachments
/// are not held to it)
pub const POINTS: u64 = 250_000_000;
/// a part of a picture, given by its left and top edge, its width and height, each from 0 to 1 of the picture as one sees it
pub type Area = [f64; 4];
pub const WHOLE: Area = [0.0, 0.0, 1.0, 1.0];
/// an open file as Windows' own readers want it. In the closed process that reads files (toolbox/apart.rs) nothing opens by its place
#[implement(IStream)]
struct Stream(std::sync::Mutex<Opened>);
/// the file this process was given to read; None: it opens files by their place, as every other process
fn given() -> Option<IStream> {
    opened::given().map(|f| Stream(std::sync::Mutex::new(f)).into())
}
impl Stream {
    fn file(&self) -> std::sync::MutexGuard<'_, Opened> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, to: *mut core::ffi::c_void, n: u32, got: *mut u32) -> HRESULT {
        if to.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        let mut f = self.file();
        // (Windows promises room for n bytes. They are written before anybody reads them)
        let b = unsafe { std::slice::from_raw_parts_mut(to as *mut u8, n as usize) };
        let mut k = 0;
        while k < b.len() {
            match f.read(&mut b[k..]) {
                Ok(0) => break,
                Ok(i) => k += i,
                Err(_) => return STG_E_READFAULT,
            }
        }
        if !got.is_null() {
            unsafe { *got = k as u32 };
        }
        if k < b.len() { S_FALSE } else { S_OK }
    }
    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}
impl IStream_Impl for Stream_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, to: *mut u64) -> windows::core::Result<()> {
        // (from the start it is a number without a sign)
        let at = self.file().seek(match from { STREAM_SEEK_SET => SeekFrom::Start(by as u64), STREAM_SEEK_CUR => SeekFrom::Current(by), _ => SeekFrom::End(by) });
        let at = at.map_err(|_| windows::core::Error::from(STG_E_INVALIDFUNCTION))?;
        if !to.is_null() {
            unsafe { *to = at };
        }
        Ok(())
    }
    fn Stat(&self, to: *mut STATSTG, _: &STATFLAG) -> windows::core::Result<()> {
        if to.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        unsafe { to.write(STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.file().len, ..Default::default() }) };
        Ok(())
    }
    fn Clone(&self) -> windows::core::Result<IStream> {
        Ok(Stream(std::sync::Mutex::new(self.file().clone())).into())
    }
    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> windows::core::Result<()> {
        Ok(())
    }
    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}
unsafe fn decoder(f: &IWICImagingFactory, p: &Path) -> windows::core::Result<IWICBitmapDecoder> {
    unsafe {
        match given() {
            Some(s) => f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand),
            None => f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand),
        }
    }
}
/// how many pictures there are in a file: the pages of a scan as TIFF, the steps of a moving GIF
pub fn how_many(p: &Path) -> usize {
    com();
    unsafe {
        let f: Result<IWICImagingFactory, _> = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER);
        f.and_then(|f| decoder(&f, p)).and_then(|d| d.GetFrameCount()).unwrap_or(1) as usize
    }
}
/// a part of a picture, its longer side `edge` points long (made larger too, up to eight times), and the size of the whole picture
pub fn part(p: &Path, area: Area, edge: u32) -> Result<(Pix, u32, u32), String> {
    com();
    let no = "Windows cannot open this picture";
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(say("Windows' picture reader did not start"))?;
        let d = decoder(&f, p).map_err(say(no))?;
        let fr = d.GetFrame(0).map_err(say(no))?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).map_err(say("this picture has no size"))?;
        if w == 0 || h == 0 {
            return Err("this picture has no size".into());
        }
        if w as u64 * h as u64 > POINTS {
            return Err(format!("it has {} x {} points, and a picture with more than {} million is not opened", w, h, POINTS / 1_000_000));
        }
        let turn = fr.GetMetadataQueryReader().ok().and_then(|q| {
            let mut v = PROPVARIANT::default();
            q.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v).ok()?;
            u16::try_from(&v).ok()
        }).filter(|t| (2..=8).contains(t)).unwrap_or(1);
        // the part as it lies in the file (the camera may have been held on its side)
        let [x, y, aw, ah] = area;
        let (x2, y2) = (x + aw, y + ah);
        let back = |x: f64, y: f64| match turn {
            2 => (1.0 - x, y),
            3 => (1.0 - x, 1.0 - y),
            4 => (x, 1.0 - y),
            5 => (y, x),
            6 => (y, 1.0 - x),
            7 => (1.0 - y, 1.0 - x),
            8 => (1.0 - y, x),
            _ => (x, y),
        };
        let (a, b) = (back(x, y), back(x2, y2));
        let span = |a: f64, b: f64, n: u32| -> (i32, i32) {
            let from = ((a.min(b).clamp(0.0, 1.0) * n as f64).round() as i32).min(n as i32 - 1);
            (from, ((a.max(b).clamp(0.0, 1.0) * n as f64).round() as i32 - from).max(1))
        };
        let ((l, cw), (t, ch)) = (span(a.0, b.0, w), span(a.1, b.1, h));
        let cut = f.CreateBitmapClipper().map_err(say(no))?;
        cut.Initialize(&fr, &WICRect { X: l, Y: t, Width: cw, Height: ch }).map_err(say(no))?;
        let long = cw.max(ch) as f64;
        let by = (edge as f64 / long).min(8.0);
        let (sw, sh) = (((cw as f64 * by).round() as u32).max(1), ((ch as f64 * by).round() as u32).max(1));
        let sc = f.CreateBitmapScaler().map_err(say(no))?;
        sc.Initialize(&cut, sw, sh, if by > 1.0 { WICBitmapInterpolationModeCubic } else { WICBitmapInterpolationModeFant }).map_err(say(no))?;
        let cv = f.CreateFormatConverter().map_err(say(no))?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(say(no))?;
        let mut rgba = vec![0u8; sw as usize * sh as usize * 4];
        cv.CopyPixels(std::ptr::null(), sw * 4, &mut rgba).map_err(say(no))?;
        let pix = upright(Pix { w: sw, h: sh, rgba }, turn);
        Ok(if turn >= 5 { (pix, h, w) } else { (pix, w, h) })
    }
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
    com();
    let no = "the picture could not be written";
    let mut bgr = Vec::with_capacity(p.w as usize * p.h as usize * 3);
    for c in p.rgba.chunks_exact(4) {
        let a = c[3] as u32;
        let m = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
        bgr.extend([m(c[2]), m(c[1]), m(c[0])]);
    }
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(say(no))?;
        let b = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat24bppBGR, p.w * 3, &bgr).map_err(say(no))?;
        let s = windows::Win32::UI::Shell::SHCreateMemStream(None).ok_or(no)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).map_err(say(no))?;
        e.Initialize(&s, WICBitmapEncoderNoCache).map_err(say(no))?;
        let (mut fr, mut opt) = (None, None);
        e.CreateNewFrame(&mut fr, &mut opt).map_err(say(no))?;
        let fr = fr.ok_or(no)?;
        fr.Initialize(opt.as_ref()).map_err(say(no))?;
        fr.SetSize(p.w, p.h).map_err(say(no))?;
        let mut g: GUID = GUID_WICPixelFormat24bppBGR;
        fr.SetPixelFormat(&mut g).map_err(say(no))?;
        fr.WriteSource(&b, std::ptr::null()).map_err(say(no))?;
        fr.Commit().map_err(say(no))?;
        e.Commit().map_err(say(no))?;
        let mut n = 0;
        s.Seek(0, windows::Win32::System::Com::STREAM_SEEK_END, Some(&mut n)).map_err(say(no))?;
        s.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None).map_err(say(no))?;
        let mut out = vec![0u8; n as usize];
        let mut got = 0u32;
        s.Read(out.as_mut_ptr().cast(), n as u32, Some(&mut got)).ok().map_err(say(no))?;
        out.truncate(got as usize);
        Ok(out)
    }
}

/// the words in a picture, line by line (Windows' own text recognition, in the languages of this Windows)
pub fn words(p: &Pix) -> Result<String, String> {
    Ok(in_rows(lines(p)?.into_iter().map(|l| Seen { at: l.iter().map(|w| w.at).reduce(over).unwrap_or_default(), text: l.into_iter().map(|w| w.text).collect::<Vec<_>>().join(" ") }).collect()))
}
/// the same for a window: words that stand close together are one piece ("New letter"), a menu's words are several
pub fn pieces(p: &Pix) -> Result<Vec<(String, [f32; 4])>, String> {
    let mut out: Vec<(String, [f32; 4])> = vec![];
    for l in lines(p)? {
        let mut last: Option<[f32; 4]> = None;
        for w in l {
            let near = last.is_some_and(|b| w.at[0] - b[2] < (b[3] - b[1]).max(w.at[3] - w.at[1]) * 0.7);
            last = Some(w.at);
            match out.last_mut().filter(|_| near) {
                Some(o) => {
                    o.0 += " ";
                    o.0 += &w.text;
                    o.1 = over(o.1, w.at);
                }
                None => out.push((w.text, w.at)),
            }
        }
    }
    out.retain(|o| o.0.chars().any(char::is_alphanumeric));
    Ok(out)
}
fn over(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}
/// every line, word by word
fn lines(p: &Pix) -> Result<Vec<Vec<Seen>>, String> {
    com();
    let no = "Windows could not look for text in the picture";
    let e = OcrEngine::TryCreateFromUserProfileLanguages().map_err(say("Windows has no text recognition for its language"))?;
    if p.w.max(p.h) > OcrEngine::MaxImageDimension().unwrap_or(2600) || p.w == 0 {
        return Err(no.into());
    }
    let d = DataWriter::new().map_err(say(no))?;
    d.WriteBytes(&p.rgba).map_err(say(no))?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&d.DetachBuffer().map_err(say(no))?, BitmapPixelFormat::Rgba8, p.w as i32, p.h as i32).map_err(say(no))?;
    let b = SoftwareBitmap::Convert(&b, BitmapPixelFormat::Bgra8).map_err(say(no))?;
    let r = e.RecognizeAsync(&b).and_then(|r| r.join()).map_err(say(no))?;
    let mut l = vec![];
    for line in r.Lines().map_err(say(no))? {
        l.push(line.Words().map_err(say(no))?.into_iter().filter_map(|w| {
            let r = w.BoundingRect().ok()?;
            Some(Seen { text: w.Text().ok()?.to_string(), at: [r.X, r.Y, r.X + r.Width, r.Y + r.Height] })
        }).collect::<Vec<_>>());
    }
    l.retain(|l| !l.is_empty());
    Ok(l)
}
/// a line as text recognition found it, and where: left, top, right, bottom
struct Seen {
    text: String,
    at: [f32; 4],
}
/// Windows gives a table column by column: first all months, then all numbers. Then which number belongs to which month is only to be
/// guessed, and with one empty cell it is guessed wrong. So what stands at the same height becomes one line, `January | 25578`, and a cell
/// with nothing in it stays empty. A text set in columns must stay as it is: there the pieces side by side are sentences, not cells
fn in_rows(l: Vec<Seen>) -> String {
    let mut order: Vec<usize> = (0..l.len()).collect();
    order.sort_by(|a, b| (l[*a].at[1] + l[*a].at[3]).total_cmp(&(l[*b].at[1] + l[*b].at[3])));
    let mut rows: Vec<Vec<usize>> = vec![];
    for i in order {
        let (a, mid) = (l[i].at, (l[i].at[1] + l[i].at[3]) / 2.0);
        // (beside every piece of the row, not over one: a line that hangs a little is no cell of the line above)
        match rows.last_mut().filter(|r| r.iter().all(|j| { let b = l[*j].at; b[1] < mid && mid < b[3] && a[1] < (b[1] + b[3]) / 2.0 && (a[0] >= b[2] || b[0] >= a[2]) })) {
            Some(r) => r.push(i),
            None => rows.push(vec![i]),
        }
    }
    let sentence = |i: &usize| l[*i].text.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 1).count() >= 4;
    let side: Vec<usize> = (0..rows.len()).filter(|r| rows[*r].len() > 1).collect();
    let prose = side.iter().filter(|r| rows[**r].iter().filter(|i| sentence(i)).count() > 1).count();
    if side.is_empty() || prose * 4 > side.len() {
        return l.into_iter().map(|s| s.text).collect::<Vec<_>>().join("\n");
    }
    // the columns: what lies over one another in the rows that have several pieces
    let mut cols: Vec<[f32; 2]> = side.iter().flat_map(|r| &rows[*r]).map(|i| [l[*i].at[0], l[*i].at[2]]).collect();
    cols.sort_by(|a, b| a[0].total_cmp(&b[0]));
    cols.dedup_by(|b, a| b[0] < a[1] && { a[1] = a[1].max(b[1]); true });
    let (first, last) = (side[0], side[side.len() - 1]);
    let mut out = vec![];
    for (n, r) in rows.iter_mut().enumerate() {
        r.sort_by(|a, b| l[*a].at[0].total_cmp(&l[*b].at[0]));
        let col = |i: &usize| { let a = l[*i].at; let mut c = (0..cols.len()).filter(|c| a[0] < cols[*c][1] && cols[*c][0] < a[2]); c.next().filter(|_| c.next().is_none()) };
        let at: Vec<Option<usize>> = r.iter().map(col).collect();
        let fits = at.iter().all(|c| c.is_some()) && at.windows(2).all(|w| w[0] < w[1]);
        if (first..=last).contains(&n) && fits {
            let cells: Vec<&str> = (0..cols.len()).map(|c| at.iter().position(|a| *a == Some(c)).map_or("", |k| l[r[k]].text.trim())).collect();
            out.push(cells.join(" | ").trim_end().to_string());
        } else {
            out.push(r.iter().map(|i| l[*i].text.trim()).collect::<Vec<_>>().join(" | "));
        }
    }
    out.join("\n")
}

/// wait for something Windows does on its own threads, at most until `end`; then it is called off
fn wait_for(end: std::time::Instant, status: impl Fn() -> windows::core::Result<i32>, cancel: impl Fn()) -> Result<(), String> {
    loop {
        // (0: at work, 1: done, 2: called off, 3: failed: what it gives says why)
        match status().map_err(say("Windows broke off"))? {
            0 if std::time::Instant::now() > end => {
                cancel();
                return Err("it took too long".into());
            }
            0 => std::thread::sleep(std::time::Duration::from_millis(3)),
            _ => return Ok(()),
        }
    }
}
/// a PDF whose pages can be drawn (Windows' own reader)
pub struct Pdf(windows::Data::Pdf::PdfDocument);
impl Pdf {
    pub fn open(p: &Path, secs: u64) -> Result<Pdf, String> {
        com();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        let no = "Windows cannot open this PDF";
        // (as a plain file: Windows' own way to a file asks for more rights than reading one takes)
        let f: windows::core::Result<windows::Storage::Streams::IRandomAccessStream> = unsafe {
            match given() {
                Some(s) => CreateRandomAccessStreamOverStream(&s, BSOS_DEFAULT),
                None => CreateRandomAccessStreamOnFile(&HSTRING::from(p.as_os_str()), windows::Storage::FileAccessMode::Read.0 as u32),
            }
        };
        let f = f.map_err(say(no))?;
        let d = windows::Data::Pdf::PdfDocument::LoadFromStreamAsync(&f).map_err(say(no))?;
        wait_for(end, || Ok(d.Status()?.0), || drop(d.Cancel()))?;
        Ok(Pdf(d.GetResults().map_err(say(no))?))
    }
    pub fn pages(&self) -> usize {
        self.0.PageCount().unwrap_or(0) as usize
    }
    /// a part of page `n` (the first is 0), its longer side `edge` points long, and the size of the page in points of 1/72 inch
    pub fn draw(&self, n: usize, area: Area, edge: u32, secs: u64) -> Result<(Pix, f64, f64), String> {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        let no = "Windows cannot draw this page";
        let pg = self.0.GetPage(n as u32).map_err(say(no))?;
        let size = pg.Size().map_err(say(no))?;
        let (pw, ph) = (size.Width as f64, size.Height as f64);
        let (w, h) = (pw * area[2], ph * area[3]);
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
            return Err("this page has no size".into());
        }
        let by = edge as f64 / w.max(h);
        let o = windows::Data::Pdf::PdfPageRenderOptions::new().map_err(say(no))?;
        o.SetSourceRect(windows::Foundation::Rect { X: (pw * area[0]) as f32, Y: (ph * area[1]) as f32, Width: w as f32, Height: h as f32 }).map_err(say(no))?;
        o.SetDestinationWidth(((w * by).round() as u32).clamp(1, edge)).map_err(say(no))?;
        o.SetDestinationHeight(((h * by).round() as u32).clamp(1, edge)).map_err(say(no))?;
        let to = windows::Storage::Streams::InMemoryRandomAccessStream::new().map_err(say(no))?;
        let r = pg.RenderWithOptionsToStreamAsync(&to, &o).map_err(say(no))?;
        wait_for(end, || Ok(r.Status()?.0), || drop(r.Cancel()))?;
        r.GetResults().map_err(say(no))?;
        let end = end.max(std::time::Instant::now() + std::time::Duration::from_secs(5));
        use windows::Graphics::Imaging as im;
        let d = im::BitmapDecoder::CreateAsync(&to).map_err(say(no))?;
        wait_for(end, || Ok(d.Status()?.0), || drop(d.Cancel()))?;
        let d = d.GetResults().map_err(say(no))?;
        let (w, h) = (d.PixelWidth().map_err(say(no))?, d.PixelHeight().map_err(say(no))?);
        let g = d.GetPixelDataTransformedAsync(BitmapPixelFormat::Rgba8, im::BitmapAlphaMode::Straight, &im::BitmapTransform::new().map_err(say(no))?, im::ExifOrientationMode::IgnoreExifOrientation, im::ColorManagementMode::DoNotColorManage).map_err(say(no))?;
        wait_for(end, || Ok(g.Status()?.0), || drop(g.Cancel()))?;
        let rgba = g.GetResults().and_then(|g| g.DetachPixelData()).map_err(say(no))?.to_vec();
        if rgba.len() != w as usize * h as usize * 4 {
            return Err(no.into());
        }
        Ok((Pix { w, h, rgba }, pw * 0.75, ph * 0.75))
    }
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

fn reader(p: &Path) -> Result<IMFSourceReader, String> {
    com();
    let no = "Windows cannot open this file";
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(say("Windows' media reader did not start"))?;
        let mut a = None;
        MFCreateAttributes(&mut a, 1).map_err(say(no))?;
        let a = a.ok_or(no)?;
        a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(say(no))?;
        let Some(s) = given() else { return MFCreateSourceReaderFromURL(&HSTRING::from(p.as_os_str()), &a).map_err(say(no)) };
        let s = MFCreateMFByteStreamOnStream(&s).map_err(say(no))?;
        // (some kinds are known by the end of the name only)
        let _ = s.cast::<IMFAttributes>().and_then(|a| a.SetString(&MF_BYTESTREAM_ORIGIN_NAME, &HSTRING::from(p.as_os_str())));
        MFCreateSourceReaderFromByteStream(&s, &a).map_err(say(no))
    }
}
fn length(r: &IMFSourceReader) -> f64 {
    unsafe { r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as f64 / 1e7 }
}
fn want(r: &IMFSourceReader, stream: u32, major: GUID, sub: GUID) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &major)?;
        t.SetGUID(&MF_MT_SUBTYPE, &sub)?;
        r.SetCurrentMediaType(stream, None, &t)?;
        r.GetCurrentMediaType(stream)
    }
}
/// the next piece of a stream: when it plays (seconds) and its bytes; None at the end
fn next(r: &IMFSourceReader, stream: u32) -> Result<Option<(f64, Vec<u8>)>, String> {
    let no = "the file broke off";
    unsafe {
        loop {
            let (mut fl, mut at, mut s) = (0u32, 0i64, None);
            r.ReadSample(stream, 0, None, Some(&mut fl), Some(&mut at), Some(&mut s)).map_err(say(no))?;
            if let Some(s) = s {
                let b = s.ConvertToContiguousBuffer().map_err(say(no))?;
                let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
                b.Lock(&mut p, None, Some(&mut n)).map_err(say(no))?;
                let v = std::slice::from_raw_parts(p, n as usize).to_vec();
                let _ = b.Unlock();
                return Ok(Some((at as f64 / 1e7, v)));
            }
            if fl & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }
}

/// `n` pictures from a video, evenly spread, each with its time in seconds, and how long the video is
pub fn stills(p: &Path, n: usize, max: u32) -> Result<(Vec<(f64, Pix)>, f64), String> {
    frames(p, max, &|secs| (0..n.max(1)).map(|i| secs * (i as f64 + 0.5) / n.max(1) as f64).collect())
}
/// the picture at one moment (its own time beside it) and the length of the video
pub fn moment(p: &Path, at: f64, max: u32) -> Result<(f64, Pix, f64), String> {
    let (mut l, secs) = frames(p, max, &|_| vec![at])?;
    let (t, pix) = l.remove(0);
    Ok((t, pix, secs))
}
fn frames(p: &Path, max: u32, times: &dyn Fn(f64) -> Vec<f64>) -> Result<(Vec<(f64, Pix)>, f64), String> {
    let r = reader(p)?;
    let secs = length(&r);
    let no = "Windows cannot show this video";
    unsafe {
        let _ = r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        r.SetStreamSelection(VIDEO, true).map_err(|_| "there is no picture in this file".to_string())?;
    }
    let mut out: Vec<(f64, Pix)> = vec![];
    for (i, to) in times(secs).into_iter().enumerate() {
        // (the size can change on the way: asked for again after each jump)
        let t = want(&r, VIDEO, MFMediaType_Video, MFVideoFormat_RGB32).map_err(say(no))?;
        let (size, stride) = unsafe { (t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(say(no))?, t.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|s| s as i32)) };
        let (w, h) = ((size >> 32) as u32, size as u32);
        if i > 0 || to > 5.0 {
            let v = PROPVARIANT::from((to * 1e7) as i64);
            // (the first one is reached without a jump too, in a file that knows none)
            if unsafe { r.SetCurrentPosition(&GUID::zeroed(), &v) }.is_err() && i > 0 {
                break;
            }
        }
        // a jump lands on the picture before: go on to the one that was asked for
        let mut last = None;
        while let Some((at, b)) = next(&r, VIDEO)? {
            let there = at + 0.05 >= to;
            last = Some((at, b));
            if there {
                break;
            }
        }
        let Some((at, b)) = last else { break };
        if out.last().is_some_and(|l| (l.0 - at).abs() < 0.02) {
            continue;
        }
        let row = stride.map(|s| s.unsigned_abs() as usize).unwrap_or(w as usize * 4);
        if w == 0 || h == 0 || b.len() < row * h as usize {
            return Err(no.into());
        }
        let (nw, nh) = fit(w, h, max);
        let mut rgba = Vec::with_capacity(nw as usize * nh as usize * 4);
        for y in 0..nh as usize {
            let mut sy = y * h as usize / nh as usize;
            if stride.is_some_and(|s| s < 0) {
                sy = h as usize - 1 - sy;
            }
            for x in 0..nw as usize {
                // the mean of the points that fall together
                let (x0, x1) = (x * w as usize / nw as usize, ((x + 1) * w as usize / nw as usize).max(x * w as usize / nw as usize + 1));
                let mut c = [0u32; 3];
                for sx in x0..x1 {
                    let q = sy * row + sx * 4;
                    c = [c[0] + b[q + 2] as u32, c[1] + b[q + 1] as u32, c[2] + b[q] as u32];
                }
                let k = (x1 - x0) as u32;
                rgba.extend([(c[0] / k) as u8, (c[1] / k) as u8, (c[2] / k) as u8, 255]);
            }
        }
        out.push((at, Pix { w: nw, h: nh, rgba }));
    }
    if out.is_empty() { Err(no.into()) } else { Ok((out, secs)) }
}

/// how the sound in a file is kept
#[derive(Clone, Debug, Default)]
pub struct SoundKind {
    pub ch: usize,
    pub sr: u32,
    /// how it is packed ("MP3"); empty when Windows has no short name for it
    pub packed: &'static str,
    pub secs: f64,
}
/// a reader that gives the sound as numbers; None when the file has no sound
fn hearing(p: &Path) -> Result<Option<(IMFSourceReader, SoundKind)>, String> {
    let r = reader(p)?;
    let packed = unsafe {
        let _ = r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        if r.SetStreamSelection(AUDIO, true).is_err() {
            return Ok(None);
        }
        let sub = r.GetNativeMediaType(AUDIO, 0).and_then(|t| t.GetGUID(&MF_MT_SUBTYPE)).unwrap_or_default();
        let known = [(MFAudioFormat_PCM, "PCM"), (MFAudioFormat_Float, "PCM"), (MFAudioFormat_MP3, "MP3"), (MFAudioFormat_AAC, "AAC"), (MFAudioFormat_FLAC, "FLAC"), (MFAudioFormat_ALAC, "ALAC"), (MFAudioFormat_Opus, "Opus"), (MFAudioFormat_WMAudioV8, "WMA"), (MFAudioFormat_WMAudioV9, "WMA")];
        known.iter().find(|k| k.0 == sub).map(|k| k.1).unwrap_or("")
    };
    let t = want(&r, AUDIO, MFMediaType_Audio, MFAudioFormat_Float).map_err(say("Windows cannot play this sound"))?;
    let (ch, sr) = unsafe { (t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(1).max(1) as usize, t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48000).max(1)) };
    let secs = length(&r);
    Ok(Some((r, SoundKind { ch, sr, packed, secs })))
}
pub fn sound_kind(p: &Path) -> Result<Option<SoundKind>, String> {
    Ok(hearing(p)?.map(|h| h.1))
}
/// the sound of a file piece by piece, from `from` seconds on, so that a long one never lies in memory: `each` gets the samples
/// with all channels of a moment side by side, until it says stop (false)
pub fn sound_in(p: &Path, from: f64, each: &mut dyn FnMut(&[f32]) -> bool) -> Result<Option<SoundKind>, String> {
    let Some((mut r, k)) = hearing(p)? else { return Ok(None) };
    if from > 0.0 && let Err(e) = unsafe { r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((from * 1e7) as i64)) } {
        if from < k.secs {
            return Err(say("Windows cannot jump to that place in the file")(e));
        }
        // (behind the end that the file names, and that may be wrong: from the beginning on to that place)
        let Some((again, _)) = hearing(p)? else { return Ok(None) };
        r = again;
    }
    // (a jump lands a little before: up to the place that was asked for, samples are left out)
    let mut skip: Option<usize> = None;
    let mut x: Vec<f32> = vec![];
    while let Some((at, b)) = next(&r, AUDIO)? {
        x.clear();
        x.extend(b.chunks_exact(4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]])));
        let left = skip.get_or_insert_with(|| ((from - at).max(0.0) * k.sr as f64).round() as usize * k.ch);
        let n = (*left).min(x.len());
        *left -= n;
        if n < x.len() && !each(&x[n..]) {
            break;
        }
    }
    Ok(Some(k))
}
/// the sound of a file as one channel, and its rate; None when it has none
pub fn sound(p: &Path) -> Result<Option<(Vec<f32>, u32)>, String> {
    let (mut out, mut ch) = (vec![], 0);
    let k = sound_kind(p)?;
    if let Some(k) = &k {
        ch = k.ch;
    }
    Ok(sound_in(p, 0.0, &mut |x| {
        out.extend(x.chunks_exact(ch.max(1)).map(|f| f.iter().sum::<f32>() / f.len() as f32));
        true
    })?.map(|k| (out, k.sr)))
}

/// is there a window to pick files in? (Windows always has one)
pub fn can_pick() -> Result<(), String> {
    Ok(())
}
/// Windows' own "Open" window, over the window `owner`: the files that were picked, none when it was closed
pub fn pick(owner: isize) -> Vec<std::path::PathBuf> {
    open_files(owner, "Attach files", How::Many)
}
/// the same for one file; `title` says which
pub fn pick_one(owner: isize, title: &'static str) -> Option<std::path::PathBuf> {
    open_files(owner, title, How::One).pop()
}
/// the same for a folder; it opens at `from`, or at the nearest folder above it that is there
pub fn pick_folder(owner: isize, title: &'static str, from: &Path) -> Option<std::path::PathBuf> {
    let at = from.ancestors().find(|p| p.is_absolute() && p.is_dir()).map(Path::to_path_buf);
    open_files(owner, title, How::Folder(at)).pop()
}
enum How {
    One,
    Many,
    Folder(Option<std::path::PathBuf>),
}
fn open_files(owner: isize, title: &'static str, what: How) -> Vec<std::path::PathBuf> {
    // (this window needs a thread of its own kind)
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> windows::core::Result<Vec<std::path::PathBuf>> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let how = d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST;
            d.SetOptions(match what {
                How::One => how,
                How::Many => how | FOS_ALLOWMULTISELECT,
                How::Folder(_) => how | FOS_PICKFOLDERS,
            })?;
            if let How::Folder(Some(at)) = &what {
                // (where it opens is a help only: without it the window opens where Windows thinks best)
                if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(at.as_os_str()), None) {
                    let _ = d.SetFolder(&i);
                }
            }
            d.SetTitle(&HSTRING::from(title))?;
            d.Show(if owner == 0 { None } else { Some(HWND(owner as *mut _)) })?;
            let l = d.GetResults()?;
            let mut out = vec![];
            for i in 0..l.GetCount()? {
                let n = l.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                out.push(std::path::PathBuf::from(n.to_string().unwrap_or_default()));
                CoTaskMemFree(Some(n.0 as *const _));
            }
            Ok(out)
        };
        run().unwrap_or_default()
    })
    .join()
    .unwrap_or_default()
}

/// files that were copied in Explorer, from the clipboard
pub fn copied_files() -> Vec<std::path::PathBuf> {
    arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).unwrap_or_default()
}

/// a short video with a sound, for the self-test: `n` seconds, each a plain colour of its own
pub fn test_video(to: &Path, n: u32, tone: &[f32], sr: u32) -> Result<(), String> {
    com();
    let no = "the test video could not be written";
    let (wd, ht, fps) = (320u32, 240u32, 10u32);
    let run = || -> windows::core::Result<()> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let w = MFCreateSinkWriterFromURL(&HSTRING::from(to.as_os_str()), None, None)?;
            let ty = |sub: &GUID, rate: Option<u32>| -> windows::core::Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                if let Some(r) = rate {
                    t.SetUINT32(&MF_MT_AVG_BITRATE, r)?;
                }
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, (wd as u64) << 32 | ht as u64)?;
                t.SetUINT64(&MF_MT_FRAME_RATE, (fps as u64) << 32 | 1)?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
                Ok(t)
            };
            let v = w.AddStream(&ty(&MFVideoFormat_H264, Some(800_000))?)?;
            w.SetInputMediaType(v, &ty(&MFVideoFormat_RGB32, None)?, None)?;
            let au = |sub: &GUID| -> windows::core::Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sr)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
                Ok(t)
            };
            let a = au(&MFAudioFormat_AAC)?;
            a.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16000)?;
            let a = w.AddStream(&a)?;
            let pcm = au(&MFAudioFormat_PCM)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, sr * 2)?;
            w.SetInputMediaType(a, &pcm, None)?;
            w.BeginWriting()?;
            let put = |st: u32, b: &[u8], at: i64, long: i64| -> windows::core::Result<()> {
                let m = MFCreateMemoryBuffer(b.len() as u32)?;
                let mut p = std::ptr::null_mut();
                m.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                m.Unlock()?;
                m.SetCurrentLength(b.len() as u32)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&m)?;
                s.SetSampleTime(at)?;
                s.SetSampleDuration(long)?;
                w.WriteSample(st, &s)
            };
            const COLOURS: [[u8; 4]; 4] = [[0, 0, 220, 0], [0, 200, 0, 0], [220, 0, 0, 0], [220, 220, 220, 0]]; // red, green, blue, white (blue first)
            for i in 0..n * fps {
                let f = COLOURS[(i / fps) as usize % 4].repeat((wd * ht) as usize);
                put(v, &f, i as i64 * 10_000_000 / fps as i64, 10_000_000 / fps as i64)?;
                let (x, y) = ((i * sr / fps) as usize, ((i + 1) * sr / fps) as usize);
                let s: Vec<u8> = (x..y).flat_map(|k| ((tone.get(k).copied().unwrap_or(0.0).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
                put(a, &s, i as i64 * 10_000_000 / fps as i64, 10_000_000 / fps as i64)?;
            }
            w.Finalize()
        }
    };
    run().map_err(say(no))
}

/// is it a file Windows' media reader opens at all (what a name says is not enough: .ts is also TypeScript)
pub fn plays(p: &Path) -> Option<(bool, bool, f64)> {
    let r = reader(p).ok()?;
    let has = |s: u32| unsafe { r.GetNativeMediaType(s, 0).is_ok() };
    let (v, a) = (has(VIDEO), has(AUDIO));
    let l = length(&r);
    let _ = r.cast::<windows::core::IUnknown>();
    (v || a).then_some((v, a, l))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// what `com` made ready stays ready when the thread that asked for it is gone (a thread that never asked finds it)
    #[test]
    fn windows_parts_stay_loaded() {
        use windows::Win32::System::Com::{APTTYPE, APTTYPEQUALIFIER, APTTYPE_MTA, CoGetApartmentType};
        std::thread::spawn(com).join().unwrap();
        let found = std::thread::spawn(|| {
            let (mut kind, mut how) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
            unsafe { CoGetApartmentType(&mut kind, &mut how) }.map(|_| kind == APTTYPE_MTA)
        });
        assert_eq!(found.join().unwrap().ok(), Some(true));
    }
    /// what stands at the same height is one line, but only in a table
    #[test]
    fn a_table_is_read_by_its_rows() {
        let of = |l: &[(&str, f32, f32, f32)]| in_rows(l.iter().map(|(t, x, y, w)| Seen { text: t.to_string(), at: [*x, *y, x + w, y + 20.0] }).collect());
        // (as Windows gives it: column by column, the numbers a point or two lower; no reading in March)
        let l = [("Meter readings 2023", 100.0, 10.0, 300.0), ("January", 100.0, 60.0, 80.0), ("February", 100.0, 100.0, 90.0), ("March", 100.0, 140.0, 60.0), ("April", 100.0, 180.0, 50.0),
            ("25578", 500.0, 62.0, 60.0), ("25785", 500.0, 101.0, 60.0), ("27517", 500.0, 181.0, 60.0), ("Read by the owner", 100.0, 240.0, 200.0)];
        assert_eq!(of(&l), "Meter readings 2023\nJanuary | 25578\nFebruary | 25785\nMarch |\nApril | 27517\nRead by the owner");
        // an empty cell in the middle keeps its place
        let l = [("Item", 100.0, 10.0, 50.0), ("Lathe", 100.0, 50.0, 60.0), ("Saw", 100.0, 90.0, 40.0), ("Pieces", 300.0, 10.0, 60.0), ("2", 300.0, 50.0, 10.0), ("Price", 500.0, 10.0, 50.0), ("1,250", 500.0, 50.0, 50.0), ("90", 500.0, 90.0, 20.0)];
        assert_eq!(of(&l), "Item | Pieces | Price\nLathe | 2 | 1,250\nSaw |  | 90");
        // one long cell beside a number is a table too
        let l = [("Repair of the old lathe in hall three", 100.0, 10.0, 350.0), ("New belt", 100.0, 50.0, 80.0), ("400", 500.0, 11.0, 30.0), ("35", 500.0, 51.0, 20.0)];
        assert_eq!(of(&l), "Repair of the old lathe in hall three | 400\nNew belt | 35");
        // a text in two columns is read down the first, then down the second, also where its last line is short
        let l = [("The mill was built by the river", 100.0, 10.0, 300.0), ("and ran for more than ninety", 100.0, 40.0, 300.0), ("years.", 100.0, 70.0, 60.0),
            ("In the winter of that year the", 500.0, 11.0, 300.0), ("water froze and nobody could", 500.0, 41.0, 300.0), ("grind any corn until the spring", 500.0, 71.0, 300.0)];
        assert_eq!(of(&l), l.map(|x| x.0).join("\n"));
        // plain lines stay as they came
        assert_eq!(of(&[("One", 100.0, 10.0, 50.0), ("Two", 100.0, 28.0, 50.0)]), "One\nTwo");
        assert_eq!(of(&[]), "");
    }
    /// two pictures with a pause between them, each on a thread of its own, as attached files are read. (Windows lets go of what a
    /// program no longer uses after half a minute: see `com`; without its first lines this ends in a crash.) QD_PAUSE: how many seconds
    #[test]
    #[ignore = "a minute long"]
    fn a_picture_after_a_pause() {
        let secs: u64 = std::env::var("QD_PAUSE").ok().and_then(|n| n.parse().ok()).unwrap_or(50);
        let once = || std::thread::spawn(|| words(&Pix { w: 640, h: 200, rgba: vec![255; 640 * 200 * 4] })).join().unwrap();
        eprintln!("first: {:?}", once());
        std::thread::sleep(std::time::Duration::from_secs(secs));
        eprintln!("after {} s: {:?}", secs, once());
    }
}
