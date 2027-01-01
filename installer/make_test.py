"""Self-test of make.py, without a build: what stops the setup file, and what has to be in it. A few seconds.

  py -3 -X utf8 installer/make_test.py"""
import glob, io, json, os, re, shutil, sys, tempfile, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import make
bad, n = [], [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:600]))
    if not c: bad.append(name)

# ---- the search for this PC's names, home addresses and keys is as strong as it was (put together here, so that this file is no find itself)
two = lambda b: b"\0".join(bytes([c]) for c in b) + b"\0"
for t in ("192.168." + "0.7", "192.168." + "178.20", "D:\\" + "llm\\models", "d:/" + "h1/x", "ghp_" + "a" * 36, "gho_" + "Zz9" * 8, "sk-" + "proj" * 6, "hf_" + "Ab1" * 8, "AIza" + "x" * 32,
          "-----BEGIN RSA " + "PRIVATE KEY", "odrelay1/" + "relay.example.com:8130/" + "ab" * 32 + "/" + "cd" * 32, "odrelay1/" + "[2001:db8::1]:8130/" + "ab" * 32, "odrelay1/" + "h/x"):
    b = ("some text " + t + " more").encode(); ok("found, also as Windows' two-byte text: " + t[:12] + "…", make.BADTEXT.search(b) and make.hits(b) and make.hits(two(b)), t)
ok("a text that begins like a relay's line and is none is let through", not make.hits(b"odrelay1/" + b"relay: setup prints one line, and/or") and not make.hits(b"odrelay1/" + b"... and"))
ok("the maker's own private words are looked for too", make.OWN is not None and all(make.BADTEXT.search(("a %s b" % w).encode()) for w in make.OWN if w.isidentifier()), make.WORDS)
ok("only four made-up texts are let through", make.KNOWN == (b"ghp_" + b"Ui7", b"192.168." + b"1.20", b"odrelay1/" + b"127.0.0.1/", b"odrelay1/" + b"192.0.2.1/"), make.KNOWN)

# ---- and nothing of ours trips over it: the files that go in as text, and the texts inside the program (its tests that are not built in, and comments, do not count)
found = []
for src, dst, _ in make.TAKE:
    if not src.startswith("desk:"): continue
    p = os.path.join(make.DESK, src[5:])
    for f in [p] if os.path.isfile(p) else [os.path.join(r, x) for r, _, fs in os.walk(p) for x in fs if not x.endswith(".pyc")]:
        found += ["%s: %s" % (os.path.relpath(f, make.DESK), m.group(0)) for m in [make.BADTEXT.search(open(f, "rb").read())] if m]
ok("no such text in the files that go in", not found, found); found = []
for d in ("src", "odlink", "relay"):
    for f in glob.glob(os.path.join(make.DESK, d, "**", "*.rs"), recursive=True):
        if f.endswith(("_test.rs", "_tests.rs")): continue
        t = re.split(r"#\[cfg\(test\)\]\n(?:pub(?:\([a-z]+\))? )?mod \w+ \{", open(f, encoding="utf-8").read())[0]
        found += ["%s:%d: %s" % (os.path.relpath(f, make.DESK), i, h) for i, l in enumerate(t.split("\n"), 1) for h in make.hits(re.sub(r"(^|\s)//.*", "", l).encode())]
ok("nor in the program", not found, found)

# ---- the texts are true for everybody who gets it, and not only on the PC it was made on (the window's own texts, src\\ui, are still to come)
found = []
for f in glob.glob(os.path.join(make.DESK, "src", "*.rs")) + [f for d in ("extensions", "updates", "playbooks") for f in glob.glob(os.path.join(make.DESK, d, "*.*"))]:
    if re.search(r"selftest|_tests?\.", os.path.basename(f)): continue
    t = re.split(r"#\[cfg\(test\)\]\n(?:pub(?:\([a-z]+\))? )?mod \w+ \{", open(f, encoding="utf-8").read())[0]
    found += ["%s:%d: %s" % (os.path.relpath(f, make.DESK), i, m.group(0)) for i, l in enumerate(t.split("\n"), 1) for m in [re.search(r"boun" r"ty|rule 9|\bthe labs\b|\bthe hub\b|qwen mode", re.sub(r"(^|\s)(//|#).*", "", l), re.I)] if m]
ok("no text speaks of one person's work or rules", not found, found)

# ---- whose work comes along: every library of AMD's with its licence text, and one page that says where all the texts are
def staged(p):
    """the file or folder that make.py would put at `p` in the setup file"""
    for src, dst, out in make.TAKE:
        if p == dst or p.startswith(dst + "/"):
            rest = p[len(dst):].strip("/"); s = make.source(src); s = os.path.join(s, rest) if rest else s
            if os.path.exists(s) and not any(rest == x or rest.startswith(x + "/") for x in out): return s
page = staged("rocm-10.0/licences/README.txt"); rows = {}
for l in open(page, encoding="utf-8").read().split("\n") if page else []:
    m = re.match(r"  bin\\(\S+)\s", l)
    if m: rows[m.group(1).replace("\\", "/")] = re.findall(r"\b[\w-]+\.txt\b", l)
libs = [dst[len("rocm-10.0/bin/"):] for _, dst, _ in make.TAKE if dst.startswith("rocm-10.0/bin/")]
ok("every library of AMD's is named with its licence", libs and sorted(libs) == sorted(rows) and all(rows.values()), (libs, rows))
def text(f): p = staged("rocm-10.0/licences/" + f); return open(p, encoding="utf-8").read() if p else ""
no = [f for f in {f for v in rows.values() for f in v} if not (len(text(f)) > 900 and "Advanced Micro Devices, Inc." in text(f) and re.search("without modification|without restriction", text(f)) and "AS IS" in text(f))]
ok("and each of these texts comes along, whole", rows and not no, no)
page = staged("LICENCES.txt"); paths = re.findall(r"\s((?:[\w.-]+\\)+[\w.-]+)", open(page, encoding="utf-8").read()) if page else []
ok("the page about licences names only what is there", len(paths) == 9 and all(staged(p.replace("\\", "/")) for p in paths), [p for p in paths if not staged(p.replace("\\", "/"))] or paths)

# the libraries that are built in: each one of this very build is on the page, with its version (it was made anew after a library came)
import libraries
page = staged("desk/licences-libraries.txt"); t = open(page, encoding="utf-8").read() if page else ""; have = set(re.findall(r"^  (\S+) +(\S+) ", t, re.M)); want = set(libraries.crates())
ok("every library that is built in is named with its licence, and the texts are there", len(want) > 300 and not want - have and t.count("\nPermission is hereby granted") > 80 and "END OF TERMS AND CONDITIONS" in t, sorted(want - have)[:9])

# ---- the phone app: no setup file without it, nor with an old one; and the window is told which it is. (test-manifest.bin: what android\\pack writes, version 0.5.0)
R = tempfile.mkdtemp(prefix="maketest-"); real = make.DESK, make.APK, make.STAGE
make.DESK, make.APK, make.STAGE = R, os.path.join(R, "android", "out", "vabrik-phone.apk"), os.path.join(R, "stage"); os.makedirs(os.path.dirname(make.APK))
def cargo(v): open(os.path.join(R, "android", "Cargo.toml"), "w").write('[package]\nname = "x"\nversion = "%s"\n\n[dependencies]\ny = "9.9.9"\n' % v)
def tried():
    """what stops it, or None"""
    said, was = io.StringIO(), sys.stdout; sys.stdout = said
    try: make.phone(); return None
    except SystemExit as e: return said.getvalue() if e.code else "it stopped without saying so"
    finally: sys.stdout = was
cargo("0.5.0"); w = tried(); ok("without the phone app there is no setup file, and it says how to make it", w and "phone app is missing" in w and "build-apk.ps1" in w and not os.path.exists(make.STAGE), w)
with zipfile.ZipFile(make.APK, "w") as z: z.write(os.path.join(HERE, "test-manifest.bin"), "AndroidManifest.xml")
w = tried(); d = os.path.join(R, "stage", "phone"); j = json.load(open(os.path.join(d, "vabrik-phone.json"))) if not w else {}
ok("with it, it goes in, and beside it its version", w is None and sorted(os.listdir(d)) == ["vabrik-phone.apk", "vabrik-phone.json"] and j["version"] == "0.5.0" and j["bytes"] == os.path.getsize(make.APK) and len(j["sha256"]) == 64, (w, j))
cargo("0.6.0"); w = tried(); ok("an app older than its source stops it too", w and "0.5.0" in w and "0.6.0" in w, w)
with zipfile.ZipFile(make.APK, "w") as z: z.writestr("AndroidManifest.xml", b"\3\0\x08\0\x08\0\0\0")
w = tried(); ok("and one that names no version", w and "unknown" in w, w); make.DESK, make.APK, make.STAGE = real; shutil.rmtree(R)
s = open(os.path.join(HERE, "make.py"), encoding="utf-8").read(); ok("make.py asks for it each time", re.search(r"\n    phone\(\)\n", s[s.index("def stage"):s.index("def inspect")]))

# ---- Git's files that are there under several names go in once, with the list of the other names
R = tempfile.mkdtemp(prefix="maketest-"); big = lambda c: c * 5000
for f, t in {"bin/b.exe": big("x"), "bin/a.exe": big("x"), "libexec/c.exe": big("x"), "bin/other.exe": big("y"), "s1.txt": "z", "s2.txt": "z"}.items():
    os.makedirs(os.path.dirname(os.path.join(R, f)) or R, exist_ok=True); open(os.path.join(R, f), "w").write(t)
same = make.once(R); there = sorted(os.path.relpath(os.path.join(r, f), R).replace("\\", "/") for r, _, fs in os.walk(R) for f in fs)
ok("a file that Git has under several names goes in once, with a list of the others; small ones as they are", same == [["bin/a.exe", "bin/b.exe", "libexec/c.exe"]] and there == ["bin/a.exe", "bin/other.exe", "s1.txt", "s2.txt", "same.json"] and json.load(open(os.path.join(R, "same.json"))) == same, (same, there)); shutil.rmtree(R)

# ---- the small update: each file of the setup is in it, or asked for on the PC it comes to, or one of those that a setup never exchanges there
R = tempfile.mkdtemp(prefix="maketest-")
for f, t in {"desk/vabrik.exe": "x", "bin/vabrik.exe": "x", "desk/extensions/a.mjs": "x", "llmroot.py": "x", "app/extensions/approve.ts": "x", make.CPU + "/llama-server.exe": "x",
             "pi/package.json": "{}", "pi/package-lock.json": "{}", "pi/extensions/loopguard-core.ts": "x", "pi/node_modules/@earendil-works/pi-coding-agent/package.json": '{"version": "1.10.3-beta.2"}', "lab/lcb/set-v1.jsonl": "problems", "lab/qlab.py": "x",
             make.ORT + "lib/onnxruntime.dll": "x", "voice/licences/a.txt": "x", "rocm-10.0/bin/hipblas.dll": "x", "rocm-10.0/bin/rocblas/library/k.dat": "x", "rocm-10.0/licences/README.txt": "x", "runtime/python/python.exe": "x",
             "runtime/node/node.exe": "x", "runtime/git/cmd/git.exe": "x", "runtime/vc/msvcp140.dll": "x", "phone/vabrik-phone.apk": "x", "LICENCES.txt": "x"}.items():
    os.makedirs(os.path.dirname(os.path.join(R, f)), exist_ok=True); open(os.path.join(R, f), "w").write(t)
small, needs = make.update_of(R)
open(os.path.join(R, "pi/node_modules/@earendil-works/pi-coding-agent/package.json"), "w").write('{"version": "99.0.0"}'); newer = make.update_of(R)[1]["pi"]; shutil.rmtree(R)
ok("a newer Pi on the PC the files are made on is not asked of the others", newer == make.OLDEST_PI, newer)
ok("the small update holds the program's own files", small == sorted(["LICENCES.txt", "app/extensions/approve.ts", "bin/vabrik.exe", "desk/extensions/a.mjs", "desk/vabrik.exe", "lab/qlab.py", "llmroot.py", "phone/vabrik-phone.apk", "pi/extensions/loopguard-core.ts",
   "rocm-10.0/licences/README.txt", "runtime/vc/msvcp140.dll", "voice/licences/a.txt"]), small)
ok("and asks for what it leaves out: test problems by size, libraries by name, the run-times, and Pi in a version it is tried with", needs == {"pi": [1, 10, 3], "dirs": ["pi/node_modules", "runtime/python", "runtime/node", "runtime/git"],
   "files": {"lab/lcb/set-v1.jsonl": 8, make.ORT + "lib/onnxruntime.dll": 1, "rocm-10.0/bin/hipblas.dll": 0, "rocm-10.0/bin/rocblas/library/k.dat": 0}}, needs)
s0 = open(os.path.join(HERE, "make.py"), encoding="utf-8").read()          # (the test problems are written by stage() itself)
left = {t[1] + "/" for t in make.TAKE if (t[1] + "/").startswith(make.HEAVY)} | {t[1] for t in make.TAKE if t[1].startswith(make.HEAVY) or t[1] in make.HEAVY_TOO}
ok("what is heavy is still named as make.py stages it", all(any(x.startswith(h) for x in left) for h in make.HEAVY) and all(f in left for f in make.HEAVY_TOO if f != "lab/lcb/set-v1.jsonl") and '"set-v1.jsonl"), "w"' in s0, left)

# ---- a removal knows everything that a setup brings (src\\remove.rs, PARTS); only projects in the workspace are nobody's but the user's
s = open(os.path.join(make.DESK, "src", "remove.rs"), encoding="utf-8").read(); parts = re.findall(r'\("([^"]+)", (\w+)\)', s[s.index("const PARTS"):s.index("fn of(")])
def whose(p): return max(((len(k), v) for k, v in parts if (p.startswith(k[:-1]) if k[-1] == "*" else p == k or p.startswith(k + "/"))), default=(0, ""))[1]
brings = {t[1].lower() for t in make.TAKE} | {e.lower() for e in make.EMPTY} | {"phone/vabrik-phone.apk"}; no = sorted(p for p in brings if not p.startswith("desk/") and p not in ("llmroot.py", "app/workspace") and not whose(p))
ok("a removal knows everything the setup file brings", len(parts) > 25 and not no and not whose("app/workspace/x") and whose("app/state/nodes/identity.json") == "SignIns", no)

# ---- the built program itself, where there is one: the compiler can put halves together that the source keeps apart
exe = os.path.join(make.DESK, "target", "release", "vabrik.exe")
keys = [h for h in make.hits(open(exe, "rb").read()) if re.match(rb"-----BEGIN|gh[a-z]_|sk-|hf_|AIza|odrelay1", h, re.I)] if os.path.isfile(exe) else []
ok("no text shaped like a key in the built program" + ("" if os.path.isfile(exe) else " (none is built here)"), not keys, keys)

# ---- the small model is fetched later (updates\\parts.py): its card names the engine that comes along and the file that is fetched, and nothing of another PC
sys.path.insert(0, os.path.join(make.DESK, "updates")); import parts
c = json.load(open(staged("desk/updates/small/lfm3-1.7b.json") or os.devnull, encoding="utf-8")) if staged("desk/updates/small/lfm3-1.7b.json") else {}; sv = c.get("server") or {}
ok("the small model's engine comes along with its licence, and its card names that engine and the file that is fetched", c.get("packed") is True and c.get("device") == "cpu" and c.get("id") == parts.CARD == "lfm3-1.7b" and all(staged(p) for p in (sv["build"] + "/llama-server.exe", sv["build"] + "/LICENSE-llama.cpp", "desk/updates/parts.py")) and sv["model"].replace("\\", "/") in [f[0] for f in parts.FILES], c)
heavy = [t[1] for t in make.TAKE if t[1].startswith(("models/", "voice/models", "app/cards/"))]
ok("no model and no voice is in the setup file: they are fetched when somebody wants them", not heavy, heavy)
ok("each part that is fetched is named by its checksum and lies on Vabrik's own page", all(re.fullmatch(r"[0-9a-f]{64}", f[2]) and f[3] > 0 and f[1].startswith("https://github.com/avim2/Vabrik/releases/download/parts-1/") for f in parts.FILES))
got = {os.path.basename(p).lower() for d in [os.path.join(make.LLM, make.CPU)] for p in os.listdir(d)}
ok("its engine is the one for the processor alone", {"ggml-cpu-x64.dll", "ggml-cpu-haswell.dll", "libomp.dll", "license-llvm-openmp"} <= got and not [f for f in got if re.search("cuda|hip|vulkan|rocm|amd", f)], got)

# ---- Linux: what a program asks of the system's libraries, as readelf names it (last: that packer takes make.py's lists for its own)
import make_linux
line = "  0x00b0:   Name: %s  Flags: %s  Version: 9\n"
ok("what starts on Ubuntu 22.04 is let through", not make_linux.too_new("".join(line % x for x in (("GLIBC_2.34", "none"), ("GLIBC_2.2.5", "none"), ("GLIBC_2.39", "WEAK"), ("GLIBCXX_3.4.30", "none"), ("GCC_3.0", "none")))))
ok("and what asks for a newer Linux is not", make_linux.too_new("".join(line % x for x in (("GLIBC_2.43", "none"), ("GLIBC_2.39", "none"), ("GLIBC_2.39", "WEAK"), ("GLIBCXX_3.4.31", "none")))) == ["GLIBCXX_3.4.31", "GLIBC_2.39", "GLIBC_2.43"])

print("ALL PASS (%d)" % n[0] if not bad else "%d FAILED of %d" % (len(bad), n[0])); sys.exit(bool(bad))
