"""Taking a model off this PC: out of the list, and its files deleted. Only at the owner's press (`away <key>`); nothing here ever runs by itself.
Only files below the models folder are deleted, and only those that no other model of the list needs: two models can share a part. A file that lies
elsewhere on the PC stays there; its model only leaves the list. Called by updates.py, which owns the state."""
import hashlib, json, os, re
import own, pictures

SMALL = re.compile(r"(?i)^(licen[cs]e.*|notice.*|readme.*|sha256sums.*|.*\.sha256|.*\.done\.json)$")


def every(U):
    """all cards of models on this PC, those that make pictures and videos too"""
    out = []
    for n in sorted(os.listdir(U.CARDS)) if os.path.isdir(U.CARDS) else []:
        c = U.rd(os.path.join(U.CARDS, n), None) if n.endswith(".json") else None
        if isinstance(c, dict) and isinstance(c.get("server"), dict) and isinstance(c["server"].get("model") or None, str): out.append(dict(c, _file=os.path.join(U.CARDS, n)))
    return out


def norm(p): return os.path.normcase(os.path.realpath(p))
def inside(U, p):
    """really below the models folder, also when a folder on the way is a link"""
    root = norm(U.MODELS); return norm(p).startswith(root + os.sep)


def needs(U, c):
    """the files a card names, all pieces of them: {compared form: place}"""
    out = {}
    def go(x):
        if isinstance(x, dict): [go(v) for v in x.values()]
        elif isinstance(x, list): [go(v) for v in x]
        elif isinstance(x, str) and re.search(r"(?i)\.(gguf|safetensors)$", x):
            # (one argument may name several, or a name and a place: "a.gguf,b.gguf", "--mmproj=a.gguf")
            for y in {x, *re.split(r"[,=]", x)}:
                p = os.path.abspath(U.absp(y))
                if y and os.path.isfile(p):
                    for q in own.pieces(p) or [p]: out[norm(q)] = q
    go(c["server"]); return out


def key(U, p): return hashlib.sha256(os.path.normcase(U.rel(os.path.abspath(p))).encode()).hexdigest()[:16]


def groups(U):
    """the models of the list by their file: (place, cards, files that go with it, files that stay for others)"""
    cs = every(U); by = {}
    for c in cs: by.setdefault(norm(U.absp(c["server"]["model"])), []).append(c)
    named = {c["_file"]: needs(U, c) for c in cs}; out = []
    for k, l in by.items():
        p = os.path.abspath(U.absp(l[0]["server"]["model"])); mine = {}; [mine.update(named[c["_file"]]) for c in l]
        # (its part for pictures, fetched but not switched on)
        m = U.st()["mine"].get(U.rel(p)) or {}; e = (m.get("eyes") or {}).get("file")
        if e and os.path.isfile(U.absp(e)): mine[norm(U.absp(e))] = os.path.abspath(U.absp(e))
        others = {x for c in cs if c not in l for x in named[c["_file"]]} | {norm(U.absp((x.get("eyes") or {}).get("file"))) for f, x in U.st()["mine"].items() if f != U.rel(p) and (x.get("eyes") or {}).get("file")}
        ok = inside(U, p); out.append((p, l, [q for x, q in mine.items() if ok and x not in others and inside(U, q)], [q for x, q in mine.items() if x in others]))
    return out


def mark(U, look):
    """what a page's files are to this PC, asked anew each time it is shown: `have` is "list" for one that a model in the list uses, "here" for one that lies
    among the models and only has to be set up (then `at` is its place, when it is not where a download would put it). The one that suits this PC comes first"""
    bs = look.get("builds") or []
    if not bs: return look
    root = os.path.abspath(U.MODELS); lie = {}; page = look.get("id") or ""
    # (a file that Vabrik fetched from another page is another file, also with the same name and size: two packers of one model)
    other = lambda p: "/" in page and ((U.st().get("origin") or {}).get(U.rel(p)) or {}).get("repo", page) != page
    for d, dirs, names in os.walk(root):
        dirs[:] = [x for x in dirs if not x.startswith(".") and not os.path.islink(os.path.join(d, x))] if d[len(root):].count(os.sep) < 3 else []
        for n in names:
            # (a link whose drive is not there now has no size: it is passed over)
            try: other(os.path.join(d, n)) or lie.setdefault((n.lower(), os.path.getsize(os.path.join(d, n))), os.path.join(d, n))
            except OSError: pass
    main = lambda c: os.path.abspath(U.absp(c["server"]["model"])); whole = lambda c: all(os.path.isfile(U.absp(x)) for x in (c["server"]["parts"].values() if isinstance(c["server"].get("parts"), dict) else []) if isinstance(x, str))
    # (one whose part was deleted by hand can be set up again: then only that part is fetched)
    used = {(os.path.basename(p).lower(), os.path.getsize(p)) for p in map(main, filter(whole, every(U))) if os.path.isfile(p) and not other(p)}
    dest = os.path.join(root, U.slug("%s-%s" % (look.get("maker") or "", look.get("name") or ""))[:60])
    for b in bs:
        ps = [(os.path.basename(p["path"]).lower(), p["size"]) for p in sorted(b.get("parts") or [], key=lambda p: p["path"])] or [(os.path.basename(b["file"]).lower(), b["size"])]
        at = [lie.get(x) for x in ps]; b.pop("have", None); b.pop("at", None)
        if any(x in used for x in ps) or look.get("path") and norm(look["path"]) in {norm(main(c)) for c in every(U) if whole(c)}: b["have"] = "list"
        elif look.get("path"): pass
        elif b.get("here") or all(at) and (len({os.path.dirname(p) for p in at}) == 1 and look.get("kind") == "text" or all(os.path.dirname(p).lower() == dest.lower() for p in at)):
            b["have"] = "here"
            if at[0] and os.path.dirname(at[0]).lower() != dest.lower(): b["at"] = at[0]
    bs.sort(key=lambda b: (not b.get("best"), not b.get("how")))
    return look


def spare(U):
    """model files that no model uses: what was left over, or put there and never added. A file that a card names anywhere, also only as a helper of its
    model, is not one of them, and one that is still being fetched or tested has its own button"""
    used = {x for c in every(U) for x in needs(U, c)}
    busy = tuple(norm(U.absp(f["dir"])) + os.sep for f in U.st()["finds"].values() if f.get("dir") and f.get("status") in ("downloading", "paused", "downloaded", "testing", "tested", "failed"))
    eyes = {norm(U.absp((x.get("eyes") or {}).get("file"))) for x in U.st()["mine"].values() if (x.get("eyes") or {}).get("file")}
    return [x for x in own.loose(U) if not (norm(x["path"]) in used | eyes or norm(x["path"]).startswith(busy) or not inside(U, x["path"]))]


def size(l): return sum(os.path.getsize(p) for p in l if os.path.isfile(p))


def rows(U):
    """what the page lists. No place goes along that the phone would show: src\\phoneset.rs takes only what is named there"""
    out = []
    for p, l, goes, stay in groups(U):
        c = l[0]; makes = "" if c.get("kind") != pictures.KIND else "videos" if c.get("video") else "pictures"
        out.append({"key": key(U, p), "file": U.rel(p), "cards": [x["id"] for x in l if x.get("id")], "names": [x.get("label") or x.get("id") or "" for x in l], "makes": makes, "size": size(goes), "shared": size(stay), "stays": not inside(U, p), "there": os.path.isfile(p)})
    out.sort(key=lambda r: (r["makes"] != "", r["names"][0].lower()))
    return out + [{"key": x["key"], "file": U.rel(x["path"]), "cards": [], "names": [x["name"]], "makes": "", "size": x["size"], "shared": 0, "stays": False, "there": True, "loose": True} for x in spare(U)]


def free(p):
    """can it be deleted right now? A file that an engine has open cannot be moved, not even to its own name"""
    try: os.rename(p, p); return True
    except OSError: return False


def tidy(U, d):
    """a folder with nothing left but a licence and checksums goes too, and so does an empty one above it"""
    root = norm(U.MODELS)
    while norm(d).startswith(root + os.sep) and os.path.isdir(d) and not os.path.islink(d):
        l = os.listdir(d)
        if any(not SMALL.match(n) or not os.path.isfile(os.path.join(d, n)) or os.path.getsize(os.path.join(d, n)) > 1 << 20 for n in l): return
        for n in l: os.remove(os.path.join(d, n))
        os.rmdir(d); d = os.path.dirname(d)


def act(U, k):
    g = next((x for x in groups(U) if key(U, x[0]) == k), None); S = U.st()
    if not g:
        x = next((x for x in spare(U) if x["key"] == k), None)
        if not x: raise U.Fail("this model is not here any more")
        g = (x["path"], [], [q for q in own.pieces(x["path"]) or [x["path"]] if inside(U, q)], [])
    p, cards, goes, _ = g; r = U.rel(p); name = cards[0].get("label") if cards else os.path.basename(p)
    bad = next((q for q in goes if not free(q)), None)
    if bad: raise U.Fail("%s is in use right now. Unload the model first, then delete it" % os.path.basename(bad))
    # (the list first: should this break off, what is left are files that nobody uses, and the page offers to delete those)
    for c in cards: os.remove(c["_file"]); S["tries"].pop(c.get("id"), None); S["picks"].pop(c.get("id"), None)
    b = (S["mine"].pop(r, None) or {}).get("bases")
    if b: S.setdefault("knownBases", {})["away:" + r] = b                  # (the search for new models does not bring the same one back by itself)
    S.get("origin", {}).pop(r, None)
    for f in S["finds"].values():
        if f.get("model") and norm(U.absp(f["model"])) == norm(p):
            f["status"] = "dropped"; f["why"] = ""; [f.pop(x, None) for x in ("model", "card", "beside", "mine", "spare")]
    U.save(); n = size(goes); left = []
    for q in goes:
        S["files"].pop(U.rel(q), None)
        for x in (".part", ".done.json", ""):
            try: os.path.exists(q + x) and os.remove(q + x)
            except OSError: left.append(q + x)
    for d in sorted({os.path.dirname(q) for q in goes}): tidy(U, d)
    if isinstance(S.get("own"), dict) and "loose" in S["own"]: S["own"]["loose"] = own.loose(U)
    if left: U.save(); raise U.Fail("%s is off the list, but %s could not be deleted: something has it open. It stands at the end of the list now; try again there" % (name, os.path.basename(left[0])))
    U.note("model", "%s was deleted, %.1f GB." % (name, n / 1e9) if goes else ("%s was taken off the list. Its file stays where it is." if os.path.exists(p) else "%s was taken off the list. Its file was gone already.") % name)
