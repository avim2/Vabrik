"""Vabrik's updater and model checker. Run by the app (src/updates.rs), one process at a time, or by hand:

  updates.py check  [engine,cli,mine,new]      look for updates; downloads nothing but lists
  updates.py auto   <allow>                    do the next useful thing among check,download,install,trial, then exit
  updates.py download <id> | trial <id> | install <id> | add <id> | rollback <history no.> | drop <id> | ignore <id>
  updates.py engine <card id> <engine folder>  try a model on another engine that is on this PC, against the one it uses; changes nothing
  updates.py engine-use | engine-keep <card id>  after that: use the other engine, or stay with the one in use
  updates.py view                              the state, as the app shows it
  updates.py scan | suggest [kind]             what this PC is; which models would suit it (setup.py)
  updates.py setup <json>                      engine, models, measuring and cards for this PC, in one go; goes on where it stopped
  updates.py setup-stop | setup-end            the owner stopped it: it waits for them | they choose again: it is over, what is finished stays

State: <state>\\state.json (what was found and what happened), settings.json (the owner's settings, written by the app).
Prints JSON lines: {"ev": "progress"|"log"|"state"|"done"|"error", ...}. The app holds our stdin: when it closes, we stop.

What it will not do: install an engine from anywhere but ggml-org's GitHub releases (the one for pictures is a single build of its makers, by its checksum: pictures.py), or a CLI from anywhere but its npm
package; run a file whose checksum does not match; use a model from a publisher outside the owner's list, or any build with its
safety training removed, unless the owner added that one themself (own.py); run code written by a model on trial outside the container (jail.py); delete a file it did not
download; change a card without having tested the new version on it."""
import copy, errno, hashlib, http.client, json, math, os, re, shutil, socket, ssl, subprocess, sys, tarfile, tempfile, threading, time, traceback, urllib.error, urllib.parse, urllib.request, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import hw
import sysdep
import eyes
from sysdep import NOWIN, NT
def _root():
    if os.environ.get("OD_LLM"): return os.environ["OD_LLM"]
    d = HERE
    while os.path.dirname(d) != d:
        if os.path.exists(os.path.join(d, "llmroot.py")): return d
        d = os.path.dirname(d)
    return os.path.dirname(os.path.dirname(HERE))
LLM = _root()
TEST = os.environ.get("UPD_TEST") == "1"
STATE = os.environ.get("UPD_STATE") or os.path.join(LLM, "app", "state", "updates")
CARDS = os.environ.get("UPD_CARDS") or os.path.join(LLM, "app", "cards")
MODELS = os.environ.get("UPD_MODELS") or os.path.join(LLM, "models")
def _base(k, d):
    v = os.environ.get(k)
    return v if TEST and v and v.startswith("http://127.0.0.1:") else d
GH, HF, NPM = _base("UPD_GH", "https://api.github.com"), _base("UPD_HF", "https://huggingface.co"), _base("UPD_NPM", "https://registry.npmjs.org")
NODE = (TEST and os.environ.get("UPD_NODE")) or os.path.join(LLM, "runtime", "node")
GB = 10 ** 9
SERVER = sysdep.exe("llama-server")
DAY = 86400

DEFAULTS = {
    "check": True, "autoOwn": True, "everyHours": 24, "when": "away", "awayMinutes": 20,
    "autoEngine": True, "autoCli": True, "autoMine": True, "autoNew": True, "autoTune": True, "anyLicence": False, "pictures": True, "onMetered": False,
    "engineKind": "", "settleDays": 2, "maxFileGb": 45, "monthlyGb": 150, "keepFreeGb": 50, "newPerWeek": 1,
    # model makers whose files are fetched without asking; anything else is only listed
    "publishers": ["ISTA-DASLab", "ukisai", "ggml-org", "unsloth", "Xylolabs", "meta-models", "Qwen", "mistralai", "nvidia", "google", "deepseek-ai", "thinkingmachines", "openai", "microsoft", "ibm-granite", "zai-org"],
}
# builds with the safety training taken out, and attack-tuned ones: never found, suggested or fetched by itself. The owner can add one themself (own.py).
BAD = re.compile(r"uncensor|abliterat|obliterat|heretic|unbound|liberated|derisk|de-?restrict|unrestrict|unfiltered|unaligned|jailbr[eo]|refusal|no-?guard|decensor|lobotom|(?:^|[^a-z])cyber|nsfw|hauhau|amoral|\bevil\b", re.I)
# licences that let anyone use, change and pass on a model. A maker's own terms can forbid things: such a model is listed, and
# comes when the owner says so, or by itself with the setting "anyLicence"
FREE = re.compile(r"(apache-2\.0|mit|isc|unlicense|bsd(-.+)?|cc0-1\.0|cc-by(-sa)?-4\.0|openmdw(-.+)?)", re.I)
# trained with three values a weight: small files are its full quality, not a squeezed copy
TERNARY = re.compile(r"ternary|bitnet|(?<![\d.])1[._]58", re.I)
# where the files already on this PC came from (checked against the publisher's own checksum, not taken on trust)
SOURCES = {"qwen4-ista": "ISTA-DASLab/Qwen4-35B-A3B-GSQ-RCO-GGUF", "qwen4-swift": "ukisai/Swift-Qwen4-35B-A3B-GSQ-RCO-GGUF", "qwen4": "unsloth/Qwen4-35B-A3B-GGUF",
           "glimmer15": "meta-models/Muse-Glimmer-1.5-30B-GGUF", "glimmer15-ista": "ISTA-DASLab/Muse-Glimmer-1.5-30B-GSQ-RCO-GGUF",
           "inkling2-mini-ista": "ISTA-DASLab/Inkling-2-Mini-GSQ-RCO-GGUF", "mistral5-nano": "Xylolabs/NemoChonk-Nano-95B-A7B-Preview-GSQ-RCO-GGUF"}
CLIS = {"claude": {"name": "Claude Code", "pkg": "@anthropic-ai/claude-code", "home": os.path.join("runtime", "claude")},
        "codex": {"name": "Codex", "pkg": "@openai/codex", "home": os.path.join("runtime", "codex")},
        "pi": {"name": "Pi", "pkg": "@earendil-works/pi-coding-agent", "home": "pi"}}


# ---------------------------------------------------------------- state
_out = threading.Lock()
def say(ev, **k):
    with _out:
        sys.stdout.write(json.dumps(dict({"ev": ev}, **k), ensure_ascii=True) + "\n"); sys.stdout.flush()
def log(t): say("log", text=t)
def rd(p, d):
    try:
        with open(p, encoding="utf-8") as f: return json.load(f)
    except (OSError, ValueError): return d
def wr(p, v):
    os.makedirs(os.path.dirname(p), exist_ok=True); t = p + ".tmp%d" % os.getpid()
    with open(t, "w", encoding="utf-8") as f: json.dump(v, f, indent=1)
    for i in range(20):
        try: os.replace(t, p); return
        except PermissionError: time.sleep(0.1)
    os.replace(t, p)
class S:
    st = None
def st():
    if S.st is None:
        S.st = rd(os.path.join(STATE, "state.json"), {})
        for k, v in {"checked": {}, "errors": {}, "engine": {}, "clis": {}, "mine": {}, "finds": {}, "newModels": [], "history": [], "ledger": [], "files": {}, "ignored": [], "moreEngines": {}, "picks": {}, "tries": {}}.items(): S.st.setdefault(k, v)
    return S.st
def save():
    wr(os.path.join(STATE, "state.json"), st()); say("state")
def settings():
    p = os.path.join(STATE, "settings.json"); d = dict(DEFAULTS); f = rd(p, None)
    if not isinstance(f, dict):
        f = {}
        if os.path.exists(p):    # damaged: the last good copy counts (store.rs), and without one nothing is fetched by itself until the owner's choices can be read again
            f = rd(p + ".bak", None)
            if not isinstance(f, dict): f = {k: False for k in DEFAULTS if k.startswith("auto")}; log("settings.json cannot be read, so nothing is fetched by itself")
    d.update({k: v for k, v in f.items() if k in d and type(v) in (type(d[k]), int, float)}); return d
def note(what, text, **k):
    n = max([h.get("n", 0) for h in st()["history"]] or [0]) + 1
    st()["history"].append(dict({"n": n, "at": int(time.time() * 1000), "what": what, "text": text}, **k)); st()["history"] = st()["history"][-200:]; save(); log(text); return n
def set_up():
    """was a setup finished on this PC? One with models of its own counts too, however they came (the Research page's small model is not one, nor the small one for any PC)"""
    r = (st().get("setup") or {}).get("run") or {}; return bool(r.get("done") and not r.get("ended")) or any(c.get("roles") != ["research"] and not c.get("packed") for c in cards())
def line():
    f = os.environ.get("UPD_LINE"); return json.loads(f) if TEST and f else hw.line()
PAID, OFF = "this internet connection is metered, so nothing is fetched by itself on it", "this PC is offline"
class A: auto = False; off = False; looked = 0.0; site = None; asked = {}      # was this run not started by the owner? What `gone` found, and when; how sites are opened, and what Windows said of one
NET = threading.Lock()
def paid():
    """must what runs by itself leave this connection alone?"""
    return A.auto and not settings()["onMetered"] and bool(line()["metered"])
class Wait(Exception): "not now: the reason is shown, and it is tried again later"
class Offline(Wait): "the same, and it is not the site's fault"
class NoTrust(Wait): "the certificate of the site was not accepted"
class Later(Wait): "the same: a setup comes to a step that needs the graphics card while somebody sits at this PC"
class Busy(Wait): "the same: the graphics card is taken, and a setup goes on as soon as it is free"
class Fail(Exception): "did not work: the reason is shown"
FULL = "the drive is full. Free some space, then it goes on"
def full(e): return isinstance(e, OSError) and (e.errno == errno.ENOSPC or getattr(e, "winerror", None) in (39, 112))


# ---------------------------------------------------------------- web
class SafeRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not (newurl.startswith("https://") or (TEST and newurl.startswith("http://127.0.0.1:"))): raise Fail("the site sent us to an address that is not https")
        return super().redirect_request(req, fp, code, msg, headers, newurl)
def certs():
    """the certificates Windows trusts for web sites (a test names files of its own)"""
    f = os.environ.get("UPD_CERTS")
    if TEST and f: return [open(p, "rb").read() for p in f.split("|") + (os.environ.get("UPD_CERTS_LATER", "").split("|") if A.asked else []) if p]
    if not NT: return []          # (Linux keeps them as files, and `trust` reads those by itself)
    return [d for s in ("CA", "ROOT") for d, e, t in ssl.enum_certificates(s) if e == "x509_asn" and (t is True or ssl.Purpose.SERVER_AUTH.oid in t)]
def trust():
    """how a site's certificate is checked: against what Windows trusts, without what has expired. Python takes the expired ones as well, and one of those
    then stands in the way of a good one of the same name that the site sends along. (26 Dec 2026: api.github.com came with a new certificate, Windows still kept
    the ISRG Root X2 that ended in 2025, and no setup got an answer.) Nothing is accepted that Windows does not trust"""
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT); c.set_alpn_protocols(["http/1.1"]); c.set_default_verify_paths()
    for d in certs():
        one = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        try:
            one.load_verify_locations(cadata=d)
            if all(ssl.cert_time_to_seconds(x["notAfter"]) > time.time() for x in one.get_ca_certs()): c.load_verify_locations(cadata=d)
        except (ssl.SSLError, ValueError): pass
    return c
CERT = threading.Lock()
def opener(fresh=False):
    with CERT:
        if fresh or not A.site: A.site = urllib.request.build_opener(SafeRedirect(), urllib.request.HTTPSHandler(context=trust()))
        return A.site
def windows_ok(url):
    """does Windows itself accept the site? Its own curl asks for the head of the page. Windows fetches a root certificate that it does not have yet by
    itself while it looks, which Python cannot do; after that it is there for us too. Once for each site and run"""
    p = urllib.parse.urlsplit(url); h = "https://%s/" % p.netloc
    if h not in A.asked:
        if TEST: A.asked[h] = os.environ.get("UPD_WINDOWS") == "yes"
        elif not NT: A.asked[h] = False          # (Linux keeps its whole list of root certificates as files, which Python reads)
        else:
            c = os.path.join(os.environ.get("SystemRoot") or r"C:\Windows", "System32", "curl.exe")
            try: A.asked[h] = subprocess.run([c, "-q", "-s", "-I", "-o", "NUL", "-m", "20", "--proto", "=https", h], stdin=subprocess.DEVNULL, capture_output=True, timeout=30, creationflags=NOWIN).returncode == 0
            except (OSError, subprocess.TimeoutExpired): A.asked[h] = False
    return A.asked[h]
UA = {"User-Agent": "vabrik-updater", "Accept": "application/json, */*"}
def knock():
    """does any of the three sites we use take a connection? Six seconds, names looked up included"""
    end = threading.Event(); hit = []; left = [HF, GH, NPM]
    def one(u):
        p = urllib.parse.urlsplit(u)
        try: socket.create_connection((p.hostname, p.port or 443), 6).close(); hit.append(u)
        except OSError: pass
        left.remove(u)
        if hit or not left: end.set()
    for u in list(left): threading.Thread(target=one, args=(u,), daemon=True).start()
    end.wait(6); return bool(hit)
def gone(failed=False):
    """has this PC no internet at all? Asked before a request when Windows says so, and after one that failed. Windows' word alone is not taken (it errs
    with some VPNs), nor one site that does not answer. Behind a proxy a direct connection says nothing, so there it counts as online"""
    with NET:
        if time.time() < A.looked + 10: return A.off
        if not failed and line()["online"] is not False or "https" in urllib.request.getproxies(): return False
        A.off = not knock(); A.looked = time.time(); return A.off
def web(url, headers=None, timeout=45):
    if paid(): raise Wait(PAID)
    if gone(): raise Offline(OFF)
    ask = lambda o: o.open(urllib.request.Request(url, headers=dict(UA, **(headers or {}))), timeout=timeout)
    bad = lambda e: isinstance(getattr(e, "reason", None), ssl.SSLCertVerificationError)
    try: return ask(opener())
    except urllib.error.URLError as e:
        if not bad(e): raise
        why = e.reason
    try:
        if windows_ok(url): return ask(opener(True))
    except urllib.error.URLError as e:
        if not bad(e): raise
        why = e.reason
    h = urllib.parse.urlsplit(url).hostname; why = (getattr(why, "verify_message", "") or "no reason given").rstrip("."); log("certificate of %s not accepted: %s" % (h, why))
    raise NoTrust("this PC does not accept the certificate of %s (%s). A wrong date on this PC does that, or a program that looks into its internet traffic" % (h, why))
def js(url):
    for i in range(3):
        try:
            with web(url, timeout=45 if i else 12) as r: return json.loads(r.read(60 << 20).decode("utf-8", "replace"))
        except urllib.error.HTTPError as e:
            if e.code in (403, 429):
                raise Wait("%s asked us to wait (too many requests from this address); trying again later" % urllib.parse.urlsplit(url).hostname)
            if e.code < 500 or i == 2: raise Fail("%s answered %d" % (urllib.parse.urlsplit(url).hostname, e.code))
        except (urllib.error.URLError, TimeoutError, ConnectionError, OSError) as e:
            if gone(True): raise Offline(OFF)
            if i == 2: raise Wait("no answer from %s" % urllib.parse.urlsplit(url).hostname)
        # (cut off in the middle, or the page of a hotel or a company in between)
        except (ValueError, http.client.HTTPException):
            if i == 2: raise Wait("%s gave an answer that cannot be read. A network where you have to sign in first does that" % urllib.parse.urlsplit(url).hostname)
        time.sleep(1 if TEST else 4)

def free_gb(p=None):
    p = p or LLM
    while not os.path.exists(p): p = os.path.dirname(p)
    return shutil.disk_usage(p).free / GB
def disk_gb(p):
    while not os.path.exists(p): p = os.path.dirname(p)
    return shutil.disk_usage(p).total / GB
def month_gb(): return sum(x["bytes"] for x in st()["ledger"] if x["at"] > time.time() * 1000 - 30 * DAY * 1000) / GB
def sha256(p, what=None):
    h = hashlib.sha256(); n = os.path.getsize(p); d = 0; t = 0
    with open(p, "rb") as f:
        while True:
            c = f.read(1 << 24)
            if not c: return h.hexdigest()
            h.update(c); d += len(c)
            if what and time.time() - t > 3: t = time.time(); say("progress", text="Checking " + what, pct=round(100 * d / n))

def fetch(url, dest, sha, size, what, asked=False):
    """download `url` to `dest` in parallel ranges, resuming what an earlier run got, and keep it only if its checksum is right.
    asked: the owner ticked exactly this file, so it may use the space that is kept free from automatic downloads (15 GB stay)"""
    if not re.fullmatch(r"[0-9a-f]{64}", sha or ""): raise Fail("%s has no published checksum, so it is not downloaded" % what)
    if os.path.exists(dest):
        if os.path.getsize(dest) == size and sha256(dest, what) == sha: return
        raise Fail("another file is already at " + dest)
    if paid(): raise Wait(PAID)
    if gone(): raise Offline(OFF)
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    P = (1 << 20) if TEST else 64 << 20; part, sf = dest + ".part", dest + ".done.json"; have = rd(sf, {}); n = (size + P - 1) // P
    done = set(have.get("done", [])) if isinstance(have, dict) and have.get("sha") == sha and os.path.exists(part) else set()
    keep = settings()["keepFreeGb"]; r = (st().get("setup") or {}).get("run") or {}
    if asked or (r and not r.get("done")): keep = min(keep, 15)              # the owner asked for exactly these files
    if size < GB: keep = min(keep, 3)                                        # (a small one fills no drive)
    # (Linux: the file has its whole length from the start, and takes only the room of what is in it)
    s = os.stat(part) if os.path.exists(part) else None; have = min(size, getattr(s, "st_blocks", s.st_size / 512) * 512) if s else 0; free = free_gb(os.path.dirname(dest))
    if free - (size - have) / GB < keep: raise Wait(short_of(what, size - have, free, keep, dest))
    with open(part, "r+b" if os.path.exists(part) else "w+b") as f: f.truncate(size)
    todo = [i for i in range(n) if i not in done]; L = threading.Lock(); fails = [0]; t0 = time.time(); got = [0]; stop = []; no = []
    host = urllib.parse.urlsplit(url).hostname
    def work():
        while not stop:
            with L:
                if not todo or fails[0] > 60: return
                i = todo.pop(0)
            a, b = i * P, min(size, (i + 1) * P) - 1
            try:
                with web(url, {"Range": "bytes=%d-%d" % (a, b), "Accept": "*/*"}, 60) as r, open(part, "r+b") as f:
                    if r.status != 206 and not (r.status == 200 and n == 1): raise OSError("no range")
                    f.seek(a); m = 0
                    while m <= b - a:
                        c = r.read(min(1 << 20, b - a + 1 - m))
                        if not c: break
                        if stop: raise OSError("stopped")
                        f.write(c); m += len(c)
                        with L: got[0] += len(c)
                    if m != b - a + 1: raise OSError("short")
                    f.flush(); os.fsync(f.fileno())          # (noted as done only once it is on the disk: after a power cut the piece would be empty)
                with L:
                    done.add(i); st()["ledger"].append({"at": int(time.time() * 1000), "bytes": b - a + 1, "what": what}); wr(sf, {"sha": sha, "done": sorted(done)}); fails[0] = max(0, fails[0] - 1)
            except NoTrust as e:
                with L: no.append(e); fails[0] = 99
            except Exception as e:
                # (gone, or behind a sign-in: asking again changes nothing. A site that gave some of it and then says 403 only wants a pause)
                c = e.code if isinstance(e, urllib.error.HTTPError) else 0; why = "%s is no longer at %s" % (what, host) if c in (404, 410) else "%s is only for people who sign in at %s" % (what, host) if c in (401, 403) and not got[0] else ""
                if why or full(e):
                    with L: no.append(Fail(why) if why else Wait(FULL)); fails[0] = 99
                    return
                with L: fails[0] += 1; todo.append(i)
                time.sleep(0.2 if TEST else 5)
    ts = [threading.Thread(target=work, daemon=True) for _ in range(8 if size > 200 << 20 else 2)]
    for t in ts: t.start()
    last = 0
    while any(t.is_alive() for t in ts):
        time.sleep(0.05 if TEST else 0.5)
        if time.time() - last > 2:
            if not stop and paid(): stop.append(1)              # the PC went over to a phone's connection meanwhile
            last = time.time(); d = min(size, len(done) * P); sp = got[0] / max(1, time.time() - t0)
            say("progress", text=("Downloading %s: %.1f of %.1f GB, %.0f MB/s" % (what, d / GB, size / GB, sp / 1e6) if size >= GB else "Downloading %s: %.0f of %.0f MB, %.0f MB/s" % (what, d / 1e6, size / 1e6, sp / 1e6)), pct=round(100 * d / size))
            if int(last) % 60 < 3: compact(); wr(os.path.join(STATE, "state.json"), st())
    compact(); save()
    if stop and len(done) < n: raise Wait(PAID)
    if no and len(done) < n: raise no[0]
    if len(done) < n: raise Offline(OFF) if gone(True) else Wait("the download of %s kept failing; it goes on later from where it stopped" % what)
    if sha256(part, what) != sha:
        for f in (part, sf): os.remove(f)
        raise Fail("the checksum of %s is wrong: the file was thrown away" % what)
    os.replace(part, dest); os.remove(sf)
def short_of(what, size, free, keep, at):
    """too little room, in words that say what to do"""
    d = os.path.splitdrive(os.path.abspath(at))[0]; n = "%.1f GB" % (size / GB) if size >= GB / 10 else "%d MB" % max(1, round(size / 1e6))
    return "%s needs %s and %d GB have to stay free, but only %.0f GB are free. Free some space on %s" % (what, n, keep, free, "drive " + d if d else "that drive")
def compact():
    """one ledger line per file and day"""
    m = {}
    for x in list(st()["ledger"]):
        if x["at"] < time.time() * 1000 - 60 * DAY * 1000: continue
        k = (x["what"], x["at"] // (DAY * 1000)); y = m.setdefault(k, {"at": x["at"], "bytes": 0, "what": x["what"]}); y["bytes"] += x["bytes"]; y["at"] = max(y["at"], x["at"])
    st()["ledger"] = sorted(m.values(), key=lambda x: x["at"])


# ---------------------------------------------------------------- what is on this PC
def pc(fresh=False):
    """the scan of this PC, kept until it is asked for again"""
    if fresh or not st().get("pc"): st()["pc"] = dict(hw.scan(LLM), at=int(time.time() * 1000)); save()
    return st()["pc"]
def look_again():
    """once a day this PC is looked at by itself, so a new graphics card or more memory is seen. A scan that finds no card where there was one is not
    believed (a driver that is being renewed shows none): for that there is "Look again" on the Setup page"""
    p = st().get("pc")
    if not p or time.time() * 1000 - p.get("at", 0) < DAY * 1000: return
    n = hw.scan(LLM); st()["pc"] = dict(n if hw.card(n) or not hw.card(p) else p, at=int(time.time() * 1000)); save()
def kind():
    """the engine in use here: the owner's choice if it runs on this PC, else the best one"""
    k, p = settings()["engineKind"], pc(); return k if k in [e["kind"] for e in p["engines"]] else p["kind"] or "cpu"
def engine_no(b, k=None): return hw.tag_of(b) if hw.kind_of(b) == (k or kind()) else 0      # 0: not an engine of this kind (or one changed by hand)
def engines_here(k=None):
    """engine folders of this kind, newest first"""
    k = k or kind(); return sorted((d for d in os.listdir(LLM) if hw.kind_of(d) == k and os.path.exists(os.path.join(LLM, d, SERVER))), key=hw.tag_of, reverse=True)
def engine_ok(b):
    """is the engine a card names here?"""
    return hw.plain(b) and os.path.exists(os.path.join(LLM, b, SERVER))
def pick_of(c):
    """the engine the owner picked for this model, as long as its card still uses that kind"""
    p = st()["picks"].get(c["id"]); return p if p and hw.kind_of(c["server"].get("build")) == p["kind"] else None
def picked_kinds():
    """the kinds beside the main one that are kept current as well, because the owner picked them for a model"""
    m, fit = kind(), [e["kind"] for e in pc()["engines"]]; return sorted({p["kind"] for p in map(pick_of, cards()) if p and p["kind"] != m and p["kind"] in fit})
def eng(k=None):
    """what is known about newer builds of a kind"""
    return st()["engine"] if not k or k == kind() else st()["moreEngines"].setdefault(k, {"kind": k})
def wants(c, n, k):
    """may build n of this kind be put on this model? Only a newer one of the kind it uses, and none the owner passed over when picking"""
    return 0 < engine_no(c["server"].get("build", ""), k) < n and n > (pick_of(c) or {}).get("over", 0)
def room(): return hw.room(pc(), kind())
def cards():
    out = []
    for f in sorted(os.listdir(CARDS)) if os.path.isdir(CARDS) else []:
        if f.endswith(".json"):
            c = rd(os.path.join(CARDS, f), None)
            # (one that somebody wrote by hand and that lacks its name, or has a number there, is left out: it must not take the whole page with it)
            word = lambda x: isinstance(x, str) and bool(x)
            if isinstance(c, dict) and isinstance(c.get("server"), dict) and word(c.get("id")) and word(c["server"].get("model")) and isinstance(c["server"].get("build") or "", str) and c.get("kind") != "picture-server": c["_file"] = os.path.join(CARDS, f); out.append(c)
    return out
def rel(p): return p if os.path.isabs(p) is False else (os.path.relpath(p, LLM) if os.path.normcase(p).startswith(os.path.normcase(LLM + os.sep)) else p)
def absp(p): return p if os.path.isabs(p) else os.path.join(LLM, p)
def ver(v): return tuple(int(x) for x in re.findall(r"\d+", v or "")[:3])
def file_sha(p):
    """checksum of a model file, remembered by size and date"""
    s = os.stat(p); k = rel(p); r = st()["files"].get(k)
    if r and r["size"] == s.st_size and r["mtime"] == int(s.st_mtime): return r["sha"]
    h = sha256(p, os.path.basename(p)); st()["files"][k] = {"size": s.st_size, "mtime": int(s.st_mtime), "sha": h}; save(); return h
def sh(args, timeout=120, **k):
    return subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout, creationflags=NOWIN, **k)
def ps(cmd, timeout=60):
    try: return sh(["powershell", "-NoProfile", "-NonInteractive", "-Command", cmd], timeout).stdout.strip()
    except (OSError, subprocess.TimeoutExpired): return ""


# ---------------------------------------------------------------- checks
def check_engine():
    check_kind(kind()); ks, more = picked_kinds(), st()["moreEngines"]
    for k in [x for x in more if x not in ks]: st()["engine"].setdefault("ours", []).extend(more.pop(k).get("ours", []))      # no model uses it any more
    for k in ks: check_kind(k)
PAGES = {}          # release pages read in this run: every kind looks through the same ones
def check_kind(k):
    cs = [c for c in cards() if engine_no(c["server"].get("build", ""), k)]; use = sorted({hw.tag_of(c["server"]["build"]) for c in cs}); best = None
    # a model moved to a newer build by hand does not make that build tested for the others
    cur = max([hw.tag_of(c["server"]["build"]) for c in cs if not pick_of(c)] or use or [0]); settle = settings()["settleDays"] * DAY; cuda = pc().get("cuda") if k == "cuda" else None
    rocm = sorted({m.group(1) for d in os.listdir(LLM) for m in [re.match(r"^rocm-([\d.]+)$", d)] if m}, key=ver)
    # several releases a day: read on until one is old enough
    def releases():
        for page in range(1, 5):
            rs = PAGES[page] = PAGES.get(page) or js(GH + "/repos/ggml-org/llama.cpp/releases?per_page=50&page=%d" % page)
            if not isinstance(rs, list): raise Wait("GitHub gave no release list; trying again later")
            yield from rs
            if best or len(rs) < 50: return
    for r in releases():
        if r.get("draft"): continue          # the project marks every build as a pre-release, so that flag says nothing
        for a in r.get("assets") or []:
            z = hw.zip_for(k, a.get("name", ""), cuda)
            if not z: continue
            age = time.time() - time.mktime(time.strptime(r["published_at"], "%Y-%m-%dT%H:%M:%SZ")) + time.timezone; n, run = z; x = None
            if age < settle or (best and n <= best["n"]): continue
            if "extra" in hw.KINDS[k]:       # NVIDIA's run-time files are a second archive of the same release
                x = next((y for y in r["assets"] if re.match(hw.KINDS[k]["extra"] % re.escape(run), y.get("name", ""))), None)
                if not x: continue
            f = lambda y: {"url": y["browser_download_url"], "size": y["size"], "sha": (y.get("digest") or "").replace("sha256:", "")}
            best = dict(f(a), n=n, tag="b%d" % n, kind=k, rocm=run if k == "rocm" else "", published=r["published_at"][:10], page=r.get("html_url"), extra=[f(x)] if x else [])
    # a newer engine that is already here (put there by hand) goes first: it only needs its test
    here = max([hw.tag_of(d) for d in engines_here(k)] or [0])
    if here > cur and (best is None or here > best["n"]) and (rocm or k != "rocm"): best = {"n": here, "tag": "b%d" % here, "kind": k, "rocm": rocm[-1] if k == "rocm" else "", "url": "", "size": 0, "sha": "0" * 64, "published": "", "page": "", "here": True}
    if k == kind() and st()["engine"].get("kind", "rocm") != k: st()["engine"] = {}
    new = bool(best and best["n"] > cur and (not cs or any(wants(c, best["n"], k) for c in cs))); e = eng(k); e["kind"] = k; e["current"] = "b%d" % cur if cur else ""; e["inUse"] = ["b%d" % x for x in use]
    old = e.get("latest") or {}
    # a build comes out every hour: one is tried a week, and a test under way is finished first
    if new and old.get("n", 0) > cur and best["n"] != old["n"] and (e.get("status") in ("downloaded", "testing", "passed") or e.get("tested", 0) > (time.time() - 7 * DAY) * 1000): return
    if new and e.get("status") == "current" and e.get("tested", 0) > (time.time() - 7 * DAY) * 1000: return
    if new:
        if old.get("n") != best["n"]: e["status"], e["why"], e["results"] = "available", "", {}
        e["latest"] = best
        if by_hand(best): e["status"], e["why"] = "by-hand", by_hand(best)
    elif e.get("status") in (None, "available", "by-hand"): e["status"] = "current"; e["latest"] = best; e["why"] = "You passed over %s when you picked this engine." % best["tag"] if best and best["n"] > cur else ""

def cli_current(k):
    p = rd(os.path.join(LLM, CLIS[k]["home"], "node_modules", *CLIS[k]["pkg"].split("/"), "package.json"), {}); return p.get("version") or ""
def claude_exe(home):
    """Claude's program under `home`: in the package for this system, else where the main one has it (as in util.rs, claude_exe). That one is called
    claude.exe on every system"""
    pk = sysdep.path(home, "node_modules/@anthropic-ai"); w = sysdep.path(sysdep.CLAUDE)
    return next((f for f in (sysdep.path(pk, "claude-code/node_modules/@anthropic-ai", w), os.path.join(pk, w)) if os.path.exists(f)), sysdep.path(pk, "claude-code/bin/claude.exe"))
def codex_cmd(home):
    """how to start the Codex under `home`; None when it is not there"""
    if TEST: f = os.path.join(home, "node_modules", "@openai", "codex", "fake.mjs"); return [sysdep.node(NODE), f] if os.path.exists(f) else None
    f = sysdep.path(home, "node_modules", sysdep.CODEX); return [f] if os.path.exists(f) else None
def codex_env():
    """apart from the owner's sign-in, with nothing of another Codex on this PC"""
    d = os.path.join(STATE, "cli-check", "codex"); os.makedirs(d, exist_ok=True)
    return dict({k: v for k, v in os.environ.items() if not re.match(r"CODEX|OPENAI", k, re.I)}, CODEX_HOME=d)
def check_cli():
    for k, c in CLIS.items():
        cur = cli_current(k); d = js(NPM + "/" + c["pkg"].replace("/", "%2f")); top = (d.get("dist-tags") or {}).get("latest") or ""; when = d.get("time") or {}
        # the newest version that has been out for a couple of days, so a bad or hijacked release has time to be pulled
        old = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(time.time() - settings()["settleDays"] * DAY)); vs = d.get("versions") or {}
        ok = [v for v in vs if re.fullmatch(r"\d+\.\d+\.\d+", v) and ver(v) <= ver(top) and when.get(v, "9") <= old and not vs[v].get("deprecated")]; lat = max(ok, key=ver) if ok else ""
        if not lat and top: lat = cur if re.fullmatch(r"\d+\.\d+\.\d+", cur) else ""
        if not re.fullmatch(r"\d+\.\d+\.\d+", lat): raise Fail("npm gave no usable version of " + c["name"])
        o = st()["clis"].get(k) or {}; r = {"name": c["name"], "current": cur, "latest": lat, "date": ((d.get("time") or {}).get(lat) or "")[:10], "status": "current", "why": ""}
        if ver(lat) > ver(cur):
            r["status"] = "available"
            if o.get("latest") == lat and o.get("status") in ("failed", "waiting"): r["status"], r["why"] = o["status"], o.get("why", "")
            elif not cur: r["status"], r["why"] = "absent", "Not on this PC. It is put here only when you press Install."
            elif ver(lat)[0] != ver(cur)[0]: r["status"], r["why"] = "by-hand", "A new major version: it can change how Vabrik talks to it, so it is not installed by itself."
        st()["clis"][k] = r
    # Antigravity: installed by winget, shared with other tools on this PC: only reported
    agy = shutil.which("agy") or (os.path.expandvars(r"%LOCALAPPDATA%\agy\bin\agy.exe") if NT else os.path.expanduser("~/.local/bin/agy"))
    if not TEST and os.path.exists(agy):
        try: v = re.search(r"\d+\.\d+\.\d+", sh([agy, "--version"], 30).stdout or ""); st()["clis"]["agy"] = {"name": "Antigravity (Gemini)", "current": v.group(0) if v else "?", "latest": "", "status": "reported", "why": "Updates itself through its own installer. Vabrik checks its gate again after a change."}
        except (OSError, subprocess.TimeoutExpired): pass
    new_cli_models(None if TEST else agy)

def new_cli_models(agy):
    """newer versions of the Claude, Codex and Gemini models Vabrik offers, read from the CLIs themselves"""
    known = rd(os.path.join(STATE, "known.json"), []); seen = {(m["provider"], m["id"]) for m in st()["newModels"]}; ids = set(); efforts = {}
    exe = claude_exe(os.path.join(LLM, CLIS["claude"]["home"])); cv = cli_current("claude"); c = st().setdefault("cliIds", {})
    if os.path.exists(exe) and c.get("claude") != cv:
        got = set()
        with open(exe, "rb") as f:
            tail = b""
            while True:
                b = f.read(1 << 24)
                if not b: break
                got |= {m.decode() for m in re.findall(rb"claude-(?:opus|sonnet|haiku|mythos)-\d{1,2}-\d{1,2}(?![\d-])", tail + b)}; tail = b[-64:]
        c["claude"], c["claudeIds"] = cv, sorted(got)
    ids |= {("claude", x) for x in c.get("claudeIds", [])}
    cx, xv = codex_cmd(os.path.join(LLM, CLIS["codex"]["home"])), cli_current("codex")
    if cx and c.get("codex") != xv:
        # the list built into the CLI (asks nobody); what OpenAI does not list for everyone is not offered
        try: ms = json.loads(sh(cx + ["debug", "models", "--bundled"], 60, env=codex_env()).stdout or "{}").get("models") or []; c["codex"], c["codexIds"] = xv, sorted({str(m.get("slug")): str(m.get("display_name") or "") for m in ms if m.get("visibility") == "list"}.items())
        except (OSError, ValueError, AttributeError, subprocess.TimeoutExpired): pass
    names = dict(c.get("codexIds", [])) if cx else {}; ids |= {("codex", x) for x in names}
    if agy and os.path.exists(agy):
        # (each model once for each effort: gemini-4-neon-low, ... -xhigh. Vabrik offers it once, with the efforts it has)
        try:
            for x in re.findall(r"^(gemini-\d[\w.]*-[a-z]+(?:-(?:low|medium|high|xhigh))?)\s", sh([agy, "models"], 40).stdout or "", re.M):
                b, l = re.fullmatch(r"(.*?)(?:-(low|medium|high|xhigh))?", x).groups(); ids.add(("gemini", b)); efforts.setdefault(b, []).extend([l] if l else [])
        except (OSError, subprocess.TimeoutExpired): pass
    def fam(i):
        m = re.match(r"^gpt-(\d+(?:\.\d+)?)-([a-z]+)$", i)
        if m: return ("gpt-" + m.group(2), ver(m.group(1) + ".0"))
        m = re.match(r"^(claude-[a-z]+)-(\d+)-(\d+)$", i) or re.match(r"^gemini-([\d.]+)-([a-z]+(?:-\w+)?)$", i); return None if not m else (m.group(1), (int(m.group(2)), int(m.group(3)))) if i.startswith("claude") else ("gemini-" + m.group(2), ver(m.group(1) + ".0"))
    have = {}
    for k in known:
        f = fam(k.get("id", ""))
        if f: have[f[0]] = max(have.get(f[0], (0, 0)), f[1])
    for p, i in sorted(ids):
        f = fam(i)
        if f and f[0] in have and f[1] > have[f[0]] and (p, i) not in seen:
            label = re.sub(r"(\d) (\d)$", r"\1.\2", " ".join(w.capitalize() for w in i.split("-")))
            if p == "codex": label = re.sub(r"^Gpt (\S+)", r"GPT-\1", label)
            st()["newModels"].append(dict({"provider": p, "id": i, "label": label, "at": int(time.time() * 1000), "status": "offered"}, **({"levels": efforts[i]} if efforts.get(i) else {})))

def repo_info(repo):
    d = js(HF + "/api/models/" + urllib.parse.quote(repo) + "?blobs=true"); files = {}
    for s in d.get("siblings") or []:
        l = s.get("lfs") or {}
        if s["rfilename"].lower().endswith(".gguf") and l.get("sha256"): files[s["rfilename"]] = {"size": l.get("size") or s.get("size") or 0, "sha": l["sha256"]}
    return d, files
def bases(d): return {t.split(":")[-1] for t in d.get("tags") or [] if t.startswith("base_model:")}
def bad(d): return bool(BAD.search(" ".join([d.get("id", "")] + [t for t in d.get("tags") or []])))

def check_mine():
    """is a newer upload of a file we use out? (same place, other content)"""
    seen = {}; mine = {}
    for c in cards():
        p = absp(c["server"]["model"]); seen.setdefault(p, []).append(c["id"])
    for p, ids in seen.items():
        if not os.path.exists(p): continue
        k = os.path.basename(os.path.dirname(p)); src = st().get("origin", {}).get(rel(p)) or {}; repo = src.get("repo") or SOURCES.get(k); r = {"file": rel(p), "cards": ids, "repo": repo, "status": "unknown", "why": "Vabrik does not know where this file came from."}
        old = st()["mine"].get(rel(p)) or {}
        if old.get("eyes"): r["eyes"] = old["eyes"]
        if repo:
            try: d, files = repo_info(repo)
            except Fail as e: r["why"] = str(e); mine[rel(p)] = r; continue
            r["bases"] = sorted(bases(d)); here = file_sha(p); same = [n for n, f in files.items() if f["sha"] == here]; named = [n for n in files if os.path.basename(n) == (src.get("name") or os.path.basename(p))]
            if same: r["status"], r["why"] = "current", ""
            elif named:
                f = files[named[0]]; r.update(status="available", why="The publisher replaced this file (last change %s)." % (d.get("lastModified") or "")[:10], new=dict(f, path=named[0]), verified=bool(old.get("verified") or src))
                if old.get("status") in ("downloaded", "testing", "passed", "failed", "ignored") and (old.get("new") or {}).get("sha") == f["sha"]: r = dict(r, **{x: old[x] for x in ("status", "why", "to", "result") if x in old})
            else: r["why"] = "Not in %s any more, or from another place." % repo
            r["verified"] = bool(same) or bool(old.get("verified")) or bool(src)
            r["eyes"] = e = eyes.offer(sys.modules[__name__], files, p, old.get("eyes"))
            if not r["verified"] and e["status"] == "available": e["why"] = "The publisher has another version of the model file by now, so this part comes only when you ask for it. The test shows whether they fit together."
        mine[rel(p)] = r
    st()["mine"] = mine

def bits(size, params): return size * 8 / params if params else 0
NOMINAL = {"IQ1": 1.9, "Q1": 1.9, "IQ2": 2.5, "Q2": 2.9, "IQ3_XXS": 3.1, "IQ3": 3.5, "Q3": 3.8, "IQ4": 4.4, "Q4": 4.8, "Q5": 5.6, "Q6": 6.6, "Q8": 8.5}
def real_bits(name, size, params):
    """bits per weight. Some models carry big tables beside their weights (Qwen4), and then even a 1-bit file looks like a 5-bit one: the label tells"""
    b = bits(size, params); m = re.findall(r"[-_.]((?:IQ|Q)\d(?:_[A-Z]+)*)", os.path.basename(name), re.I)
    if not m: return b
    n = m[-1].upper(); v = next((NOMINAL[k] for k in sorted(NOMINAL, key=len, reverse=True) if n.startswith(k)), None); return v if v and b > v + 1.2 else b
def pick(files, params, moe, maker, have=None, name=""):
    """the best file for this PC: the largest that fits whole on the card at 3 bits or better, else (mixture of experts only) one split between card and RAM.
    Without a card: the largest that fits in main memory"""
    have = have or room(); most = settings()["maxFileGb"]
    groups = {}; names = [os.path.basename(n) for n in files]
    def extra(b):            # "ple-Qwen4-35B-….gguf" beside "Qwen4-35B-….gguf": a part that goes with the model, whatever its maker calls it
        m = re.match(r"[a-z0-9]+-(.{8})", b); return bool(m) and any(x.startswith(m.group(1)) for x in names)
    for n, f in files.items():
        b = os.path.basename(n)
        if extra(b) or re.search(r"mmproj|mtp|draft|dflash|dspark|eagle|imatrix|ngram|vocab|lora|encoder", b, re.I): continue
        m = re.match(r"(.*)-(\d{5})-of-(\d{5})\.gguf$", n); g = groups.setdefault(m.group(1) if m else n, {"parts": [], "of": int(m.group(3)) if m else 1}); g["parts"].append(dict(f, path=n))
    ok = [dict(g, size=sum(p["size"] for p in g["parts"]), name=n) for n, g in groups.items() if len(g["parts"]) == g["of"]]
    low = 2.6 if maker == "ISTA-DASLab" else 2.95; low = max(low, 3.9) if params and params < 15 * GB else low       # a small model has less to spare
    if TERNARY.search(name) or any(TERNARY.search(n) for n in names): low = 1.5
    bit = lambda g: real_bits(g["name"], g["size"], params); ok = [g for g in ok if not params or low <= bit(g) <= 9.5]
    if have["ram"]:
        fits = [g for g in ok if g["size"] <= min(have["ram"], most) * GB]
        quick = [g for g in fits if params and bit(g) <= 6.7]       # from main memory a bigger file is a slower one
        if fits: return max(quick or fits, key=lambda g: g["size"]), "ram"
    full = [g for g in ok if g["size"] <= min(have["card"], most) * GB]; part = [g for g in ok if g["size"] <= min(have["split"], most) * GB]
    if full and (not params or max(bit(g) for g in full) >= min(low, 2.95) or not moe): return max(full, key=lambda g: g["size"]), "card"
    good = [g for g in part if params and bit(g) <= 5.3]        # what does not fit on the card costs speed, and past 5 bits it buys little
    if moe and part: return (max(good, key=lambda g: g["size"]) if good else min(part, key=lambda g: g["size"])), "split"
    if full: return max(full, key=lambda g: g["size"]), "card"
    if not groups: return None, "no usable model file"
    if not ok and any(len(g["parts"]) != g["of"] for g in groups.values()): return None, "it comes in pieces that need a companion file"
    return None, "too big for this PC at a usable quality"
SIDE = re.compile(r"(?:^|[-_])(med|persona|voice|roleplay|rp|story|translat|ocr|guard|safety|embed|rerank|reward|speech|audio|draft|math|medgemma)", re.I)
def is_moe(name, d): return bool(re.search(r"\bA\d+(\.\d+)?B\b|-A\d+(\.\d+)?B|moe|mixture", name + " " + " ".join(d.get("tags") or []), re.I))

def check_new():
    s = settings(); fs = st()["finds"]; cand = {}; my = {b for m in st()["mine"].values() for b in m.get("bases", [])}; myrepos = {m.get("repo") for m in st()["mine"].values()} | {(o or {}).get("repo") for o in st().get("origin", {}).values()}
    # models already here or tried before: another build of the same one is not news (unless it is one in use, then it may be a better build)
    myrepos |= set(SOURCES.values()); kb = st().setdefault("knownBases", {}); kd = st().setdefault("knownDates", {})
    for r in SOURCES.values():
        if r not in kb or r not in kd:
            try: x = js(HF + "/api/models/" + r); kb[r] = sorted(bases(x)); kd[r] = x.get("createdAt") or ""
            except Fail: kb[r] = []; kd[r] = ""
    owned = ({b for v in kb.values() for b in v} | {b for f in fs.values() if f["status"] not in ("found", "listed", "no-fit") for b in f.get("bases", [])}) - my
    have = {b: max([kd.get(r, "") for r, v in kb.items() if b in v] + [""]) for b in my}    # another build of a model in use is news only when it is newer than ours
    def add(d, trusted):
        i = d.get("id", ""); t = d.get("pipeline_tag")
        if not i or bad(d) or d.get("gated") or d.get("private") or i in myrepos or t not in (None, "text-generation", "image-text-to-text"): return
        if bases(d) & owned and fs.get(i, {}).get("status") in (None, "found", "listed", "no-fit"): return
        if any((d.get("createdAt") or "") <= have[b] for b in bases(d) & my): return
        if (d.get("createdAt") or "") < time.strftime("%Y-%m-%d", time.gmtime(time.time() - 60 * DAY)): return
        c = cand.setdefault(i, {"d": d, "trusted": trusted}); c["trusted"] |= trusted; c["trend"] = max(c.get("trend", 0), d.get("trendingScore") or 0)
    trust = {p.lower() for p in s["publishers"]}; err, miss = None, 0
    for p in s["publishers"]:
        try:
            for d in js(HF + "/api/models?" + urllib.parse.urlencode({"author": p, "filter": "gguf", "sort": "createdAt", "direction": -1, "limit": 12, "full": "true"})): add(d, True)
        except Fail: continue
        except Wait as e:
            err = str(e); miss += 1
            if miss > 3: raise
    for d in js(HF + "/api/models?" + urllib.parse.urlencode({"filter": "gguf", "sort": "trendingScore", "limit": 60})): add(d, d.get("id", "").split("/")[0].lower() in trust)
    # one build per model: the maker's own list order, ISTA's (accuracy-tuned for its size) first
    order = {p.lower(): n for n, p in enumerate(s["publishers"])}; best = {}
    for i, c in cand.items():
        b = min(bases(c["d"]) or {i}); o = (not c["trusted"], order.get(i.split("/")[0].lower(), 99), -(c["d"].get("likes") or 0))
        if b not in best or o < best[b][0]: best[b] = (o, i)
    keep = [i for _, i in best.values()]; keep.sort(key=lambda i: -(cand[i]["trend"] * 3 + (cand[i]["d"].get("likes") or 0)))
    for i in keep[:14]:
        c = cand[i]
        if i in fs and fs[i].get("status") not in ("found", "listed", "no-fit"): continue
        try: d, files = repo_info(i)
        except Fail: continue
        if bad(d) or d.get("gated"): continue
        g = d.get("gguf") or {}; params = g.get("total") or 0; params = params if params > 10 ** 8 else 0; name = i.split("/")[1]; moe = is_moe(name, d); f, how = pick(files, params, moe, i.split("/")[0], name=name); fam = sorted(bases(d) & my)
        r = {"id": i, "name": re.sub(r"[-_]?GGUF$", "", name, flags=re.I), "maker": i.split("/")[0], "trusted": c["trusted"], "created": (d.get("createdAt") or "")[:10], "likes": d.get("likes") or 0, "trend": c["trend"], "arch": g.get("architecture"),
             "params": params, "context": g.get("context_length"), "moe": moe, "bases": sorted(bases(d)), "family": fam, "url": "https://huggingface.co/" + i, "licence": next((t[8:] for t in d.get("tags") or [] if t.startswith("license:")), "")}
        if f: r.update(status="found" if c["trusted"] else "listed", how=how, size=f["size"], bits=round(bits(f["size"], params), 2), parts=f["parts"], file=os.path.basename(f["name"]), eyes=eyes.choose(files, f["name"]) if s["pictures"] else None, why="" if c["trusted"] else "From a publisher that is not on your list.")
        if f and r["status"] == "found":
            if params and params < 10 * GB: r.update(status="listed", why="A small model (%.0fB): not likely to beat what you have, so it is not tried by itself." % (params / GB))
            elif SIDE.search(name): r.update(status="listed", why="Made for a special job, so it is not tried by itself.")
            elif not s["anyLicence"] and not FREE.fullmatch(r["licence"]): r.update(status="listed", why=("Its licence is not a common open one (%s)" % r["licence"] if r["licence"] not in ("", "other") else "Its licence is the maker's own" if r["licence"] else "It names no licence") + ", so it is not fetched by itself. Read it on the model's page; Try it fetches it.")
        elif not f: r.update(status="no-fit", why=how[0].upper() + how[1:] + ".")
        r["score"] = round(math.log1p(r["likes"]) * 10 + min(60, r["trend"] / 5) + (25 if fam else 0) + (10 if how == "card" else 0), 1)
        fs[i] = dict(fs.get(i, {}), **r)
    live = set(keep[:14])
    for i in [i for i, r in fs.items() if r["status"] in ("found", "listed", "no-fit") and i not in live]: del fs[i]

CHECKS = {"engine": ("the llama.cpp engine", check_engine), "cli": ("the CLIs", check_cli), "mine": ("your local models", check_mine), "new": ("Hugging Face for new models", check_new)}
def check(which=None):
    for k, (t, f) in CHECKS.items():
        if which and k not in which: continue
        say("progress", text="Checking " + t, pct=None)
        try: f(); st()["errors"].pop(k, None); st()["checked"][k] = int(time.time() * 1000)
        except Offline as e:            # every other list would say the same; looked at again soon, not in an hour
            for x in which or CHECKS: st()["errors"][x] = str(e); st().setdefault("retry", {})[x] = int(time.time() * 1000) + 300 * 1000
            save(); return
        except (Wait, Fail) as e: st()["errors"][k] = str(e); st().setdefault("retry", {})[k] = int(time.time() * 1000) + 3600 * 1000
        save()
def due():
    h = settings()["everyHours"] * 3600 * 1000; n = time.time() * 1000; s = st()
    return [k for k in CHECKS if n - s["checked"].get(k, 0) >= h and n >= s.get("retry", {}).get(k, 0)]


# ---------------------------------------------------------------- installs: CLIs
def in_use(folder, script=False):
    n = sysdep.uses(folder, script, ps)
    if n is None: raise Wait("Windows does not say which programs are running, so it is not certain that this one is not in use")         # never replaced on a guess
    return n > 0
def smoke_codex(home):
    """its version; it starts with the settings Vabrik gives it; and it says that its own shell and other tools are off then, which Vabrik asks before every turn"""
    cx = codex_cmd(home)
    if not cx: raise Fail("the package came without its program")
    if NT and not TEST:
        sig = sysdep.signer(cx[0], ps)
        if not re.match(r'^Valid\|.*O="?OpenAI', sig): raise Fail("codex.exe is not signed by OpenAI")
    r = sh(cx + ["--version"], 60, env=codex_env()); shell = None; on = set()
    own = rd(os.path.join(STATE, "codex.json"), {}); off = set(own.get("off") or []); err = tempfile.TemporaryFile()
    p = subprocess.Popen(cx + (own.get("args") or ["-c", "features.shell_tool=false"]) + ["app-server"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, creationflags=NOWIN, env=codex_env())
    t = threading.Timer(60, p.kill); t.start()
    try:
        def ask(i, method, params):
            p.stdin.write(json.dumps({"id": i, "method": method, "params": params}).encode() + b"\n"); p.stdin.flush()
            for line in p.stdout:
                try: m = json.loads(line)
                except ValueError: continue
                if m.get("id") == i and "method" not in m: return m.get("result") or {}
            return {}
        ask(1, "initialize", {"clientInfo": {"name": "vabrik", "title": "Vabrik", "version": "1.0.0"}, "capabilities": None})
        p.stdin.write(b'{"method":"initialized"}\n'); cur = None
        for n in range(20):
            d = ask(2 + n, "experimentalFeature/list", {"cursor": cur, "limit": 200})
            for f in d.get("data") or []:
                if f.get("name") == "shell_tool": shell = f.get("enabled")
                if f.get("enabled") and f.get("name") in off: on.add(f["name"])
            cur = d.get("nextCursor")
            if not cur: break
    except OSError: pass
    finally: t.cancel(); p.kill(); p.wait()
    err.seek(0); text = err.read(20000).decode("utf-8", "replace"); err.close()
    said = re.search(r"unknown configuration field `([\w.]+)`", text) or re.search(r"Error: ([\w.]+)[^\n]{0,80} is no longer supported", text)
    if said: raise Fail("this version no longer takes a setting that Vabrik gives it (%s). A Vabrik update may be needed for it" % said[1])
    if shell is not False: raise Fail("this version does not let Vabrik switch its own shell off, so Vabrik could not use it")
    if on: raise Fail("this version keeps tools of its own on (%s), so Vabrik could not use it" % ", ".join(sorted(on)))
    return r
def smoke_cli(k, home, want):
    pk = os.path.join(home, "node_modules", *CLIS[k]["pkg"].split("/")); node = sysdep.node(NODE)
    if k == "claude":
        exe = claude_exe(home)
        if not os.path.exists(exe): raise Fail("the package came without its program")
        if NT and not TEST:
            sig = sysdep.signer(exe, ps)
            if not re.match(r'^Valid\|.*O="?Anthropic, PBC"?', sig): raise Fail("claude.exe is not signed by Anthropic")
        r = sh([exe, "--version"], 60, env=dict(os.environ, DISABLE_AUTOUPDATER="1", CLAUDE_CONFIG_DIR=os.path.join(STATE, "cli-check")))
    elif k == "codex": r = smoke_codex(home)
    else:
        cli = os.path.join(pk, "dist", "bundle", "cli.js"); r = sh([node, cli, "--version"], 60)
        if want in r.stdout + r.stderr:
            # it must still start the way Vabrik starts it, with Vabrik's own extensions, and answer
            ext = [x for n in ("approve.ts", "loopguard.ts") for p in [os.path.join(LLM, "app", "extensions", n)] if os.path.exists(p) for x in ("-e", p)]; ad = os.path.join(STATE, "cli-check", "agent")
            os.makedirs(ad, exist_ok=True); wr(os.path.join(ad, "models.json"), {"providers": {"local": {"baseUrl": "http://127.0.0.1:9/v1", "api": "openai-completions", "apiKey": "local-dummy", "models": [{"id": "check", "name": "check", "contextWindow": 8192, "maxTokens": 1024}]}}})
            p = subprocess.Popen([node, cli, "--offline", "--agent-dir", ad, "--session-dir", os.path.join(ad, "sessions"), "--model", "local/check", "--mode", "rpc"] + ext, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=NOWIN, cwd=ad, env=dict(os.environ, PI_OFFLINE="1", QD_STATE_DIR=ad))
            t = threading.Timer(60, p.kill); t.start(); good = False
            try:
                p.stdin.write(b'{"type":"get_state","id":"1"}\n'); p.stdin.flush()
                for line in p.stdout:
                    try: m = json.loads(line)
                    except ValueError: continue
                    if m.get("type") == "response" and m.get("command") == "get_state": good = m.get("success") is True; break
            finally: t.cancel(); p.kill(); p.wait()
            if not good: raise Fail("Pi %s did not start with Vabrik's extensions" % want)
    if want not in r.stdout + r.stderr: raise Fail("it reported another version than %s" % want)

def npm_why(text):
    """what npm says went wrong: its code and its first reason. (Its last line only names a file with the whole story.) A connection that broke, or a full drive, is not the version's fault"""
    l = [m.group(1).strip() for m in re.finditer(r"^npm (?:error|ERR!)[ \t]+(.+)$", text, re.M)]; code = next((x[5:] for x in l if x.startswith("code ")), "")
    if code == "ENOSPC": return Wait(FULL)
    if re.fullmatch(r"E(NOTFOUND|AI_AGAIN|CONN\w+|TIMEDOUT|NETUNREACH|HOSTUNREACH|IDLETIMEOUT|429|5\d\d)|ERR_SOCKET_\w+", code): return Wait("npm's site did not answer (%s)" % code)
    said = next((x for x in l if not re.match(r"(code|errno|syscall|path|dest|A complete log)\b", x)), "") or next((x.strip() for x in reversed(text.splitlines()) if x.strip()), "no message")
    return Fail("npm could not install it: " + (said + (" (%s)" % code if code and code not in said else ""))[:200])
BUSY = threading.Lock()         # held while folders change places: a stop waits for it
def mend():
    """a swap that was cut off (power loss): put the previous version back, so the CLI is never missing"""
    for c in CLIS.values():
        home = os.path.join(LLM, c["home"]); cur, old = os.path.join(home, "node_modules"), os.path.join(home, "previous", "node_modules")
        if not os.path.exists(cur) and os.path.exists(old): os.rename(old, cur); log("%s was missing after an update that was cut off; the version before it is back." % c["name"])
def swap(home, new):
    """node_modules of `new` takes the place of the one in `home`, which moves to home\\previous"""
    cur, prev = os.path.join(home, "node_modules"), os.path.join(home, "previous"); os.makedirs(prev, exist_ok=True); old = os.path.join(prev, "node_modules")
    if os.path.exists(old): shutil.rmtree(old)
    had = os.path.exists(cur)          # (none yet: a PC that gets it for the first time)
    try:
        if had: os.rename(cur, old)
    except OSError: raise Wait("it is in use right now")
    try: os.rename(os.path.join(new, "node_modules"), cur)
    except OSError:
        if had: os.rename(old, cur)
        raise Wait("the new version could not be moved into place; what was there is unchanged")
def install_cli(k):
    c = CLIS[k]; home = os.path.join(LLM, c["home"]); cur = cli_current(k)
    # (the owner's press on a new PC: nothing was looked up yet, so that comes first, with the same rules)
    if not cur and not (st()["clis"].get(k) or {}).get("latest"): say("progress", text="Looking for the newest version of " + c["name"], pct=None); check_cli(); save()
    r = st()["clis"].get(k) or {}; want = r.get("latest")
    if not want or want == cur: raise Fail("nothing newer to install")
    busy = lambda: in_use(os.path.join(home, "node_modules"), k == "pi")
    if busy(): r["status"], r["why"] = "waiting", "In use right now; it is installed when no session uses it."; save(); raise Wait(c["name"] + " is in use")
    side = os.path.join(STATE, "side", k); shutil.rmtree(side, ignore_errors=True); os.makedirs(side); wr(os.path.join(side, "package.json"), {"private": True})
    say("progress", text="Installing %s %s beside the current one" % (c["name"], want), pct=None)
    try:
        npm = sysdep.npm(NODE); node = sysdep.node(NODE)
        env = dict(os.environ, PATH=os.path.dirname(node) + os.pathsep + os.environ["PATH"], DISABLE_AUTOUPDATER="1")
        p = sh([node, npm, "install", "%s@%s" % (c["pkg"], want), "--save-exact", "--no-audit", "--no-fund", "--registry", NPM], 900, cwd=side, env=env)
        if p.returncode: raise npm_why(p.stderr)
        smoke_cli(k, side, want)
        if busy(): raise Wait(c["name"] + " is in use")
        BUSY.acquire(); swap(home, side)
        try: smoke_cli(k, home, want)
        except Exception as x:          # (also a check that did not come to its end: a virus scanner holds the new program, say)
            back, now = os.path.join(home, "previous", "node_modules"), os.path.join(home, "node_modules")
            for n in range(20):
                shutil.rmtree(now, ignore_errors=True)
                if not os.path.exists(back) or not os.path.exists(now): break
                time.sleep(0.5)
            if os.path.exists(back): os.rename(back, now)
            raise x if isinstance(x, (Fail, Wait)) else Fail("it could not be checked (%s)" % ("it did not answer in time" if isinstance(x, subprocess.TimeoutExpired) else repr(x)[:120]))
        if k == "pi":
            pj = rd(os.path.join(home, "package.json"), {}); pj.setdefault("dependencies", {})[c["pkg"]] = "^" + want; wr(os.path.join(home, "package.json"), pj)
        r.update(current=want, status="current", why=""); note("cli", "%s updated from %s to %s." % (c["name"], cur or "none", want), kind="cli", key=k, was=cur, now=want)
    except Fail as e: r["status"], r["why"] = "failed", str(e); note("cli", "%s %s was not installed: %s. The version you had is unchanged." % (c["name"], want, e)); raise
    except Wait as e: r["status"], r["why"] = "waiting", str(e); save(); raise
    finally:
        if BUSY.locked(): BUSY.release()
        shutil.rmtree(side, ignore_errors=True)
    if k in ("claude", "codex"):
        try: new_cli_models(None); save()
        except OSError: pass


# ---------------------------------------------------------------- downloads and unpacking
def engine_name(l): return hw.KINDS[l.get("kind", "rocm")]["dir"] + l["tag"]
def engine_dir(l): return os.path.join(LLM, engine_name(l))
def by_hand(l):
    """why this engine cannot be put here by itself; empty if it can. Asked when it is found and again before it is fetched"""
    if l.get("kind") == "rocm":
        have = sorted({m.group(1) for d in os.listdir(LLM) for m in [re.match(r"^rocm-([\d.]+)$", d)] if m}, key=ver)
        if hw.rocm_missing(LLM): return "This engine needs AMD's ROCm %s libraries, and this PC does not have all of them (missing: %s)." % (l["rocm"], ", ".join(hw.rocm_missing(LLM)))
        if have and l["rocm"] not in have: return "This engine is built for ROCm %s; this PC has %s. The ROCm libraries have to be updated first." % (l["rocm"], ", ".join(have))
    return "" if all(re.fullmatch(r"[0-9a-f]{64}", x["sha"]) for x in [l] + l.get("extra", [])) else "GitHub lists no checksum for this file."
def unpack(z, to):
    """the files of an archive into `to`, without a single top folder if it has one"""
    tmp = to + ".unpack"; shutil.rmtree(tmp, ignore_errors=True)
    out = lambda n: n.startswith(("/", "\\")) or ".." in re.split(r"[\\/]", n) or ":" in n
    if tarfile.is_tarfile(z):
        # (Linux: with second names for the same file, which have to stay in the folder as well)
        with tarfile.open(z) as f:
            for m in f.getmembers():
                if out(m.name) or (m.issym() or m.islnk()) and out(m.linkname) or not (m.isfile() or m.isdir() or m.issym() or m.islnk()): raise Fail("the engine archive has a path that leaves its folder")
            f.extractall(tmp, filter="data")
    else:
        with zipfile.ZipFile(z) as f:
            if any(map(out, f.namelist())): raise Fail("the engine archive has a path that leaves its folder")
            f.extractall(tmp)
            if not NT:         # (a zip keeps who may start a file apart from its content)
                for i in f.infolist():
                    if i.external_attr >> 16 & 0o111: os.chmod(os.path.join(tmp, i.filename), 0o755)
    sub = os.listdir(tmp); src = os.path.join(tmp, sub[0]) if len(sub) == 1 and os.path.isdir(os.path.join(tmp, sub[0])) else tmp; os.makedirs(to, exist_ok=True)
    for n in os.listdir(src): os.rename(os.path.join(src, n), os.path.join(to, n))
    shutil.rmtree(tmp, ignore_errors=True)
def put_there(new, d):
    """a folder that is whole now takes its place. What is left there of one that lost its program (a virus scanner took it) goes; and a scanner that still looks at the new files gets a moment"""
    for i in range(20):
        shutil.rmtree(d, ignore_errors=True)
        try: os.rename(new, d); return
        except OSError:
            if i == 19: raise
            time.sleep(0.02 if TEST else 0.5)
def ask_engine(build, what):
    """run it for one line of information; no model, no port"""
    return sh([os.path.join(LLM, build, SERVER), what], 90, env=dict(os.environ, PATH=os.pathsep.join(hw.path_dirs(LLM, build) + [os.environ["PATH"]])))
def engine_starts(build):
    """does it run on this PC and see the card? Returns what is wrong, or nothing"""
    try: v = ask_engine(build, "--version"); d = ask_engine(build, "--list-devices")
    except (OSError, subprocess.TimeoutExpired): return "it does not start on this PC"
    if str(hw.tag_of(build)) not in v.stdout + v.stderr: return "it does not start on this PC (error %s)" % hex(v.returncode & 0xffffffff)
    if hw.KINDS[hw.kind_of(build)]["device"] and not re.search(r"(%s)\d+:" % "|".join(v["device"] for v in hw.KINDS.values() if v["device"]), d.stdout + d.stderr): return "it starts but does not see the graphics card"
    return ""
PIN = {"cuda": "CUDA_VISIBLE_DEVICES", "rocm": "HIP_VISIBLE_DEVICES", "vulkan": "GGML_VK_VISIBLE_DEVICES"}
def devices(build, **env):
    """the graphics cards the engine itself lists, in its own order: [{i, name, mib}]. No model is loaded"""
    e = {k: v for k, v in os.environ.items() if k.upper() not in PIN.values()}; e["PATH"] = os.pathsep.join(hw.path_dirs(LLM, build) + [os.environ["PATH"]]); e.update(env)
    exe = [sys.executable, os.environ["UPD_DEVICES"], build] if TEST and os.environ.get("UPD_DEVICES") else [os.path.join(LLM, build, SERVER)]
    try: r = sh(exe + ["--list-devices"], 90, env=e)
    except (OSError, subprocess.TimeoutExpired): return []
    return [{"i": int(m.group(1)), "name": m.group(2), "mib": int(m.group(3))} for m in re.finditer(r"^\s*(?:CUDA|ROCm|Vulkan)(\d+):\s*(.+?)\s*\((\d+) MiB,", r.stdout + "\n" + r.stderr, re.M)]
def pin(build):
    """the setting that keeps a model on the biggest graphics card, as {name: number}; {} when the engine sees only one, None when it cannot be told.
    The number is never guessed: the engine is started again with it and has to list that card alone (Vulkan also counts cards it does not list)"""
    k = hw.kind_of(build); c = hw.card(pc())
    if k not in PIN or not c: return {}
    l = devices(build)
    if len(l) < 2: return {}
    word = lambda s: " ".join(re.findall(r"[a-z0-9]+", re.sub(r"\((r|tm)\)|nvidia|amd|intel|graphics", "", s.lower())))
    want = [d for d in l if word(d["name"]) == word(c["name"])] or [d for d in l if abs(d["mib"] / 1024 - c["gb"]) < 0.1 * c["gb"]]
    if len({d["name"] for d in want}) != 1: return None
    w = max(want, key=lambda d: d["mib"])
    for n in [w["i"]] + [n for n in range(len(l) + 4) if n != w["i"]]:
        o = devices(build, **{PIN[k]: str(n)})
        if len(o) == 1 and (o[0]["name"], o[0]["mib"]) == (w["name"], w["mib"]): return {PIN[k]: str(n)}
    return None
def get_engine(k=None, asked=False):
    e = eng(k); l = e.get("latest") or {}; d = engine_dir(l)
    if not os.path.exists(os.path.join(d, SERVER)):
        if by_hand(l): raise Fail(by_hand(l))
        tmp = d + ".new"; shutil.rmtree(tmp, ignore_errors=True); zs = []
        for x in [l] + l.get("extra", []):
            z = os.path.join(LLM, "dl", "engine", l["tag"] + "-" + os.path.basename(urllib.parse.urlsplit(x["url"]).path)); fetch(x["url"], z, x["sha"], x["size"], "llama.cpp " + l["tag"], asked); zs.append(z)
        for z in zs: unpack(z, tmp)
        put_there(tmp, d)
        for z in zs: os.remove(z)
        e.setdefault("ours", []).append(engine_name(l))
    if not TEST:
        w = engine_starts(engine_name(l))
        if w: raise Fail("the new engine: " + w)
    e["status"], e["why"] = "downloaded", "Waiting for its test."; save()
def slug(t): return re.sub(r"-+", "-", re.sub(r"[^a-z0-9]+", "-", t.lower())).strip("-")
def get_model(i):
    f = st()["finds"][i]
    if BAD.search(i) and not f.get("own"): raise Fail("this build is not fetched by itself. Add it with its link: Add a model")
    if f["size"] > settings()["maxFileGb"] * GB: raise Fail("it is bigger than your limit of %d GB per model" % settings()["maxFileGb"])
    if month_gb() + f["size"] / GB > settings()["monthlyGb"] and not f.get("asked"): raise Wait("your monthly download limit (%d GB) is used up" % settings()["monthlyGb"])
    if not f.get("parts"): raise Fail("its file is no longer on this PC (%s)" % (f.get("model") or f.get("file") or "no name"))
    d = os.path.join(MODELS, slug(f["maker"] + "-" + f["name"])[:60]); f["dir"] = rel(d); f["status"] = "downloading"; f.setdefault("started", int(time.time() * 1000)); save(); ps_ = sorted(f["parts"], key=lambda p: p["path"])
    for p in ps_: fetch(HF + "/%s/resolve/main/%s" % (i, urllib.parse.quote(p["path"])), os.path.join(d, os.path.basename(p["path"])), p["sha"], p["size"], os.path.basename(p["path"]))
    m = rel(os.path.join(d, os.path.basename(ps_[0]["path"]))); f.update(status="downloaded", model=m, why="Waiting for its test.", mine=True); st().setdefault("origin", {})[m] = {"repo": i, "name": os.path.basename(ps_[0]["path"])}; get_eyes(i); note("model", "%s downloaded (%.1f GB)." % (f["name"], f["size"] / GB))
def get_eyes(i):
    """the picture part of a new model, beside it. The model does not wait for it and does not fail with it"""
    f = st()["finds"][i]; e = f.get("eyes")
    if not e or e.get("file") or e.get("off") or not f.get("dir"): return
    try: eyes.fetch(sys.modules[__name__], i, e, absp(f["dir"]), bool(f.get("asked")))
    except (Fail, Wait) as x: eyes.off(e, "Its picture part was not fetched: %s." % x)
    save()
def get_mine(k):
    m = st()["mine"][k]; n = m["new"]; d = os.path.join(os.path.dirname(absp(k)), "upd-" + n["sha"][:8]); m["status"] = "available"
    if n["size"] > settings()["maxFileGb"] * GB: raise Fail("it is bigger than your limit of %d GB per model" % settings()["maxFileGb"])
    if month_gb() + n["size"] / GB > settings()["monthlyGb"]: raise Wait("your monthly download limit (%d GB) is used up" % settings()["monthlyGb"])
    if re.search(r"-0000\d-of-0000[2-9]", n["path"]) and any(re.match(re.escape(re.sub(r"-0000\d-of-.*", "", os.path.basename(n["path"]))) + r"-00002-of-", f) for f in os.listdir(os.path.dirname(absp(k)))): m["status"], m["why"] = "by-hand", "This model comes in several pieces: updating it is a job by hand."; save(); raise Fail(m["why"])
    p = os.path.join(d, os.path.basename(n["path"])); fetch(HF + "/%s/resolve/main/%s" % (m["repo"], urllib.parse.quote(n["path"])), p, n["sha"], n["size"], os.path.basename(p))
    m.update(status="downloaded", why="Waiting for its test.", to=rel(p)); st().setdefault("origin", {})[rel(p)] = {"repo": m["repo"], "name": os.path.basename(p)}; note("model", "A newer %s was downloaded." % os.path.basename(p))


# ---------------------------------------------------------------- trials
def lab():
    for p in (os.path.join(LLM, "lab"), os.path.join(LLM, "lab", "lcb")):
        if p not in sys.path: sys.path.insert(0, p)
    import qlab, lcb; return qlab, lcb
def busy(programs, image=None):
    """a model server among the programs that run: llama.cpp's or the one that makes pictures (a test names its own)"""
    return any(l.lower().startswith('"%s"' % x) for l in programs.splitlines() for x in ([image.lower()] if image else [SERVER, sysdep.exe("sd-server")]))
def quiet():
    """nothing else uses the card. Vabrik's own models are asked about before this starts, so what runs here belongs to another program: its name is said"""
    own = TEST and os.environ.get("UPD_IMAGE"); l = sysdep.running()
    if busy(l, own):
        n = next(x for x in ([own] if own else [SERVER, sysdep.exe("sd-server")]) if busy(l, x)); t = ps("(Get-Process -Name '%s' -ErrorAction SilentlyContinue | Sort-Object StartTime | Select-Object -First 1).StartTime.ToString('HH:mm')" % os.path.splitext(n)[0], 20) if os.name == "nt" and re.fullmatch(r"[\w.-]+", n) else ""
        raise Busy("a model is running on this PC (%s%s)" % (n, ", since " + t if re.fullmatch(r"\d\d:\d\d", t) else ""))
    # a PC whose labs share the card has a switch for it (qwen-mode.ps1); any other PC has none and needs none
    if os.path.exists(os.path.join(LLM, "qwen-mode.ps1")) and not os.path.exists(os.path.join(LLM, "state", "qwen-mode.on")): raise Busy("model mode is off: the graphics card is kept for other work")
    c = hw.card(pc())
    if kind() == "cpu" or not c: return
    q, _ = lab(); v = q.vram_mib()[0]
    if v > max(1800, c["gb"] * 1024 * 0.2): raise Busy("something else is using the graphics card (%.1f GB)" % (v / 1024))
WORDS = ["PELICAN-42", "GRANITE-17", "MARIGOLD-88"]
def sane(cfg, nothink):
    """three code words spread over a long prompt, repeated back in order, plus an exact copy: catches wrong output that speed tests do not"""
    q, _ = lab(); p, _t = q.start("upd-sane", cfg)
    if not p: return "the model did not start"
    try:
        a = cfg["args"]; ctx = int(a[a.index("-c") + 1]) if "-c" in a else 131072; base = q.long_prompt().split("\n\nReply with")[0][:max(4000, int((ctx - 5000) * 2))]; n = len(base) // 4; parts = [base[i * n:(i + 1) * n] for i in range(4)]
        text = parts[0] + "".join("\n\n# NOTE: code word %d is %s\n\n" % (i + 1, w) + parts[i + 1] for i, w in enumerate(WORDS))
        r = q.chat(text + "\n\nThree notes in these files each give a code word. Write the three code words in order, separated by spaces, and nothing else.", 4000, **nothink); a = r["out"]
        if [a.find(w) for w in WORDS] != sorted(a.find(w) for w in WORDS) or any(w not in a for w in WORDS): return "it misread a long prompt (answered: %s)" % a.strip()[:80]
        r = q.chat("Copy this line exactly, with nothing before or after it:\nzq7#Kd-19 [alpha|beta] = {0x3F: 'naïve café', 12: \"tab\\t\"};", 2000, **nothink)
        if "zq7#Kd-19 [alpha|beta] = {0x3F: 'naïve café', 12: \"tab\\t\"};" not in r["out"]: return "it could not copy a line exactly (answered: %s)" % r["out"].strip()[:80]
        return ""
    except Exception as e: return "it failed while answering (%s)" % repr(e)[:100]
    finally: q.stop(p)
def nothink_of(c):
    a = c.get("api") or {}; lv = a.get("thinkingLevels") or []; m = a.get("thinkingLevelMap") or {}; first = m.get(lv[0]) or lv[0] if lv else ""
    return {"chat_template_kwargs": {"enable_thinking": False}} if not lv or first == "off" else {"chat_template_kwargs": {"reasoning_effort": first}}
def mean(r): return sum(r.get(k) or 0 for k in ("prose_tps", "python_tps", "edit_tps")) / 3
def cfg_of(c, **over):
    s = dict(c["server"], **over)
    if not hw.plain(s["build"]): raise Fail("the engine on its card is not a folder of Vabrik")
    return {"build": s["build"], "model": s["model"], "args": list(s["args"]), "env": s.get("env") or {}, "nothink": nothink_of(c)}
KEPT = ("prose_tps", "python_tps", "edit_tps", "prefill_tps", "vram_mib", "vram_other_mib", "ram_ws_mib")
def compare(c, over, res, names=None):
    """the card as it is against the card with `over` (a new engine or file): right answers first, then speed and memory"""
    q, _ = lab(); nt = nothink_of(c); r = res.setdefault(c["id"], {})
    if "bad" not in r: say("progress", text="Testing %s: answers" % c["label"], pct=None); r["bad"] = sane(cfg_of(c, **over), nt); save()
    if r["bad"]: r["ok"] = False; r["text"] = r["bad"]; return
    for k, o in (("old", {}), ("new", over)):
        if k in r: continue
        say("progress", text="Testing %s: speed %s" % (c["label"], (names or {}).get(k) or "of the %s version" % k), pct=None); x = q.speed("upd-" + k, cfg_of(c, **o))
        if x.get("error"):
            if k == "new": r.update(ok=False, text=str(x["error"])[:150]); return
            raise Fail("the current version of %s did not run: %s" % (c["label"], str(x["error"])[:120]))
        r[k] = {z: x.get(z) for z in KEPT}; save()
    a, b = mean(r["old"]), mean(r["new"]); pa, pb = r["old"].get("prefill_tps") or 1, r["new"].get("prefill_tps") or 0; r["ok"] = b >= 0.95 * a and pb >= 0.9 * pa
    r["text"] = "%.0f -> %.0f tokens/s, reading %.0f -> %.0f" % (a, b, pa, pb) + ("" if r["ok"] else ": slower, so it stays as it was")
def set_card(c, **over):
    p = c["_file"]; v = rd(p, None); bk = os.path.join(STATE, "backup"); os.makedirs(bk, exist_ok=True); shutil.copy2(p, os.path.join(bk, "%s-%d.json" % (c["id"], int(time.time())))); was = {k: v["server"].get(k) for k in over}; v["server"].update(over); v["server"] = {k: x for k, x in v["server"].items() if x is not None or k not in over}; wr(p, v); return was
def tag_name(l, k): return l["tag"] if k == kind() else hw.words(engine_name(l))
def trial_engine(k=None):
    k = k or kind(); e = eng(k); l = e["latest"]; b = engine_name(l); todo = [c for c in cards() if wants(c, l["n"], k)]
    if not todo: e.update(status="current", why="No model needs it now."); save(); return
    quiet(); e["status"], e["why"] = "testing", ""; res = e.setdefault("results", {}); save()
    for c in todo:
        if "ok" not in res.get(c["id"], {}): compare(c, {"build": b}, res); save()
    good = [c["id"] for c in todo if res[c["id"]].get("ok")]; e["good"] = good; e["tested"] = int(time.time() * 1000); e["status"] = "passed" if good else "failed"; e["why"] = "Better or equal for %d of %d models." % (len(good), len(todo)); note("engine", "Engine %s tested: %s" % (tag_name(l, k), e["why"]))
    if good and settings()["autoEngine"]: install_engine(k)
def install_engine(k=None):
    k = k or kind(); e = eng(k); l = e["latest"]; b = engine_name(l); ch = {}
    if e.get("status") != "passed": raise Fail("the new engine has not passed its test yet")
    for c in cards():
        if c["id"] in e.get("good", []) and wants(c, l["n"], k): ch[c["id"]] = dict(set_card(c, build=b), now=b)       # (its engine may have been picked by hand since the test)
    if not ch: raise Fail("none of the models it was tested with needs it now")
    e.update(status="current", current=l["tag"], why=""); note("engine", "Engine %s is now used by %s." % (tag_name(l, k), ", ".join(ch)), kind="card", cards=ch)
    # engines this tool downloaded itself, that no model uses and that "undo" does not need, are deleted: each is over a gigabyte
    keep = {c["server"].get("build") for c in cards()} | {w["build"] for w in ch.values()} | {b} | {t["build"] for t in st()["tries"].values() if t["status"] in ("testing", "waits", "ready")}
    keep |= set({i: None if h.get("undone") else w["build"] for h in st()["history"] if h["what"] == "pick" and h.get("cards") for i, w in h["cards"].items()}.values())       # a model's last pick can be undone
    for t in list(e.get("ours", [])):
        n = t if hw.kind_of(t) else "llama.cpp-rocm-" + t          # (older lists hold only the number)
        if n not in keep and hw.kind_of(n):
            shutil.rmtree(os.path.join(LLM, n), ignore_errors=True)
            if not os.path.exists(os.path.join(LLM, n)): e["ours"].remove(t); log("Engine %s deleted: nothing uses it." % n)
# ---- another engine for one model: tried when the owner asks, used when the owner says so
OPTION = re.compile(r"--?[A-Za-z]")
def options_of(b):
    """the options an engine lists as its own; None if it does not say"""
    try:
        if TEST:
            with open(os.path.join(LLM, b, "help.txt"), encoding="utf-8") as f: t = f.read()
        else: r = ask_engine(b, "--help"); t = r.stdout + r.stderr
    except (OSError, subprocess.TimeoutExpired): return None
    o = {x for m in re.finditer(r"^(--?[A-Za-z][\w-]*(?:\s*,\s*--?[A-Za-z][\w-]*)*)", t, re.M) for x in re.split(r"\s*,\s*", m.group(1))}; return o if "--ctx-size" in o else None
def grouped(args):
    """every option together with its values"""
    out = []
    for a in args:
        if OPTION.match(str(a)) or not out: out.append([a])
        else: out[-1].append(a)
    return out
def fitted(c, b):
    """what changes on the card for engine `b`: the engine, and the options it does not know are left out. Ones left out for the engine in use, which
    this one does know, come back. Returns (changes, names left out, names put back, all options, the ones used)"""
    k, known, s, p = hw.kind_of(b), options_of(b), c["server"], pick_of(c) or {}; now = {"args": list(s.get("args") or []), "env": dict(s.get("env") or {})}
    full = p["full"] if p.get("full") and p.get("left") == now else now
    ok = lambda g: not (known and OPTION.match(str(g[0])) and str(g[0]).split("=")[0] not in known) and not any(hw.foreign(k, str(x), "device") for x in g)
    left = {"args": [x for g in grouped(full["args"]) if ok(g) for x in g], "env": {n: v for n, v in full["env"].items() if not hw.foreign(k, n, "env")}}
    ga, gb_ = grouped(now["args"]), grouped(left["args"]); diff = lambda a, b_, x, y: [str(g[0]) for g in a if g not in b_] + [n for n in x if n not in y]
    gone, back = diff(ga, gb_, now["env"], left["env"]), diff(gb_, ga, left["env"], now["env"])
    # the setup kept it on one of several graphics cards: it stays there, in the words of this engine
    was = next((f["pin"] for f in st()["finds"].values() if f.get("card") == c["id"] and f.get("pin")), {})
    if was and was.items() <= full["env"].items() and not any(n in left["env"] for n in PIN.values()):
        one = pin(b) or {}; left["env"].update(one); gone = [n for n in gone if not one or n not in PIN.values()]
    # the engine it has sees one card and this one lists more (Vulkan also lists the graphics built into the processor, with all of main memory): it stays
    # on the real one by name. (On an RTX 3080 Ti beside AMD's built-in graphics the speed was the same without this, so there the engine chose right by itself)
    elif not any(n in x["env"] for x in (full, left) for n in PIN.values()) and len(devices(s.get("build") or "")) < 2: left["env"].update(pin(b) or {})
    return dict({"build": b}, **{x: left[x] for x in left if left[x] != now[x]}), gone, back, full, left
def said(b, r):
    """one engine's result in one line"""
    if r.get("gone"): return "%s: %s" % (hw.words(b), r["gone"])
    n = lambda x: format(r.get(x) or 0, ",.0f"); l = ["writes code at %s tokens/s" % n("python_tps"), "text at %s" % n("prose_tps"), "reads at %s" % n("prefill_tps")]; v = (r.get("vram_mib") or 0) - max(0, r.get("vram_other_mib") or 0)
    if v > 100: l.append("%.1f GB on the graphics card" % (v / 1024))
    if (r.get("ram_ws_mib") or 0) > 0: l.append("%.1f GB of main memory" % (r["ram_ws_mib"] / 1024))
    return "%s: %s" % (hw.words(b), ", ".join(l))
def judged(old, new, b):
    if old.get("gone"): return "It works on %s." % hw.words(b)
    def more(x, y, t):
        f = y / x if x else 1.0; return "" if 0.95 < f < 1.05 else "%s %.0f%% %s" % (t, abs(f - 1) * 100, "faster" if f > 1 else "slower")
    l = [x for x in (more(mean(old), mean(new), "writes"), more(old.get("prefill_tps"), new.get("prefill_tps") or 0, "reads")) if x]; return "%s %s." % (hw.words(b), " and ".join(l) if l else "is about as fast")
def log_error(name):
    """the first error in the log of a model that did not start"""
    try:
        with open(os.path.join(lab()[0].HERE, "logs", name + ".log"), encoding="utf-8", errors="replace") as f: return next((" (its log: %s)" % l.strip()[:160] for l in f if re.search(r"\berror\b", l, re.I)), "")
    except OSError: return ""
def card_of(i):
    c = next((c for c in cards() if c["id"] == i), None)
    if not c: raise Fail("there is no local model by that name in your list")
    return c
def try_engine(i, b):
    """the model on another engine that is on this PC: it has to start and answer right, then both are measured. Nothing changes: the owner decides"""
    c = card_of(i); s = c["server"]; was = s.get("build") or ""; k = hw.kind_of(b); t = st()["tries"].get(i) or {}
    if not k or b not in engines_here(k): raise Fail("that engine is not on this PC")
    if k not in [e["kind"] for e in pc()["engines"]]: raise Fail("%s does not run on this PC" % hw.words(b))
    if b == was: raise Fail("%s uses %s already" % (c["label"], hw.words(b)))
    if t.get("build") != b or t.get("had") != s or t["status"] not in ("testing", "waits"): t = st()["tries"][i] = {"build": b, "had": copy.deepcopy(s), "at": int(time.time() * 1000), "res": {}}
    t.update(status="testing", why=""); save(); r = t["res"].setdefault(i, {}); names = {"old": "on " + hw.words(was), "new": "on " + hw.words(b)}
    try:
        quiet(); say("progress", text="Testing %s %s" % (c["label"], names["new"]), pct=None); w = "" if TEST else engine_starts(b)
        if not w:
            if "over" not in t: t["over"], t["dropped"], t["back"], t["full"], t["left"] = fitted(c, b); save()
            if not engine_ok(was): r["old"] = {"gone": "no longer on this PC"}
            try: compare(c, t["over"], t["res"], names)
            except Fail: r["old"] = {"gone": "the model does not run on it now"}; compare(c, t["over"], t["res"], names)       # the engine in use does not work: the other one may
            if r["bad"]: w = r["bad"] + (log_error("upd-sane") if r["bad"] == "the model did not start" else "")
            elif "new" not in r: w = "it stopped while it was measured (%s)" % r.get("text")
    except Wait as e: t.update(status="waits", why=str(e)); save(); raise
    if w: t.update(status="bad", why="%s does not work on %s: %s. It stays on %s." % (c["label"], hw.words(b), w, hw.words(was))); note("pick", t["why"]); return
    t.update(status="ready", lines=[said(was, r["old"]), said(b, r["new"])], verdict=judged(r["old"], r["new"], b)); note("pick", "%s was tried on another engine. %s." % (c["label"], "; ".join(t["lines"])))
def use_engine(i):
    c = card_of(i); t = st()["tries"].get(i) or {}; b = t.get("build"); k = hw.kind_of(b)
    if t.get("status") != "ready": raise Fail("it has not been tested on another engine yet")
    if t["had"] != c["server"]: raise Fail("this model's settings have changed since the test: test it again")
    if not k or b not in engines_here(k): raise Fail("that engine is no longer on this PC")
    p = {"kind": k, "build": b, "at": int(time.time() * 1000), "over": max(hw.tag_of(x) for x in engines_here(k))}; old = st()["picks"].get(i)
    if t["full"] != t["left"]: p.update(full=t["full"], left=t["left"])
    ch = {i: dict(set_card(c, **t["over"]), now=b)}; st()["picks"][i] = p
    for e in [st()["engine"]] + list(st()["moreEngines"].values()): (e.get("results") or {}).pop(i, None)          # what was tested for this model was tested against its engine from before
    x = lambda l, w: " %s: %s." % (w, ", ".join(l)) if l else ""
    n = note("pick", "%s runs on %s from its next start (before: %s).%s%s" % (c["label"], hw.words(b), hw.words(ch[i]["build"]), x(t["dropped"], "Left out, because this engine does not know them"), x(t["back"], "Put back, because it does")), kind="card", cards=ch, picks={i: old})
    t.update(status="used", n=n)
def engines_view():
    """the local models with the engine each uses, the engines here that could run them, and how a test of another one went"""
    p = st().get("pc") or {}; fit = [e["kind"] for e in p.get("engines") or []]; here = {k: engines_here(k) for k in fit}; out = []
    for c in cards():
        b = c["server"].get("build") or ""; t = st()["tries"].get(c["id"]) or {}
        if t and (t["build"] != b if t["status"] == "used" else t["had"] != c["server"]): t = {}           # about another engine or other settings than it has now
        out.append({"id": c["id"], "label": c.get("label") or c["id"], "build": b, "name": hw.words(b), "here": engine_ok(b), "picked": bool(pick_of(c)),
                    "try": dict({x: t.get(x) for x in ("status", "build", "why", "lines", "verdict", "dropped", "back", "n")}, name=hw.words(t["build"])) if t else None})
    return {"scanned": bool(p), "cards": out, "options": [{"build": b, "name": hw.words(b)} for k in fit for b in here[k]], "none": [hw.KINDS[k]["short"] for k in fit if not here[k]]}

def trial_mine(k):
    m = st()["mine"][k]; quiet(); m["status"] = "testing"; res = m.setdefault("result", {}); save(); cs = [c for c in cards() if absp(c["server"]["model"]) == absp(k)]
    for c in cs:
        if "ok" not in res.get(c["id"], {}): compare(c, {"model": m["to"]}, res); save()
    ok = bool(cs) and all(res[c["id"]].get("ok") for c in cs); m["status"] = "passed" if ok else "failed"; m["why"] = "; ".join("%s: %s" % (c["label"], res[c["id"]].get("text")) for c in cs); note("model", "New upload of %s tested: %s" % (os.path.basename(k), "passed" if ok else "not better"))
    if ok and settings()["autoMine"]: install_mine(k)
def install_mine(k):
    m = st()["mine"][k]; ch = {}
    if m.get("status") != "passed": raise Fail("the new file has not passed its test yet")
    for c in cards():
        if absp(c["server"]["model"]) == absp(k): ch[c["id"]] = dict(set_card(c, model=m["to"]), now=m["to"])
    m["status"] = "installed"; note("model", "%s now use%s the newer %s. The old file is kept." % (", ".join(ch), "s" if len(ch) == 1 else "", os.path.basename(k)), kind="card", cards=ch)

DIAG = ["arc196_a", "abc400_e", "abc400_c", "3777", "abc400_g", "abc400_d", "3765", "3793"]
def suite_plan():
    """the 40: eight diagnostic problems with two seeds, and 24 more (12 medium, 12 hard) with one"""
    _, lcb = lab(); pr = [p for p in lcb.load() if str(p["question_id"]) not in DIAG]; more = [str(p["question_id"]) for d in ("medium", "hard") for p in [x for x in pr if x.get("difficulty") == d][:12]]
    return [("s1", 1, DIAG), ("s2", 2, DIAG), ("w1", 1, more[:8]), ("w2", 1, more[8:16]), ("w3", 1, more[16:])]
def suite_rows(tag):
    q, _ = lab(); rows = {}
    try:
        for l in open(os.path.join(q.HERE, "quality.jsonl"), encoding="utf-8"):
            if tag in l:
                r = json.loads(l)
                if r.get("tag", "").rsplit("-", 1)[0] == tag and "request error" not in (r.get("why") or ""): rows[(r["tag"], r["qid"])] = r
    except OSError: pass
    return rows
KNOWN = {"glimmer15-131k": (31, 40, 257), "ista-131k": (18, 40, 292)}      # measured before this tool existed (12-18 Dec), same problems, seeds and limits
def scores():
    """the 40-problem result of every model tried so far"""
    out = {k: {"passed": a, "n": n, "secs": s} for k, (a, n, s) in KNOWN.items() if any(c["id"] == k for c in cards())}
    for f in st()["finds"].values():
        if (f.get("suite") or {}).get("n"): out[f["card"]] = f["suite"]
    return out
def has_template(p):
    """does this model file carry a chat template? (it sits in the header, before the weights)"""
    try:
        with open(p, "rb") as f:
            old = b""
            for _ in range(24):
                b = f.read(8 << 20)
                if b"tokenizer.chat_template" in old[-40:] + b: return True
                if not b: break
                old = b
    except OSError: pass
    return False
def template_for(f):
    """a file without a chat template gets a generic one from the engine: no thinking, no tools, and poor scores that are not the model's fault.
    So use the template beside the file, or the one the makers publish, or say plainly that there is none"""
    m = absp(f["model"]); side = os.path.join(os.path.dirname(m), "chat_template.jinja")
    if os.path.exists(side): return side
    if has_template(m): return None
    for repo in [f["id"]] + list(f.get("bases") or []):
        if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo): continue
        try:
            with web("%s/%s/resolve/main/chat_template.jinja" % (HF, repo)) as r: t = r.read(400_001)
        except Exception: continue
        if b"{%" in t and len(t) <= 400_000:
            open(side, "wb").write(t); log("Chat template taken from %s: the model file has none." % repo); return side
    raise Fail("this file has no chat template and its makers publish none, so it cannot be tested fairly")
def jail_holds():
    os.environ["LCB_JAIL"] = HERE; import jail
    try:
        bad_ = [w for w, ok, _d in jail.selftest(sys.executable) if not ok]
    except OSError as e: bad_ = [str(e)]
    if bad_: raise Fail("the container for the model's code does not hold on this PC (%s), so nothing it writes is run" % "; ".join(bad_))
def card_name(i):
    """the name of its card: of two models that are called the same (two makers of one model) the second gets a number"""
    f = st()["finds"][i]; base = slug("try-" + f["name"])[:38].strip("-"); at = lambda c: os.path.join(CARDS, c + ".json"); n = 1; cid = base
    of = lambda c: {j for j, x in st()["finds"].items() if x.get("card") == c and (os.path.exists(at(c)) or x.get("status") in ("downloaded", "testing", "measured", "tested", "paused"))}
    while of(cid) - {i} or os.path.exists(at(cid)) and not of(cid) and ((rd(at(cid), {}) or {}).get("server") or {}).get("model") != f.get("model"): n += 1; cid = "%s-%d" % (base[:35].rstrip("-"), n)
    return cid
def trial_model(i, full=True):
    """measure a model on this PC and write its card; `full` also runs the 40-problem test suite (hours)"""
    f = st()["finds"][i]; quiet(); q, _ = lab()
    if full: jail_holds()
    h = f.get("how"); c = hw.card(pc()); need = f.get("size", 0) + 3e9 if h == "ram" else max(0, f.get("size", 0) - (c["gb"] if c else 0) * 0.8 * hw.GIB) + 5e9 if h == "split" else 0; free = hw.memory()[1]
    if need > free: raise Wait("other programs use most of the memory: %s needs about %.0f GB free, and %.0f GB is" % (f["name"], need / GB, free / GB))
    cid = f.setdefault("card", card_name(i)); f["status"] = "testing"; f["why"] = ""; done = f.setdefault("phases", []); save()
    cal = os.path.join(LLM, "lab", "calibrate"); rep = os.path.join(cal, cid, "report.json"); eng = f.setdefault("engine", (engines_here() or [""])[0])
    if not eng: raise Fail("there is no engine on this PC yet")
    args = [sys.executable, os.path.join(cal, "calibrate.py"), absp(f["model"]), "--id", cid, "--label", f["name"][:60], "--build", eng, "--no-guess"] + {"split": ["--offload"], "ram": ["--cpu"]}.get(f.get("how"), [])
    if hw.vram_limit(pc()): args += ["--vram-limit", str(hw.vram_limit(pc()) + (1100 if f.get("how") == "split" else 0))]
    args += ["--max-context", str(hw.context_for(pc(), kind()))]
    if "pin" not in f or not done: f["pin"] = pin(eng); save()
    if f["pin"] is None: f["note"] = "This PC has several graphics cards and the engine does not say which is the biggest, so it may use all of them."
    one = f["pin"] or {}           # (every test server is started below calibrate.py, which hands its own environment on)
    tpl = template_for(f); extra = ["--chat-template-file", tpl] if tpl else []
    if tpl: args += ["--template", tpl]
    def cali(ph, text):
        say("progress", text="%s: %s" % (f["name"], text), pct=None); last = ""
        p = subprocess.Popen(args + eyes.flags(sys.modules[__name__], f.get("eyes")) + ["--phases", ph], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace", creationflags=NOWIN, cwd=cal, env=dict(os.environ, **one))
        for line in p.stdout:
            line = line.strip()
            if line: last = line; log(line[:300])
        if p.wait(): raise Fail(re.sub(r"\s*\(see (lab|report).*", "", last)[:250] or "the test program stopped")
    for ph, text in (("probe", "starting it and checking its tools"), ("fit", "finding how much context fits"), ("speed", "measuring speed")):
        if ph in done: continue
        try: cali(ph, text)
        except Fail as x:
            if not eyes.on(f.get("eyes")): raise
            eyes.off(f["eyes"], "Its picture part is not used: the model did not get through its test with it (%s)." % x); save(); cali(ph, text)
        if ph == "fit" and eyes.on(f.get("eyes")): eyes.make_room(sys.modules[__name__], f, rep, lambda: cali("fit", "finding how much context fits with its picture part on the processor"))
        done.append(ph); save()
    R = rd(rep, {}); sp = R["speed"]; nt = R["probe"].get("nothink") or {}; whole = lambda x: extra + eyes.args(f.get("eyes")) + x + ["-np", "1"]; cfg = {"build": eng, "model": f["model"], "args": whole(sp["final_args"]), "env": dict(sp["env"], **one)}
    if "tune" not in done:          # how far ahead it guesses, and with what (tune.py): the biggest part of its speed. A model that will not be tuned works all the same
        import tune
        try: left = tune.of_new(sys.modules[__name__], i, f, R, cfg, nt); wr(rep, R); cfg["args"] = whole(sp["final_args"]); done.append("tune"); save(); tune.clear(sys.modules[__name__], left)
        except Fail as x: log("not tuned: %s" % x); st().setdefault("tunes", {})[cid] = {"status": "bad", "build": eng, "why": str(x)}; done.append("tune"); save()
    if "sanity" not in done:
        say("progress", text=f["name"] + ": checking its answers on a long prompt", pct=None); b = sane(cfg, nt)
        if b:                       # large prompt batches gave wrong output on AMD cards with some models: try the small size before giving up
            x = [a for a in sp["final_args"]]
            for o in ("-b", "-ub"):
                if o in x: j = x.index(o); del x[j:j + 2]
            x += ["-ub", "64"]; b2 = sane(dict(cfg, args=whole(x)), nt)
            if b2: raise Fail(b2)
            sp["final_args"] = x; wr(rep, R); cfg["args"] = whole(x); f["note"] = "Needs small prompt batches (-ub 64) for right answers on this card, so it reads long prompts slower."
        done.append("sanity"); save()
    if eyes.on(f.get("eyes")) and "eyes" not in done:
        say("progress", text=f["name"] + ": showing it pictures", pct=None); e = f["eyes"]; b = eyes.sees(sys.modules[__name__], cfg, nt)
        if b and not e.get("cpu") and kind() != "cpu":        # (AMD's libraries have given wrong output before: the processor is the second opinion)
            e["cpu"] = True; b = eyes.sees(sys.modules[__name__], dict(cfg, args=whole(sp["final_args"])), nt)
        if b: eyes.off(e, "Its picture part is not used: %s." % b)
        cfg["args"] = whole(sp["final_args"]); done.append("eyes"); save()
    def measured(): c = rd(os.path.join(cal, cid, "card.json"), {}); f["measured"] = {k: (c.get("measured") or {}).get(k) for k in ("prose_tps", "python_tps", "edit_tps", "prompt_reading_tps", "video_memory_mib", "tool_calls")}; f["ctx"] = R["fit"]["chosen"]["ctx"]; f["tools"] = bool(R["probe"].get("tools_usable"))
    if not full:
        cali("", "writing its card"); measured(); f["status"] = "measured"; f["verdict"] = "" if f["tools"] else "Its tool calls were unreliable, so it can judge but not work."; save(); return
    lv = (R["probe"].get("caps") or {}).get("reasoning_effort_levels") or R["probe"].get("effort_levels_accepted") or []; eff = "high" if "high" in lv else (lv[-1] if lv else "default"); tag = "upd-" + cid; plan = suite_plan(); total = sum(len(x) for _, _, x in plan)
    cap = min(28000, max(4000, R["fit"]["chosen"]["ctx"] - 4000)); body = {}
    for name, seed, ids in plan:
        while True:
            rows = suite_rows(tag); left = [x for x in ids if (tag + "-" + name, x) not in rows]
            if not left: break
            n = len(rows); good = sum(bool(r["passed"]) for r in rows.values()); say("progress", text="%s: test suite, %d of %d done, %d right" % (f["name"], n, total, good), pct=round(100 * n / total)); st()["finds"][i]["suite"] = {"passed": good, "n": n, "of": total}; save()
            stop = []
            def tick():
                while not stop:
                    time.sleep(10); r2 = suite_rows(tag); g = sum(bool(r["passed"]) for r in r2.values()); say("progress", text="%s: test suite, %d of %d done, %d right" % (f["name"], len(r2), total, g), pct=round(100 * len(r2) / total))
            t = threading.Thread(target=tick, daemon=True); t.start(); so = sys.stdout; sys.stdout = sys.stderr
            try: q.quality("upd-" + cid, dict(cfg), tag + "-" + name, eff, 0, seed, cap, body, left)
            finally: sys.stdout = so; stop.append(1)
            if len(suite_rows(tag)) == n: raise Fail("the model stopped answering during the test suite")
    rows = suite_rows(tag); vals = list(rows.values()); sys.path.insert(0, cal); import calibrate; R = rd(rep, {})
    R["suite"] = {"passed": sum(bool(r["passed"]) for r in vals), "n": len(vals), "secs": round(sum(r.get("seconds") or 0 for r in vals) / len(vals))}
    say_, calibrate.say = calibrate.say, lambda *x: log(" ".join(map(str, x)))
    calibrate.settle(R, [{"q": r["qid"], "passed": bool(r["passed"]), "finish": r.get("finish"), "thinking_chars": r.get("think_chars") or 0, "tokens": r.get("tokens")} for r in vals], None if eff == "default" else eff); wr(rep, R); cali("", "writing its card")
    f["suite"] = R["suite"]; measured()
    f["status"] = "tested"; f["verdict"] = verdict(f); f["why"] = ""
    if f.get("incard"): add_model(i, quiet_=True)
    note("model", "%s: %d of %d right, %.0f s per problem. %s" % (f["name"], f["suite"]["passed"], f["suite"]["n"], f["suite"]["secs"], f["verdict"]))
def verdict(f):
    s = f["suite"]; o = {k: v for k, v in scores().items() if k != f.get("card") and v.get("n") == s["n"] and v.get("secs")}; names = {c["id"]: c["label"] for c in cards()}
    if not f.get("tools"): return "Its tool calls were unreliable, so it can judge but not work."
    if not o: return "Nothing to compare it with yet."
    bk = max(o, key=lambda k: (o[k]["passed"], -o[k]["secs"])); b = o[bk]; d = s["passed"] - b["passed"]; n = names.get(bk, bk); fast = s["secs"] <= 1.25 * b["secs"]
    # three problems either way is within the noise of 40 problems
    if d > 3: return "Better than your best (%s, %d right)%s." % (n, b["passed"], "" if fast else ", but slower (%d s against %d s per problem)" % (s["secs"], b["secs"]))
    if abs(d) <= 3: return "About as good as your best (%s, %d right)%s." % (n, b["passed"], " and faster" if s["secs"] < 0.8 * b["secs"] else "" if fast else ", and slower")
    beat = [names.get(k, k) for k, v in o.items() if s["passed"] > v["passed"] + 3]; return "Behind your best (%s, %d right)%s." % (n, b["passed"], ", ahead of " + ", ".join(beat) if beat else "")
def add_model(i, quiet_=False):
    f = st()["finds"][i]
    if f.get("status") not in ("tested", "measured"): raise Fail("it has not finished its test")
    src = os.path.join(LLM, "lab", "calibrate", f["card"], "card.json"); dst = os.path.join(CARDS, f["card"] + ".json"); c = rd(src, None)
    if not c: raise Fail("its card is missing")
    if f.get("pin"): c["server"]["env"] = dict(c["server"].get("env") or {}, **f["pin"])          # it stays on the graphics card it was measured on
    c["label"] = f["name"][:60]; c["server"]["model"] = rel(c["server"]["model"]); c["server"]["args"] = [rel(x) if os.path.isabs(x) else x for x in c["server"]["args"]]
    old = rd(dst, None); import maker; maker.put(sys.modules[__name__], c, c["server"]["model"], i if "/" in i and not i.startswith("file:") else "", f.get("bases") or [], old)
    if isinstance(old, dict) and isinstance(old.get("server"), dict) and old.get("id") == c["id"] and pick_of(old) and not f.get("was"): c["server"] = old["server"]        # the owner picked its engine: a new test does not undo that
    if f.get("was"): st()["picks"].pop(c["id"], None)          # (a new setup does: it is what the owner chose last)
    c["description"] = ("%s Test suite: %d of %d right." % (f["verdict"], f["suite"]["passed"], f["suite"]["n"]) if (f.get("suite") or {}).get("n") else "Set up for this PC on %s. %s" % (time.strftime("%Y-%m-%d"), f.get("verdict") or "")).strip(); wr(dst, c); f["status"] = "added"; f["incard"] = True; save()
    if not quiet_: note("model", "%s is in your model list." % f["name"], kind="added", key=i)
def drop(i):
    """delete the files of a model this tool downloaded itself; never anything else"""
    f = st()["finds"].get(i) or {}; d = f.get("dir")
    if not d or not f.get("parts"): raise Fail("Vabrik did not download this one, so it does not delete it")
    full = os.path.abspath(absp(d))
    if os.path.dirname(full).lower() != os.path.abspath(MODELS).lower(): raise Fail("not a folder of ours")
    if any(os.path.abspath(absp(c["server"]["model"])).lower().startswith(full.lower() + os.sep) for c in cards()): raise Fail("a model in your list uses these files")
    import pictures
    if any(x.startswith(full.lower() + os.sep) for x in pictures.files(sys.modules[__name__])): raise Fail("a model in your list uses these files")
    for p in f["parts"] + (f.get("more") or []):
        # (a file that lay there before is not Vabrik's, also when it stands in the way of one)
        full_of = rel(os.path.join(full, os.path.basename(p["path"]))); ours = f.get("mine") if p in f["parts"][:1] else full_of in (st().get("origin") or {}) if p in f["parts"] else True
        for x in ("", ".part", ".done.json") if not f.get("makes") or ours else (".part", ".done.json"):
            q = os.path.join(full, os.path.basename(p["path"])) + x
            if os.path.exists(q): os.remove(q)
    if f.get("spare"): import films; films.whole_goes(sys.modules[__name__], f)
    pictures.parts_go(sys.modules[__name__], i)
    e = f.get("eyes") or {}; q = absp(e["file"]) if e.get("ours") and e.get("file") else ""
    if q and os.path.exists(q) and os.path.dirname(os.path.abspath(q)).lower() == full.lower() and not eyes.used(sys.modules[__name__], q): os.remove(q)       # (another model may look through it)
    if e: [e.pop(x, None) for x in ("file", "ours", "off", "cpu", "why")]
    try: os.rmdir(full)
    except OSError: pass
    for x in [f.get("model")] + [rel(os.path.join(full, os.path.basename(p["path"]))) for p in f["parts"]]: st().get("origin", {}).pop(x, None)
    f["status"] = "dropped"; note("model", "The files of %s were deleted." % f["name"])
def rollback(n):
    h = next((x for x in st()["history"] if x.get("n") == n), None)
    if not h or h.get("undone") or h.get("kind") not in ("card", "cli"): raise Fail("there is nothing to undo there")
    if h["kind"] == "card":
        for w in h["cards"].values():
            if w.get("build") and not engine_ok(w["build"]): raise Fail("%s is no longer on this PC" % hw.words(w["build"]))
            if w.get("model") and not os.path.isfile(absp(w["model"])): raise Fail("the file it had before (%s) is no longer on this PC" % os.path.basename(w["model"]))
        for c in cards():
            w = h["cards"].get(c["id"])
            if w: set_card(c, **{k: v for k, v in w.items() if k != "now"})
        for i, p in (h.get("picks") or {}).items():
            st()["tries"].pop(i, None); st()["picks"].pop(i, None)
            if p: st()["picks"][i] = p
        if h["what"] == "engine": e = eng(hw.kind_of(next(iter(h["cards"].values()))["now"])); e["status"] = "held"; e["why"] = "You went back to the version before it."; e["current"] = max(("b%d" % hw.tag_of(x["build"]) for x in h["cards"].values()), key=ver)
    else:
        home = os.path.join(LLM, CLIS[h["key"]]["home"]); cur, old = os.path.join(home, "node_modules"), os.path.join(home, "previous", "node_modules")
        # (each update keeps the one version before it: an older line of the list is about others)
        kept = rd(os.path.join(old, *CLIS[h["key"]]["pkg"].split("/"), "package.json"), {}).get("version")
        if cli_current(h["key"]) != h.get("now") or kept != h.get("was"): raise Fail("the previous version is no longer here" if not kept else "%s was changed again after that: now it is %s" % (CLIS[h["key"]]["name"], cli_current(h["key"]) or "not here"))
        if in_use(cur, h["key"] == "pi"): raise Wait("it is in use right now")
        BUSY.acquire(); t = os.path.join(home, "previous", "swap"); os.rename(cur, t); os.rename(old, cur); os.rename(t, old); BUSY.release(); st()["clis"][h["key"]].update(current=cli_current(h["key"]), status="failed", why="You went back to the version before it.")
    h["undone"] = True; note(h["what"], "Undone: " + h["text"])


# ---------------------------------------------------------------- one step at a time
def step(allow):
    """the next useful thing; returns False when there is nothing to do. Before this PC was set up that is nothing at all: whoever has just
    installed Vabrik has not chosen anything yet. A setup they started is not "by itself", and goes on"""
    s = settings(); A.auto = True
    r = (st().get("setup") or {}).get("run") or {}; mine = bool(r and not r.get("done"))
    if not mine and not set_up(): return False
    if mine:         # a setup the owner started comes first; one they stopped waits for them, and until then nothing else is fetched or tested
        # (what needs no graphics card goes on beside whoever sits at this PC, as far as the first step that does: `run` in setup.py)
        if not r.get("stopped") and "download" in allow and ("trial" in allow or r.get("step") in ("engine", "download", "library", "voices")) and (st().get("hold") or {}).get("setup", 0) <= time.time() * 1000:
            import setup; setup.run(sys.modules[__name__], "trial" in allow); return True
        allow = [x for x in allow if x == "check" and set_up()]
    if paid() or gone(): allow = [x for x in allow if x == "trial"]          # a test needs no connection
    if "check" in allow and s["check"] and due(): check(due()); return True
    now = time.time() * 1000; hold = st().setdefault("hold", {}); kinds = [""] + list(st()["moreEngines"])
    def go(key, fn, *a):
        if hold.get(key, 0) > now: return False
        try: fn(*a); hold.pop(key, None)
        except Wait as x: hold[key] = int(now + 1800 * 1000); st().setdefault("waits", {})[key] = str(x); save(); say("wait", text=str(x))
        except Fail as x: failed(key, str(x))
        else: st().setdefault("waits", {}).pop(key, None); save()
        return True
    if "install" in allow and s["autoCli"]:
        for k, r in st()["clis"].items():
            if k in CLIS and r["status"] in ("available", "waiting") and go(k, install_cli, k): return True
    if "trial" in allow:
        for i, t in list(st()["tries"].items()):          # the owner asked for this one
            if t["status"] in ("testing", "waits") and go("try:" + i, try_engine, i, t["build"]): return True
        for k in kinds:
            if eng(k).get("status") in ("downloaded", "testing") and go("engine" + (k and ":" + k), trial_engine, k): return True
        for k, m in st()["mine"].items():
            if m["status"] in ("downloaded", "testing") and go("mine:" + k, trial_mine, k): return True
            if (m.get("eyes") or {}).get("status") in ("downloaded", "testing") and go("eyes:" + k, eyes.trial, sys.modules[__name__], k): return True
        for i, f in sorted(st()["finds"].items(), key=lambda x: -x[1].get("score", 0)):
            if f["status"] in ("downloaded", "testing") and go("find:" + i, trial_model, i): return True
        import tune
        for i in tune.due(sys.modules[__name__]) if s["autoTune"] else []:
            if go("tune:" + i, tune.of_card, sys.modules[__name__], i, False): return True
    if "download" in allow:
        for k in kinds:
            if s["autoEngine"] and eng(k).get("status") == "available" and go("engine" + (k and ":" + k), get_engine, k): return True
        for k, m in st()["mine"].items():
            if s["autoMine"] and m["status"] == "available" and m.get("verified") and go("mine:" + k, get_mine, k): return True
            if s["pictures"] and m.get("verified") and (m.get("eyes") or {}).get("status") == "available" and (m.get("repo") or "").split("/")[0].lower() in [p.lower() for p in s["publishers"]] and go("eyes:" + k, eyes.get, sys.modules[__name__], k): return True
        week = [f for f in st()["finds"].values() if f.get("started", 0) > now - 7 * DAY * 1000 and not f.get("asked")]
        for i, f in sorted(st()["finds"].items(), key=lambda x: -x[1].get("score", 0)):
            if f["status"] == "downloading" or (f["status"] == "found" and s["autoNew"] and f.get("trusted") and len(week) < s["newPerWeek"] and i not in st()["ignored"]):
                if go("find:" + i, get_model, i): return True
    return False
def failed(key, why):
    if key.split(":")[0] == "engine": eng(key[7:]).update(status="failed", why=why)
    elif key.startswith("try:"): (st()["tries"].get(key[4:]) or {}).update(status="bad", why=why[:1].upper() + why[1:] + ".")
    elif key.startswith("tune:"): (st().get("tunes") or {}).get(key[5:], {}).update(status="bad", why=why)
    elif key.startswith("mine:"): st()["mine"][key[5:]].update(status="failed", why=why)
    elif key.startswith("eyes:"): (st()["mine"][key[5:]].get("eyes") or {}).update(status="failed", why=why[:1].upper() + why[1:] + ".")
    elif key.startswith("find:"): st()["finds"][key[5:]].update(status="failed", why=why)
    note("failed", "%s: %s" % ({"engine": "Engine", "claude": "Claude Code", "pi": "Pi"}.get(key, "Engine (%s)" % hw.KINDS[key[7:]]["short"] if key.startswith("engine:") else key.split(":", 1)[-1].split("/")[-1]), why))
def view():
    import parts
    v = copy.deepcopy(st()); v["small"] = parts.show(sys.modules[__name__]); [v.pop(k, None) for k in ("files", "tries", "picks", "tunes")]; v["engines"] = engines_view(); [e.update(name=hw.KINDS[k]["short"]) for k, e in v["moreEngines"].items()]; v["settings"] = settings(); v["setUp"] = set_up(); v["metered"] = line()["metered"]; v["scores"] = scores(); v["freeGb"] = round(free_gb(MODELS)); v["diskGb"] = round(disk_gb(MODELS)); import away; away.mark(sys.modules[__name__], (v.get("own") or {}).get("look") or {}); v["local"] = away.rows(sys.modules[__name__]); import maker; v["sets"] = maker.rows(sys.modules[__name__]); v["monthGb"] = round(month_gb(), 1); v["history"] = v["history"][-40:]; v["finds"] = sorted(v["finds"].values(), key=lambda f: -f.get("score", 0)); return v
def act(cmd, a):
    x = a[0] if a else ""
    def kind():
        if x == "engine" or (x.startswith("engine:") and x[7:] in st()["moreEngines"]): return "engine"
        if x in CLIS: return "cli"
        if x in st()["mine"]: return "mine"
        if x.startswith("eyes:") and x[5:] in st()["mine"]: return "eyes"
        if x in st()["finds"]: return "find"
        raise Fail("nothing by that name")
    if cmd == "check": check(x.split(",") if x else None)
    elif cmd == "auto": return step(x.split(","))
    elif cmd in ("download", "trial", "install"):
        k = kind()
        if k == "find" and st()["finds"][x].get("makes"):          # one that makes pictures has one way only, from where it stopped
            import setup; return setup.act(sys.modules[__name__], "setup", [json.dumps({"engine": globals()["kind"](), "models": [x]})])
        ek = x[7:]; key = {"engine": x, "cli": x, "mine": "mine:" + x, "eyes": x, "find": "find:" + x}[k]
        fn = {("download", "engine"): lambda: get_engine(ek, True), ("trial", "engine"): lambda: trial_engine(ek), ("install", "engine"): lambda: install_engine(ek), ("install", "cli"): lambda: install_cli(x), ("download", "mine"): lambda: get_mine(x), ("download", "eyes"): lambda: eyes.get(sys.modules[__name__], x[5:], True), ("trial", "eyes"): lambda: eyes.trial(sys.modules[__name__], x[5:]), ("trial", "mine"): lambda: trial_mine(x),
              ("install", "mine"): lambda: install_mine(x), ("download", "find"): lambda: get_model(x), ("trial", "find"): lambda: trial_model(x)}.get((cmd, k))
        if not fn: raise Fail("that does not apply here")
        if cmd == "download" and k == "find": st()["finds"][x].update(asked=True)
        st().setdefault("hold", {}).pop(key, None)
        try: fn()
        except Fail as e:
            if k != "cli": failed(key, str(e))
            raise
    elif cmd == "engine": st().setdefault("hold", {}).pop("try:" + x, None); try_engine(x, a[1] if len(a) > 1 else "")
    elif cmd == "tune": st().setdefault("hold", {}).pop("tune:" + x, None); import tune; tune.of_card(sys.modules[__name__], x)
    elif cmd == "engine-use": use_engine(x)
    elif cmd == "engine-keep": card_of(x); st()["tries"].pop(x, None); save()
    elif cmd == "add": kind(); add_model(x)
    elif cmd == "drop": drop(x)
    elif cmd == "away": import away; away.act(sys.modules[__name__], x)
    elif cmd == "scan": pc(True)
    elif cmd in ("suggest", "setup", "setup-stop", "setup-end"):
        import setup; setup.act(sys.modules[__name__], cmd, a)
    elif cmd in ("own", "own-take", "own-folder", "own-end"):
        import own; own.act(sys.modules[__name__], cmd, a)
    elif cmd in ("library", "library-get", "library-show", "library-stop"):
        import library; library.act(sys.modules[__name__], cmd, a)
    elif cmd in ("voices", "voices-get", "voices-stop", "voices-drop"):
        import voices; voices.act(sys.modules[__name__], cmd, a)
    elif cmd in ("small-get", "small-stop"):
        import parts; parts.act(sys.modules[__name__], cmd, a)
    elif cmd in ("gamekit", "gamekit-get", "gamekit-stop", "gamekit-drop"):
        import gamekit; gamekit.act(sys.modules[__name__], cmd, a)
    elif cmd == "ignore": st()["ignored"].append(x); (st()["finds"].get(x) or {}).update(status="ignored", why="You skipped this one."); save()
    elif cmd == "rollback": rollback(int(x))
    else: raise Fail("unknown command")
    return True
def watch_parent(fd):
    """the app holds our stdin; when it goes away, so do we and every server we started"""
    try:
        while os.read(fd, 1): pass
    except OSError: pass
    BUSY.acquire()
    # a setup of the owner's that has to make room (a model was started, Vabrik was closed) is not over: it goes on by itself. After
    # "Stop" the app writes down right after this that it stays stopped
    try:
        R = (st().get("setup") or {}).get("run")
        if R and not R.get("done") and not R.get("stopped"): R.update(card=True, why="It made room for something else"); wr(os.path.join(STATE, "state.json"), st())
    except Exception: pass
    sysdep.end_all()
def main():
    a = sys.argv[1:]
    if a and a[0] == "view": print(json.dumps(view())); return 0
    if a and a[0] == "settings": import maker; print(json.dumps(maker.main(sys.modules[__name__], a[1:]))); return 0
    if os.environ.get("UPD_WATCH") == "1": 
        # the programs we start get an empty stdin: one that shared this pipe would hang at its start while we read from it
        fd = os.dup(0); nul = os.open(os.devnull, os.O_RDONLY); os.dup2(nul, 0); os.close(nul); threading.Thread(target=watch_parent, args=(fd,), daemon=True).start()
    if a and a[0] != "check": mend()
    try: look_again(); did = act(a[0] if a else "", a[1:]); save(); say("done", did=bool(did)); return 0
    except Wait as e: save(); say("wait", text=str(e)); say("done", did=True); return 0
    except Fail as e: save(); say("error", text=str(e)); return 1
    except Exception as e:
        if full(e): say("wait", text=FULL); say("done", did=True); return 0
        traceback.print_exc(); say("error", text="unexpected: " + repr(e)[:200]); return 2
if __name__ == "__main__": sys.exit(main())
