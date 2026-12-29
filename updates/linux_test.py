"""Self-test of what the update helpers do differently on Linux (sysdep.py, hw_linux.py, jail_linux.py, unpacking an engine). Touches nothing real, asks no network.

  python3 updates/linux_test.py [an engine's archive to unpack and start]"""
import io, json, os, subprocess, sys, tarfile, tempfile, time, types, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
if os.name == "nt": sys.exit("this one is for Linux; on Windows run updates_test.py")
import hw, hw_linux, jail, sysdep
bad, n = [], [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:500]))
    if not c: bad.append(name)
T = tempfile.TemporaryDirectory(prefix="vabrik-linux-test-"); J = lambda *a: os.path.join(T.name, *a)

# ---- which programs run, and how they end
exe = J("tool"); os.symlink("/usr/bin/sleep", exe); import shutil
# (a copy of a program that sleeps. Not of /usr/bin/sleep: on a new Ubuntu that is one of many names of a single program)
real = J("in", "sleeper"); os.makedirs(J("in")); shutil.copy(os.path.realpath("/usr/bin/perl"), real)
ok("a folder nobody runs from is free", sysdep.uses(J("in"), False, None) == 0, sysdep.uses(J("in"), False, None))
p = subprocess.Popen([real, "-e", "sleep 60"]); time.sleep(0.2)
ok("a program that runs from a folder is found", sysdep.uses(J("in"), False, None) == 1, sysdep.uses(J("in"), False, None))
ok("... also by the folder in its command line", sysdep.uses(J("in"), True, None) == 1)
ok("... and stands in the list of what runs", '"sleeper"' in sysdep.running(), sysdep.running()[:200])
p.kill(); p.wait(); ok("... and is gone when it has ended", sysdep.uses(J("in"), False, None) == 0)
code = "import subprocess,sys,time;sys.path.insert(0,%r);import sysdep;subprocess.Popen([%r,'-e','sleep 60']);subprocess.Popen([%r,'-e','sleep 61'],start_new_session=True);time.sleep(.3);print('up',flush=True);sysdep.end_all()" % (HERE, real, real)
r = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, start_new_session=True, timeout=20); time.sleep(0.3)
ok("ending takes along everything it started, also what left its group", r.stdout.strip() == "up" and r.returncode < 0 and sysdep.uses(J("in"), False, None) == 0, (r, sysdep.uses(J("in"), False, None)))
ok("nobody's signature is asked for", sysdep.signer("/bin/sh", None) is None)

# ---- the PC
pc = hw.scan(T.name); print("     " + json.dumps(pc)[:600])
ok("the memory is known", hw_linux.memory()[0] > 1 << 30 and 0 < hw_linux.memory()[1] <= hw_linux.memory()[0], hw_linux.memory())
name, cores = hw_linux.processor(); ok("the processor has a name and cores", name and 0 < cores <= (os.cpu_count() or 1), (name, cores))
e = hw.engines(pc); ok("an engine fits, and none that Linux has no build of", e and "rocm" not in json.dumps(e), e)
IDS = "10de  NVIDIA Corporation\n\t2684  AD102 [GeForce RTX 4090]\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t744c  Navi 31 [Radeon RX 7900 XT/7900 XTX/7900M]\n\t\t1002 0e3b  RX 7900 XT\n\t9999  Plain name\n".splitlines()
ok("a card is called what the list of numbers calls it", hw_linux.called(IDS, "1002", "744c") == "Radeon RX 7900 XT/7900 XTX/7900M" and hw_linux.called(IDS, "1002", "9999") == "Plain name" and hw_linux.called(IDS, "8086", "744c") == "")
l = hw_linux.line(); ok("the connection: yes, no or nobody says", set(l) == {"online", "metered"} and all(v in (True, False, None) for v in l.values()), l)

# ---- an engine's archive
sys.argv = sys.argv[:1] + sys.argv[1:]; import updates
def tgz(at, *members):
    with tarfile.open(at, "w:gz") as f:
        for name, kind, what in members:
            i = tarfile.TarInfo(name); i.mode = 0o755
            if kind == "file": i.size = len(what); f.addfile(i, io.BytesIO(what))
            else: i.type = {"sym": tarfile.SYMTYPE, "hard": tarfile.LNKTYPE, "pipe": tarfile.FIFOTYPE}[kind]; i.linkname = what; f.addfile(i)
    return at
updates.unpack(tgz(J("a.tgz"), ("top/llama-server", "file", b"#!/bin/sh\necho hi\n"), ("top/libx.so.1", "file", b"lib"), ("top/libx.so", "sym", "libx.so.1")), J("a"))
ok("an archive's one top folder is left out, its links stay links", os.path.islink(J("a", "libx.so")) and open(J("a", "libx.so")).read() == "lib", os.listdir(J("a")))
ok("... and its programs may be started", subprocess.run([J("a", "llama-server")], capture_output=True, text=True).stdout == "hi\n")
for what, m in (("a path that leaves the folder", ("../evil", "file", b"x")), ("a full path", ("/tmp/evil", "file", b"x")), ("a link that leaves it", ("top/l", "sym", "../../etc/passwd")), ("a link to a full path", ("top/l", "sym", "/etc/passwd")),
                ("a second name for a file outside", ("top/l", "hard", "../x")), ("something that is no file", ("top/p", "pipe", ""))):
    try: updates.unpack(tgz(J("b.tgz"), m), J("b")); said = "taken"
    except updates.Fail as e: said = ""
    ok("an archive with %s is refused" % what, not said and not os.path.lexists(J("b")), said)
with zipfile.ZipFile(J("c.zip"), "w") as f:
    i = zipfile.ZipInfo("sd-server"); i.external_attr = 0o100755 << 16; f.writestr(i, "#!/bin/sh\necho zip\n"); f.writestr("readme", "x")
updates.unpack(J("c.zip"), J("c")); ok("a zip keeps who may be started", os.access(J("c", "sd-server"), os.X_OK) and not os.access(J("c", "readme"), os.X_OK))
if len(sys.argv) > 1:
    updates.unpack(sys.argv[1], J("engine")); r = subprocess.run([J("engine", "llama-server"), "--version"], capture_output=True, text=True, timeout=60)
    ok("the real engine starts from its folder", r.returncode == 0 and "version" in r.stdout + r.stderr, (r.returncode, (r.stdout + r.stderr)[-300:]))

# ---- the closed place for models on trial
for w, c, d in jail.selftest(sys.executable): ok("closed place: " + w, c, d)
import jail_linux
r = jail_linux.run(["/usr/bin/true"], b"", J("in"), 5); ok("closed place: a plain program ends well in it", r[0] == 0, r)
def shut(code): return jail_linux.run([sys.executable, "-I", "-c", code], b"", J("in"), 10, [os.path.dirname(os.path.realpath(sys.executable))])
for w, code in (("send a signal to another program", "import os; os.kill(%d, 0)" % os.getpid()), ("start a session of its own", "import os; os.setsid()"), ("look into another program", "open('/proc/%d/environ').read()" % os.getpid()),
                ("make a pair of sockets", "import socket; socket.socketpair()"), ("mount anything", "import ctypes,os; c=ctypes.CDLL(None,use_errno=True); c.mount(b'x',b'/tmp',b'tmpfs',0,None) and (_ for _ in ()).throw(OSError(ctypes.get_errno()))"),
                ("read the sign-ins of the person", "open(%r)" % os.path.expanduser("~/.bashrc"))):
    r = shut("try:\n exec(%r)\n print('REACHED')\nexcept OSError as e: print('no')" % code); ok("closed place: a program there cannot " + w, r[1].decode().strip() == "no", r)
was = jail_linux.RULESET; code = "import sys; sys.path.insert(0,%r); import jail_linux as j; j.RULESET = 9999\ntry: j.shut_in(['512', %r, '0', '--', '/usr/bin/true'])\nexcept OSError: print('never started')" % (HERE, J("in"))
r = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True); ok("closed place: where the kernel does not take part of it, nothing is started", r.stdout.strip() == "never started", r)
print("ALL PASS (%d checks)" % n[0] if not bad else "%d of %d FAILED: %s" % (len(bad), n[0], "; ".join(bad))); sys.exit(bool(bad))
