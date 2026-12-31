"""how fast a model of this PC can go without being another model. The engine lets a model guess a few words ahead and check them all at once; every
guess is checked by the model itself, so what it answers stays its own. How far ahead, with which helper and how strictly is worth a factor of two and is
different for every model and graphics card, so it is tried here: with the settings a real chat uses (its temperature, its thinking), not with a bench's.
Kept is only what is faster on this PC. What makers publish as a helper (mtp, dflash, dspark, eagle3) is a small file of its own beside the model."""
import json, os, re, time, urllib.parse

# a chat's time goes mostly into thinking and code; the share of the words that each kind of answer has
MIX = {"think": 0.45, "code": 0.30, "edit": 0.15, "prose": 0.10}
FILE = "\n".join("def part_%d(items, limit=%d):\n    \"\"\"keep the first items that are above the limit\"\"\"\n    out = []\n    for x in items:\n        if x > limit:\n            out.append(x * %d)\n    return out\n" % (n, n * 3, n + 1) for n in range(1, 13))
ASK = {"think": ("A train leaves at 9:10 and drives 84 km/h, a second one leaves the same station at 9:40 and drives 112 km/h. When and where does it catch up? Check your answer in two other ways.", 900),
       "code": ("Write a Python class for a priority queue with update and remove, with docstrings and ten unit tests.", 1000),
       "edit": ("Here is a file. Rename part_7 to keep_seven, give it a third argument `step=1`, and reply with the whole file in one code block and nothing else.\n\n```python\n%s```" % FILE, 1100),
       "prose": ("Explain in about 500 words how a sourdough starter works and what can go wrong.", 600)}
# where to begin with each kind of helper, by what its makers advise (llama.cpp, docs/speculative.md)
START = {"draft-mtp": 3, "draft-dflash": 7, "draft-dflash2": 7, "draft-dspark": 3, "draft-eagle3": 4, "draft-lilicorr": 7, "draft-simple": 6}
LENGTHS = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 15]
FAIR = ("draft-mtp", "draft-dflash", "draft-dflash2", "draft-dspark")          # these can guess at the chat's own temperature; the check keeps the model's odds as they are
GUESS = {"--spec-type": 1, "--spec-draft-n-max": 1, "--spec-draft-n-min": 1, "--spec-draft-p-min": 1, "--draft-p-min": 1, "--spec-draft-p-split": 1, "--draft-p-split": 1, "--spec-draft-sampling": 1, "-md": 1, "--model-draft": 1,
         "--spec-draft-model": 1, "-ngld": 1, "--spec-draft-ngl": 1, "--gpu-layers-draft": 1, "--n-gpu-layers-draft": 1, "--draft-max": 1, "--draft-min": 1, "--draft": 1, "-bs": 0, "--backend-sampling": 0,
         "--spec-ngram-mod-n-match": 1, "--spec-ngram-mod-n-min": 1, "--spec-ngram-mod-n-max": 1}
BETTER = 1.02          # two runs of the same settings differ by a percent or two

def split(args):
    """(everything else, what is about guessing)"""
    a = [str(x) for x in args]; rest, g, j = [], [], 0
    while j < len(a):
        n = GUESS.get(a[j]); (rest if n is None else g).extend(a[j:j + 1 + (n or 0)]); j += 1 + (n or 0)
    return rest, g
def args_of(w):
    kinds = [w["kind"]] if w.get("kind") else []
    if w.get("ngram"): kinds.append("ngram-mod")
    a = ["--spec-type", ",".join(kinds)] if kinds else []
    if w.get("file"): a += ["-md", w["file"], "-ngld", "99"]
    if w.get("kind"): a += ["--spec-draft-n-max", str(w["n"])]
    if w.get("sure"): a += ["--spec-draft-p-min", str(w["sure"])]
    if w.get("fair"): a += ["--spec-draft-sampling", "probabilistic"]
    return a + (["-bs"] if w.get("bs") else [])
def score(r):
    """words a second over a chat's mix: what a slow part costs counts, a very fast part does not hide it"""
    l = [(MIX[k], r[k]) for k in MIX if r.get(k)]
    return sum(w for w, _ in l) / sum(w / v for w, v in l) if l and not r.get("error") else 0

def search(run, helpers, hot, most=14):
    """the fastest way: `run(way)` gives its score, 0 where it does not work. One thing at a time, and on in the direction that helps"""
    seen = {}
    def at(w):
        k = json.dumps(w, sort_keys=True)
        if k not in seen:
            if len(seen) >= most: return 0
            seen[k] = run(w) or 0
        return seen[k]
    best = {}; top = at(best)
    for h in helpers:
        w = dict(h, n=START.get(h["kind"], 3), **({"fair": True} if hot and h["kind"] in FAIR else {})); s = at(w)
        if not s and w.pop("fair", None): s = at(w)
        if not s: continue
        def walk(w, s):
            j = LENGTHS.index(w["n"])
            for d in (-1, 1):
                k = j
                while 0 <= k + d < len(LENGTHS):
                    q = at(dict(w, n=LENGTHS[k + d]))
                    if q <= s: break
                    k += d; s = q
                if k != j: return dict(w, n=LENGTHS[k]), s
            return w, s
        w, s = walk(w, s)
        for p in (0.3, 0.6):          # leave out guesses the helper itself is not sure of
            q = at(dict(w, sure=p))
            if q <= s * BETTER: break
            w, s = dict(w, sure=p), q
        if w.get("sure"): w, s = walk(w, s)
        if s > top * BETTER: best, top = w, s
    for more in ("ngram", "bs"):          # what stood in the chat before is guessed from there; and words are picked on the card
        q = at(dict(best, **{more: True}))
        if q > top * BETTER: best, top = dict(best, **{more: True}), q
    return best, top

# ---------------------------------------------------------------- helpers that makers publish
NAME = re.compile(r"(?:^|[-_./])(mtp|dflash2?|dspark|eagle-?3|lilicorr|draft)(?=[-_./]|$)", re.I)
KIND = {"mtp": "draft-mtp", "dflash": "draft-dflash", "dflash2": "draft-dflash", "dspark": "draft-dspark", "eagle3": "draft-eagle3", "lilicorr": "draft-lilicorr", "draft": "draft-simple"}
ORDER = ["draft-dflash", "draft-dspark", "draft-eagle3", "draft-lilicorr", "draft-mtp", "draft-simple"]
def kind_of(path):
    m = NAME.search(os.path.basename(path)) or NAME.search(path); return KIND[m.group(1).lower().replace("-", "")] if m else ""
def pick(files, size):
    """{path: {size, sha}} -> the helpers among them, one of a kind: much smaller than the model, in eight bits where there is one"""
    l = {}
    for p, f in files.items():
        k = kind_of(p)
        if not k or not 0 < f["size"] <= min(0.3 * size, 9e9) or re.search(r"-\d{5}-of-\d{5}\.gguf$|mmproj|imatrix", p, re.I): continue
        b = os.path.basename(p).lower(); r = (0 if "q8_0" in b else 1 if "q8" in b else 2 if re.search(r"[qp]f?[456]", b) else 3, bool(re.search(r"[-_]old\b", b)), f["size"])
        if k not in l or r < l[k][0]: l[k] = (r, dict(f, path=p, kind=k))
    return [l[k][1] for k in ORDER if k in l]
def places(repo, bases):
    """where a helper for this model can lie: beside it, and beside the same model at two makers of files"""
    out = [repo] if repo and "/" in repo and not repo.startswith("file:") else []
    for b in bases or []:
        n = b.split("/")[-1]; out += [x + "/" + n + "-GGUF" for x in ("unsloth", "ggml-org")]
    return list(dict.fromkeys(x for x in out if re.fullmatch(r"[\w.-]+/[\w.-]+", x) and ".." not in x))
def find(U, repo, bases, size, own):
    """at most two, from the first place that has any; one that only repeats what the model's own file has is left out"""
    for p in places(repo, bases):
        try: l = [dict(h, repo=p) for h in pick(U.repo_info(p)[1], size) if not (own and h["kind"] == "draft-mtp")]
        except (U.Fail, U.Wait, ValueError, OSError): continue
        if l: return l[:2]
    return []
def bring(U, h, folder, asked):
    to = os.path.join(folder, "helper", os.path.basename(h["path"])); os.makedirs(os.path.dirname(to), exist_ok=True)
    U.fetch(U.HF + "/%s/resolve/main/%s" % (h["repo"], urllib.parse.quote(h["path"])), to, h["sha"], h["size"], os.path.basename(to), asked=asked); return to
def has_own(U, path):
    """does the model's file carry the layers that guess (nextn)?"""
    import own, struct
    try: h = own.header(path)[0]
    except (OSError, ValueError, struct.error, MemoryError): return True          # (not readable: then it is tried)
    return any(k.endswith("nextn_predict_layers") and v for k, v in h.items())

# ---------------------------------------------------------------- measuring
def measure(q, name, cfg, real, nothink, thinks, fast):
    """one way, as a chat would feel it. `fast`: about how many words a second it writes, so that a slow PC is asked for less"""
    r = {}; p, load = q.start(name, cfg)
    if not p: return {"error": "it did not start"}
    try:
        w = q.chat("Count from 1 to 30, one number per line.", 60, **nothink); v = fast or w["tps"]; part = 1 if v >= 60 else 0.6 if v >= 25 else 0.3; seeds = (1, 2) if v >= 60 else (1,); got = [0, 0]
        for k, (t, n) in ASK.items():
            if k == "think" and not thinks: continue
            l = [q.chat(t, int(n * part), **dict(real, seed=s, **({} if k == "think" else nothink))) for s in seeds]; l = [x for x in l if x["n"] and x["tps"]]
            if l: r[k] = round(sum(x["n"] for x in l) / sum(x["n"] / x["tps"] for x in l), 1)
            got[0] += sum(x["draft_acc"] or 0 for x in l); got[1] += sum(x["draft_n"] or 0 for x in l)
        r.update(took="%d/%d" % tuple(got), mib=q.vram_mib()[0])
    except Exception as e: r["error"] = repr(e)[:160]
    finally: q.stop(p)
    return r
def go(U, label, cfg, helpers, real, nothink, thinks, limit, memo, save, now=None, only=False):
    """tries, and says what is best: {"way", "args", "rows"}. `memo`: what was measured before a stop is not measured again.
    `now`: the guessing a model of the list has today, which is measured too, so that nothing gets slower"""
    q, _ = U.lab(); rest, _g = split(cfg["args"]); n = [0]
    def one(args, guess):
        k = " ".join(args)
        if k not in memo:
            n[0] += 1; U.say("progress", text="%s: finding its fastest settings (%d)" % (label, len(memo) + 1), pct=None)
            r = measure(q, "tune", dict(cfg, args=rest + args), real, nothink, thinks, (memo.get("") or {}).get("code"))
            if not r.get("error") and guess and r["took"].endswith("/0"): r["error"] = "it does not guess"
            if not r.get("error") and limit and r["mib"] > limit: r["error"] = "too little room on the card (%d MiB)" % r["mib"]
            memo[k] = r; save(); U.log("tune %s: %s %s" % (label, k or "no guessing", json.dumps(r)))
        return memo[k]
    was = one(now, False) if now is not None else None
    if only: return was
    way, top = search(lambda w: score(one(args_of(w), bool(w.get("kind")))), helpers, (real.get("temperature", 1) or 0) > 0)
    if not top: raise U.Fail("the model did not start while its speed was measured")
    if was and score(was) * BETTER >= top: return {"same": True, "args": now, "best": was, "was": was}
    return {"way": way, "args": args_of(way), "best": memo[" ".join(args_of(way))], "was": was or memo[""]}
def says(a, b):
    """thinking 128 -> 147, code 154 -> 161 words a second"""
    t = {"think": "thinking", "code": "code", "edit": "changing a file", "prose": "text"}
    return ", ".join("%s %.0f -> %.0f" % (t[k], a[k], b[k]) for k in MIX if a.get(k) and b.get(k)) + " tokens per second"

# ---------------------------------------------------------------- a model that is being set up, and one of the list
USUAL = {"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}
def helpers(U, path, repo, bases, folder, label, asked=True, fetch=True):
    """what this model can guess with: the layers in its own file, and what is published for it, fetched here. By itself Vabrik fetches nothing
    for a model that is in the list already (`fetch`), and for one it tries on its own the limits of its downloads hold (`asked`)"""
    own = has_own(U, path); out = [{"kind": "draft-mtp", "file": None}] if own else []; got = []
    for h in find(U, repo, bases, os.path.getsize(path), own) if fetch else []:
        try:
            U.say("progress", text="%s: fetching a small helper that makes it faster (%.1f GB)" % (label, h["size"] / 1e9), pct=None); p = bring(U, h, folder, asked)
        except (U.Fail, U.Wait, OSError) as e: U.log("no helper for %s: %s" % (label, e)); continue
        got.append(p); out.append({"kind": h["kind"], "file": p})
    return out, got
def clear(U, got):
    """a helper that did not help goes again; one that a card names stays"""
    import away; used = {k for c in U.cards() for k in away.needs(U, c)}
    for p in got:
        if away.norm(p) in used: continue
        try: os.remove(p); os.rmdir(os.path.dirname(p))
        except OSError: pass
def of_new(U, i, f, R, cfg, nt):
    """the last part of measuring a new model. What was measured is in its report, so that its card says how fast it is in a chat"""
    import maker, hw
    sp = R["speed"]; T = f.setdefault("tune", {"memo": {}}); path = U.absp(f["model"]); repo = i if "/" in i and not i.startswith("file:") else ""; real = maker.find(U, path, repo, f.get("bases") or [])[0] or USUAL
    if "helpers" not in T: T["helpers"], T["got"] = helpers(U, path, repo, f.get("bases") or [], folder_of(U, path), f["name"], bool(f.get("asked"))); U.save()
    r = go(U, f["name"], cfg, [h for h in T["helpers"] if not h["file"] or os.path.exists(h["file"])], real, nt, bool(R["probe"].get("reasoning")), limit(U, f.get("how")), T["memo"], U.save); b = r["best"]
    rows = sp.setdefault("rows", {}); last = [x for x in rows.values() if x.get("kept")] or [rows.get("base") or {}]; sp["final_args"] = split(sp["final_args"])[0] + r["args"]
    rows["tuned"] = {"prose_tps": b.get("prose"), "python_tps": b.get("code"), "edit_tps": b.get("edit"), "prefill_tps": last[-1].get("prefill_tps"), "vram_mib": b.get("mib"), "kept": True, "chat": b}
    U.st().setdefault("tunes", {})[f["card"]] = {"status": "done", "build": cfg["build"], "best": b, "at": int(time.time() * 1000), "text": "With and without guessing ahead: %s." % says(r["was"], b) if r["args"] else ""}
    f["helper"] = [h for h in T["got"] if h in r["args"]]; return [h for h in T["got"] if h not in r["args"]]
def folder_of(U, path):
    d = os.path.dirname(os.path.abspath(path)); m = os.path.abspath(U.MODELS)
    return d if os.path.normcase(d).startswith(os.path.normcase(m + os.sep)) else os.path.join(m, "helpers", os.path.basename(path).rsplit(".", 1)[0][:60])
def limit(U, how, now=0):
    import hw; v = hw.vram_limit(U.pc()); return max(v + (1100 if how == "split" else 0), now + 150 if now else 0) if v and U.kind() != "cpu" else 0
def one_at_a_time(c):
    a = [str(x) for x in c["server"].get("args") or []]; return c.get("kind") == "llama-server" and ("-np" not in a or a[a.index("-np") + 1:][:1] == ["1"])
def of_card(U, i, press=True):
    """a model of the list: tried anew, and changed only when it is faster and still answers right. The change can be undone"""
    c = U.card_of(i); s = c["server"]
    if not one_at_a_time(c): raise U.Fail("%s is set up for several requests at once; this is for models that answer one" % c["label"])
    T = U.st().setdefault("tunes", {}); t = T.get(i) or {}
    if t.get("status") not in ("testing", "waits") or t.get("had") != s: t = T[i] = {"had": json.loads(json.dumps(s)), "memo": {}, "build": s.get("build"), "at": int(time.time() * 1000)}
    t.update(status="testing", why=""); U.save(); path = U.absp(s["model"])
    try:
        U.quiet(); cfg = U.cfg_of(c); a = c.get("api") or {}; rest, now = split(s["args"]); nt = cfg.pop("nothink")
        if "helpers" not in t:
            o = (U.st().get("origin") or {}).get(U.rel(path)) or {}; repo = o.get("repo") or U.SOURCES.get(os.path.basename(os.path.dirname(path))) or ""; more = []
            try: more = sorted(U.bases(U.repo_info(repo)[0])) if repo and press else []
            except (U.Fail, U.Wait, ValueError, OSError): pass
            t["helpers"], t["got"] = helpers(U, path, repo, more, folder_of(U, path), c["label"], fetch=press)
            if "-md" in now: t["helpers"].insert(0, {"kind": spec_of(now) or "draft-dflash", "file": now[now.index("-md") + 1]})          # the one it has
            U.save()
        q = U.absp; hs = [h for h in t["helpers"] if not h["file"] or os.path.exists(q(h["file"]))]
        k = " ".join(now)          # (a card may use a little more than the limit for new ones: what it takes today is allowed)
        if k not in t["memo"]: go(U, c["label"], dict(cfg), [], dict(a.get("samplingParams") or USUAL), nt, bool(a.get("reasoning")), 0, t["memo"], U.save, now=now, only=True)
        r = go(U, c["label"], cfg, hs, dict(a.get("samplingParams") or USUAL), nt, bool(a.get("reasoning")), limit(U, None, (t["memo"].get(k) or {}).get("mib") or 0), t["memo"], U.save, now=now)
        b = "" if r.get("same") else U.sane(dict(cfg, args=rest + r["args"]), nt)
    except U.Wait as e: t.update(status="waits", why=str(e)); U.save(); raise
    except U.Fail as e: t.update(status="bad", why=str(e)); U.save(); clear(U, t.get("got") or []); raise
    t.update(best=r["best"], build=s.get("build"), at=int(time.time() * 1000))
    if r.get("same"): t.update(status="done", text="It is as fast as this PC makes it.")
    elif b: t.update(status="done", text="A faster way was found, but with it %s, so nothing was changed." % b)
    else:
        args = [U.rel(x) if os.path.isabs(x) else x for x in rest + r["args"]]; text = says(r["was"], r["best"]); ch = {i: dict(U.set_card(c, args=args), now=args)}
        t.update(status="done", text="Before and now: %s." % text, n=U.note("tune", "%s is faster from its next start: %s." % (c["label"], text), kind="card", cards=ch))
    t.pop("had", None); t.pop("memo", None); t.pop("helpers", None); clear(U, t.pop("got", None) or []); U.save()
def spec_of(g): return next((x for x in (g[g.index("--spec-type") + 1].split(",") if "--spec-type" in g else []) if x.startswith("draft-")), "")
def due(U):
    """the models Vabrik set up itself whose engine is another one than when their speed was tuned, or that never were"""
    T = U.st().get("tunes") or {}; wait = ("testing", "waits"); mine = {f.get("card") for f in U.st()["finds"].values() if f.get("incard")}
    return [i for i, t in T.items() if t.get("status") in wait and any(c["id"] == i for c in U.cards())] + [c["id"] for c in U.cards() if c["id"] in mine and one_at_a_time(c) and (T.get(c["id"]) or {}).get("status") not in wait and (T.get(c["id"]) or {}).get("build") != c["server"].get("build")]
def row(U, c):
    """what the page says about one model's speed"""
    t = (U.st().get("tunes") or {}).get(c["id"]) or {}; b = t.get("best") or {}; n = {"think": "thinking", "code": "code", "prose": "text"}
    return {"can": one_at_a_time(c), "status": t.get("status") or "", "why": t.get("why") or "", "text": t.get("text") or "", "speed": ", ".join("%s %.0f" % (n[k], b[k]) for k in n if b.get(k)), "n": t.get("n")}
