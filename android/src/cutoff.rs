// Cuts a whole process off from the internet, for good: before a page that a model made is shown, the process it is shown in does
// this to itself (viewer.rs). The kernel then answers "not allowed" to every thread of it, now and later, when it
//   - makes a socket that is not one of this phone's own kinds (AF_UNIX and AF_NETLINK stay, Android's own code needs them),
//   - connects any socket to anything: names of the internet are looked up by a system process behind such a connection, so the
//     name of an address cannot carry anything out either,
//   - starts an io_uring, through which both could be done unseen.
// Everything else goes on as before. There is no way back, not even for the process itself.
//
// It is a seccomp filter: a small program of the kernel's own old kind (BPF), which sees the number of each call and its first
// arguments. The numbers differ by processor; one that is not listed here may call nothing. (A phone app that runs translated on
// a PC, in an emulator, is seen by the kernel as the PC's processor. Hence both.)

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ins {
    code: u16,
    yes: u8,
    no: u8,
    k: u32,
}
const LOAD: u16 = 0x20;
const EQUAL: u16 = 0x15;
const AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;
// where the kernel puts what the filter reads
const NR: u32 = 0;
const ARCH: u32 = 4;
const FIRST: u32 = 16;

const ALLOW: u32 = 0x7fff_0000;
pub const EACCES: i32 = 13;
const REFUSE: u32 = 0x0005_0000 | EACCES as u32;
const ARM64: u32 = 0xc000_00b7;
const X86_64: u32 = 0xc000_003e;
const AF_UNIX: u32 = 1;
const AF_NETLINK: u32 = 16;
const IO_URING_SETUP: u32 = 425;

pub fn filter() -> Vec<Ins> {
    // written with names for the places to jump to; they become distances below
    enum L {
        I(u16, u32),
        /// if so, there; if not, the next
        If(u16, u32, &'static str),
        At(&'static str),
    }
    use L::*;
    let l = [
        I(LOAD, ARCH),
        If(EQUAL, ARM64, "arm"),
        If(EQUAL, X86_64, "pc"),
        I(RETURN, REFUSE),
        At("arm"),
        I(LOAD, NR),
        If(EQUAL, 203, "refuse"), // connect
        If(EQUAL, IO_URING_SETUP, "refuse"),
        If(EQUAL, 198, "socket"),
        I(RETURN, ALLOW),
        At("pc"),
        I(LOAD, NR),
        // (its second set of numbers, for 32-bit pointers)
        If(AT_LEAST, 0x4000_0000, "refuse"),
        If(EQUAL, 42, "refuse"), // connect
        If(EQUAL, IO_URING_SETUP, "refuse"),
        If(EQUAL, 41, "socket"),
        I(RETURN, ALLOW),
        At("socket"),
        // (the kernel itself looks at these 32 bits only)
        I(LOAD, FIRST),
        If(EQUAL, AF_UNIX, "allow"),
        If(EQUAL, AF_NETLINK, "allow"),
        At("refuse"),
        I(RETURN, REFUSE),
        At("allow"),
        I(RETURN, ALLOW),
    ];
    let place = |name: &str| l.iter().take_while(|x| !matches!(x, At(n) if *n == name)).filter(|x| !matches!(x, At(_))).count();
    let mut out = vec![];
    for x in &l {
        match x {
            I(code, k) => out.push(Ins { code: *code, yes: 0, no: 0, k: *k }),
            If(code, k, to) => out.push(Ins { code: *code, yes: (place(to) - out.len() - 1) as u8, no: 0, k: *k }),
            At(_) => {}
        }
    }
    out
}

#[cfg(target_os = "android")]
mod droid {
    use super::*;
    use std::ffi::{c_int, c_long, c_ulong, c_void};
    use std::sync::atomic::{AtomicBool, Ordering};
    unsafe extern "C" {
        fn prctl(what: c_int, a: c_ulong, b: c_ulong, c: c_ulong, d: c_ulong) -> c_int;
        fn syscall(nr: c_long, ...) -> c_long;
        fn socket(family: c_int, kind: c_int, proto: c_int) -> c_int;
        fn connect(fd: c_int, to: *const c_void, len: u32) -> c_int;
        fn close(fd: c_int) -> c_int;
    }
    #[cfg(target_arch = "aarch64")]
    const SECCOMP: c_long = 277;
    #[cfg(target_arch = "x86_64")]
    const SECCOMP: c_long = 317;
    #[repr(C)]
    struct Prog {
        len: u16,
        at: *const Ins,
    }
    fn wrong() -> i32 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
    }

    /// Cut this process off. Ok only when it is certain: the filter was taken by every thread, and trying shows it, on this
    /// thread and on one that was there before
    pub fn cut() -> Result<(), String> {
        static DONE: AtomicBool = AtomicBool::new(false);
        // never the app itself, which has to talk to the PC
        let name = std::fs::read("/proc/self/cmdline").unwrap_or_default();
        if !name.split(|b| *b == 0).next().unwrap_or(&[]).ends_with(b":page") {
            return Err("this is not the process for pages".into());
        }
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let old = std::thread::spawn(move || {
            let _ = wait.recv();
            try_it()
        });
        if !DONE.load(Ordering::SeqCst) {
            let f = filter();
            let p = Prog { len: f.len() as u16, at: f.as_ptr() };
            unsafe {
                // PR_SET_NO_NEW_PRIVS: without it the kernel takes no filter
                if prctl(38, 1, 0, 0, 0) != 0 {
                    return Err(format!("no_new_privs: {}", wrong()));
                }
                // SECCOMP_SET_MODE_FILTER with SECCOMP_FILTER_FLAG_TSYNC: all threads or none
                let r = syscall(SECCOMP, 1 as c_long, 1 as c_long, &p as *const Prog);
                if r != 0 {
                    return Err(format!("seccomp: {} ({})", r, wrong()));
                }
            }
            DONE.store(true, Ordering::SeqCst);
        }
        try_it()?;
        let _ = go.send(());
        old.join().map_err(|_| "a thread ended".to_string())?.map_err(|e| format!("another thread: {}", e))
    }
    /// every way out must be answered with "not allowed"
    fn try_it() -> Result<(), String> {
        // SOCK_STREAM, SOCK_DGRAM, SOCK_RAW with SOCK_CLOEXEC; AF_INET, AF_INET6, AF_PACKET, AF_VSOCK
        for (family, kind) in [(2, 1), (2, 2), (10, 1), (10, 2), (2, 3), (17, 3), (40, 1)] {
            let s = unsafe { socket(family, kind | 0o2000000, 0) };
            let why = wrong();
            if s >= 0 {
                unsafe { close(s) };
                return Err(format!("a socket of family {} can still be made", family));
            }
            if why != EACCES {
                return Err(format!("a socket of family {} fails for another reason ({})", family, why));
            }
        }
        // the way to names (a system process), and a place that is not there: without the filter that would be "refused"
        for to in [&b"/dev/socket/dnsproxyd"[..], b"\0vabrik-nobody"] {
            let s = unsafe { socket(1, 1 | 0o2000000, 0) };
            if s < 0 {
                return Err("sockets of this phone's own kind cannot be made any more".into());
            }
            let mut a = [0u8; 110];
            a[..2].copy_from_slice(&1u16.to_ne_bytes());
            a[2..2 + to.len()].copy_from_slice(to);
            let len = 2 + to.len() + (to[0] != 0) as usize;
            let r = unsafe { connect(s, a.as_ptr().cast(), len as u32) };
            let why = wrong();
            unsafe { close(s) };
            if r == 0 || why != EACCES {
                return Err(format!("a connection is still possible ({})", why));
            }
        }
        // (io_uring is not tried: newer phones end an app that so much as asks for it, by a filter of Android's own)
        // and the kernel says the same: 2 is a filter. It says so of every app, for Android's own; the other line is ours
        let st = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let has = |k: &str, v: &str| st.lines().any(|l| l.strip_prefix(k).is_some_and(|r| r.trim() == v));
        if !has("Seccomp:", "2") || !has("NoNewPrivs:", "1") {
            return Err("the kernel does not list the filter".into());
        }
        Ok(())
    }
}
#[cfg(target_os = "android")]
pub use droid::cut;

#[cfg(test)]
mod tests {
    use super::*;

    /// the kernel's side: runs the filter over one call
    fn run(p: &[Ins], nr: u32, arch: u32, args: [u64; 6]) -> u32 {
        let mut data = vec![];
        data.extend(nr.to_le_bytes());
        data.extend(arch.to_le_bytes());
        data.extend(0x1234_5678_9abcu64.to_le_bytes());
        args.iter().for_each(|a| data.extend(a.to_le_bytes()));
        let (mut a, mut at) = (0u32, 0);
        for _ in 0..p.len() {
            let i = p[at];
            at += 1;
            match i.code {
                LOAD => {
                    assert!(i.k % 4 == 0 && i.k as usize + 4 <= data.len());
                    a = u32::from_le_bytes(data[i.k as usize..][..4].try_into().unwrap());
                }
                EQUAL => at += if a == i.k { i.yes } else { i.no } as usize,
                AT_LEAST => at += if a >= i.k { i.yes } else { i.no } as usize,
                RETURN => return i.k,
                x => panic!("the kernel does not know {:#x}", x),
            }
        }
        panic!("the filter does not end");
    }
    const NO: u32 = 0x0005_000d;
    const YES: u32 = 0x7fff_0000;

    #[test]
    fn nothing_reaches_the_internet() {
        let f = filter();
        // the kernel's own demands: not too long, every jump forward and inside, a return at the end
        assert!(f.len() < 64 && f.last().unwrap().code == RETURN);
        for (at, i) in f.iter().enumerate() {
            assert!(!matches!(i.code, EQUAL | AT_LEAST) || at + 1 + (i.yes.max(i.no) as usize) < f.len());
        }
        // (arch, socket, connect)
        for (arch, socket, connect) in [(ARM64, 198, 203), (X86_64, 41, 42)] {
            for family in 0..64u64 {
                let want = if family == 1 || family == 16 { YES } else { NO };
                assert_eq!(run(&f, socket, arch, [family, 1, 0, 0, 0, 0]), want, "family {}", family);
                // the kernel looks at 32 bits of it: what stands above them must not help
                assert_eq!(run(&f, socket, arch, [family | 0xdead_0000_0000, 1, 0, 0, 0, 0]), want, "family {}", family);
            }
            assert_eq!(run(&f, connect, arch, [3, 0, 16, 0, 0, 0]), NO);
            assert_eq!(run(&f, 425, arch, [8, 0, 0, 0, 0, 0]), NO);
        }
    }
    /// the viewer: the cut comes before anything that can show a page, and what shows one stands behind its success
    #[test]
    fn a_page_is_shown_only_behind_the_cut() {
        let s = include_str!("viewer.rs");
        let made = s.find("extern \"system\" fn Java_app_vabrik_phone_Page_onCreate(").unwrap();
        let body = &s[made..made + s[made..].find("\n}\n").unwrap()];
        let at = |t: &str| body.find(t).unwrap_or_else(|| panic!("{}", t));
        assert!(at("let cut = cutoff::cut();") < at("match &cut {") && at("Ok(()) => show(e, me, html)") > at("match &cut {"));
        assert_eq!(s.matches("show(e, me, html)").count(), 1);
        assert_eq!(s.matches("android/webkit/WebView.<init>").count(), 1);
        assert!(s[..made].contains("unsafe fn show(") && body.contains("words(e, me, NOT_CUT)"));
    }
    #[test]
    fn all_else_goes_on() {
        let f = filter();
        for nr in 0..600u32 {
            if ![198, 203, 425].contains(&nr) {
                assert_eq!(run(&f, nr, ARM64, [0; 6]), YES, "arm64 {}", nr);
            }
            if ![41, 42, 425].contains(&nr) {
                assert_eq!(run(&f, nr, X86_64, [0; 6]), YES, "x86-64 {}", nr);
            }
        }
    }
    #[test]
    fn another_set_of_numbers_is_no_way_round() {
        let f = filter();
        // 32-bit calls of both kinds, and the PC's 32-bit-pointer numbers
        for (nr, arch) in [(283, 0x4000_0028u32), (102, 0x4000_0003), (359, 0x4000_0003), (0x4000_0000 + 41, X86_64), (0x4000_0000 + 42, X86_64), (1, 0)] {
            assert_eq!(run(&f, nr, arch, [2, 1, 0, 0, 0, 0]), NO, "{} {:#x}", nr, arch);
        }
    }
}
