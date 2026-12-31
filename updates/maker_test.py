"""Self-test of maker.py (a model's settings as its maker gives them): made-up model files in a folder of its own, a made-up page. Asks no address."""
import copy, json, os, shutil, struct, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE); import own, maker
R = tempfile.mkdtemp(prefix="updtest-set-"); J = lambda *a: os.path.join(R, *a); bad = []; n = [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:600]))
    if not c: bad.append(name)
def gguf(p, facts):
    s = lambda t: struct.pack("<Q", len(t.encode())) + t.encode(); b = b"GGUF" + struct.pack("<IQQ", 3, 0, len(facts))
    for k, v in facts.items(): b += s(k) + (struct.pack("<I", 8) + s(v) if isinstance(v, str) else struct.pack("<Ii", 5, v) if isinstance(v, int) else struct.pack("<If", 6, v))
    os.makedirs(os.path.dirname(J(p)), exist_ok=True); open(J(p), "wb").write(b); return p
class U:
    class Fail(Exception): pass
    class Wait(Exception): pass
    HF = "http://page"; pages = {}; asked = []; state = {}; notes = []; saves = [0]; STATE = R; rd = staticmethod(lambda p, d: json.load(open(p, encoding="utf-8")) if os.path.exists(p) else d)
    absp = staticmethod(lambda p: p if os.path.isabs(p) else J(p)); rel = staticmethod(lambda p: os.path.relpath(p, R)); st = staticmethod(lambda: U.state); bases = staticmethod(lambda d: set(d["bases"]))
    @staticmethod
    def js(u):
        U.asked.append(u); r = u.split("page/")[1].split("/resolve")[0]
        if r not in U.pages: raise U.Fail("404")
        if r == "maker/words": return json.loads("<html>please sign in")
        return U.pages[r]
    @staticmethod
    def repo_info(r): return {"bases": {"x/copy": ["maker/plain"]}.get(r, [])}, {}
    @staticmethod
    def wr(p, v): U.saves[0] += p.endswith("maker.json"); json.dump(v, open(p, "w", encoding="utf-8"))
    @staticmethod
    def note(w, t, **k): U.notes.append(t)
    @staticmethod
    def cards(): return [dict(json.load(open(J("cards", f), encoding="utf-8")), _file=J("cards", f)) for f in sorted(os.listdir(J("cards")))]
def card(i, model, **api): os.makedirs(J("cards"), exist_ok=True); json.dump({"id": i, "label": i.title(), "kind": "llama-server", "server": {"model": model}, "api": dict({"modelId": i}, **api)}, open(J("cards", i + ".json"), "w"))
one = lambda i: next(c for c in U.cards() if c["id"] == i)["api"]; row = lambda i: next(r for r in maker.rows(U) if r["id"] == i)
def fails(*a):
    try: maker.act(U, *a); return ""
    except U.Fail as e: return str(e)
try:
    S = "general.sampling."; cool = gguf("m/cool.gguf", {"general.architecture": "x", S + "temp": 0.6, S + "top_p": 0.95, S + "top_k": 20}); mute = gguf("m/mute.gguf", {"general.architecture": "x"})
    ok("a model file says how its maker means it", maker.find(U, cool) == ({"temperature": 0.6, "top_p": 0.95, "top_k": 20, "min_p": 0.0}, "file") and U.asked == [], maker.find(U, cool))
    k = U.saves[0]; maker.of_file(U, cool); ok("a file is read once", U.saves[0] == k); gguf("m/cool.gguf", {S + "temp": 0.65, S + "top_k": 21, "a": "longer"}); ok("and again when it is another one", maker.of_file(U, cool)["temperature"] == 0.65)
    ok("what the maker leaves open stays as Vabrik has it", maker.of_file(U, cool) == {"temperature": 0.65, "top_p": 0.95, "top_k": 21, "min_p": 0.0})
    ok("a file without them, a broken one and one that is gone say nothing", maker.of_file(U, mute) is None and (open(J("m", "junk.gguf"), "wb").write(b"GGUF\x03junk") and maker.of_file(U, "m/junk.gguf") is None) and maker.of_file(U, "m/none.gguf") is None)
    # the maker's page
    U.pages = {"maker/plain": {"do_sample": True, "temperature": 0.1, "top_k": 50, "repetition_penalty": 1.05}, "maker/off": {"temperature": 1.0, "top_p": 0.95, "top_k": -1, "repetition_penalty": 1.0, "presence_penalty": 0}, "maker/greedy": {"do_sample": False, "temperature": 0.7},
               "maker/wild": {"temperature": 90, "top_p": 0.9}, "maker/odd": {"temperature": True}, "maker/text": ["temperature"], "maker/words": 1, "maker/partly": {"temperature": 0.7, "top_p": "0.8; del *", "top_k": 1e300, "min_p": float("nan"), "note": "run this"}}
    ok("else the page of the maker it was made from", maker.find(U, mute, "x/copy", ["maker/plain"]) == ({"temperature": 0.1, "top_p": 0.95, "top_k": 50, "min_p": 0.0, "repeat_penalty": 1.05}, "page"), maker.find(U, mute, "x/copy", ["maker/plain"]))
    ok("the file goes before the page", maker.find(U, cool, "maker/plain")[1] == "file"); ok("-1 means off, and a penalty that does nothing is left out", maker.of_page(U, "maker/off") == {"temperature": 1.0, "top_p": 0.95, "top_k": 0, "min_p": 0.0}, maker.of_page(U, "maker/off"))
    ok("a number out of its limits, no temperature or no list: nothing is taken", all(maker.of_page(U, "maker/" + x) is None for x in ("greedy", "wild", "odd", "text", "none", "words")))
    ok("only known names with numbers get through", maker.of_page(U, "maker/partly") == {"temperature": 0.7, "top_p": 0.95, "top_k": 20, "min_p": 0.0}, maker.of_page(U, "maker/partly")); U.asked.clear(); maker.of_page(U, "no page", ["../x", "a/b/c"]); ok("what is no name of a page is not asked for", U.asked == [], U.asked)
    # a new card, and one that is there
    c = {"api": {}}; maker.put(U, c, cool); ok("a new model starts with them", c["api"]["samplingParams"]["temperature"] == 0.65 and c["api"]["samplingFrom"] == "file"); c = {}; maker.put(U, c, mute); ok("without any it is as before", "samplingParams" not in c["api"])
    c = {"api": {}}; maker.put(U, c, cool, old={"api": {"samplingParams": {"temperature": 0.3}}}); ok("a new setup keeps what was set by hand", c["api"] == {"samplingParams": {"temperature": 0.3}}, c)
    card("cool", cool); card("hand", cool, samplingParams={"temperature": 0.3}); card("mute", mute); U.asked.clear(); r = {x["id"]: (x["by"], x["offer"]) for x in maker.rows(U)}
    ok("the list says whose settings each uses, and offers the maker's where they differ; it changes and asks nothing", r == {"cool": ("usual", True), "hand": ("hand", False), "mute": ("usual", False)} and "samplingParams" not in one("cool") and U.asked == [], r)
    maker.act(U, "cool", "maker"); ok("a press takes them", one("cool")["samplingParams"]["temperature"] == 0.65 and (row("cool")["by"], row("cool")["offer"]) == ("maker", False) and row("cool")["says"] == "temperature 0.65, top p 0.95, top k 21, min p 0", row("cool"))
    maker.act(U, "cool", "usual"); ok("and another one goes back", "samplingParams" not in one("cool") and (row("cool")["by"], row("cool")["offer"]) == ("usual", False)); c = {"api": {}}; maker.put(U, c, cool, old={"api": one("cool")}); ok("the usual ones, once chosen, outlast a new setup and are offered nothing else", "samplingParams" not in c["api"] and c["api"]["samplingFrom"] == "usual", c)
    c = {"api": {}}; maker.put(U, c, cool, old={"api": {"samplingParams": {"temperature": 0.9}, "samplingFrom": "file"}}); ok("the maker's are looked up anew with a new setup", c["api"]["samplingParams"]["temperature"] == 0.65)
    c = {"api": {}}; maker.put(U, c, mute, old={"api": {"samplingParams": {"temperature": 0.9}, "samplingFrom": "page"}}); ok("and stay when nothing is found this time", c["api"] == {"samplingParams": {"temperature": 0.9}, "samplingFrom": "page"}, c)
    ok("the command answers in one line, and says what is wrong", maker.main(U, ["cool", "maker"]) == {"ok": True} and "from 0 to 2" in maker.main(U, ["cool", "own", "temperature=9"])["error"] and "error" in maker.main(U, []))
    maker.act(U, "cool", "own", ["temperature=0.2", "top_p=0.5"]); ok("one's own", one("cool")["samplingParams"] == {"temperature": 0.2, "top_p": 0.5, "top_k": 20, "min_p": 0.0} and row("cool")["by"] == "hand", one("cool"))
    ok("a wrong one is said, and changes nothing", "from 0 to 2" in fails("cool", "own", ["temperature=7"]) and "not known" in fails("cool", "own", ["temperature=1", "cmd=1"]) and "a name and a number" in fails("cool", "own", ["temperature=x"]) and fails("cool", "own", ["top_p=0.5"]) and one("cool")["samplingParams"]["temperature"] == 0.2)
    ok("nobody by that name", "no chat model" in fails("x", "maker")); ok("a maker that says nothing is told", "names no settings" in fails("mute", "maker"))
    U.state["origin"] = {U.rel(J("m", "mute.gguf")): {"repo": "x/copy"}}; maker.act(U, "mute", "maker"); ok("a file without them asks the page it came from", one("mute")["samplingParams"]["repeat_penalty"] == 1.05 and one("mute")["samplingFrom"] == "page" and row("mute")["by"] == "maker", one("mute"))
    ok("the card keeps nothing of ours in it", "_file" not in json.load(open(J("cards", "mute.json"))))
finally: shutil.rmtree(R, ignore_errors=True)
print("ALL PASS (%d checks)" % n[0] if not bad else "%d of %d FAILED" % (len(bad), n[0])); sys.exit(1 if bad else 0)
