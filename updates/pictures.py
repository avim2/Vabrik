"""Models that make pictures, for "Add a model" (own.py) and a setup (setup.py).

They run on an engine of their own, stable-diffusion.cpp. It is one build, named here with its checksum: a newer one comes with a newer Vabrik, never by itself.
Most of these models come in parts (what paints, what reads the words, what turns the result into a picture). The owner names the first; the others are known here for
each family, and are fetched from the pages below with the checksum that Hugging Face lists. Then one picture is made as a trial, and only then is the model on the list.
Its card is made here and read by src/pictures.rs, which starts it."""
import base64, json, os, re, struct, subprocess, time, urllib.request, zlib
import sysdep
from sysdep import NOWIN, NT
GB = 10 ** 9
KIND = "picture-server"
ENGINE = {"tag": "master-1339-75c49f8", "dir": "sd.cpp-vulkan-master-1339-75c49f8",
    "url": "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1339-75c49f8/sd-master-75c49f8-bin-" + ("win-vulkan-x64.zip" if NT else "Linux-Ubuntu-24.04-x86_64-vulkan.zip")}
ENGINE.update({"size": 23990201, "sha": "3b4370718652aa5590baa383454e9448ac58d2126f2208dbcd081f494f9db9cf"} if NT else {"size": 40655466, "sha": "4e9da9028433ac046fcadcd5928ed004845ae1a2624660f085264b361c9b6974"})
SERVER = sysdep.exe("sd-server")
QWEN4B = ("llm", "unsloth/Qwen3-4B-GGUF", "Qwen3-4B-Q4_K_M.gguf")
QWEN8B = ("llm", "unsloth/Qwen3-8B-GGUF", "Qwen3-8B-Q4_K_M.gguf")
AE = ("vae", "Comfy-Org/Z-Image-Turbo", "split_files/vae/ae.safetensors")
AE2 = ("vae", "Comfy-Org/Flux-2-Klein-4B", "split_files/vae/flux2-vae.safetensors")
CLIP = ("clip_l", "comfyanonymous/flux_text_encoders", "clip_l.safetensors")
T5 = ("t5xxl", "comfyanonymous/flux_text_encoders", "t5xxl_fp8_e4m3fn.safetensors")
# family: its name, the parts it needs, steps, cfg ("guidance"), and whether it was made for so few steps. As the engine's own notes have them (docs/models)
FAMILIES = {
    "z-image-turbo": ("Z-Image Turbo", [QWEN4B, AE], 8, 1.0, True), "z-image": ("Z-Image", [QWEN4B, AE], 28, 5.0, False),
    "flux2-klein-4b": ("FLUX.2 klein 4B", [QWEN4B, AE2], 4, 1.0, True), "flux2-klein-base-4b": ("FLUX.2 klein base 4B", [QWEN4B, AE2], 20, 4.0, False),
    "flux2-klein-9b": ("FLUX.2 klein 9B", [QWEN8B, AE2], 4, 1.0, True), "flux2-klein-base-9b": ("FLUX.2 klein base 9B", [QWEN8B, AE2], 20, 4.0, False),
    "flux1-schnell": ("FLUX.1 schnell", [CLIP, T5, AE], 4, 1.0, True), "flux1-dev": ("FLUX.1 dev", [CLIP, T5, AE], 20, 1.0, False),
    "sdxl": ("Stable Diffusion XL", [], 25, 6.0, False), "sdxl-turbo": ("SDXL Turbo", [], 4, 1.0, True), "sdxl-quick": ("Stable Diffusion XL, quick", [], 8, 1.5, True),
    "sd1": ("Stable Diffusion 1.5", [], 25, 7.0, False), "sd2": ("Stable Diffusion 2.1", [], 25, 7.0, False)}
WHOLE = ("sdxl", "sdxl-turbo", "sdxl-quick", "sd1", "sd2")          # everything in one file
KNOWN = "Z-Image, FLUX.1, FLUX.2 klein and Stable Diffusion (1.5, 2.1, XL)"
# those that were taught on smaller pictures: bigger ones come out with everything twice
SHAPES = {"sd1": {"square": [512, 512], "wide": [768, 448], "tall": [448, 768]}, "sd2": {"square": [768, 768], "wide": [1024, 576], "tall": [576, 1024]}}
SHAPES["sdxl-turbo"] = SHAPES["sd1"]
FEW = 2.5 * GB                # what the engine needs beside the files, for a picture of 1024 x 1024 (measured: 1.8 GB)


def family(text):
    """the family by names: the page, the pages it was made from, the file. "" when none is known"""
    t = re.sub(r"[\s_.]+", "-", text.lower()); has = lambda *w: any(re.search(x, t) for x in w)
    if has(r"z-?image"): return "z-image-turbo" if has("turbo") else "" if has("edit", "omni") else "z-image"
    if has(r"flux-?2"):
        m = re.search(r"klein-(base-)?(4|9)b", t)
        return "flux2-klein-%s%sb" % (m.group(1) or "", m.group(2)) if m else ""
    if has(r"flux-?1|flux-dev|flux-schnell"): return "" if has("kontext", "fill", "redux", "canny", "depth", "krea") else "flux1-schnell" if has("schnell") else "flux1-dev" if has("dev") else ""
    if has(r"sdxl|stable-diffusion-xl|sd-?xl|pony|illustrious"): return "sdxl-turbo" if has("sdxl-turbo") else "sdxl-quick" if has("lightning", "hyper", "lcm", "dmd2?", "turbo") else "sdxl"
    if has(r"stable-diffusion-2|sd-?2-1|sd-v2"): return "sd2"
    if has(r"stable-diffusion-v?1|sd-?v?1-?[45]"): return "sd1"
    return ""


def tensors(path):
    """the names and shapes in a .safetensors file; only its head is read"""
    end = os.path.getsize(path)
    with open(path, "rb") as f:
        b = f.read(8)
        n = struct.unpack("<Q", b)[0] if len(b) == 8 else 0
        if not 2 <= n <= min(end - 8, 100 << 20): raise ValueError("not a file of this kind")
        try: d = json.loads(f.read(n))
        except ValueError: raise ValueError("its head cannot be read")
    if not isinstance(d, dict): raise ValueError("its head cannot be read")
    d = {k: v.get("shape") or [] for k, v in d.items() if k != "__metadata__" and isinstance(v, dict)}
    if not d: raise ValueError("there are no weights in it")
    return d


def by_parts(d, name):
    """(family, everything in one file) of a .safetensors file, by what lies in it; the name only decides between twins. ("", ...) when it is none we know"""
    any_ = lambda *w: any(k.startswith(w) or any(("." + x) in k for x in w) for k in d); shape = lambda end: next((v for k, v in d.items() if k.endswith(end)), [])
    if any_("lora_unet", "lora_te") or any(".lora_" in k or ".alpha" in k for k in d): return "", False
    whole = any_("text_encoders.") and any_("vae.", "first_stage_model.")
    if any_("first_stage_model.") and any_("cond_stage_model.", "conditioner."):
        if any_("conditioner."): f = family(name); return f if f.startswith("sdxl") else "sdxl-quick" if re.search(r"lightning|hyper|lcm|turbo|dmd", name, re.I) else "sdxl", True
        return "sd2" if (shape("attn2.to_k.weight") or [0, 0])[-1] == 1024 else "sd1", True
    if any_("double_stream_modulation_img"):
        w = (shape("img_in.weight") or [0])[0]; k = {3072: "4b", 4096: "9b"}.get(w)
        return "flux2-klein-%s%s" % ("base-" if "base" in name.lower() else "", k) if k else "", whole
    if any_("double_blocks.") and any_("single_blocks."): return "flux1-dev" if any_("guidance_in.") else "flux1-schnell", whole
    if any_("cap_embedder.") and any_("noise_refiner."): return "z-image-turbo" if "turbo" in name.lower() else "z-image", whole
    return "", False


def card_gb(U):
    c = U.hw.card(U.pc()); return (c or {}).get("gb") or 0


def fits(U, size, parts):
    """(how, words, arguments) for a model file and its parts here. how None: it does not run"""
    have = card_gb(U) * GB * 1.0737; ram = (U.pc().get("ramGb") or U.pc().get("ram") or 0) * GB
    if not have: return None, "Making pictures needs a graphics card of its own, and this PC has none.", []
    if size + parts + FEW <= have - 1.5 * GB: return "card", "Fits whole on the graphics card.", []
    if size + FEW <= have - 1.5 * GB and (not ram or size + parts + 6 * GB <= ram): return "split", "Tight on the graphics card: its parts wait in main memory, which is a little slower.", ["--offload-to-cpu"]
    return None, "Too big for this PC's graphics card.", []


# ---------------------------------------------------------------- looking at one
def listing(U, repo):
    """a page and all its files that have a checksum"""
    d = U.js(U.HF + "/api/models/" + repo + "?blobs=true"); files = {}
    for s in d.get("siblings") or []:
        l = s.get("lfs") or {}
        # (a name that Windows reads as another place is no name of a file)
        if l.get("sha256") and not re.search(r'[:*?"<>|\\\x00-\x1f]|(?:^|/)\.\.?(?:/|$)', s["rfilename"]): files[s["rfilename"]] = {"size": l.get("size") or s.get("size") or 0, "sha": l["sha256"]}
    return d, files


def parts_of(U, fam):
    """the other parts of a family: [{part, repo, path, size, sha}]"""
    out = []; pages = {}
    for part, repo, path in FAMILIES[fam][1]:
        if repo not in pages: pages[repo] = listing(U, repo)[1]
        f = pages[repo].get(path)
        if not f: raise U.Fail("a part that this model needs is not at its place any more (%s)" % path.split("/")[-1])
        out.append(dict(f, part=part, repo=repo, path=path))
    return out


def also(U, more):
    """what comes beside the model's own file, in the owner's words"""
    left = sum(p["size"] for p in more if not os.path.exists(place(U, p)))
    return "" if not more else "The parts it needs beside this file are here already." if not left else "The parts it needs beside this file come with it (%.1f GB)." % (left / GB)


def place(U, p): return os.path.join(U.MODELS, "picture-parts", U.slug(p["repo"].split("/")[1])[:40], os.path.basename(p["path"]))


def look_page(U, r, repo, d, file=None):
    """own.look_page for a model that makes pictures. `r`: what is known of the page"""
    base = " ".join(t.split(":")[-1] for t in d.get("tags") or [] if t.startswith("base_model:")); fam = family(repo); files = listing(U, repo)[1]
    if any(t == "lora" or t.startswith("base_model:adapter:") for t in d.get("tags") or []): return dict(r, why="This is an add-on (a LoRA) for a picture model, not a model of its own. Vabrik cannot use add-ons yet.")
    if d.get("gated"): return dict(r, why="Its maker wants a form filled in first. Do that on its page, download the file there, and choose it here as a file.")
    ok = lambda n: re.search(r"\.(gguf|safetensors)$", n, re.I) and not re.search(r"lora|vae|text_encoder|clip|t5|control|adapter|embed|refiner|inpaint|nvfp4|mxfp|fp4|convrot|scaled|mixed|svdq|bnb|-\d{5}-of-|(?:^|/)(?:unet|transformer|prior)/", n, re.I) and files[n]["size"] > (0 if U.TEST else GB)
    names = [n for n in files if ok(n)]; alone = [n for n in names if n.lower().endswith(".gguf")] or names
    if not fam and alone: fam = next((f for f in map(family, alone) if f), "")
    import recipes
    # (made from another model it can still be one of its own kind, as Chroma is from FLUX.1: then the page it was made from says nothing)
    if not fam and not any(any(recipes.match(U, n.split("/")[-1], repo)) for n in alone): fam = family(base)
    if not fam:
        return recipes.look_page(U, r, repo, d, file) or dict(r, why="This model makes pictures, but it is of a kind that Vabrik cannot set up yet. These work: %s, and %d others that the engine has recipes for." % (KNOWN, sum(x["makes"] == "pictures" for x in recipes.known(U)["list"])))
    if not alone: return dict(r, why="No file on this page is a whole model for the picture engine. Look for a page with one .safetensors or .gguf file.")
    more = parts_of(U, fam); extra = sum(p["size"] for p in more); bs = []
    for n in sorted(alone, key=lambda n: -files[n]["size"]):
        how, t, _ = fits(U, files[n]["size"], extra); bs.append({"name": n, "file": n.split("/")[-1], "size": files[n]["size"], "parts": [dict(files[n], path=n)], "bits": 0, "how": how, "note": t, "grain": ""})
    good = [b for b in bs if b["how"] == "card"] or [b for b in bs if b["how"]]; best = next((b for b in bs if file and b["name"] == file), None) or (good[0] if good else None)
    # (the finest one that fits; full 16-bit files only when nothing finer than 8 bits is there: they look the same)
    q8 = [b for b in good if re.search(r"q8", b["file"], re.I)]; best = best if file and best else q8[0] if q8 else best
    for b in bs: b["best"] = b is best
    r = dict(r, builds=bs[:24], makes="pictures", family=fam, familyName=FAMILIES[fam][0], needs=more, extra=extra, also=also(U, more), params=0, active=0, context=None, arch="", moe=False, bases=base.split(), eyes=None, created=(d.get("createdAt") or "")[:10], likes=d.get("likes") or 0)
    if not good: r["why"] = "None of its files fits this PC."
    return r


def look_file(U, p, facts=None):
    """a picture model as a file on this PC. None: it is not one (`facts`: what a GGUF file says of itself)"""
    base = os.path.basename(p); name = re.sub(r"\.(gguf|safetensors)$", "", base, flags=re.I); fam, whole = "", False
    if facts is not None:
        if str(facts.get("general.architecture") or "") not in ("", "flux", "flux2", "lumina2", "sdxl", "sd1", "sd", "z-image", "z_image"): return None
        fam = family(name) or family(str(facts.get("general.name") or ""))
        if not fam: return None if not facts.get("general.architecture") else _no(U)
    else:
        try: fam, whole = by_parts(tensors(p), name)
        except (OSError, ValueError) as e: raise U.Fail("this file cannot be used: %s. A model that answers in words has to be a GGUF file" % (e if isinstance(e, ValueError) else "it could not be read"))
        import recipes
        r = None if whole or family(name) else recipes.look_file(U, p)
        if r or not fam: return r or _no(U)
    more = [] if whole else parts_of(U, fam); extra = sum(x["size"] for x in more); size = os.path.getsize(p); how, t, _ = fits(U, size, extra)
    r = {"id": "file:" + U.slug(name)[:60], "name": name[:60], "maker": "", "url": "", "kind": "picture", "known": False, "licence": "", "path": p, "others": [], "makes": "pictures", "family": fam, "familyName": FAMILIES[fam][0], "needs": more, "extra": extra, "also": also(U, more), "params": 0, "active": 0,
        "context": None, "arch": "", "moe": False, "bases": [], "eyes": None, "created": "", "likes": 0, "builds": [{"name": base, "file": base, "size": size, "parts": [], "bits": 0, "how": how, "note": t, "grain": "", "best": True}]}
    return r if how else dict(r, why=t)


def _no(U): raise U.Fail("this file is not a whole picture model of a kind that Vabrik can set up. These work: %s. A model that answers in words has to be a GGUF file" % KNOWN)


# ---------------------------------------------------------------- setting it up
def engine(U):
    """the picture engine, once for all of these models"""
    e = dict(ENGINE)
    if U.TEST and os.environ.get("UPD_SD"): e.update(json.loads(os.environ["UPD_SD"]))
    d = os.path.join(U.LLM, e["dir"])
    if not os.path.isfile(os.path.join(d, SERVER)):
        z = os.path.join(U.LLM, "dl", "engine", os.path.basename(e["url"])); U.fetch(e["url"], z, e["sha"], e["size"], "the picture engine", asked=True); U.shutil.rmtree(d + ".new", ignore_errors=True)
        U.unpack(z, d + ".new")
        if not os.path.isfile(os.path.join(d + ".new", SERVER)): raise U.Fail("the picture engine's archive does not hold its program")
        U.put_there(d + ".new", d); os.remove(z)
    return e["dir"]


def gone(U, f):
    """its file is not there any more (deleted by hand, say): then it is fetched again. One of the owner's own cannot be"""
    if not f.get("model") or os.path.isfile(U.absp(f["model"])): return
    if not f.get("parts"): raise U.Fail("its file is no longer on this PC (%s)" % f["model"])
    f.pop("model")


def parts_go(U, i):
    """the parts that were fetched for this model and that no other one needs go with it"""
    st = U.st(); f = st["finds"][i]; root = os.path.normcase(os.path.realpath(os.path.join(U.MODELS, "picture-parts"))) + os.sep; norm = lambda p: os.path.normcase(os.path.realpath(p))
    def of(x): return {norm(p): p for p in [U.absp(b) for b in (x.get("beside") or {}).values() if isinstance(b, str)] + [place(U, p) for p in x.get("needs") or [] if p.get("repo") and p.get("path")]}
    keep = {norm(p) for p in files(U)} | {p for j, x in st["finds"].items() if j != i and x.get("status") not in ("dropped", "found", "listed", "ignored") for p in of(x)}
    for k, p in of(f).items():
        if not k.startswith(root) or k in keep: continue
        for x in ("", ".part", ".done.json"):
            if os.path.exists(p + x): os.remove(p + x)
        try: os.rmdir(os.path.dirname(p))
        except OSError: pass
    f.pop("beside", None)


def get(U, i):
    """the model's file (or where the owner's own lies)"""
    f = U.st()["finds"][i]; gone(U, f); f["status"] = "downloading"; f.setdefault("started", int(time.time() * 1000)); U.save()
    if not f.get("model"):
        d = os.path.join(U.MODELS, U.slug(f["maker"] + "-" + f["name"])[:60]); p = f["parts"][0]; to = os.path.join(d, os.path.basename(p["path"])); f["dir"] = U.rel(d)
        U.fetch(U.HF + "/%s/resolve/main/%s" % (i, U.urllib.parse.quote(p["path"])), to, p["sha"], p["size"], os.path.basename(p["path"]), asked=True); f["model"] = U.rel(to); f["mine"] = True
        U.st().setdefault("origin", {})[f["model"]] = {"repo": i, "name": os.path.basename(p["path"])}
    U.save()


def get_parts(U, i):
    """its parts, each once for every model that needs it"""
    f = U.st()["finds"][i]; f["beside"] = {}
    for p in f.get("needs") or []:
        to = place(U, p); U.fetch(U.HF + "/%s/resolve/main/%s" % (p["repo"], U.urllib.parse.quote(p["path"])), to, p["sha"], p["size"], os.path.basename(p["path"]), asked=True); f["beside"][p["part"]] = U.rel(to)
    U.save()


class Empty(Exception):
    why = "its trial picture came out empty, so it does not work with this engine"


def flat(png):
    """one colour all over (a black picture, mostly): what a model gives that does not work here"""
    if png[:8] != b"\x89PNG\r\n\x1a\n": return True
    at, data = 8, b""
    while at + 8 <= len(png):
        n, t = struct.unpack(">I4s", png[at:at + 8]); data += png[at + 8:at + 8 + n] if t == b"IDAT" else b""; at += 12 + n
    try: raw = zlib.decompress(data)
    except zlib.error: return True
    w, h = struct.unpack(">II", png[16:24]); row = max(1, len(raw) // max(1, h)); some = b"".join(raw[y * row + 1:(y + 1) * row] for y in range(0, h, max(1, h // 64)))
    return len(set(some)) < 12


def ask(port, key, path, body=None, wait=20):
    r = urllib.request.Request("http://127.0.0.1:%d%s" % (port, path), None if body is None else json.dumps(body).encode(), {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(r, timeout=wait) as x: return json.loads(x.read() or b"null")


_PIN = {}
def pinned(U):
    """for a card: the setting that keeps this engine on the biggest graphics card. It runs by Vulkan, and Vulkan's numbers are the same for llama.cpp's engine
    of that kind, which can be asked; where that is not here, nothing is set"""
    v = U.engines_here("vulkan")
    if v and v[0] not in _PIN: _PIN[v[0]] = U.pin(v[0]) or {}
    return {"env": _PIN[v[0]]} if v and _PIN[v[0]] else {}


def serve(U, build, more, work):
    """the engine for one trial, on this PC only and with a key of its own. work(ask, alive, why) is done while it runs; afterwards it and its key are gone"""
    port = int(os.environ.get("UPD_SD_PORT") or 8121) if U.TEST else 8121; key = os.urandom(16).hex(); lab = os.path.join(U.STATE, "pictures"); os.makedirs(lab, exist_ok=True); kf = os.path.join(lab, "trial.key")
    with open(kf, "w") as h: h.write(key)
    exe = json.loads(os.environ["UPD_SD_SERVER"]) if U.TEST and os.environ.get("UPD_SD_SERVER") else [os.path.join(U.LLM, build, SERVER)]
    args = ["--listen-ip", "127.0.0.1", "--listen-port", str(port), "--api-key-file", kf, "--autodl", "off", "--no-media-view", "--output-dir", lab]
    log = open(os.path.join(lab, "trial.log"), "wb"); t0 = time.time(); p = subprocess.Popen(exe + args + more, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, creationflags=NOWIN, cwd=U.LLM, env=dict(os.environ, **pinned(U).get("env", {})))
    def why():
        log.flush()
        try: t = open(log.name, encoding="utf-8", errors="replace").read()[-6000:]
        except OSError: return ""
        l = [x.split("] ", 1)[-1].strip() for x in t.splitlines() if re.search(r"\[ERROR|error:|failed", x, re.I)]
        return " (%s)" % l[-1][:160] if l else ""
    def alive(when):
        if p.poll() is not None: raise U.Fail("the picture engine stopped %s%s" % (when, why()))
    try:
        up = False
        while time.time() - t0 < 120 and not up:
            if p.poll() is not None: raise U.Fail("the picture engine did not start with it" + why())
            try: urllib.request.build_opener(urllib.request.ProxyHandler({})).open("http://127.0.0.1:%d/" % port, timeout=3).close(); up = True
            except OSError: time.sleep(0.3)
        if not up: raise U.Fail("the picture engine did not start with it" + why())
        work(lambda path, body=None: ask(port, key, path, body, 60), alive, why)
    except (OSError, KeyError, ValueError) as e: raise U.Fail("the picture engine gave no usable answer (%s)%s" % (repr(e)[:80], why()))
    finally:
        p.kill(); p.wait(); log.close()
        try: os.remove(kf)
        except OSError: pass


def trial(U, i, build):
    """one picture, twice: from a cold start and then again, which is how long the owner will wait. Keeps the first one to look at"""
    f = U.st()["finds"][i]; fam = f["family"]; _, _, steps, cfg, few = FAMILIES[fam]; lab = os.path.join(U.STATE, "pictures"); side = SHAPES.get(fam, {}).get("square") or [1024, 1024]; secs = []
    args = ["--model" if f.get("whole") else "--diffusion-model", U.absp(f["model"])] + [x for k, v in (f.get("beside") or {}).items() for x in ("--" + k, U.absp(v))]
    def work(ask, alive, why):
        for n in range(2):
            U.say("progress", text="Making a trial picture with %s" % f["name"], pct=None); t = time.time()
            body = {"prompt": "A small red boat on a calm lake, mountains behind it, early morning", "negative_prompt": "", "width": side[0], "height": side[1], "seed": 7 + n, "batch_count": 1, "output_format": "png", "sample_params": {"sample_steps": steps, "guidance": {"txt_cfg": cfg}}}
            if few and fam.startswith("flux"): body["sample_params"]["guidance"]["distilled_guidance"] = 3.5
            j = ask("/sdcpp/v1/img_gen", body)["id"]
            while True:
                alive("while it made the trial picture"); s = ask("/sdcpp/v1/jobs/" + j); st = s.get("status")
                if st == "completed": break
                if st in ("failed", "cancelled"): raise U.Fail("it could not make the trial picture: %s" % (((s.get("error") or {}).get("message") or "no reason given")[:160]))
                if time.time() - t > 900: raise U.Fail("the trial picture was not done after 15 minutes: this model is too slow here")
                g = s.get("progress") or {}
                if g.get("total"): U.say("progress", text="Making a trial picture with %s" % f["name"], pct=round(100 * (g.get("completed") or 0) / g["total"]))
                time.sleep(0.4 if not U.TEST else 0.02)
            secs.append(round(time.time() - t, 1)); l = (s.get("result") or {}).get("images") or []
            png = base64.b64decode(l[0]["b64_json"]) if l else b""
            if flat(png): raise Empty()
            if not n:
                f["sample"] = os.path.join(lab, U.slug(i)[:60] + ".png")
                with open(f["sample"], "wb") as h: h.write(png)
    serve(U, build, args + (f.get("args") or []), work)
    f["measured"] = {"picture_s": secs[-1], "first_s": secs[0], "size": side}; f["build"] = build; U.save()


def port_for(U):
    used = {int((U.rd(os.path.join(U.CARDS, n), {}).get("server") or {}).get("port") or 0) for n in os.listdir(U.CARDS) if n.endswith(".json")}
    return next(p for p in range(8150, 8250) if p not in used)


def name_for(U, f, start):
    """the name of its card: the one it has, or a new one that no other model's card has"""
    base = start + U.slug(f["name"])[:40].strip("-"); cid = f.get("card") or base; n = 2
    while not f.get("card") and os.path.exists(os.path.join(U.CARDS, cid + ".json")) and (U.rd(os.path.join(U.CARDS, cid + ".json"), {}).get("server") or {}).get("model") != f["model"]: cid = "%s-%d" % (base, n); n += 1
    return cid


def card(U, i):
    """its card in the list of models"""
    f = U.st()["finds"][i]; fam = f["family"]; name, _, steps, cfg, few = FAMILIES[fam]; cid = name_for(U, f, "pic-"); mine = f["model"]
    dst = os.path.join(U.CARDS, cid + ".json"); old = U.rd(dst, {}); s = f["measured"]["picture_s"]; os.makedirs(U.CARDS, exist_ok=True)
    c = {"id": cid, "label": f["name"][:60], "description": "Makes pictures (%s). About %s each on this PC." % (name, "%d seconds" % max(1, round(s)) if s < 90 else "%d minutes" % round(s / 60)), "kind": KIND,
        "server": {"port": (old.get("server") or {}).get("port") or port_for(U), "build": f["build"], "model": mine, "parts": f.get("beside") or {}, "args": f.get("args") or [], "whole": bool(f.get("whole")), **pinned(U)},
        "api": {"modelId": cid, "contextWindow": 4096, "maxTokens": 1, "reasoning": False}, "guard": {"budgetChars": 4000}, "pictures": {"steps": steps, "cfg": cfg}, "measured": f["measured"]}
    if fam in SHAPES: c["pictures"]["shapes"] = SHAPES[fam]
    if few and fam.startswith("flux"): c["pictures"]["distilled"] = 3.5
    U.wr(dst, c); f.update(card=cid, status="added", why=""); U.save(); U.note("model", "%s is in your model list. It makes pictures." % f["name"], kind="added", key=i)


def go(U, i, at):
    """a picture model from the owner's yes to the list"""
    f = U.st()["finds"][i]
    if f.get("status") == "added" and any(c.get("id") == f.get("card") for c in cards(U)): return
    at("download"); build = engine(U); get(U, i); f["whole"] = f["family"] in WHOLE
    if f["model"].lower().endswith(".safetensors"):
        # (what lies in the file decides, not its name)
        try: fam, whole = by_parts(tensors(U.absp(f["model"])), f["name"] + " " + f["file"])
        except (OSError, ValueError) as e: raise U.Fail("its file cannot be used: %s" % e)
        if not fam or fam.split("-")[0] != f["family"].split("-")[0] or not whole and f["family"] in WHOLE: raise U.Fail("its file is not a whole picture model of the kind its page names")
        f.update(family=fam, whole=whole)
        if whole: f["needs"] = []
    get_parts(U, i); at("measure"); U.quiet(); f["status"] = "testing"; f["why"] = ""; U.save()
    try: trial(U, i, build)
    except Empty:
        # this kind gives black pictures on many cards until its last part is told to calculate more finely
        if not f["family"].startswith("sdxl") or "--force-sdxl-vae-conv-scale" in (f.get("args") or []): raise U.Fail(Empty.why)
        f["args"] = (f.get("args") or []) + ["--force-sdxl-vae-conv-scale"]
        try: trial(U, i, build)
        except Empty: raise U.Fail(Empty.why)
    card(U, i)


def cards(U):
    """the picture models of the list. Everything else here that goes through the list (tuning, tests, newer engines) is about models that answer in words"""
    l = [U.rd(os.path.join(U.CARDS, n), None) for n in sorted(os.listdir(U.CARDS)) if n.endswith(".json")] if os.path.isdir(U.CARDS) else []
    return [c for c in l if isinstance(c, dict) and c.get("kind") == KIND and isinstance(c.get("server"), dict)]


def files(U):
    """every file that they use: nobody else's to delete or to offer again"""
    return {os.path.abspath(U.absp(str(x))).lower() for c in cards(U) for x in [c["server"].get("model") or ""] + list((c["server"].get("parts") or {}).values()) if x}
