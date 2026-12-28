"""The part of a model that sees pictures. llama.cpp keeps it in a small file of its own beside the model ("mmproj-....gguf"); without it a model that was
made to see is blind. Its publisher keeps it in the same place as the model. A new model gets it together with its file, a model that is already here gets
it afterwards. Either way it is used only once it has worked on this PC: the model has to read pictures made up for the test, and a card that is in use
must answer as well and as fast as before. Where the graphics card has no room for it, it runs on the processor. A model never fails because of it."""
import base64, os, random, re, struct, time, zlib

GB = 10 ** 9
WAYS = ("", "cpu")                  # on the graphics card, else on the processor


# ---------------------------------------------------------------- which file
def is_part(name): return "mmproj" in os.path.basename(name).lower() and name.lower().endswith(".gguf")
def _stem(b): return re.sub(r"[^a-z0-9]", "", re.sub(r"(?i)mmproj|\.gguf$|(?<=[-_.])(?:bf16|f16|f32|i?q\d\w*|int\d+)(?=[-_.]|$)", "", b).lower())
def choose(files, model):
    """the picture part for `model` among a publisher's files: the finest up to 1 GB, else the smallest. None: this place has none.
    A place that holds several models has one for each: then the name has to match"""
    all_ = [dict(f, path=n) for n, f in files.items() if is_part(n)]; stems = {_stem(os.path.basename(x["path"])) for x in all_}
    if len(stems) > 1:
        me = re.sub(r"[^a-z0-9]", "", os.path.basename(model).lower()); hit = max((s for s in stems if s and s in me), key=len, default=None)
        all_ = [x for x in all_ if _stem(os.path.basename(x["path"])) == hit] if hit else []
    all_ = [x for x in all_ if not re.search(r"(?i)[-_.]f32\b", os.path.basename(x["path"]))] or all_          # four bytes a value: twice the size, sees the same
    small = [x for x in all_ if x["size"] <= GB]
    x = max(small, key=lambda x: x["size"]) if small else min(all_, key=lambda x: x["size"], default=None)
    return x and {"path": x["path"], "size": x["size"], "sha": x["sha"]}


# ---------------------------------------------------------------- the file on this PC
def has(c):
    s = c["server"]; return bool(s.get("mmproj")) or any(str(a) in ("--mmproj", "-mm") for a in s.get("args") or [])
def used(U, p):
    """does a model in the list look through this file? (two models can share one)"""
    p = os.path.abspath(p).lower()
    return any(os.path.abspath(U.absp(str(x))).lower() == p for c in U.cards() for x in [c["server"].get("mmproj") or ""] + list(c["server"].get("args") or []) if str(x).lower().endswith(".gguf"))
def fetch(U, repo, e, folder, asked=False):
    """bring it beside the model; the same file elsewhere among the models is used as it is"""
    for r, _, fs in os.walk(U.MODELS):
        for x in fs:
            p = os.path.join(r, x)
            if is_part(x) and os.path.getsize(p) == e["size"] and U.file_sha(p) == e["sha"]: e["file"] = U.rel(p); return
    s = U.settings()
    if e["size"] > s["maxFileGb"] * GB: raise U.Fail("it is bigger than your limit of %d GB per model" % s["maxFileGb"])
    if not asked and U.month_gb() + e["size"] / GB > s["monthlyGb"]: raise U.Wait("your monthly download limit (%d GB) is used up" % s["monthlyGb"])
    p = os.path.join(folder, os.path.basename(e["path"])); U.fetch(U.HF + "/%s/resolve/main/%s" % (repo, U.urllib.parse.quote(e["path"])), p, e["sha"], e["size"], os.path.basename(p), asked)
    e.update(file=U.rel(p), ours=True)
def args(e):
    """what llama-server is told"""
    return ["--mmproj", e["file"]] + (["--no-mmproj-offload"] if e.get("cpu") else []) if on(e) else []
def flags(U, e):
    """the same for the program that measures a new model (lab\\calibrate\\calibrate.py)"""
    return ["--mmproj", U.absp(e["file"])] + (["--mmproj-cpu"] if e.get("cpu") else []) if on(e) else []
def on(e): return bool(e and e.get("file") and not e.get("off"))
def off(e, why): e.update(off=True, why=why)


def make_room(U, f, rep, again):
    """with the picture part on the graphics card less text fits beside the model. If that leaves under 64K, it goes to the processor when that gives more"""
    e = f["eyes"]; R = U.rd(rep, {}); ctx = lambda r: (((r.get("fit") or {}).get("chosen") or {}).get("ctx") or 0); a = ctx(R)
    if e.get("cpu") or U.kind() == "cpu" or f.get("how") == "ram" or a >= min(65536, U.hw.context_for(U.pc(), U.kind()), (R.get("probe") or {}).get("n_ctx_train") or 65536): return
    e["cpu"] = True; U.save()
    try: again(); b = ctx(U.rd(rep, {}))
    except U.Fail: b = 0
    if b <= a: e["cpu"] = False; U.wr(rep, R)


# ---------------------------------------------------------------- does it see?
FONT = {"0": "0e11131519110e", "1": "040c040404040e", "2": "0e11010204081f", "3": "1f02040201110e", "4": "02060a121f0202", "5": "1f101e0101110e", "6": "0608101e11110e", "7": "1f010204080808", "8": "0e11110e11110e", "9": "0e11110f01020c"}
INK = {"red": (220, 20, 30), "green": (20, 150, 50), "blue": (20, 60, 220), "yellow": (250, 210, 0), "black": (0, 0, 0)}
def picture():
    """two shapes and a number nobody can guess: (the PNG, the number, the colour on the left, the colour on the right)"""
    w, h = 640, 400; px = [bytearray(b"\xff" * (3 * w)) for _ in range(h)]; num = "".join(random.sample("0123456789", 4)); a, b = random.sample(sorted(INK), 2)
    def dot(x, y, c): px[y][3 * x:3 * x + 3] = bytes(c)
    for y in range(160):
        for x in range(160):
            dot(70 + x, 40 + y, INK[a])
            if (x - 80) ** 2 + (y - 80) ** 2 < 6400: dot(410 + x, 40 + y, INK[b])
    for n, d in enumerate(num):
        for r, row in enumerate(bytes.fromhex(FONT[d])):
            for k in range(5):
                if row >> (4 - k) & 1:
                    for y in range(16):
                        for x in range(16): dot(110 + n * 110 + k * 16 + x, 250 + r * 16 + y, (0, 0, 0))
    part = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(b"".join(b"\0" + bytes(r) for r in px))) + part(b"IEND", b""), num, a, b
ASK = "Look at the picture. Write the number that is in it, then the colour of the square on the left, then the colour of the circle on the right. Only these three, separated by spaces."
def right(out, num, a, b):
    t = re.sub(r"[^a-z0-9 ]", " ", out.lower()); n, i, j = t.replace(" ", "").find(num), t.find(a), t.rfind(b); return n >= 0 and 0 <= i < j
def sees(U, cfg, nothink):
    """"" when the model reads two made-up pictures right, else what went wrong"""
    q, _ = U.lab(); p, _t = q.start("upd-eyes", cfg)
    if not p: return "the model did not start with it"
    try:
        for _ in range(2):
            png, num, a, b = picture()
            r = q.chat([{"type": "image_url", "image_url": {"url": "data:image/png;base64," + base64.b64encode(png).decode()}}, {"type": "text", "text": ASK}], 3000, **nothink)
            if not right(r["out"], num, a, b): return "it did not read a test picture right (asked for %s %s %s, it answered: %s)" % (num, a, b, r["out"].strip()[:60] or "nothing")
        return ""
    except Exception as x: return "it failed on a test picture (%s)" % repr(x)[:100]
    finally: q.stop(p)


# ---------------------------------------------------------------- models that are already here
def offer(U, files, p, old):
    """for a model file in use whose publisher is known: does it have a picture part that its cards lack?"""
    mine = [c for c in U.cards() if U.absp(c["server"]["model"]) == p]; blind = [c["id"] for c in mine if not has(c)]; e = choose(files, p)
    if not e: return {"status": "none"} if blind else {"status": "have"}
    if not blind: return dict(e, status="have")
    if (old or {}).get("sha") == e["sha"] and old.get("status") in ("downloaded", "testing", "failed", "ignored"): return dict(old, cards=blind)
    # a card it was taken off again by hand stays as the owner wants it
    e.update(status="available" if set(blind) - set(U.st().get("eyes", [])) else "ignored", cards=blind); return e
def item(U, k):
    e = (U.st()["mine"].get(k) or {}).get("eyes") or {}
    if not e.get("sha"): raise U.Fail("this model has no picture part to fetch")
    return e
def get(U, k, asked=False):
    e = item(U, k); fetch(U, U.st()["mine"][k]["repo"], e, os.path.dirname(U.absp(k)), asked)
    e.update(status="downloaded", why="Waiting for its test."); U.note("model", "The picture part of %s is here (%.1f GB)." % (os.path.basename(k), e["size"] / GB))
def trial(U, k):
    """each card of this model with its picture part against the same card without: right answers, speed, and whether it really sees"""
    e = item(U, k)
    if not e.get("file") or not os.path.exists(U.absp(e["file"])): raise U.Fail("its file is no longer here")
    U.quiet(); e.update(status="testing", why=""); res = e.setdefault("result", {}); U.save(); say = {"old": "without its picture part", "new": "with its picture part"}
    for c in [c for c in U.cards() if U.absp(c["server"]["model"]) == U.absp(k) and not has(c)]:
        r = res.setdefault(c["id"], {})
        for way in WAYS if U.kind() != "cpu" else WAYS[:1]:
            if "sees" in r and (r["sees"] == "" or r.get("way") == WAYS[-1]): break
            if r.get("way", "") != way: [r.pop(x, None) for x in ("bad", "new", "ok", "text", "sees")]
            r["way"] = way; new = c["server"]["args"] + args(dict(e, cpu=way == "cpu", off=False)); U.compare(c, {"args": new}, res, say); a, b = r.get("old"), r.get("new")
            # it costs graphics memory, not speed: a clear loss means the card was full, and what differs less is only noise between two runs
            ok = not r.get("bad") and a and b and U.mean(b) >= 0.88 * U.mean(a) and (b.get("prefill_tps") or 0) >= 0.8 * (a.get("prefill_tps") or 1)
            if ok: U.say("progress", text="Testing %s: showing it pictures" % c["label"], pct=None); r["sees"] = sees(U, U.cfg_of(c, args=new), U.nothink_of(c))
            else: r["sees"] = r.get("text") or "it did not run"
            U.save()
            if r["sees"] == "": r["args"] = new; break
    good = {i: r for i, r in res.items() if r.get("sees") == "" and r.get("args")}; ch = {}; names = {c["id"]: c["label"] for c in U.cards()}
    for c in U.cards():
        r = good.get(c["id"])
        if r and not has(c): ch[c["id"]] = dict(U.set_card(c, args=r["args"]), now=r["args"])
    bad = "; ".join("%s: %s" % (names.get(i, i), r.get("sees")) for i, r in res.items() if i not in good); st = U.st(); st["eyes"] = sorted(set(st.get("eyes", [])) | set(ch))
    slow = [names[i] for i in ch if good[i]["way"] == "cpu"]
    e.update(status="have" if ch and not bad else "failed", tested=int(time.time() * 1000), why=(bad + "." if bad else "") + ((" " if bad else "") + "For %s it runs on the processor, because the graphics card is full: a picture takes longer there." % ", ".join(slow) if slow else ""))
    if ch: U.note("model", "%s can see pictures now." % ", ".join(names[i] for i in ch), kind="card", cards=ch)
    else: U.note("model", "The picture part of %s is not used: %s" % (os.path.basename(k), bad or "no model needs it now"))
