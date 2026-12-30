"""The game kit for Godot: an optional extra that nobody gets without asking for it. Godot itself, and Blood, a compiled language in which a model writes
the parts of a game where very much goes on (measured: about eleven times faster than Godot's own language with 4,000 moving things).
Called by updates.py (`gamekit`, `gamekit-get`, `gamekit-stop`, `gamekit-drop`), which owns the state and the downloads. Four files, each named with its
SHA-256; they go into runtime\\godot-kit and nowhere else, nothing is installed for the whole PC, and deleting takes all of it away again.
Blood also needs Microsoft's C++ build tools, which only the owner can put on a PC (ui\\kitui.rs has the button). Windows only: it was never tried elsewhere.
The kit's own files are in gamekit\\ (KIT.md says where they come from); installer\\gamekit.py packs them."""
import sysdep
import glob, hashlib, json, lzma, os, re, shutil, struct, subprocess, time, zipfile

VERSION = 1                 # of the packed kit: a newer Vabrik may name a newer one, and then "Get it" stands there again
# id, what it is, address, SHA-256, size, folder in the kit, what has to be there
PARTS = [
    ("godot", "Godot 4.8", "https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_win64.exe.zip",
     "a7e86c1dcbf8a1846f5f26c3d35a2bdd222459b5fc74c52f13f4422941e38001", 70001334, ".toolchain/godot-4.8", ["Godot_v4.8-stable_win64_console.exe", "Godot_v4.8-stable_win64.exe"]),
    ("blood", "Blood 0.0.25", "https://github.com/anomalyco/blood/releases/download/v0.0.25/blood-0.0.25-windows-x86_64.zip",
     "5a1b0c39c73243f5371d05e60f9f9880255f1d8e3b5069a86c4c77f4bf81b914", 123827721, ".toolchain/blood-0.0.25", ["bin/blood.exe"]),
    ("clang", "Clang 18.1.8", "https://github.com/llvm/llvm-project/releases/download/llvmorg-18.1.8/LLVM-18.1.8-win64.exe",
     "94af030060d88cc17e9f00ef1663ebdc1126b35e16bebdfa1e807984b70abd8f", 374335885, ".toolchain/clang-18.1.8", ["bin/clang.exe", "bin/lld-link.exe"]),
    # (packed by installer\gamekit.py, which writes its checksum and size here)
    ("kit", "the kit itself", "https://github.com/avim2/Vabrik/releases/download/v0.2.6/vabrik-game-kit-1.zip",
     "1e877e4812e026808362a5edd7f1d348bd506cdec8baca5aabd2bfe3d6ee2bc3", 921399, "", ["bgd.cmd", "godot.cmd", "docs/guide.md", "tool/bgd/cli.py"])]
DISK = 700 * 10 ** 6        # what lies on the drive afterwards


def parts(U):
    """(tests put small made-up files in the place of the real ones)"""
    t = os.environ.get("UPD_GAMEKIT") if U.TEST else None
    if not t: return PARTS if sysdep.NT else []
    return [tuple(x) for x in json.loads(t)]
def home(U): return os.path.join(U.LLM, "runtime", "godot-kit")
def mark(U): return U.rd(os.path.join(home(U), "kit.json"), {})
def there(U, p): return mark(U).get(p[0]) == p[3] and all(os.path.isfile(os.path.join(home(U), *p[5].split("/"), *n.split("/"))) for n in p[6])
def left(U): return [p for p in parts(U) if not there(U, p)]
def cpp():
    """are Microsoft's C++ build tools here, with a Windows SDK? "" or what is missing. Looked for in the places where the kit looks (tool\\bgd\\tools.py)"""
    if not sysdep.NT: return "the C++ build tools"
    fake = os.environ.get("UPD_CPP")
    if fake is not None: return fake
    w = os.path.join(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"), "Microsoft Visual Studio", "Installer", "vswhere.exe"); vc = False
    if os.path.isfile(w):
        try: r = subprocess.run([w, "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"], capture_output=True, text=True, errors="replace", timeout=30, creationflags=sysdep.NOWIN, stdin=subprocess.DEVNULL)
        except (OSError, subprocess.TimeoutExpired): r = None
        vc = bool(r) and any(glob.glob(os.path.join(glob.escape(l.strip()), "VC", "Tools", "MSVC", "*", "lib", "x64")) for l in r.stdout.splitlines() if l.strip())
    if not vc: return "the C++ build tools"
    import winreg
    for v in (winreg.KEY_WOW64_32KEY, winreg.KEY_WOW64_64KEY):
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows Kits\Installed Roots", 0, winreg.KEY_READ | v) as k: root = winreg.QueryValueEx(k, "KitsRoot10")[0]
        except OSError: continue
        if glob.glob(os.path.join(glob.escape(root), "Lib", "10.*", "um", "x64", "kernel32.lib")): return ""
    return "the Windows SDK"
def show(U):
    G = U.st().setdefault("gamekit", {}); l = left(U); ps = parts(U)
    G.update(offered=bool(ps), have=bool(ps) and not l, size=sum(p[4] for p in ps), left=sum(p[4] for p in l), disk=DISK, needs=cpp() if ps else "", version=VERSION); U.save()


# ---------------------------------------------------------------- unpacking
def out(n): return n.startswith(("/", "\\")) or ".." in re.split(r"[\\/]", n) or ":" in n
def unzip(U, z, to):
    with zipfile.ZipFile(z) as f:
        if any(map(out, f.namelist())): raise U.Fail("an archive of the game kit has a path that leaves its folder")
        f.extractall(to)
    sub = os.listdir(to)
    if len(sub) == 1 and os.path.isdir(os.path.join(to, sub[0])):          # (one folder that holds all of it falls away)
        top = os.path.join(to, sub[0])
        if os.path.exists(os.path.join(top, sub[0])): os.rename(top, top + ".top"); top += ".top"
        for n in os.listdir(top): os.rename(os.path.join(top, n), os.path.join(to, n))
        os.rmdir(top)
def carve(U, exe, table, to):
    """the few files that Blood needs out of LLVM's installer for Windows, which is never started: it would ask for administrator rights and put 2 GB on the PC.
    It is one long LZMA stream (NSIS); `table` has the place of each file in it, true for this one installer, whose checksum was looked at before"""
    with open(exe, "rb") as f:
        head = f.read(1 << 20); i = head.find(b"\xef\xbe\xad\xdeNullsoftInst") - 4
        if i < 0: raise U.Fail("Clang's file is not what it should be")
        f.seek(i + 28); p = f.read(5)
        if len(p) < 5 or p[0] >= 225: raise U.Fail("Clang's file is not what it should be")
        z = lzma.LZMADecompressor(lzma.FORMAT_RAW, filters=[{"id": lzma.FILTER_LZMA1, "lc": p[0] % 9, "lp": p[0] // 9 % 5, "pb": p[0] // 45, "dict_size": max(4096, struct.unpack("<I", p[1:5])[0])}])
        todo = sorted(table, key=lambda x: x[1]); end = todo[-1][1] + todo[-1][2]; pos = 0; o = None; last = 0
        while todo:
            c = f.read(1 << 20)
            if not c: raise U.Fail("Clang's file ended too early")
            b = z.decompress(c); a = 0
            while todo:
                n, at, size = todo[0]
                if o is None:
                    if at >= pos + len(b): break
                    if out(n): raise U.Fail("the list of Clang's files has a path that leaves its folder")
                    q = os.path.join(to, *n.split("/")); os.makedirs(os.path.dirname(q), exist_ok=True); o = open(q, "wb"); a = at - pos
                k = min(len(b) - a, size - o.tell()); o.write(b[a:a + k]); a += k
                if o.tell() < size: a = 0; break
                o.close(); o = None; todo.pop(0)
            pos += len(b)
            if time.time() - last > 1: last = time.time(); U.say("progress", text="Unpacking Clang", pct=round(100 * min(1, pos / end)))
def put(U, p, z):
    """one part, from its file into the kit. It appears only when all of it is there"""
    H = home(U); tmp = os.path.join(H, ".toolchain", "new-" + p[0]); shutil.rmtree(tmp, ignore_errors=True); os.makedirs(tmp)
    if p[0] == "clang":
        try: table = json.load(open(os.path.join(H, "tool", "clang.json"), encoding="utf-8"))
        except (OSError, ValueError): raise U.Fail("the kit has no list of Clang's files")
        carve(U, z, table, tmp)
    else: U.say("progress", text="Unpacking %s" % p[1], pct=None); unzip(U, z, tmp)
    miss = [n for n in p[6] if not os.path.isfile(os.path.join(tmp, *n.split("/")))]
    if miss: raise U.Fail("%s is not what it should be (no %s)" % (p[1], miss[0]))
    if p[0] == "godot": open(os.path.join(tmp, "_sc_"), "a").close()          # this Godot keeps its settings in its own folder, not in the owner's
    if p[0] == "blood": crt(U, os.path.join(tmp, "bin"))
    to = os.path.join(H, *p[5].split("/")) if p[5] else H
    for a, b in [(tmp, to)] if p[5] else [(os.path.join(tmp, n), os.path.join(to, n)) for n in os.listdir(tmp)]: move(U, a, b)
    shutil.rmtree(tmp, ignore_errors=True); m = mark(U); m[p[0]] = p[3]; U.wr(os.path.join(H, "kit.json"), m)
def move(U, a, b):
    for i in range(20):
        try:
            if os.path.isdir(b): shutil.rmtree(b)
            elif os.path.exists(b): os.remove(b)
            os.rename(a, b); return
        except OSError:          # (a virus scanner looks at new files; or a game is running)
            if i == 19: raise U.Fail("a file of the game kit is in use. Close the game and Godot, and try again")
            time.sleep(0.02 if U.TEST else 0.5)
def crt(U, to):
    """a library of Microsoft's compiler that a new Windows does not have; Vabrik brings it for its engines"""
    n = "vcruntime140.dll"
    if os.path.exists(os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", n)): return
    for d in (os.path.join(U.LLM, "runtime", "vc"), os.path.join(U.LLM, "runtime", "python")):
        if os.path.exists(os.path.join(d, n)): shutil.copy(os.path.join(d, n), to); return


# ---------------------------------------------------------------- what the owner asked for
def trial(U):
    """a small game is made, built and started without a window: only then is the kit called ready. "" or what went wrong"""
    if U.TEST: return os.environ.get("UPD_GAMEKIT_TRIAL", "")
    U.say("progress", text="Building a small test game", pct=None); H = home(U); g = os.path.join(H, ".toolchain", "tmp", "test game"); shutil.rmtree(g, ignore_errors=True)
    def run(*a):
        try: r = subprocess.run([os.path.join(U.LLM, "runtime", "python", "python.exe"), "-X", "utf8", os.path.join(H, "tool", "bgd"), *a], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace", timeout=300, creationflags=sysdep.NOWIN)
        except subprocess.TimeoutExpired: return 1, "it took more than five minutes"
        except OSError as e: return 1, str(e)
        return r.returncode, r.stdout
    c, t = run("new", g)
    if not c: c, t = run("run", g, "--no-build", "--", "--headless", "--quit-after", "20"); c = c or "Hello from Blood!" not in t or "ERROR" in t
    shutil.rmtree(g, ignore_errors=True)
    if c: U.log("the test game: " + t[-1500:])
    return (next((l.strip() for l in reversed(t.splitlines()) if l.strip()), "no reason given")[:200] if c else "")
def get(U):
    G = U.st().setdefault("gamekit", {}); G.update(want=True, why=""); U.save(); ps = left(U)
    if not parts(U): raise U.Fail("the game kit is for Windows only")
    free = U.free_gb(U.LLM) * U.GB
    if ps and free < sum(p[4] for p in ps) + 2 * DISK and not U.TEST: raise U.Fail("it needs about %.1f GB free on the drive, and %.1f GB are" % ((sum(p[4] for p in ps) + 2 * DISK) / U.GB, free / U.GB))
    for p in sorted(ps, key=lambda p: p[0] != "kit"):          # (the kit first: it says where Clang's files stand)
        z = os.path.join(U.STATE, "dl", p[2].rsplit("/", 1)[-1]); U.fetch(p[2], z, p[3], p[4], p[1], True); put(U, p, z)
        try: os.remove(z)
        except OSError: pass
    if cpp(): G["tried"] = False
    else:
        bad = trial(U); G["tried"] = not bad
        if bad: raise U.Fail("the kit is here, but its test game did not work: %s" % bad)
    U.note("kit", "The game kit for Godot is here.")
def drop(U):
    H = home(U)
    if not os.path.isdir(H): return
    old = H + ".old"; shutil.rmtree(old, ignore_errors=True)
    try: os.rename(H, old)
    except OSError: raise U.Fail("a file of the game kit is in use. Close the game and Godot, and try again")
    shutil.rmtree(old, ignore_errors=True); U.st().setdefault("gamekit", {}).update(want=False, why="", tried=False); U.note("kit", "The game kit for Godot was deleted.")
def act(U, cmd, a):
    G = U.st().setdefault("gamekit", {})
    if cmd == "gamekit": show(U); return
    if cmd == "gamekit-stop": G.update(want=False, why=""); show(U); return
    if cmd == "gamekit-drop": drop(U); show(U); return
    try: get(U); G["want"] = False
    except (U.Fail, U.Wait) as e: G["why"] = str(e); raise
    except (OSError, lzma.LZMAError, zipfile.BadZipFile) as e: G["why"] = "it could not be unpacked (%s)" % repr(e)[:120]; raise U.Fail(G["why"])
    finally: show(U)
