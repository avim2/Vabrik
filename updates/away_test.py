"""Self-test of away.py (taking a model off this PC) through updates.py: small made-up files in a folder of its own. Touches nothing real, asks no address."""
import json, os, shutil, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__)); R = tempfile.mkdtemp(prefix="updtest-away-"); J = lambda *a: os.path.join(R, *a); bad = []; n = [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:700]))
    if not c: bad.append(name)
def put(p, t):
    p = J(*p.split("\\")); os.makedirs(os.path.dirname(p), exist_ok=True); open(p, "wb").write(t if isinstance(t, bytes) else t.encode())
NO = "http://127.0.0.1:9"        # (nobody is there: whoever asks an address fails)
env = dict(os.environ, OD_LLM=R, UPD_TEST="1", UPD_STATE=J("st"), UPD_GH=NO, UPD_HF=NO, UPD_NPM=NO, UPD_IMAGE="no-such-server.exe", UPD_LINE='{"online": true, "metered": false}'); [env.pop(k, None) for k in ("UPD_CARDS", "UPD_MODELS")]
os.makedirs(J("app", "cards")); os.makedirs(J("st")); put("st\\state.json", "{}")
def run(*a):
    p = subprocess.run([sys.executable, os.path.join(HERE, "updates.py"), *a], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=120); run.err = p.stderr; run.ev = [json.loads(l) for l in p.stdout.splitlines()]; return run.ev[0] if a[0] == "view" else p.returncode
def V(): return run("view")
def edit_state(f):
    s = json.load(open(J("st", "state.json"), encoding="utf-8")); f(s); json.dump(s, open(J("st", "state.json"), "w", encoding="utf-8"))
try:
    # taking a model off this PC (away.py): only what no other model needs, only below the models folder, only by its own key
    gg = lambda p, n: put(p, "GGUF" + "x" * (n - 4)); L = lambda: {r["names"][0]: r for r in V()["local"]}; there = lambda: sorted(os.path.relpath(os.path.join(d, x), J("models")).replace("\\", "/") for d, _, l in os.walk(J("models")) for x in l) if os.path.isdir(J("models")) else []
    def model(i, label, main, args=(), **k): put(r"app\cards\%s.json" % i, json.dumps(dict({"id": i, "label": label, "kind": "llama-server", "server": dict({"build": "b", "model": main, "args": list(args)}, **k.pop("server", {}))}, **k)))
    gg(r"models\swift\swift-00001-of-00002.gguf", 5000); gg(r"models\swift\swift-00002-of-00002.gguf", 3000); put(r"models\swift\LICENSE", "free"); put(r"models\swift\SHA256SUMS", "x"); gg(r"models\ista\ista.gguf", 4000); gg(r"models\ista\tables.gguf", 9000); gg(r"models\ista\mmproj-ista.gguf", 700)
    gg(r"models\glim\glim.gguf", 6000); gg(r"models\glim\dflash-glim.gguf", 800); put(r"models\glim\my notes.txt", "mine"); gg(r"models\left\left-over.gguf", 2500); gg(r"models\pic\canvas.gguf", 1000); gg(r"models\picture-parts\vae\v.safetensors", 300); outside = J("elsewhere", "own.gguf"); os.makedirs(J("elsewhere")); open(outside, "w").write("GGUF" + "y" * 1996)
    both = ["--ple", r"models\ista\tables.gguf", "--mmproj", r"models\ista\mmproj-ista.gguf"]; model("s1", "Swift, one", r"models\swift\swift-00001-of-00002.gguf", both); model("s4", "Swift, four", r"models\swift\swift-00001-of-00002.gguf", both); model("i1", "ISTA", r"models\ista\ista.gguf", both)
    model("g1", "Glim", r"models\glim\glim.gguf", ["-md", J("models", "glim", "dflash-glim.gguf")]); model("p1", "Canvas", r"models\pic\canvas.gguf", kind="picture-server", server={"parts": {"vae": r"models\picture-parts\vae\v.safetensors"}}); model("o1", "Own", outside)
    l = L(); ok("away: each model once, with all that goes with it, and what it shares apart", len(l) == 6 and (l["Swift, one"]["size"], l["Swift, one"]["shared"], l["Swift, one"]["cards"]) == (8000, 9700, ["s1", "s4"]) and l["Glim"]["size"] == 6800 and l["Canvas"]["size"] == 1300 and l["Canvas"]["makes"] == "pictures" and l["Own"]["stays"] and V()["diskGb"] > 0, l)
    ok("away: a file that only helps a model is not called unused; one that nobody names is", l["left-over"].get("loose") and l["left-over"]["size"] == 2500 and "tables" not in l and "dflash-glim" not in l, l); k = {n: r["key"] for n, r in l.items()}
    ok("away: no place is a key, and nothing goes by a name or a place", run("away", r"models\glim\glim.gguf") == 1 and run("away", "Glim") == 1 and run("away", "") == 1 and run("away", "../ista") == 1 and len(there()) == 13, there())
    ok("away: a model goes with all its pieces and entries, a licence alone does not keep the folder, and what another model needs stays", run("away", k["Swift, one"]) == 0 and not [x for x in there() if x.startswith("swift")] and not os.path.exists(J("models", "swift")) and not os.path.exists(J("app", "cards", "s1.json")) and not os.path.exists(J("app", "cards", "s4.json")) and {"ista/tables.gguf", "ista/mmproj-ista.gguf", "ista/ista.gguf"} <= set(there()) and "was deleted" in V()["history"][-1]["text"], (there(), run.ev[-2:], run.err))
    ok("away: pressing it twice does nothing more", run("away", k["Swift, one"]) == 1 and "not here any more" in str(run.ev[-1:]), run.ev[-1:])
    ok("away: the last one that needs a shared part takes it along", L()["ISTA"]["size"] == 13700 and run("away", k["ISTA"]) == 0 and not [x for x in there() if x.startswith("ista")], there())
    ok("away: the owner's own words beside a model stay", run("away", k["Glim"]) == 0 and [x for x in there() if x.startswith("glim")] == ["glim/my notes.txt"], there())
    ok("away: a file elsewhere on the PC stays where it is, only its entry goes", run("away", k["Own"]) == 0 and os.path.getsize(outside) == 2000 and not os.path.exists(J("app", "cards", "o1.json")) and "stays where it is" in V()["history"][-1]["text"], V()["history"][-1:])
    ok("away: one that makes pictures goes with its parts", run("away", k["Canvas"]) == 0 and not [x for x in there() if x.startswith("pic")], there()); ok("away: and an unused file by itself", run("away", k["left-over"]) == 0 and there() == ["glim/my notes.txt"] and not V()["local"], there())
    if os.name == "nt":
        # a folder of the models folder that is really somewhere else, and a file that an engine has open
        os.makedirs(J("far")); open(J("far", "far.gguf"), "w").write("GGUF" + "z" * 996); subprocess.run(["cmd", "/c", "mklink", "/J", J("models", "link"), J("far")], capture_output=True); model("f1", "Far", r"models\link\far.gguf")
        ok("away: through a link nothing outside is deleted", L()["Far"]["stays"] and run("away", L()["Far"]["key"]) == 0 and os.path.getsize(J("far", "far.gguf")) == 1000, L()); os.rmdir(J("models", "link"))
        gg(r"models\busy\busy.gguf", 900); model("b1", "Busy", r"models\busy\busy.gguf"); q = L()["Busy"]["key"]
        with open(J("models", "busy", "busy.gguf"), "rb"): ok("away: one that is in use is left whole, with its entry", run("away", q) == 1 and "in use right now" in str(run.ev[-1:]) and os.path.exists(J("app", "cards", "b1.json")) and "Busy" in L(), run.ev[-1:])
        ok("away: and goes once it is free", run("away", q) == 0 and not os.path.exists(J("models", "busy")), there())
    # the files of a page: which of them are here already
    gg(r"models\good-comet\comet-q4.gguf", 1500); gg(r"models\mine\comet-q5.gguf", 1800); gg(r"models\mine\comet-q3.gguf", 1200); model("c3", "Comet", r"models\mine\comet-q3.gguf")
    b = lambda n, z, best=False, how="card": {"name": n, "file": n, "size": z, "how": how, "best": best, "note": "", "parts": [{"path": n, "size": z, "sha": "0" * 64}]}
    edit_state(lambda s: s.update(own={"look": {"id": "Good/Comet-GGUF", "maker": "Good", "name": "Comet", "kind": "text", "builds": [b("comet-f16.gguf", 9000, how=None), b("comet-q5.gguf", 1800), b("comet-q4.gguf", 1500, True), b("comet-q3.gguf", 1200), b("comet-q2.gguf", 1000)]}}))
    bs = V()["own"]["look"]["builds"]; ok("own: the best file stands first and what does not fit last; each says whether it is here or in the list already", [(x["file"][6:-5], x.get("have")) for x in bs] == [("q4", "here"), ("q5", "here"), ("q3", "list"), ("q2", None), ("f16", None)] and bs[1]["at"].endswith("comet-q5.gguf") and not bs[0].get("at"), bs)
    ok("own: one that is in the list already is not set up again", run("own-take", "comet-q3.gguf") == 1 and "in your list already" in str(run.ev[-1:]), run.ev[-1:])
finally: shutil.rmtree(R, ignore_errors=True)
print("%s (%d checks)" % ("ALL PASS" if not bad else "FAILED: " + "; ".join(bad), n[0])); sys.exit(bool(bad))
