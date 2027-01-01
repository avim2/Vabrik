"""stands in for updates\\updates.py in Vabrik's own tests: the same words on stdout, no network, no downloads, no model"""
import json, os, subprocess, sys, threading, time
STATE = os.environ["UPD_STATE"]; P = os.path.join(STATE, "fake.json"); NOW = int(time.time() * 1000)
GB = 10 ** 9
def find(i, name, st, **k): return dict({"id": i, "name": name, "maker": i.split("/")[0], "status": st, "how": "card", "size": 16 * GB, "params": 35 * GB, "url": "https://huggingface.co/" + i, "why": "", "trusted": True}, **k)
def eng(i, label, build, name): return {"id": i, "label": label, "build": build, "name": name, "here": True, "picked": False, "try": None}
FIX = {"small": {"have": False, "can": True, "why": ""}, "checked": {}, "errors": {}, "waits": {}, "freeGb": 112, "diskGb": 931, "monthGb": 44.2, "scores": {}, "ledger": [], "ignored": [],
       "engine": {"current": "b100", "status": "available", "latest": {"tag": "b200", "here": True}, "why": ""},
       "clis": {"claude": {"name": "Claude Code", "current": "2.1.353", "latest": "2.1.353", "status": "current", "why": ""}, "pi": {"name": "Pi", "current": "1.10.0", "latest": "1.11.0", "status": "waiting", "why": "In use now; it is replaced when nothing uses it."},
                "codex": {"name": "Codex", "current": "", "latest": "0.180.0", "status": "absent", "why": "Not on this PC. It is put here only when you press Install."},
                "agy": {"name": "Antigravity (Gemini)", "current": "1.6.2", "latest": "", "status": "reported", "why": "Updates itself through its own installer."}},
       "mine": {"models\\one\\one-Q4.gguf": {"cards": ["fake-a"], "status": "current", "why": "", "eyes": {"status": "available", "path": "mmproj-one.gguf", "size": 900000000, "sha": "0" * 64, "cards": ["fake-a"]}}, "models\\two\\two-IQ3.gguf": {"cards": [], "status": "downloaded", "why": "A newer upload is on the disk."}},
       "local": [{"key": "aaaa000011112222", "file": "models\\one\\one-Q4.gguf", "cards": ["fake-a"], "names": ["Glimmer 1.5", "Glimmer 1.5, four sessions"], "makes": "", "size": 15686273440, "shared": 1664293760, "stays": False, "there": True},
                 {"key": "bbbb000011112222", "file": "models\\three\\three.gguf", "cards": ["fake-endpoint"], "names": ["Fake model"], "makes": "", "size": 5 * GB, "shared": 0, "stays": False, "there": True},
                 {"key": "cccc000011112222", "file": "models\\old\\old-ngram.gguf", "cards": [], "names": ["old-ngram"], "makes": "", "size": 21760487616, "shared": 0, "stays": False, "there": True, "loose": True}],
       "sets": [{"id": "fake-a", "label": "Glimmer 1.5", "by": "usual", "says": "temperature 1, top p 0.95, top k 20, min p 0", "maker": "temperature 0.6, top p 0.95, top k 64, min p 0", "offer": True, "research": False, "speed": {"can": True, "status": "", "why": "", "text": "", "speed": ""}, "values": {"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}},
                {"id": "fake-endpoint", "label": "Fake model", "by": "usual", "says": "temperature 1, top p 0.95, top k 20, min p 0", "maker": "", "offer": False, "research": True, "values": {"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}}],
       "engines": {"scanned": True, "none": ["Processor only"], "options": [{"build": "llama.cpp-cuda-b100", "name": "NVIDIA CUDA, b100"}, {"build": "llama.cpp-cuda-b90", "name": "NVIDIA CUDA, b90"}, {"build": "llama.cpp-vulkan-b200", "name": "Vulkan, b200"}],
                   "cards": [eng("one", "Glimmer 1.5", "llama.cpp-cuda-b100", "NVIDIA CUDA, b100"), eng("two", "Qwen4", "llama.cpp-cuda-b100", "NVIDIA CUDA, b100")]},
       "newModels": [{"provider": "claude", "id": "claude-opus-9-1", "label": "Claude Opus 9.1", "status": "offered"}, {"provider": "claude", "id": "claude-opus-5-6", "label": "Claude Opus 5.6", "status": "offered"}],
       "finds": [find("Maker/Star-30B-GGUF", "Star-30B", "found"), find("Maker/Sun-95B-GGUF", "Sun-95B", "tested", how="split", size=44 * GB, dir="models\\sun", model="models\\sun\\a.gguf", suite={"passed": 33, "n": 40, "secs": 140}, measured={"python_tps": 61.5}, verdict="About as good as your best (Glimmer, 31 right) and faster."),
                 find("Maker/Moon-8B-GGUF", "Moon-8B", "failed", why="Wrong checksum: thrown away.", size=8 * GB), find("Other/Rock-GGUF", "Rock", "listed", why="From a publisher that is not on your list."), find("Maker/Huge-GGUF", "Huge", "no-fit", why="Too big for this PC.", size=300 * GB)],
       "history": [{"n": 1, "at": NOW - 86400000, "what": "engine", "text": "Engine b90 to b100 for 2 models.", "kind": "card"}, {"n": 2, "at": NOW - 3600000, "what": "failed", "text": "Moon-8B: wrong checksum."}]}
def again(f):
    # (Windows refuses to replace a file while the app reads it, and the other way round: the real tool tries again too)
    for i in range(40):
        try: return f()
        except PermissionError: time.sleep(0.05)
    return f()
def rd():
    try: return again(lambda: json.load(open(P, encoding="utf-8")))
    except (OSError, ValueError): return FIX
def wr(v):
    for p in [P] + ([os.path.join(STATE, "state.json")] if "setup" in v or "library" in v or "gamekit" in v or "voices" in v else []):         # (the app reads a setup's state from the real tool's own file)
        with open(p + ".t", "w", encoding="utf-8") as f: f.write(json.dumps(v))
        again(lambda: os.replace(p + ".t", p))
def say(ev, **k): print(json.dumps(dict(k, ev=ev)), flush=True)
def note(l): open(os.path.join(STATE, "fake-log.jsonl"), "a", encoding="utf-8").write(json.dumps(l) + "\n")
a = sys.argv[1:]
if a[0] == "view": print(json.dumps(rd())); sys.exit(0)
note({"args": a, "watch": os.environ.get("UPD_WATCH"), "cards": os.environ.get("UPD_CARDS"), "keys": [k for k in os.environ if "TOKEN" in k.upper() or "KEY" in k.upper()]})
v = rd(); x = a[1] if len(a) > 1 else ""
if a[0] == "settings":
    # one short answer, and nothing else goes on (updates\\maker.py)
    r = next((s for s in v["sets"] if s["id"] == x), None); w = a[2] if len(a) > 2 else ""; n = {k: float(z) for k, z in (q.split("=", 1) for q in a[3:])}
    bad = "there is no chat model by that name in your list" if not r else "its maker names no settings, neither in its file nor on its page" if w == "maker" and not r["maker"] else "temperature goes from 0 to 2" if n.get("temperature", 0) > 2 else ""
    if bad: print(json.dumps({"error": bad})); sys.exit(0)
    new = {"maker": {"temperature": 0.6, "top_p": 0.95, "top_k": 64, "min_p": 0.0}, "usual": {"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}}.get(w) or dict({"top_p": 0.95, "top_k": 20, "min_p": 0.0}, **n)
    r.update(by={"own": "hand"}.get(w, w), values=new, offer=False, says=", ".join("%s %g" % (k.replace("_", " "), q) for k, q in new.items())); wr(v); print(json.dumps({"ok": True})); sys.exit(0)
def forever(text, pct=37.5):
    fd = os.dup(0); nul = os.open(os.devnull, os.O_RDONLY); os.dup2(nul, 0)
    c = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(600)"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL); note({"child": c.pid})
    threading.Thread(target=lambda: (os.read(fd, 1), note({"closed": 1}), subprocess.run(["taskkill", "/PID", str(os.getpid()), "/T", "/F"], capture_output=True) if os.name == "nt" else os.killpg(0, 9)), daemon=True).start()
    say("progress", text=text, pct=pct); time.sleep(600)
if a[0] == "check": v["checked"] = {"engine": NOW}; wr(v); say("state"); say("done", did=True)
elif a[0] == "download" and x.startswith("eyes:"): v["mine"][x[5:]]["eyes"].update(status="downloaded", file="models\\one\\mmproj-one.gguf"); wr(v); say("state"); say("done", did=True)
elif a[0] == "trial": forever("Star-30B: test suite, 15 of 40 done, 12 right")
elif a[0] == "auto" and "trial" in x: forever("Star-30B: test suite, 15 of 40 done, 12 right")
elif a[0] == "auto": n = v.get("autos", 0) + 1; v["autos"] = n; wr(v); say("done", did=n == 1)
elif a[0] == "scan":
    v["pc"] = {"cards": [{"name": "GeForce RTX 4070", "vendor": "nvidia", "gb": 12.0, "driver": "581.10"}, {"name": "UHD Graphics 770", "vendor": "intel", "gb": 1.0, "driver": "32.0"}], "ramGb": 31.8, "ramFreeGb": 20.0, "cpu": "AMD Ryzen 7 7700", "cores": 8, "threads": 16, "drive": "D:", "diskFreeGb": 112, "kind": "cuda",
               "engines": [{"kind": "cuda", "name": "NVIDIA (CUDA)", "why": "NVIDIA's own way in: the fastest for this card."}, {"kind": "vulkan", "name": "Any card (Vulkan)", "why": "Works on any graphics card, a little slower."}, {"kind": "cpu", "name": "Processor only", "why": "Uses the processor and main memory only: slow, but always works."}],
               "later": [{"kind": "rocm", "name": "AMD (ROCm)", "why": "It needs AMD's ROCm libraries, and this PC does not have all of them (missing: hipblas.dll)."}]}
    wr(v); say("state"); say("done", did=True)
elif a[0] == "suggest" and x == "vulkan" and not v["setup"].get("noList"):
    v["setup"]["noList"] = {"kind": x, "why": "huggingface.co asked us to wait (too many requests from this address); trying again later"}; wr(v); say("state"); say("wait", text=v["setup"]["noList"]["why"]); say("done", did=True)
elif a[0] == "suggest":
    v.setdefault("setup", {})["suggest"] = {"kind": x, "at": NOW, "list": [dict(find("Good/Comet-14B-GGUF", "Comet-14B", "found", size=9 * GB, params=14 * GB), licence="apache-2.0", note="Fits whole on the graphics card.", proof={"passed": 26, "n": 40, "on": "an RX 7900 XTX"}, best=True),
        dict(find("Good/Spark-4B-GGUF", "Spark-4B", "found", size=3 * GB, params=4 * GB), licence="mit", note="Fits whole on the graphics card.", proof=""), dict(find("Good/Whale-90B-GGUF", "Whale-90B", "found", size=120 * GB, params=90 * GB), note="Bigger than the graphics card: part of it runs from main memory, which is slower.", proof="")]}
    wr(v); say("state"); say("done", did=True)
elif a[0] == "setup":
    # the first one runs until it is stopped, the second has to wait, and goes on when asked. "Good/Slow-20B-GGUF" downloads until
    # <fake.go> is there, then needs the card; as with the real one, what is interrupted notes that it goes on by itself
    slow = "Good/Slow-20B-GGUF"; go = os.path.join(STATE, "fake.go")
    if slow in (x or str((v.get("setup") or {}).get("run"))):
        import threading
        if x: o = json.loads(x); v.setdefault("setup", {})["run"] = {"engine": o["engine"], "models": o["models"], "library": [], "at": NOW, "step": "download", "done": False, "results": {}}
        r = v["setup"]["run"]; r.update(why="", stopped=False, card=False); wr(v); say("state"); say("progress", text="Slow-20B: downloading", pct=12)
        def gone():
            while os.read(0, 1): pass
            r.update(card=True, why="It made room for something else"); wr(v); note({"closed": 1}); os._exit(1)
        threading.Thread(target=gone, daemon=True).start()
        while r["step"] == "download" and not os.path.exists(go): time.sleep(0.05)
        r.update(step="measure"); wr(v); say("state"); say("progress", text="Slow-20B: measuring its speed", pct=42); time.sleep(3)
        r.update(done=True, step="done", results={slow: {"done": True, "ok": True, "card": "fake-endpoint"}}); wr(v); say("done", did=True); sys.exit(0)
    if x: o = json.loads(x); v["setups"] = v.get("setups", 0) + 1; v["setup"]["run"] = r = {"engine": o["engine"], "models": o["models"], "library": o.get("library", []), "at": NOW, "step": "measure", "done": False, "build": "llama.cpp-vulkan-b200", "results": {o["models"][0]: {"done": True, "ok": True, "measured": {"python_tps": 71.4, "prose_tps": 44.0, "prompt_reading_tps": 2100.0}, "ctx": 65536}}}
    else: r = v["setup"]["run"]; o = r; r.update(why="", stopped=False, card=False)
    if x and v["setups"] == 2: r.update(why="a model is running on this PC (llama-server.exe, since 10:33)", card=True); wr(v); say("state"); say("wait", text=r["why"]); say("done", did=True); sys.exit(0)
    wr(v); say("state"); say("progress", text="Spark-4B: measuring its speed", pct=42)
    if v["setups"] == 1: forever("Spark-4B: measuring its speed", 42)
    time.sleep(4)
    for m in o["models"][1:]: r["results"][m] = {"done": True, "ok": False, "why": "It gave wrong answers on this card."}
    r.update(done=True, step="done"); r["results"][o["models"][0]].update(card="fake-endpoint", tools=True); wr(v); say("done", did=True)
elif a[0] == "own":
    # a page of another kind, a page with six files, or a file on this PC
    b = lambda n, gb, how, note, grain, best=False: {"name": n, "file": n, "size": gb * GB, "bits": 4.8, "how": how, "note": note, "grain": grain, "best": best, "parts": [{"path": n, "size": gb * GB, "sha": "0" * 64}] if "Comet" in n else []}
    card, split, L = "Fits whole on the graphics card.", "Bigger than the graphics card, and of a kind that gets very slow then.", dict(kind="text", licence="apache-2.0", others=[], eyes=None)
    if "Canvas" in x: look = dict(L, id="Painter/Canvas-GGUF", name="Canvas", maker="Painter", kind="picture", builds=[], why="This model makes pictures, but it is of a kind that Vabrik cannot set up yet. These work: Z-Image, FLUX.1, FLUX.2 klein and Stable Diffusion (1.5, 2.1, XL).")
    elif "Z-Image" in x: look = dict(L, id="Painter/Z-Image-Turbo-GGUF", name="Z-Image-Turbo", maker="Painter", kind="picture", makes="pictures", family="z-image-turbo", familyName="Z-Image Turbo", extra=2.8 * GB, also="The parts it needs beside this file come with it (2.8 GB).",
        builds=[dict(b("z-image-turbo-Q8_0.gguf", 7.2, "card", card, "", True), parts=[{"path": "z", "size": 7.2 * GB, "sha": "0" * 64}]), dict(b("z-image-turbo-Q4_K_M.gguf", 4.0, "card", card, ""), parts=[{"path": "y", "size": 4 * GB, "sha": "0" * 64}])])
    elif "LTX" in x: look = dict(L, id="unsloth/LTX-2.5-GGUF", name="LTX-2.5", maker="unsloth", kind="video", makes="videos", family="ltx-2.5", familyName="LTX-2.5", licence="", extra=0, also="The parts it needs beside this file are here already. Free to use, unless your company earns 10 million dollars a year or more and uses it for its business.",
        builds=[dict(b("ltx-2.5-22b-distilled-Q6_K.gguf", 17.8, "split", "It is on this PC already. Its parts take turns on the graphics card and wait in main memory.", "", True), here=True, have="here", parts=[{"path": "z", "size": 17.8 * GB, "sha": "0" * 64}]), dict(b("ltx-2.5-22b-distilled-Q4_K_M.gguf", 13.6, "split", "Its parts take turns on the graphics card and wait in main memory.", ""), parts=[{"path": "y", "size": 13.6 * GB, "sha": "0" * 64}])])
    elif "Comet" in x: look = dict(L, id="Good/Comet-14B-GGUF", name="Comet-14B", maker="Good", params=14 * GB, builds=[b("Comet-14B-BF16.gguf", 28, None, "Too big: this PC has room for a model of about 25 GB.", "full, as its makers have it"), b("Comet-14B-Q8_0.gguf", 15, "split", split, "very good"),
        b("Comet-14B-Q5_K_M.gguf", 10.2, "card", card, "good"), b("Comet-14B-Q4_K_M.gguf", 8.6, "card", card, "good", True), b("Comet-14B-Q3_K_M.gguf", 7, "card", card, "fair"), b("Comet-14B-Q2_K.gguf", 5.4, "card", card, "fair")]); look["builds"][-2]["have"] = "list"
    else: look = dict(L, id="file:my-7b-q4-k-m", name="My-7B-Q4_K_M", maker="", licence="", params=7 * GB, path=x, builds=[b("My-7B-Q4_K_M.gguf", 4.4, "card", card, "good", True)])
    v.setdefault("own", {}).update(text=x, look=look); wr(v); say("state"); say("done", did=True)
elif a[0] == "away":
    m = next((m for m in v["local"] if m["key"] == x), None)
    if not m: say("error", text="this model is not here any more"); sys.exit(1)
    v["local"].remove(m); v["mine"].pop(m["file"], None); v["freeGb"] += round(m["size"] / GB)
    v["history"].append({"n": 3, "at": NOW, "what": "model", "text": "%s was deleted, %.1f GB." % (m["names"][0], m["size"] / 1e9)}); wr(v); say("state"); say("done", did=True)
elif a[0] == "own-folder": v.setdefault("own", {}).update(folder="D:\\models", loose=[{"path": "D:\\models\\My-7B-Q4_K_M.gguf", "name": "My-7B-Q4_K_M", "size": 4.4 * GB}]); wr(v); say("state"); say("done", did=True)
elif a[0] == "own-take" and v["own"]["look"].get("makes"):
    # one that makes pictures: its trial picture is there to look at
    import struct, zlib
    i = v["own"]["look"]["id"]; f = os.path.join(STATE, "trial picture.png"); row = lambda y: b"\0" + b"".join(bytes((40 + y // 3, 60 + x // 4, 120)) for x in range(320)); c = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(f, "wb").write(b"\x89PNG\r\n\x1a\n" + c(b"IHDR", struct.pack(">IIBBBBB", 320, 320, 8, 2, 0, 0, 0)) + c(b"IDAT", zlib.compress(b"".join(map(row, range(320))))) + c(b"IEND", b""))
    if v["own"]["look"]["makes"] == "videos":
        clip = os.path.join(STATE, "trial clip.webm"); open(clip, "wb").write(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "clip.webm"), "rb").read())
        v["finds"].append(find(i, "LTX-2.5", "added", makes="videos")); say("progress", text="Making a trial clip with LTX-2.5. This takes a few minutes", pct=50)
        v["setup"]["run"] = {"engine": "cuda", "models": [i], "at": NOW, "step": "done", "done": True, "results": {i: {"done": True, "ok": True, "card": "film-ltx-2-5", "makes": "videos", "measured": {"film_s": 145.4, "seconds": 5, "size": [1280, 704]}, "sample": clip, "still": f, "bytes": os.path.getsize(clip)}}}; wr(v); say("state"); say("done", did=True); sys.exit(0)
    v["finds"].append(find(i, "Z-Image-Turbo", "added", makes="pictures")); say("progress", text="Making a trial picture with Z-Image-Turbo", pct=50)
    v["setup"]["run"] = {"engine": "cuda", "models": [i], "at": NOW, "step": "done", "done": True, "results": {i: {"done": True, "ok": True, "card": "pic-z-image-turbo", "makes": "pictures", "measured": {"picture_s": 15.4, "size": [1024, 1024]}, "sample": f, "bytes": os.path.getsize(f)}}}; wr(v); say("state"); say("done", did=True)
elif a[0] == "own-take":
    i = v["own"]["look"]["id"]; v["finds"].append(find(i, v["own"]["look"]["name"], "added")); say("progress", text="My-7B: measuring its speed", pct=42)
    v["setup"]["run"] = {"engine": "cuda", "models": [i], "at": NOW, "step": "done", "done": True, "build": "llama.cpp-cuda-b200", "results": {i: {"done": True, "ok": True, "card": "fake-endpoint", "tools": True}}}; wr(v); say("state"); say("done", did=True)
elif a[0] == "library":
    s = lambda i, name, what, size, first: {"id": i, "name": name, "what": what, "size": size, "first": first, "date": "2026-12", "have": False, "some": False, "files": [], "newer": False}
    v["library"] = {"at": NOW, "want": [], "why": {}, "model": {"id": "Maker/Small-4B", "name": "Small researcher 4B", "size": 3.6 * GB, "have": False}, "list": [s("manuals", "Programming manuals", "Manuals of 18 languages and tools.", 30 * 10 ** 6, True),
        s("wiki", "Wikipedia, the most read articles", "About 50,000 articles, without pictures.", 3.2 * GB, True), s("everything", "Stack Overflow, all of it", "Very big.", 90000 * GB, False)]}
    say("progress", text="Looking at Kiwix's list: devdocs", pct=None); wr(v); say("state"); say("done", did=True)
elif a[0] == "library-get":
    # the first time the second set does not arrive; going on fetches it
    L = v["library"]; ids = json.loads(x); sets = {s["id"]: s for s in L["list"]}; d = os.path.join(os.path.dirname(STATE), "library"); os.makedirs(d, exist_ok=True)
    f = {"manuals": "devdocs_en_tower_2026-12.zim", "wiki": "wikipedia_en_top_nopic_2026-12.zim"}
    go = [i for i in (ids or L["want"]) if i in f]
    say("progress", text="Wikipedia, the most read articles: 1.3 of 3.2 GB", pct=40); time.sleep(4)
    for i in go[:1] if ids else go: open(os.path.join(d, f[i]), "wb").write(b"x" * 5000); sets[i].update(have=True, some=True, files=[f[i]])
    L["want"] = [i for i in go if not sets[i]["have"]]; L["why"] = {i: "Kiwix's server did not answer" for i in L["want"]}; wr(v); say("state"); say("done", did=True)
elif a[0] == "library-show":
    d = os.path.join(os.path.dirname(STATE), "library")
    for s in v["library"]["list"]: s["files"] = [n for n in s["files"] if os.path.exists(os.path.join(d, n))]; s["some"] = s["have"] = bool(s["files"])
    wr(v); say("done", did=True)
elif a[0] == "setup-stop": v["setup"]["run"].update(stopped=True, why=""); wr(v); say("done", did=False)
elif a[0] == "setup-end": v["setup"]["run"].update(done=True, ended=True, stopped=False); wr(v); say("done", did=False)
elif a[0] == "small-get" and os.path.exists(os.path.join(os.environ["OD_LLM"], "slow")): forever("Downloading the small model: 0.4 of 1.0 GB")
elif a[0] == "small-get":
    # the first try has no internet, the next one works
    s = v.setdefault("small", {}); s["gets"] = s.get("gets", 0) + 1; R = os.environ["OD_LLM"]; v.setdefault("voices", {"list": []}); wr(v)
    s["why"] = "this PC is offline" if s["gets"] == 1 else ""; s["have"] = s["gets"] > 1; wr(v)
    if s["gets"] == 1: say("error", text="this PC is offline"); sys.exit(1)
    for q in (("app", "cards", "lfm3-1.7b.json"), ("models", "lfm3-1.7b", "m.gguf")): os.makedirs(os.path.join(R, *q[:-1]), exist_ok=True); open(os.path.join(R, *q), "w").write("{}")
    say("done", did=True)
elif a[0] == "voices-get": v["voices"] = {"list": [{"id": i, "have": True} for i in json.loads(x)]}; wr(v); say("done", did=True)
elif a[0].startswith("gamekit"):
    # the first download runs until it is stopped, the next one works; Microsoft's part is missing until <kit>.tools is there
    import shutil
    K = os.environ["QD_GAMEKIT"]; g = v.setdefault("gamekit", {}); here = lambda: os.path.exists(os.path.join(K, "kit.json"))
    def look(**k): g.update(k, offered=True, have=here(), size=569000000, left=0 if here() else 569000000, disk=700000000, needs="" if os.path.exists(K + ".tools") else "the C++ build tools", version=1); wr(v); say("state")
    if a[0] == "gamekit-get":
        g["gets"] = g.get("gets", 0) + 1; look(want=True, why="")
        if g["gets"] == 1: forever("Downloading Godot 4.8: 26 of 70 MB")
        say("progress", text="Building a small test game", pct=None); time.sleep(1)
        for f, x in (("docs/guide.md", "the guide"), ("bgd.cmd", ""), (".toolchain/tmp/other/own.blood", "x"), ("kit.json", '{"kit": "a", "godot": "b", "blood": "c", "clang": "d"}')):
            q = os.path.join(K, *f.split("/")); os.makedirs(os.path.dirname(q), exist_ok=True); open(q, "w").write(x)
        g["want"] = False
    elif a[0] == "gamekit-drop": shutil.rmtree(K, ignore_errors=True); g.update(want=False, why="")
    look(); say("done", did=True)
elif a[0] == "engine":
    c = next(c for c in v["engines"]["cards"] if c["id"] == x); n = next(o["name"] for o in v["engines"]["options"] if o["build"] == a[2]); c["try"] = t = {"status": "testing", "build": a[2], "name": n, "why": ""}
    wr(v); say("state"); say("progress", text="Testing %s: speed on %s" % (c["label"], n), pct=55); time.sleep(4)
    if a[2].endswith("b90"): t.update(status="bad", why="%s does not work on %s: the model did not start. It stays on %s." % (c["label"], n, c["name"]))
    else: t.update(status="ready", lines=["%s: writes code at 143 tokens/s, text at 64, reads at 890, 19.0 GB on the graphics card, 2.1 GB of main memory" % c["name"], "%s: writes code at 71 tokens/s, text at 40, reads at 610, 18.2 GB on the graphics card, 2.0 GB of main memory" % n], verdict="%s writes 48%% slower and reads 31%% slower." % n, dropped=["GGML_CUDA_DISABLE_GRAPHS"], back=[])
    wr(v); say("state"); say("done", did=True)
elif a[0] == "tune":
    # a faster way of guessing ahead is found and put on the card (updates\\tune.py)
    r = next(s for s in v["sets"] if s["id"] == x); say("progress", text="%s: finding its fastest settings (3)" % r["label"], pct=None); time.sleep(1.5); n = len(v["history"]) + 1; t = "thinking 128 -> 147, code 154 -> 161 tokens per second"
    r["speed"].update(status="done", speed="thinking 147, code 161, text 102", text="Before and now: %s." % t, n=n); v["history"].append({"n": n, "at": NOW, "what": "tune", "kind": "card", "text": "%s is faster from its next start: %s." % (r["label"], t)}); wr(v); say("state"); say("done", did=True)
elif a[0] == "engine-keep": next(c for c in v["engines"]["cards"] if c["id"] == x)["try"] = None; wr(v); say("done", did=True)
elif a[0] == "engine-use":
    c = next(c for c in v["engines"]["cards"] if c["id"] == x); t = c["try"]; n = len(v["history"]) + 1
    v["history"].append({"n": n, "at": NOW, "what": "pick", "kind": "card", "text": "%s runs on %s from its next start (before: %s)." % (c["label"], t["name"], c["name"]), "card": x, "was": {"build": c["build"], "name": c["name"]}})
    t.update(status="used", n=n); c.update(build=t["build"], name=t["name"], picked=True); wr(v); say("done", did=True)
elif a[0] == "install" and x == "claude":
    # a PC without the maker's program: the first press fails, the second puts the stand-in back where the window test took it away
    n = v.get("gets", 0) + 1; v["gets"] = n; wr(v)
    say("progress", text="Installing Claude Code 2.1.353", pct=None if n == 1 else 40); time.sleep(3)
    if n == 1: say("error", text="npm could not install it: no answer from registry.npmjs.org"); sys.exit(1)
    p = os.path.join(os.path.dirname(os.path.dirname(STATE)), "fake-bin", "claude.mjs"); os.replace(p + ".away", p); say("state"); say("done", did=True)
elif a[0] == "install" and x == "pi": say("error", text="Pi 1.11.0 did not start with Vabrik's extensions, so 1.10.0 stays."); sys.exit(1)
elif a[0] == "ignore":
    for f in v["finds"]:
        if f["id"] == x: f["status"] = "ignored"
    wr(v); say("done", did=True)
elif a[0] == "add":
    for f in v["finds"]:
        if f["id"] == x: f["status"] = "added"
    wr(v); say("done", did=True)
elif a[0] == "rollback":
    for h in v["history"]:
        if str(h["n"]) == x:
            h["undone"] = True
            if h["what"] == "pick": next(c for c in v["engines"]["cards"] if c["id"] == h["card"]).update(h["was"], picked=False, **{"try": None})
    wr(v); say("done", did=True)
else: say("done", did=True)
