"""What this PC is, which engine it can run, and how big a model fits. No numbers for one particular PC live anywhere else.

    hw.py            print the scan as JSON
    scan()           graphics cards, memory, processor, disk
    engines(pc)      the engines that can run here, best first
    room(pc, kind)   the largest model file that fits whole on the card, and split between card and memory

The four engines are all llama.cpp, from ggml-org's own releases: CUDA (NVIDIA), ROCm (AMD), Vulkan (any graphics card) and the
processor alone. An owner can choose another one that runs here than the first of the list."""
import ctypes, json, os, re, shutil, subprocess, sys
NOWIN = 0x08000000
GIB = 1 << 30

# The one table of engine kinds: another kind is another row here (and its line in engines(), which says on what PC it runs).
#   short    what the owner reads beside a model        name   the same on the setup page       dir   its folders, followed by b<number>
#   zip      its archive on the release page            extra  a second archive (NVIDIA's run-time files come apart)
#   device   what it calls a graphics card in options   env    names of settings only this kind reads
KINDS = {
    "cuda": {"short": "NVIDIA CUDA", "device": "CUDA", "env": r"GGML_CUDA_|CUDA_", "name": "CUDA (NVIDIA)", "dir": "llama.cpp-cuda-", "zip": r"^llama-b(\d+)-bin-win-cuda-([\d.]+)-x64\.zip$", "extra": r"^cudart-llama-bin-win-cuda-%s-x64\.zip$"},
    # (built from the CUDA source, so it reads those settings too)
    "rocm": {"short": "AMD ROCm", "device": "ROCm", "env": r"GGML_CUDA_|GGML_HIP_|HIP_|HSA_|ROCR_", "name": "ROCm (AMD)", "dir": "llama.cpp-rocm-", "zip": r"^llama-b(\d+)-bin-win-rocm-([\d.]+)-x64\.zip$"},
    "vulkan": {"short": "Vulkan", "device": "Vulkan", "env": r"GGML_VK_|VK_", "name": "Vulkan (any graphics card)", "dir": "llama.cpp-vulkan-", "zip": r"^llama-b(\d+)-bin-win-vulkan-()x64\.zip$"},
    "cpu": {"short": "Processor only", "device": "", "env": "", "name": "Processor only", "dir": "llama.cpp-cpu-", "zip": r"^llama-b(\d+)-bin-win-cpu-()x64\.zip$"},
}
# a folder name of an engine: nothing else is ever started or put on a card (so no "..", no drive, no other folder)
ANY_DIR = re.compile(r"^(%s)b([0-9]+)\Z" % "|".join(re.escape(v["dir"]) for v in KINDS.values()))
def kind_of(build):
    m = ANY_DIR.match(build or ""); return next(k for k, v in KINDS.items() if v["dir"] == m.group(1)) if m else None
def tag_of(build):
    m = ANY_DIR.match(build or ""); return int(m.group(2)) if m else 0
def plain(build):
    """a folder directly inside the app's folder: what a card may name (an engine the owner built may have a name of its own)"""
    return bool(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", build or ""))
def words(build):
    """an engine folder in the owner's words"""
    k = kind_of(build); return "%s, b%d" % (KINDS[k]["short"], tag_of(build)) if k else "an engine of your own (%s)" % build if build else "no engine"
def foreign(k, text, field):
    """does `text` name something only other kinds than `k` know? field: "env" (a setting's name) or "device" (an option's value)"""
    f = (lambda v: re.match(v["env"], text)) if field == "env" else (lambda v: re.search(r"\b%s[0-9]+\b" % v["device"], text))
    return not (KINDS[k][field] and f(KINDS[k])) and any(v[field] and f(v) for v in KINDS.values())
def zip_for(kind, name, cuda=None):
    """(build number, runtime version) if `name` is the archive of this engine for this PC"""
    m = re.match(KINDS[kind]["zip"], name)
    if not m or (kind == "cuda" and cuda and m.group(2).split(".")[0] != cuda): return None
    return int(m.group(1)), m.group(2)

# AMD cards this was tried for: the RX 7000 family, whose maths libraries come along (rocm-10.0). Other AMD cards go through Vulkan.
ROCM = re.compile(r"RX\s*7[6-9]\d\d|Radeon\s*(PRO\s*)?W7[5-9]00|Radeon\s*7[468]0M", re.I)
# what AMD's engine needs and its own archive does not bring: these files (from the import tables of ggml-hip.dll b13614 and of ROCm 10.0) and, beside
# rocblas.dll, the kernels for the card. Without the kernels the engine still lists the card and then dies while it loads a model
ROCM_DLLS = ("hipblas.dll", "rocblas.dll", "rocsolver.dll", "libhipblaslt.dll", "origami.dll")
ROCM_CHIPS = ("gfx1100", "gfx1101", "gfx1102", "gfx1103")          # the chips of the cards in ROCM. All are asked for: the name of a card does not say which it has (RX 7700 XT and 7700S differ)
def rocm_missing(llm):
    """what is missing of AMD's maths libraries. Windows would look for them in the engine's own folder, in rocm-<version>\\bin beside the engines (put on
    PATH for our server) and on PATH. Nothing missing: AMD's engine can run here"""
    own = sorted((d for d in os.listdir(llm) if kind_of(d) == "rocm"), key=tag_of)[-1:]
    look = [os.path.join(llm, d) for d in own] + path_dirs(llm, "llama.cpp-rocm-b0") + [d.strip('" ') for d in os.environ.get("PATH", "").split(os.pathsep)]
    at = {n: next((d for d in look if d and os.path.isfile(os.path.join(d, n))), None) for n in ROCM_DLLS}; miss = [n for n in ROCM_DLLS if not at[n]]
    if at["rocblas.dll"]:
        lib = os.path.join(at["rocblas.dll"], "rocblas", "library"); have = os.listdir(lib) if os.path.isdir(lib) else []
        if not all(any(f.startswith("TensileLibrary") and c in f for f in have) for c in ROCM_CHIPS): miss.append("rocblas\\library for RX 7000 cards")
    return miss


def sh(args, timeout=30):
    try: return subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout, creationflags=NOWIN).stdout
    except (OSError, subprocess.TimeoutExpired): return ""

CLASS = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
def reg_cards():
    """name, hardware id, real memory size and driver of every display driver entry (the size WMI gives stops at 4 GB)"""
    import winreg as W
    out = []
    try: k = W.OpenKey(W.HKEY_LOCAL_MACHINE, CLASS)
    except OSError: return out
    for i in range(64):
        try: n = W.EnumKey(k, i)
        except OSError: break
        if not re.fullmatch(r"\d{4}", n): continue
        try: s = W.OpenKey(k, n)
        except OSError: continue
        def g(name):
            try: v = W.QueryValueEx(s, name)[0]
            except OSError: return None
            return int.from_bytes(v, "little") if isinstance(v, bytes) else v
        out.append({"key": n, "name": g("DriverDesc") or "", "id": (g("MatchingDeviceId") or "").upper(), "bytes": g("HardwareInformation.qwMemorySize") or g("HardwareInformation.MemorySize") or 0, "driver": g("DriverVersion") or ""})
    return out
def present():
    """the display cards plugged in right now, straight from Windows' device list: works where WMI is broken or not allowed"""
    import winreg as W
    out = []
    try:
        cm = ctypes.windll.cfgmgr32; n = ctypes.c_ulong(); want = 0x300            # of this class, and really there
        if cm.CM_Get_Device_ID_List_SizeW(ctypes.byref(n), CLASS[-38:], want) or n.value < 2: return out
        b = ctypes.create_unicode_buffer(n.value)
        if cm.CM_Get_Device_ID_ListW(CLASS[-38:], b, n.value, want): return out
    except (OSError, AttributeError): return out
    for pnp in filter(None, b[:].split("\0")):
        if not pnp.upper().startswith("PCI\\"): continue                    # remote-desktop and virtual displays
        try: drv = W.QueryValueEx(W.OpenKey(W.HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Enum\\" + pnp), "Driver")[0]
        except OSError: drv = ""
        r = next((x for x in reg_cards() if x["key"] == drv[-4:]), {}) if drv else {}
        out.append({"name": r.get("name") or "", "pnp": pnp.upper(), "bytes": r.get("bytes") or 0, "driver": r.get("driver") or ""})
    return out
def processor():
    """name and real cores, without WMI"""
    import winreg as W
    try: name = W.QueryValueEx(W.OpenKey(W.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"), "ProcessorNameString")[0]
    except OSError: name = ""
    n = ctypes.c_ulong(); f = ctypes.windll.kernel32.GetLogicalProcessorInformation; f(None, ctypes.byref(n)); b = ctypes.create_string_buffer(n.value or 1); cores = 0
    if f(b, ctypes.byref(n)): cores = sum(int.from_bytes(b.raw[i + 8:i + 12], "little") == 0 for i in range(0, n.value, 32))     # one 32-byte record each; kind 0 is a core
    return name, cores
def vendor(pnp, name):
    m = re.search(r"VEN_([0-9A-F]{4})", (pnp or "").upper()); v = {"10DE": "nvidia", "1002": "amd", "1022": "amd", "8086": "intel"}.get(m.group(1) if m else "")
    if v: return v
    n = name.lower(); return "nvidia" if "nvidia" in n or "geforce" in n else "amd" if "amd" in n or "radeon" in n else "intel" if "intel" in n else "other"

def nvidia():
    """NVIDIA's own tool, which comes with the driver"""
    exe = shutil.which("nvidia-smi") or os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "nvidia-smi.exe")
    if not os.path.exists(exe): return []
    out = []
    for l in sh([exe, "--query-gpu=name,memory.total,driver_version,compute_cap", "--format=csv,noheader,nounits"]).splitlines():
        p = [x.strip() for x in l.split(",")]
        if len(p) == 4 and p[1].isdigit(): out.append({"name": p[0], "mib": int(p[1]), "driver": p[2], "cap": p[3]})
    return out

class MEM(ctypes.Structure):
    _fields_ = [("n", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [(k, ctypes.c_ulonglong) for k in ("total", "free", "ptotal", "pfree", "vtotal", "vfree", "x")]
def memory():
    m = MEM(); m.n = ctypes.sizeof(m); ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m)); return m.total, m.free

def line():
    """the internet connection as Windows sees it (its Network List Manager): {"online", "metered"}, None where Windows does not say.
    Metered: Windows' own switch for a connection is on (a phone's hotspot has it by itself), or it is roaming or over its limit"""
    P, N, out = ctypes.c_void_p, ctypes.c_ulong, {"online": None, "metered": None}
    try: ole = ctypes.OleDLL("ole32")
    except (OSError, AttributeError): return out
    begun = ctypes.windll.ole32.CoInitializeEx(None, 0) in (0, 1)
    def guid(s): b = (ctypes.c_byte * 16)(); ole.CLSIDFromString(ctypes.c_wchar_p("{%s-570F-4A9B-8D69-199FDBA5723B}" % s), b); return b
    def ask(face, slot, *more):             # one method of one of its interfaces that fills in a number
        p, n = P(), N(); ole.CoCreateInstance(guid("DCB00C01"), None, 5, guid(face), ctypes.byref(p)); t = ctypes.cast(ctypes.cast(p, ctypes.POINTER(P))[0], ctypes.POINTER(P))
        try: ctypes.WINFUNCTYPE(ctypes.HRESULT, P, ctypes.POINTER(N), *[P for _ in more])(t[slot])(p, ctypes.byref(n), *more); return n.value
        finally: ctypes.WINFUNCTYPE(N, P)(t[2])(p)
    try:
        for k, bits, a in (("metered", 0x50006, ("DCB00008", 3, None)), ("online", 0x440, ("DCB00000", 13))):       # INetworkCostManager.GetCost, INetworkListManager.GetConnectivity
            try: n = ask(*a); out[k] = bool(n & bits) if n or k == "online" else None
            except OSError: pass
    finally:
        if begun: ctypes.windll.ole32.CoUninitialize()
    return out

def scan(folder=None):
    f = os.environ.get("OD_FAKE_PC")            # tests and "what would another PC get": a scan written by hand
    if f and (os.environ.get("UPD_TEST") == "1" or os.environ.get("OD_WHATIF") == "1"):
        with open(f, encoding="utf-8") as h: return fill(json.load(h), folder)
    smi = nvidia(); cards = []
    for v in present():
        name = v["name"]; c = {"name": name, "vendor": vendor(v["pnp"], name), "gb": round(v["bytes"] / GIB, 1), "driver": v["driver"]}
        n = next((x for x in smi if x["name"].lower().replace("nvidia ", "") in name.lower()), None)
        if n: c.update(gb=round(n["mib"] / 1024, 1), driver=n["driver"], cap=n["cap"]); smi.remove(n)
        cards.append(c)
    cards += [{"name": n["name"], "vendor": "nvidia", "gb": round(n["mib"] / 1024, 1), "driver": n["driver"], "cap": n["cap"]} for n in smi]          # its own tool sees one that Windows' list does not name
    total, free = memory(); cpu, cores = processor()
    d = os.path.abspath(folder or os.path.dirname(os.path.abspath(__file__)))
    return fill({"cards": cards, "ramGb": round(total / GIB, 1), "ramFreeGb": round(free / GIB, 1), "cpu": re.sub(r"\s+", " ", re.sub(r"\((R|TM)\)", "", cpu)).strip(), "cores": cores or os.cpu_count(),
                 "threads": os.cpu_count(), "arch": os.environ.get("PROCESSOR_ARCHITECTURE", ""), "drive": d[:2], "diskFreeGb": round(shutil.disk_usage(d).free / GIB)}, folder)
def fill(pc, llm=None):
    """which card counts, and what can run on it"""
    pc["cards"].sort(key=lambda c: -c["gb"]); pc["engines"] = engines(pc, llm); pc["kind"] = pc["engines"][0]["kind"] if pc["engines"] else None
    return pc
def card(pc): return next((c for c in pc["cards"] if c["gb"] >= 3.5), None)       # less than that is a built-in one that helps little
def dot(v): return tuple(int(x) for x in re.findall(r"\d+", v or "")[:3]) or (0,)

def engines(pc, llm=None):
    """[{kind, name, why}], best first. An engine that does not run here is not in the list; `note` says what would change that, and `later` lists
    the ones this card could use if something were added. `llm`: the main folder, where the engines and AMD's libraries are"""
    if (pc.get("arch") or "AMD64").upper() not in ("AMD64", "X86_64"): pc["note"] = "This PC has an ARM processor. Vabrik's tools are built for Intel and AMD processors."; return []
    c = card(pc); out = []; pc.pop("note", None); pc.pop("later", None)
    if c and c["vendor"] == "nvidia":
        cap, drv = dot(c.get("cap") or "0"), dot(c["driver"])
        # NVIDIA's newer run-time (13) needs a 20-series card or later and driver 580; the older one (12) also runs on the cards before that
        if cap >= (7, 5) and drv >= (580,): pc["cuda"] = "13"
        elif cap >= (5, 0) and drv >= (551,): pc["cuda"] = "12"
        else: pc["note"] = "NVIDIA's own engine needs a newer graphics driver (551 or later; 580 or later for the newest). After updating the driver, scan again."
        if pc.get("cuda"): out.append({"kind": "cuda", "why": "NVIDIA's own way in: the fastest for this card."})
    if c and c["vendor"] == "amd" and ROCM.search(c["name"]):
        miss = rocm_missing(llm) if llm else []
        if not miss: out.append({"kind": "rocm", "why": "AMD's own way in. About as fast as Vulkan, or up to a quarter faster, depending on the model."})
        else: pc["later"] = [{"kind": "rocm", "name": KINDS["rocm"]["name"], "why": "It needs AMD's ROCm libraries, and this PC does not have all of them (missing: %s). Vulkan needs nothing more and is nearly as fast." % ", ".join(miss)}]
    if c: out.append({"kind": "vulkan", "why": "Works on any graphics card" + ({"cuda": ", but slower than NVIDIA's own, above all with models bigger than the card.", "rocm": ", and nearly as fast on this one."}[out[0]["kind"]] if out else ": the one for this card.")})
    out.append({"kind": "cpu", "why": "Uses the processor and main memory only: slow, but always works." if c else "This PC has no graphics card with enough memory, so the processor does the work. Expect it to be slow."})
    for e in out: e["name"] = KINDS[e["kind"]]["name"]
    return out

def room(pc, kind):
    """GB (10^9 bytes, as model files are listed). On the 24 GB card with 64 GB of memory these give the 17.8 and 45.5 that were found by trying:
    a card keeps about an eighth back, plus the context; a model split between card and memory leaves Windows and the tools 18 GB."""
    ram = pc["ramGb"]
    if kind == "cpu" or not card(pc): return {"card": 0.0, "split": 0.0, "ram": round(max(1.5, min(ram * 0.55, ram - 7)), 1)}
    v = card(pc)["gb"]; whole = max(1.0, v * 0.86 - 2.8 * min(1.0, v / 16))       # a small card gets a shorter context too
    return {"card": round(whole, 1), "split": round(max(whole, ram - 18.5), 1), "ram": 0.0}
def vram_limit(pc):
    """MiB on the card a model may fill: the rest is for the screen"""
    c = card(pc); return int(c["gb"] * 1024 * 0.93) if c else 0
def context_for(pc, kind):
    """the longest context worth trying first"""
    c = card(pc); return 131072 if kind != "cpu" and c and c["gb"] >= 11 else 65536 if kind != "cpu" else 32768

def path_dirs(llm, build):
    """folders an engine needs on PATH: Microsoft's C++ runtime if this folder brings its own, and ROCm's libraries where they are kept apart from the engine"""
    vc = os.path.join(llm, "runtime", "vc"); vc = [vc] if os.path.isdir(vc) else []
    if kind_of(build) not in ("rocm", None): return vc
    return vc + [os.path.join(llm, d, "bin") for d in sorted((x for x in os.listdir(llm) if re.match(r"^rocm-[\d.]+$", x)), key=dot, reverse=True) if os.path.isdir(os.path.join(llm, d, "bin"))]

if __name__ == "__main__": json.dump(scan(sys.argv[1] if len(sys.argv) > 1 else None), sys.stdout, indent=1)
