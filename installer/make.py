#!/usr/bin/env python3
"""Builds the setup file for other PCs: one .exe that holds a clean Vabrik folder (src\\install.rs unpacks it).

  py -3 -X utf8 installer/make.py [--stage-only] [--no-build] [--update-only]     -> installer\\out\\Vabrik-setup.exe and Vabrik-update.exe

The update is the same without what is heavy and rarely changes (HEAVY). It only renews a Vabrik that is there, and carries the list of what it left
out: the installer looks for all of that before it exchanges anything.

What goes in is a LIST (TAKE below), never "everything except": a new file in the main folder is left out until it is added
here. No sessions, projects, settings, keys or sign-ins, and of models and engines only the small one with its own. Afterwards the whole folder is searched for this PC's
own names, for secret-looking file names and for text shaped like a key; any hit stops the build. It never opens a key file.
"""
import glob, hashlib, json, os, re, shutil, struct, subprocess, sys, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); DESK = os.path.dirname(HERE); LLM = os.path.dirname(DESK)
SHIP = os.path.join(DESK, "ship")          # the build that is given away; not under target\\, where some of whisper.cpp's build paths would pass 260 characters
SETUP = os.path.join(DESK, "target", "setup")          # the setup program itself
CLI = os.path.join(DESK, "cli", "target", "x86_64-pc-windows-msvc", "release", "vabrik.exe")          # the one for a terminal
START = os.path.join(SETUP, "x86_64-pc-windows-msvc", "release", "vabrik.exe")
TAR = lambda tgz: [r"C:\Windows\System32\tar.exe", "-czf", tgz, "--options", "gzip:compression-level=9"]
OUT = os.path.join(HERE, "out"); STAGE = os.path.join(OUT, "stage"); CARGO = os.path.join(LLM, "runtime", "rust", "cargo", "bin", "cargo.exe")
VC = r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Redist\MSVC\*\x64\Microsoft.VC143.CRT"
CRT = ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll")
# (from the main folder or, with "desk:", from this source folder; where it goes; what is left out)
ORT = "voice/runtime/ort/onnxruntime-win-x64-1.32.0/"; CPU = "llama.cpp-cpu-b13614"
TAKE = [
    ("llmroot.py", "llmroot.py", ()), ("desk:installer/claude-signin.cmd", "claude-signin.cmd", ()), ("desk:installer/codex-signin.cmd", "codex-signin.cmd", ()), ("desk:installer/cpp-tools.cmd", "cpp-tools.cmd", ()),
    ("app/extensions/approve.ts", "app/extensions/approve.ts", ()), ("app/extensions/loopguard.ts", "app/extensions/loopguard.ts", ()),
    ("chain/qchain.py", "chain/qchain.py", ()), ("chain/given-gate.ts", "chain/given-gate.ts", ()), ("chain/step-gate.ts", "chain/step-gate.ts", ()),
    ("desk:extensions", "desk/extensions", ()), ("desk:playbooks", "desk/playbooks", ()), ("desk:testpacks", "desk/testpacks", ()), ("desk:exam", "desk/exam", ()),
    ("desk:updates/updates.py", "desk/updates/updates.py", ()), ("desk:updates/setup.py", "desk/updates/setup.py", ()), ("desk:updates/own.py", "desk/updates/own.py", ()), ("desk:updates/pictures.py", "desk/updates/pictures.py", ()), ("desk:updates/films.py", "desk/updates/films.py", ()), ("desk:updates/recipes.py", "desk/updates/recipes.py", ()), ("desk:updates/gamekit.py", "desk/updates/gamekit.py", ()), ("desk:updates/voices.py", "desk/updates/voices.py", ()), ("desk:updates/library.py", "desk/updates/library.py", ()), ("desk:updates/eyes.py", "desk/updates/eyes.py", ()), ("desk:updates/away.py", "desk/updates/away.py", ()), ("desk:updates/maker.py", "desk/updates/maker.py", ()), ("desk:updates/tune.py", "desk/updates/tune.py", ()), ("desk:updates/hw.py", "desk/updates/hw.py", ()), ("desk:updates/jail.py", "desk/updates/jail.py", ()), ("desk:updates/sysdep.py", "desk/updates/sysdep.py", ()), ("desk:updates/hw_win.py", "desk/updates/hw_win.py", ()), ("desk:updates/jail_win.py", "desk/updates/jail_win.py", ()),
    ("pi/package.json", "pi/package.json", ()), ("pi/package-lock.json", "pi/package-lock.json", ()), ("pi/node_modules", "pi/node_modules", ()),
    ("pi/extensions/loopguard-core.ts", "pi/extensions/loopguard-core.ts", ()),
    ("lab/qlab.py", "lab/qlab.py", ()), ("lab/calibrate/calibrate.py", "lab/calibrate/calibrate.py", ()), ("lab/lcb/lcb.py", "lab/lcb/lcb.py", ()),
    ("bench/qcheck.py", "bench/qcheck.py", ()), ("bench/bench.py", "bench/bench.py", ()),
    # AMD's maths libraries for RX 7000 cards: with exactly these an engine built for ROCm 10.0 loads and runs a model (measured 23 Dec 2026). updates\\hw.py asks for them.
    # Their licences (MIT and BSD) let them be passed on as long as AMD's texts come along: another library here needs its text there (make_test.py looks)
    *[("rocm-10.0/bin/" + f, "rocm-10.0/bin/" + f, ()) for f in ("hipblas.dll", "libhipblaslt.dll", "origami.dll", "rocblas.dll", "rocsolver.dll", "rocblas/library")],
    ("desk:installer/licences-amd", "rocm-10.0/licences", ()), ("desk:installer/LICENCES.txt", "LICENCES.txt", ()),
    # the libraries built into the program and the phone app (installer/libraries.py makes the page)
    ("desk:installer/licences-libraries.txt", "desk/licences-libraries.txt", ()),
    # the small voice (Kokoro 82M, Apache 2.0) with four of its voices, the word lists of misaki (Apache 2.0) and Microsoft's ONNX Runtime (MIT)
    *[("voice/models/" + f, "voice/models/" + f, ()) for f in ("model.onnx", "config.json", "us_gold.json", "us_silver.json", "voices/am_michael.bin", "voices/am_fenrir.bin", "voices/am_puck.bin", "voices/bm_george.bin")],
    *[(ORT + f, ORT + f, ()) for f in ("lib/onnxruntime.dll", "LICENSE", "ThirdPartyNotices.txt")],
    ("desk:installer/licences", "voice/licences", ()),
    # the small model, so that there is an answer before anything was downloaded: LFM3 1.7B by LiquidAI (its licence lets it be passed on with its text), and llama.cpp
    # for the processor alone (MIT). The engine's folder is the one its card names (make_test.py looks)
    *[("models/lfm3-1.7b/" + f, "models/lfm3-1.7b/" + f, ()) for f in ("LFM3-1.7B-QAD-Q4_0.gguf", "LICENSE")],
    ("desk:installer/small/lfm3-1.7b.json", "app/cards/lfm3-1.7b.json", ()), (CPU, CPU, ()), ("desk:installer/small/LICENSE-llama.cpp", CPU + "/LICENSE-llama.cpp", ()),
    ("runtime/python", "runtime/python", ("Doc", "include", "libs", "tcl", "Lib/site-packages", "Lib/test", "Lib/idlelib", "Lib/tkinter", "Lib/ensurepip", "Scripts", "NEWS.txt")),
    ("runtime/node/node.exe", "runtime/node/node.exe", ()), ("runtime/node/LICENSE", "runtime/node/LICENSE", ()), ("runtime/node/node_modules/npm", "runtime/node/node_modules/npm", ("docs", "man")),
    ("runtime/node/npm.cmd", "runtime/node/npm.cmd", ()), ("runtime/node/npx.cmd", "runtime/node/npx.cmd", ()),
    ("runtime/git", "runtime/git", ("tmp", "dev", "unins000.exe", "unins000.dat", "unins000.msg", "ReleaseNotes.html", "usr/share/vim", "mingw64/share/doc", "mingw64/doc", "usr/share/doc", "usr/share/man")),
]
EMPTY = ["app/cards", "app/state", "app/sessions", "app/workspace", "app/logs", "pi/agent", "lab/logs", "models"]
THEIRS = ("pi/node_modules/", "runtime/", "rocm-10.0/", "voice/", "models/", "llama.cpp-cpu-")        # other people's published files: not searched
BADNAME = re.compile(r"(^|/)(auth\.json|server-key.*|creds.*\.env|\.env|id_[a-z0-9_]+|.*\.(pem|pfx|p12|jks|keystore)|.*secret.*|debug-key.*|look\.json|keys\.dat|services\.json|state)$", re.I)
# what only the person who makes the file knows: their name, their other work. One pattern per line in state\private-words.txt, outside git
WORDS = os.path.join(LLM, "state", "private-words.txt")
OWN = [l.strip() for l in open(WORDS, encoding="utf-8") if l.strip() and not l.startswith("#")] if os.path.exists(WORDS) else None
BADTEXT = re.compile("".join(w + "|" for w in OWN or []).encode() + rb"192\.168\.|D:[\\/]+(h1|llm)\b|-----BEGIN [A-Z ]*PRIVATE KEY|\bsk-[A-Za-z0-9_-]{20}|\bhf_[A-Za-z0-9]{20}|\bgh[pousr]_[A-Za-z0-9]{20}|\bAIza[A-Za-z0-9_-]{30}|odrelay1/[\w.:\[\]%-]{1,255}/", re.I)

# (a relay's setup line is odrelay1/address/key/secret. Only the word itself with another text of the program right behind it, as Linux puts them, is none)
# in our own programs, and known: made-up keys and addresses of the built-in tests and the texts of the pages
KNOWN = (b"ghp_Ui7", b"192.168.1.20", b"odrelay1/127.0.0.1/", b"odrelay1/192.0.2.1/")

def hits(b):
    """what BADTEXT finds in a program: as plain text and as Windows' two-byte text"""
    return sorted({m.group(0) for x in (b, b[::2], b[1::2]) for m in BADTEXT.finditer(x) if not x[m.start():m.start() + 24].startswith(KNOWN)})
def die(s): print("STOP:", s); sys.exit(1)
def put(src, dst):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if os.name == "nt": shutil.copyfile(src, dst); return
    # (Linux: a second name stays one, and who may start a file goes along)
    if os.path.islink(src): os.symlink(os.readlink(src), dst); return
    shutil.copyfile(src, dst); os.chmod(dst, 0o755 if os.stat(src).st_mode & 0o100 else 0o644)
def once(git):
    """Git comes with the same file under several names (173 copies, 116 MB). One of each goes in, and beside them the list of the other names: src\\install.rs (names_again) makes those again, as second names of the same file"""
    by = {}
    for r, _, fs in os.walk(git):
        for f in fs:
            p = os.path.join(r, f); n = os.path.getsize(p)
            if n > 4096: by.setdefault((n, hashlib.sha256(open(p, "rb").read()).digest()), []).append(os.path.relpath(p, git).replace("\\", "/"))
    same = sorted(sorted(v) for v in by.values() if len(v) > 1)
    for g in same:
        for f in g[1:]: os.remove(os.path.join(git, f))
    with open(os.path.join(git, "same.json"), "w", encoding="utf-8", newline="\n") as f: json.dump(same, f)
    return same
def source(src):
    """where a listed file lies. OD_PACK: a folder laid out like this one, for what is no longer here: whoever packs may have deleted the small model from their own list"""
    if src.startswith("desk:"): return os.path.join(DESK, src[5:])
    s = os.path.join(LLM, src); more = os.environ.get("OD_PACK")
    return os.path.join(more, src) if more and not os.path.exists(s) else s
def take(what):
    """the listed files into the staged folder, a fresh one"""
    shutil.rmtree(STAGE, ignore_errors=True); os.makedirs(STAGE)
    for src, dst, out in what:
        s = source(src); d = os.path.join(STAGE, dst)
        if os.path.isfile(s): put(s, d); continue
        if not os.path.isdir(s): die("missing: " + s)
        out = {os.path.normcase(os.path.join(s, x)) for x in out}
        for r, ds, fs in os.walk(s):
            ds[:] = [x for x in ds if x != "__pycache__" and os.path.normcase(os.path.join(r, x)) not in out]
            for f in fs:
                p = os.path.join(r, f)
                if os.path.normcase(p) not in out and ".bak" not in f and not f.endswith(".pyc"): put(p, os.path.join(d, os.path.relpath(p, s)))
    for e in EMPTY: os.makedirs(os.path.join(STAGE, e), exist_ok=True)
    json.dump({}, open(os.path.join(STAGE, "lab", "configs.json"), "w"))
    # the 32 problems the test suite uses, picked the way updates.py picks them (same order, so the same 32)
    sys.path[:0] = [os.path.join(DESK, "updates")]; import updates
    diag, n, keep = set(updates.DIAG), {"medium": 0, "hard": 0}, []
    for l in open(os.path.join(LLM, "lab", "lcb", "set-v1.jsonl"), encoding="utf-8"):
        if not l.strip(): continue
        p = json.loads(l); d = p.get("difficulty")
        if str(p["question_id"]) in diag: keep.append(l)
        elif n.get(d, 99) < 12: n[d] += 1; keep.append(l)
    if len(keep) != 32: die("expected 32 test problems, found %d" % len(keep))
    open(os.path.join(STAGE, "lab", "lcb", "set-v1.jsonl"), "w", encoding="utf-8", newline="\n").writelines(keep)
def stage():
    take(TAKE)
    # Microsoft's C++ runtime: beside the program, and for the engines
    vc = sorted(glob.glob(VC))
    if not vc: die("Microsoft's C++ runtime files were not found")
    for f in CRT:
        for to in ("desk", os.path.join("runtime", "vc")): put(os.path.join(vc[-1], f), os.path.join(STAGE, to, f))
    put(os.path.join(SHIP, "release", "vabrik.exe"), os.path.join(STAGE, "desk", "vabrik.exe"))
    # the small program for a terminal (cli): vabrik ask "..."
    put(CLI, os.path.join(STAGE, "bin", "vabrik.exe"))
    print("Git: %d copies are left out" % sum(len(g) - 1 for g in once(os.path.join(STAGE, "runtime", "git"))))
    phone()

APK = os.path.join(DESK, "android", "out", "vabrik-phone.apk")
def apk_version(p):
    """the version the phone app itself names (Android's binary form of its manifest: a list of texts, a list of attribute numbers, then the elements)"""
    b = zipfile.ZipFile(p).read("AndroidManifest.xml"); u2, u4 = (lambda o: struct.unpack_from("<H", b, o)[0]), (lambda o: struct.unpack_from("<I", b, o)[0]); at, texts, ids = 8, [], []
    while at < len(b):
        kind, head, size = u2(at), u2(at + 2), u4(at + 4)
        if kind == 1:                       # the texts, each with its length in front: in two-byte letters, or in UTF-8 (then two lengths)
            for i in range(u4(at + 8)):
                o = at + u4(at + 20) + u4(at + head + 4 * i)
                if u4(at + 16) & 256: o += 2 if b[o] & 128 else 1; n = b[o]; o += 1; texts.append(b[o:o + n].decode("utf-8", "replace"))
                else: texts.append(b[o + 2:o + 2 + 2 * u2(o)].decode("utf-16-le", "replace"))
        elif kind == 0x180: ids = [u4(o) for o in range(at + head, at + size, 4)]
        elif kind == 0x102:                 # the first element is <manifest>; 0x0101021c is versionName
            first, step = at + head + u2(at + head + 8), u2(at + head + 10)
            for o in range(first, first + step * u2(at + head + 12), step):
                if u4(o + 4) < len(ids) and ids[u4(o + 4)] == 0x0101021c: return texts[u4(o + 8)]
            return ""
        if not size: break
        at += size
    return ""
def phone():
    """the phone app, and beside it what the window has to know of it (src\\phone.rs, phone_app). Without it nobody could connect a phone, so then there is no setup file"""
    how = "Build it first: powershell -File android\\build-apk.ps1"
    if not os.path.isfile(APK): die("the phone app is missing (%s). %s" % (APK, how))
    v, want = apk_version(APK), re.search(r'(?m)^version = "([^"]+)"', open(os.path.join(DESK, "android", "Cargo.toml"), encoding="utf-8").read()).group(1)
    if v != want: die("the phone app is version %s, its source %s. %s" % (v or "unknown", want, how))
    to = os.path.join(STAGE, "phone", "vabrik-phone.apk"); put(APK, to)
    with open(to[:-3] + "json", "w", encoding="utf-8", newline="\n") as f: json.dump({"version": v, "bytes": os.path.getsize(to), "sha256": hashlib.sha256(open(to, "rb").read()).hexdigest()}, f)

# not in the small update. The run-times stay as they are with the whole setup file too, and so do the small model and a newer Pi
HEAVY = ("models/", "runtime/python/", "runtime/node/", "runtime/git/", "voice/models/", "voice/runtime/", "rocm-10.0/bin/", "pi/node_modules/", "llama.cpp-cpu-")
HEAVY_TOO = ("pi/package.json", "pi/package-lock.json", "app/cards/lfm3-1.7b.json", "lab/lcb/set-v1.jsonl")
# The oldest Pi this program is tried with (the function checks run on an install that has it). The PC the files are made on brings its own Pi up to date
# by itself, so its version is no measure: with it, an update would turn away everybody whose Pi is one version behind. Raised only when the program needs a newer one
OLDEST_PI = [1, 11, 0]
def update_of(stage):
    """what of the staged folder goes into the small update, and what it asks for on the PC it comes to (src\\install.rs, fits)"""
    has = sorted(os.path.relpath(os.path.join(r, f), stage).replace("\\", "/") for r, _, fs in os.walk(stage) for f in fs)
    small = [f for f in has if not f.startswith(HEAVY) and f not in HEAVY_TOO]
    pi = json.load(open(os.path.join(stage, "pi", "node_modules", "@earendil-works", "pi-coding-agent", "package.json"), encoding="utf-8"))["version"]
    # voices and test problems by their size; of AMD's libraries any will do, as with the whole setup file; the small model is asked for by nothing (who took it away goes on without it)
    files = {f: 0 if f.startswith("rocm-") else os.path.getsize(os.path.join(stage, f)) for f in has if f.startswith(("voice/models/", "voice/runtime/", "rocm-10.0/bin/", "lab/lcb/set-"))}
    return small, {"pi": min(OLDEST_PI, [int(x) for x in re.split("[-+]", pi)[0].split(".")]), "dirs": ["pi/node_modules", "runtime/python", "runtime/node", "runtime/git"], "files": files}

def pack(name, what, size, mark):
    """the setup program with the files behind it. `what`: arguments for tar, in the staged folder"""
    tgz = os.path.join(OUT, "payload.tgz"); exe = open(START, "rb").read()
    if hits(exe): die("in the setup program itself: %s" % ", ".join(h.decode("utf-8", "replace") for h in hits(exe)[:5]))
    subprocess.run(TAR(tgz) + ["-C", STAGE] + what, check=True)
    z = open(tgz, "rb").read(); out = os.path.join(OUT, name)
    with open(out, "wb") as f: f.write(exe + z + hashlib.sha256(z).digest() + struct.pack("<QQ", len(z), size) + mark)
    os.remove(tgz); print("%s  %.0f MB" % (out, os.path.getsize(out) / 1e6))
def pack_update():
    small, needs = update_of(STAGE); size = sum(os.path.getsize(os.path.join(STAGE, f)) for f in small); need, names = os.path.join(STAGE, "update.json"), os.path.join(OUT, "update.txt")
    with open(need, "w", encoding="utf-8") as f: json.dump(needs, f)
    with open(names, "w", encoding="utf-8", newline="\n") as f: f.write("\n".join(small + ["update.json"]) + "\n")
    try: pack("Vabrik-update.exe", ["-T", names], size, b"ODUPDAT1")
    finally: os.remove(need); os.remove(names)          # (the staged folder is the whole setup's)

PROGRAMS = ()          # (Linux: those of our own files that are programs, their names do not say so)
def inspect():
    bad, n, size, longest = [], 0, 0, ""
    for r, _, fs in os.walk(STAGE):
        for f in fs:
            p = os.path.join(r, f); rel = os.path.relpath(p, STAGE).replace("\\", "/"); b = b"" if os.path.islink(p) else open(p, "rb").read(); n += 1; size += len(b); longest = max(longest, rel, key=len)
            ours = not rel.startswith(THEIRS)
            if ours and BADNAME.search(rel): bad.append("name: " + rel)
            if ours and not rel.endswith((".exe", ".dll", ".apk")) and rel not in PROGRAMS:
                m = BADTEXT.search(b)
                if m: bad.append("text %r: %s" % (m.group(0).decode("utf-8", "replace"), rel))
            if ours and (rel.endswith(".exe") or rel in PROGRAMS): bad += ["text %r: %s" % (h.decode("utf-8", "replace"), rel) for h in hits(b)[:5]]
            if rel.endswith(".apk"):
                # (the phone app is built by android\\build-apk.ps1, which leaves this PC's folder names in it: said, not stopped)
                z = zipfile.ZipFile(p); h = [x for i in z.namelist() for x in hits(z.read(i))]
                if h: print("   note: this PC's paths or names are in the phone app: %s" % ", ".join(sorted({x.decode("utf-8", "replace") for x in h})[:5]))
    if len(longest) > 260 - 60 - 2 - len("~od-new\\"): bad.append("path too long: " + longest)
    print("%d files, %.0f MB, longest path %d" % (n, size / 1e6, len(longest)))
    for b in bad: print("  ", b)
    if bad: die("%d thing(s) that must not ship" % len(bad))
    return size
def main():
    if OWN is None: sys.exit("Write %s first: your name and whatever else must never be in the setup file, one word per line. An empty file is fine." % WORDS)
    a = sys.argv[1:]; env = dict(os.environ, RUSTUP_HOME=os.path.join(LLM, "runtime", "rust", "rustup"), CARGO_HOME=os.path.join(LLM, "runtime", "rust", "cargo"))
    # paths of this PC must not be in the program either: the main folder is called "od" in it, for Rust's own file names and (CL is read by Microsoft's compiler)
    # for those of whisper.cpp. A build folder of its own, so that the daily builds stay incremental
    flags = ["--remap-path-prefix=%s=od" % LLM]; env.pop("RUSTFLAGS", None); env.update(CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags), CL="/d1trimfile:%s\\ %s" % (LLM, env.get("CL", "")))
    if "--no-build" not in a:
        subprocess.run([CARGO, "build", "--release", "--offline", "-j", "8", "--target-dir", SHIP], cwd=DESK, env=env, check=True)
        # the setup itself starts on a PC with nothing on it: no voice, C++ runtime built in
        subprocess.run([CARGO, "build", "--release", "--offline", "-j", "8", "--no-default-features", "--target", "x86_64-pc-windows-msvc", "--target-dir", SETUP], cwd=DESK,
                       env=dict(env, OD_SETUP="1", CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags + ["-C", "target-feature=+crt-static"])), check=True)
        # and so does the one for a terminal
        subprocess.run([CARGO, "build", "--release", "--offline", "--target", "x86_64-pc-windows-msvc", "--manifest-path", os.path.join(DESK, "cli", "Cargo.toml")], cwd=DESK,
                       env=dict(env, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags + ["-C", "target-feature=+crt-static"])), check=True)
    # (the programs are looked at right away: what must not ship is said before thousands of files are copied. inspect() looks again at what was packed)
    for p in (os.path.join(SHIP, "release", "vabrik.exe"), os.path.join(SETUP, "x86_64-pc-windows-msvc", "release", "vabrik.exe"), CLI):
        h = hits(open(p, "rb").read())
        if h: die("in the program %s: %s" % (os.path.relpath(p, DESK), ", ".join(x.decode("utf-8", "replace") for x in h[:5])))
    stage(); size = inspect()
    if "--stage-only" in a: return
    if "--update-only" not in a: pack("Vabrik-setup.exe", sorted(os.listdir(STAGE)), size, b"ODSETUP1")
    pack_update()
if __name__ == "__main__": main()
