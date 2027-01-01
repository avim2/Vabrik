"""Picture and video models of the many kinds that Vabrik has no script of its own for, set up by the engine's own recipes.

The engine that makes pictures (pictures.py) carries a recipe for each kind of model it knows: which parts belong to it and what is done with them step by step.
extensions/recipes.json holds those that need no more than files, words and a first picture (installer/recipes.py makes it). Here a file is matched with its recipe by
its name and the name of its page, the parts beside it are fetched from their makers' pages by checksum, and a trial picture or clip is made with the recipe as a
chat uses it (extensions/recipes.mjs). That trial decides: a name can be wrong, and nobody tried every model with every card. Only what came out of it is on the list."""
import base64, json, math, os, re, subprocess, time
import films, pictures, sysdep
from sysdep import NOWIN
GB = pictures.GB; HIGH = "high_model_path"
SLOW = 900                    # seconds that its first clip may take; at a pace that needs more, a smaller size is tried
LONG = 420                    # seconds that a clip of the usual five may take before the shorter one of the recipe is the usual one
_all = []


def known(U):
    if not _all:
        with open(os.path.join(os.path.dirname(U.HERE), "extensions", "recipes.json"), encoding="utf-8") as f: _all.append(json.load(f))
    return _all[0]
def of(U, name): return next((r for r in known(U)["list"] if r["name"] == name), None)


# ---------------------------------------------------------------- which recipe a file belongs to
# what a file's name says beside the model: how it is packed, by whom, and in how many pieces
PACK = re.compile(r"^(i?q\d\w*|ud|k|m|s|l|xs|xxs|xl|fp\d+\w*|bf16|f16|f32|int\d+|convrot|attn|pruned|scaled|e4m3fn|gguf|safetensors|ckpt|sft|model|models|diffusion|transformer|dit|unet|comfy|comfyui|repackaged|split|files|of|\d{5}|v\d*|"
    r"\d+[kp]|low|high|noise|lownoise|highnoise|unlocked|preview)$")
# words that make another model of it when only one side has them
APART = {"t2v", "i2v", "ti2v", "s2v", "vace", "flf2v", "fl2va", "ref2va", "edit", "turbo", "base", "schnell", "dev", "kontext", "klein", "fun", "distilled", "fastwan", "image", "raw", "design", "sft", "radiance", "animate", "continuation", "flex", "layered", "control"}
# words of a form that was made to need few steps, or to work in another way: the usual recipe burns its pictures, and the other way round
QUICK = {"turbo", "distilled", "schnell", "lightning", "lightx2v", "rapid", "aio", "hyper", "lcm", "dmd", "dmd2", "flash", "layered"}
# "t2v", "i2v" and their like: the 2 in them is no version
TO = re.compile(r"(?<![a-z])(?:t|i|ti|s|r|v|fl|flf|ref|txt|img)2(?:va?|i|img|video)(?![a-z])")


def marks(name):
    """the words of a name that say which model it is: "Wan2.2-TI2V-5B-Q8_0.gguf" -> {wan, 2, ti2v, 5b}"""
    t = re.sub(r"(?<=[a-z]{3})(?=\d(?!v))", " ", re.sub(r"low[-_ ]?noise|high[-_ ]?noise", " ", name.lower())).replace("hunyuan-video", "hunyuanvideo").replace("hunyuan_video", "hunyuanvideo")
    # (Wan's "A14B" is written "14B" as often)
    return {{"a14b": "14b", "distill": "distilled"}.get(w, w) for w in re.split(r"[^0-9a-z]+", t) if w and not PACK.match(w)}


def number(name):
    """the version in a name: "Wan2.2-TI2V-5B" -> "2.2", "flux-2-klein-9b" -> "2", "qwen-image" -> "" """
    m = re.search(r"[a-z][-_ ]?v?(\d{1,2})(?:[._-](\d)(?![\db]))?(?![\d]*b\b)(?!\d)", re.sub(r"[-_.](i?q\d|int\d|fp\d|bf16|f16).*$", "", TO.sub("-", name.lower().split("/")[-1])))
    return "" if not m else m.group(1) + ("." + m.group(2) if m.group(2) not in (None, "0") else "")


def sure(want_name, name, own):
    """how well a file's name and its page's name (`own`) fit the name of a recipe's file: 1 is all of it. (Whether both are the quick form is asked in `match`)"""
    want, have = marks(want_name), marks(name) | marks(own); words = {w for w in want if not w.isdigit()}; size = lambda l: {w for w in l if re.fullmatch(r"\d+b", w)}
    if not words: return 0
    # ("base" is what many call the usual one: it counts only where the recipe is for a base)
    s = len(words & have) / len(words) - 0.15 * len(((want ^ have) & APART) - ({"base"} & have))
    if size(want) and size(have) and not size(want) & size(have): s -= 0.4
    # (two versions are two models. One that is not said is mostly the first: "HunyuanVideo" is not 1.5)
    v, w = number(want_name), number(name) or number(own)
    return 0 if v and w and v != w else s - (0 if v == w else 0.45 if v else 0.35)


def match(U, name, page=""):
    """(recipe, why not) for a file. It is a guess from names. Both None: nothing here knows it"""
    a = known(U); own = page.split("/")[-1]
    quick = (marks(name) | marks(own)) & QUICK; l = []
    for r in a["list"]:
        for w in r["as"].split() if r.get("as") else [r["file"]]: l.append((sure(w, name, own), 1, r, "quick" if bool(marks(w) & QUICK) != bool(quick) or "layered" in quick else None))
    l += [(sure(x["file"], name, own), 0, None, x["why"]) for x in a["not"]]
    s, _, r, why = max(l, key=lambda x: (round(x[0], 3), x[3] != "quick", x[1]))
    # (a quick form that only fails for being one: said, where nothing else fits)
    return (None, None) if s < 0.6 else (None if why else r, why)


NOT = {"quick": "This is a special form of a model that Vabrik has only the usual recipe for (one that needs few steps, for example). Look for the usual form of it, or for a quick form that the engine knows.", "edits": "This model changes pictures that are there already. Vabrik can set up models that make new ones.", "image": "This model wants several pictures to go by. Vabrik cannot give it those yet.",
    "video": "This model works on a video that is there already. Vabrik cannot give it one yet.", "audio": "This model wants a sound to go by. Vabrik cannot give it one yet.", "part": "The files on this page hold only a part of the model. Vabrik needs the one that has everything in it, a .safetensors file from its maker.", "other": "The engine knows this kind of model, but Vabrik cannot set it up by itself yet."}
# files of a page that are no main file, or packed in a way that the engine does not read
ASIDE = re.compile(r"lora|vae|text_enc|encoder|clip|t5|control|adapter|embed|connector|refiner|upscal|mmproj|tokenizer|inpaint|nvfp4|mxfp|fp4|w4a8|gptq|svdq|bnb|mixed|scaled|hq\b|-\d{5}-of-|(?:^|/)(?:unet|transformer|prior)/", re.I)
low = lambda n: bool(re.search(r"low[-_ ]?noise", n, re.I)); high = lambda n: bool(re.search(r"high[-_ ]?noise", n, re.I))
def other_half(n): return re.sub(r"(?i)low(?=[-_ ]?noise)", lambda m: "HIGH" if m.group(0).isupper() else "High" if m.group(0)[0] == "L" else "high", n)


def terms(r, licence):
    if r.get("terms"): return r["terms"]
    l = (licence or "").lower(); n = {"apache-2.0": "Apache 2.0", "mit": "MIT", "openrail++": "OpenRAIL++"}.get(l)
    return "Its licence is %s: free to use, for work too." % n if n else "Its makers have terms of their own. They stand on its page."


def room(U): return pictures.card_gb(U) * GB * 1.0737 - 1.5 * GB - films.FEW
def fits(U, r, sizes):
    """(how, words, arguments) for its files here"""
    ram = (U.pc().get("ramGb") or U.pc().get("ram") or 0) * GB
    if not pictures.card_gb(U): return None, "Making %s needs a graphics card of its own, and this PC has none." % r["makes"], []
    if not r["turns"] and sum(sizes) <= room(U): return "card", "Fits whole on the graphics card.", []
    if max(sizes) > room(U): return None, "Too big for this PC's graphics card.", []
    if ram and sum(sizes) + films.SELF > ram: return None, "Its parts wait in main memory, and this PC has too little of it.", []
    return "split", "Its parts take turns on the graphics card and wait in main memory.", [] if r["turns"] else ["--offload-to-cpu"]


def parts_of(U, r):
    """the files beside the main one: [{part, repo, path, size, sha}]. One that no card like this holds is taken in a smaller size, if its page has one"""
    out = []; pages = {}
    for p in r["parts"]:
        if p.get("pair"): continue
        if p["repo"] not in pages: pages[p["repo"]] = pictures.listing(U, p["repo"])[1]
        fs = pages[p["repo"]]; path = p["path"]; f = fs.get(path)
        if not f: raise U.Fail("a part that this model needs is not at its place any more (%s)" % path.split("/")[-1])
        if f["size"] > room(U):
            l = [n for n in fs if n.lower().endswith(".gguf") and marks(n) == marks(path) and fs[n]["size"] <= room(U)]
            if l: path = max(l, key=lambda n: fs[n]["size"]); f = fs[path]
        out.append(dict(f, part=p["key"], repo=p["repo"], path=path))
    return out


def also(U, r, more, licence):
    left = [p for p in more if not films.lies(U, os.path.basename(p["path"]), p["size"])]; n = sum(p["size"] for p in left) / GB
    t = "" if not more else "The parts it needs beside this file are here already. " if not left else "The parts it needs beside this file come with it (%.1f GB). " % n
    return t + "Vabrik follows the engine's own recipe for this kind, and a trial %s shows whether it works on this PC. " % ("clip" if r["makes"] == "videos" else "picture") + ("" if r["words"] else "It begins each clip with a picture that you send. ") + terms(r, licence)


def shape(U, g, r, more, bs, licence):
    for b in bs:
        if b["parts"] and films.lies(U, b["file"], b["parts"][0]["size"], repo=g["id"]): b["here"] = True; b["note"] = "It is on this PC already. " + b["note"]
    return dict(g, builds=bs[:24], kind="video" if r["makes"] == "videos" else "picture", makes=r["makes"], family=r["kind"] or r["name"], familyName=r["title"], recipe=r["name"], needs=more, extra=sum(p["size"] for p in more if not films.lies(U, os.path.basename(p["path"]), p["size"])),
        room=0, also=also(U, r, more, licence), licence="", params=0, active=0, context=None, arch="", moe=False, eyes=None)


def look_page(U, g, repo, d, file=None):
    """own.look_page for a kind that only the engine's recipes know. `g`: what is known of the page. None: they do not know it either"""
    files = pictures.listing(U, repo)[1]; names = [n for n in files if re.search(r"\.(gguf|safetensors)$", n, re.I) and not ASIDE.search(n)]; base = " ".join(t.split(":")[-1] for t in d.get("tags") or [] if t.startswith("base_model:"))
    found, no = {}, ""
    for n in names:
        r, why = match(U, n.split("/")[-1], repo); no = no or why or ""
        if r and r.get("whole") and n.lower().endswith(".gguf"): no = no or "part"; continue
        if r: found.setdefault(r["name"], []).append(n)
    if not found:
        r, why = match(U, "", repo) if not no else (None, no)
        if why: return dict(g, why=NOT[why])
        return dict(g, why="No file on this page is one that the engine for pictures can read. Look for a page that has %s as one .gguf or .safetensors file." % r["title"]) if r else None
    if d.get("gated"): return dict(g, why="Its maker wants a form filled in first. Do that on its page, download the file there, and choose it here as a file.")
    l = []
    for name, ns in found.items():
        r = of(U, name); more = parts_of(U, r); two = any(p.get("pair") for p in r["parts"]); bs = []
        for n in sorted(ns, key=lambda n: -files[n]["size"]):
            if two and not low(n): continue
            h = other_half(n) if two else None; x = [dict(files[n], path=n)] + ([dict(files[h], path=h)] if h in files else []); size = sum(p["size"] for p in x)
            how, t, _ = fits(U, r, [p["size"] for p in x + more]) if not two or h in files else (None, "Its other half (high noise) is not on this page.", [])
            if two and h in files and os.path.basename(h) == os.path.basename(n): how, t = None, "Both halves have the same name, so Vabrik cannot tell them apart."
            bs.append({"name": n, "file": n.split("/")[-1], "size": size, "parts": x, "bits": 0, "how": how, "note": t, "grain": ""})
        if bs: l.append((r, more, bs))
    if not l: return dict(g, why="This page has only one half of this model. It needs both, \"low noise\" and \"high noise\".")
    # (several models on one page: the one that was asked for, else the best that runs here)
    r, more, bs = next((x for x in l if file and any(b["name"] == file for b in x[2])), None) or max(l, key=lambda x: (any(b["how"] for b in x[2]), x[0]["words"], sure(x[0]["file"], x[2][0]["file"], repo.split("/")[-1])))
    good = [b for b in bs if b["how"]]; fine = lambda b: 2 if re.search(r"q8|int8", b["file"], re.I) else 0 if re.search(r"f16|fp16|f32", b["file"], re.I) else 1
    # (eight bits look like sixteen. One that is here already is not fetched anew for a little more of the same)
    best = next((b for b in bs if file and b["name"] == file), None) or next((b for b in good if films.lies(U, b["file"], b["parts"][0]["size"], repo=repo)), None) or (max(good, key=lambda b: (fine(b), b["size"])) if good else None)
    for b in bs: b["best"] = b is best
    g = dict(shape(U, g, r, more, bs, g.get("licence")), bases=base.split(), created=(d.get("createdAt") or "")[:10], likes=d.get("likes") or 0)
    if len(l) > 1: g["also"] += " This page has other models too (%s): for one of them, paste the address of its file." % ", ".join(x[0]["title"] for x in l if x[0] is not r)
    if not good: g["why"] = "None of its files fits this PC. %s" % bs[-1]["note"]
    return g


def look_file(U, p, facts=None):
    """such a model as a file on this PC. None: it is none that a recipe knows. (`facts`: what a GGUF file says of itself; one with a dictionary answers in words)"""
    base = os.path.basename(p); name = re.sub(r"\.(gguf|safetensors)$", "", base, flags=re.I)
    if facts and any(k.startswith("tokenizer.") for k in facts) or ASIDE.search(base) or pictures.family(name): return None
    r, why = match(U, base, os.path.basename(os.path.dirname(p)))
    if why: raise U.Fail(NOT[why][0].lower() + NOT[why][1:].rstrip("."))
    if not r: return None
    if r.get("whole") and (facts is not None or not any(k.startswith(("first_stage_model.", "vae.")) for k in pictures.tensors(p))): raise U.Fail("this file holds only a part of the model. Vabrik needs the one that has everything in it, a .safetensors file from its maker")
    more = parts_of(U, r); size = os.path.getsize(p); x = []
    if any(q.get("pair") for q in r["parts"]):
        if not low(base): raise U.Fail("this is one half of a model. Choose the file with \"low noise\" in its name; the other one has to lie beside it")
        h = os.path.join(os.path.dirname(p), other_half(base))
        if not os.path.isfile(h): raise U.Fail("this is one half of a model. The other one (%s) has to lie beside it" % os.path.basename(h))
        x = [{"part": HIGH, "at": U.rel(h), "size": os.path.getsize(h)}]
    how, t, _ = fits(U, r, [size] + [q["size"] for q in x + more])
    g = shape(U, {"id": "file:" + U.slug(name)[:60], "name": name[:60], "maker": "", "url": "", "known": False, "path": p, "others": [], "bases": [], "created": "", "likes": 0}, r, more,
        [{"name": base, "file": base, "size": size + sum(q["size"] for q in x), "parts": [], "bits": 0, "how": how, "note": t, "grain": "", "best": True}], "")
    g["needs"] = more + x
    if not how: return dict(g, why=t)
    # (the engine's scripts read models from this folder and from nowhere else)
    if not os.path.normcase(os.path.realpath(p)).startswith(os.path.normcase(os.path.realpath(U.MODELS)) + os.sep): g["builds"][0]["how"] = None; return dict(g, why="The engine reads the files of such a model only from %s. Move the file there and choose it again." % U.MODELS)
    return g


def knows(U, repo, d):
    """a page that does not say what it is for: "pictures", "videos", or "" when no recipe knows its files. (`d`: what Hugging Face says of it)"""
    if (d.get("gguf") or {}).get("context_length"): return ""                # (it answers in words)
    for n in [s.get("rfilename") or "" for s in d.get("siblings") or []]:
        if re.search(r"\.(gguf|safetensors)$", n, re.I) and not ASIDE.search(n):
            r, _ = match(U, n.split("/")[-1], repo)
            if r: return r["makes"]
    return ""


def names_it(U, n):
    """is a file in the models folder one of these? (it is offered there, and no part of one is)"""
    return not ASIDE.search(n) and not high(n) and bool(match(U, n)[0])


# ---------------------------------------------------------------- setting it up
def get(U, i):
    """its files: those that are here, and the others from their pages"""
    f = U.st()["finds"][i]; pictures.gone(U, f)
    if not f.get("model"):
        x = f["parts"][0]; at = films.lies(U, os.path.basename(x["path"]), x["size"], repo=i)
        if at:
            U.say("progress", text="Checking the file that is here already", pct=None)
            # (what an earlier try fetched is Vabrik's own, and goes when the model is deleted)
            f["model"] = U.rel(films.right(U, at, x["sha"])); f["mine"] = bool(U.st().get("origin", {}).get(f["model"]))
    if not f.get("dir"): f["dir"] = U.rel(os.path.join(U.MODELS, U.slug(f["maker"] + "-" + f["name"])[:60]))
    pictures.get(U, i); f["beside"] = {}
    # (the other half of a model in two halves comes from the same page)
    for p in (f.get("needs") or []) + [dict(x, part=HIGH, repo=i) for x in (f.get("parts") or [])[1:]]:
        if p.get("at"): f["beside"][p["part"]] = p["at"]; continue
        name = os.path.basename(p["path"]); half = p["part"] == HIGH; to = os.path.join(U.absp(f["dir"]), name) if half else pictures.place(U, p); at = films.lies(U, name, p["size"], repo=i if half else "")
        # (names like "tokenizer.json" are many models' own: one that only looks the same is left alone, and the right one is fetched beside it)
        if at and os.path.normcase(at) != os.path.normcase(to) and U.file_sha(at) != p["sha"]: at = to if os.path.exists(to) else None
        if at: films.right(U, at, p["sha"])
        else:
            at = to; U.fetch(U.HF + "/%s/resolve/main/%s" % (p["repo"], U.urllib.parse.quote(p["path"])), at, p["sha"], p["size"], name, asked=True)
            if half: U.st().setdefault("origin", {})[U.rel(at)] = {"repo": i, "name": name}
        f["beside"][p["part"]] = U.rel(at)
    U.save()


def length(r, secs, fps): return max(1, math.floor((secs * fps - r["plus"]) / r["step"] + 0.5)) * r["step"] + r["plus"]
def forms(r, k=1.0):
    """{wide, tall, square: [width, height]} of a kind, as large as its recipe has them. Pictures: about a million points, where the recipe's own are only an example"""
    w, h = int(r["values"].get("width") or 1024), int(r["values"].get("height") or 1024); clip = r["makes"] == "videos"; g = 32 if clip else 64; to = lambda n: max(256, int(n / g + 0.5) * g)
    if not clip: w = h = 1024 if max(w, h) <= 1024 else min(2048, max(w, h))
    w, h = max(w, h) * k, min(w, h) * k; a = w * h
    b = min(a, 2048 * 1152)                                 # (no side of a picture is longer than 2048 points)
    wide = [to(w), to(h)] if w > h else [to(math.sqrt(b * 16 / 9)), to(math.sqrt(b * 9 / 16))]
    return {"wide": wide, "tall": wide[::-1], "square": [to(math.sqrt(a))] * 2}


def job(U, f, r, size, frames, fps, seed=7):
    """the engine's script and its inputs, from the file that chats use"""
    at = lambda x: os.path.relpath(U.absp(x), U.LLM).replace("\\", "/")
    q = {"name": r["name"], "prompt": films.BOAT, "w": size[0], "h": size[1], "frames": frames, "fps": fps, "seed": seed, "still": True, "files": dict({k: at(v) for k, v in f["beside"].items()}, model=at(f["model"]))}
    if not r["words"]: q["first"] = base64.b64encode(boat(size)).decode()
    x = subprocess.run([sysdep.node(U.NODE), os.path.join(os.path.dirname(U.HERE), "extensions", "recipes.mjs"), "--job-in"], input=json.dumps(q).encode(), capture_output=True, timeout=60, creationflags=NOWIN)
    try: return json.loads(x.stdout.decode("utf-8"))
    except ValueError: raise U.Fail("the script for the engine could not be made")


def boat(size):
    """a drawn boat on a lake, for the trial of a model that begins with a picture"""
    import struct, zlib
    w, h = 256, max(64, round(256 * size[1] / size[0])); c = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b)); rows = []
    for y in range(h):
        v = y / h; row = bytearray()
        for x in range(w):
            u = x / w; hull = 0.62 < v < 0.72 and abs(u - 0.5) < 0.16 - (v - 0.62) * 0.5; sail = 0.36 < v < 0.61 and 0.5 < u < 0.5 + (v - 0.36) * 0.4
            row += bytes((190, 40, 35) if hull else (240, 236, 225) if sail else (90 + int(40 * v), 130 + int(50 * v), 170) if v > 0.58 else (225 - int(60 * v), 205, 215 + int(30 * v)))
        rows.append(b"\0" + bytes(row))
    return b"\x89PNG\r\n\x1a\n" + c(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + c(b"IDAT", zlib.compress(b"".join(rows))) + c(b"IEND", b"")


FULL = re.compile(r"memory|alloc|OutOf|too large|too slow|engine stopped|device lost", re.I)
def trial(U, i, build):
    """one picture or clip. Where the graphics card is too full for the usual size, a smaller one becomes the usual one"""
    f = U.st()["finds"][i]; r = of(U, f["recipe"]); clip = r["makes"] == "videos"; lab = os.path.join(U.STATE, "pictures"); fps = int(r["values"].get("fps") or 16) if clip else 0; what = "clip" if clip else "picture"
    text = "Making a trial %s with %s. This takes a few minutes" % (what, f["name"]); rounds = len(re.findall(r"(?<!fn )\bsample\(", r["steps"])) or 1; most = 2700 if clip else 900; got = {}
    own = max(1, min(r["most"], round(int(r["values"]["frames"]) / fps))) if clip else 0
    def one(ask, alive, size, secs, hurry):
        body = job(U, f, r, size, length(r, secs, fps) if clip else 0, fps); t = time.time(); U.say("progress", text=text, pct=None); j = ask("/sdcpp/v1/dgl/jobs", body)["id"]; far = done = 0; pace = None; slow = float(os.environ.get("UPD_FILM_SLOW") or SLOW) if U.TEST else SLOW
        while True:
            alive("while it made the trial " + what); s = ask("/sdcpp/v1/jobs/" + j); st = s.get("status")
            if st == "completed": break
            if st in ("failed", "cancelled"): raise U.Fail("it could not make the trial %s: %s" % (what, re.sub(r"^line \d+, column \d+: ", "", (s.get("error") or {}).get("message") or "no reason given")[:160]))
            if time.time() - t > most: raise U.Fail("the trial %s was not done after %d minutes: this model is too slow here" % (what, most // 60))
            g = s.get("progress") or {}; n = g.get("completed") or 0
            if g.get("stage") == "sampling" and g.get("total"):
                done += n < far; far = n; part = (min(done, rounds - 1) + n / g["total"]) / rounds; U.say("progress", text=text, pct=min(95, round(100 * part)))
                # (from the first step that is through: how long all of them will take)
                if n and pace is None: pace = (time.time(), part)
                if hurry and pace and part >= pace[1] + 0.05 and (time.time() - pace[0]) / (part - pace[1]) > slow: raise U.Fail("the trial %s would take more than %d minutes: this model is too slow here" % (what, SLOW // 60))
            time.sleep(1 if not U.TEST else 0.02)
        took = round(time.time() - t, 1); l = [base64.b64decode(x.get("b64_json") or "") for x in (s.get("result") or {}).get("media") or []]
        film = next((b for b in l if b[:4] == b"\x1a\x45\xdf\xa3"), b""); png = next((b for b in l if b[:4] == b"\x89PNG"), b"")
        if clip and len(film) < 1000 or pictures.flat(png): raise U.Fail("its trial %s came out empty, so it does not work with this engine" % what)
        at = os.path.join(lab, U.slug(i)[:60])
        for end, b in ((".webm", film), (".png", png)):
            if b:
                with open(at + end, "wb") as h: h.write(b)
        f["sample"] = at + (".webm" if clip else ".png")
        if clip: f["still"] = at + ".png"
        return took
    def work(k):
        def go(ask, alive, why):
            size = forms(r, k)["wide" if clip else "square"]; t = one(ask, alive, size, own, k > 0.5); got.update(k=k, size=size, secs=own, t=t)
            # a second time: how long it takes with everything loaded, and for a clip whether five seconds go too
            five = min(5, r["most"]) if clip else 0; guess = t * length(r, five, fps) / length(r, own, fps) if clip else t
            if clip and (five <= own or guess > LONG) or not clip and t > 240: return
            try: t = one(ask, alive, size, five, False); got.update(secs=five, t=t)
            except U.Fail:
                if not clip: raise
        return go
    for k in (1.0, 0.75, 0.5):
        try: pictures.serve(U, build, f.get("args") or [], work(k)); break
        except U.Fail as e:
            if got: break                                   # (the longer clip was too much: the short one stands)
            if k == 0.5 or not FULL.search(str(e)): raise
            U.say("progress", text="Too slow in this size. Trying a smaller one" if "too slow" in str(e) else "The graphics card is too full for this size. Trying a smaller one", pct=None)
    f["scale"] = got["k"]; f["build"] = build
    f["measured"] = {"film_s": got["t"], "seconds": got["secs"], "size": got["size"]} if clip else {"picture_s": got["t"], "size": got["size"]}; U.save()


def card(U, i):
    """its card in the list of models"""
    f = U.st()["finds"][i]; r = of(U, f["recipe"]); clip = r["makes"] == "videos"; cid = pictures.name_for(U, f, "film-" if clip else "pic-"); dst = os.path.join(U.CARDS, cid + ".json"); old = U.rd(dst, {}); os.makedirs(U.CARDS, exist_ok=True); m = f["measured"]
    q = re.search(r"(?i)\b(i?q\d\w*|bf16|f16|fp16|int8)\b", os.path.basename(f["model"]).replace("-", " ").replace("_int8", " int8").replace("_fp16", " fp16")); name = r["title"]
    if any(x.get("id") != cid and x.get("label") == name for x in pictures.cards(U)): name += " " + (q.group(1).upper() if q else "2")
    sound = " with sound" if clip and any(p["key"] == "audio_vae_path" for p in r["parts"]) else ""; v = r["values"]; fm = forms(r, f["scale"])
    c = {"id": cid, "label": name, "description": "Makes videos%s (%s). A clip of %d seconds takes about %s on this PC." % (sound, r["title"], m["seconds"], films.spoken(m["film_s"])) if clip else "Makes pictures (%s). About %s each on this PC." % (r["title"], films.spoken(m["picture_s"])),
        "kind": pictures.KIND, "server": {"port": (old.get("server") or {}).get("port") or pictures.port_for(U), "build": f["build"], "model": f["model"], "parts": f["beside"], "args": f.get("args") or [], **pictures.pinned(U)},
        "api": {"modelId": cid, "contextWindow": 4096, "maxTokens": 1, "reasoning": False}, "guard": {"budgetChars": 8000 if clip else 4000}, "measured": m}
    if clip: c["video"] = {"recipe": r["name"], "fps": int(v.get("fps") or 16), "seconds": m["seconds"], "most": max(m["seconds"], r["most"]), "shapes": fm, "words": r["words"], "first": bool(r.get("first"))}
    else: c["pictures"] = {"recipe": r["name"], "steps": int(v["steps"]) if re.fullmatch(r"\d{1,2}", v.get("steps") or "") else 8, "cfg": float(v["cfg_scale"]) if re.fullmatch(r"[\d.]+", v.get("cfg_scale") or "") else 1.0, "shapes": fm}
    U.wr(dst, c); f.update(card=cid, status="added", why=""); U.save(); U.note("model", "%s is in your model list. It makes %s." % (name, r["makes"]), kind="added", key=i)


def go(U, i, at):
    """such a model from the owner's yes to the list"""
    f = U.st()["finds"][i]; r = of(U, f["recipe"])
    if f.get("status") == "added" and any(c.get("id") == f.get("card") for c in pictures.cards(U)): return
    if not r: raise U.Fail("this Vabrik has no recipe for it any more. Look at its page again")
    at("download"); build = pictures.engine(U); get(U, i); f["args"] = fits(U, r, [os.path.getsize(U.absp(x)) for x in [f["model"]] + list(f["beside"].values())])[2]
    at("measure"); U.quiet(); f["status"] = "testing"; f["why"] = ""; U.save(); trial(U, i, build); card(U, i)
