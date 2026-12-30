#!/usr/bin/env python3
"""Builds the setup file for Linux, inside Linux: one program with a clean Vabrik folder behind it, as make.py does for Windows and with its checks.

  python3 installer/make_linux.py [--stage-only] [--no-build] [--update-only]     -> installer/out/Vabrik-setup-linux and Vabrik-update-linux

It lies in the source folder below a main folder that has what Linux needs (runtime/node, runtime/python, llama.cpp-cpu-..., pi, models, ...). Two parts that the
Windows file has are not in it: the voice and what makes pictures (this first version has neither). Git, bash, tar and pdftotext are the system's own."""
import hashlib, json, os, re, subprocess, sys
sys.path[:0] = [os.path.dirname(os.path.abspath(__file__))]
import make as M
HOST = "x86_64-unknown-linux-gnu"; NODE = "runtime/node/"; PY = "runtime/python/"
GONE = ("rocm-", "voice/", "runtime/", "claude-signin.cmd", "codex-signin.cmd", "cpp-tools.cmd", "desk/updates/hw_win.py", "desk/updates/jail_win.py", "desk/updates/voices.py", M.CPU)
M.TAKE = [t for t in M.TAKE if not t[1].startswith(GONE)] + [
    ("desk:installer/claude-signin.sh", "claude-signin.sh", ()), ("desk:installer/codex-signin.sh", "codex-signin.sh", ()),
    ("desk:updates/hw_linux.py", "desk/updates/hw_linux.py", ()), ("desk:updates/jail_linux.py", "desk/updates/jail_linux.py", ()), ("desk:updates/voices.py", "desk/updates/voices.py", ()),
    (M.CPU, M.CPU, ()), ("desk:installer/small/LICENSE-llama.cpp", M.CPU + "/LICENSE-llama.cpp", ()),
    (NODE + "bin/node", NODE + "bin/node", ()), (NODE + "bin/npm", NODE + "bin/npm", ()), (NODE + "bin/npx", NODE + "bin/npx", ()), (NODE + "LICENSE", NODE + "LICENSE", ()),
    (NODE + "lib/node_modules/npm", NODE + "lib/node_modules/npm", ("docs", "man")),
    (PY + "bin", PY + "bin", ()), (PY + "lib", PY + "lib", ("tcl9", "tcl9.0", "tk9.0", "itcl4.3.9", "thread3.0.7", "pkgconfig", "libtcl9.0.so", "libtcl9tk9.0.so",
        *("python3.12/" + x for x in ("site-packages", "test", "idlelib", "tkinter", "ensurepip", "turtledemo", "lib2to3")))),
]
M.EMPTY = [e for e in M.EMPTY]
M.PROGRAMS = ("desk/vabrik", "bin/vabrik")
M.THEIRS = ("pi/node_modules/", "runtime/", "models/", "llama.cpp-cpu-")
M.HEAVY = ("models/", "runtime/", "pi/node_modules/", "llama.cpp-cpu-")
M.START = os.path.join(M.SETUP, HOST, "release", "vabrik"); M.CLI = os.path.join(M.DESK, "cli", "target", HOST, "release", "vabrik")
M.TAR = lambda tgz: ["tar", "-I", "gzip -9", "--sort=name", "--owner=0", "--group=0", "--numeric-owner", "-cf", tgz]
APP = os.path.join(M.SHIP, "release", "vabrik")

def stage():
    M.take(M.TAKE); M.put(APP, os.path.join(M.STAGE, "desk", "vabrik")); M.put(M.CLI, os.path.join(M.STAGE, "bin", "vabrik")); M.phone()
    # no path in it may lead out of the folder it is unpacked to
    for r, ds, fs in os.walk(M.STAGE):
        for f in ds + fs:
            p = os.path.join(r, f)
            if os.path.islink(p) and not os.path.realpath(p).startswith(os.path.realpath(M.STAGE) + os.sep): M.die("a second name leads out of the folder: " + p)
            if os.path.islink(p) and not os.path.exists(p): M.die("a second name leads nowhere: " + p)
# The oldest Linux it starts on: Ubuntu 22.04, Debian 12 (what is built on a newer one may ask for more, src/os/linux_math.rs)
MOST = {"GLIBC": (2, 35), "GLIBCXX": (3, 4, 30), "CXXABI": (1, 3, 13)}
def too_new(said):
    """what `readelf -V` names of the C and C++ libraries that those do not have yet. (WEAK: it does without)"""
    asks = re.findall(r"Name: (GLIBC|GLIBCXX|CXXABI)_([0-9.]+)\s+Flags: (?!.*WEAK)", said)
    return sorted({"%s_%s" % (k, v) for k, v in asks if tuple(int(x) for x in v.split(".")) > MOST[k]})
def old_enough():
    n = 0
    for r, _, fs in os.walk(M.STAGE):
        for p in [M.START] * (r == M.STAGE) + [os.path.join(r, f) for f in fs]:
            with open(p, "rb") as f: h = f.read(20)
            # (a program or library for this kind of PC)
            if h[:5] != b"\x7fELF\x02" or h[18:20] != b"\x3e\x00" or "musl" in p: continue
            n += 1; bad = too_new(subprocess.run(["readelf", "-V", p], capture_output=True, text=True, env=dict(os.environ, LC_ALL="C")).stdout)
            if bad: M.die("%s would not start on Ubuntu 22.04: it asks for %s" % (os.path.relpath(p, M.STAGE), ", ".join(bad)))
    print("%d programs and libraries start on Ubuntu 22.04 too" % n)
def update_of(stage):
    small, needs = whole(stage); needs["dirs"] = [d for d in needs["dirs"] if d != "runtime/git"]; return small, needs
whole, M.update_of = M.update_of, update_of
def main():
    if M.OWN is None: sys.exit("Write %s first (see make.py)." % M.WORDS)
    a = sys.argv[1:]
    if "--no-build" not in a:
        # (paths of this PC must not be in the programs)
        flags = ["--remap-path-prefix=%s=od" % M.LLM, "--remap-path-prefix=%s=od" % os.path.expanduser("~")]; env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags)); env.pop("RUSTFLAGS", None)
        for args, more in ((["--no-default-features", "--target-dir", M.SHIP], {}), (["--no-default-features", "--target", HOST, "--target-dir", M.SETUP], {"OD_SETUP": "1"}),
                           (["--target", HOST, "--manifest-path", os.path.join(M.DESK, "cli", "Cargo.toml")], {})):
            subprocess.run(["cargo", "build", "--release", "--offline"] + args, cwd=M.DESK, env=dict(env, **more), check=True)
    for p in (APP, M.START, M.CLI):
        h = M.hits(open(p, "rb").read())
        if h: M.die("in the program %s: %s" % (os.path.relpath(p, M.DESK), ", ".join(x.decode("utf-8", "replace") for x in h[:5])))
    stage(); old_enough(); size = M.inspect()
    if "--stage-only" in a: return
    made = []
    def pack(name, *x): name = name.replace(".exe", "-linux"); one(name, *x); os.chmod(os.path.join(M.OUT, name), 0o755); made.append(name)
    one, M.pack = M.pack, pack
    if "--update-only" not in a: pack("Vabrik-setup.exe", sorted(os.listdir(M.STAGE)), size, b"ODSETUP1")
    M.pack_update()
    # what they are, for the signed list, which is made on another system (release.py linux)
    for name in made:
        p = os.path.join(M.OUT, name); v = subprocess.run([p, "--version"], capture_output=True, text=True, timeout=60).stdout.strip()
        with open(p, "rb") as f: s = hashlib.file_digest(f, "sha256").hexdigest()
        json.dump({"version": v, "bytes": os.path.getsize(p), "sha256": s}, open(p + ".json", "w"))
    print(json.dumps(made))
if __name__ == "__main__": main()
