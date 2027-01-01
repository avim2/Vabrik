"""A model the owner found: by its page on Hugging Face, or as a file on this PC.

First it is only looked at: what kind of model it is, and how each of its files would run on this PC. What the owner takes goes the way every model
goes (setup.py): the download with its checksum, the tuning, the check of its answers, and then the list of models.
What somebody adds is their own choice, builds without safety training too (U.BAD only keeps those out of what Vabrik finds, suggests and fetches by
itself). Not taken: models of a kind no engine here can run; it says which kind that is. A model whose maker wants a form filled in is fetched by the owner on its page, and then chosen as a file.
Models that make pictures or videos go their own way (pictures.py, films.py, and recipes.py for every other kind that the engine knows): another engine, parts beside the file, and a trial picture or clip instead of the tuning."""
import json, os, re, struct, time, urllib.parse, films, pictures, recipes, setup
GB = 10 ** 9
SHOW = 24                     # files shown of one model at most
PAGE = re.compile(r"(?:https?://)?(?:www\.)?(?:huggingface\.co|hf\.co)/(?:models/)?([\w.-]+/[\w.-]+)(?:/(?:blob|resolve|tree|raw)/[^/\s?#]+(?:/([^\s?#]+))?)?(?::([\w.-]+))?", re.I)
NAME = re.compile(r"([\w.-]+/[\w.-]+?)(?::([\w.-]+))?")
# what Hugging Face calls a kind of model, and what the owner is told when no engine here runs it
KINDS = [
    (("text-to-image", "image-to-image", "image-text-to-image", "unconditional-image-generation"), "picture", "makes pictures"),
    (("text-to-video", "image-to-video", "video-to-video", "image-text-to-video"), "video", "makes videos"),
    (("text-to-3d", "image-to-3d"), "3d", "makes 3D shapes"),
    (("automatic-speech-recognition",), "listen", "writes down speech"),
    (("text-to-speech", "text-to-audio"), "speak", "speaks or makes sound"),
    (("audio-to-audio", "audio-classification", "voice-activity-detection"), "sound", "works on sound"),
    (("feature-extraction", "sentence-similarity", "text-ranking"), "search", "is made for searching, not for answers"),
    (("image-classification", "object-detection", "image-segmentation", "depth-estimation", "image-feature-extraction", "mask-generation", "zero-shot-image-classification"), "look", "sorts or measures pictures"),
]


def kind_of(d):
    """(kind, words) of a model by its page; ("text", "") for one that answers in words"""
    tag = d.get("pipeline_tag") or ""
    for tags, k, w in KINDS:
        if tag in tags: return k, w
    return "text", ""


def parse(text):
    """what the owner pasted: ("file", path) or ("page", repo, file or None, the label of a file or None)"""
    t = (text or "").strip().strip("\"'").strip(); t = re.sub(r"^(?:ollama\s+(?:run|pull)|llama-(?:cli|server)\s+-hf)\s+", "", t, flags=re.I)
    if re.match(r"^(?:[a-z]:[\\/]|\\\\)", t, re.I) or os.name != "nt" and os.path.isabs(t): return "file", t
    m = PAGE.match(t)
    if m: return "page", m.group(1), urllib.parse.unquote(m.group(2)) if (m.group(2) or "").lower().endswith((".gguf", ".safetensors")) else None, m.group(3)
    m = NAME.fullmatch(t)
    if m: return "page", m.group(1), None, m.group(2)
    return None


def groups(files):
    """the model files of a page, a file in pieces counted as one: [{name, parts, size, whole}]"""
    g = {}
    for n, f in files.items():
        b = os.path.basename(n)
        if re.search(r"mmproj|imatrix|\bvocab|(?:^|[-_.])(?:mtp|draft|dflash|eagle|lora|encoder)(?=[-_.])", b, re.I): continue
        m = re.match(r"(.*)-(\d{5})-of-(\d{5})\.gguf$", n); x = g.setdefault(m.group(1) if m else n, {"parts": [], "of": int(m.group(3)) if m else 1}); x["parts"].append(dict(f, path=n))
    return [{"name": n, "parts": sorted(x["parts"], key=lambda p: p["path"]), "size": sum(p["size"] for p in x["parts"]), "whole": len(x["parts"]) == x["of"]} for n, x in g.items()]


def fits(size, room, moe, most):
    """(how it would run here, in the owner's words) for a file of this size. `room`: hw.room; how is None: it does not run here"""
    if size > most * GB: return None, "Bigger than your limit of %d GB per model (Models and updates)." % most
    if room["ram"]: return ("ram", "Runs from main memory.") if size <= room["ram"] * GB else (None, "Too big: this PC has room for a model of about %.0f GB." % room["ram"])
    if size <= room["card"] * GB: return "card", "Fits whole on the graphics card."
    if size <= room["split"] * GB: return "split", "Bigger than the graphics card: part of it runs from main memory, which is slower." if moe else "Bigger than the graphics card, and of a kind that gets very slow then."
    return None, "Too big: this PC has room for a model of about %.0f GB." % max(room.values())


def coarse(U, name, bits):
    """how finely a file keeps the weights: by the label in its name, because big tables beside the weights hide it in the size"""
    m = re.findall(r"[-_.]((?:IQ|Q)\d(?:_[A-Z]+)*)", os.path.basename(name), re.I)
    return next((U.NOMINAL[k] for k in sorted(U.NOMINAL, key=len, reverse=True) if m and m[-1].upper().startswith(k)), bits)


def grain(bits):
    """what the size of a file means for its answers"""
    if not bits: return ""
    return "low, it makes more mistakes" if bits < 2.6 else "fair" if bits < 3.6 else "good" if bits < 5.7 else "very good" if bits < 9 else "full, as its makers have it"


def others(U, repo):
    """pages that have this model as a file for the engine, the known publishers first. Builds without safety training only when the owner's link is one"""
    q = urllib.parse.urlencode([("filter", "base_model:quantized:" + repo), ("filter", "gguf"), ("sort", "downloads"), ("direction", -1), ("limit", 20)])
    try: l = U.js(U.HF + "/api/models?" + q)
    except (U.Fail, U.Wait): return []
    known = [p.lower() for p in U.settings()["publishers"]]; l = [d["id"] for d in l if d.get("id") and (U.BAD.search(repo) or not U.bad(d)) and not d.get("gated")]
    return sorted(l, key=lambda i: known.index(i.split("/")[0].lower()) if i.split("/")[0].lower() in known else 99)[:4]


def look_page(U, repo, file=None, label=None):
    """what the page holds, and how each file would run here"""
    try: d, files = U.repo_info(repo)
    except U.Fail as e:
        if re.search(r"answered (401|404)", str(e)): raise U.Fail("Hugging Face has no model called %s, or shows it only to people who signed in there" % repo)
        raise
    repo = d.get("id") or repo; name = repo.split("/")[1]; k, w = kind_of(d); r = {"id": repo, "name": re.sub(r"[-_.]?GGUF$", "", name, flags=re.I), "maker": repo.split("/")[0], "url": U.HF + "/" + repo, "kind": k, "builds": [], "others": [],
        "known": repo.split("/")[0].lower() in [p.lower() for p in U.settings()["publishers"]], "licence": next((t[8:] for t in d.get("tags") or [] if t.startswith("license:")), "")}
    makes = "" if d.get("pipeline_tag") else recipes.knows(U, repo, d)
    if k == "picture" or not d.get("pipeline_tag") and (pictures.family(repo) or makes == "pictures"): return pictures.look_page(U, dict(r, kind="picture"), repo, d, file)
    if k == "video" or not d.get("pipeline_tag") and (films.family(repo) or makes == "videos"): return films.look_page(U, dict(r, kind="video"), repo, d, file)
    if k != "text": return dict(r, why="This model %s. The engine here runs models that answer in words, so it cannot run this one." % w)
    if not files:
        r["others"] = others(U, repo)
        return dict(r, why="This page has the model as its makers use it. The engine needs a GGUF file" + (", and these pages have one:" if r["others"] else ", and no page with one was found."))
    if d.get("gated"): return dict(r, why="Its maker wants a form filled in first. Do that on its page, download the file there, and choose it here as a file.")
    g = d.get("gguf") or {}; n = g.get("total") or 0; n = n if n > 10 ** 7 else 0; moe = U.is_moe(name, d); room = U.room(); most = U.settings()["maxFileGb"]; bs = [x for x in groups(files) if x["whole"]]
    for x in bs:
        how, t = fits(x["size"], room, moe, most); b = round(U.real_bits(x["name"], x["size"], n), 2) if n else 0
        x.update(file=x["name"].split("/")[-1], bits=b, how=how, note=t, grain=grain(coarse(U, x["name"], b)))
    pick, why = U.pick(files, n, moe, repo.split("/")[0], room, name); best = pick["name"] if pick else next((x["name"] for x in sorted(bs, key=lambda x: -x["size"]) if x["how"]), None)
    if file: best = next((x["name"] for x in bs if any(p["path"] == file for p in x["parts"])), best)
    if label: best = next((x["name"] for x in bs if re.search(r"(?:^|[-_.])%s(?:$|[-_.])" % re.escape(label), x["file"], re.I)), best)
    bs.sort(key=lambda x: -x["size"])
    if len(bs) > SHOW:                    # those that run here, and the one the owner named
        keep = [x for x in bs if x["how"] or x["name"] == best]; bs = (keep or bs)[:SHOW]
    for x in bs: x["best"] = x["name"] == best; x.pop("whole")
    e = U.eyes.choose(files, best or "") if U.settings()["pictures"] else None
    r.update(builds=bs, params=n, active=setup.active(name, n), context=g.get("context_length"), arch=g.get("architecture"), moe=moe, bases=sorted(U.bases(d)), eyes=e, created=(d.get("createdAt") or "")[:10], likes=d.get("likes") or 0)
    if not bs: r["why"] = "No file on this page is a whole model for the engine."
    elif not any(x["how"] for x in bs): r["why"] = "None of its files fits this PC."
    return r


# ---------------------------------------------------------------- a file on this PC
SIZES = {0: 1, 1: 1, 2: 2, 3: 2, 4: 4, 5: 4, 6: 4, 7: 1, 10: 8, 11: 8, 12: 8}


def header(path):
    """what a GGUF file says about itself: its facts (no lists), and how many weights it holds. ValueError: not such a file"""
    end = os.path.getsize(path)
    with open(path, "rb") as f:
        def u(fmt):
            n = struct.calcsize(fmt); b = f.read(n)
            if len(b) < n: raise ValueError("it ends in the middle")
            return struct.unpack(fmt, b)[0]
        def text():
            n = u("<Q")
            if n > min(end, 64 << 20): raise ValueError("a length in it is wrong")
            return f.read(n).decode("utf-8", "replace")
        if f.read(4) != b"GGUF": raise ValueError("not a GGUF file")
        v = u("<I")
        if v not in (2, 3): raise ValueError("a GGUF file of version %d" % v)
        tensors, facts = u("<Q"), u("<Q")
        if tensors > 1_000_000 or facts > 100_000: raise ValueError("a number in it is wrong")
        def value(t, depth=0):
            if t == 8: return text()
            if t == 9:
                it, n = u("<I"), u("<Q")
                if depth > 2 or n > end: raise ValueError("a list in it is wrong")
                if it in SIZES: f.seek(n * SIZES[it], 1); return None
                for _ in range(n): value(it, depth + 1)
                return None
            if t not in SIZES: raise ValueError("a kind of value that is not known")
            return u({0: "<B", 1: "<b", 2: "<H", 3: "<h", 4: "<I", 5: "<i", 6: "<f", 7: "<?", 10: "<Q", 11: "<q", 12: "<d"}[t])
        got = {}
        for _ in range(facts):
            k = text(); t = u("<I"); x = value(t)
            if x is not None: got[k] = x
        n = 0
        for _ in range(tensors):
            text(); dims = u("<I")
            if dims > 8: raise ValueError("a part of it is wrong")
            c = 1
            for _ in range(dims): c *= u("<Q")
            u("<I"); u("<Q"); n += c
        return got, n


def pieces(path):
    """the pieces of a model that comes in several files, or just this one; None: some are missing"""
    m = re.match(r"(.*)-(\d{5})-of-(\d{5})\.gguf$", path, re.I)
    if not m: return [path]
    l = ["%s-%05d-of-%s.gguf" % (m.group(1), i + 1, m.group(3)) for i in range(int(m.group(3)))]
    return l if all(os.path.isfile(p) for p in l) else None


def look_file(U, path):
    """a model file on this PC: what it is, and how it would run here"""
    p = os.path.abspath(path); base = os.path.basename(p)
    if p.startswith("\\\\"): raise U.Fail("a model has to be on a drive of this PC, not on another one")
    if not os.path.isfile(p): raise U.Fail("there is no file at %s" % p)
    if base.lower().endswith(".safetensors"): return pictures.look_file(U, p)
    if re.search(r"\.(bin|pt|pth|ckpt|onnx)$", base, re.I): raise U.Fail("this is a model as its makers use it. The engine needs a GGUF file: look for the same name with GGUF on Hugging Face, and paste the link here")
    if "mmproj" in base.lower(): raise U.Fail("this is the part that lets a model see pictures. Choose the model's own file; the part beside it is found by itself")
    l = pieces(p)
    if not l: raise U.Fail("this model comes in several files, and not all of them are in the folder")
    p = l[0]; base = os.path.basename(p)                # (whichever piece was chosen: the engine wants the first)
    try: facts, n = header(l[0])
    except (OSError, ValueError, struct.error) as e: raise U.Fail("this file cannot be used: %s" % (e if isinstance(e, ValueError) else "it could not be read"))
    arch = str(facts.get("general.architecture") or "")
    if arch in ("clip", "mmproj"): raise U.Fail("this is the part that lets a model see pictures, not a model")
    pic = films.look_file(U, p, facts) or recipes.look_file(U, p, facts) or pictures.look_file(U, p, facts)
    if pic: return pic
    if arch == "ltxv": raise U.Fail("this model makes videos, but it is of a kind that Vabrik cannot set up yet. This one works: %s" % films.KNOWN)
    if not arch or arch in ("dflash", "dspark", "eagle3", "imatrix"): raise U.Fail("this is a helper file that belongs to a model, not a model")
    for x in l[1:]:
        try: n += header(x)[1]
        except (OSError, ValueError, struct.error): raise U.Fail("one of its files cannot be used: %s" % os.path.basename(x))
    size = sum(os.path.getsize(x) for x in l); name = re.sub(r"(-\d{5}-of-\d{5})?\.gguf$", "", base, flags=re.I); moe = bool(facts.get(arch + ".expert_count")) or U.is_moe(name, {}); how, t = fits(size, U.room(), moe, 10 ** 6); b = round(U.real_bits(base, size, n), 2) if n else 0
    r = {"id": "file:" + U.slug(name)[:60], "name": name[:60], "maker": "", "url": "", "kind": "text", "known": False, "licence": str(facts.get("general.license") or ""), "path": p, "others": [], "params": n, "active": setup.active(name, n), "context": facts.get(arch + ".context_length"), "arch": arch,
         "moe": moe, "bases": [], "eyes": None, "created": "", "likes": 0, "builds": [{"name": base, "file": base, "size": size, "parts": [], "bits": b, "how": how, "note": t, "grain": grain(coarse(U, base, b)), "best": True}]}
    return r if how else dict(r, why="It does not fit this PC.")


def loose(U):
    """model files in the models folder that no model of the list uses: the owner may have put them there"""
    import away
    used = {os.path.abspath(U.absp(c["server"]["model"])).lower() for c in U.cards()} | {os.path.abspath(U.absp(f["model"])).lower() for f in U.st()["finds"].values() if f.get("model")} | {os.path.abspath(U.absp(m)).lower() for m in U.st()["mine"]} | pictures.files(U)
    out = []; root = os.path.abspath(U.MODELS)
    for d, dirs, names in os.walk(root):
        dirs[:] = [x for x in dirs if not x.startswith(".") and not os.path.islink(os.path.join(d, x))] if d[len(root):].count(os.sep) < 3 else []
        for n in sorted(names):
            p = os.path.join(d, n); m = re.search(r"-(\d{5})-of-\d{5}\.gguf$", n, re.I)
            if n.lower().endswith(".safetensors") and p.lower() not in used and os.path.basename(os.path.dirname(os.path.dirname(p))) != "picture-parts":
                try: whole = recipes.names_it(U, n) or pictures.by_parts(pictures.tensors(p), n)[0]
                except (OSError, ValueError): whole = ""
                if whole:
                    try: out.append({"path": p, "name": n[:-12], "size": os.path.getsize(p), "key": away.key(U, p)})
                    except OSError: pass
                continue
            if not n.lower().endswith(".gguf") or films.part(n) or recipes.high(n) or os.path.basename(os.path.dirname(os.path.dirname(p))) == "picture-parts" or "mmproj" in n.lower() or m and m.group(1) != "00001" or p.lower() in used: continue
            try: out.append({"path": p, "name": n[:-5], "size": sum(os.path.getsize(x) for x in pieces(p) or [p]), "key": away.key(U, p)})
            except OSError: pass
    return out[:20]


# ---------------------------------------------------------------- what the page asks for
def act(U, cmd, a):
    st = U.st(); S = st.setdefault("own", {}); x = a[0] if a else ""
    if cmd == "own-end": st["own"] = {}; U.save(); return
    if cmd == "own-folder": S["loose"] = loose(U); S["folder"] = U.MODELS; U.save(); return
    if cmd == "own":
        S.pop("look", None); S.pop("why", None); S["text"] = x[:400]; w = parse(x)
        try:
            if not w: raise U.Fail("Paste the address of a model's page on Hugging Face, like huggingface.co/maker/model")
            S["look"] = look_file(U, w[1]) if w[0] == "file" else look_page(U, *w[1:])
        except (U.Fail, U.Wait) as e: S["why"] = str(e); U.save(); raise
        S["at"] = int(time.time() * 1000); U.save(); return
    if cmd == "own-take":
        R = st.get("setup", {}).get("run")
        if R and not R.get("done"): raise U.Fail("another setup is still going on. This one can start after it")
        r = S.get("look") or {}; b = next((b for b in r.get("builds") or [] if b["name"] == x), None)
        if not b: raise U.Fail("this file is not on the list any more. Look at the model again")
        if not b["how"]: raise U.Fail("it does not fit this PC")
        import away
        b = next(y for y in away.mark(U, json.loads(json.dumps(r)))["builds"] if y["name"] == x)
        if b.get("have") == "list": raise U.Fail("this model is in your list already")
        f = {k: v for k, v in r.items() if k not in ("builds", "others", "known", "kind", "path", "why")}
        f.update(status="chosen", why="", asked=True, own=True, trusted=r.get("known", False), how=b["how"], size=b["size"], parts=b["parts"], file=b["file"], bits=b["bits"], score=0)
        # (one that lies among the models already is used where it lies)
        if r.get("path") or b.get("at") and r.get("kind") == "text": f.update(model=U.rel(r.get("path") or b["at"])); f.pop("parts")
        setup.act(U, "setup", [json.dumps({"engine": U.kind(), "models": [r["id"]]})], {r["id"]: f}); return
    raise U.Fail("unknown command")
