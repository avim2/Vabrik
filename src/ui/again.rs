// The window is drawn by the graphics card, and that can fail at any time: a program that fills the whole card (an upscaler, a
// game, a model) or a driver that starts again takes the memory away from the window too, and the drawing library ends the
// program then. Here only the window ends. What works behind it (chats, their commands, model servers, phones) goes on, and
// the window is opened again where it was: at once, then after a pause, and from the third time on drawn without the big card.
use super::{App, uitest::UiTest};
use eframe::egui;
use eframe::egui_wgpu::{WgpuSetup, wgpu};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// the last failure came from drawing (set by the panic hook, store.rs)
pub static DRAWING: AtomicBool = AtomicBool::new(false);
/// is this place in the source (`file` of a panic) part of what draws?
pub fn draws(file: &str) -> bool {
    let f = file.replace('\\', "/");
    ["/egui-wgpu-", "/wgpu-", "/wgpu/"].iter().any(|p| f.contains(p))
}

/// what the next window takes over from the one that failed
#[derive(Default)]
pub struct Keep {
    pub cur: Option<String>,
    /// what was written and not sent, in each place
    pub drafts: std::collections::HashMap<String, super::draftui::Draft>,
    /// where it stood, and whether it filled the screen
    pub place: Option<(egui::Rect, bool)>,
    pub test: Option<UiTest>,
}
static KEEP: Mutex<Option<Keep>> = Mutex::new(None);
pub fn kept() -> Option<Keep> {
    KEEP.lock().unwrap_or_else(|e| e.into_inner()).take()
}

impl Drop for App {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let k = Keep { drafts: self.drafts_all(), cur: self.cur.take(), place: self.place, test: self.ut.take() };
            *KEEP.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
        } else if self.shot.is_none() {
            self.drafts_save();
        }
    }
}

/// how often the window failed lately
#[derive(Default)]
pub struct Tries {
    n: usize,
    last: Option<Instant>,
}
impl Tries {
    /// it failed once more: how long to wait before the next one opens; None: it is no use
    pub fn next(&mut self, now: Instant) -> Option<Duration> {
        if self.last.is_some_and(|t| now.duration_since(t) > Duration::from_secs(600)) {
            self.n = 0;
        }
        self.last = Some(now);
        self.n += 1;
        [200u64, 1500, 3000, 5000, 10_000, 20_000].get(self.n - 1).map(|ms| Duration::from_millis(*ms))
    }
    /// the big card failed twice: another one draws, or the processor
    pub fn without_card(&self) -> bool {
        self.n >= 2
    }
    pub fn again(&self) -> bool {
        self.n > 0
    }
}

/// how the window is drawn: through DirectX 12, with memory asked for in small blocks, as it is needed. Left to itself the drawing library
/// opens every way there is and takes Vulkan, where 15 MB stayed taken for each new size of the window until the card was full (measured on 27 Dec
/// 2026: 120 sizes, 200 MB before and 2,146 after; through DirectX 63 and 64)
pub fn lean(o: &mut eframe::NativeOptions) {
    if let WgpuSetup::CreateNew(c) = &mut o.wgpu_options.wgpu_setup {
        if cfg!(windows) && std::env::var_os("WGPU_BACKEND").is_none() {
            c.instance_descriptor.backends = wgpu::Backends::DX12;
        }
        let ask = c.device_descriptor.clone();
        c.device_descriptor = std::sync::Arc::new(move |a| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..ask(a) });
    }
}

/// in the order in which they are asked when the big card is full
fn rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::IntegratedGpu => 0,
        wgpu::DeviceType::Cpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::DiscreteGpu => 4,
    }
}
pub fn other_card(o: &mut eframe::NativeOptions) {
    if let WgpuSetup::CreateNew(c) = &mut o.wgpu_options.wgpu_setup {
        c.native_adapter_selector = Some(std::sync::Arc::new(|l, surface| {
            let mut l: Vec<&wgpu::Adapter> = l.iter().filter(|a| surface.is_none_or(|s| a.is_surface_supported(s))).collect();
            l.sort_by_key(|a| rank(a.get_info().device_type));
            l.first().map(|a| (*a).clone()).ok_or_else(|| "nothing here can draw the window".to_string())
        }));
    }
}

/// run it, and if it ends in a failure of the drawing, say so instead of ending the program. Any other failure goes on as it was
pub fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    DRAWING.store(false, Ordering::SeqCst);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) if DRAWING.load(Ordering::SeqCst) => None,
        Err(p) => std::panic::resume_unwind(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_drawing_is_caught() {
        let r = r"D:\Vabrik\runtime\rust\cargo\registry\src\index.crates.io-1949cf8c6b5b557f\";
        assert!(draws(&format!(r"{}egui-wgpu-0.38.1\src\renderer.rs", r)) && draws(&format!("{}wgpu-28.0.0/src/backend/wgpu_core.rs", r.replace('\\', "/"))));
        assert!(!draws(r"src\ui\mod.rs") && !draws(&format!(r"{}egui-0.38.1\src\context.rs", r)));
        assert_eq!(guard(|| 5), Some(5));
        let r = std::panic::catch_unwind(|| guard(|| if true { panic!("not the drawing") }));
        assert!(r.is_err());
    }
    #[test]
    fn it_tries_again_and_then_without_the_card() {
        let (mut t, t0) = (Tries::default(), Instant::now());
        assert!(!t.again());
        assert_eq!(t.next(t0), Some(Duration::from_millis(200)));
        assert!(t.again() && !t.without_card());
        assert!(t.next(t0 + Duration::from_secs(5)).is_some() && t.without_card());
        // it held for a while: the next failure is a first one
        assert_eq!(t.next(t0 + Duration::from_secs(900)), Some(Duration::from_millis(200)));
        assert!(!t.without_card());
        for _ in 0..5 {
            assert!(t.next(t0 + Duration::from_secs(901)).is_some());
        }
        assert_eq!(t.next(t0 + Duration::from_secs(902)), None);
        assert!(rank(wgpu::DeviceType::IntegratedGpu) < rank(wgpu::DeviceType::Cpu) && rank(wgpu::DeviceType::Cpu) < rank(wgpu::DeviceType::DiscreteGpu));
    }
}
