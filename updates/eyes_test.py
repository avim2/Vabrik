"""Self-test of eyes.py (the picture parts of models) against a fake Hugging Face on 127.0.0.1 and a fake model lab. Touches nothing real; takes seconds."""
import base64, hashlib, http.server, json, os, re, shutil, struct, subprocess, sys, tempfile, threading, time, urllib.parse, zlib
HERE = os.path.dirname(os.path.abspath(__file__)); R = tempfile.mkdtemp(prefix="eyestest-"); J = lambda *a: os.path.join(R, *a); bad = []; n = [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:500]))
    if not c: bad.append(name)
def put(p, t):
    os.makedirs(os.path.dirname(J(p)), exist_ok=True); open(J(p), "wb").write(t if isinstance(t, bytes) else t.encode())
sha = lambda b: hashlib.sha256(b).hexdigest()
MODEL, OWN = b"tokenizer.chat_template" + os.urandom(4000), b"tokenizer.chat_template" + os.urandom(3000); EYE, BIG = os.urandom(9000), os.urandom(12000)
W = {"hits": [], "wrong": False}
def repo(i, files, **k): return dict({"id": i, "tags": ["gguf", "license:apache-2.0", "base_model:orig/" + i.split("/")[1]], "gguf": {"total": 0, "context_length": 131072}, "siblings": [{"rfilename": f, "size": len(b), "lfs": {"sha256": sha(b), "size": len(b)}} for f, b in files]}, **k)
SITE = {"Trusted/Look-30B-GGUF": [("Look-30B-Q4.gguf", MODEL), ("mmproj-Look-30B-BF16.gguf", EYE), ("mmproj-Look-30B-F32.gguf", BIG)], "Trusted/Own-GGUF": [("own-Q4.gguf", OWN), ("mmproj-own-BF16.gguf", EYE)],
        "Stranger/Odd-GGUF": [("odd-Q4.gguf", OWN), ("mmproj-odd.gguf", EYE)], "Trusted/Text-GGUF": [("text-Q4.gguf", OWN)]}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self):
        u = urllib.parse.unquote(self.path.split("?")[0]); W["hits"].append(u); code, b = 404, b""
        if u == "/api/models": code, b = 200, json.dumps([repo("Trusted/Look-30B-GGUF", SITE["Trusted/Look-30B-GGUF"], createdAt=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - 5 * 86400)), likes=50, trendingScore=40)]).encode()
        elif u.startswith("/api/models/") and u[12:] in SITE: code, b = 200, json.dumps(repo(u[12:], SITE[u[12:]])).encode()
        elif "/resolve/main/" in u:
            i, f = u[1:].split("/resolve/main/"); b = dict(SITE.get(i, [])).get(f, b""); code = 206 if b else 404
            if W["wrong"] and "mmproj" in f: b = b[::-1]
            m = re.match(r"bytes=(\d+)-(\d+)", self.headers.get("Range") or ""); b = b[int(m.group(1)):int(m.group(2)) + 1] if m else b
        self.send_response(code); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start(); B = "http://127.0.0.1:%d" % srv.server_port

put("llmroot.py", ""); [put(r"rocm-10.0\bin\%s.dll" % x, "x") for x in ("hipblas", "rocblas", "rocsolver", "libhipblaslt", "origami")]; [put(r"rocm-10.0\bin\rocblas\library\TensileLibrary_lazy_gfx110%d.dat" % x, "x") for x in range(4)]; put(r"llama.cpp-rocm-b100\llama-server.exe", "b100"); put(r"lab\lcb\lcb.py", "")
put("pc.json", json.dumps({"cards": [{"name": "AMD Radeon RX 7900 XTX", "vendor": "amd", "gb": 24.0, "driver": "1"}], "ramGb": 64, "ramFreeGb": 50, "cpu": "x", "cores": 8, "threads": 16, "arch": "AMD64", "drive": "D:", "diskFreeGb": 300}))
# the lab: a "model" that reads the test picture from its bytes when it has a picture part, and says it sees nothing when it has none
put(r"lab\qlab.py", '''import base64, json, os, struct, sys, zlib
sys.path.insert(0, %r); import eyes
HERE = os.path.dirname(os.path.abspath(__file__)); MODE = lambda: json.load(open(os.path.join(HERE, "mode.json"))); C = {}
def vram_mib(): return (900, 0)
def long_prompt(): return "x" * 4000 + "\\n\\nReply with"
def sight(a): return "--mmproj" in a and os.path.exists(os.path.join(os.path.dirname(HERE), a[a.index("--mmproj") + 1])) and not (MODE().get("blind") == "card" and "--no-mmproj-offload" not in a) and MODE().get("blind") != "all"
def start(name, c): C.clear(); C.update(c); open(os.path.join(HERE, "ran.jsonl"), "a").write(json.dumps([name, c["args"]]) + "\\n"); return 1, 1
def stop(p): pass
def chat(t, m, **k):
    if not isinstance(t, list): return {"out": "PELICAN-42 GRANITE-17 MARIGOLD-88" if "code word" in t else t.split("\\n")[1]}
    if not sight(C["args"]): return {"out": "I cannot see a picture, 1234 red blue"}
    b = base64.b64decode(t[0]["image_url"]["url"].split(",")[1]); raw = zlib.decompress(b[41:41 + struct.unpack(">I", b[33:37])[0]])
    at = lambda x, y: tuple(raw[y * 1921 + 1 + 3 * x:][:3]); name = {v: n for n, v in eyes.INK.items()}; back = {v: d for d, v in eyes.FONT.items()}
    digit = lambda n: "".join("%%02x" %% sum(1 << (4 - k) for k in range(5) if at(110 + n * 110 + k * 16 + 5, 250 + r * 16 + 5) == (0, 0, 0)) for r in range(7))
    return {"out": "**%%s**, %%s, %%s." %% ("".join(back[digit(n)] for n in range(4)), name[at(100, 100)].title(), name[at(490, 120)])}
def speed(name, c):
    v = 40 if MODE().get("full") and "--mmproj" in c["args"] and "--no-mmproj-offload" not in c["args"] else 100
    return {"prose_tps": v, "python_tps": v, "edit_tps": v, "prefill_tps": 1000, "vram_mib": 1, "vram_other_mib": 1, "ram_ws_mib": 1}
''' % HERE)
# the measuring program: 128K of text fits, 32K beside a picture part on a card that is "tight"
put(r"lab\calibrate\calibrate.py", '''import json, os, sys
a = sys.argv; H = os.path.dirname(os.path.abspath(__file__)); M = json.load(open(os.path.join(os.path.dirname(H), "mode.json"))); d = os.path.join(H, a[a.index("--id") + 1]); os.makedirs(d, exist_ok=True); p = os.path.join(d, "report.json"); ph = a[a.index("--phases") + 1]
open(os.path.join(H, "ran.txt"), "a").write(ph + " " + " ".join(x for x in a if "mmproj" in x) + "\\n"); eye = a[a.index("--mmproj") + 1] if "--mmproj" in a else ""
if M.get("dies") and eye: print("the server did not start"); sys.exit(1)
R = json.load(open(p)) if os.path.exists(p) else {"probe": {"caps": {}, "tools_usable": True, "nothink": {}, "n_ctx_train": 131072}, "speed": {"final_args": ["-c", "1"], "env": {}}}
if ph == "fit": R["fit"] = {"chosen": {"ctx": 32768 if M.get("tight") and eye and ("--mmproj-cpu" not in a or M["tight"] == "always") else 131072}}
json.dump(R, open(p, "w")); base = (["--mmproj", eye] + (["--no-mmproj-offload"] if "--mmproj-cpu" in a else [])) if eye else []
json.dump({"id": a[a.index("--id") + 1], "label": "x", "server": {"build": a[a.index("--build") + 1], "model": a[1], "args": base + ["-c", "1"], "env": {}}, "measured": {}}, open(os.path.join(d, "card.json"), "w")); print("ok")
''')
def mode(**k): put(r"lab\mode.json", json.dumps(k))
def sett(**k): put(r"st\settings.json", json.dumps(dict({"publishers": ["Trusted"], "keepFreeGb": 1}, **k)))
os.environ.update(OD_LLM=R, UPD_TEST="1", UPD_STATE=J("st"), UPD_CARDS=J("app", "cards"), UPD_HF=B, UPD_GH=B, UPD_NPM=B, UPD_IMAGE="no-such-server.exe", OD_FAKE_PC=J("pc.json")); os.environ.pop("UPD_MODELS", None)
mode(); sett(); sys.path.insert(0, HERE); import eyes, updates as U
say = []; U.say = lambda ev, **k: say.append(dict(k, ev=ev))
def cj(i): return json.load(open(J("app", "cards", i + ".json")))
def card(i, model, args=()): put(r"app\cards\%s.json" % i, json.dumps({"id": i, "label": i.title(), "server": {"build": "llama.cpp-rocm-b100", "model": model, "args": ["-c", "1"] + list(args), "env": {}}, "api": {}, "keep": 7}))
def fails(f, *a):
    try: f(*a); return ""
    except (U.Fail, U.Wait) as x: return str(x)
def find(i, **k):
    d, files = U.repo_info(i); f = next(x for x in files if "mmproj" not in x); shutil.rmtree(J("lab", "calibrate", U.slug("try-" + i.split("/")[1])), ignore_errors=True)
    U.st()["finds"][i] = dict({"id": i, "name": i.split("/")[1], "maker": i.split("/")[0], "status": "found", "how": "card", "size": files[f]["size"], "parts": [dict(files[f], path=f)], "bases": [], "eyes": eyes.choose(files, f)}, **k); return U.st()["finds"][i]
def ran(p="ran.txt"):
    f = J("lab", "calibrate", p); t = open(f).read() if os.path.exists(f) else ""
    if t: os.remove(f)
    return t
try:
    # ---- which file
    F = lambda **k: {a.replace("__", "-").replace("_gguf", ".gguf"): {"size": int(v * eyes.GB), "sha": a} for a, v in k.items()}
    c = lambda m, **k: (eyes.choose(F(**k), m) or {}).get("size", 0) / eyes.GB
    ok("choice: the finest part up to 1 GB", c("m.gguf", mmproj__BF16_gguf=.9, mmproj__F32_gguf=1.8, mmproj__Q8_0_gguf=.5, m_gguf=9) == .9)
    ok("choice: above that the smallest, and never 32-bit when there is another", c("m.gguf", mmproj__BF16_gguf=3.8, mmproj__Q8_0_gguf=2.0) == 2.0 and c("m.gguf", mmproj__BF16_gguf=.9, mmproj__F32_gguf=.95) == .9 and c("m.gguf", mmproj__F32_gguf=.9) == .9)
    two = dict(mmproj__Star__8B__BF16_gguf=.4, mmproj__Star__30B__BF16_gguf=.9)
    ok("choice: a place with several models: only the one that belongs to it", c("Star-30B-Q4_K_M.gguf", **two) == .9 and c("Star-8B-Q4_K_M.gguf", **two) == .4 and eyes.choose(F(**two), "Moon-4B-Q4.gguf") is None)
    ok("choice: none where there is none", eyes.choose(F(m_gguf=9), "m.gguf") is None)
    # ---- the test picture
    P = [eyes.picture() for _ in range(12)]; ok("test picture: a new number and new colours each time", len({p[1] for p in P}) > 9 and all(p[0][:8] == b"\x89PNG\r\n\x1a\n" and p[2] != p[3] for p in P))
    ok("test picture: right only with the number and both colours in order", eyes.right("4711 red blue", "4711", "red", "blue") and eyes.right("**4 7 1 1**, Red, Blue.", "4711", "red", "blue") and not any(eyes.right(t, "4711", "red", "blue") for t in ("4711 blue red", "4712 red blue", "red blue", "")))

    # ---- a new model
    i = "Trusted/Look-30B-GGUF"
    U.st()["finds"].clear(); U.check_new(); a = U.st()["finds"][i].get("eyes"); U.st()["finds"].clear(); sett(pictures=False); U.check_new(); b = U.st()["finds"][i].get("eyes", 0); sett()
    ok("a new model that is found is listed with its picture part, and with the setting off without it", a and a["path"] == "mmproj-Look-30B-BF16.gguf" and b is None, (a, b))
    f = find(i); U.get_model(i); e = f["eyes"]
    ok("new model: its picture part comes with it, into the same folder", f["status"] == "downloaded" and open(U.absp(e["file"]), "rb").read() == EYE and os.path.dirname(e["file"]) == f["dir"], f)
    U.trial_model(i, full=False); U.add_model(i); k = cj(f["card"])["server"]["args"]
    ok("new model: measured and added with it, by a path inside the main folder", k[:2] == ["--mmproj", e["file"]] and "--no-mmproj-offload" not in k and ran().count("--mmproj") >= 3, (k, f))
    ok("a card that has it counts as seeing", eyes.has(cj(f["card"])) and not eyes.has({"server": {"args": ["-c", "1"]}}) and eyes.has({"server": {"mmproj": "x.gguf"}}))
    def again(**m): os.remove(J("app", "cards", f["card"] + ".json")) if os.path.exists(J("app", "cards", f["card"] + ".json")) else None; mode(**m); ran(); g = find(i, dir=f["dir"], model=f["model"]); U.get_model(i); U.trial_model(i, full=False); U.add_model(i); return g, cj(g["card"])["server"]["args"]
    g, k = again(tight=True); ok("no room beside it: the picture part goes to the processor and the text keeps its room", "--no-mmproj-offload" in k and g["ctx"] == 131072 and g["eyes"]["cpu"], (k, g))
    g, k = again(tight="always"); ok("where that gives no more room, it stays on the card", "--no-mmproj-offload" not in k and "--mmproj" in k and g["ctx"] == 32768, (k, g))
    g, k = again(blind="card"); ok("wrong sight on the graphics card: the processor is tried", "--no-mmproj-offload" in k, (k, g))
    g, k = again(blind="all"); ok("a part that does not see is not used; the model is, and says why", "--mmproj" not in k and g["status"] == "added" and "test picture" in g["eyes"]["why"], (k, g))
    g, k = again(dies=True); ok("a model that does not start with it starts without it", "--mmproj" not in k and g["status"] == "added" and "not used" in g["eyes"]["why"], (k, g)); mode()
    W["wrong"] = True; shutil.rmtree(U.absp(f["dir"])); os.remove(J("app", "cards", f["card"] + ".json")); g = find(i); U.get_model(i)
    ok("a wrong checksum: the part is thrown away, the model stays", g["status"] == "downloaded" and g["eyes"]["off"] and "checksum" in g["eyes"]["why"] and not any(eyes.is_part(x) for x in os.listdir(U.absp(g["dir"]))), g); W["wrong"] = False

    # ---- models that are already here
    U.st()["finds"].clear(); own = r"models\own\own-Q4.gguf"; put(own, OWN); U.SOURCES.update({"own": "Trusted/Own-GGUF", "odd": "Stranger/Odd-GGUF", "text": "Trusted/Text-GGUF"}); card("a", own); card("b", own, ["-np", "4"]); put(r"models\text\text-Q4.gguf", OWN); card("t", r"models\text\text-Q4.gguf"); U.check_mine(); m = U.st()["mine"][own]
    ok("a model in use without it: offered for each of its cards", m["eyes"]["status"] == "available" and m["eyes"]["cards"] == ["a", "b"], m); ok("and one whose publisher has none says so", U.st()["mine"][r"models\text\text-Q4.gguf"]["eyes"] == {"status": "none"})
    sett(pictures=False); U.step(["download"]); ok("setting off: not fetched by itself", m["eyes"]["status"] == "available"); sett(monthlyGb=0); U.st()["ledger"].append({"at": int(time.time() * 1000), "bytes": 1, "what": "x"}); U.st()["hold"] = {}; U.step(["download"]); ok("the monthly limit holds", m["eyes"]["status"] == "available", m)
    sett(); U.st()["hold"] = {}; U.step(["download"]); ok("setting on: fetched by itself, beside the model", m["eyes"]["status"] == "downloaded" and os.path.exists(J("models", "own", "mmproj-own-BF16.gguf")), m)
    mode(blind="all"); U.step(["trial"]); ok("does not see: no card changes, and the page says why", m["eyes"]["status"] == "failed" and "test picture" in m["eyes"]["why"] and "--mmproj" not in cj("a")["server"]["args"], m["eyes"])
    n0 = len(W["hits"]); U.check_mine(); m = U.st()["mine"][own]; U.st()["hold"] = {}; U.step(["download", "trial"]); ok("what failed is not tried again by itself", m["eyes"]["status"] == "failed", m["eyes"])
    mode(full=True); m["eyes"]["result"] = {}; U.act("trial", ["eyes:" + own]); k = cj("a")["server"]["args"]; ok("a full card: slower with it, so the processor takes it", k == ["-c", "1", "--mmproj", r"models\own\mmproj-own-BF16.gguf", "--no-mmproj-offload"] and "processor" in m["eyes"]["why"], (k, m["eyes"]))
    ok("nothing else in the card changes, and every card of the model gets it", cj("a")["keep"] == 7 and "--mmproj" in cj("b")["server"]["args"] and cj("b")["server"]["args"][:4] == ["-c", "1", "-np", "4"])
    h = [x for x in U.st()["history"] if x.get("kind") == "card"][-1]; U.rollback(h["n"]); ok("undo takes it off again", "--mmproj" not in cj("a")["server"]["args"] and "--mmproj" not in cj("b")["server"]["args"], cj("a"))
    U.check_mine(); m = U.st()["mine"][own]; U.st()["hold"] = {}; U.step(["download", "trial"]); ok("and it is not put back by itself", m["eyes"]["status"] == "ignored" and "--mmproj" not in cj("a")["server"]["args"], m["eyes"])
    mode(); U.act("download", ["eyes:" + own]); U.act("trial", ["eyes:" + own]); U.check_mine(); ok("the owner can have it back", "--mmproj" in cj("a")["server"]["args"] and "--no-mmproj-offload" not in cj("a")["server"]["args"] and U.st()["mine"][own]["eyes"]["status"] == "have", U.st()["mine"][own])
    odd = r"models\odd\odd-Q4.gguf"; put(odd, OWN); card("o", odd); U.check_mine(); m = U.st()["mine"][odd]; U.st()["hold"] = {}; U.step(["download"]); ok("a publisher that is not on the list: only on the owner's word", m["eyes"]["status"] == "available", m)
    n0 = len(W["hits"]); U.act("download", ["eyes:" + odd]); ok("the same file is not fetched twice: another model's is used", m["eyes"]["file"] == r"models\own\mmproj-own-BF16.gguf" and not any("resolve" in x for x in W["hits"][n0:]), (m, W["hits"][n0:]))
    was = SITE["Trusted/Text-GGUF"]; SITE["Trusted/Text-GGUF"] = [("text-Q4-v2.gguf", MODEL), ("mmproj-text-BF16.gguf", BIG)]; tk = r"models\text\text-Q4.gguf"; U.st()["mine"].pop(tk); U.check_mine(); m = U.st()["mine"][tk]; U.st()["hold"] = {}; U.step(["download"])
    ok("a model file its publisher has replaced since: offered with the reason, never by itself", m["eyes"]["status"] == "available" and "only when you ask" in m["eyes"]["why"], m); U.act("download", ["eyes:" + tk]); U.act("trial", ["eyes:" + tk])
    ok("and on the owner's word it is fetched and tested like any other", "--mmproj" in cj("t")["server"]["args"] and m["eyes"]["status"] == "have", (m, cj("t"))); SITE["Trusted/Text-GGUF"] = was; U.check_mine()
    # ---- deleting
    g = find(i); U.get_model(i); ok("a new model shares a part that is here too", not g["eyes"].get("ours") and g["eyes"]["file"].startswith(r"models\own"), g["eyes"]); U.drop(i); ok("deleting it leaves what is not its own", os.path.exists(J("models", "own", "mmproj-own-BF16.gguf")) and not os.path.exists(U.absp(f["dir"])))
    os.rename(J("models", "own", "mmproj-own-BF16.gguf"), J("x.bin")); g = find(i); U.get_model(i); p = U.absp(g["eyes"]["file"]); card("c", own, ["--mmproj", g["eyes"]["file"]]); U.drop(i); ok("a part that another model looks through stays", os.path.exists(p))
    os.remove(J("app", "cards", "c.json")); os.remove(p); g = find(i); U.get_model(i); p = U.absp(g["eyes"]["file"]); U.drop(i); ok("and one that nobody uses goes with its model", not os.path.exists(p) and "file" not in g["eyes"])
    ok("a name that is no model is refused", "nothing by that name" in fails(U.act, "download", ["eyes:nothing"]) and "no picture part" in fails(U.act, "download", ["eyes:" + r"models\text\text-Q4.gguf"]))
    ok("nothing asked for a page outside the fake site", all(x.startswith("/") for x in W["hits"]))
finally:
    srv.shutdown(); shutil.rmtree(R, ignore_errors=True)
print("%s (%d checks)" % ("ALL PASS" if not bad else "FAILED: " + "; ".join(bad), n[0])); sys.exit(bool(bad))
