"""What the Research page can have on this PC: files of the offline library (whole sites in one file each, made by Kiwix, a
non-profit), the small program that reads them, and a small research model. Called by updates.py (`library`, `library-get`,
`library-stop`), which owns the state and the downloads. Nothing here downloads by itself: `library` looks at Kiwix's lists, and
only what the owner ticked and asked for is fetched, each file checked against the SHA-256 its publisher gives."""
import json, os, re, shutil, time, zipfile
import sysdep

# the reader program. Kiwix gives no SHA-256 for it, so the one that was tried here is named (its MD5 matched theirs, 24 Dec 2026)
READER = {"dir": "kiwix-tools-4.0.0", "file": "kiwix-tools_win-x86_64-4.0.0.zip", "sha": "cb825b9207b59932787901fed21f9dae3af0aaef98e61d3dfba27d8f98bad168", "size": 18350233}
NEEDS = ("kiwix-serve.exe", "icudt74.dll", "icuin74.dll", "icuuc74.dll")
# the small model that answers (Apache-2.0): 24 Dec 2026, asked for by the owner
MODEL = {"id": "literesearcher-4b", "name": "LiteResearcher 4B", "repo": "mradermacher/LiteResearcher-4B-GGUF", "file": "LiteResearcher-4B.Q6_K.gguf",
         "sha": "42d6078e47d2624eeadc864d9fd1c238fbf0725ed780c9e8a3e50f9bcb869072", "size": 3625327328}
DOCS = ["python", "javascript", "typescript", "rust", "go", "c", "cpp", "node", "react", "html", "css", "dom", "http", "sqlite", "postgresql", "git", "bash", "docker"]
# (id, name, what it is good for, folder on Kiwix's server, the files without their date, ticked at first)
SETS = [
    ("manuals", "Programming manuals", "Python, JavaScript, Rust, Go, C++, SQL, Git, Docker and more. Good for: writing code.", "devdocs", ["devdocs_en_" + d for d in DOCS], True),
    ("wikipedia-top", "Wikipedia, the most-read articles", "The articles people read most, without pictures. Good for: most everyday questions.", "wikipedia", ["wikipedia_en_top_nopic"], True),
    ("wikipedia-all", "Wikipedia, every article", "All of it in English, without pictures. Good for: anything, rare topics too.", "wikipedia", ["wikipedia_en_all_nopic"], False),
    ("wikipedia-intros", "Wikipedia, every article's introduction", "The first paragraphs of all articles. Good for: a short answer about nearly anything.", "wikipedia", ["wikipedia_en_all_mini"], False),
    ("superuser", "Super User", "Questions and answers about computers. Good for: fixing Windows, Linux and hardware problems.", "stack_exchange", ["superuser.com_en_all"], False),
    ("home", "Home improvement", "Questions and answers about houses. Good for: wiring, plumbing, walls, tools.", "stack_exchange", ["diy.stackexchange.com_en_all"], False),
    ("cooking", "Cooking", "Questions and answers about food. Good for: storage, substitutes, what went wrong.", "stack_exchange", ["cooking.stackexchange.com_en_all"], False),
    ("money", "Personal finance", "Questions and answers about money, mostly in the US.", "stack_exchange", ["money.stackexchange.com_en_all"], False),
    ("ifixit", "iFixit", "Repair guides with pictures. Good for: phones, laptops, consoles, appliances.", "ifixit", ["ifixit_en_all"], False),
    ("wikivoyage", "Wikivoyage", "The travel guide, without pictures.", "wikivoyage", ["wikivoyage_en_all_nopic"], False),
    ("arch", "Arch Linux wiki", "Good for: setting up and fixing any Linux.", "other", ["archlinux_en_all_maxi"], False),
    ("stackoverflow", "Stack Overflow, all of it", "Very big. Searching it online is free and is one of the sources above.", "stack_exchange", ["stackoverflow.com_en_all"], False),
]
UNIT = {"K": 1 << 10, "M": 1 << 20, "G": 1 << 30, "": 1}
DATED = re.compile(r"^(?P<base>.+)_(?P<date>\d{4}-\d{2}[a-z]?)\.zim$")

def base_url(U): return U._base("UPD_KIWIX", "https://download.kiwix.org")
def folder(U): return os.environ.get("UPD_LIBRARY") or os.path.join(U.LLM, "library")
def lib(U): return U.st().setdefault("library", {})
def split(n):
    m = DATED.match(n); return (m["base"], m["date"]) if m else (n, "")
def here(U):
    try: return sorted(n for n in os.listdir(folder(U)) if n.lower().endswith(".zim"))
    except OSError: return []

def text(U, url, most=8 << 20):
    try:
        with U.web(url) as r: return r.read(most).decode("utf-8", "replace")
    except (OSError, ValueError) as e: raise U.Wait("Kiwix's server did not answer (%s); trying again later" % type(e).__name__)

def look(U):
    """what Kiwix offers today: the newest file of each kind, with the size its list shows"""
    L = lib(U); sets = {}
    for d in sorted({s[3] for s in SETS}):
        U.say("progress", text="Looking at Kiwix's list: " + d, pct=None); new = {}
        for m in re.finditer(r'href="([^"/]+\.zim)"[^\n]*?(\d+(?:\.\d+)?)([KMG]?)\s*(?:</[^>]*>\s*)*(?=\n|$)', text(U, "%s/zim/%s/" % (base_url(U), d))):
            b, date = split(m[1])
            if date and date > new.get(b, ("",))[0]: new[b] = (date, m[1], int(float(m[2]) * UNIT[m[3]]))
        for i, _, _, dd, files, _ in SETS:
            if dd != d: continue
            got = [new[f] for f in files if f in new]
            if got: sets[i] = {"size": sum(g[2] for g in got), "date": max(g[0] for g in got), "files": [{"file": g[1], "size": g[2], "dir": d} for g in got]}
    if not sets: raise U.Wait("Kiwix's lists could not be read; trying again later")
    L.update(at=int(time.time() * 1000), sets=sets); show(U)

def show(U):
    """the page's list: every set, with what of it is here, also before the first look"""
    L = lib(U); have = {split(n)[0]: split(n)[1] for n in here(U)}; out = []
    for i, name, what, _, files, first in SETS:
        s = (L.get("sets") or {}).get(i) or {}; mine = [f for f in files if f in have]
        out.append({"id": i, "name": name, "what": what, "first": first, "size": s.get("size"), "date": s.get("date"), "have": bool(mine) and len(mine) >= len(s.get("files") or files),
                    "some": bool(mine), "files": [n for n in here(U) if split(n)[0] in files], "newer": any(have.get(split(f["file"])[0], "9") < split(f["file"])[1] for f in s.get("files") or [])})
    L["list"] = out; L["model"] = dict({k: MODEL[k] for k in ("id", "name", "size")}, have=os.path.exists(model_path(U)))
    U.save()

def meta(U, d, f):
    """size and SHA-256 as Kiwix publishes them beside each file"""
    x = text(U, "%s/zim/%s/%s.meta4" % (base_url(U), d, f), 1 << 20); z = re.search(r"<size>(\d+)</size>", x); h = re.search(r'<hash type="sha-256">([0-9a-f]{64})</hash>', x)
    if not z or not h: raise U.Fail("%s has no published checksum, so it is not downloaded" % f)
    return int(z[1]), h[1]

def reader(U):
    to = os.path.join(U.LLM, READER["dir"])
    if os.path.exists(os.path.join(to, sysdep.exe("kiwix-serve"))): return
    if not sysdep.NT and not U.TEST: raise U.Fail("the offline library cannot be read on Linux yet, so nothing was downloaded for it. Searching online works")
    z = os.path.join(U.STATE, "dl", READER["file"]); sha, size = READER["sha"], READER["size"]
    shutil.rmtree(to, ignore_errors=True)                      # (a half-written one)
    if U.TEST: sha, size = os.environ.get("UPD_READER_SHA", sha), int(os.environ.get("UPD_READER_SIZE", size))
    U.fetch("%s/release/kiwix-tools/%s" % (base_url(U), READER["file"]), z, sha, size, "the offline reader", True)
    # only the program's own files, straight into its folder: a name with a path in it is not one of them
    tmp = to + ".new"; os.makedirs(tmp, exist_ok=True)
    with zipfile.ZipFile(z) as f:
        for n in f.infolist():
            b = os.path.basename(n.filename)
            if n.is_dir() or not re.fullmatch(r"[A-Za-z0-9_.-]+\.(exe|dll)", b) or n.file_size > 200 << 20: continue
            with open(os.path.join(tmp, b), "wb") as o: o.write(f.read(n))
    miss = [n for n in NEEDS if not os.path.exists(os.path.join(tmp, n))]
    if miss: raise U.Fail("the offline reader's file is not what it should be (no %s)" % miss[0])
    os.replace(tmp, to); os.remove(z)

def get_set(U, i):
    s = (lib(U).get("sets") or {}).get(i); name = next(x[1] for x in SETS if x[0] == i)
    if not s: raise U.Fail("%s is not on Kiwix's list at the moment" % name)
    n = len(s["files"])
    for k, f in enumerate(s["files"]):
        b, date = split(f["file"]); old = [x for x in here(U) if split(x)[0] == b]
        if any(split(x)[1] >= date for x in old): continue
        size, sha = meta(U, f["dir"], f["file"])
        U.fetch("%s/zim/%s/%s" % (base_url(U), f["dir"], f["file"]), os.path.join(folder(U), f["file"]), sha, size, name + (" (%d of %d)" % (k + 1, n) if n > 1 else ""), True)
        for x in old:                                          # the newer file replaces the older one
            try: os.remove(os.path.join(folder(U), x))
            except OSError: pass                               # the reader still has it open: it goes with the next look

# ---------------------------------------------------------------- the small model
def model_path(U): return os.path.join(U.MODELS, MODEL["id"], MODEL["file"])
def context(card_gb):
    """how much it can keep in mind on this card: the model takes 3.4 GB, each 1,000 tokens about 80 MB (8-bit cache), and Windows keeps 1.5"""
    for c in (65536, 49152, 32768, 24576):
        if card_gb - 1.5 >= 3.4 + 0.6 + c * 80e3 / 1e9: return c
    return 16384
def model(U):
    p = model_path(U); sha, size = MODEL["sha"], MODEL["size"]
    if U.TEST: sha, size = os.environ.get("UPD_MODEL_SHA", sha), int(os.environ.get("UPD_MODEL_SIZE", size))
    U.fetch("%s/%s/resolve/main/%s?download=true" % (U.HF, MODEL["repo"], MODEL["file"]), p, sha, size, MODEL["name"], True)
    e = U.engines_here()
    if not e: raise U.Fail("%s is here, but there is no engine yet that can run it. The setup page puts one in." % MODEL["name"])
    write_card(U, p, e[0])
def write_card(U, p, build):
    """its card, unless the owner has one for it already (which may have been changed by hand)"""
    if any("research" in (c.get("roles") or []) for c in U.cards()): return
    c = U.hw.card(U.pc()); ctx = context(c["gb"]) if c and U.kind() != "cpu" else 32768; env = dict(U.pin(build) or {})
    if U.kind() == "rocm": env.setdefault("GGML_CUDA_DISABLE_GRAPHS", "1")
    U.wr(os.path.join(U.CARDS, "literesearcher.json"), {"id": "literesearcher", "label": MODEL["name"], "description": "A small model for the Research page: it searches, reads and answers with quotes.",
        "kind": "llama-server", "server": {"build": build, "model": U.rel(p), "args": ["-c", str(ctx), "-ngl", "999", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "-np", "1", "-b", "2048", "-ub", "2048"], "env": env, "port": 8112},
        "api": {"modelId": "literesearcher", "contextWindow": ctx, "maxTokens": 8192, "reasoning": True, "thinkingLevels": ["high"], "effortDefault": "high"},
        "research": {"sampling": {"temperature": 0.6, "top_p": 0.95, "top_k": 20, "presence_penalty": 1.1}},
        "guard": {"budgetChars": 40000}, "roles": ["research"], "measured": {}, "notes": "Apache-2.0, simplex-ai-inc/LiteResearcher, packed by mradermacher."})
    U.note("model", "%s is in your model list, for the Research page." % MODEL["name"], kind="added", key=MODEL["id"])

# ---------------------------------------------------------------- what the page asks for
def want(U, ids):
    names = [s[0] for s in SETS] + ["model"]; bad = [i for i in ids if i not in names]
    if bad: raise U.Fail("not in the library's list: " + ", ".join(bad))
    L = lib(U); L["want"] = [i for i in names if i in set(ids) | set(L.get("want") or [])]; L["why"] = {}; U.save()
def go(U):
    """fetch what was asked for, one after the other. One that does not work does not stop the others; what only has to wait goes on with the next click"""
    L = lib(U); wait = None
    if any(i != "model" for i in L.get("want") or []):
        if time.time() * 1000 - (L.get("at") or 0) > 6 * 3600 * 1000 or not L.get("sets"): look(U)
        reader(U)
    for i in list(L.get("want") or []):
        try: model(U) if i == "model" else get_set(U, i)
        except U.Fail as e: L["why"][i] = str(e)
        except U.Wait as e: L["why"][i] = str(e); wait = e; continue
        L["want"].remove(i); show(U)
    show(U)
    if wait: raise wait
    if L["why"]: raise U.Fail("; ".join(L["why"].values()))

def act(U, cmd, a):
    if cmd == "library-show": show(U); return
    if cmd == "library":
        for n in here(U):                                      # an older file that could not go while it was open
            b, d = split(n)
            if d and any(split(x)[0] == b and split(x)[1] > d for x in here(U)):
                try: os.remove(os.path.join(folder(U), n))
                except OSError: pass
        show(U); look(U); return
    if cmd == "library-stop": lib(U).update(want=[], why={}); U.save(); return
    try: ids = json.loads(a[0]) if a else []
    except ValueError: ids = None
    if not isinstance(ids, list) or not all(isinstance(i, str) for i in ids): raise U.Fail("the order could not be read")
    want(U, ids); go(U)
