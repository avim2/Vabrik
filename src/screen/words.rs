// Programs that draw their buttons themselves and give Windows no names for them: the words are read off the window's own picture, with the
// text recognition that Windows has. The picture is of that one window alone, whatever lies over it; it stays in memory and goes nowhere.
use super::see::Look;
use crate::media::Pix;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

/// a word or two that stand together, and where on the screen
#[derive(Clone, Debug)]
pub struct Spot {
    pub text: String,
    pub rect: RECT,
}
/// a window as a picture, its place, and how many points of the screen one point of the picture is
fn picture(hwnd: isize) -> Result<(Pix, RECT, f32), String> {
    unsafe {
        let h = HWND(hwnd as *mut _);
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).map_err(|_| "The window is gone.")?;
        // (an old program that Windows enlarges draws itself in its own, smaller size)
        let (own, all) = (GetDpiForWindow(h).max(1), GetDpiForSystem().max(1));
        let f = if own < all { all as f32 / own as f32 } else { 1.0 };
        let (w, t) = ((((r.right - r.left) as f32) / f) as i32, (((r.bottom - r.top) as f32) / f) as i32);
        if w < 8 || t < 8 || w > 8000 || t > 8000 {
            return Err("The window has no picture.".into());
        }
        let dc = CreateCompatibleDC(None);
        let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -t, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let Ok(b) = CreateDIBSection(Some(dc), &i, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return Err("The window has no picture.".into());
        };
        let was = SelectObject(dc, b.into());
        let n = (w * t * 4) as usize;
        let mut rgba = vec![];
        // (2: also what the graphics card draws; some windows give a picture only the old way)
        for how in [2, 0] {
            std::ptr::write_bytes(bits as *mut u8, 0, n);
            let _ = PrintWindow(h, dc, PRINT_WINDOW_FLAGS(how));
            let _ = GdiFlush();
            rgba = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
            if rgba.chunks_exact(4).any(|p| p[..3] != rgba[..3]) {
                break;
            }
        }
        SelectObject(dc, was);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok((Pix { w: w as u32, h: t as u32, rgba }, r, f))
    }
}
/// twice as large: the small letters of a window are read better then
fn larger(p: &Pix) -> Pix {
    let (w, h) = (p.w as usize, p.h as usize);
    let mut out = vec![0u8; w * h * 16];
    let at = |x: usize, y: usize, c: usize| p.rgba[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c] as u32;
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            let (a, b, fx, fy) = (x / 2, y / 2, (x % 2) as u32, (y % 2) as u32);
            for c in 0..4 {
                let v = at(a, b, c) * (2 - fx) * (2 - fy) + at(a + 1, b, c) * fx * (2 - fy) + at(a, b + 1, c) * (2 - fx) * fy + at(a + 1, b + 1, c) * fx * fy;
                out[(y * w * 2 + x) * 4 + c] = (v / 4) as u8;
            }
        }
    }
    Pix { w: p.w * 2, h: p.h * 2, rgba: out }
}
/// what stands in a window as a picture only. Boxes for passwords are painted over before anything is read
pub fn read(hwnd: isize, known: &Look) -> Result<Vec<Spot>, String> {
    let (mut p, r, f) = picture(hwnd)?;
    let to = |v: i32, o: i32| ((v - o) as f32 / f).max(0.0) as usize;
    for t in known.things.iter().filter(|t| t.password) {
        for y in to(t.rect.top, r.top)..to(t.rect.bottom, r.top).min(p.h as usize) {
            let (a, b) = (to(t.rect.left, r.left).min(p.w as usize), to(t.rect.right, r.left).min(p.w as usize));
            if a < b {
                p.rgba[(y * p.w as usize + a) * 4..(y * p.w as usize + b) * 4].fill(0);
            }
        }
    }
    let twice = p.w.max(p.h) <= 2600;
    let p = if twice { larger(&p) } else { p };
    let g = if twice { f / 2.0 } else { f };
    // (text recognition waits for Windows: on a thread of its own)
    let l = std::thread::spawn(move || crate::media::pieces(&p)).join().map_err(|_| "The words could not be read.")??;
    let out = l.into_iter().map(|(text, a)| Spot { text, rect: RECT { left: r.left + (a[0] * g) as i32, top: r.top + (a[1] * g) as i32, right: r.left + (a[2] * g) as i32, bottom: r.top + (a[3] * g) as i32 } });
    // what has a name already is not told twice
    let whole = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
    Ok(out.filter(|s| {
        let (x, y) = ((s.rect.left + s.rect.right) / 2, (s.rect.top + s.rect.bottom) / 2);
        !known.things.iter().any(|t| {
            let q = t.rect;
            let inside = q.left <= x && x <= q.right && q.top <= y && y <= q.bottom;
            inside && (t.name.to_lowercase().contains(&s.text.to_lowercase()) || t.n > 0 && !(t.name.is_empty() && t.value.is_empty()) && ((q.right - q.left) as i64 * (q.bottom - q.top) as i64) * 6 < whole)
        }) && y > r.top
    }).take(120).collect())
}
/// a letter that was read wrongly must not hide what a button does: "5end", "De1ete"
pub fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { '0' => 'o', '1' | '|' | '!' => 'l', '5' | '$' => 's', '3' => 'e', '8' => 'b', c => c }).collect()
}
