// How a tool of the toolbox starts a program on Linux (toolbox/run.rs), and the closed room (toolbox/closed.rs). What Windows does with a
// job and an AppContainer is done here by the kernel itself, before the program's first line runs, and nobody can take it back:
//   limits (setrlimit) for its memory, and no core file;
//   Landlock: which files it may open. In the closed room: the system's libraries and the room's own folder, to read; nothing to write;
//   a filter for calls (seccomp): no socket and no other program, and none of the calls with which one looks into others.
// When the kernel does not take one of them, the program is not started: there is no way around it.
use crate::util::*;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Error, Result as Io};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// all that one program starts, so that it can be ended together, also when the program itself is gone by then
pub struct Pack(u32);
impl Pack {
    pub fn of(child: &std::process::Child) -> Pack {
        Pack(child.id())
    }
    pub fn end(&self) {
        // (what it started is in its group, which has its number: linux.rs, family)
        kill_tree(self.0);
    }
}

/// a program that runs, with its pipes. It ends when this goes, with all it started
pub struct Kid {
    child: Mutex<Child>,
    pid: u32,
    /// where it is given files that are open already
    gifts: Option<UnixDatagram>,
    pub to: Option<File>,
    pub out: Option<File>,
    pub err: Option<File>,
}
impl Kid {
    /// what it ended with, once it has
    pub fn ended(&self) -> Option<i32> {
        use std::os::unix::process::ExitStatusExt;
        let s = self.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait().ok()??;
        Some(s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)))
    }
    /// a file that is open here goes to the other side, which takes it with `given`
    pub fn give(&self, f: &File) -> Option<usize> {
        let to = self.gifts.as_ref()?;
        let mut b = [1u8];
        let mut io = libc::iovec { iov_base: b.as_mut_ptr().cast(), iov_len: 1 };
        let mut room = [0u64; 4];
        // SAFETY: one byte and one number of an open file, in buffers that live through the call
        unsafe {
            let mut m: libc::msghdr = std::mem::zeroed();
            (m.msg_iov, m.msg_iovlen) = (&mut io, 1);
            (m.msg_control, m.msg_controllen) = (room.as_mut_ptr().cast(), libc::CMSG_SPACE(4) as _);
            let c = libc::CMSG_FIRSTHDR(&m);
            ((*c).cmsg_level, (*c).cmsg_type, (*c).cmsg_len) = (libc::SOL_SOCKET, libc::SCM_RIGHTS, libc::CMSG_LEN(4) as _);
            (libc::CMSG_DATA(c) as *mut RawFd).write_unaligned(f.as_raw_fd());
            (libc::sendmsg(to.as_raw_fd(), &m, libc::MSG_NOSIGNAL) == 1).then_some(0)
        }
    }
}
impl Drop for Kid {
    fn drop(&mut self) {
        super::kill_tree(self.pid);
        let _ = self.child.lock().unwrap_or_else(|e| e.into_inner()).wait();
    }
}
/// where the other side gets its files from
const GIFTS: RawFd = 3;
/// the other side: the file that was just given
pub fn given(_handle: usize) -> Option<File> {
    let mut b = [0u8];
    let mut io = libc::iovec { iov_base: b.as_mut_ptr().cast(), iov_len: 1 };
    let mut room = [0u64; 4];
    // SAFETY: the socket was put there before this program began; the buffers live through the call; the number is a file of our own then
    unsafe {
        let mut m: libc::msghdr = std::mem::zeroed();
        (m.msg_iov, m.msg_iovlen) = (&mut io, 1);
        (m.msg_control, m.msg_controllen) = (room.as_mut_ptr().cast(), std::mem::size_of_val(&room) as _);
        if libc::recvmsg(GIFTS, &mut m, libc::MSG_CMSG_CLOEXEC) != 1 {
            return None;
        }
        let c = libc::CMSG_FIRSTHDR(&m);
        if c.is_null() || (*c).cmsg_type != libc::SCM_RIGHTS {
            return None;
        }
        Some(File::from_raw_fd((libc::CMSG_DATA(c) as *const RawFd).read_unaligned()))
    }
}

fn no() -> Error {
    Error::last_os_error()
}
fn limit(what: libc::__rlimit_resource_t, n: u64) -> Io<()> {
    let l = libc::rlimit { rlim_cur: n, rlim_max: n };
    // SAFETY: a record of two numbers
    if unsafe { libc::setrlimit(what, &l) } == 0 { Ok(()) } else { Err(no()) }
}

// ---------------------------------------------------------------- the filter for calls
fn say(code: u32, k: u32, jt: u8, jf: u8) -> libc::sock_filter {
    libc::sock_filter { code: code as u16, jt, jf, k }
}
#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 0xC000_00B7;
/// `alone`: it may start no other program (threads it may). `mute`: it may open no way to talk to anybody
fn filter(alone: bool, mute: bool) -> Vec<libc::sock_filter> {
    use libc::*;
    let (load, eq, ret) = (BPF_LD | BPF_W | BPF_ABS, BPF_JMP | BPF_JEQ | BPF_K, BPF_RET | BPF_K);
    let deny = SECCOMP_RET_ERRNO | EPERM as u32;
    // (another machine's calls have other numbers: none of them)
    let mut f = vec![say(load, 4, 0, 0), say(eq, ARCH, 1, 0), say(ret, SECCOMP_RET_KILL_PROCESS, 0, 0), say(load, 0, 0, 0)];
    // (x86-64 has a second set of numbers for the same calls)
    #[cfg(target_arch = "x86_64")]
    f.extend([say(BPF_JMP | BPF_JGE | BPF_K, 0x4000_0000, 0, 1), say(ret, deny, 0, 0)]);
    let mut never = vec![SYS_ptrace, SYS_process_vm_readv, SYS_process_vm_writev, SYS_pidfd_getfd, SYS_bpf, SYS_perf_event_open, SYS_userfaultfd, SYS_keyctl, SYS_add_key, SYS_request_key, SYS_mount, SYS_umount2, SYS_pivot_root, SYS_chroot, SYS_unshare, SYS_setns, SYS_kexec_load, SYS_init_module, SYS_finit_module, SYS_open_by_handle_at];
    if mute {
        // (io_uring opens and connects past this filter)
        never.extend([SYS_socket, SYS_connect, SYS_bind, SYS_listen, SYS_accept, SYS_accept4, SYS_sendto, SYS_io_uring_setup, SYS_io_uring_enter, SYS_io_uring_register, SYS_kill, SYS_tkill, SYS_pidfd_open, SYS_pidfd_send_signal]);
    }
    for n in never {
        f.extend([say(eq, n as u32, 0, 1), say(ret, deny, 0, 0)]);
    }
    if alone {
        #[cfg(target_arch = "x86_64")]
        for n in [SYS_fork, SYS_vfork] {
            f.extend([say(eq, n as u32, 0, 1), say(ret, deny, 0, 0)]);
        }
        // (clone3 keeps its wishes where a filter cannot look; without it the older one is used)
        f.extend([say(eq, SYS_clone3 as u32, 0, 1), say(ret, SECCOMP_RET_ERRNO | ENOSYS as u32, 0, 0)]);
        // a thread, or nothing
        f.extend([say(eq, SYS_clone as u32, 0, 3), say(load, 16, 0, 0), say(BPF_JMP | BPF_JSET | BPF_K, CLONE_THREAD as u32, 1, 0), say(ret, deny, 0, 0)]);
    }
    f.push(say(ret, SECCOMP_RET_ALLOW, 0, 0));
    f
}
fn sift(f: &[libc::sock_filter]) -> Io<()> {
    let p = libc::sock_fprog { len: f.len() as u16, filter: f.as_ptr() as *mut _ };
    // SAFETY: the list lives through the call; the kernel keeps a copy
    if unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER as libc::c_ulong, &p as *const _, 0, 0) } == 0 { Ok(()) } else { Err(no()) }
}

// ---------------------------------------------------------------- which files it may open (Landlock)
#[repr(C)]
struct Rules {
    files: u64,
    net: u64,
    scoped: u64,
}
#[repr(C, packed)]
struct Below {
    may: u64,
    at: i32,
}
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const EXECUTE: u64 = 1 << 0;
/// how much of Landlock this kernel knows (0: nothing)
pub fn landlock() -> i32 {
    // SAFETY: asks for a number
    (unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<u8>(), 0usize, 1u32) } as i32).max(0)
}
/// a list of rights that is made here, before the program is there, and put on there
struct Room(OwnedFd);
impl Room {
    fn new(places: &[(&Path, u64)]) -> Io<Room> {
        let abi = landlock();
        if abi == 0 {
            return Err(Error::other("this Linux has no Landlock (kernel 5.13 or newer, switched on)"));
        }
        // everything the kernel knows to forbid is forbidden; the sizes and bits of an older one are smaller
        let files = match abi { 1 => (1u64 << 13) - 1, 2 => (1 << 14) - 1, 3 | 4 => (1 << 15) - 1, _ => (1 << 16) - 1 };
        let r = Rules { files, net: if abi >= 4 { 3 } else { 0 }, scoped: if abi >= 6 { 3 } else { 0 } };
        let long = match abi { 1..=3 => 8usize, 4 | 5 => 16, _ => 24 };
        // SAFETY: records of plain numbers, as long as is said; the numbers that come back are files of our own
        unsafe {
            let fd = libc::syscall(libc::SYS_landlock_create_ruleset, &r as *const _, long, 0u32) as RawFd;
            if fd < 0 {
                return Err(no());
            }
            let fd = OwnedFd::from_raw_fd(fd);
            for (p, may) in places {
                let Ok(at) = File::options().read(true).custom(libc::O_PATH | libc::O_CLOEXEC, p) else { continue };
                let may = if at.metadata()?.is_dir() { *may } else { *may & !READ_DIR };
                let b = Below { may, at: at.as_raw_fd() };
                if libc::syscall(libc::SYS_landlock_add_rule, fd.as_raw_fd(), 1, &b as *const _, 0u32) != 0 {
                    return Err(no());
                }
            }
            // (out of the way of the numbers that the program gets its files on)
            let high = libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 64);
            if high < 0 {
                return Err(no());
            }
            Ok(Room(OwnedFd::from_raw_fd(high)))
        }
    }
    fn enter(&self) -> Io<()> {
        // SAFETY: a number of an open file
        if unsafe { libc::syscall(libc::SYS_landlock_restrict_self, self.0.as_raw_fd(), 0u32) } == 0 { Ok(()) } else { Err(no()) }
    }
}
trait Custom {
    fn custom(&mut self, flags: i32, p: &Path) -> Io<File>;
}
impl Custom for std::fs::OpenOptions {
    fn custom(&mut self, flags: i32, p: &Path) -> Io<File> {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(flags).open(p)
    }
}

// ---------------------------------------------------------------- starting
fn name(exe: &Path) -> String {
    exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
fn spawn(mut c: Command, exe: &Path, talks: bool, memory_mb: usize, inside: Vec<(OwnedFd, RawFd)>, gifts: Option<UnixDatagram>, more: impl Fn() -> Io<()> + Send + Sync + 'static) -> Result<Kid, String> {
    c.stdin(if talks { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    // (moved out of the way first: one of them may lie on a number that another one is to get)
    let lift: Vec<(RawFd, RawFd)> = inside.iter().map(|(f, to)| (f.as_raw_fd(), *to)).collect();
    // SAFETY: between the fork and the start only system calls are made, with what was prepared before
    unsafe {
        c.pre_exec(move || {
            let mut high = [0; 4];
            for (i, (f, _)) in lift.iter().enumerate() {
                high[i] = libc::fcntl(*f, libc::F_DUPFD_CLOEXEC, 64);
                if high[i] < 0 {
                    return Err(no());
                }
            }
            for (i, (_, to)) in lift.iter().enumerate() {
                if libc::dup2(high[i], *to) < 0 {
                    return Err(no());
                }
            }
            limit(libc::RLIMIT_CORE, 0)?;
            limit(libc::RLIMIT_DATA, (memory_mb as u64) << 20)?;
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(no());
            }
            more()
        })
    };
    let mut child = c.spawn().map_err(|e| format!("{} did not start: {}", name(exe), e))?;
    let pid = child.id();
    super::tie_to_app(pid);
    let file = |h: Option<OwnedFd>| h.map(File::from);
    let (to, out, err) = (file(child.stdin.take().map(Into::into)), file(child.stdout.take().map(Into::into)), file(child.stderr.take().map(Into::into)));
    Ok(Kid { child: Mutex::new(child), pid, gifts, to, out, err })
}
/// start `exe` with a cleaned environment and within its memory. `talks`: something is written to it. `programs`: 1 = it starts no other one
pub fn start(cfg: &Config, exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, programs: u32) -> Result<Kid, String> {
    start_with(cfg, exe, args, talks, memory_mb, programs, vec![])
}
fn start_with(cfg: &Config, exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, programs: u32, inside: Vec<(OwnedFd, RawFd)>) -> Result<Kid, String> {
    let mut c = Command::new(exe);
    apply_clean_env(&mut c, cfg);
    // (not a project's folder: what a model planted there is never found first)
    c.args(args).current_dir("/");
    // (a browser makes closed rooms of its own, for which it needs calls that are forbidden to one that is alone)
    let f = if programs == 1 { filter(true, false) } else { vec![] };
    spawn(c, exe, talks, memory_mb, inside, None, move || if f.is_empty() { Ok(()) } else { sift(&f) })
}
/// start a program that is talked to over two pipes of its own, 3 to read from and 4 to write to; `flags` says how it is told of them. What it
/// prints is not kept. Back: the program, our end to write to, our end to read from
pub fn start_talking(cfg: &Config, exe: &Path, args: &[String], flags: impl FnOnce(usize, usize) -> Vec<String>, memory_mb: usize, programs: u32) -> Result<(Kid, File, File), String> {
    let pipe = || std::io::pipe().map_err(|_| "There are no pipes to talk to it.".to_string());
    let ((its_in, to), (from, its_out)) = (pipe()?, pipe()?);
    let all: Vec<String> = args.iter().cloned().chain(flags(3, 4)).collect();
    let mut kid = start_with(cfg, exe, &all.iter().map(OsStr::new).collect::<Vec<_>>(), false, memory_mb, programs, vec![(its_in.into(), 3), (its_out.into(), 4)])?;
    (kid.out, kid.err) = (None, None);
    Ok((kid, File::from(OwnedFd::from(to)), File::from(OwnedFd::from(from))))
}

/// start `exe` in the closed room, within its memory. `room`: the one folder of ours it may read
pub fn start_closed(exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, room: &[PathBuf]) -> Result<Kid, String> {
    closed_on(exe, args, talks, memory_mb, room, None)
}
/// where a program in the closed room finds the one file it was started for. It is the file that is open here, whatever has its name by now
pub const ONE_FILE: &str = "/proc/self/fd/4";
/// the same with one open file, the only one of the owner's it can read
pub fn closed_on(exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, room: &[PathBuf], one: Option<&File>) -> Result<Kid, String> {
    let shut = |e: Error| format!("Linux did not make the closed room in which files are read ({}).", e);
    let all = READ_FILE | READ_DIR | EXECUTE;
    let here = one.map(|f| PathBuf::from(format!("/proc/self/fd/{}", f.as_raw_fd())));
    let sys = ["/usr", "/lib", "/lib64", "/etc/ld.so.cache", "/etc/fonts", "/dev/null", "/dev/urandom", "/dev/zero"];
    let places: Vec<(&Path, u64)> = sys.iter().map(|p| (Path::new(*p), all)).chain([(exe, READ_FILE | EXECUTE)]).chain(room.iter().map(|p| (p.as_path(), all))).chain(here.iter().map(|p| (p.as_path(), READ_FILE))).collect();
    let land = Room::new(&places).map_err(shut)?;
    let f = filter(true, true);
    let (ours, its) = UnixDatagram::pair().map_err(shut)?;
    let mut c = Command::new(exe);
    // nothing of the owner's surroundings
    c.args(args).env_clear().env("LANG", "C.UTF-8").current_dir("/");
    let mut inside: Vec<(OwnedFd, RawFd)> = vec![(its.into(), GIFTS)];
    if let Some(f) = one {
        inside.push((f.try_clone().map_err(shut)?.into(), 4));
    }
    spawn(c, exe, talks, memory_mb, inside, Some(ours), move || {
        land.enter()?;
        sift(&f)
    })
}
