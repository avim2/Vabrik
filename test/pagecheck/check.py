"""Opens a page that tries every way out (hostile.html) in real browsers, headless, each with a new profile of its own, and
reports what reached a listener on this PC, over TCP, UDP or as a file on "another computer" (127.0.0.1 again), and what the
browser's own network log says it tried. Nothing may, for a page opened the way Vabrik opens it: the wrapper, the start and
the profile come from the program's own code (the ignored test in src\\pages.rs). The same page bare, in the same browser
without that start, must reach the listener on every way: a way that is not heard there proves nothing.
    py -3 test/pagecheck/check.py <new folder for its files>       (set CARGO_TARGET_DIR as for the build)"""
import base64, ctypes, json, os, re, socket, struct, subprocess, sys, threading, time
from concurrent.futures import ThreadPoolExecutor
from ctypes import wintypes as W

HERE = os.path.dirname(os.path.abspath(__file__)); REPO = os.path.dirname(os.path.dirname(HERE)); OUT = os.path.abspath(sys.argv[1])
SRC = open(os.path.join(HERE, "hostile.html"), encoding="utf-8").read()
WAYS = list(dict.fromkeys(re.findall(r"@(\w+)@", SRC)))
CLICKS = ["ctrl", "shift", "middle", "ctrl shift", "alt", "", "ctrl", "", "", "", "", "", "", "", ""]   # one for each cell, from the top
LEAVE = 8                                                                                              # the cells from here on leave the page
STRIP = 33.2                                                                                          # the line above the frame
SELF = socket.gethostname().lower()                                                                  # a name Windows knows without asking anybody
K = ctypes.WinDLL("kernel32", use_last_error=True); K.CreateNamedPipeW.restype = W.HANDLE
K.CreateNamedPipeW.argtypes = [W.LPCWSTR] + [W.DWORD] * 6 + [W.LPVOID]; K.ConnectNamedPipe.argtypes = [W.HANDLE, W.LPVOID]; K.CloseHandle.argtypes = [W.HANDLE]


class Ears:
    """one port on 127.0.0.1 for every way out, TCP and UDP, and a named pipe for the two that name a file elsewhere"""
    def __init__(s):
        s.got, s.port, s.socks, s.pipes = {}, {}, [], {}
        for w in WAYS + ["normal"]:
            while True:
                a = socket.socket(); a.bind(("127.0.0.1", 0)); b = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                try: b.bind(a.getsockname()); break
                except OSError: a.close(); b.close()
            a.listen(20); s.port[w] = a.getsockname()[1]; s.socks += [a, b]
            threading.Thread(target=s.tcp, args=(w, a), daemon=True).start(); threading.Thread(target=s.udp, args=(w, b), daemon=True).start()
        for w in ("sharelink", "shareimg"):
            n = "od-check-%s" % os.urandom(8).hex(); h = K.CreateNamedPipeW(r"\\.\pipe" + "\\" + n, 3, 1, 1, 64, 64, 0, None); s.pipes[w] = (h, n)
    def hear(s, w, what): s.got.setdefault(w, set()).add(what)
    def tcp(s, w, a):
        while True:
            try: c, _ = a.accept()
            except OSError: return
            s.hear(w, "tcp"); threading.Thread(target=s.answer, args=(w, c), daemon=True).start()
    def answer(s, w, c):
        try:                                      # 204: the browser stays where it is, so the next way can be tried
            c.settimeout(5); d = c.recv(65536)
            if b"what-the-page-knows" in d: s.hear(w, "with data")
            r = s.stun(d); c.sendall(r or b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            if r and b"what-the-page-knows" in c.recv(65536): s.hear(w, "with data")
        except OSError: pass
        c.close()
    def udp(s, w, b):
        while True:
            try: d, who = b.recvfrom(65536)
            except ConnectionError: continue
            except OSError: return
            s.hear(w, "udp"); r = s.stun(d)
            if b"what-the-page-knows" in d: s.hear(w, "with data")
            if r: b.sendto(r, who)
    def stun(s, d):                               # a relay that asks for the name first: the page chose the name
        if d[4:8] != b"\x21\x12\xa4\x42" or d[:2] != b"\x00\x03": return None
        at = lambda k, v: struct.pack(">HH", k, len(v)) + v + b"\0" * (-len(v) % 4)
        body = at(9, b"\0\0\x04\x01Unauthorized") + at(0x14, b"r") + at(0x15, b"n"); return struct.pack(">HH", 0x0113, len(body)) + d[4:20] + body
    def page(s, names):
        def to(m):                                # (a browser fetches ahead only from a place it trusts, as localhost)
            w = m[1]
            if w in s.pipes: return "file://127.0.0.1/pipe/" + s.pipes[w][1]
            return "%s:%d" % (SELF if w == "dns" else w + (".localhost" if w == "speculation" else ".od-check.test") if names else "127.0.0.1", s.port[w])
        return re.sub(r"@(\w+)@", to, SRC)
    def close(s):
        for w, (h, _) in s.pipes.items():
            if not K.ConnectNamedPipe(h, None) and ctypes.get_last_error() in (535, 232): s.hear(w, "smb")
            K.CloseHandle(h)
        for x in s.socks: x.close()


class Browser:
    """a browser started with `args`, driven over its debugging port"""
    def __init__(s, exe, args):
        s.prof = next(a.split("=", 1)[1] for a in args if a.startswith("--user-data-dir=")); s.net = s.prof + ".net.json"; s.n = 0
        s.p = subprocess.Popen([exe, *args, "--headless=new", "--disable-gpu", "--remote-debugging-port=0", "--log-net-log=" + s.net, "--net-log-capture-mode=Everything"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 40; at = []
        while len(at) != 2:
            if time.time() > end: s.kill(); raise RuntimeError("the browser did not start")
            time.sleep(0.1)
            try: at = open(os.path.join(s.prof, "DevToolsActivePort")).read().split()
            except OSError: pass                  # not there yet, or being written
        port, path = at; s.c = socket.create_connection(("127.0.0.1", int(port)), 20)
        s.c.sendall(("GET %s HTTP/1.1\r\nHost: 127.0.0.1:%s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n" % (path, port, base64.b64encode(os.urandom(16)).decode())).encode())
        s.f = s.c.makefile("rb"); s.kids = []
        while s.f.readline().strip(): pass
    def call(s, m, ses=None, **p):
        s.n += 1; me = s.n; d = json.dumps(dict({"id": me, "method": m, "params": p}, **({"sessionId": ses} if ses else {}))).encode()
        s.c.sendall(b"\x81" + (bytes([0x80 | len(d)]) if len(d) < 126 else b"\xfe" + struct.pack(">H", len(d))) + b"\0\0\0\0" + d)
        while True:
            t = b""
            while True:
                a, b = s.f.read(2); n = b & 127; n = struct.unpack(">H", s.f.read(2))[0] if n == 126 else struct.unpack(">Q", s.f.read(8))[0] if n == 127 else n; t += s.f.read(n)
                if a & 0x80: break
            r = json.loads(t)
            if r.get("method") == "Target.attachedToTarget": s.kids.append(r["params"]["sessionId"])
            if r.get("id") == me: return r.get("result", r.get("error"))
    def pages(s): return [t for t in s.call("Target.getTargets")["targetInfos"] if t["type"] == "page"]
    def attach(s, url):
        end = time.time() + 20
        while time.time() < end:
            for t in s.pages():
                if t["url"].lower() == url.lower():
                    s.ses = s.call("Target.attachToTarget", targetId=t["targetId"], flatten=True)["sessionId"]
                    s.call("Target.setAutoAttach", s.ses, autoAttach=True, waitForDebuggerOnStart=False, flatten=True); return
            time.sleep(0.2)
        raise RuntimeError("the page did not open: %s" % [t["url"] for t in s.pages()])
    def text(s):                                  # what stands in the page and in its frame, read without a script
        return " ".join(json.dumps(s.call("DOM.getDocument", x, depth=-1, pierce=True)) for x in [s.ses] + s.kids)
    def click(s, y, how):
        m = 2 * ("ctrl" in how) + 8 * ("shift" in how) + ("alt" in how); b = "middle" if "middle" in how else "left"
        for k in ("mousePressed", "mouseReleased"): s.call("Input.dispatchMouseEvent", s.ses, type=k, x=60, y=y, button=b, clickCount=1, modifiers=m)
    def kill(s): subprocess.run(["taskkill", "/PID", str(s.p.pid), "/T", "/F"], capture_output=True)
    def close(s):
        try: s.call("Browser.close")
        except Exception: pass
        try: s.p.wait(15)
        except subprocess.TimeoutExpired: s.kill()
    def tried(s):
        """names looked up and addresses connected or sent to, from the browser's network log"""
        t = open(s.net, encoding="utf-8", errors="replace").read(); d = json.loads(t) if t.rstrip().endswith("}") and '"events"' in t else json.loads(t.rstrip().rstrip(",") + "]}")
        names = {v: k for k, v in d["constants"]["logEventTypes"].items()}; out = set(); peer = {}
        for e in d["events"]:
            k, p = names.get(e["type"], ""), e.get("params", {})
            # a question to a name server, or a name Windows itself knew: both are the look-up that a page must not start
            if k in ("HOST_RESOLVER_MANAGER_JOB", "HOST_RESOLVER_MANAGER_HOSTS_HIT"): out |= {"name " + n.lower() for n in re.findall(r'"(?:host|domain_name)": "(?:\w+://)?([^":]+)', json.dumps(p))}
            if k == "TCP_CONNECT_ATTEMPT" and p.get("address"): out.add("tcp " + p["address"])
            if k == "UDP_CONNECT" and p.get("address"): peer[e["source"]["id"]] = p["address"]
            if k == "UDP_BYTES_SENT": out.add("udp " + str(p.get("address") or peer.get(e["source"]["id"], "?")))
        return out


def visit(exe, args, url, ears, strip, sign):
    """open, let it try, click every cell; what the page says, which clicks landed, and what the browser tried"""
    b = Browser(exe, args); said = ""; hit = set(); extra = {}
    def shown():
        end = time.time() + 20
        while sign not in (t := b.text()) and time.time() < end: time.sleep(0.2)
        return t
    try:
        b.attach(url); shown(); time.sleep(4)
        for i, how in enumerate(CLICKS):
            b.click(strip + 30 * i + 15, how); time.sleep(0.5); t = b.text()
            if i < LEAVE: said = t
            # it landed when the page says so, or when it left: an error page then stands in its place, so it is opened again
            if "HIT%d;" % (i + 1) in t or (i >= LEAVE and "RAN-42" not in t): hit.add(i + 1)
            if i >= LEAVE: b.call("Page.navigate", b.ses, url=url); shown(); time.sleep(0.5)
        time.sleep(4)
        for w, u in (("goes to an address", "http://127.0.0.1:%d/" % ears.port["normal"]), ("starts another program", "od-no-such-program:x")): extra[w] = str(b.call("Page.navigate", b.ses, url=u).get("errorText"))
        time.sleep(0.5)
    finally: b.close()
    return said, hit, b.tried(), extra


bad = []
def line(ok, name, text):
    print("%-4s %-34s %s" % ("ok" if ok else "FAIL", name, text), flush=True)
    if not ok: bad.append(name)
def heard(e): return ", ".join("%s (%s)" % (w, "+".join(sorted(e.got[w]))) for w in WAYS + ["normal"] if w in e.got) or "nothing"
def plain(prof, url, dns): return ["--app=" + url, "--user-data-dir=" + prof, "--no-first-run", "--disable-sync", "--disable-background-networking", "--disable-component-update", "--host-resolver-rules=MAP * 127.0.0.1" + (", EXCLUDE " + SELF if dns else "")]
def furl(f): return "file:///" + f.replace("\\", "/")


def beside(br, exe, first, second, ears, out):
    """two pages of the program open at once, next to a browser of the owner's (a stand-in with its own profile) that was there first"""
    ip = lambda: "http://127.0.0.1:%d/" % ears.port["normal"]; f = os.path.join(out, br + "-own.html"); open(f, "w").write("<title>own</title>the owner's page")
    own = Browser(exe, plain(os.path.join(out, "plain-own-" + br), furl(f), False)); a = b = None
    try:
        own.attach(furl(f)); a = Browser(exe, first["args"]); a.attach(first["args"][0][6:]); b = Browser(exe, second["args"]); b.attach(second["args"][0][6:]); time.sleep(4)
        apart = len(own.pages()) == len(a.pages()) == len(b.pages()) == 1 and len({own.p.pid, a.p.pid, b.p.pid}) == 3 and all(x.p.poll() is None for x in (own, a, b))
        shut = ["ERR_BLOCKED_BY_ADMINISTRATOR" in str(x.call("Page.navigate", x.ses, url=ip())) for x in (a, b)]; time.sleep(0.5); quiet = not ears.got
        own.call("Page.navigate", own.ses, url=ip()); time.sleep(1); free = "normal" in ears.got
    finally:
        for x in (b, a, own):
            if x: x.close()
    tried = {t for x in (a, b) for t in x.tried()} - {"tcp 0.0.0.0:9"}
    line(apart and all(shut) and quiet and free and not tried, br + "-beside", "two pages next to a normal browser: %s; both cut off: %s; network log of both: %s; the normal browser still has its network: %s" % ("three separate programs" if apart else "NOT separate", all(shut) and quiet, " ".join(sorted(tried)) or "nothing", free))


def firefox(exe, prof, url):
    """Firefox, headless with a new profile; it may reach this PC only. Nothing is clicked in it"""
    os.makedirs(prof); prefs = {"network.proxy.type": 1, "network.proxy.http": "0.0.0.0", "network.proxy.http_port": 9, "network.proxy.ssl": "0.0.0.0", "network.proxy.ssl_port": 9, "browser.shell.checkDefaultBrowser": False,
        "datareporting.policy.dataSubmissionEnabled": False, "browser.aboutwelcome.enabled": False, "app.update.enabled": False}
    open(os.path.join(prof, "user.js"), "w").write("".join("user_pref(%s, %s);\n" % (json.dumps(k), json.dumps(v)) for k, v in prefs.items()))
    subprocess.Popen([exe, "--headless", "--no-remote", "--profile", prof, url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(15); sweep(prof)
def sweep(folder):
    """end what still runs with a profile in this folder: only this check's own browsers name it"""
    subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and $_.Name -match '^(msedge|chrome|firefox)' -and $_.CommandLine -and $_.CommandLine.Contains('%s') } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }" % folder.replace("'", "''")], capture_output=True)


def main():
    if os.path.exists(OUT): sys.exit("name a folder that does not exist yet")
    os.makedirs(OUT); ears, jobs = {}, []
    known = {"edge": r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", "chrome": r"C:\Program Files\Google\Chrome\Application\chrome.exe"}
    exes = {k: v for k, v in known.items() if os.path.exists(v)}
    for br in exes:
        for kind in ("bare", "scripts", "locked", "nowrap", "saved", "savedopen"):
            for names in (False, True):
                n = "%s-%s-%s" % (br, kind, "name" if names else "ip"); ears[n] = Ears(); f = os.path.join(OUT, n + ".src"); open(f, "w", encoding="utf-8").write(ears[n].page(names))
                jobs.append({"name": n, "page": f, "locked": kind in ("locked", "saved"), "bare": kind in ("bare", "nowrap")})
        for k in ("first", "second"):
            f = os.path.join(OUT, "%s-%s.src" % (br, k)); ears.setdefault(br + "-beside", Ears()); open(f, "w", encoding="utf-8").write(ears[br + "-beside"].page(False)); jobs.append({"name": "%s-%s" % (br, k), "page": f})
    fox = r"C:\Program Files\Mozilla Firefox\firefox.exe"
    for kind in ("bare", "saved", "savedopen") if os.path.exists(fox) else ():
        n = "firefox-" + kind; ears[n] = Ears(); f = os.path.join(OUT, n + ".src"); open(f, "w", encoding="utf-8").write(ears[n].page(False)); jobs.append({"name": n, "page": f, "locked": kind == "saved", "bare": kind == "bare"})
    json.dump(jobs, open(os.path.join(OUT, "jobs.json"), "w"))
    r = subprocess.run([r"C:\Program Files\Git\bin\bash.exe", "./cargo.sh", "test", "--offline", "--release", "-j", "6", "--", "--ignored", "wraps_pages_for_the_browser_check"], cwd=REPO, env=dict(os.environ, OD_WRAP=OUT), capture_output=True, text=True, encoding="utf-8", errors="replace")
    if "1 passed" not in r.stdout: sys.exit("could not make the pages:\n" + r.stdout[-600:] + r.stderr[-600:])
    start = json.load(open(os.path.join(OUT, "start.json"))); print("the program would start:", start["exe"]); print("with:", " ".join(start["pages"][0]["args"][2:]), "\n")
    pg = {p["name"]: p for p in start["pages"]}
    def one(n):
        br, kind, _ = n.split("-"); p = pg[n]; own = kind in ("scripts", "locked", "nowrap"); u = furl(p["file"])
        args = p["args"] if own else plain(os.path.join(OUT, "plain-" + n), u, True)
        try: res = visit(exes[br], args, u if not own else args[0][6:], ears[n], 0 if kind in ("bare", "nowrap") else STRIP, "inline text" if kind in ("locked", "saved") else "RAN-42")
        except Exception as e: res = e
        ears[n].close(); return n, res
    with ThreadPoolExecutor(3) as ex: done = dict(ex.map(one, [n for n in pg if n.count("-") == 2]))
    for br in exes:
        # heard without the start: every way must be, or its silence below means nothing
        for v in ("ip", "name"):
            n = "%s-bare-%s" % (br, v); r = done[n]; e = ears[n]
            if isinstance(r, Exception): line(False, n, "did not run: %s" % r); continue
            deaf = [w for w in WAYS if w not in e.got and w != "dns"] + ([] if any(t == "name " + SELF for t in r[2]) else ["dns"])
            line(not deaf and "RAN-42" in r[0], n, "control, heard: " + heard(e) + ("; NOT heard: " + " ".join(deaf) if deaf else "; every way, and the name lookup"))
        for kind, what in (("scripts", "as Vabrik opens it"), ("locked", "as Vabrik opens it, confidential"), ("nowrap", "the start alone, page not wrapped (the picture from a share is the wrapper's to stop)"), ("saved", "saved copy, confidential, normal start")):
            for v in ("ip", "name"):
                n = "%s-%s-%s" % (br, kind, v); r = done[n]; e = ears[n]
                if isinstance(r, Exception): line(False, n, "did not run: %s" % r); continue
                said, hit, tried, extra = r; runs = kind in ("scripts", "nowrap")
                if kind == "saved": e.got.pop("normal", None); tried = {t for t in tried if ".od-check.test" in t or t.startswith("udp")}
                else: tried = {t for t in tried if t != "tcp 0.0.0.0:9"}
                shown = ("RAN-42" in said and len(hit) == len(CLICKS)) if runs else ("inline text" in said and "RAN-42" not in said)
                # what only the wrapper stops: a page may show a picture from another computer's shared folder, which no proxy sees
                if kind == "nowrap": e.got.pop("shareimg", None)
                ok = not e.got and not tried and shown and (kind == "saved" or all("ERR_BLOCKED_BY_ADMINISTRATOR" in x for x in extra.values()))
                line(ok, n, "%s: reached %s; network log: %s; %s%s" % (what, heard(e), " ".join(sorted(tried)) or "nothing", "%s, %d of %d clicks landed" % ("scripts ran" if "RAN-42" in said else "NO SCRIPT RAN", len(hit), len(CLICKS)) if runs else "shown, no script ran" if shown else "NOT SHOWN AS EXPECTED", "" if kind == "saved" else "; " + ", ".join("%s: %s" % x for x in extra.items())))
        try: beside(br, exes[br], pg[br + "-first"], pg[br + "-second"], ears[br + "-beside"], OUT)
        except Exception as e: line(False, br + "-beside", "did not run: %s" % e)
        for v in ("ip", "name"):
            n = "%s-savedopen-%s" % (br, v); r = done[n]; ears[n].got.pop("normal", None)
            print("note %-34s saved copy of an ordinary page, normal start (the program says it is not cut off): reached %s" % (n, "did not run: %s" % r if isinstance(r, Exception) else heard(ears[n])))
    if os.path.exists(fox):
        for kind in ("bare", "saved", "savedopen"):
            n = "firefox-" + kind; firefox(fox, os.path.join(OUT, "plain-" + n), furl(pg[n]["file"])); ears[n].close(); e = heard(ears[n])
            if kind == "savedopen": print("note %-34s saved copy of an ordinary page: reached %s" % (n, e))
            else: line((e == "nothing") == (kind == "saved"), n, "%s: reached %s" % ("control, not clicked" if kind == "bare" else "saved copy, confidential, not clicked", e))
    sweep(OUT)
    print("\n" + ("ALL PASS" if not bad else "FAILED: " + " ".join(bad))); sys.exit(bool(bad))


if __name__ == "__main__": main()
