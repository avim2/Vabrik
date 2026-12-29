"""Run one command confined by the Linux kernel itself: Landlock says which files it may open, a filter for calls (seccomp) leaves it without
network and without calls that reach other programs, limits hold its memory. See jail.py for what it is for.

This file is also the small program that shuts itself in and then becomes the command:  jail_linux.py <memory MB> <folder> <n> <read ...> -- <command ...>
Nothing it does can be taken back by the command. If the kernel does not take one part of it, the command is never started (exit 97)."""
import ctypes, os, resource, signal, struct, subprocess, sys, threading
FAILED = 97
MARK = b"jail: not shut in"


# ---------------------------------------------------------------- inside: before the command
C = ctypes.CDLL(None, use_errno=True)
RULESET, RULE, RESTRICT = 444, 445, 446          # the three Landlock calls have the same numbers on every processor
READ = 1 << 0 | 1 << 2 | 1 << 3                  # execute, read a file, read a folder
ALL = {1: (1 << 13) - 1, 2: (1 << 14) - 1, 3: (1 << 15) - 1, 4: (1 << 15) - 1, 5: (1 << 16) - 1}
SYSTEM = ("/usr", "/lib", "/lib64", "/bin", "/etc/ld.so.cache", "/dev/null", "/dev/zero", "/dev/urandom")
def must(ok, what):
    if not ok: raise OSError(ctypes.get_errno(), what)
def files(folder, read):
    v = C.syscall(RULESET, None, 0, 1); must(v >= 1, "no Landlock"); every = ALL[min(v, 5)]
    net = 3 if v >= 4 else 0                      # (also here: no port may be opened or called)
    a = struct.pack("QQ", every, net) if v >= 4 else struct.pack("Q", every)
    if v >= 6: a += struct.pack("Q", 3)           # no signal and no socket of another program
    fd = C.syscall(RULESET, a, len(a), 0); must(fd >= 0, "ruleset")
    for p, may in [(p, READ) for p in SYSTEM + tuple(read)] + [(folder, every & ~(1 << 0))]:
        try: at = os.open(p, os.O_PATH | os.O_CLOEXEC)
        except FileNotFoundError: continue
        if not os.path.isdir(p): may &= 1 << 0 | 1 << 1 | 1 << 2 | 1 << 14
        if p in ("/dev/null", "/dev/zero"): may |= 1 << 1
        must(C.syscall(RULE, fd, 1, struct.pack("=Qi", may & every, at), 0) == 0, "rule for " + p); os.close(at)
    must(C.syscall(RESTRICT, fd, 0) == 0, "Landlock"); os.close(fd)
# socket, socketpair, connect, bind, ptrace, process_vm_*, setsid, setpgid, kill and its kin, unshare, setns, mount, keyrings, bpf, perf, io_uring, userfaultfd, pidfd_*, prlimit64 stays
NO = {"x86_64": (0xC000003E, (41, 53, 42, 49, 101, 310, 311, 112, 109, 62, 200, 234, 129, 297, 272, 308, 165, 166, 155, 161, 248, 249, 250, 321, 298, 425, 426, 427, 323, 424, 434, 438, 428, 429, 430, 431, 432, 442, 246, 320, 175, 313, 176, 169, 170, 171))}          # (another processor: never started)
def calls():
    arch, no = NO[os.uname().machine]; f = lambda code, jt, jf, k: struct.pack("HBBI", code, jt, jf, k)
    deny, die = f(0x06, 0, 0, 0x00050000 | 1), f(0x06, 0, 0, 0x80000000)          # "not allowed", or the end
    p = [f(0x20, 0, 0, 4), f(0x15, 1, 0, arch), die, f(0x20, 0, 0, 0)]
    if arch == 0xC000003E: p += [f(0x35, 0, 1, 0x40000000), die]                  # (the other way of calling on this processor)
    for n in no: p += [f(0x15, 0, 1, n), deny]
    p += [f(0x06, 0, 0, 0x7FFF0000)]; b = ctypes.create_string_buffer(b"".join(p))
    class Prog(ctypes.Structure): _fields_ = [("n", ctypes.c_ushort), ("f", ctypes.c_void_p)]
    g = Prog(len(p), ctypes.addressof(b)); must(C.prctl(22, 2, ctypes.byref(g), 0, 0) == 0, "filter")
def shut_in(a):
    mb, folder, n = int(a[0]), a[1], int(a[2]); read, cmd = a[3:3 + n], a[4 + n:]
    if a[3 + n] != "--" or not cmd: raise OSError("wrong words")
    resource.setrlimit(resource.RLIMIT_AS, (mb << 20, mb << 20)); resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (1 << 30, 1 << 30)); resource.setrlimit(resource.RLIMIT_NOFILE, (256, 256))
    must(C.prctl(38, 1, 0, 0, 0) == 0, "no new rights"); files(folder, read); calls()
    os.execve(cmd[0], cmd, os.environ)


# ---------------------------------------------------------------- outside
MOST = 8 << 20
def run(args, stdin, folder, seconds, read=(), mem_mb=2048):
    folder = os.path.realpath(folder); read = [os.path.realpath(r) for r in read]
    # (a Python in Vabrik's folder keeps its library beside its bin)
    read += [os.path.dirname(r) for r in read if os.path.basename(r) == "bin" and r not in ("/bin", "/usr/bin")]
    exe = os.path.realpath(args[0]); w = [sys.executable, "-I", os.path.abspath(__file__), str(mem_mb), folder, str(len(read))] + read + ["--", exe] + list(args[1:])
    env = {"PATH": "/usr/bin:/bin", "HOME": folder, "TMPDIR": folder, "LANG": "C.UTF-8", "PYTHONIOENCODING": "utf-8", "PYTHONDONTWRITEBYTECODE": "1"}
    p = subprocess.Popen(w, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=folder, env=env, start_new_session=True, close_fds=True); got = {}
    def rd(k, f):
        b = b""
        try:
            while True:
                x = f.read1(65536)
                if not x: break
                if len(b) < MOST: b += x
        except (OSError, ValueError): pass
        got[k] = b
    def wr():
        try: p.stdin.write(stdin or b""); p.stdin.close()
        except (OSError, ValueError): pass
    ts = [threading.Thread(target=rd, args=("o", p.stdout), daemon=True), threading.Thread(target=rd, args=("e", p.stderr), daemon=True), threading.Thread(target=wr, daemon=True)]
    for t in ts: t.start()
    late = False
    try: p.wait(seconds)
    except subprocess.TimeoutExpired: late = True
    # (what it started is in the same group: none of them could leave it)
    try: os.killpg(p.pid, signal.SIGKILL)
    except OSError: pass
    p.wait()
    for t in ts: t.join(5)
    o, e = got.get("o", b""), got.get("e", b"")
    if p.returncode == FAILED and e.startswith(MARK): raise OSError(e.decode("utf-8", "replace").strip())
    return (None if late else p.returncode), o, e


if __name__ == "__main__":
    try: shut_in(sys.argv[1:])
    except Exception as e:
        sys.stderr.write("%s: %s\n" % (MARK.decode(), e)); sys.stderr.flush(); os._exit(FAILED)
