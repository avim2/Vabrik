"""Setting Vabrik up on a PC: which models would suit it, and then engine, models, measuring and cards in one go.
Called by updates.py (`suggest`, `setup`), which owns the state, the downloads and the tests; hw.py knows the PC.

Nothing here guesses speed: the order of the suggestions is an estimate of how good the answers will be, speed is measured after the
download. What was measured on the makers' own PC is shown as such, with the card it was measured on."""
import concurrent.futures, math, re, time, urllib.parse, films, pictures, recipes
import hw

# the 40 problems of the test suite, solved with these models on an RX 7900 XTX with 64 GB of memory (12-23 Dec 2026)
PROOF = {"Muse-Glimmer-1.5-30B": (31, 40), "NemoChonk-Nano-95B-A7B": (26, 40), "Qwen4-35B-A3B": (18, 40)}
SKIP = re.compile(r"(?:^|[-_.])(base|pretrain\w*|preview-base|assistant|mtp|draft\w*|eagle\w*|dflash|dspark|speculat\w*|vl-embed\w*|asr|tts|omni|image|video|diffusion|reranker|classifier|vision|svg|realtime|instruct-ab)(?:$|[-_.])", re.I)
FIELDS = ["likes", "trendingScore", "tags", "createdAt", "gated", "private", "pipeline_tag", "gguf"]

def active(name, params):
    """how many weights take part in each word: what decides speed on a processor"""
    m = re.search(r"-A(\d+(?:\.\d+)?)B", name, re.I); return float(m.group(1)) * 1e9 if m else params
def proof(names):
    n0 = {re.sub(r"[-_](preview|gsq|rco|gguf|bf16|fp8)\b", "", n.split("/")[-1].lower()) for n in names}
    for k, v in PROOF.items():
        if k.lower() in n0: return {"passed": v[0], "n": v[1], "on": "an RX 7900 XTX"}
def months(d):
    try: return max(0.0, (time.time() - time.mktime(time.strptime(d[:10], "%Y-%m-%d"))) / 86400 / 30.4)
    except ValueError: return 24.0

class Kept:
    """what Hugging Face said, kept for two hours: trying another engine on the setup page asks nothing twice"""
    def __init__(s, U): s.U = U; s.p = U.os.path.join(U.STATE, "suggest-cache.json"); s.d = {k: v for k, v in U.rd(s.p, {}).items() if v["at"] > time.time() - 7200}
    def get(s, key, fn):
        if key not in s.d: s.d[key] = {"at": time.time(), "v": fn()}
        return s.d[key]["v"]
    def save(s): s.U.wr(s.p, s.d)

def suggest(U, kind):
    """a list for this PC, best first: one build per model, only from the publishers on the owner's list"""
    pc = U.pc(); room = hw.room(pc, kind); most = max(room.values()); s = U.settings(); pubs = s["publishers"]; order = {p.lower(): n for n, p in enumerate(pubs)}; got = {}; errs = []; kept = Kept(U)
    def ask(q):
        p, sort = q
        try: return kept.get(p + " " + sort, lambda: [dict({x: d.get(x) for x in ["id"] + FIELDS}, gguf={"total": (d.get("gguf") or {}).get("total")}) for d in U.js(U.HF + "/api/models?" + urllib.parse.urlencode([("author", p), ("filter", "gguf"), ("sort", sort), ("direction", -1), ("limit", 30)] + [("expand[]", x) for x in FIELDS]))])
        except (U.Wait, U.Fail) as e: errs.append(str(e)); return []
    U.say("progress", text="Looking through Hugging Face for models that fit this PC", pct=None)
    with concurrent.futures.ThreadPoolExecutor(6) as ex: lists = list(ex.map(ask, [(p, k) for p in pubs for k in ("trendingScore", "likes")]))
    if not any(lists): raise U.Wait(errs[0] if errs else "Hugging Face gave no models; trying again later")
    for d in (d for l in lists for d in l or []):
        i = d.get("id", ""); name = i.split("/")[-1]; g = d.get("gguf") or {}; n = g.get("total") or 0
        if not i or i in got or U.bad(d) or d.get("gated") or d.get("private") or d.get("pipeline_tag") not in (None, "text-generation", "image-text-to-text") or U.SIDE.search(name) or SKIP.search(name): continue
        if i.split("/")[0].lower() not in order: continue
        if n and (n < 1.5e9 or n * 2.6 / 8 > most * 1e9): continue
        got[i] = d
    # the same model from several publishers: the numbers count together, the builds compete
    fam = {}
    for i, d in got.items():
        b = min((x for x in U.bases(d)), default=i); f = fam.setdefault(re.sub(r"[-_](it|instruct|chat|preview|gguf|gsq-rco|bf16|fp8)\b", "", b.split("/")[-1].lower()), {"ids": [], "likes": 0, "trend": 0})
        f["ids"].append(i); f["likes"] += d.get("likes") or 0; f["trend"] = max(f["trend"], d.get("trendingScore") or 0)
    def score(f):
        d = got[f["ids"][0]]; names = [x.split("/")[-1] for x in f["ids"]] + [b for x in f["ids"] for b in U.bases(got[x])]; n = max([(got[x].get("gguf") or {}).get("total") or 0 for x in f["ids"]] or [0]); a = min(active(x, n or 1e10) for x in names)
        v = 12 * math.log2(max(n, 1e9) / 1e9) if n else 30
        if kind == "cpu": v -= 22 * max(0.0, math.log2(max(a, 1e9) / 3e9))       # every word needs all active weights read from main memory
        elif a >= n and n: v = min(v, 62)
        v -= 2.0 * min(24, max(months(got[x].get("createdAt") or "") for x in f["ids"])); v += 3 * math.log1p(f["likes"]) + min(15, f["trend"] / 20)
        p = proof([x.split("/")[-1] for x in f["ids"]]); return v + (60 * p["passed"] / p["n"] if p else 0)
    ranked = sorted(fam.values(), key=score, reverse=True); size = lambda f: max((got[x].get("gguf") or {}).get("total") or 0 for x in f["ids"])
    ranked = ranked[:26] + [f for f in ranked[26:] if 0 < size(f) * 4.5 / 8 <= room["card"] * 1e9][:6]           # and some small enough to run whole on the card
    def look(f):
        found = []
        for i in sorted(f["ids"], key=lambda i: order[i.split("/")[0].lower()])[:4]:
            def ask1():
                d, files = U.repo_info(i); return [{x: d.get(x) for x in ("id", "tags", "gated", "createdAt", "likes")} | {"gguf": {x: (d.get("gguf") or {}).get(x) for x in ("total", "architecture", "context_length")}}, files]
            try: d, files = kept.get(i, ask1)
            except (U.Fail, U.Wait) as e: errs.append(str(e)); continue
            if U.bad(d) or d.get("gated"): continue
            g = d.get("gguf") or {}; n = g.get("total") or 0; n = n if n > 10 ** 8 else 0; name = i.split("/")[1]; moe = U.is_moe(name, d); x, how = U.pick(files, n, moe, i.split("/")[0], room, name)
            if not x: continue
            r = {"id": i, "name": re.sub(r"[-_]?GGUF$", "", name, flags=re.I), "maker": i.split("/")[0], "trusted": True, "created": (d.get("createdAt") or "")[:10], "likes": f["likes"], "trend": f["trend"], "arch": g.get("architecture"), "params": n, "active": active(" ".join([name] + sorted(U.bases(d))), n),
                 "context": g.get("context_length"), "moe": moe, "bases": sorted(U.bases(d)), "url": "https://huggingface.co/" + i, "licence": next((t[8:] for t in d.get("tags") or [] if t.startswith("license:")), ""), "how": how, "size": x["size"], "bits": round(U.real_bits(x["name"], x["size"], n), 2), "parts": x["parts"], "file": x["name"].split("/")[-1], "eyes": U.eyes.choose(files, x["name"]) if U.settings()["pictures"] else None}
            found.append(r)
        # whole on the card beats split; then the publisher order (accuracy-tuned builds first), unless that one is much bigger than it has to be
        best = next((r for r in found if r["how"] != "split"), None) or next((r for r in found if r["size"] <= 1.4 * min(x["size"] for x in found)), None)
        if best:
            sc = score(f) - (0 if best["how"] != "split" else 15); p = proof([best["name"]]); best.update(score=round(sc, 1), proof=p)
        return best
    U.say("progress", text="Choosing the right file of each", pct=None)
    with concurrent.futures.ThreadPoolExecutor(6) as ex: out = [r for r in ex.map(look, ranked) if r]
    kept.save()
    if not out and errs: raise U.Wait(errs[-1])
    out.sort(key=lambda r: -r["score"]); whole = [r for r in out if r["how"] == "card"]
    out = out[:12] if any(r in whole for r in out[:12]) or not whole else out[:11] + whole[:1]          # on a small card the big ones win on points; one that answers fast is always offered too
    # a second job for a small one: it answers fast and leaves the card free
    for n, r in enumerate(out):
        r["note"] = {"card": "Fits whole on the graphics card.", "split": "Bigger than the graphics card: part of it runs from main memory, which is slower.", "ram": "Runs from main memory." if r["active"] < 5e9 else "Runs from main memory. Slow: every word goes through all of its %.0f billion weights." % (r["active"] / 1e9)}[r["how"]]
        r["best"] = n == 0
    return out

BEGUN = ("downloading", "downloaded", "testing", "measured", "tested", "added")
def moved(U, f, k, one):
    """was this model measured on another kind of engine, or on another graphics card, than what is used now? (an engine built by hand is the owner's business)"""
    c = next((c for c in U.cards() if f.get("card") and c["id"] == f["card"]), None); b = hw.kind_of(c["server"].get("build") if c else f.get("engine"))
    return bool(b) and (b != k or bool(c) and one is not None and {n: v for n, v in (c["server"].get("env") or {}).items() if n in U.PIN.values()} != one)

def others(a, b):
    """the files of entry `a` that entry `b` does not have: they stay with the model, so that deleting it finds them"""
    n = {p["path"] for p in b.get("parts") or []}; return [p for p in (a.get("parts") or []) + (a.get("more") or []) if p["path"] not in n]
def back(st, i):
    """a model that was being measured again keeps the engine and the card it had. Its measurements on the other engine do not count for it"""
    f = st["finds"][i]; w = dict(f["was"], phases=[]); more = others(f, w); st["finds"][i] = dict(w, more=more) if more else w

def lost(U, f):
    """is a file of it gone from the disk? Then it counts as not begun: what is missing is fetched again"""
    return bool(f.get("model")) and not all(U.os.path.isfile(U.absp(x)) for x in [f["model"]] + [x for x in (f.get("beside") or {}).values() if isinstance(x, str)])

def act(U, cmd, a, given=None):
    """`given`: models that are not on the list of suggestions, but were looked at in the same way (own.py)"""
    import json
    st = U.st(); S = st.setdefault("setup", {})
    if cmd == "setup-stop":
        if S.get("run") and not S["run"].get("done"): S["run"].update(stopped=True, why=""); U.save()
        return
    if cmd == "setup-end": return end(U)
    if cmd == "suggest":
        k = a[0] if a and a[0] else U.kind(); pc = U.pc(True)
        if k not in [e["kind"] for e in pc["engines"]]: raise U.Fail(pc.get("note") or "this engine does not run on this PC")
        S.pop("noList", None)
        try: S["suggest"] = {"kind": k, "at": int(time.time() * 1000), "list": suggest(U, k)}
        except (U.Wait, U.Fail) as e: S["noList"] = {"kind": k, "why": str(e), "offline": str(e) == U.OFF}; U.save(); raise        # the page says it, and can try again
        U.save(); return
    if a and a[0]:
        try: w = json.loads(a[0]); k = str(w.get("engine") or U.kind()); ids = [str(x) for x in w.get("models") or []]; lib = [str(x) for x in w.get("library") or []]; voi = [str(x) for x in w.get("voices") or []]
        except (ValueError, AttributeError): raise U.Fail("the setup order could not be read")
        if k not in [e["kind"] for e in U.pc(True)["engines"]]: raise U.Fail(U.pc().get("note") or "this engine does not run on this PC")
        l = {r["id"]: r for r in (S.get("suggest") or {}).get("list") or []}; l.update(given or {}); miss = [i for i in ids if i not in l and i not in st["finds"]]
        if miss: raise U.Fail("not on the list of suggestions: " + ", ".join(miss))
        have = U.engines_here(k); one = U.pin(have[0]) if have and any((st["finds"].get(i) or {}).get("status") in BEGUN for i in ids) else None
        for i in ids:
            old = st["finds"].get(i) or {}; new = dict(l.get(i) or {}, status="chosen", why="", asked=True)
            if old.get("status") in BEGUN and not lost(U, old):
                # (another file of the same page. Of a model that makes pictures or videos also one of the same name: they are not measured, so nothing else would tell)
                other = i in l and (bool(old.get("makes")) and [p["sha"] for p in l[i].get("parts") or []] != [p["sha"] for p in old.get("parts") or []] or bool(l[i].get("file") and old.get("file")) and l[i]["file"] != old["file"])
                if not other and not moved(U, old, k, one): continue
                # measured again for this engine; until that is through, the card there is stays as it is, and `was` brings the entry back if it fails
                keep = {x: v for x, v in old.items() if x not in ("phases", "engine", "pin", "measured", "ctx", "note", "was", "more")}; more = others(old if not other or old.get("mine") else dict(old, parts=[]), l.get(i) or old)
                if i in l and [p["sha"] for p in l[i].get("parts") or []] != [p["sha"] for p in old.get("parts") or []]: keep.pop("model", None); keep.pop("mine", None)       # another file suits this engine better
                # (another model of the same page: the one that is on the list stays there, with its files)
                if i in l and old.get("card") and (l[i].get("recipe"), l[i].get("family")) != (old.get("recipe"), old.get("family")): keep.pop("card", None); more = []
                st["finds"][i] = dict(keep, **new, was=old.get("was") or old, **({"more": more} if more else {}))
            elif i in l: st["finds"][i] = dict(new, **{x: old[x] for x in ("dir", "more", "spare") + (("card", "incard") if lost(U, old) else ()) if x in old})
            else: old.update(status="chosen", why="", asked=True)
        if lib: import library; library.want(U, lib)
        if voi: import voices; voices.want(U, voi)
        if k != U.settings()["engineKind"]:
            p = U.os.path.join(U.STATE, "settings.json"); U.wr(p, dict(U.rd(p, {}), engineKind=k))
        S["run"] = {"engine": k, "models": ids, "at": int(time.time() * 1000), "step": "engine", "done": False, "results": {}, "library": lib, "voices": voi}; U.save()
    run(U)

def run(U, card=True):
    """go on with the setup, and keep the reason when it cannot: the page shows it, also after a restart. What only has to wait is tried again by itself
    after half an hour (after five minutes when the PC was offline); what did not work waits for the owner. `card`: the graphics card was taken, and
    Vabrik goes on with a setup of the owner's as soon as it is free (src\\updates.rs). `card` False: somebody sits at this PC, so only what needs no graphics card is done"""
    st = U.st(); R = st["setup"].get("run"); hold = st.setdefault("hold", {})
    if not R or R.get("done"): raise U.Fail("there is no setup to go on with")
    hold.pop("setup", None); R.update(why="", stopped=False, card=False)
    try:
        try: go(U, card)
        except OSError as e:
            if not U.full(e): raise
            raise U.Wait(U.FULL)
    except U.Later as e: R.update(why=str(e)); U.save(); raise
    except U.Wait as e: R.update(why=str(e), card=isinstance(e, U.Busy)); hold["setup"] = int((time.time() + (300 if str(e) == U.OFF else 1800)) * 1000); U.save(); raise
    except U.Fail as e: R.update(why=str(e), stopped=not R["done"]); U.save(); raise
    except Exception as e: R.update(why="unexpected: " + repr(e)[:200], stopped=True); U.save(); raise

def end(U):
    """the owner chooses again: this run is over. Files and models that are finished stay, and nothing of it goes on by itself"""
    st = U.st(); R = st["setup"].get("run")
    if not R or R.get("done"): return
    for i in R["models"]:
        f = st["finds"].get(i) or {}
        if R["results"].get(i, {}).get("done") or not f: continue
        if f.get("was"): back(st, i)
        elif f.get("incard"): f.update(status="added", why="")
        elif f.get("status") == "chosen" and not f.get("dir"): f.update(status="listed", why="")
        elif f.get("status") in ("chosen", "downloading", "downloaded", "testing"): f.update(status="paused", why="Its setup was stopped. What was downloaded is kept.")
    R.update(done=True, ended=True, stopped=False, why="", step="done"); st.setdefault("hold", {}).pop("setup", None); U.save()

def go(U, card=True):
    """the setup, from wherever it stopped. One model that does not work does not stop the others"""
    st = U.st(); R = st["setup"]["run"]
    def at(step):
        R["step"] = step; U.save()
        if step == "measure" and not card:
            when = {"always": "It starts when no model is running", "ask": "\"Try again\" starts it"}.get(U.settings()["when"], "It starts when you have been away for a while")
            raise U.Later("The files are here. The next step needs the graphics card. " + when)
    words = [i for i in R["models"] if not st["finds"][i].get("makes")]; build = ""          # (a model that makes pictures or videos has an engine of its own)
    if (words or not R["models"]) and not U.engines_here():
        at("engine"); U.say("progress", text="Looking for the newest engine", pct=None); U.check_engine(); e = st["engine"]
        if not e.get("latest"): raise U.Fail("no engine of this kind was found on llama.cpp's release page")
        if not U.engines_here():
            if e.get("status") == "by-hand": raise U.Fail(e["why"])
            U.get_engine()
        e.update(status="current", why="", current=e["latest"]["tag"])
    if words or not R["models"]: build = U.engines_here()[0]; R["build"] = build
    w = "" if U.TEST or not build else U.engine_starts(build)
    if w: raise U.Fail("the engine (%s): %s" % (build, w))
    for i in R["models"]:
        f = st["finds"][i]; r = R["results"].setdefault(i, {})
        if r.get("done"): continue
        try:
            if f.get("makes"):
                (recipes if f.get("recipe") else films if f["makes"] == "videos" else pictures).go(U, i, at); r.update(done=True, ok=True, card=f["card"], measured=f["measured"], sample=f.get("sample"), bytes=U.os.path.getsize(f["sample"]) if f.get("sample") and U.os.path.exists(f["sample"]) else 0, still=f.get("still"), makes=f["makes"]); U.save(); continue
            if f["status"] in ("chosen", "downloading", "found", "listed", "failed", "ignored", "dropped") and not (f.get("model") and U.os.path.exists(U.absp(f["model"]))): at("download"); U.get_model(i)
            if f["status"] not in ("measured", "tested", "added"): U.get_eyes(i); at("measure"); f["engine"] = build if not f.get("phases") else f.get("engine", build); U.trial_model(i, full=False)
            if f["status"] != "added": U.add_model(i)
            f.pop("was", None); r.update(done=True, ok=True, card=f["card"], tools=f.get("tools"), measured=f.get("measured"), ctx=f.get("ctx"))
        except U.Fail as e:
            r.update(done=True, ok=False, why=str(e)); f.update(status="failed", why=str(e)); U.note("failed", "%s: %s" % (f["name"], e))
            if f.get("was"): back(st, i); r["why"] += ". It stays in your list with the engine it had."
        U.save()
    if R.get("library"):                                       # what was ticked for the Research page. It never spoils the setup of the models
        import library; at("library"); R.pop("libraryWhy", None)
        try: library.go(U)
        except (U.Fail, U.Wait) as e: R["libraryWhy"] = str(e); U.note("failed", "Offline library: %s" % e)
    if R.get("voices"):                                        # and what was ticked for talking: the same
        import voices; at("voices"); R.pop("voicesWhy", None)
        try: voices.go(U)
        except (U.Fail, U.Wait) as e: R["voicesWhy"] = str(e); U.note("failed", "Voices: %s" % e)
    R["done"] = True; R["step"] = "done"; ok = [i for i in R["models"] if R["results"][i].get("ok")]; U.save()
    if R["models"] and not ok: raise U.Fail("none of the models worked here: " + "; ".join("%s: %s" % (st["finds"][i]["name"], R["results"][i].get("why")) for i in R["models"]))
    U.note("setup", "This PC is set up: %s, %s." % (hw.KINDS[R["engine"]]["name"], ", ".join(st["finds"][i]["name"] for i in ok) or "no model yet"))
