"""What hw.py asks Linux: the graphics cards, the processor, the memory and the internet connection. hw_win.py answers the same on Windows."""
import glob, os, re, shutil, subprocess

def one(p, d=""):
    try:
        with open(p, encoding="utf-8", errors="replace") as f: return f.read().strip()
    except OSError: return d
def names():
    """what the cards are called: the list of PCI numbers that Ubuntu brings"""
    for p in ("/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"):
        if os.path.isfile(p): return one(p).splitlines()
    return []
def called(ids, ven, dev):
    here = False
    for l in ids:
        if l[:1] not in ("\t", "#", ""): here = l.lower().startswith(ven + " ")
        elif here and l.lower().startswith("\t" + dev + " "):
            t = l[1:].split(None, 1)[1]; m = re.findall(r"\[([^\]]+)\]", t); return m[-1] if m else t         # "Navi 31 [Radeon RX 7900 XT/7900 XTX]"
    return ""
BRANDS = {"1002": "AMD", "10de": "NVIDIA", "8086": "Intel"}
def present():
    """the display cards in this PC, from the kernel's own list"""
    out = []; ids = None
    for d in sorted(glob.glob("/sys/bus/pci/devices/*")):
        if not one(d + "/class").startswith("0x03"): continue
        ven, dev = one(d + "/vendor")[2:].lower(), one(d + "/device")[2:].lower(); ids = names() if ids is None else ids
        n = one(d + "/product_name") or called(ids, ven, dev); b = BRANDS.get(ven, "")
        mem = one(d + "/mem_info_vram_total", "0"); drv = os.path.basename(os.path.realpath(d + "/driver")) if os.path.exists(d + "/driver") else ""
        out.append({"name": (n if b.lower() in n.lower() else "%s %s" % (b, n)).strip() or "Graphics card %s:%s" % (ven, dev), "pnp": "PCI\\VEN_%s&DEV_%s" % (ven.upper(), dev.upper()),
                    "bytes": int(mem) if mem.isdigit() else 0, "driver": one("/sys/module/%s/version" % drv) if drv else ""})
    return out
def processor():
    """name and real cores"""
    name, cores, phys = "", set(), ""
    for l in one("/proc/cpuinfo").splitlines():
        k, _, v = l.partition(":"); k, v = k.strip(), v.strip()
        if k == "model name": name = name or v
        elif k == "physical id": phys = v
        elif k == "core id": cores.add((phys, v))
    return name, len(cores)
def memory():
    m = {k: int(v.split()[0]) * 1024 for k, _, v in (l.partition(":") for l in one("/proc/meminfo").splitlines()) if v.split()}
    return m.get("MemTotal", 0), m.get("MemAvailable", m.get("MemFree", 0))
def line():
    """the internet connection as NetworkManager sees it: {"online", "metered"}, None where nobody says"""
    out = {"online": None, "metered": None}; exe = shutil.which("nmcli")
    if not exe: return out
    def ask(*a):
        try: return subprocess.run([exe] + list(a), capture_output=True, text=True, timeout=10, env=dict(os.environ, LC_ALL="C")).stdout.strip()
        except (OSError, subprocess.TimeoutExpired): return ""
    c = ask("-t", "-f", "CONNECTIVITY", "general", "status"); out["online"] = {"full": True, "none": False}.get(c)
    # (of the device the way out leads through; "yes (guessed)" is a phone's hotspot)
    dev = next((l.split()[l.split().index("dev") + 1] for l in ask_route() if " dev " in l), "")
    m = ask("-g", "GENERAL.METERED", "device", "show", dev) if dev else ""
    out["metered"] = True if m.startswith("yes") else False if m.startswith("no") else None
    return out
def ask_route():
    try: return subprocess.run(["ip", "route", "show", "default"], capture_output=True, text=True, timeout=10).stdout.splitlines()
    except (OSError, subprocess.TimeoutExpired): return []
