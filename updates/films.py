"""Models that make videos, for "Add a model" (own.py) and a setup (setup.py).

They run on the engine that makes pictures (pictures.py) and get a card of the same kind with a block "video". One kind is known so far, LTX-2.5 in its quick form, which
makes the sound with the picture. It comes in five files: the one the owner picks, and four beside it. The one that reads the words is published only in a size that
no card holds; it is made smaller here, once, and the big one goes. Files that lie in the models folder already are taken as they are, after their checksum was compared.
Then one clip of the usual length is made as a trial, with the script that a chat uses (extensions/films.mjs), and only then is the model on the list."""
import base64, json, os, re, subprocess, time
import pictures, sysdep
from sysdep import NOWIN
GB = pictures.GB
LTX = "unsloth/LTX-2.5-GGUF"
FAMILIES = {"ltx-2.5": {"name": "LTX-2.5", "fps": 24, "seconds": 5, "most": 10, "size": [1280, 704],
    "parts": [("text", LTX, "text_encoders/gemma4-12b-with-proj-ltx-2.5-bf16.safetensors"), ("vae", LTX, "vae/ltx-2.5-video-vae-conv-bf16.safetensors"),
        ("audio", LTX, "vae/ltx-2.5-audio-vae-bf16.safetensors"), ("upscaler", LTX, "latent_upscale_models/ltx-2.5-latent-spatial-upscaler-x2-bf16-1.0.safetensors")],
    # what the text part is made into, and how large that is
    "small": {"part": "text", "name": "gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf", "size": 15044346720, "type": "q8_0"},
    "terms": "Free to use, unless your company earns 10 million dollars a year or more and uses it for its business."}}
KNOWN = "LTX-2.5"
FEW = 3 * GB                  # on the card beside the part that works (measured with LTX-2.5: 0.7 to 1.7 GB, and the last step in tiles)
SELF = 8 * GB                 # main memory for the rest of the PC
BOAT = "A small red boat rocks on a calm lake with mountains behind it, early morning. Water laps against the wood, and a bird sings."


def family(text): return "ltx-2.5" if re.search(r"ltx-?v?-?2[.-]5", re.sub(r"[\s_]+", "-", text.lower())) else ""
def quick(name): return bool(re.search(r"distilled", name, re.I))
def fits(U, size, parts, most):
    """(how, words) for a main file here. The parts take turns on the card and wait in main memory"""
    have = pictures.card_gb(U) * GB * 1.0737; ram = (U.pc().get("ramGb") or U.pc().get("ram") or 0) * GB
    if not have: return None, "Making videos needs a graphics card of its own, and this PC has none."
    if max(size, most) + FEW > have - 1.5 * GB: return None, "Too big for this PC's graphics card."
    if ram and size + parts + SELF > ram: return None, "Its parts wait in main memory, and this PC has too little of it."
    return "split", "Its parts take turns on the graphics card and wait in main memory."


def small(U, fam):
    s = dict(FAMILIES[fam]["small"])
    if U.TEST and os.environ.get("UPD_FILM_SMALL"): s["size"] = int(os.environ["UPD_FILM_SMALL"])
    return s


def weighs(U, fam, more):
    """what the parts take when they are ready, all of them and the largest"""
    s = small(U, fam); l = [s["size"] if p["part"] == s["part"] else p["size"] for p in more]
    return sum(l), max(l)


def lies(U, name, size, near=0, repo=""):
    """a file of this name and size in the models folder, wherever it is there. (With `repo`: none that Vabrik fetched from another page. Two packers give their files the same names)"""
    root = os.path.abspath(U.MODELS)
    for d, dirs, names in os.walk(root):
        dirs[:] = [x for x in dirs if not x.startswith(".") and not os.path.islink(os.path.join(d, x))] if d[len(root):].count(os.sep) < 3 else []
        for n in names:
            p = os.path.join(d, n)
            if n.lower() == name.lower() and abs(os.path.getsize(p) - size) <= near and not (repo and ((U.st().get("origin") or {}).get(U.rel(p)) or {}).get("repo", repo) != repo): return p
    return None


def small_one(U, fam):
    s = small(U, fam); p = lies(U, s["name"], s["size"], s["size"] // 50)
    if not p: return None
    with open(p, "rb") as f: return p if f.read(4) == b"GGUF" else None


def parts_of(U, fam):
    out = []; pages = {}
    for part, repo, path in FAMILIES[fam]["parts"]:
        if repo not in pages: pages[repo] = pictures.listing(U, repo)[1]
        f = pages[repo].get(path)
        if not f: raise U.Fail("a part that this model needs is not at its place any more (%s)" % path.split("/")[-1])
        out.append(dict(f, part=part, repo=repo, path=path))
    return out


def absent(U, fam, more):
    """the parts that must still be fetched"""
    return [p for p in more if not (p["part"] == FAMILIES[fam]["small"]["part"] and small_one(U, fam)) and not lies(U, os.path.basename(p["path"]), p["size"])]


def also(U, fam, more):
    """what comes beside the main file, and on what terms, in the owner's words"""
    left = absent(U, fam, more); n = sum(p["size"] for p in left) / GB
    big = any(p["part"] == FAMILIES[fam]["small"]["part"] for p in left)
    t = "The parts it needs beside this file are here already." if not left else "The parts it needs beside this file come with it (%.1f GB%s)." % (n, ", of which %.1f GB stay" % (weighs(U, fam, left)[0] / GB) if big else "")
    return t + " " + FAMILIES[fam]["terms"]


def shape(U, r, fam, more, bs):
    # (what is here already is not fetched again: the window says so, and asks for no room for it)
    for b in bs:
        if lies(U, b["file"], b["size"]): b["here"] = True; b["note"] = "It is on this PC already. " + b["note"]
    return dict(r, builds=bs, makes="videos", family=fam, familyName=FAMILIES[fam]["name"], needs=more, extra=sum(p["size"] for p in absent(U, fam, more)), room=0 if small_one(U, fam) else small(U, fam)["size"], also=also(U, fam, more), licence="", params=0, active=0, context=None, arch="", moe=False, eyes=None)


def look_page(U, r, repo, d, file=None):
    """own.look_page for a model that makes videos. `r`: what is known of the page"""
    base = " ".join(t.split(":")[-1] for t in d.get("tags") or [] if t.startswith("base_model:")); fam = family(repo) or family(base); files = pictures.listing(U, repo)[1]
    there = lambda: [LTX] if repo.lower() != LTX.lower() else []
    if any(t == "lora" or t.startswith("base_model:adapter:") for t in d.get("tags") or []): return dict(r, why="This is an add-on (a LoRA) for a video model, not a model of its own. Vabrik cannot use add-ons yet.")
    if not fam:
        import recipes
        return recipes.look_page(U, r, repo, d, file) or dict(r, others=there(), why="This model makes videos, but it is of a kind that Vabrik cannot set up yet. These work: %s, %s." % (KNOWN, ", ".join(x["title"] for x in recipes.known(U)["list"] if x["makes"] == "videos")))
    if d.get("gated"): return dict(r, why="Its maker wants a form filled in first. Do that on its page, download the file there, and choose it here as a file.")
    names = [n for n in files if n.lower().endswith(".gguf") and quick(n) and family(n.split("/")[-1]) and not re.search(r"lora|vae|encoder|bf16|f16", n, re.I)]
    if not names: return dict(r, others=there(), why="Vabrik makes videos with the quick form of this model (\"distilled\"), as a GGUF file, and this page has none.")
    more = parts_of(U, fam); all_, big = weighs(U, fam, more); bs = []
    for n in sorted(names, key=lambda n: -files[n]["size"]):
        how, t = fits(U, files[n]["size"], all_, big); bs.append({"name": n, "file": n.split("/")[-1], "size": files[n]["size"], "parts": [dict(files[n], path=n)], "bits": 0, "how": how, "note": t, "grain": ""})
    good = [b for b in bs if b["how"]]
    # (the finest that fits, or one that is here already: 18 GB are not fetched for a little more of the same)
    best = next((b for b in bs if file and b["name"] == file), None) or next((b for b in good if lies(U, b["file"], b["size"])), None) or (good[0] if good else None)
    for b in bs: b["best"] = b is best
    r = dict(shape(U, r, fam, more, bs[:24]), bases=base.split(), created=(d.get("createdAt") or "")[:10], likes=d.get("likes") or 0)
    if not good: r["why"] = "None of its files fits this PC. It needs a graphics card with 20 GB or more, and 48 GB of main memory."
    return r


def look_file(U, p, facts):
    """a video model as a file on this PC. None: it is not one"""
    base = os.path.basename(p); name = re.sub(r"\.gguf$", "", base, flags=re.I)
    if any(name.lower() == re.sub(r"\.gguf$", "", f["small"]["name"], flags=re.I).lower() for f in FAMILIES.values()): raise U.Fail("this is a part of a model that makes videos. Choose the model's own file; the parts are found by themselves")
    if str(facts.get("general.architecture") or "") != "ltxv": return None
    fam = family(name) or ("ltx-2.5" if '"ltx_version": "2.5' in str(facts.get("gemma_source_checkpoint") or "") else "")
    if not fam: return None                              # (recipes.py may know it)
    if not quick(name): raise U.Fail("Vabrik makes videos with the quick form of this model. Its file has \"distilled\" in its name")
    more = parts_of(U, fam); all_, big = weighs(U, fam, more); size = os.path.getsize(p); how, t = fits(U, size, all_, big)
    r = shape(U, {"id": "file:" + U.slug(name)[:60], "name": name[:60], "maker": "", "url": "", "kind": "video", "known": False, "path": p, "others": [], "bases": [], "created": "", "likes": 0}, fam, more,
        [{"name": base, "file": base, "size": size, "parts": [], "bits": 0, "how": how, "note": t, "grain": "", "best": True}])
    if not how: return dict(r, why=t)
    # (the engine's scripts read models from this folder and from nowhere else)
    if not os.path.normcase(os.path.realpath(p)).startswith(os.path.normcase(os.path.realpath(U.MODELS)) + os.sep): r["builds"][0]["how"] = None; return dict(r, why="The engine for videos reads its files only from %s. Move the file there and choose it again." % U.MODELS)
    return r


def part(name):
    """is this file only a part of such a model? (it is not offered as a model of its own)"""
    n = name.lower(); return any(n == x.lower() for f in FAMILIES.values() for x in [f["small"]["name"]] + [os.path.basename(p[2]) for p in f["parts"]])


# ---------------------------------------------------------------- setting it up
def right(U, at, sha):
    """a file that is here already is the one of its page. Another is not fetched in its place without a word, and never written over"""
    if U.file_sha(at) != sha: raise U.Fail("the file %s is here, but it is damaged or not whole. Move it away or delete it, then look at the model's page here once more: Vabrik then says what has to be fetched" % U.rel(at))
    return at


def get(U, i, build):
    """its files: those that are here, and the others from their pages"""
    f = U.st()["finds"][i]; fam = f["family"]; s = small(U, fam)
    if not f.get("model"):
        x = f["parts"][0]; at = lies(U, os.path.basename(x["path"]), x["size"])
        if at:
            U.say("progress", text="Checking the file that is here already", pct=None)
            f["model"] = U.rel(right(U, at, x["sha"])); f["mine"] = bool(U.st().get("origin", {}).get(f["model"]))       # (what an earlier try fetched is Vabrik's own)
    pictures.get(U, i); f["beside"] = {}
    for p in f.get("needs") or []:
        name = os.path.basename(p["path"])
        if p["part"] == s["part"]:
            f["beside"][p["part"]] = U.rel(small_one(U, fam) or smaller(U, f, p, s, build)); whole_goes(U, f); continue
        at = lies(U, name, p["size"])
        if at: right(U, at, p["sha"])
        else: at = pictures.place(U, p); U.fetch(U.HF + "/%s/resolve/main/%s" % (p["repo"], U.urllib.parse.quote(p["path"])), at, p["sha"], p["size"], name, asked=True)
        f["beside"][p["part"]] = U.rel(at)
    U.save()


def whole_goes(U, f):
    """the whole text part, if it was fetched only to be made smaller (also by an earlier run that did not get to the end)"""
    w = f.pop("spare", None)
    if w and os.path.exists(U.absp(w)): os.remove(U.absp(w))


def smaller(U, f, p, s, build):
    """the part that reads the words, made to fit: fetched whole, made smaller by the engine's own tool, and the whole one is deleted if it was fetched for this"""
    name = os.path.basename(p["path"]); big = lies(U, name, p["size"]); to = os.path.join(os.path.dirname(pictures.place(U, p)), s["name"])
    if big: right(U, big, p["sha"])
    else:
        big = pictures.place(U, p)
        if not os.path.exists(big): f["spare"] = U.rel(big); U.save()
        U.fetch(U.HF + "/%s/resolve/main/%s" % (p["repo"], U.urllib.parse.quote(p["path"])), big, p["sha"], p["size"], name, asked=True)
    U.say("progress", text="Making the part that reads your words smaller", pct=None); os.makedirs(os.path.dirname(to), exist_ok=True)
    exe = json.loads(os.environ["UPD_SD_CLI"]) if U.TEST and os.environ.get("UPD_SD_CLI") else [os.path.join(U.LLM, build, sysdep.exe("sd-cli"))]
    # (the engine tells the kind of a file by the end of its name)
    tmp = to[:-5] + ".new.gguf"
    def away():
        try: os.remove(tmp)
        except OSError: pass
    away(); keep = min(U.settings()["keepFreeGb"], 15)
    if U.free_gb(os.path.dirname(to)) - s["size"] / GB < keep: raise U.Wait("making its text part smaller needs %.1f GB for a while and would leave less than the %d GB you keep free" % (s["size"] / GB, keep))
    try:
        r = subprocess.run(exe + ["-M", "convert", "-m", big, "--type", s["type"], "-o", tmp], stdin=subprocess.DEVNULL, capture_output=True, timeout=3600, creationflags=NOWIN)
        with open(tmp, "rb") as f: good = f.read(4) == b"GGUF"
    except subprocess.TimeoutExpired: away(); raise U.Fail("making its text part smaller took more than an hour, so it was stopped")
    except OSError: good, r = False, None
    if not good or r.returncode or abs(os.path.getsize(tmp) - s["size"]) > s["size"] // 50:
        away(); raise U.Fail("its text part could not be made smaller")
    os.replace(tmp, to); return to


def job(U, f, fam, seed=7):
    """the engine's script and its inputs, from the file that chats use"""
    c = FAMILIES[fam]; at = lambda x: os.path.relpath(U.absp(x), U.LLM).replace("\\", "/")
    q = {"prompt": BOAT, "w": c["size"][0], "h": c["size"][1], "secs": c["seconds"], "fps": c["fps"], "seed": seed, "still": True, "files": dict({k: at(v) for k, v in f["beside"].items()}, model=at(f["model"]))}
    r = subprocess.run([sysdep.node(U.NODE), os.path.join(os.path.dirname(U.HERE), "extensions", "films.mjs"), "--job", json.dumps(q)], stdin=subprocess.DEVNULL, capture_output=True, timeout=60, creationflags=NOWIN)
    try: return json.loads(r.stdout.decode("utf-8"))
    except ValueError: raise U.Fail("the script for the engine could not be made")


def trial(U, i, build):
    """one clip of the usual length, which is how long the owner will wait. It is kept to look at, with one picture of it"""
    f = U.st()["finds"][i]; fam = f["family"]; c = FAMILIES[fam]; lab = os.path.join(U.STATE, "pictures"); body = job(U, f, fam); text = "Making a trial clip with %s. This takes a few minutes" % f["name"]
    def work(ask, alive, why):
        t = time.time(); U.say("progress", text=text, pct=None); j = ask("/sdcpp/v1/dgl/jobs", body)["id"]; far = done = 0
        while True:
            alive("while it made the trial clip"); s = ask("/sdcpp/v1/jobs/" + j); st = s.get("status")
            if st == "completed": break
            if st in ("failed", "cancelled"): raise U.Fail("it could not make the trial clip: %s" % (((s.get("error") or {}).get("message") or "no reason given")[:160]))
            if time.time() - t > 2700: raise U.Fail("the trial clip was not done after 45 minutes: this model is too slow here")
            g = s.get("progress") or {}; n = g.get("completed") or 0
            if g.get("stage") == "sampling" and g.get("total"):
                if n < far: done = 8                       # (the second round has three steps)
                far = n; U.say("progress", text=text, pct=min(95, round(100 * (done + n) / 12)))
            time.sleep(1 if not U.TEST else 0.02)
        secs = round(time.time() - t, 1); m = {x.get("name"): base64.b64decode(x.get("b64_json") or "") for x in (s.get("result") or {}).get("media") or []}
        film = next((b for b in m.values() if b[:4] == b"\x1a\x45\xdf\xa3"), b""); still = next((b for b in m.values() if b[:4] == b"\x89PNG"), b"")
        if len(film) < 1000 or pictures.flat(still): raise U.Fail("its trial clip came out empty, so it does not work with this engine")
        at = os.path.join(lab, U.slug(i)[:60])
        for end, b in ((".webm", film), (".png", still)):
            with open(at + end, "wb") as h: h.write(b)
        f["sample"] = at + ".webm"; f["still"] = at + ".png"; f["measured"] = {"film_s": secs, "seconds": c["seconds"], "size": c["size"]}
    pictures.serve(U, build, f.get("args") or [], work); f["build"] = build; U.save()


def spoken(s): return "%d seconds" % max(1, round(s)) if s < 90 else "%d minutes" % max(2, round(s / 60))
def card(U, i):
    """its card in the list of models"""
    f = U.st()["finds"][i]; c = FAMILIES[f["family"]]; cid = pictures.name_for(U, f, "film-"); dst = os.path.join(U.CARDS, cid + ".json"); old = U.rd(dst, {}); os.makedirs(U.CARDS, exist_ok=True)
    # (a second one of the same kind has its grade behind its name)
    q = re.search(r"(?i)\b(i?q\d\w*|bf16|f16)\b", os.path.basename(f["model"]).replace("-", " ")); name = c["name"] + (" " + q.group(1).upper() if q and any(x.get("id") != cid and x.get("label") == c["name"] for x in pictures.cards(U)) else "")
    U.wr(dst, {"id": cid, "label": name, "description": "Makes videos with sound (%s). A clip of %d seconds takes about %s on this PC." % (c["name"], c["seconds"], spoken(f["measured"]["film_s"])), "kind": pictures.KIND,
        "server": {"port": (old.get("server") or {}).get("port") or pictures.port_for(U), "build": f["build"], "model": f["model"], "parts": f["beside"], "args": f.get("args") or []},
        "api": {"modelId": cid, "contextWindow": 4096, "maxTokens": 1, "reasoning": False}, "guard": {"budgetChars": 8000}, "video": {"family": f["family"], "fps": c["fps"], "seconds": c["seconds"], "most": c["most"]}, "measured": f["measured"]})
    f.update(card=cid, status="added", why=""); U.save(); U.note("model", "%s is in your model list. It makes videos." % name, kind="added", key=i)


def go(U, i, at):
    """a video model from the owner's yes to the list"""
    f = U.st()["finds"][i]
    if f.get("status") == "added" and any(c.get("id") == f.get("card") for c in pictures.cards(U)): return
    at("download"); build = pictures.engine(U); get(U, i, build); at("measure"); U.quiet(); f["status"] = "testing"; f["why"] = ""; U.save(); trial(U, i, build); card(U, i)
