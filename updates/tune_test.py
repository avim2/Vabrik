"""tune.py without a graphics card: how it searches, what it takes for a helper, and what it changes on a card. py -3 -X utf8 updates/tune_test.py"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import tune as T
bad = 0
def ok(n, c, more=""):
    global bad; print(("ok    " if c else "FAIL  ") + n + ("" if c else "  " + str(more)[:400])); bad += not c
OWN = [{"kind": "draft-mtp", "file": None}]
def model(peak, fair=1.12, sure=0, ngram=1.05, bs=0, base=100, works=("draft-mtp", "draft-dflash"), log=None):
    """a made-up model: how fast it is at each length, and what each extra brings"""
    def run(w):
        if log is not None: log.append(dict(w))
        if w.get("kind") and w["kind"] not in works: return 0
        v = base * (1 + 0.5 * max(0, 1 - abs(w["n"] - peak[w["kind"]]) / 6) if w.get("kind") else 1)
        return v * (fair if w.get("fair") else 1) * (1 + sure * (1 if w.get("sure") == 0.3 else -1 if w.get("sure") else 0)) * (ngram if w.get("ngram") else 1) * (1 + bs if w.get("bs") else 1)
    return run
P = {"draft-mtp": 3, "draft-dflash": 5}
w, s = T.search(model(P), OWN, True); ok("the length it began with is the best: kept, with the fair check and what stood before", w == {"kind": "draft-mtp", "file": None, "n": 3, "fair": True, "ngram": True}, w)
w, s = T.search(model({"draft-mtp": 6}), OWN, True); ok("it goes on to longer guesses while they help", w["n"] == 6, w)
w, s = T.search(model({"draft-mtp": 1}), OWN, True); ok("and to shorter ones", w["n"] == 1, w)
w, s = T.search(model(P), OWN, False); ok("at temperature 0 the check is the plain one", "fair" not in w, w)
w, s = T.search(model(P, sure=0.1), OWN, True); ok("only sure guesses, where that helps", w.get("sure") == 0.3, w)
w, s = T.search(model(P, bs=0.01), OWN, True); ok("a gain within the noise is no gain", "bs" not in w, w)
w, s = T.search(model(P, base=100, works=()), OWN, True); ok("a model that cannot guess stays as it is, but for what stood before", w == {"ngram": True}, w)
w, s = T.search(model(P, works=(), ngram=0.9), OWN, True); ok("nothing helps: nothing is changed", w == {} and s == 100, w)
w, s = T.search(model(P, base=100), OWN + [{"kind": "draft-dflash", "file": "h.gguf"}], True); ok("two helpers: the faster one", w["kind"] in P and w["n"] == P[w["kind"]], w)
l = []; T.search(model({"draft-mtp": 15, "draft-dflash": 15}, sure=0.1, log=l), OWN + [{"kind": "draft-dflash", "file": "h.gguf"}], True); ok("never more than fourteen runs", len(l) <= 14, len(l))
l = []; T.search(model({"draft-dflash2": 7}, works=("draft-dflash2",), log=l), [{"kind": "draft-dflash2", "file": "h.gguf"}], True); ok("the second kind of dflash begins at the length its makers advise", l[1]["n"] == 7 and l[1].get("fair"), l[:2])
def strict(w): return 0 if w.get("fair") else model(P)(w)
w, s = T.search(strict, OWN, True); ok("a helper that knows only the plain check is used with that", w["kind"] == "draft-mtp" and "fair" not in w, w)

ok("the score counts what a slow part costs", 99 < T.score({"think": 100, "code": 100, "edit": 100, "prose": 100}) < 101 and T.score({"think": 50, "code": 100, "edit": 900, "prose": 100}) < 90 and T.score({"error": "x", "think": 9}) == 0)
a = ["-c", "131072", "--spec-type", "draft-mtp,ngram-mod", "--spec-draft-n-max", "3", "-np", "1", "-md", "x.gguf", "-ngld", "99", "-bs", "-ub", "2048"]
r, g = T.split(a); ok("only the guessing is taken out of a card", r == ["-c", "131072", "-np", "1", "-ub", "2048"] and len(g) == 9, (r, g))
w = {"kind": "draft-dflash", "file": "m/h.gguf", "n": 7, "fair": True, "sure": 0.3, "ngram": True, "bs": True}
ok("and put back in the engine's words", T.args_of(w) == ["--spec-type", "draft-dflash,ngram-mod", "-md", "m/h.gguf", "-ngld", "99", "--spec-draft-n-max", "7", "--spec-draft-p-min", "0.3", "--spec-draft-sampling", "probabilistic", "-bs"] and T.split(["-c", "1"] + T.args_of(w)) == (["-c", "1"], T.args_of(w)), T.args_of(w))
ok("no guessing is no words", T.args_of({}) == [] and T.args_of({"ngram": True}) == ["--spec-type", "ngram-mod"])

G = 1e9; F = lambda **k: {n.replace("__", "/").replace("_dot_", "."): {"size": s * G, "sha": "a" * 64} for n, s in k.items()}
fs = {"M-Q4.gguf": 20, "MTP/dflash-M-Q4_K_M.gguf": 0.24, "MTP/dflash-M-Q8_0.gguf": 0.43, "MTP/mtp-M-BF16.gguf": 3.8, "MTP/mtp-M-Q8_0.gguf": 2.0, "MTP/mtp-M-Q4_K.gguf": 1.6, "M-IQ3_S-mtp.gguf": 12.1, "mmproj-draft.gguf": 0.5}
fs = {k: {"size": v * G, "sha": "a" * 64} for k, v in fs.items()}; p = T.pick(fs, 20 * G)
ok("helpers beside a model: one of a kind, in eight bits; a whole model with mtp in its name is none", [(x["kind"], x["path"]) for x in p] == [("draft-dflash", "MTP/dflash-M-Q8_0.gguf"), ("draft-mtp", "MTP/mtp-M-Q8_0.gguf")], p)
p = T.pick({k: {"size": v * G, "sha": ""} for k, v in {"dspark-I-Q8_0.gguf": 0.5, "dspark-I-Q8_0_Old.gguf": 0.4, "dspark/dspark-I-BF16.gguf": 0.6}.items()}, 12 * G); ok("the newer of two", [x["path"] for x in p] == ["dspark-I-Q8_0.gguf"], p)
ok("kinds by name", [T.kind_of(x) for x in ("eagle3-gpt-Q8_0.gguf", "M-DFlash2-Q4.gguf", "DFlash2/x.gguf", "M-draft-Q8_0.gguf", "Drafty-7B-Q8.gguf", "M-Q8.gguf")] == ["draft-eagle3", "draft-dflash", "draft-dflash", "draft-simple", "", ""])
ok("where it looks: beside the model, then at two makers of files", T.places("Me/M-GGUF", ["Qwen/Q4-35B", "../x"]) == ["Me/M-GGUF", "unsloth/Q4-35B-GGUF", "ggml-org/Q4-35B-GGUF", "unsloth/x-GGUF", "ggml-org/x-GGUF"] and T.places("file:x", []) == [], T.places("Me/M-GGUF", ["Qwen/Q4-35B", "../x"]))
class U:
    class Fail(Exception): pass
    class Wait(Exception): pass
    asked = []
    @staticmethod
    def repo_info(r):
        U.asked.append(r)
        if r.startswith("unsloth"): return {}, fs
        if r == "Me/gone": raise U.Wait("offline")
        return {}, {"M-Q4.gguf": fs["M-Q4.gguf"]}
l = T.find(U, "Me/M-GGUF", ["Qwen/M"], 20 * G, True); ok("one that repeats what the model's own file has is left out", [(x["kind"], x["repo"]) for x in l] == [("draft-dflash", "unsloth/M-GGUF")] and U.asked == ["Me/M-GGUF", "unsloth/M-GGUF"], l)
ok("a page that does not answer is passed over", len(T.find(U, "Me/gone", ["Qwen/M"], 20 * G, False)) == 2 and T.find(U, "Me/gone", [], 20 * G, False) == [])

# the measuring itself, with a stand-in for the engine
class Q:
    ran = []; loads = {}
    @staticmethod
    def start(n, cfg): Q.ran.append(cfg["args"]); Q.now = cfg["args"]; return (None if "draft-eagle3" in " ".join(cfg["args"]) else object()), 1
    @staticmethod
    def stop(p): pass
    @staticmethod
    def vram_mib(): return (23500 if "7" in Q.now else 20000), 0
    @staticmethod
    def chat(t, n, **k):
        a = " ".join(Q.now); on = "draft" in a; v = 100 * (1.4 if on else 1) * (1.1 if "probabilistic" in a else 1); Q.k = k
        return {"n": n, "tps": v, "draft_n": 90 if on else 0, "draft_acc": 50 if on else 0}
U.lab = staticmethod(lambda: (Q, None)); U.said = []; U.say = staticmethod(lambda ev, **k: U.said.append(k.get("text"))); U.log = staticmethod(lambda t: None)
memo = {}; cfg = {"args": ["-c", "8192", "--spec-type", "draft-mtp", "--spec-draft-n-max", "3", "-np", "1"]}
r = T.go(U, "Glimmer", cfg, [{"kind": "draft-mtp", "file": None}, {"kind": "draft-eagle3", "file": "e.gguf"}], {"temperature": 0.7, "top_p": 0.9}, {"x": 1}, True, 22800, memo, lambda: None, now=["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"])
ok("it keeps the rest of the card, asks with the chat's own settings, and finds the better check", all(x[:2] == ["-c", "8192"] and "-np" in x for x in Q.ran) and Q.k["temperature"] == 0.7 and Q.k["top_p"] == 0.9 and "probabilistic" in r["args"] and r["best"]["code"] == 154.0 and r["was"]["code"] == 140.0, (r, Q.ran))
ok("what takes too much of the card is not taken", all("too little room" in (v.get("error") or "too little room") for k, v in memo.items() if " 7" in k), memo)
n = len(Q.ran); T.go(U, "Glimmer", cfg, [{"kind": "draft-mtp", "file": None}, {"kind": "draft-eagle3", "file": "e.gguf"}], {"temperature": 0.7, "top_p": 0.9}, {"x": 1}, True, 22800, memo, lambda: None, now=["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"]); ok("after a stop nothing is measured twice", len(Q.ran) == n)
r2 = T.go(U, "Glimmer", dict(cfg, args=["-c", "8192"] + r["args"]), [{"kind": "draft-mtp", "file": None}], {"temperature": 0.7}, {}, True, 22800, {}, lambda: None, now=r["args"]); ok("a card that is at its best stays as it is", r2.get("same") and r2["args"] == r["args"], r2)
ok("said in plain words", T.says({"think": 128.4, "code": 153.9}, {"think": 146.6, "code": 160.6}) == "thinking 128 -> 147, code 154 -> 161 tokens per second" and U.said[0].startswith("Glimmer: finding its fastest settings"), U.said[:2])

# a model of the list: tried, changed only when faster and right, and it can be undone; a new model gets its last part of measuring
import json, shutil, tempfile
D = tempfile.mkdtemp(prefix="updtest-tune-"); J = lambda *a: os.path.join(D, *a)
def put(p, t=b"x" * 1000): os.makedirs(os.path.dirname(J(p)), exist_ok=True); open(J(p), "wb").write(t); return J(p)
put("models/m/model.gguf"); put("models/m/helper/old-dflash.gguf"); S = {"finds": {}, "origin": {os.path.join("models", "m", "model.gguf"): {"repo": "Me/M-GGUF"}}}; W = {"busy": "", "wrong": "", "notes": [], "sets": [], "own": True}
CARD = {"id": "g", "label": "Glimmer", "kind": "llama-server", "server": {"build": "b1", "model": os.path.join("models", "m", "model.gguf"), "args": ["-c", "8192", "-np", "1"]}, "api": {"reasoning": True, "samplingParams": {"temperature": 0.7}}}
class V(U):
    MODELS = J("models"); HF = "http://x"; SOURCES = {}; st = staticmethod(lambda: S); save = staticmethod(lambda: None); rel = staticmethod(lambda p: os.path.relpath(p, D)); absp = staticmethod(lambda p: p if os.path.isabs(p) else J(p))
    cards = staticmethod(lambda: [CARD, dict(CARD, id="four", label="Four", server=dict(CARD["server"], args=["-np", "4"]))]); pc = staticmethod(lambda: {}); kind = staticmethod(lambda: "rocm"); bases = staticmethod(lambda d: set())
    @staticmethod
    def card_of(i): return next(c for c in V.cards() if c["id"] == i)
    @staticmethod
    def cfg_of(c): return dict(json.loads(json.dumps(c["server"])), nothink={"x": 1})
    @staticmethod
    def quiet():
        if W["busy"]: raise U.Wait(W["busy"])
    @staticmethod
    def sane(cfg, nt): W["checked"] = cfg["args"]; return W["wrong"]
    @staticmethod
    def set_card(c, **o): was = {k: c["server"].get(k) for k in o}; W["sets"].append(o); c["server"].update(o); return was
    @staticmethod
    def note(w, t, **k): W["notes"].append((w, t, k)); return 7
    @staticmethod
    def fetch(url, to, sha, size, what, asked=False): open(to, "wb").write(b"h" * 10); W["got"] = to; W["asked"] = asked
    @staticmethod
    def repo_info(r): return {}, {"MTP/eagle3-M-Q8_0.gguf": {"size": 200, "sha": "a" * 64}}
import maker; maker.find = lambda *a: ({"temperature": 0.6}, "file")
import struct, hw
def head(p, **facts):
    s = lambda x: struct.pack("<Q", len(x)) + x.encode(); return put(p, b"GGUF" + struct.pack("<IQQ", 3, 0, len(facts)) + b"".join(s(k) + (struct.pack("<I", 8) + s(v) if isinstance(v, str) else struct.pack("<II", 4, v)) for k, v in facts.items()))
ok("whether a model's own file can guess is read from its head", T.has_own(U, head("h/a.gguf", **{"general.architecture": "qwen4", "qwen4.nextn_predict_layers": 1})) and not T.has_own(U, head("h/b.gguf", **{"general.architecture": "qwen4", "qwen4.nextn_predict_layers": 0})) and not T.has_own(U, head("h/c.gguf", **{"general.architecture": "llama"})) and T.has_own(U, put("h/d.gguf", b"no")))
hw.vram_limit = lambda pc: 22800; T.has_own = lambda U_, p: W["own"]
t = lambda: S["tunes"]["g"]
W["busy"] = "another program is running a model on this PC"
try: T.of_card(V, "g"); ok("a busy card is waited for", False)
except U.Wait: ok("a busy card is waited for, and the page says why", t()["status"] == "waits" and T.row(V, CARD)["why"] == W["busy"] and not W["sets"] and T.due(V) == ["g"], t())
W["busy"] = ""; T.of_card(V, "g"); a = CARD["server"]["args"]
ok("faster and right: its card gets the new words, everything else in it stays", a[:4] == ["-c", "8192", "-np", "1"] and "draft-mtp" in a and "probabilistic" in a and W["checked"] == a and t()["status"] == "done" and t()["text"].startswith("Before and now: thinking 100 -> "), (a, t()))
ok("what changed can be undone", W["notes"][0][2]["kind"] == "card" and W["notes"][0][2]["cards"]["g"]["args"] == ["-c", "8192", "-np", "1"] and t()["n"] == 7, W["notes"])
ok("a helper that did not help is gone again, and nothing of the search is left in the notes", not os.path.exists(W["got"]) and os.path.exists(J("models/m/helper/old-dflash.gguf")) and not {"memo", "had", "helpers", "got"} & set(t()), t())
ok("the page says how fast it is", T.row(V, CARD)["speed"] == "thinking 154, code 154, text 154" and T.row(V, CARD)["can"] and not T.row(V, V.cards()[1])["can"], T.row(V, CARD))
n = len(W["sets"]); T.of_card(V, "g"); ok("tried again, it stays as it is", len(W["sets"]) == n and t()["text"].startswith("It is as fast as"), t())
CARD["server"]["args"] = ["-c", "8192", "-np", "1"]; W["wrong"] = "it misread a long prompt"; T.of_card(V, "g"); ok("faster but wrong: nothing is changed", CARD["server"]["args"] == ["-c", "8192", "-np", "1"] and len(W["sets"]) == n and "so nothing was changed" in t()["text"], t()); W["wrong"] = ""
try: T.of_card(V, "four"); ok("one for several at once is refused", False)
except U.Fail as e: ok("one for several at once is refused, in words", "several requests at once" in str(e), e)
CARD["server"]["args"] = ["-c", "8192", "-np", "1"]; h = os.path.join("models", "m", "helper", "old-dflash.gguf"); CARD["server"]["args"] += ["--spec-type", "draft-dflash", "-md", h, "-ngld", "99", "--spec-draft-n-max", "7"]; W["own"] = False; T.of_card(V, "g"); a = CARD["server"]["args"]
ok("the helper a card has is tried first, and kept by its short name", a[a.index("-md") + 1] == h and os.path.exists(J(h)), a)
W["got"] = ""; T.of_card(V, "g", False); ok("by itself nothing is fetched for a model of the list", W["got"] == "" and t()["status"] == "done", W)
S["finds"]["x"] = {"card": "g", "incard": True}; CARD["server"]["build"] = "b2"; ok("a model Vabrik set up is looked at again with a newer engine, one of the person's own is not", T.due(V) == ["g"] and not S["finds"].update(x={"card": "z", "incard": True}) and T.due(V) == [], T.due(V)); CARD["server"]["build"] = "b1"
f = S["finds"]["Me/New-GGUF"] = {"name": "New", "card": "new", "model": os.path.join("models", "m", "model.gguf")}; R = {"probe": {"reasoning": False}, "speed": {"final_args": ["-c", "4096", "--spec-type", "ngram-mod"], "rows": {"base": {"prefill_tps": 3000, "kept": True}}}}; W["own"] = True
left = T.of_new(V, "Me/New-GGUF", f, R, {"build": "b1", "model": J("models/m/model.gguf"), "args": ["-c", "4096", "-np", "1"]}, {}); g = R["speed"]["final_args"]
ok("a new model: the way found stands in its report, with how fast that is", g[:2] == ["-c", "4096"] and "ngram-mod" not in g and "draft-mtp" in g and R["speed"]["rows"]["tuned"]["python_tps"] == 154.0 and R["speed"]["rows"]["tuned"]["prefill_tps"] == 3000 and S["tunes"]["new"]["status"] == "done" and len(left) == 1 and f["helper"] == [], (R, left)); ok("one Vabrik tries on its own keeps to the limits of its downloads", W["asked"] is False); T.clear(V, left); ok("and its unused helper goes", not os.path.exists(left[0]))
shutil.rmtree(D, ignore_errors=True)
print("ALL PASS" if not bad else "%d FAILED" % bad); sys.exit(bool(bad))
