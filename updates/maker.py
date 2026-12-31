"""the settings of a chat model's maker: how freely it picks its words (temperature and what goes with it). A model file made in the last years carries them
itself, so nothing has to be looked up; else the maker's page has them in a small file. Only names known here are taken, only numbers within their limits,
and nothing of it is ever run. What the person set by hand stays, and a model that is in the list already is changed only by a press.
What the maker leaves open stays as Vabrik has it: a small build of a model, with its rarest words let in, writes nonsense"""
import math, os, re, struct, urllib.parse
import own

USUAL = {"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}              # (the same as in core.rs, for a card that says nothing)
# our name, the name in the file, the names on the page, from, to
KNOWN = [("temperature", "temp", "temperature", 0, 2), ("top_p", "top_p", "top_p", 0.01, 1), ("top_k", "top_k", "top_k", 0, 1000), ("min_p", "min_p", "min_p", 0, 0.9),
         ("repeat_penalty", "penalty_repeat", "repetition_penalty", 0.8, 1.5), ("presence_penalty", "penalty_present", "presence_penalty", -2, 2)]


def clean(get):
    """what is known and within its limits; None where there is no temperature (then the maker has not said how it is meant)"""
    out = {}
    for k, a, b, lo, hi in KNOWN:
        x = get(k, a, b)
        if isinstance(x, bool) or not isinstance(x, (int, float)) or not math.isfinite(x): continue
        if k == "top_k": x = 0 if x == -1 else int(x)                               # (-1 on a page and 0 in the engine: off)
        if lo <= x <= hi: out[k] = x if k == "top_k" else round(float(x), 3)
    if "temperature" not in out: return None
    for k in ("repeat_penalty", "presence_penalty"):
        if out.get(k) == (1 if k == "repeat_penalty" else 0): out.pop(k)            # (says nothing)
    return dict(USUAL, **out)

def of_file(U, path):
    """from the model file itself, remembered by its size and date (in a file of its own: the page asks too, and the page never writes the updater's state)"""
    p = U.absp(path)
    try: s = os.stat(p); at = [s.st_size, int(s.st_mtime)]
    except OSError: return None
    f = os.path.join(U.STATE, "maker.json"); mem = U.rd(f, {}); mem = mem if isinstance(mem, dict) else {}; r = U.rel(p); m = mem.get(r)
    if not isinstance(m, dict) or m.get("at") != at:
        try: facts = own.header(p)[0]
        except (OSError, ValueError, struct.error, MemoryError): facts = {}
        m = mem[r] = {"at": at, "v": clean(lambda k, a, b: facts.get("general.sampling." + a))}
        try: U.wr(f, mem)
        except OSError: pass
    v = m.get("v"); return clean(lambda k, a, b: v.get(k)) if isinstance(v, dict) else None

def of_page(U, repo, more=()):
    """from the maker's page: this one's, or the one it was made from"""
    for r in [repo, *more][:3]:
        if not re.fullmatch(r"\w[\w.-]*/\w[\w.-]*", r or ""): continue
        try: d = U.js("%s/%s/resolve/main/generation_config.json" % (U.HF, urllib.parse.quote(r)))
        except (U.Fail, U.Wait, ValueError, OSError): continue                       # (what stands there need not be a list at all: a page that says no in words)
        v = clean(lambda k, a, b: d.get(b)) if isinstance(d, dict) and d.get("do_sample") is not False else None
        if v: return v
    return None

def find(U, path, repo="", more=()):
    v = of_file(U, path)
    if v: return v, "file"
    v = of_page(U, repo, more) if repo else None
    return (v, "page") if v else (None, "")

def says(v): return ", ".join("%s %g" % (k.replace("_", " "), v[k]) for k, *_ in KNOWN if k in v)

def put(U, c, path, repo="", more=(), old=None):
    """a new card gets its maker's settings. Set up once more, it keeps what the person chose: numbers of their own, or the usual ones"""
    a = c.setdefault("api", {}); b = (old or {}).get("api") or {}; had, w = b.get("samplingParams"), b.get("samplingFrom")
    if isinstance(had, dict) and w not in ("file", "page"): a["samplingParams"] = had; return
    if w == "usual": a["samplingFrom"] = w; return
    if isinstance(a.get("samplingParams"), dict): return
    v, x = find(U, path, repo, more)
    if v: a["samplingParams"] = v; a["samplingFrom"] = x
    elif isinstance(had, dict): a["samplingParams"] = had; a["samplingFrom"] = w

def rows(U):
    """each chat model on this PC: what it uses, whose that is, and what its maker says (from its file: nothing is asked)"""
    import tune; out = []
    for c in U.cards():
        if c.get("kind") != "llama-server": continue
        a = c.get("api") or {}; has = a.get("samplingParams"); has = has if isinstance(has, dict) else None; w = a.get("samplingFrom"); m = of_file(U, c["server"]["model"]) or (has if w == "page" else None)
        by = "usual" if has is None else "maker" if w in ("file", "page") or m and has == m else "hand"
        out.append({"id": c["id"], "label": c.get("label") or c["id"], "by": by, "says": says(has or USUAL), "maker": says(m) if m else "", "values": has or USUAL,
                    "offer": bool(m) and (has or USUAL) != m and by != "hand" and w != "usual", "research": isinstance((c.get("research") or {}).get("sampling"), dict), "speed": tune.row(U, c)})
    return out

def act(U, i, what, vals=()):
    """maker | usual | own temperature=0.7 top_p=0.9 …"""
    c = next((c for c in U.cards() if c["id"] == i and c.get("kind") == "llama-server"), None)
    if not c: raise U.Fail("there is no chat model by that name in your list")
    a = c.setdefault("api", {})
    if what == "maker":
        v = of_file(U, c["server"]["model"]); w = "file"
        if not v:
            o = (U.st().get("origin") or {}).get(U.rel(U.absp(c["server"]["model"]))) or {}; repo = o.get("repo") or ""; more = []
            if repo:
                try: more = sorted(U.bases(U.repo_info(repo)[0]))
                except (U.Fail, U.Wait): pass
            v = of_page(U, repo, more); w = "page"
        if not v: raise U.Fail("its maker names no settings, neither in its file nor on its page")
        a["samplingParams"] = v; a["samplingFrom"] = w
    elif what == "usual": a.pop("samplingParams", None); a["samplingFrom"] = "usual"
    elif what == "own":
        try: d = {k: float(x) for k, x in (z.split("=", 1) for z in vals)}
        except ValueError: raise U.Fail("a setting is a name and a number")
        bad = [k for k in d if k not in [x[0] for x in KNOWN]]; v = clean(lambda k, a_, b_: d.get(k))
        for k, _, _, lo, hi in KNOWN:
            if k in d and not lo <= d[k] <= hi: raise U.Fail("%s goes from %g to %g" % (k.replace("_", " "), lo, hi))
        if bad or not v: raise U.Fail("this setting is not known: %s" % bad[0] if bad else "a temperature is needed")
        a["samplingParams"] = v; a.pop("samplingFrom", None)
    else: raise U.Fail("it can use its maker's settings, the usual ones, or your own")
    f = c.pop("_file"); U.wr(f, c)

def main(U, a):
    """one short answer, like the page's own question: it writes nothing but the card, so it may be asked while something is being fetched"""
    try: act(U, a[0] if a else "", a[1] if len(a) > 1 else "", a[2:]); return {"ok": True}
    except (U.Fail, U.Wait) as e: return {"error": str(e)}
    except Exception as e: return {"error": "unexpected: " + repr(e)[:200]}
