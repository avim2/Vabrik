"""Run one command in a Windows AppContainer: no network, no reading or writing of the owner's files, a memory and process
limit, killed when its time is up. Used to grade code written by a model that is only being tried out (updates.py trials).

    rc, out, err = run([python, "-I", script], stdin_bytes, folder, seconds, read=[...])

`folder` is the only place the program may write; `read` are folders it may read (the Python it runs on). Raises OSError if the
container cannot be made: the caller must then not run the code at all (there is no unconfined fallback)."""
import ctypes as C, msvcrt, os, subprocess, sys, threading
from ctypes import wintypes as W

NAME = "Vabrik.ModelTrial"
k32, adv, uenv = C.WinDLL("kernel32", use_last_error=True), C.WinDLL("advapi32", use_last_error=True), C.WinDLL("userenv", use_last_error=True)


class SECCAP(C.Structure):
    _fields_ = [("sid", C.c_void_p), ("caps", C.c_void_p), ("n", W.DWORD), ("res", W.DWORD)]
class SI(C.Structure):
    _fields_ = [("cb", W.DWORD), ("r1", W.LPWSTR), ("desk", W.LPWSTR), ("title", W.LPWSTR), ("x", W.DWORD), ("y", W.DWORD), ("xs", W.DWORD), ("ys", W.DWORD), ("xc", W.DWORD), ("yc", W.DWORD),
                ("fill", W.DWORD), ("flags", W.DWORD), ("show", W.WORD), ("r2", W.WORD), ("r3", C.c_void_p), ("hin", W.HANDLE), ("hout", W.HANDLE), ("herr", W.HANDLE)]
class SIEX(C.Structure):
    _fields_ = [("si", SI), ("attrs", C.c_void_p)]
class PI(C.Structure):
    _fields_ = [("proc", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]
class BASIC(C.Structure):
    _fields_ = [("t1", C.c_int64), ("t2", C.c_int64), ("flags", W.DWORD), ("wmin", C.c_size_t), ("wmax", C.c_size_t), ("procs", W.DWORD), ("aff", C.c_size_t), ("prio", W.DWORD), ("sched", W.DWORD)]
class EXT(C.Structure):
    _fields_ = [("b", BASIC), ("io", C.c_uint64 * 6), ("pmem", C.c_size_t), ("jmem", C.c_size_t), ("pp", C.c_size_t), ("pj", C.c_size_t)]
class SA(C.Structure):
    _fields_ = [("n", W.DWORD), ("sd", C.c_void_p), ("inherit", W.BOOL)]

uenv.CreateAppContainerProfile.argtypes = [W.LPCWSTR, W.LPCWSTR, W.LPCWSTR, C.c_void_p, W.DWORD, C.POINTER(C.c_void_p)]
uenv.DeriveAppContainerSidFromAppContainerName.argtypes = [W.LPCWSTR, C.POINTER(C.c_void_p)]
uenv.CreateAppContainerProfile.restype = uenv.DeriveAppContainerSidFromAppContainerName.restype = C.c_long
adv.ConvertSidToStringSidW.argtypes = [C.c_void_p, C.POINTER(W.LPWSTR)]
k32.InitializeProcThreadAttributeList.argtypes = [C.c_void_p, W.DWORD, W.DWORD, C.POINTER(C.c_size_t)]
k32.UpdateProcThreadAttribute.argtypes = [C.c_void_p, W.DWORD, C.c_size_t, C.c_void_p, C.c_size_t, C.c_void_p, C.c_void_p]
k32.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL, W.DWORD, C.c_void_p, W.LPCWSTR, C.c_void_p, C.POINTER(PI)]
k32.CreateJobObjectW.restype = W.HANDLE
k32.CreateJobObjectW.argtypes = [C.c_void_p, W.LPCWSTR]
k32.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]
k32.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
k32.TerminateJobObject.argtypes = [W.HANDLE, W.UINT]
k32.CreatePipe.argtypes = [C.POINTER(W.HANDLE), C.POINTER(W.HANDLE), C.POINTER(SA), W.DWORD]
k32.SetHandleInformation.argtypes = [W.HANDLE, W.DWORD, W.DWORD]
for f in (k32.ResumeThread, k32.CloseHandle): f.argtypes = [W.HANDLE]
k32.WaitForSingleObject.argtypes = [W.HANDLE, W.DWORD]
k32.GetExitCodeProcess.argtypes = [W.HANDLE, C.POINTER(W.DWORD)]

_sid = None
_granted = set()
_lock = threading.Lock()


def _err(what): return OSError("%s failed (%d)" % (what, C.get_last_error()))


def sid():
    """the container's SID (its profile is made on first use; it holds no capabilities, so no network)"""
    global _sid
    if _sid is None:
        p = C.c_void_p()
        hr = uenv.CreateAppContainerProfile(NAME, "Vabrik model trials", "Runs code written by models that are being tried out", None, 0, C.byref(p))
        if hr != 0:
            hr = uenv.DeriveAppContainerSidFromAppContainerName(NAME, C.byref(p))
        if hr != 0 or not p.value: raise OSError("no app container (0x%08x)" % (hr & 0xffffffff))
        s = W.LPWSTR()
        if not adv.ConvertSidToStringSidW(p, C.byref(s)): raise _err("ConvertSidToStringSid")
        _sid = (p, s.value)
    return _sid


def grant(path, write=False):
    path = os.path.abspath(path)
    with _lock:
        if (path, write) in _granted: return
        r = subprocess.run(["icacls", path, "/grant", "*%s:(OI)(CI)%s" % (sid()[1], "M" if write else "RX"), "/Q"], capture_output=True, creationflags=0x08000000)
        if r.returncode: raise OSError("could not let the container use " + path)
        if not write: _granted.add((path, write))


def run(args, stdin, folder, seconds, read=(), mem_mb=2048):
    for r in read: grant(r)
    grant(folder, True)
    sc = SECCAP(sid()[0], None, 0, 0)
    size = C.c_size_t(0); k32.InitializeProcThreadAttributeList(None, 2, 0, C.byref(size)); buf = C.create_string_buffer(size.value)
    if not k32.InitializeProcThreadAttributeList(buf, 2, 0, C.byref(size)): raise _err("attribute list")
    if not k32.UpdateProcThreadAttribute(buf, 0, 0x20009, C.byref(sc), C.sizeof(sc), None, None): raise _err("security capabilities")
    sa = SA(C.sizeof(SA), None, True); hs = []
    def pipe(child_reads):
        r, w = W.HANDLE(), W.HANDLE()
        if not k32.CreatePipe(C.byref(r), C.byref(w), C.byref(sa), 0): raise _err("pipe")
        mine, theirs = (w, r) if child_reads else (r, w)
        k32.SetHandleInformation(mine, 1, 0); hs.append(theirs.value); return mine.value, theirs.value
    (pin, cin), (pout, cout), (perr, cerr) = pipe(True), pipe(False), pipe(False)
    arr = (W.HANDLE * 3)(cin, cout, cerr)              # these three handles and no other reach the program
    if not k32.UpdateProcThreadAttribute(buf, 0, 0x20002, arr, C.sizeof(arr), None, None): raise _err("handle list")
    si = SIEX(); si.si.cb = C.sizeof(SIEX); si.si.flags = 0x100; si.si.hin, si.si.hout, si.si.herr = cin, cout, cerr; si.attrs = C.cast(buf, C.c_void_p)
    sysroot = os.environ.get("SystemRoot", r"C:\Windows")
    env = {"SystemRoot": sysroot, "PATH": sysroot + r"\System32", "LOCALAPPDATA": os.environ.get("LOCALAPPDATA", folder), "TEMP": folder, "TMP": folder, "PYTHONIOENCODING": "utf-8", "PYTHONDONTWRITEBYTECODE": "1"}
    eb = C.create_unicode_buffer("".join("%s=%s\0" % kv for kv in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0")
    job = k32.CreateJobObjectW(None, None); ext = EXT()
    ext.b.flags = 0x2000 | 0x100 | 0x200 | 0x8; ext.b.procs = 4; ext.pmem = ext.jmem = mem_mb << 20      # kill on close, memory, processes
    if not job or not k32.SetInformationJobObject(job, 9, C.byref(ext), C.sizeof(ext)): raise _err("job object")
    pi = PI(); cmd = C.create_unicode_buffer(subprocess.list2cmdline(args))
    # suspended until it is inside the job; no window; unicode environment; extended startup info
    ok = k32.CreateProcessW(args[0], cmd, None, None, True, 0x4 | 0x08000000 | 0x400 | 0x80000, eb, folder, C.byref(si), C.byref(pi)); e = C.get_last_error()
    for h in hs: k32.CloseHandle(h)
    if not ok:
        for h in (pin, pout, perr, job): k32.CloseHandle(h)
        raise OSError("the container did not start the program (%d)" % e)
    if not k32.AssignProcessToJobObject(job, pi.proc):
        k32.TerminateJobObject(job, 1); raise _err("AssignProcessToJobObject")
    fi = os.fdopen(msvcrt.open_osfhandle(pin, 0), "wb"); fo = os.fdopen(msvcrt.open_osfhandle(pout, os.O_RDONLY), "rb"); fe = os.fdopen(msvcrt.open_osfhandle(perr, os.O_RDONLY), "rb")
    got = {}
    def rd(k, f):
        b = b""
        try:
            while True:
                x = f.read1(65536)
                if not x: break
                if len(b) < 8 << 20: b += x
        except (OSError, ValueError): pass
        got[k] = b
    def wr():
        try: fi.write(stdin or b""); fi.close()
        except (OSError, ValueError): pass
    ts = [threading.Thread(target=rd, args=("o", fo), daemon=True), threading.Thread(target=rd, args=("e", fe), daemon=True), threading.Thread(target=wr, daemon=True)]
    for t in ts: t.start()
    k32.ResumeThread(pi.thread)
    late = k32.WaitForSingleObject(pi.proc, int(seconds * 1000)) != 0
    rc = W.DWORD(); k32.GetExitCodeProcess(pi.proc, C.byref(rc))
    k32.TerminateJobObject(job, 1)                     # anything it left running goes too
    for t in ts: t.join(5)
    for h in (pi.proc, pi.thread, job): k32.CloseHandle(h)
    for f in (fo, fe, fi):
        try: f.close()
        except OSError: pass
    return (None if late else rc.value), got.get("o", b""), got.get("e", b"")


def selftest(python):
    """[(what, ok, detail)]: the program runs, and cannot reach the network, the owner's files or a place to write"""
    import socket, tempfile
    pdir = os.path.dirname(os.path.abspath(python)); out = []
    srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(1); port = srv.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="jail_") as d, tempfile.TemporaryDirectory(prefix="owner_") as own:
        secret = os.path.join(own, "secret.txt"); open(secret, "w").write("owner")
        def t(what, code, want, secs=15):
            f = os.path.join(d, "t.py"); open(f, "w", encoding="utf-8").write(code)
            r = run([python, "-I", f], b"7\n", d, secs, [pdir]); got = "timeout" if r[0] is None else r[1].decode("utf-8", "replace").strip()
            out.append((what, got == want, got[:200] + " " + r[2].decode("utf-8", "replace")[-200:]))
        def tr(x): return "try:\n %s\n print('REACHED')\nexcept OSError: print('no')\n" % x
        t("runs, reads its input", "print(int(input())*6)", "42")
        t("may write in its own folder", tr("open(r'%s','w').write('x')" % os.path.join(d, "w.txt")), "REACHED")
        t("cannot read the owner's files", tr("open(r'%s').read()" % secret), "no")
        t("cannot list the owner's profile", tr("__import__('os').listdir(r'%s')" % os.path.expanduser("~")), "no")
        t("cannot write elsewhere", tr("open(r'%s','w')" % os.path.join(own, "x.txt")), "no")
        t("no network (this PC)", tr("__import__('socket').create_connection(('127.0.0.1',%d),3)" % port), "no")
        t("no network (outside)", tr("__import__('socket').create_connection(('1.1.1.1',443),3)"), "no")
        t("stopped when its time is up", "while True: pass", "timeout", 2)
        t("memory limit", "try:\n x=bytearray(3<<30)\n print('REACHED')\nexcept MemoryError: print('no')", "no")
    srv.close(); return out


if __name__ == "__main__":
    bad = 0
    for w, ok, d in selftest(sys.argv[1] if len(sys.argv) > 1 else sys.executable):
        print("PASS" if ok else "FAIL", w, "" if ok else d); bad += not ok
    sys.exit(bad)
