"""Self-test of updates.py against a fake GitHub, Hugging Face and npm on 127.0.0.1 and a fake model lab. Touches nothing real."""
import hashlib, http.server, importlib.util, io, json, os, re, shutil, socket, struct, subprocess, sys, tarfile, tempfile, threading, time, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); NODE = os.path.join(os.path.dirname(os.path.dirname(HERE)), r"runtime\node"); REALLAB = os.path.join(os.path.dirname(os.path.dirname(HERE)), "lab")
R = tempfile.mkdtemp(prefix="updtest-"); J = lambda *a: os.path.join(R, *a); bad = []; n = [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + (str(d) if len(str(d)) < 1600 else str(d)[:400] + " ... " + str(d)[-1100:])))
    if not c: bad.append(name)
def put(p, t):
    os.makedirs(os.path.dirname(J(p)), exist_ok=True)
    with open(J(p), "wb") as f: f.write(t if isinstance(t, bytes) else t.encode("utf-8"))
sha = lambda b: hashlib.sha256(b).hexdigest()
day = lambda k: time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - k * 86400))
# ---- what the fake sites hold
GOOD = os.urandom(5 * (1 << 20) + 123); NEWER = os.urandom(3 * (1 << 20)); OLD = b"old model"; EVIL = os.urandom(1 << 20)
def z(tag):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as f: f.writestr("llama-server.exe", tag); f.writestr("x.dll", "x")
    return b.getvalue()
def zslip():
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as f: f.writestr("../../evil.txt", "x")
    return b.getvalue()
ENG = z("b200"); SLIP = zslip()
def zx(**k):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as f:
        for n, t in k.items(): f.writestr(n.replace("_", "/", 1).replace("DOT", "."), t)
    return b.getvalue()
VULKAN = {"llama-%s-bin-win-vulkan-x64.zip": zx(**{"top_llama-serverDOTexe": "b200"})}
CUDA = {"llama-%s-bin-win-cuda-12.4-x64.zip": zx(old_xDOTdll="12"), "llama-%s-bin-win-cuda-13.5-x64.zip": zx(**{"top_llama-serverDOTexe": "b200", "top_ggmlDOTdll": "x"}), "llama-%s-bin-win-cpu-x64.zip": zx(**{"top_llama-serverDOTexe": "cpu"}),
        "cudart-llama-bin-win-cuda-12.4-x64.zip%.0s": b"no", "cudart-llama-bin-win-cuda-13.5-x64.zip%.0s": zx(cublas64DOTdll="c")}
CLI_OK = "const a=process.argv;if(a.includes('--version')){console.log('%s')}else{process.stdin.on('data',()=>console.log(JSON.stringify({type:'response',command:'get_state',id:'1',success:%s})))}"
# (its version, whether it says that its shell is off when told so, and the models it lists)
CODEX = """import readline from 'node:readline'; const a = process.argv.join(' ');
if (a.includes('--version')) console.log('codex-cli %s');
else if (a.includes('debug models --bundled')) console.log(JSON.stringify({ models: [['gpt-6.9-sol', 'list'], ['gpt-6-sol', 'list'], ['gpt-daybreak-red-latest', 'hide'], ['gpt-9-sol', 'hide'], ['gpt-9-nova', 'list']].map(([slug, visibility]) => ({ slug, visibility })) }));
else readline.createInterface({ input: process.stdin }).on('line', (l) => { const m = JSON.parse(l); if (m.id) console.log(JSON.stringify({ id: m.id, result: m.method === 'initialize' ? {} : { data: [%s], nextCursor: null } })); });"""
def cxtgz(v, off="{ name: 'shell_tool', enabled: !a.includes('features.shell_tool=false') }"):
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w:gz") as t:
        for name, c in (("package/package.json", json.dumps({"name": "@openai/codex", "version": v})), ("package/fake.mjs", CODEX % (v, off))):
            i = tarfile.TarInfo(name); c = c.encode(); i.size = len(c); t.addfile(i, io.BytesIO(c))
    return b.getvalue()
def tgz(v, good="true"):
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w:gz") as t:
        for name, c in (("package/package.json", json.dumps({"name": "@earendil-works/pi-coding-agent", "version": v})), ("package/dist/bundle/cli.js", CLI_OK % (v, good))):
            i = tarfile.TarInfo(name); c = c.encode(); i.size = len(c); t.addfile(i, io.BytesIO(c))
    return b.getvalue()
TG = {"1.2.0": tgz("1.2.0"), "1.3.0": tgz("1.3.0", "false"), "cx-0.7.0": cxtgz("0.7.0"), "cx-0.8.0": cxtgz("0.8.0", ""), "cx-0.9.0": cxtgz("0.9.0", "{ name: 'shell_tool', enabled: true }"),
      "cx-0.10.0": cxtgz("0.10.0", "(a.includes('features.gone=') && (console.error('Error: unknown configuration field `features.gone` for -c/--config.'), process.exit(1)), { name: 'shell_tool', enabled: false })"),
      "cx-0.11.0": cxtgz("0.11.0", "{ name: 'shell_tool', enabled: false }, { name: 'hooks', enabled: true }, { name: 'pets', enabled: true }"),
      "cx-0.12.0": cxtgz("0.12.0", "(console.error('Error: approval_policy = \"untrusted\" is no longer supported; remove this setting'), process.exit(1))")}
ZIM = os.urandom(90000); KIWIX = {"devdocs": [("devdocs_en_python_2026-01.zim", b"4.2M"), ("devdocs_en_python_2026-12.zim", b"4.3M"), ("devdocs_en_git_2026-12.zim", b"812K"), ("devdocs_en_docker_2026-12.zim", b"1.0M")],
         "wikipedia": [("wikipedia_en_top_nopic_2026-12.zim", b"3.2G"), ("wikipedia_en_top_maxi_2026-12.zim", b"9.9G"), ("wikipedia_de_top_nopic_2026-12.zim", b"2G")]}
READER = zx(**{"kiwix-tools_kiwix-serveDOTexe": "r", "kiwix-tools_icudt74DOTdll": "x", "kiwix-tools_icuin74DOTdll": "x", "kiwix-tools_icuuc74DOTdll": "x", "kiwix-tools_readmeDOTbat": "no", "DOTDOT_evilDOTbat": "e"})
VPROG = zx(**{"p_speakDOTexe": "s", "p_aDOTdll": "d", "p_readmeDOTmd": "no"})
def vprog():
    b = io.BytesIO(VPROG)
    with zipfile.ZipFile(b, "a") as f:
        for n in ("p/model_specs/a.json", "p/deep/er/b.dll", "p/../evil.exe", "p/C:evil.exe"): f.writestr(n, "x")
    return b.getvalue()
VPROG = vprog()
W = {"hits": [], "drop": 2, "gh": "ok", "pi": "1.2.0", "engine": ("b200", ENG, sha(ENG))}
def repo(i, files, **k): return dict({"id": i, "createdAt": day(5), "likes": 50, "trendingScore": 40, "tags": ["gguf"], "gguf": {"total": 0, "architecture": "x", "context_length": 65536}, "siblings": [{"rfilename": f, "size": len(b), "lfs": {"sha256": s, "size": len(b)}} for f, b, s in files]}, **k)
def repos():
    return {"Trusted/Star-30B-A3B-GGUF": repo("Trusted/Star-30B-A3B-GGUF", [("Star-Q4.gguf", GOOD, sha(GOOD))], tags=["gguf", "base_model:orig/Star"] + ([W["lic"]] if W.get("lic", 1) and W.get("lic") else [] if "lic" in W else ["license:apache-2.0"])),
            "Trusted/Star-Uncensored-GGUF": repo("Trusted/Star-Uncensored-GGUF", [("s.gguf", GOOD, sha(GOOD))], trendingScore=900), "Trusted/Quiet-GGUF": repo("Trusted/Quiet-GGUF", [("q.gguf", GOOD, sha(GOOD))], tags=["gguf", "abliterated"], trendingScore=900),
            "Stranger/Moon-GGUF": repo("Stranger/Moon-GGUF", [("moon.gguf", GOOD, sha(GOOD))], trendingScore=800), "Trusted/Gate-GGUF": repo("Trusted/Gate-GGUF", [("g.gguf", GOOD, sha(GOOD))], gated="auto"),
            "Trusted/Broken-GGUF": repo("Trusted/Broken-GGUF", [("broken.gguf", EVIL, sha(b"other"))], likes=5, trendingScore=1), "meta-models/Muse-Glimmer-1.5-30B-GGUF": repo("meta-models/Muse-Glimmer-1.5-30B-GGUF", [("old.gguf", NEWER, sha(NEWER))], tags=["base_model:meta/Glim"])}
# (pages only the owner's own link leads to: the search does not give them)
PAINT = b"GGUF" + b"paint" * 300; PART = b"part" * 300
FILM = b"GGUF" + b"film" * 400; WORDS = b"words" * 900; LTX = {"distilled/ltx-2.5-22b-distilled-Q6_K.gguf": FILM, "distilled/ltx-2.5-22b-distilled-Q4_K_M.gguf": FILM[:900], "distilled/ltx-2.5-22b-distilled-BF16.gguf": FILM * 2, "ltx-2.5-22b-dev-Q4_K_M.gguf": FILM[:800],
    "text_encoders/gemma4-12b-with-proj-ltx-2.5-bf16.safetensors": WORDS, "vae/ltx-2.5-video-vae-conv-bf16.safetensors": PART + b"1", "vae/ltx-2.5-audio-vae-bf16.safetensors": PART + b"2", "latent_upscale_models/ltx-2.5-latent-spatial-upscaler-x2-bf16-1.0.safetensors": PART + b"3"}
def white(names): h = json.dumps({k: {"dtype": "F16", "shape": v, "data_offsets": [0, 0]} for k, v in names.items()}).encode(); return struct.pack("<Q", len(h)) + h + b"w" * 900
MIX = white({"model.diffusion_model.input_blocks.0.weight": [4], "first_stage_model.decoder.weight": [4], "conditioner.embedders.0.x": [1]}); LORA = white({"lora_unet_x.lora_down.weight": [1]})
OWN = {"unsloth/LTX-2.5-GGUF": repo("unsloth/LTX-2.5-GGUF", [(k, v, sha(v)) for k, v in LTX.items()], pipeline_tag="image-to-video", tags=["license:other"]), "Painter/Other-Film-GGUF": repo("Painter/Other-Film-GGUF", [("mochi-1-preview-Q8_0.gguf", FILM, sha(FILM))], pipeline_tag="text-to-video"),
    "Painter/Z-Image-Turbo-GGUF": repo("Painter/Z-Image-Turbo-GGUF", [("z-image-turbo-Q8_0.gguf", PAINT, sha(PAINT)), ("z-image-turbo-F16.gguf", PAINT * 2, sha(PAINT * 2)), ("z-lora.safetensors", PART, sha(PART))], pipeline_tag="text-to-image"),
    "Painter/Mix": repo("Painter/Mix", [("mix.safetensors", MIX, sha(MIX))], pipeline_tag="text-to-image", tags=["base_model:finetune:stabilityai/stable-diffusion-xl-base-1.0"], gguf=None), "Painter/Swap": repo("Painter/Swap", [("sdxl-swap.safetensors", LORA, sha(LORA))], pipeline_tag="text-to-image", tags=["base_model:finetune:stabilityai/stable-diffusion-xl-base-1.0"], gguf=None),
    "Painter/Style": repo("Painter/Style", [("style.safetensors", LORA, sha(LORA))], pipeline_tag="text-to-image", tags=["lora", "base_model:adapter:stabilityai/stable-diffusion-xl-base-1.0"], gguf=None),
    "unsloth/Qwen3-4B-GGUF": repo("unsloth/Qwen3-4B-GGUF", [("Qwen3-4B-Q4_K_M.gguf", PART, sha(PART))]), "Comfy-Org/Z-Image-Turbo": repo("Comfy-Org/Z-Image-Turbo", [("split_files/vae/ae.safetensors", PART + b"v", sha(PART + b"v"))]), "Painter/Canvas-GGUF": repo("Painter/Canvas-GGUF", [("c.gguf", GOOD, sha(GOOD))], pipeline_tag="text-to-image"), "orig/Star": repo("orig/Star", [], gguf=None)}
def tiny(name, arch="qwen4", more=()):
    """a model file with a header like a real one, and nothing behind it"""
    s = lambda x: struct.pack("<Q", len(x)) + x.encode(); kv = [("general.architecture", arch), ("general.name", name), ("tokenizer.chat_template", "{% for m in messages %}{% endfor %}")] + list(more)
    return b"GGUF" + struct.pack("<IQQ", 3, 1, len(kv)) + b"".join(s(k) + struct.pack("<I", 8) + s(v) for k, v in kv) + s("w") + struct.pack("<IQQIQ", 2, 1000, 1000, 0, 0) + b"\0" * 64
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, b, code=200, h=()):
        self.send_response(code); self.send_header("Content-Length", str(len(b)))
        for k, v in h: self.send_header(k, v)
        self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        u = self.path; W["hits"].append(u); base = "http://127.0.0.1:%d" % self.server.server_port; blob = None; j = None
        if u.startswith("/repos/"):
            if W["gh"] == "limit": return self.send(b'{"message":"rate limit"}', 403)
            t, b, s = W["engine"]; a = lambda t, b, s: [{"name": "llama-%s-bin-win-%s-x64.zip" % (t, x), "size": len(b), "digest": "sha256:" + s, "browser_download_url": base + "/zip/" + t} for x in ("rocm-10.0", "vulkan")]
            if W.get("cuda"):
                a = lambda t, b, s: [{"name": n % t, "size": len(x), "digest": "sha256:" + sha(x), "browser_download_url": base + "/az/" + n % t} for n, x in W.get("zips", CUDA).items()]
            j = [] if "page=2" in u else [{"tag_name": "b999", "prerelease": True, "published_at": day(0.5), "assets": a("b999", b, s)}, {"tag_name": t, "prerelease": True, "published_at": day(4), "assets": a(t, b, s)}]
        elif u.startswith("/az/"): blob = next(x for n, x in {**CUDA, **VULKAN}.items() if u[4:] == n % "b200" or u[4:] == n % "b999" or u[4:] == n)
        elif u.startswith("/zip/"): blob = W["engine"][1]
        elif u.startswith("/v/"):
            blob = W.get("raw", {}).get(u)
            if blob is None or isinstance(blob, int): return self.send(b"", blob or 404)
        elif u.startswith("/api/models") and W.get("hf") == "limit": return self.send(b"{}", 429)
        elif u.startswith("/api/models?"):
            rs = list(repos().values()); m = re.search(r"author=([^&]+)", u); j = [r for r in rs if r["id"].split("/")[0] == m.group(1)] if m else rs
        elif u.startswith("/api/models/"):
            j = dict(repos(), **OWN).get(u[12:].split("?")[0])
            if j is None: return self.send(b"{}", 404)
        elif u.startswith("/zim/") and u.endswith("/"):
            if W.get("kiwix") == "down": return self.send(b"", 503)
            blob = b"<html><h1>Index</h1><pre>\n" + b"".join(b'<a href="%s">%s</a>   2026-12-14 05:06  %s\n' % (n.encode(), n[:20].encode() + b"..&gt;", s) for n, s in KIWIX.get(u[5:-1], [])) + b"</pre></html>"
        elif u.endswith(".meta4"): blob = b"" if "docker" in u and W.get("nosum") else b'<metalink><file><size>%d</size><hash type="sha-256">%s</hash></file></metalink>' % (len(ZIM), sha(EVIL if W.get("badzim") else ZIM).encode())
        elif u.startswith("/zim/"): blob = ZIM
        elif u.startswith("/release/kiwix-tools/"): blob = READER
        elif u.endswith("/chat_template.jinja"):
            if not W.get("tpl"): return self.send(b"nothing here", 404)
            blob = b"{% for m in messages %}{{ m.content }}{% endfor %}"
        elif "/resolve/" in u:
            t0 = time.time()
            while W.get("slow") and time.time() - t0 < 60: time.sleep(0.05)
            f = u.rsplit("/", 1)[1]; blob = {"broken.gguf": EVIL, "old.gguf": NEWER, "z-image-turbo-Q8_0.gguf": PAINT, "mix.safetensors": MIX, "sdxl-swap.safetensors": LORA, "Qwen3-4B-Q4_K_M.gguf": PART, "ae.safetensors": PART + b"v", **{k.rsplit("/", 1)[-1]: v for k, v in LTX.items()}}.get(f, GOOD)
        elif u.startswith("/tgz/"): blob = TG[u[5:]]
        elif "pi-coding-agent" in u:
            j = {"name": "@earendil-works/pi-coding-agent", "dist-tags": {"latest": "1.9.9"}, "time": {"1.1.0": day(30), "1.2.0": day(9), "1.3.0": day(3 if W["pi"] == "1.3.0" else 0.1), "1.9.9": day(0.1)}, "versions": {v: {"name": "@earendil-works/pi-coding-agent", "version": v, "dist": {"tarball": base + "/tgz/" + v, "integrity": "sha512-" + __import__("base64").b64encode(hashlib.sha512(TG[v]).digest()).decode()}} for v in TG}}; j["versions"]["1.9.9"] = {}
        elif "codex" in u:
            j = {"name": "@openai/codex", "dist-tags": {"latest": W.get("codex", "0.7.0")}, "time": {"0.7.0": day(9), "0.8.0": day(8), "0.9.0": day(7), "0.9.0-win32-x64": day(7), "0.10.0": day(6), "0.11.0": day(5), "0.12.0": day(5)}, "versions": {v: {"name": "@openai/codex", "version": v, "dist": {"tarball": base + "/tgz/cx-" + v}} for v in ("0.7.0", "0.8.0", "0.9.0", "0.9.0-win32-x64", "0.10.0", "0.11.0", "0.12.0")}}
        elif "claude-code" in u: j = {"dist-tags": {"latest": "2.0.0"}, "time": {"2.0.0": day(9)}, "versions": {"2.0.0": {}}}
        else: return self.send(b"{}", 404)
        if j is not None: return self.send(json.dumps(j).encode())
        m = re.match(r"bytes=(\d+)-(\d+)", self.headers.get("Range") or "")
        if not m: return self.send(blob)
        if W["drop"] and int(m.group(1)) > 0: W["drop"] -= 1; return self.send(b"", 503)
        a, e = int(m.group(1)), min(int(m.group(2)), len(blob) - 1); self.send(blob[a:e + 1], 206, [("Content-Range", "bytes %d-%d/%d" % (a, e, len(blob)))])
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); srv.handle_error = lambda *a: None; threading.Thread(target=srv.serve_forever, daemon=True).start(); B = "http://127.0.0.1:%d" % srv.server_port
# ---- a fake PC
def rocm(d):
    """AMD's libraries, as far as anything here looks at them"""
    for f in ("hipblas", "rocblas", "rocsolver", "libhipblaslt", "origami"): put(os.path.join(d, f + ".dll"), "x")
    for c in range(4): put(os.path.join(d, r"rocblas\library\TensileLibrary_lazy_gfx110%d.dat" % c), "x")
put("llmroot.py", ""); rocm(r"rocm-10.0\bin"); put(r"llama.cpp-rocm-b100\llama-server.exe", "b100"); put(r"models\glimmer15\old.gguf", OLD); put(r"state\qwen-mode.on", ""); put("qwen-mode.ps1", "")
put("pc.json", json.dumps({"cards": [{"name": "AMD Radeon RX 7900 XTX", "vendor": "amd", "gb": 24.0, "driver": "32.0.1"}], "ramGb": 63.7, "ramFreeGb": 50, "cpu": "x", "cores": 8, "threads": 16, "arch": "AMD64", "drive": "D:", "diskFreeGb": 300}))
def card(i, build="llama.cpp-rocm-b100"): put(r"app\cards\%s.json" % i, json.dumps({"id": i, "label": i.title(), "server": {"build": build, "model": r"models\glimmer15\old.gguf", "args": ["-c", "1"], "env": {}}, "api": {"thinkingLevels": ["off", "high"]}, "keep": 7}))
card("one"); card("two"); card("mine", "llama.cpp-rocm-b100-alpha")
put(r"pi\package.json", '{"dependencies":{}}'); put(r"pi\node_modules\@earendil-works\pi-coding-agent\package.json", '{"version":"1.1.0"}'); put(r"pi\node_modules\@earendil-works\pi-coding-agent\dist\bundle\cli.js", CLI_OK % ("1.1.0", "true"))
put(r"runtime\claude\node_modules\@anthropic-ai\claude-code\package.json", '{"version":"2.0.0"}'); put(r"runtime\claude\node_modules\@anthropic-ai\claude-code\bin\claude.exe", 'xx claude-opus-9-1 claude-opus-3-0 claude-haiku-5-5-20260101 yy')
put(r"lab\qlab.py", '''import json, os
HERE = os.path.dirname(os.path.abspath(__file__)); MODE = lambda: json.load(open(os.path.join(HERE, "mode.json")))
def vram_mib(): return (900, 0)
def long_prompt(): return "x" * 4000 + "\\n\\nReply with"
def start(n, c):
    global C; C = c; os.makedirs(os.path.join(HERE, "logs"), exist_ok=True)
    if c["build"] in MODE().get("dead", []): open(os.path.join(HERE, "logs", n + ".log"), "w").write("load: ok\\nerror: unknown model architecture\\nexiting due to an error\\n"); return None, 0
    return 1, 1
def stop(p): pass
def chat(t, m, **k):
    if C["build"] in MODE().get("garbles", []) : return {"out": "qqqqqq"}
    return {"out": "PELICAN-42 GRANITE-17 MARIGOLD-88" if "code word" in t else t.split("\\n")[1]}
def speed(n, c):
    with open(os.path.join(HERE, "ran.jsonl"), "a") as f: f.write(json.dumps(c) + "\\n")
    if c["build"] in MODE().get("dead", []) + MODE().get("stops", []): return {"error": "server did not start"}
    v = MODE()["speed"].get(c["build"] if "newer" not in c["model"] and "upd-" not in c["model"] else "newfile", 100); return {"prose_tps": v, "python_tps": v, "edit_tps": v, "prefill_tps": 1000, "vram_mib": 11240, "vram_other_mib": 1000, "ram_ws_mib": 2048}
def quality(n, cfg, tag, eff, limit, seed, cap, body, only):
    assert os.environ.get("LCB_JAIL")
    with open(os.path.join(HERE, "quality.jsonl"), "a") as f:
        for i, q in enumerate(only): f.write(json.dumps({"tag": tag, "qid": q, "passed": i % 8 != 0, "finish": "stop", "think_chars": 10, "tokens": 5, "seconds": 20}) + "\\n")
''')
put(r"lab\lcb\lcb.py", 'def load(): return [{"question_id": "m%d" % i, "difficulty": "medium"} for i in range(20)] + [{"question_id": "h%d" % i, "difficulty": "hard"} for i in range(20)]\n')
put(r"lab\calibrate\calibrate.py", '''import json, os, sys
say = print
def settle(R, st, eff): R["behaviour"] = {"passed": len([s for s in st if s["passed"]])}
if __name__ == "__main__":
    a = sys.argv; json.dump({k: v for k, v in os.environ.items() if "VISIBLE_DEVICES" in k}, open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "env.txt"), "w")); open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "args.txt"), "w").write(" ".join(a)); d = os.path.join(os.path.dirname(os.path.abspath(__file__)), a[a.index("--id") + 1]); os.makedirs(d, exist_ok=True)
    R = {"probe": {"caps": {"reasoning_effort_levels": ["low", "high"]}, "tools_usable": True, "nothink": {}}, "fit": {"chosen": {"ctx": 65536}}, "speed": {"final_args": ["-c", "65536"], "env": {}}}
    p = os.path.join(d, "report.json"); R = json.load(open(p)) if os.path.exists(p) else R; json.dump(R, open(p, "w"))
    json.dump({"id": a[a.index("--id") + 1], "label": "x", "server": {"build": a[a.index("--build") + 1], "model": a[1], "args": [], "env": R["speed"]["env"]}, "measured": {"prose_tps": 50}}, open(os.path.join(d, "card.json"), "w")); print("ok")
''')
def mode(**k): put(r"lab\mode.json", json.dumps(dict({"speed": {}}, **k)))
def sett(**k): put(r"st\settings.json", json.dumps(dict({"publishers": ["Trusted"], "keepFreeGb": 1}, **k)))
mode(); sett(); put(r"st\known.json", '[{"id":"claude-opus-5-5"},{"id":"gpt-6.2-sol"},{"id":"gpt-6-luna"}]')
env = dict(os.environ, OD_LLM=R, UPD_TEST="1", UPD_STATE=J("st"), UPD_GH=B, UPD_HF=B, UPD_NPM=B, UPD_NODE=NODE, UPD_IMAGE="no-such-server.exe", OD_FAKE_PC=J("pc.json"), UPD_LINE='{"online": true, "metered": false}'); env.pop("UPD_CARDS", None); env.pop("UPD_MODELS", None)
def run(*a):
    p = subprocess.run([sys.executable, os.path.join(HERE, "updates.py"), *a], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=300); run.err = p.stderr; run.ev = [json.loads(l) for l in p.stdout.splitlines()] if a[0] != "view" else []; return json.loads(p.stdout) if a[0] == "view" else p.returncode
def cj(i): return json.load(open(J("app", "cards", i + ".json")))
def zipf(files):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as f: [f.writestr(k, v) for k, v in files.items()]
    return b.getvalue()
def free_port():
    with socket.socket() as s: s.bind(("127.0.0.1", 0)); return s.getsockname()[1]
def up(p):
    with socket.socket() as s: s.settimeout(0.5); return s.connect_ex(("127.0.0.1", p)) == 0
def V(): return run("view")
def F(v, i): return next((f for f in v["finds"] if f["id"] == i), {})
try:
    ok("check runs", run("check") == 0, (run.ev, run.err)); v = V()
    ok("no check failed", not v["errors"], v["errors"]); e = v["engine"]
    ok("engine: newest settled release, not today's", (e.get("latest") or {}).get("tag") == "b200" and e["status"] == "available", e)
    ok("pi: newest settled version, not the one from today", v["clis"]["pi"]["latest"] == "1.2.0" and v["clis"]["pi"]["status"] == "available", v["clis"])
    ok("claude current", v["clis"]["claude"]["status"] == "current", v["clis"])
    ok("newer Claude model found in the CLI, older and dated ones not", [m["id"] for m in v["newModels"]] == ["claude-opus-9-1"], v["newModels"])
    m = v["mine"][r"models\glimmer15\old.gguf"]; ok("local model: replaced upload seen, but not taken as ours without proof", m["status"] == "available" and not m["verified"], m)
    ok("new model from a trusted maker found", F(v, "Trusted/Star-30B-A3B-GGUF").get("status") == "found", v["finds"])
    # the settings file cut in half: the last good copy counts, and without one nothing is fetched by itself (it was: all of it, as on a new PC)
    s = J(r"st\settings.json"); good = open(s).read(); say = [sys.executable, "-c", "import sys, json; sys.path.insert(0, sys.argv[1]); import updates as U; print('=' + json.dumps(U.settings()))", HERE]
    read = lambda: json.loads(subprocess.run(say, capture_output=True, text=True, env=env, timeout=60).stdout.split("=", 1)[1])
    open(s, "w").write(good[:len(good) // 2]); d = read(); ok("damaged settings: nothing by itself", not any(v for k, v in d.items() if k.startswith("auto")) and d["check"], d)
    open(s + ".bak", "w").write(json.dumps({"autoEngine": False})); d = read(); ok("... and the last good copy counts", d["autoNew"] and not d["autoEngine"], d); os.remove(s + ".bak"); open(s, "w").write(good)
    ok("stranger's model only listed", F(v, "Stranger/Moon-GGUF").get("status") == "listed", v["finds"])
    for lic, why in (("license:other", "maker's own"), ("license:cc-by-nc-4.0", "cc-by-nc-4.0"), ("", "names no licence")):
        W["lic"] = lic; run("check", "new"); f = F(V(), "Trusted/Star-30B-A3B-GGUF"); ok("a model that %s is only listed, with the reason" % (why if "names" in why else "has %s licence" % why), f.get("status") == "listed" and why in f["why"], f)
    sett(anyLicence=True); run("check", "new"); ok("unless the owner's setting says otherwise", F(V(), "Trusted/Star-30B-A3B-GGUF").get("status") == "found"); sett(); del W["lic"]; run("check", "new"); ok("an open licence is fetched by itself as before", F(V(), "Trusted/Star-30B-A3B-GGUF").get("status") == "found")
    ok("builds without safety training never appear", not any(re.search("Uncensored|Quiet", f["id"]) for f in v["finds"]))
    ok("gated model not listed", not F(v, "Trusted/Gate-GGUF"))
    ok("such a build cannot be fetched by hand either", run("download", "Trusted/Star-Uncensored-GGUF") == 1)
    W["gh"] = "limit"; run("check", "engine"); v = V(); ok("rate limit: earlier result kept, reason shown", "wait" in v["errors"].get("engine", "") and v["engine"]["status"] == "available", v["errors"]); W["gh"] = "ok"; run("check", "engine")
    # Codex: never here by itself; put here by Update; a version whose shell cannot be switched off is not taken
    cx = lambda: V()["clis"]["codex"]; cv = lambda: json.load(open(J(r"runtime\codex\node_modules\@openai\codex\package.json")))["version"]
    ok("Codex: found, and not put here by itself", cx()["status"] == "absent" and cx()["latest"] == "0.7.0" and not os.path.exists(J("runtime", "codex")), cx())
    ok("Codex: Update puts it here", run("install", "codex") == 0 and cv() == "0.7.0" and cx()["status"] == "current", (cx(), run.ev[-3:], run.err))
    m = [(m["id"], m["label"]) for m in V()["newModels"] if m["provider"] == "codex"]; ok("Codex: a newer model of a known kind is offered; hidden, older and unknown ones are not", m == [("gpt-6.9-sol", "GPT-6.9 Sol")], m)
    for v, why in (("0.8.0", "no longer says"), ("0.9.0", "leaves it on")):
        W["codex"] = v; run("check", "cli"); ok("Codex: a version that %s is not taken, the one before stays" % why, cx()["status"] == "available" and run("install", "codex") == 1 and cv() == "0.7.0" and cx()["status"] == "failed" and "shell" in cx()["why"], (cx(), run.ev[-3:]))
    json.dump({"args": ["-c", "features.shell_tool=false", "-c", "features.gone=false"], "off": ["shell_tool", "hooks"]}, open(os.path.join(env["UPD_STATE"], "codex.json"), "w"))
    for v, why, what in (("0.10.0", "refuses a setting Vabrik gives it", "features.gone"), ("0.11.0", "keeps another tool of its own on", "(hooks)"), ("0.12.0", "has dropped a setting", "(approval_policy)")):
        W["codex"] = v; run("check", "cli"); ok("Codex: a version that %s is not taken, and it says which" % why, run("install", "codex") == 1 and cv() == "0.7.0" and what in cx()["why"], (cx(), run.ev[-3:]))
    W["codex"] = "0.7.0"; ok("Codex: with the same settings the one that takes them is", run("check", "cli") == 0 and cv() == "0.7.0" and cx()["status"] != "absent", cx())
    # CLI
    ok("pi installs", run("install", "pi") == 0, (run.ev[-3:], run.err)); v = V()
    ok("pi is the new version", json.load(open(J(r"pi\node_modules\@earendil-works\pi-coding-agent\package.json")))["version"] == "1.2.0" and v["clis"]["pi"]["current"] == "1.2.0")
    h = [x for x in v["history"] if x.get("kind") == "cli"][-1]; ok("pi goes back", run("rollback", str(h["n"])) == 0 and json.load(open(J(r"pi\node_modules\@earendil-works\pi-coding-agent\package.json")))["version"] == "1.1.0", run.ev)
    ok("a version you went back from is not put on again by itself", (run("check", "cli"), run("auto", "install"))[1] == 0 and V()["clis"]["pi"]["current"] == "1.1.0", V()["clis"])
    os.rename(J(r"pi\node_modules"), J(r"pi\keep")); run("ignore", "x"); ok("a swap that was cut off is mended", os.path.exists(J(r"pi\node_modules\@earendil-works"))); shutil.rmtree(J(r"pi\node_modules")); os.rename(J(r"pi\keep"), J(r"pi\node_modules"))
    W["pi"] = "1.3.0"; run("check", "cli"); ok("a pi that does not work with the extensions is refused, the old one stays", run("install", "pi") == 1 and V()["clis"]["pi"]["status"] == "failed" and json.load(open(J(r"pi\node_modules\@earendil-works\pi-coding-agent\package.json")))["version"] == "1.1.0", run.ev[-2:])
    # engine
    good = W["engine"]; W["engine"] = ("b200", SLIP, sha(SLIP)); st = json.load(open(J(r"st\state.json"))); st["engine"] = {}; put(r"st\state.json", json.dumps(st)); run("check", "engine")
    ok("archive that writes outside its folder refused", run("download", "engine") == 1 and not os.path.exists(os.path.join(os.path.dirname(R), "evil.txt")), run.ev[-2:]); W["engine"] = good; [os.remove(J("dl", "engine", f)) for f in os.listdir(J("dl", "engine"))]
    st = json.load(open(J(r"st\state.json"))); st["engine"] = {}; put(r"st\state.json", json.dumps(st)); run("check", "engine")
    ok("engine downloads and unpacks beside the old one", run("download", "engine") == 0 and os.path.exists(J("llama.cpp-rocm-b200", "llama-server.exe")) and os.path.exists(J("llama.cpp-rocm-b100")), run.ev[-2:])
    os.remove(J(r"state\qwen-mode.on")); run("trial", "engine"); ev = run.ev; ok("no test while model mode is off", V()["engine"]["status"] == "downloaded" and any(x["ev"] == "wait" for x in ev), ev[-3:]); put(r"state\qwen-mode.on", "")
    mode(garbles=["llama.cpp-rocm-b200"]); run("trial", "engine"); ok("engine that gives wrong answers is refused", V()["engine"]["status"] == "failed" and cj("one")["server"]["build"].endswith("b100"), V()["engine"])
    def again(): s = json.load(open(J(r"st\state.json"))); s["engine"].update(status="downloaded", results={}, tested=0); put(r"st\state.json", json.dumps(s))
    again(); mode(speed={"llama.cpp-rocm-b200": 80}); run("trial", "engine"); ok("slower engine is refused", V()["engine"]["status"] == "failed", V()["engine"])
    again(); sett(autoEngine=False); mode(speed={"llama.cpp-rocm-b200": 120}); run("trial", "engine"); ok("with auto off a better engine waits for the owner", V()["engine"]["status"] == "passed" and cj("one")["server"]["build"].endswith("b100"))
    sett(); run("install", "engine"); ok("engine goes to every tested card, nothing else in the card changes", all(cj(c)["server"]["build"].endswith("b200") for c in ("one", "two")) and cj("one")["keep"] == 7); ok("own build left alone", cj("mine")["server"]["build"].endswith("alpha"))
    h = [x for x in V()["history"] if x.get("kind") == "card"][-1]; run("rollback", str(h["n"])); ok("engine undo", cj("one")["server"]["build"].endswith("b100") and V()["engine"]["status"] == "held"); run("check", "engine"); ok("an undone engine is not offered again", V()["engine"]["status"] == "held", V()["engine"])
    ok("undo works once", run("rollback", str(h["n"])) == 1)
    # models
    i = "Trusted/Star-30B-A3B-GGUF"; W["drop"] = 2
    sett(monthlyGb=0); run("download", "Trusted/Broken-GGUF"); ok("wrong checksum: thrown away", F(V(), "Trusted/Broken-GGUF")["status"] == "failed" and not any("broken" in f for _, _, fs in os.walk(J("models")) for f in fs), F(V(), "Trusted/Broken-GGUF"))
    run("auto", "download"); ok("monthly limit holds for automatic downloads", F(V(), i)["status"] == "found", F(V(), i)); sett(newPerWeek=1)
    s = json.load(open(J(r"st\state.json"))); s["hold"] = {}; put(r"st\state.json", json.dumps(s)); run("auto", "download"); v = V(); f = F(v, i); ok("best new model is fetched by itself, through dropped connections", f["status"] == "downloaded" and open(os.path.join(R, f["model"]), "rb").read() == GOOD, (f, run.ev[-3:]))
    ok("the download is counted", v["monthGb"] >= 0 and any("Star" in x["what"] for x in v["ledger"])); run("auto", "download"); ok("one new model a week; strangers never by themselves", all(x["status"] != "downloaded" for x in V()["finds"] if x["id"] != i))
    run("auto", "trial"); f = F(V(), i); ok("a file without a chat template is not tested blind", f["status"] == "failed" and "chat template" in f["why"], (f["status"], f.get("why"))); W["tpl"] = True; run("trial", i)
    ok("the makers' template is put beside the file and used", b"messages" in open(J(os.path.dirname(F(V(), i)["model"]), "chat_template.jinja"), "rb").read() and "--template" in open(J("lab", "calibrate", "args.txt")).read())
    v = V(); f = F(v, i); ok("trial: 40 problems, a verdict, no change to the model list", f["status"] == "tested" and f["suite"]["n"] == 40 and f["verdict"] and not os.path.exists(J("app", "cards", f["card"] + ".json")), (f, run.ev[-4:], run.err))
    run("add", i); ok("added only when asked", os.path.exists(J("app", "cards", F(V(), i)["card"] + ".json"))); ok("files in use are not deleted", run("drop", i) == 1 and os.path.exists(os.path.join(R, f["model"])))
    os.remove(J("app", "cards", f["card"] + ".json")); ok("files deleted when asked", run("drop", i) == 0 and not os.path.exists(os.path.join(R, f["model"]))); ok("the owner's own model files cannot be dropped", run("drop", r"models\glimmer15\old.gguf") == 1 and os.path.exists(J(r"models\glimmer15\old.gguf")))
    k = r"models\glimmer15\old.gguf"; ok("newer upload fetched beside the old file", run("download", k) == 0 and os.path.exists(J("models", "glimmer15", "upd-" + sha(NEWER)[:8], "old.gguf")) and open(J(k), "rb").read() == OLD, run.ev[-2:])
    mode(); run("trial", k); ok("newer upload used by the cards after its test", all("upd-" in cj(c)["server"]["model"] for c in ("one", "two", "mine")), V()["mine"]); h = [x for x in V()["history"] if x.get("kind") == "card"][-1]; run("rollback", str(h["n"])); ok("and undone", cj("one")["server"]["model"] == k)
    # ---- another engine for one model, picked by the owner
    def E(i): return next(x for x in V()["engines"]["cards"] if x["id"] == i)
    def ran(): return [json.loads(l) for l in open(J("lab", "ran.jsonl"))]
    def raw(i): return open(J("app", "cards", i + ".json"), "rb").read()
    def week(): s = json.load(open(J(r"st\state.json"))); s["engine"]["tested"] = 0; put(r"st\state.json", json.dumps(s))       # a build comes out every hour: only one a week is tried
    def undo(what): h = [x for x in V()["history"] if x["what"] == what and x.get("kind") == "card" and not x.get("undone")][-1]; return run("rollback", str(h["n"]))
    R100, R200, V50 = "llama.cpp-rocm-b100", "llama.cpp-rocm-b200", "llama.cpp-vulkan-b50"
    put(V50 + r"\llama-server.exe", "b50"); put(V50 + r"\help.txt", "----- common params -----\n\n-h,    --help, --usage                  print usage\n-c,    --ctx-size N                     size (see --odd)\n-np,   --parallel N                     slots\n-dev,  --device <dev1,dev2,..>          devices\n"); put(r"llama.cpp-cuda-b9\llama-server.exe", "b9")
    c = cj("one"); c["server"].update(args=["-c", 1, "--device", "ROCm0", "--odd", "-5", "x", "-np", "1"], env={"GGML_CUDA_DISABLE_GRAPHS": "1", "OTHER": "2"}); put(r"app\cards\one.json", json.dumps(c)); first = cj("one"); v = V()["engines"]
    ok("engines: every local model with its engine in plain words", E("one")["name"] == "AMD ROCm, b100" and E("one")["here"] and not E("one")["picked"] and "your own" in E("mine")["name"] and not E("mine")["here"], v)
    ok("engines: only what is here and runs on this PC is offered; the rest that would run is named", [x["build"] for x in v["options"]] == [R200, R100, V50] and v["none"] == ["Processor only"], v)
    before = raw("one"); n0 = len(ran()); no = [run("engine", "one", x) for x in ("..\\" + V50, "../" + V50, J(V50), "C:" + V50, V50 + "\n", "llama.cpp-vulkan-b51", "llama.cpp-cuda-b9", "llama.cpp-cpu-b1", "models", "", R100)] + [run("engine", "..\\one", V50), run("engine", "nobody", V50), run("engine-use", "one")]
    ok("engines: another folder, a path, an engine for another card or the one in use is refused, and nothing runs", all(x == 1 for x in no) and len(ran()) == n0 and raw("one") == before and not E("one")["try"], no)
    mode(garbles=[V50]); ok("engine that answers wrongly: said so, the old one stays", run("engine", "one", V50) == 0 and E("one")["try"]["status"] == "bad" and "misread" in E("one")["try"]["why"] and "stays on AMD ROCm, b100" in E("one")["try"]["why"] and raw("one") == before and run("engine-use", "one") == 1, E("one"))
    mode(dead=[V50]); run("engine", "one", V50); t = E("one")["try"]; ok("engine that does not start: said so with the reason from its log, the old one stays", t["status"] == "bad" and "did not start" in t["why"] and "unknown model architecture" in t["why"] and raw("one") == before, t)
    mode(stops=[V50]); run("engine", "one", V50); ok("engine that stops while it is measured: the same", E("one")["try"]["status"] == "bad" and raw("one") == before, E("one"))
    mode(speed={V50: 50}); n0 = len(ran()); ok("another engine is tried", run("engine", "one", V50) == 0, (run.ev[-3:], run.err)); t = E("one")["try"]; two = ran()[n0:]
    ok("both are measured, one line each, and nothing has changed yet", t["status"] == "ready" and len(t["lines"]) == 2 and t["lines"][0].startswith("AMD ROCm, b100: writes code at 100 tokens/s") and t["lines"][1].startswith("Vulkan, b50: writes code at 50 tokens/s") and "10.0 GB on the graphics card" in t["lines"][1] and "2.0 GB of main" in t["lines"][1] and "50% slower" in t["verdict"] and raw("one") == before, t)
    ok("options the other engine does not know are left out for it, and named", [x["build"] for x in two] == [R100, V50] and two[0]["args"] == first["server"]["args"] and two[1]["args"] == ["-c", 1, "-np", "1"] and two[1]["env"] == {"OTHER": "2"} and t["dropped"] == ["--device", "--odd", "GGML_CUDA_DISABLE_GRAPHS"] and not t["back"], (two, t))
    run("engine-keep", "one"); ok("keep the current one", not E("one")["try"] and raw("one") == before and run("engine-use", "one") == 1)
    run("engine", "one", V50); c = cj("one"); c["server"]["args"][1] = 2; put(r"app\cards\one.json", json.dumps(c)); ok("a card changed since its test is not switched on the old result", run("engine-use", "one") == 1 and not E("one")["try"] and cj("one")["server"]["build"] == R100); put(r"app\cards\one.json", before)
    os.remove(J(r"state\qwen-mode.on")); run("engine-keep", "one"); run("engine", "one", V50); ok("while the card is taken it waits and says why", E("one")["try"]["status"] == "waits" and "model mode" in E("one")["try"]["why"], E("one")); put(r"state\qwen-mode.on", "")
    run("auto", "install"); a = E("one")["try"]["status"]; sett(autoNew=False, autoMine=False); s = json.load(open(J(r"st\state.json"))); s["checked"] = {k: int(time.time() * 1000) for k in ("engine", "cli", "mine", "new")}; put(r"st\state.json", json.dumps(s)); run("auto", "trial"); ok("and goes on by itself when tests may run", a == "waits" and E("one")["try"]["status"] == "ready" and raw("one") == before, (a, E("one"), run.ev[-3:]))
    n0 = len(os.listdir(J("st", "backup"))); time.sleep(1.1); ok("Use it", run("engine-use", "one") == 0, run.ev[-2:]); c = cj("one"); w = dict(first["server"], build=V50, args=["-c", 1, "-np", "1"], env={"OTHER": "2"})
    ok("only the engine and what it does not know change on the card, and the card from before is kept", c["server"] == w and {k: x for k, x in c.items() if k != "server"} == {k: x for k, x in first.items() if k != "server"} and len(os.listdir(J("st", "backup"))) == n0 + 1 and E("one")["picked"] and E("one")["name"] == "Vulkan, b50" and E("one")["try"]["status"] == "used", (c, E("one")))
    ok("the owner is told what was left out", "--odd" in V()["history"][-1]["text"] and "before: AMD ROCm, b100" in V()["history"][-1]["text"], V()["history"][-1])
    # the updater keeps the kind that was picked
    W["engine"] = ("b300", z("b300"), sha(z("b300"))); week(); W["hits"].clear(); run("check", "engine"); v = V(); m = v["moreEngines"].get("vulkan") or {}
    ok("the picked kind is kept current too, with one look at GitHub", m.get("status") == "available" and m["latest"]["tag"] == "b300" and v["engine"]["status"] == "available" and v["engine"]["kind"] == "rocm" and len([x for x in W["hits"] if x.startswith("/repos/")]) == 1, (m, v["engine"], W["hits"]))
    mode(); [(run("download", k), run("trial", k)) for k in ("engine", "engine:vulkan")]; ok("a newer ROCm goes to the ROCm model, a newer Vulkan to the Vulkan one, never across", cj("two")["server"]["build"] == "llama.cpp-rocm-b300" and cj("one")["server"] == dict(w, build="llama.cpp-vulkan-b300") and E("one")["picked"], (cj("one"), cj("two"), V()["moreEngines"], run.ev[-3:]))
    ok("undoing the newer Vulkan leaves ROCm's updates alone", undo("engine") == 0 and cj("one")["server"]["build"] == V50 and V()["moreEngines"]["vulkan"]["status"] == "held" and V()["engine"]["status"] == "current", V()["moreEngines"])
    s = json.load(open(J(r"st\state.json"))); s["engine"].update(status="passed", good=["one", "two"]); put(r"st\state.json", json.dumps(s)); run("install", "engine"); ok("a ROCm that was tested before the pick does not take the model back", cj("one")["server"]["build"] == V50, cj("one"))
    run("engine", "one", "llama.cpp-rocm-b300"); t = E("one")["try"]; ok("back on ROCm, its options come back", t["status"] == "ready" and t["back"] == ["--device", "--odd", "GGML_CUDA_DISABLE_GRAPHS"] and not t["dropped"] and ran()[-1]["args"] == first["server"]["args"] and ran()[-1]["env"] == first["server"]["env"], (t, ran()[-1])); run("engine-keep", "one")
    ok("Undo puts the card back as it was", undo("pick") == 0 and cj("one") == first and not E("one")["picked"] and not E("one")["try"], cj("one")); run("check", "engine"); ok("and Vulkan is no longer followed", not V()["moreEngines"], V()["moreEngines"])
    # an older build of the same kind
    put(r"llama.cpp-rocm-b250\llama-server.exe", "b250"); run("engine", "two", "llama.cpp-rocm-b250"); run("engine-use", "two"); s = json.load(open(J(r"st\state.json"))); s["engine"] = {}; put(r"st\state.json", json.dumps(s)); run("check", "engine"); a = V()["engine"]["status"]; run("download", "engine"); run("trial", "engine")
    ok("an older build that was picked is not replaced by the one passed over, other models get that one", a == "available" and cj("two")["server"]["build"] == "llama.cpp-rocm-b250" and cj("one")["server"]["build"] == "llama.cpp-rocm-b300", (a, cj("one"), cj("two"), V()["engine"]))
    c = cj("one"); os.remove(J(r"app\cards\one.json")); s = json.load(open(J(r"st\state.json"))); s["engine"] = {}; put(r"st\state.json", json.dumps(s)); run("check", "engine"); e = V()["engine"]; ok("and it is not offered when only that model is left", e["status"] == "current" and "passed over b300" in e["why"], e); put(r"app\cards\one.json", json.dumps(c))
    W["engine"] = ("b400", z("b400"), sha(z("b400"))); week(); run("check", "engine"); run("download", "engine"); run("trial", "engine"); ok("but by a newer one of its kind", cj("two")["server"]["build"] == "llama.cpp-rocm-b400" and E("two")["picked"], (cj("two"), V()["engine"]))
    ok("an engine that Undo still needs is not deleted", os.path.exists(J("llama.cpp-rocm-b300")) and undo("engine") == 0 and undo("pick") == 0 and cj("two")["server"]["build"] == "llama.cpp-rocm-b300", (os.listdir(R), cj("two")))
    run("engine", "mine", V50); t = E("mine")["try"]; ok("a model whose engine is gone can still be given another", t["status"] == "ready" and "no longer on this PC" in t["lines"][0] and run("engine-use", "mine") == 0 and cj("mine")["server"]["build"] == V50 and undo("pick") == 1, (t, run.ev[-2:]))
    card("path", "..\\" + os.path.basename(R) + "\\" + V50); n0 = len(ran()); run("engine", "path", "llama.cpp-rocm-b250"); ok("an engine outside the app's folder on a card is never started", [x["build"] for x in ran()[n0:]] == ["llama.cpp-rocm-b250"] and not E("path")["here"], (ran()[n0:], E("path")))
    s = json.load(open(J(r"st\state.json"))); s["mine"][k].update(status="downloaded", result={}); put(r"st\state.json", json.dumps(s)); ok("nor when a newer model file is tested", run("trial", k) == 1 and V()["mine"][k]["status"] == "failed" and "not a folder of Vabrik" in V()["mine"][k]["why"] and not any(".." in x["build"] for x in ran()), V()["mine"][k]); os.remove(J(r"app\cards\path.json"))
    mode(dead=[R100]); card("one"); run("engine", "one", V50); t = E("one")["try"]; ok("and so can one whose engine does not work", t["status"] == "ready" and "does not run" in t["lines"][0] and t["verdict"] == "It works on Vulkan, b50.", t); mode(); W["engine"] = good
    # AMD's engine is only the one for this PC when all it needs is here
    ks = lambda: (run("scan"), [e["kind"] for e in V()["pc"]["engines"]])[1]; lost = lambda f: os.rename(J("rocm-10.0", "bin", f), J("gone")); found = lambda f: os.rename(J("gone"), J("rocm-10.0", "bin", f))
    ok("AMD's engine comes first with its libraries here", ks() == ["rocm", "vulkan", "cpu"] and not V()["pc"].get("later"), V()["pc"]); lost("origami.dll"); p = (ks(), V()["pc"])
    ok("one library missing: Vulkan first, and AMD's is listed with the reason", p[0] == ["vulkan", "cpu"] and p[1]["kind"] == "vulkan" and p[1]["later"][0]["kind"] == "rocm" and "origami.dll" in p[1]["later"][0]["why"], p)
    ok("and that engine is not fetched", run("setup", '{"engine": "rocm", "models": []}') == 1); s = json.load(open(J(r"st\state.json"))); s["pc"]["engines"].insert(0, {"kind": "rocm"}); s["engine"]["latest"] = {"kind": "rocm", "tag": "b900", "n": 900, "url": B, "size": 1, "sha": "0" * 64, "name": "x.zip", "rocm": "10.0"}; put(r"st\state.json", json.dumps(s)); put(r"st\settings.json", '{"engineKind": "rocm"}')
    ok("not even when it was found before the library went", run("download", "engine") == 1 and "origami.dll" in run.ev[-1]["text"] and not os.path.exists(J("llama.cpp-rocm-b900")), run.ev[-2:]); sett(newPerWeek=1); found("origami.dll")
    lost(r"rocblas\library\TensileLibrary_lazy_gfx1102.dat"); ok("the libraries without the kernels do not count: the engine would list the card and die on a model", ks() == ["vulkan", "cpu"] and "rocblas" in V()["pc"]["later"][0]["why"], V()["pc"]); found(r"rocblas\library\TensileLibrary_lazy_gfx1102.dat")
    os.rename(J("rocm-10.0"), J("elsewhere")); path = env["PATH"]; k = ks(); env["PATH"] = J(r"elsewhere\bin") + os.pathsep + path; ok("libraries on PATH count too", k == ["vulkan", "cpu"] and ks() == ["rocm", "vulkan", "cpu"], V()["pc"]); env["PATH"] = path; os.rename(J("elsewhere"), J("rocm-10.0")); run("scan")
    # ---- a PC that has nothing yet: another graphics card, no engine, no model
    R2 = R; R = os.path.join(R2, "new"); os.makedirs(R); W["cuda"] = True; W["drop"] = 0; shutil.copytree(os.path.join(R2, "lab"), J("lab")); put("llmroot.py", ""); shutil.rmtree(J("lab", "calibrate", "try-star-30b-a3b"), ignore_errors=True)
    PC = {"cards": [{"name": "Intel(R) UHD Graphics 770", "vendor": "intel", "gb": 0.1, "driver": "1"}, {"name": "NVIDIA GeForce RTX 4070", "vendor": "nvidia", "gb": 12.0, "driver": "581.2", "cap": "8.9"}], "ramGb": 31.8, "ramFreeGb": 20, "cpu": "x", "cores": 8, "threads": 16, "arch": "AMD64", "drive": "D:", "diskFreeGb": 300}
    def newpc(**k): put("pc.json", json.dumps(dict(PC, **k)))
    newpc(); env.update(OD_LLM=R, UPD_STATE=J("st"), OD_FAKE_PC=J("pc.json")); sett(newPerWeek=1); mode()
    ok("scan: the NVIDIA card counts, not the built-in one; its own engine first", run("scan") == 0 and [e["kind"] for e in V()["pc"]["engines"]] == ["cuda", "vulkan", "cpu"] and V()["pc"]["cuda"] == "13", V().get("pc"))
    ok("suggestions", run("suggest") == 0, (run.ev, run.err)); l = V()["setup"]["suggest"]["list"]; ids = [x["id"] for x in l]
    ok("suggested: only from the list of publishers, none without safety training, none gated", i in ids and not [x for x in ids if re.search("Stranger|Uncensored|Quiet|Gate", x)], ids)
    ok("a setup can only take what was suggested", run("setup", json.dumps({"engine": "cuda", "models": ["Stranger/Moon-GGUF"]})) == 1 and run("setup", json.dumps({"engine": "rocm", "models": []})) == 1)
    env["UPD_STATE"] = J("st-empty"); had, W["codex"] = W["codex"], "0.7.0"; ok("a new PC with nothing looked up yet (no state at all): Install finds the newest version itself and puts it there", not os.path.exists(J("st-empty")) and not os.path.exists(J("runtime", "codex")) and run("install", "codex") == 0 and V()["clis"]["codex"]["status"] == "current" and cv() == V()["clis"]["codex"]["latest"], (run.ev[-3:], run.err))
    ok("and pressed once more, it says that there is nothing newer", run("install", "codex") == 1 and "nothing newer" in run.ev[-1].get("text", ""), run.ev[-3:]); shutil.rmtree(J("runtime", "codex")); env["UPD_STATE"] = J("st"); W["codex"] = had
    ok("a PC without the command lines: the check gets through, and nothing puts them there by itself", run("check", "cli") == 0 and not V()["errors"].get("cli") and {c["status"] for c in V()["clis"].values()} == {"absent"} and run("auto", "install") == 0 and not os.path.exists(J("runtime", "claude")), (V()["clis"], run.ev[-3:]))
    was = W["pi"]; W["pi"] = "1.2.0"; run("check", "cli"); ok("and Update puts one there that was never there", run("install", "pi") == 0 and json.load(open(J(r"pi\node_modules\@earendil-works\pi-coding-agent\package.json")))["version"] == "1.2.0" and V()["clis"]["pi"]["status"] == "current", (V()["clis"], run.ev[-3:])); W["pi"] = was
    n0 = len(W["hits"]); run("suggest", "vulkan"); ok("another engine asks Hugging Face nothing twice", len(W["hits"]) == n0, W["hits"][n0:])
    W["tpl"] = False; ok("setup says so when no model worked", run("setup", json.dumps({"engine": "cuda", "models": [i]})) == 1 and V()["setup"]["run"]["results"][i]["ok"] is False, (V()["setup"].get("run"), run.ev[-3:], run.err))
    ok("NVIDIA's engine and its run-time files end up in one folder", sorted(os.listdir(J("llama.cpp-cuda-b200"))) == ["cublas64.dll", "ggml.dll", "llama-server.exe"], os.listdir(R))
    W["tpl"] = True; ok("setup: engine, model, measuring and card in one go", run("setup", json.dumps({"engine": "cuda", "models": [i]})) == 0 and V()["setup"]["run"]["done"] and len(os.listdir(J("app", "cards"))) == 1, (V()["setup"].get("run"), run.ev[-4:], run.err))
    f = F(V(), i); ok("the model was measured for this card, and the long test left for later", f["status"] == "added" and not f.get("suite") and "--vram-limit 11427" in open(J("lab", "calibrate", "args.txt")).read(), (f, open(J("lab", "calibrate", "args.txt")).read()))
    put(r"llama.cpp-vulkan-b200\llama-server.exe", "b200"); run("engine", f["card"], "llama.cpp-vulkan-b200"); ok("a model from the setup can be given another engine", run("engine-use", f["card"]) == 0 and cj(f["card"])["server"]["build"] == "llama.cpp-vulkan-b200", run.ev[-3:])
    run("trial", i); ok("the long test afterwards keeps the engine picked for it", cj(f["card"])["server"]["build"] == "llama.cpp-vulkan-b200", cj(f["card"])); f = F(V(), i); ok("the long test afterwards keeps the model in the list", f["status"] == "added" and f["suite"]["n"] == 40 and "of 40" in json.load(open(J("app", "cards", f["card"] + ".json")))["description"], (f, run.ev[-3:]))
    s = json.load(open(J(r"st\state.json"))); s["setup"]["run"].update(done=False, results={}); s["finds"][i].update(status="chosen"); put(r"st\state.json", json.dumps(s)); run("auto", "check,install"); ok("a setup that was cut off waits for its turn", not V()["setup"]["run"]["done"])
    run("auto", "check,download,install,trial"); ok("and goes on by itself", V()["setup"]["run"]["done"], (V()["setup"]["run"], run.ev[-3:]))
    # stopping, waiting, choosing again
    def edit_state(fn): s = json.load(open(J(r"st\state.json"))); fn(s); put(r"st\state.json", json.dumps(s))
    RUN = lambda: V()["setup"]["run"]; ALL = "check,download,install,trial"; b0 = "Trusted/Broken-GGUF"; crd = lambda: json.load(open(J("app", "cards", F(V(), i)["card"] + ".json")))
    def half(s): s["setup"]["run"].update(done=False, results={}, models=[i]); s["finds"][i].update(status="chosen")
    def alone():
        """by itself for as long as it finds something to do (one thing at a time), as the app does it"""
        for n in range(8):
            run("auto", ALL)
            if not run.ev[-1].get("did"): return
    edit_state(half); run("setup-stop"); r = RUN(); alone(); ok("stopped by the owner: nothing goes on by itself, also not after a restart", r["stopped"] and not RUN()["done"] and F(V(), i)["status"] == "chosen", (RUN(), run.ev))
    edit_state(lambda s: s["finds"][i].update(status="downloading")); alone(); ok("nor does what it had begun, by another way", F(V(), i)["status"] == "downloading", run.ev)
    ok("the owner goes on", run("setup") == 0 and RUN()["done"] and not RUN()["stopped"] and F(V(), i)["status"] == "added", (RUN(), run.ev[-3:]))
    edit_state(half); put("qwen-mode.ps1", ""); run("auto", ALL); v = V(); r = v["setup"]["run"]; ok("a setup that has to wait says why, and that stays", not r["done"] and not r["stopped"] and "model mode is off" in r["why"] and v["hold"]["setup"] > time.time() * 1000 + 1.6e6, (r, v["hold"]))
    os.remove(J("qwen-mode.ps1")); run("auto", ALL); ok("by itself it tries again only after a while", not RUN()["done"], RUN()); edit_state(lambda s: s["hold"].update(setup=1)); run("auto", ALL); ok("and then it does, and the reason is gone", RUN()["done"] and not RUN()["why"], RUN())
    edit_state(half); edit_state(lambda s: s["hold"].update(setup=int(time.time() * 1000) + 10 ** 6)); ok("the owner's own click does not wait for that", run("setup") == 0 and RUN()["done"], RUN())
    # a model is started or Vabrik closes while a setup downloads: the updater is ended through its stdin, and notes that it goes on
    def cut():
        """a setup that is ended in the middle of its download; then what it left behind"""
        edit_state(half); edit_state(lambda s: (s["finds"][i].pop("model", None), s["setup"]["run"].update(card=False, why=""))); [os.remove(os.path.join(d, x)) for d, _, l in os.walk(J("models")) for x in l if x == gone]
        W["slow"] = True; p = subprocess.Popen([sys.executable, os.path.join(HERE, "updates.py"), "setup"], env=dict(env, UPD_WATCH="1"), stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); n = len(W["hits"]); t0 = time.time()
        while time.time() - t0 < 30 and not any("/resolve/" in x for x in W["hits"][n:]): time.sleep(0.05)
        a = json.load(open(J(r"st\state.json")))["setup"]["run"]; p.stdin.close(); p.wait(30); W["slow"] = False; return a, RUN()
    gone = os.path.basename(F(V(), i).get("model") or F(V(), i)["parts"][0]["path"])
    a, b = cut(); ok("a setup that is ended while it downloads is not over: it goes on by itself", a["step"] == "download" and not a.get("card") and b.get("card") and not b["done"] and not b["stopped"] and b["why"], (a, b))
    run("setup-stop"); b = RUN(); ok("unless the owner pressed Stop", b["stopped"], b)
    ok("and it goes on to its end when it is asked to", run("setup") == 0 and RUN()["done"] and not RUN().get("card") and F(V(), i)["status"] == "added", (RUN(), run.ev[-3:]))
    run("suggest"); ids = [x["id"] for x in V()["setup"]["suggest"]["list"]]
    def part(s): s["setup"]["run"].update(done=False, results={}, models=[i, b0]); s["finds"][i].update(status="testing"); s["finds"][b0] = dict(id=b0, name="Broken", maker="Trusted", parts=[], size=1, status="downloading", dir=r"models\trusted-broken")
    edit_state(part); c0 = crd(); ok("choosing again ends it; what is finished stays, what was begun is kept and rests", run("setup-end") == 0 and RUN()["done"] and RUN()["ended"] and F(V(), i)["status"] == "added" and crd() == c0 and F(V(), b0)["status"] == "paused", (RUN(), F(V(), i), F(V(), b0)))
    n0 = len(W["hits"]); alone(); ok("and nothing fetches it by itself", F(V(), b0)["status"] == "paused" and not [x for x in W["hits"][n0:] if "roken" in x], run.ev); edit_state(lambda s: s["finds"].pop(b0))
    keep = J(r"st\suggest-cache.json"); os.remove(keep); W["hf"] = "limit"; run("suggest"); v = V()["setup"]; ok("no suggestions: the reason is kept for the page", "wait" in v["noList"]["why"] and v["noList"]["kind"] == "cuda", v.get("noList")); W["hf"] = "ok"; run("suggest"); ok("and goes when there are some", "noList" not in V()["setup"])
    p = json.load(open(J(r"st\state.json")))["picks"]; ok("a new setup counts more than an engine picked by hand before it", F(V(), i)["card"] in p and crd()["server"]["build"] == "llama.cpp-vulkan-b200" and run("setup", json.dumps({"engine": "cuda", "models": [i]})) == 0 and crd()["server"]["build"] == "llama.cpp-cuda-b200" and not json.load(open(J(r"st\state.json")))["picks"], (p, crd()["server"], run.ev[-3:]))
    # another engine: measured again, and the card in use stays until the new one is there
    W["zips"] = VULKAN; run("suggest", "vulkan"); c0 = crd(); mode(garbles=["llama.cpp-vulkan-b200"]); rc = run("setup", json.dumps({"engine": "vulkan", "models": [i]})); f = F(V(), i)
    ok("another engine that does not work with the model: its card is as it was", rc == 1 and crd() == c0 and c0["server"]["build"] == "llama.cpp-cuda-b200" and f["status"] == "added" and f["engine"] == "llama.cpp-cuda-b200" and "stays in your list" in RUN()["results"][i]["why"], (f, RUN(), run.ev[-2:]))
    mode(); ok("another engine: the model is measured again and its card follows", run("setup", json.dumps({"engine": "vulkan", "models": [i]})) == 0 and crd()["server"]["build"] == "llama.cpp-vulkan-b200" and "--build llama.cpp-vulkan-b200" in open(J("lab", "calibrate", "args.txt")).read() and "was" not in F(V(), i), (crd(), run.ev[-3:]))
    t0 = os.path.getmtime(J("lab", "calibrate", "args.txt")); run("setup", json.dumps({"engine": "vulkan", "models": [i]})); ok("the same engine again measures nothing twice", RUN()["done"] and os.path.getmtime(J("lab", "calibrate", "args.txt")) == t0)
    # a model the owner found (own.py)
    look = lambda: V().get("own", {}).get("look") or {}; m0 = "Stranger/Moon-GGUF"
    ok("an own link is looked at: its files, and how they run here", run("own", "https://huggingface.co/%s/blob/main/moon.gguf" % m0) == 0 and look()["id"] == m0 and [(b["file"], b["how"], b["best"]) for b in look()["builds"]] == [("moon.gguf", "card", True)] and not look().get("why"), (look(), run.ev[-2:], run.err))
    ok("looking downloads nothing", not F(V(), m0).get("dir") and not [x for x in W["hits"] if "/resolve/" in x and "moon" in x])
    for x in ("Trusted/Quiet-GGUF", "Trusted/Star-Uncensored-GGUF"): ok("the owner's own link counts, a build without safety training too: " + x, run("own", x) == 0 and look()["id"] == x and look()["builds"][0]["best"] and not look().get("why"), (V().get("own", {}), run.ev[-2:]))
    u0 = "Trusted/Star-Uncensored-GGUF"; ok("and it is fetched, tuned and in the list like any other", run("own-take", "s.gguf") == 0 and F(V(), u0)["status"] == "added" and F(V(), u0)["own"] and cj(F(V(), u0)["card"])["server"]["model"].endswith("s.gguf"), (RUN(), run.ev[-3:], run.err))
    ok("looking for models by itself still passes such builds by", run("check", "new") == 0 and not [k for k in V()["finds"] if re.search("Uncensored|Quiet", k["id"]) and k["id"] != u0], [k["id"] for k in V()["finds"]])
    ok("a model that makes pictures, of a kind that is not known: said before anything is fetched", run("own", "Painter/Canvas-GGUF") == 0 and look()["kind"] == "picture" and "makes pictures" in look()["why"] and "Z-Image" in look()["why"] and not look()["builds"] and run("own-take", "c.gguf") == 1, look())
    ok("its maker wants a form", run("own", "Trusted/Gate-GGUF") == 0 and "form" in look()["why"] and not look()["builds"], look())
    ok("a page without a file for the engine leads to pages that have one", run("own", "orig/Star") == 0 and "Trusted/Star-30B-A3B-GGUF" in look()["others"] and not [o for o in look()["others"] if re.search("Uncensored|Quiet|Gate", o)], look())
    ok("no such page", run("own", "Nobody/Nothing") == 1 and "no model called" in V().get("own", {})["why"], V().get("own", {})); ok("something else than a link", run("own", "a nice small one") == 1 and "Paste the address" in V().get("own", {})["why"])
    run("own", m0); edit_state(lambda s: s["setup"]["run"].update(done=False)); ok("it does not push a setup aside that is not through", run("own-take", "moon.gguf") == 1 and "still going on" in run.ev[-1].get("text", "") and u0 in RUN()["models"], run.ev[-2:]); edit_state(lambda s: s["setup"]["run"].update(done=True))
    ok("taken: fetched, tuned and in the list", run("own-take", "moon.gguf") == 0 and RUN()["results"][m0].get("ok") and F(V(), m0)["status"] == "added" and F(V(), m0)["own"] and cj(F(V(), m0)["card"])["server"]["model"].endswith("moon.gguf"), (RUN(), run.ev[-3:], run.err))
    # one that makes pictures (pictures.py): its own engine, its parts, a trial picture, and a card of its own kind
    ez = zipf({"sd-server.exe": b"MZ stand-in"}); W["raw"] = dict(W.get("raw") or {}, **{"/v/sd.zip": ez}); paint = [shutil.which("node", path=NODE + os.pathsep + os.environ["PATH"]), os.path.join(os.path.dirname(HERE), "test", "fake-pictures.mjs")]; log = J("paint.log"); pz = "Painter/Z-Image-Turbo-GGUF"; cards0 = sorted(os.listdir(J("app", "cards")))
    env.update(UPD_SD=json.dumps({"url": B + "/v/sd.zip", "sha": sha(ez), "size": len(ez), "dir": "sd.cpp-vulkan-test"}), UPD_SD_SERVER=json.dumps(paint), UPD_SD_PORT=str(free_port()), FAKE_PICTURES_LOG=log); hits = lambda: [x for x in W["hits"] if "/resolve/" in x or x == "/v/sd.zip"]; n0 = len(hits())
    ok("a picture model is looked at: its files, its family and what comes beside it", run("own", "huggingface.co/" + pz) == 0 and look()["family"] == "z-image-turbo" and [(b["file"], b["best"], b["how"]) for b in look()["builds"]] == [("z-image-turbo-Q8_0.gguf", True, "card"), ("z-image-turbo-F16.gguf", False, "card")] and [p["part"] for p in look()["needs"]] == ["llm", "vae"] and "come with it" in look()["also"] and not look().get("why") and len(hits()) == n0, (look(), run.ev[-2:], run.err))
    rc = run("own-take", "z-image-turbo-Q8_0.gguf"); f = F(V(), pz); c = cj(f["card"]) if f.get("card") else {}; s = c.get("server", {}); asked_ = [json.loads(x) for x in open(log)] if os.path.exists(log) else []
    ok("taken: engine, file and parts are fetched, a trial picture is made, and it is in the list", rc == 0 and f["status"] == "added" and RUN()["results"][pz]["ok"] and c["kind"] == "picture-server" and s["build"] == "sd.cpp-vulkan-test" and s["model"].endswith("z-image-turbo-Q8_0.gguf") and sorted(s["parts"]) == ["llm", "vae"] and all(os.path.exists(J(p)) for p in [s["model"]] + list(s["parts"].values())) and c["pictures"] == {"steps": 8, "cfg": 1.0} and c["measured"]["picture_s"] > 0, (rc, f.get("why"), run.err[-600:], run.ev[-3:], c, f))
    ok("the trial picture is harmless, in the size and steps of its kind, and kept to look at", len(asked_) == 2 and asked_[0]["width"] == 1024 and asked_[0]["sample_params"]["sample_steps"] == 8 and "boat" in asked_[0]["prompt"] and open(RUN()["results"][pz]["sample"], "rb").read(4) == b"\x89PNG", asked_)
    ok("its key and its server are gone afterwards", not os.path.exists(J("st", "pictures", "trial.key")) and not up(int(env["UPD_SD_PORT"])))
    ok("nothing that tunes, tests or renews models of words sees it", not [x for x in V().get("mine", {}) if "z-image" in x.lower()] and run("check", "engine,new") == 0 and cj(f["card"]) == c, V().get("mine"))
    ok("its files are not deleted while it is in the list", run("drop", pz) == 1 and os.path.exists(J(s.get("model", "x"))), run.ev[-2:])
    ok("and are not offered as loose files", run("own-folder") == 0 and not [x for x in V()["own"]["loose"] if re.search("z-image|Qwen3-4B|ae", x["name"])], V()["own"].get("loose"))
    n0 = len(hits()); rc = run("own", "Painter/Mix") or run("own-take", "mix.safetensors"); f2 = F(V(), "Painter/Mix"); c2 = cj(f2["card"]) if f2.get("card") else {}
    ok("one whole file: no parts, the engine is not fetched again, and a port of its own", rc == 0 and c2["server"]["whole"] is True and c2["server"]["parts"] == {} and c2["server"]["port"] != s["port"] and len(hits()) == n0 + 1 and c2["pictures"]["steps"] == 25, (rc, f2, c2, hits()[n0:], run.ev[-3:], run.err))
    rc = run("own", "Painter/Swap") or run("own-take", "sdxl-swap.safetensors"); ok("a file that is not what its page says is found out before the trial, and gets no card", rc == 1 and F(V(), "Painter/Swap")["status"] == "failed" and "not a whole picture model" in F(V(), "Painter/Swap")["why"], (F(V(), "Painter/Swap"), run.ev[-2:]))
    ok("an add-on for a picture model is no model", run("own", "Painter/Style") == 0 and "add-on" in look()["why"] and not look()["builds"], look())
    pf = os.path.join(R + "-far", "elsewhere", "my own mix.safetensors"); os.makedirs(os.path.dirname(pf), exist_ok=True); open(pf, "wb").write(MIX); env["FAKE_PICTURES_FLAT"] = "1"; n0 = len(open(log).read().splitlines())
    rc = run("own", pf) or run("own-take", "my own mix.safetensors"); i3 = "file:my-own-mix"; ok("a black trial picture: tried once more in the way that helps this kind, then said in words, and no card", rc == 1 and "came out empty" in F(V(), i3).get("why", "") and not F(V(), i3).get("card") and len(open(log).read().splitlines()) == n0 + 2, (rc, F(V(), i3), run.ev[-2:]))
    env.pop("FAKE_PICTURES_FLAT"); ok("tried again it goes on from there, and is used where it lies", run("trial", i3) == 0 and F(V(), i3)["status"] == "added" and os.path.normcase(cj(F(V(), i3)["card"])["server"]["model"]) == os.path.normcase(pf), (F(V(), i3), run.ev[-3:], run.err))
    ok("never deleted either", run("drop", i3) == 1 and os.path.exists(pf)); env["UPD_SD"] = json.dumps({"url": B + "/v/sd.zip", "sha": "0" * 64, "size": len(ez), "dir": "sd.cpp-vulkan-other"}); [os.remove(J("app", "cards", x)) for x in os.listdir(J("app", "cards")) if x not in cards0]
    edit_state(lambda s: s["finds"][i3].update(status="failed")); ok("an engine whose checksum is wrong is not unpacked, and nothing is run", run("trial", i3) == 1 and not os.path.exists(J("sd.cpp-vulkan-other")) and "checksum" in F(V(), i3)["why"], (F(V(), i3), run.ev[-2:]))
    # models that make videos (films.py): the same engine, four parts beside the file, one of them made smaller here
    lz = "unsloth/LTX-2.5-GGUF"; put("cli.py", "import sys; a = sys.argv; open(a[a.index('-o') + 1], 'wb').write(b'GGUF' + b't' * (int(%d) - 4 if a[a.index('--type') + 1] == 'q8_0' and open(a[a.index('-m') + 1], 'rb').read(5) == b'words' else 9))" % 3000)
    env.update(UPD_SD=json.dumps({"url": B + "/v/sd.zip", "sha": sha(ez), "size": len(ez), "dir": "sd.cpp-vulkan-test"}), UPD_SD_CLI=json.dumps([sys.executable, J("cli.py")]), UPD_FILM_SMALL="3000"); n0 = len(hits())
    ok("a video model is looked at: the quick files only, the four parts and the terms", run("own", "huggingface.co/" + lz) == 0 and look()["family"] == "ltx-2.5" and look()["makes"] == "videos" and [(b["file"], b["best"], b["how"]) for b in look()["builds"]] == [("ltx-2.5-22b-distilled-Q6_K.gguf", True, "split"), ("ltx-2.5-22b-distilled-Q4_K_M.gguf", False, "split")]
        and [p["part"] for p in look()["needs"]] == ["text", "vae", "audio", "upscaler"] and "10 million dollars" in look()["also"] and "of which" in look()["also"] and not look().get("why") and len(hits()) == n0, (look(), run.ev[-2:], run.err))
    rc = run("own-take", "distilled/ltx-2.5-22b-distilled-Q6_K.gguf"); f = F(V(), lz); c = cj(f["card"]) if f.get("card") else {}; s = c.get("server", {}); film = [json.loads(x) for x in open(log)][-1]; res = (RUN().get("results") or {}).get(lz) or {}
    ok("taken: its files are fetched, a trial clip is made, and it is in the list", rc == 0 and f["status"] == "added" and res.get("ok") and res.get("makes") == "videos" and c["kind"] == "picture-server" and c["video"] == {"family": "ltx-2.5", "fps": 24, "seconds": 5, "most": 10} and "Makes videos with sound" in c["description"] and sorted(s["parts"]) == ["audio", "text", "upscaler", "vae"]
        and all(os.path.exists(J(p)) and p.startswith("models") for p in [s["model"]] + list(s["parts"].values())) and c["measured"]["film_s"] > 0 and c["measured"]["seconds"] == 5, (rc, f.get("why"), run.err[-600:], run.ev[-3:], c, res))
    ok("the part that reads the words is the smaller one, and the big one is gone", s.get("parts", {}).get("text", "").endswith("gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf") and not [x for d, _, n in os.walk(J("models")) for x in n if "bf16.safetensors" in x and "gemma" in x], s)
    ok("the trial clip is harmless, of the usual length, made from these files, and kept with a picture of it", "boat" in film.get("film", "") and (film["w"], film["h"], film["frames"]) == (1280, 704, 121) and film["files"][0].endswith("distilled-Q6_K.gguf") and len(set(film["files"])) == 5 and open(res["sample"], "rb").read(4) == b"\x1a\x45\xdf\xa3" and open(res["still"], "rb").read(4) == b"\x89PNG", (film, res))
    ok("nothing that tunes, tests or renews models of words sees this one either", not [x for x in V().get("mine", {}) if "ltx" in x.lower()] and run("check", "engine,new") == 0 and cj(f["card"]) == c, V().get("mine"))
    ok("its parts are not offered as loose files", run("own-folder") == 0 and not [x for x in V()["own"]["loose"] if re.search("ltx|gemma4", x["name"])], V()["own"].get("loose"))
    # taken out of the list and added again from its file: nothing is fetched a second time
    os.remove(J("app", "cards", f["card"] + ".json")); by = os.path.join(J("models"), "by hand"); os.makedirs(by); here = J(s["model"]); there = os.path.join(by, "ltx-2.5-22b-distilled-Q6_K.gguf"); os.replace(here, there); edit_state(lambda s: s["finds"].pop(lz)); n0 = len(hits())
    rc = run("own", "huggingface.co/" + lz); b = look()["builds"][0]; ok("and the page says that nothing has to be fetched", b.get("here") and b["best"] and look()["extra"] == 0 and "are here already" in look()["also"], look()); rc = rc or run("own-take", b["name"]); f = F(V(), lz); ok("files that lie in the models folder already are used where they are", rc == 0 and f["status"] == "added" and os.path.normcase(J(cj(f["card"])["server"]["model"])) == os.path.normcase(there) and len(hits()) == n0 and look() is not None, (rc, f, hits()[n0:], run.ev[-3:], run.err[-400:]))
    # another file of the page takes the place of the one that is used; the owner's own file stays
    fetched = lambda n: [x for x in hits()[n:] if "/resolve/" in str(x)]; small = J(cj(f["card"])["server"]["parts"]["text"]); names = lambda: [x for d, _, n in os.walk(J("models")) for x in n]
    rc = run("own", "huggingface.co/" + lz) or run("own-take", "distilled/ltx-2.5-22b-distilled-Q4_K_M.gguf"); f2 = F(V(), lz); c = cj(f["card"]); ok("another file of the same page takes its place in the list", rc == 0 and f2["card"] == f["card"] and f2["status"] == "added" and c["server"]["model"].endswith("distilled-Q4_K_M.gguf") and os.path.exists(there) and f2.get("mine") and len([x for x in os.listdir(J("app", "cards")) if x.startswith("film-")]) == 1, (rc, f2, c, run.ev[-3:], run.err[-400:]))
    os.remove(J("app", "cards", f["card"] + ".json")); ok("deleting it takes what Vabrik fetched, its parts too, and leaves the owner's", run("drop", lz) == 0 and not os.path.exists(small) and not [x for x in names() if "Q4_K_M" in x and "ltx" in x] and os.path.exists(there), (names(), run.ev[-2:]))
    # making its text part smaller breaks off: the next run goes on, and the whole part goes in the end
    fresh = lambda: edit_state(lambda s: s["finds"].pop(lz, None)); fresh(); good = open(J("cli.py")).read(); put("cli.py", "import sys; a = sys.argv; open(a[a.index('-o') + 1], 'wb').write(b'GGUF'); sys.exit(1)"); big = lambda: [x for x in names() if "gemma4" in x]
    rc = run("own", "huggingface.co/" + lz) or run("own-take", "distilled/ltx-2.5-22b-distilled-Q6_K.gguf"); ok("a text part that could not be made smaller is said, and no half one stays", "could not be made smaller" in (F(V(), lz).get("why") or "") and big() == ["gemma4-12b-with-proj-ltx-2.5-bf16.safetensors"], (rc, F(V(), lz), big()))
    put("cli.py", good); n0 = len(hits()); rc = run("own-take", "distilled/ltx-2.5-22b-distilled-Q6_K.gguf"); ok("the next run goes on from there, fetches the part that it has not again, and the whole one is gone", rc == 0 and F(V(), lz)["status"] == "added" and big() == ["gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf"] and not [x for x in fetched(n0) if "text_encoders" in x], (rc, F(V(), lz), big(), fetched(n0)))
    # a file of the right name and size that is not whole
    os.remove(J("app", "cards", F(V(), lz)["card"] + ".json")); fresh(); was = open(there, "rb").read(); open(there, "wb").write(was[:900] + b"\0" * (len(was) - 900)); os.utime(there, (1, 1)); n0 = len(hits())
    rc = run("own", "huggingface.co/" + lz) or run("own-take", "distilled/ltx-2.5-22b-distilled-Q6_K.gguf"); ok("a damaged file is said, and nothing is fetched or deleted without a word", "damaged or not whole" in (F(V(), lz).get("why") or "") and not fetched(n0) and os.path.exists(there) and not [x for x in os.listdir(J("app", "cards")) if x.startswith("film-")], (rc, F(V(), lz), fetched(n0)))
    os.remove(there); fresh()
    ok("another kind of video model is told honestly, with the one that works", run("own", "Painter/Other-Film-GGUF") == 0 and "LTX-2.5" in look()["why"] and not look()["builds"] and look()["others"] == [lz], look())
    [os.remove(J("app", "cards", x)) for x in os.listdir(J("app", "cards")) if x not in cards0]
    for k in ("UPD_SD", "UPD_SD_SERVER", "UPD_SD_PORT", "FAKE_PICTURES_LOG", "UPD_SD_CLI", "UPD_FILM_SMALL"): env.pop(k)
    # (not below the folder of Vabrik)
    OUT = R + "-far"; far = os.path.join(OUT, "elsewhere", "My-7B-Q4_K_M.gguf"); os.makedirs(os.path.dirname(far), exist_ok=True); open(far, "wb").write(tiny("My 7B"))
    ok("a file of the owner's", run("own", far) == 0 and look()["name"] == "My-7B-Q4_K_M" and look()["arch"] == "qwen4" and look()["builds"][0]["how"] == "card", (V().get("own", {}), run.err)); fi = look().get("id", ""); n0 = len(W["hits"])
    ok("it is used where it lies, and nothing is fetched for it", run("own-take", look()["builds"][0]["name"]) == 0 and F(V(), fi)["status"] == "added" and os.path.normcase(cj(F(V(), fi)["card"])["server"]["model"]) == os.path.normcase(far) and not [x for x in W["hits"][n0:] if "/resolve/" in x], (F(V(), fi), RUN(), run.ev[-3:], run.err))
    ok("and never deleted", run("drop", fi) == 1 and os.path.exists(far), run.ev[-2:])
    odd = os.path.join(OUT, "elsewhere", "odd.gguf"); why = lambda b, n=odd: (open(n, "wb").write(b), run("own", n), V().get("own", {}).get("why", ""))[1:]
    r = why(tiny("Star abliterated")); ok("a file of the owner's is theirs to choose, whatever it says about itself", r[0] == 0 and not r[1], r); r = why(tiny("Eyes", "clip")); ok("a picture part is not a model", r[0] == 1 and "not a model" in r[1], r)
    r = why(b"PK\3\4 something else"); ok("another kind of file", r[0] == 1 and "not a GGUF file" in r[1], r); r = why(b"x", os.path.join(OUT, "elsewhere", "model.safetensors")); ok("the makers' own form: what to look for instead", r[0] == 1 and "GGUF" in r[1], r)
    os.makedirs(J("models", "put"), exist_ok=True); open(J("models", "put", "Loose-3B.gguf"), "wb").write(tiny("Loose")); ok("the models folder: what was put there is found, what is used is not listed", run("own-folder") == 0 and [x["name"] for x in V().get("own", {})["loose"]] == ["Loose-3B"], V().get("own", {}))
    os.remove(J("models", "put", "Loose-3B.gguf")); os.rmdir(J("models", "put")); [os.remove(J("app", "cards", F(V(), x)["card"] + ".json")) for x in (m0, fi, u0)]; edit_state(lambda s: [s["finds"].pop(x) for x in (m0, fi, u0)] and s["setup"]["run"].update(models=[i], results={i: {"done": True, "ok": True, "card": s["finds"][i]["card"]}}))
    shutil.rmtree(OUT, ignore_errors=True)
    # before a setup was finished here nothing is looked for, fetched or tested by itself, and on a metered connection nothing is fetched
    cdir = J("app", "cards"); kept = J("cards-kept"); PAID = '{"online": true, "metered": true}'; before = open(J(r"st\state.json"), "rb").read(); asked = lambda *a: (W["hits"].clear(), run(*a), len(W["hits"]))[2]
    def later(s): s.update(checked={}, retry={}, hold={}); f = s["finds"].setdefault(i, {}); f.update(id=i, name="Star", maker="Trusted", status="found", trusted=True, started=0); f.pop("asked", None)
    os.rename(cdir, kept); edit_state(lambda s: (later(s), s["setup"].update(was=s["setup"].pop("run")))); fresh = asked("auto", ALL); ev = run.ev; v = V()
    ok("a PC nobody has set up yet: nothing is asked, fetched or tested by itself", fresh == 0 and not v["setUp"] and not v["checked"] and ev[-1:] == [{"ev": "done", "did": False}], (fresh, v["checked"], ev))
    ok("the owner's own click looks at once", asked("check", "engine") > 0 and V()["checked"].get("engine"))
    edit_state(lambda s: (later(s), s["setup"].update(run=dict(s["setup"]["was"], done=True, ended=True)))); ok("a setup that was broken off does not count", asked("auto", ALL) == 0 and not V()["setUp"])
    edit_state(lambda s: (later(s), s["setup"].update(run=dict(s["setup"]["was"], done=False, stopped=True)))); ok("nor one that waits for its owner", asked("auto", ALL) == 0)
    put(r"app\cards\literesearcher.json", json.dumps({"id": "literesearcher", "roles": ["research"], "server": {"model": "m.gguf"}})); ok("nor the Research page's small model", asked("auto", ALL) == 0 and not V()["setUp"]); put(r"app\cards\lfm3-1.7b.json", json.dumps({"id": "lfm3-1.7b", "packed": True, "server": {"model": "s.gguf"}})); ok("nor the one that came with the setup file", asked("auto", ALL) == 0 and not V()["setUp"]); shutil.rmtree(cdir)
    edit_state(lambda s: (later(s), s["setup"].update(run=dict(s["setup"]["was"], done=True)))); ok("a setup that came to its end counts, whatever became of its models", asked("auto", ALL) > 0 and V()["setUp"])
    os.rename(kept, cdir); edit_state(lambda s: (later(s), s["setup"].pop("run"))); ok("a PC with models of its own counts as set up without one", asked("auto", ALL) > 0 and V()["setUp"] and V()["checked"], V()["checked"])
    env["UPD_LINE"] = PAID; edit_state(later); ok("a metered connection: nothing is looked for or fetched by itself", asked("auto", ALL) == 0 and V()["metered"], V()["checked"]); ok("the owner's own click does it", asked("check", "engine") > 0)
    sett(onMetered=True); edit_state(later); ok("and by itself with the owner's switch", asked("auto", ALL) > 0)
    sett(); edit_state(lambda s: (later(s), s["finds"][i].update(name="Other", status="chosen", size=len(GOOD), parts=[{"path": "other.gguf", "size": len(GOOD), "sha": sha(GOOD)}]), s["setup"].update(run=dict(s["setup"]["was"], done=False, stopped=False, results={}, models=[i])))); n0 = asked("auto", ALL); r = V()["setup"]["run"]
    ok("a setup under way waits for another connection and says so", n0 == 0 and not r["done"] and "metered" in r["why"], (n0, r)); env["UPD_LINE"] = '{"online": true, "metered": false}'; put(r"st\state.json", before)
    # offline: said within seconds, and only when it is the whole PC. A port nobody listens on stands for a site that does not answer
    import socket; q = socket.socket(); q.bind(("127.0.0.1", 0)); DEAD = "http://127.0.0.1:%d" % q.getsockname()[1]; q.close(); LINE = '{"online": %s, "metered": false}'; [env.pop(x, None) for x in ("HTTPS_PROXY", "https_proxy")]
    def timed(*a): t = time.time(); run(*a); return time.time() - t
    edit_state(lambda s: s.update(checked={}, retry={}, errors={}, hold={})); env.update(UPD_GH=DEAD, UPD_HF=DEAD, UPD_NPM=DEAD); env["UPD_LINE"] = LINE % "false"
    try: os.remove(J(r"st\suggest-cache.json"))
    except OSError: pass
    t = timed("suggest", "vulkan"); no = V()["setup"].get("noList") or {}; ok("offline: the list of models says so within seconds", t < 9 and no.get("why") == "this PC is offline" and no.get("offline"), (t, no))
    env["UPD_LINE"] = LINE % "true"; t = timed("suggest", "vulkan"); no = V()["setup"].get("noList") or {}; ok("also where Windows has not noticed yet", t < 9 and no.get("offline"), (t, no))
    t = timed("check"); v = V(); ok("a check says it once for all and is tried again soon", t < 9 and set(v["errors"].values()) == {"this PC is offline"} and not v["checked"] and max(v["retry"].values()) < (time.time() + 400) * 1000, (t, v["errors"]))
    env["UPD_LINE"] = LINE % "false"; edit_state(lambda s: s.update(retry={}, errors={})); t = timed("auto", ALL); ok("by itself nothing is tried without a connection", t < 9 and not V()["errors"], (t, V()["errors"]))
    env["UPD_GH"] = B; run("suggest", "vulkan"); no = V()["setup"].get("noList") or {}; ok("one site that does not answer is not a PC that is offline, whatever Windows says", no.get("why") == "no answer from 127.0.0.1" and not no.get("offline"), no)
    env.update(UPD_HF=B, UPD_NPM=B); run("suggest", "vulkan"); ok("and with the connection back the list is there", "noList" not in V()["setup"], V()["setup"].get("noList")); env["UPD_LINE"] = LINE % "true"; put(r"st\state.json", before)
    # two graphics cards: the engine's own list says which is the biggest. Its numbers are not the ones its setting takes (a card it hides counts there)
    put("devices.py", """import os
ALL = [("Software card", 1), ("NVIDIA GeForce RTX 3060", 12288), ("NVIDIA GeForce RTX 4070 Ti", 16376)]; w = os.environ.get("GGML_VK_VISIBLE_DEVICES", os.environ.get("CUDA_VISIBLE_DEVICES"))
l = [x for n, x in enumerate(ALL) if (w is None or w == str(n)) and x[1] > 1]; print("Available devices:")
for n, x in enumerate(l): print("  Vulkan%d: %s (%d MiB, %d MiB free)" % (n, x[0], x[1], x[1] - 900))
"""); env["UPD_DEVICES"] = J("devices.py"); one = PC["cards"][1]; two = [dict(one, name="NVIDIA GeForce RTX 3060", gb=12.0), dict(one, name="NVIDIA GeForce RTX 4070 Ti", gb=16.0)]; newpc(cards=two)
    ok("two graphics cards: measured again on the biggest, by the number the engine answers to", run("setup", json.dumps({"engine": "vulkan", "models": [i]})) == 0 and crd()["server"]["env"] == {"GGML_VK_VISIBLE_DEVICES": "2"} and json.load(open(J("lab", "calibrate", "env.txt"))) == {"GGML_VK_VISIBLE_DEVICES": "2"}, (crd()["server"], run.ev[-3:]))
    c0 = crd(); k = F(V(), i)["card"]; run("engine", k, "llama.cpp-cuda-b200"); t = E(k)["try"]; ok("given another engine by hand, it stays on that graphics card in the new engine's own words", run("engine-use", k) == 0 and crd()["server"]["env"] == {"CUDA_VISIBLE_DEVICES": "2"} and not t["dropped"] and not t["back"], (crd()["server"], t, run.ev[-2:]))
    run("engine", k, "llama.cpp-vulkan-b200"); ok("and back again its card is as it was", run("engine-use", k) == 0 and crd()["server"] == c0["server"], (crd()["server"], c0["server"]))
    put("devices.py", """import os, sys
if "cuda" in sys.argv[1]: print("Available devices:\\n  CUDA0: NVIDIA GeForce RTX 4070 Ti (16376 MiB, 15000 MiB free)"); sys.exit()
ALL = [("AMD Radeon(TM) Graphics", 48532), ("NVIDIA GeForce RTX 4070 Ti", 16100)]; w = os.environ.get("GGML_VK_VISIBLE_DEVICES"); l = [x for n, x in enumerate(ALL) if w is None or w == str(n)]; print("Available devices:")
for n, x in enumerate(l): print("  Vulkan%d: %s (%d MiB, %d MiB free)" % (n, x[0], x[1], x[1] - 900))
"""); g = J("app", "cards", k + ".json"); c1 = json.load(open(g, encoding="utf-8")); c1["server"].update(build="llama.cpp-cuda-b200", env={}); json.dump(c1, open(g, "w", encoding="utf-8")); edit_state(lambda s: s["finds"][i].update(pin={}))
    run("engine", k, "llama.cpp-vulkan-b200"); t = json.load(open(J(r"st\state.json"), encoding="utf-8"))["tries"].get(k, {}); ok("from an engine that sees one card to one that also lists the built-in graphics: kept on the real card", t.get("over", {}).get("env") == {"GGML_VK_VISIBLE_DEVICES": "1"}, t)
    json.dump(c0, open(g, "w", encoding="utf-8"))
    put("devices.py", 'print("  Vulkan0: Card A (12288 MiB, 1 MiB free)\\n  Vulkan1: Card B (16376 MiB, 1 MiB free)")\n'); edit_state(lambda s: s["finds"][i].update(phases=[])); run("trial", i); f = F(V(), i); ok("a card that cannot be told apart is not guessed", f["pin"] is None and "several graphics cards" in f["note"], f)
    was = F(V(), i); edit_state(lambda s: s["finds"][i].update(how="ram", size=10 ** 13)); r = run("trial", i); ok("a model that needs more memory than is free now waits, with the reason", any(e["ev"] == "wait" and "most of the memory" in e["text"] for e in run.ev) and F(V(), i)["status"] != "failed", (r, run.ev[-2:]))
    edit_state(lambda s: s["finds"][i].update(how=was.get("how"), size=was["size"]))
    env.pop("UPD_DEVICES"); W.pop("zips")
    import updates as UU; fs = {"ple-Star-30B-A3B-IQ4_NL.gguf": {"size": 11 * 10 ** 9}, "Star-30B-A3B-Q3_K_M.gguf": {"size": 15 * 10 ** 9}, "Star-30B-A3B-Q4_K_M.gguf": {"size": 19 * 10 ** 9}}; x = UU.pick(fs, 30 * 10 ** 9, True, "m", {"card": 8.2, "split": 44.6, "ram": 0.0})
    ok("an add-on file named after the model is not taken for the model", x[1] == "split" and x[0]["name"] == "Star-30B-A3B-Q4_K_M.gguf", x)
    x = UU.pick({"Ternary-Star-27B-Q2_0.gguf": {"size": 6 * 10 ** 9}}, 27 * 10 ** 9, False, "m", {"card": 11.0, "split": 40.0, "ram": 0.0}); y = UU.pick({"Star-27B-Q2_K_S.gguf": {"size": 6 * 10 ** 9}}, 27 * 10 ** 9, False, "m", {"card": 11.0, "split": 40.0, "ram": 0.0})
    ok("a model trained with three values a weight may be that small; a squeezed one may not", x[0] and x[1] == "card" and not y[0], (x, y))
    x = UU.pick({"star-30b-a3b-q4_k_m.gguf": {"size": 19 * 10 ** 9}, "star-30b-a3b-q3_k_m.gguf": {"size": 15 * 10 ** 9}}, 30 * 10 ** 9, True, "m", {"card": 24.0, "split": 44.6, "ram": 0.0}); ok("and a model with a lower-case name is still one", x[1] == "card" and x[0]["name"] == "star-30b-a3b-q4_k_m.gguf", x)
    x = UU.pick({"Q4-35B-A3B-%s.gguf" % k: {"size": int(v * 10 ** 9)} for k, v in {"IQ1_S": 21.9, "IQ2_M": 27.2, "IQ3_S": 30.4, "Q4_K_M": 35.8, "Q5_K_M": 43.0}.items()}, 35 * 10 ** 9, True, "m", {"card": 8.2, "split": 44.6, "ram": 0.0})
    ok("a 1-bit file that is big because of extra tables is not taken for a good one", x[0]["name"] == "Q4-35B-A3B-Q4_K_M.gguf", x)
    import hw as HW; p1, (n1, c1) = HW.present(), HW.processor(); ok("the cards and the processor of the PC itself are found without WMI", c1 > 0 and n1 and all(x["name"] and x["pnp"].startswith("PCI") for x in p1), (p1, n1, c1))
    PC["cards"][1]["driver"] = "537.1"; newpc(); run("scan"); ok("an old NVIDIA driver: Vulkan, and what would change that", V()["pc"]["kind"] == "vulkan" and "driver" in V()["pc"]["note"], V()["pc"])
    newpc(cards=PC["cards"][:1]); run("scan"); ok("no real graphics card: processor only", [e["kind"] for e in V()["pc"]["engines"]] == ["cpu"]); newpc(arch="ARM64"); run("scan"); ok("an ARM PC is told so", V()["pc"]["engines"] == [] and "ARM" in V()["pc"]["note"])
    ok("setup on a PC that can run nothing says why", run("setup", json.dumps({"models": [i]})) == 1 and "ARM" in run.ev[-1]["text"], run.ev[-2:]); R = R2
    # the real calibrate.py: every model's own level names become the ones Vabrik accepts (src\\cards.rs)
    sys.argv = sys.argv[:1]; sys.path.insert(0, REALLAB); sp = importlib.util.spec_from_file_location("realcal", os.path.join(REALLAB, "calibrate", "calibrate.py")); cal = importlib.util.module_from_spec(sp); sp.loader.exec_module(cal)
    KN = ["off", "minimal", "low", "medium", "high", "xhigh"]; L = lambda own, off=False, no=None, r=True: cal.app_levels({"caps": {"reasoning_effort_levels": own}, "reasoning": r, "thinking_off_possible": off, "nothink": no or {}})
    t1 = L(["none", "minimal", "low", "medium", "high", "max"]); t2 = L(["low", "high", "xhigh"], True, {"chat_template_kwargs": {"enable_thinking": False}}); t3 = L(["none", "low", "high"], True, {"reasoning_effort": "none"}); t4 = L([], True, {"chat_template_kwargs": {"enable_thinking": False}}); t5 = L([], True, r=False); t6 = L(["low", "high", "max"])
    ok("card levels: a model's own names become Vabrik's", t1[0] == KN[1:] and t1[1]["xhigh"] == "max" and t1[1]["off"] == "minimal" and t2[0] == ["off", "low", "high", "xhigh"] and t2[1]["medium"] == "high" and t2[2] and t3[0] == ["off", "low", "high"] and t3[1]["off"] == "none" and not t3[2]
        and t4[0] == ["off", "high"] and t4[2] and t5[0] == [] and t6[0] == ["low", "high", "xhigh"] and all(set(t[0]) <= set(KN) and all(t[1][k] for k in t[0]) for t in (t1, t2, t3, t4, t6)), (t1, t2, t3, t4, t5, t6))
    c1 = cal.card({"build": "b", "args": []}, {"probe": {"caps": {"reasoning_effort_levels": ["none", "low", "max"]}, "reasoning": True}}, "x", None, "m.gguf")[0]["api"]; c2 = cal.card({"build": "b", "args": []}, {"probe": {}}, "x", None, "m.gguf")[0]["api"]
    ok("and the card has a default among them, or none for a model that does not think", c1["thinkingLevels"] == ["low", "xhigh"] and c1["effortDefault"] == "xhigh" and "thinkingLevels" not in c2 and "effortDefault" not in c2, (c1, c2))
    # ---- the offline library and the small research model (on the second fake PC)
    R = os.path.join(R2, "new"); newpc(); run("scan")
    env.update(UPD_KIWIX=B, UPD_LIBRARY=J("library"), UPD_READER_SHA=sha(READER), UPD_READER_SIZE=str(len(READER)), UPD_MODEL_SHA=sha(GOOD), UPD_MODEL_SIZE=str(len(GOOD)))
    LB = lambda: V()["library"]; S1 = lambda i: next(s for s in LB()["list"] if s["id"] == i); lf = lambda: sorted(os.listdir(J("library"))) if os.path.isdir(J("library")) else []
    W["kiwix"] = "down"; ok("library: without Kiwix's lists it says so, and the sets are still named", run("library") == 0 and any(x["ev"] == "wait" and "Kiwix" in x["text"] for x in run.ev) and S1("manuals")["size"] is None and S1("manuals")["first"], run.ev[-2:]); W["kiwix"] = "up"
    n0 = len(W["hits"]); ok("library: the newest file of each kind with its size, and nothing is downloaded by looking", run("library") == 0 and S1("manuals")["size"] == int(4.3 * (1 << 20)) + (812 << 10) + (1 << 20) and S1("wikipedia-top")["size"] == int(3.2 * (1 << 30)) and S1("wikipedia-top")["date"] == "2026-12" and not S1("wikipedia-top")["have"] and all(x.endswith("/") for x in W["hits"][n0:]) and not lf(), (LB(), W["hits"][n0:]))
    ok("library: what is not on the list cannot be ordered", run("library-get", '["../../x"]') == 1 and run("library-get", '{"a": 1}') == 1 and not lf(), run.ev[-1:])
    put(r"library\devdocs_en_python_2026-01.zim", "old"); run("library-show"); ok("library: an older file is seen as part of a set, with a newer one there", S1("manuals")["some"] and not S1("manuals")["have"] and S1("manuals")["newer"], S1("manuals"))
    W["nosum"] = True; ok("library: a file without a published checksum is not taken, the others are, and the older one goes", run("library-get", '["manuals"]') == 1 and lf() == ["devdocs_en_git_2026-12.zim", "devdocs_en_python_2026-12.zim"] and "no published checksum" in LB()["why"]["manuals"], (lf(), LB().get("why"), run.ev[-2:]))
    ok("library: the reader is put in with its own files only", sorted(os.listdir(J("kiwix-tools-4.0.0"))) == ["icudt74.dll", "icuin74.dll", "icuuc74.dll", "kiwix-serve.exe"] and not os.path.exists(J("evil.exe")), os.listdir(J("kiwix-tools-4.0.0")))
    W["nosum"] = False; W["badzim"] = True; ok("library: a file that is not what its checksum says is not kept", run("library-get", '["manuals"]') == 1 and "devdocs_en_docker_2026-12.zim" not in lf(), (lf(), run.ev[-2:])); W["badzim"] = False
    n0 = len(W["hits"]); ok("library: going on fetches only what is missing", run("library-get", '["manuals"]') == 0 and S1("manuals")["have"] and not LB()["want"] and not LB()["why"] and not any("git" in x or "python" in x for x in W["hits"][n0:]), (LB(), W["hits"][n0:]))
    run("library-get", '["wikipedia-top"]'); W["kiwix"] = "down"; edit_state(lambda s: s["library"].update(want=["superuser"], at=0)); run("library-get", "[]"); ok("library: an order that has to wait is kept, and can be left", LB()["want"] == ["superuser"] and run("library-stop") == 0 and not LB()["want"], LB()); W["kiwix"] = "up"
    for f in os.listdir(J("app", "cards")): os.remove(J("app", "cards", f))
    ok("the small research model comes with its card", run("library-get", '["model"]') == 0 and [c["roles"] for c in map(json.load, [open(J("app", "cards", "literesearcher.json"))])] == [["research"]] and cj("literesearcher")["server"]["model"].endswith(".gguf") and LB()["model"]["have"], (run.ev[-3:], run.err, os.listdir(J("app", "cards"))))
    c = cj("literesearcher"); c["label"] = "Mine"; put(r"app\cards\literesearcher.json", json.dumps(c)); run("library-get", '["model"]'); ok("and a card the owner changed is left as it is", cj("literesearcher")["label"] == "Mine")
    shutil.rmtree(J("library")); ok("setup: what was ticked for the Research page comes with it", run("setup", json.dumps({"engine": V()["setup"]["run"]["engine"], "models": [], "library": ["wikipedia-top"]})) == 0 and RUN()["done"] and lf() == ["wikipedia_en_top_nopic_2026-12.zim"], (RUN(), run.ev[-3:], run.err))
    shutil.rmtree(J("library")); W["kiwix"] = "down"; edit_state(lambda s: s["library"].update(at=0)); ok("setup: a library that does not come does not spoil the rest, and is kept for the Research page", run("setup", json.dumps({"engine": V()["setup"]["run"]["engine"], "models": [], "library": ["wikipedia-top"]})) == 0 and RUN()["done"] and "Kiwix" in RUN()["libraryWhy"] and LB()["want"] == ["wikipedia-top"], (RUN(), LB().get("want"), run.ev[-3:]))
    # ---- the small model for any PC: it is no part of the setup file and comes when it is asked for (parts.py)
    W["raw"] = {"/v/LICENSE": b"free, with this text", "/v/m.gguf": GOOD}; p1 = lambda rel, u: [rel, B + u, sha(W["raw"][u]), len(W["raw"][u])]
    env["UPD_PARTS"] = json.dumps([p1("models/lfm3-1.7b/LICENSE", "/v/LICENSE"), p1("models/lfm3-1.7b/LFM3-1.7B-QAD-Q4_0.gguf", "/v/m.gguf")]); sm = lambda: V()["small"]
    eng = J("llama.cpp-cpu-b13614", os.path.basename(SERVER)) if "SERVER" in globals() else J("llama.cpp-cpu-b13614", "llama-server.exe" if os.name == "nt" else "llama-server")
    n0 = len(W["hits"]); ok("small model: without its engine it is not offered, and nothing is fetched", not sm()["have"] and not sm()["can"] and run("small-get") == 1 and len(W["hits"]) == n0 and "engine" in sm()["why"], sm())
    os.makedirs(os.path.dirname(eng), exist_ok=True); open(eng, "wb").write(b"x"); keep = W["raw"]["/v/m.gguf"]; W["raw"]["/v/m.gguf"] = b"y" * len(keep)
    ok("small model: a file that is not what its checksum says is not kept, and no card names it", run("small-get") == 1 and "checksum" in sm()["why"] and not os.path.exists(J("models", "lfm3-1.7b", "LFM3-1.7B-QAD-Q4_0.gguf")) and not os.path.exists(J("app", "cards", "lfm3-1.7b.json")), sm())
    W["raw"]["/v/m.gguf"] = keep; ok("small model: asked for once more it comes with its licence and its card, and says so", run("small-get") == 0 and sm()["have"] and not sm()["left"] and not sm()["why"] and os.path.exists(J("models", "lfm3-1.7b", "LICENSE")) and cj("lfm3-1.7b")["packed"] is True, sm())
    c = cj("lfm3-1.7b"); c["label"] = "Mine"; put(r"app\cards\lfm3-1.7b.json", json.dumps(c)); n0 = len(W["hits"]); ok("small model: what is here is not fetched again, and a card the owner changed stays", run("small-get") == 0 and len(W["hits"]) == n0 and cj("lfm3-1.7b")["label"] == "Mine")
    shutil.rmtree(J("models", "lfm3-1.7b")); os.remove(J("app", "cards", "lfm3-1.7b.json")); shutil.rmtree(os.path.dirname(eng))
    # ---- voices (on the same fake PC): the small one, a natural one, and the setup
    vs = lambda i: next(p for p in V()["voices"]["list"] if p["id"] == i); W["raw"] = {"/v/small.bin": b"s" * 900, "/v/lex.json": b"{}", "/v/nat.gguf": GOOD, "/v/prog.zip": VPROG}
    prog = {"dir": "voice/engines/x", "sub": "", "need": ["speak.exe", "model_specs/a.json"], "take": r"[A-Za-z0-9_.-]+\.(exe|dll|json)", "url": B + "/v/prog.zip", "sha": sha(VPROG), "size": len(VPROG), "what": "the program behind it"}
    f = lambda rel, u: [rel, u, sha(W["raw"][u]), len(W["raw"][u])]
    env["UPD_VOICE_PACKS"] = json.dumps([["small", "Small", "", 0, [], [f("voice/models/small.bin", "/v/small.bin"), f("voice/models/lex.json", "/v/lex.json")]], ["natural", "Natural", "", 8, [prog], [f("voice/nat/nat.gguf", "/v/nat.gguf")]]])
    here = lambda: sorted(os.path.relpath(os.path.join(r, x), J("voice")).replace("\\", "/") for r, _, fs in os.walk(J("voice")) for x in fs)
    n0 = len(W["hits"]); ok("voices: the list says what is here and what it would download, and fetches nothing", run("voices") == 0 and not vs("small")["have"] and vs("small")["left"] == 902 and vs("natural")["left"] == len(GOOD) + len(VPROG) and len(W["hits"]) == n0 and not here(), V()["voices"])
    gb = max([c["gb"] for c in V()["pc"]["cards"]] or [0]); ok("voices: the natural one is for a graphics card with room for it", V()["voices"]["best"] == ("natural" if gb >= 15.5 else "small") and vs("natural")["fits"] == (gb >= 7.5) and vs("small")["fits"], (gb, V()["voices"]["best"]))
    pc0 = V()["pc"]; edit_state(lambda s: s["pc"].update(cards=[])); run("voices"); ok("voices: a PC without a graphics card is told to use the small one", V()["voices"]["best"] == "small" and not vs("natural")["fits"], V()["voices"])
    edit_state(lambda s: s["pc"].update(cards=[{"name": "Big", "gb": 24.0, "maker": "amd"}])); run("voices"); ok("voices: and one with a big card the natural one", V()["voices"]["best"] == "natural" and vs("natural")["fits"])
    edit_state(lambda s: s["pc"].update(cards=[{"name": "Middle", "gb": 12.0, "maker": "nvidia"}])); run("voices"); ok("voices: a card of 12 GB is for the models: the small voice, though the natural one would fit", V()["voices"]["best"] == "small" and vs("natural")["fits"]); edit_state(lambda s: s.update(pc=pc0))
    ok("voices: what is not on the list cannot be ordered", run("voices-get", '["../../x"]') == 1 and run("voices-get", '{"a": 1}') == 1 and run("voices-get", "[3]") == 1 and not here(), run.ev[-1:])
    W["raw"]["/v/lex.json"] = b"[]"; ok("voices: a file that is not what its checksum says is not kept, and the reason is", run("voices-get", '["small"]') == 1 and "voice/models/lex.json" not in ["voice/" + x for x in here()] and "checksum" in V()["voices"]["why"].get("small", "") and not V()["voices"]["want"], (here(), V()["voices"]))
    W["raw"]["/v/lex.json"] = b"{}"; n0 = len(W["hits"]); ok("voices: going on fetches only what is missing", run("voices-get", '["small"]') == 0 and vs("small")["have"] and not V()["voices"]["want"] and not V()["voices"]["why"] and not any("small.bin" in h for h in W["hits"][n0:]), (V()["voices"], W["hits"][n0:]))
    ok("voices: of the program's archive only its own files are taken, and none lands elsewhere", run("voices-get", '["natural"]') == 0 and vs("natural")["have"] and [x for x in here() if x.startswith("engines/")] == ["engines/x/a.dll", "engines/x/model_specs/a.json", "engines/x/speak.exe"] and not os.path.exists(J("evil.exe")) and not os.path.exists(J("voice", "evil.exe")), here())
    n0 = len(W["hits"]); ok("voices: what is here is not fetched again", run("voices-get", '["small", "natural"]') == 0 and len(W["hits"]) == n0, W["hits"][n0:])
    shutil.rmtree(J("voice")); run("voices-get", "[]"); W["raw"].pop("/v/small.bin"); rc = run("voices-get", '["small"]'); ok("voices: one whose file is not at its site any more is not waited for, and the reason is said", rc == 1 and not V()["voices"]["want"] and "no longer at" in V()["voices"]["why"].get("small", ""), (rc, V()["voices"]))
    W["raw"]["/v/small.bin"] = 503; run("voices-get", '["small"]'); ok("voices: leaving it clears the order", V()["voices"]["want"] == ["small"] and run("voices-stop") == 0 and not V()["voices"]["want"] and not V()["voices"]["why"], V()["voices"])
    # (the names for sounds: the one thing here the owner may delete again; the program it shares stays)
    W["raw"]["/v/ced.bin"] = b"c" * 700; pk = json.loads(env["UPD_VOICE_PACKS"]); env["UPD_VOICE_PACKS"] = json.dumps(pk + [["sounds", "Names for sounds", "", 0, [prog], [f("voice/sounds/ced/model.onnx", "/v/ced.bin")]]])
    ok("sounds: the names for sounds come only when asked for, and are marked as here then", run("voices") == 0 and not vs("sounds")["have"] and vs("sounds")["fits"] and not V()["voices"]["want"] and run("voices-get", '["sounds"]') == 0 and vs("sounds")["have"] and "sounds/ced/model.onnx" in here(), (V()["voices"], here()))
    ok("sounds: they can be deleted again, and only they: not the program, not a voice", run("voices-drop", '["small"]') == 1 and run("voices-drop", '["sounds", "natural"]') == 1 and vs("sounds")["have"] and run("voices-drop", '["sounds"]') == 0 and not vs("sounds")["have"] and not [x for x in here() if x.startswith("sounds")] and "engines/x/speak.exe" in here() and not os.path.exists(J("voice", "sounds", "ced")), (V()["voices"], here()))
    import voices as VP; ced = next(p for p in VP.PACKS if p[0] == "sounds")
    ok("sounds: the real one is named by its edition and checksums, and is 87 MB", all(re.search(r"/resolve/[0-9a-f]{40}/", x[1]) and re.fullmatch(r"[0-9a-f]{64}", x[2]) for x in ced[5]) and 86 < sum(x[3] for x in ced[5]) / 1e6 < 88)
    env["UPD_VOICE_PACKS"] = json.dumps(pk); shutil.rmtree(J("voice"))
    ok("setup: what was ticked for talking comes with it, and what does not come does not spoil the rest", run("setup", json.dumps({"engine": V()["setup"]["run"]["engine"], "models": [], "voices": ["small", "natural"]})) == 0 and V()["setup"]["run"]["done"] and vs("natural")["have"] and not vs("small")["have"] and "voicesWhy" in V()["setup"]["run"], V()["setup"]["run"])
    R = R2
    ok("nothing asked for a page outside the fake sites", all(x.startswith("/") for x in W["hits"]))
finally:
    srv.shutdown(); shutil.rmtree(R, ignore_errors=True)
print("%s (%d checks)" % ("ALL PASS" if not bad else "FAILED: " + "; ".join(bad), n[0])); sys.exit(bool(bad))
