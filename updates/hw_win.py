"""What hw.py asks Windows: the graphics cards, the processor, the memory and the internet connection. hw_linux.py answers the same on Linux."""
import ctypes, os, re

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
