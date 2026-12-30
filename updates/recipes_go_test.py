"""From a model's page to the list, for kinds that go by the engine's own recipes (recipes.py): against pages, files and an engine that are stand-ins.

  py -3 -X utf8 updates/recipes_go_test.py"""
import hashlib, http.server, io, json, os, re, shutil, socket, struct, subprocess, sys, tempfile, threading, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); T = tempfile.mkdtemp(prefix="updtest-r-"); R = os.path.join(T, "main"); J = lambda *a: os.path.join(R, *a); bad = n = 0
def ok(w, c, more=""):
    global bad, n
    n += 1; bad += not c; print(("PASS " if c else "FAIL ") + w + ("" if c else " :: " + str(more)[:1500]), flush=True)
def put(p, b):
    p = J(p); os.makedirs(os.path.dirname(p), exist_ok=True); open(p, "wb").write(b if isinstance(b, bytes) else b.encode())
sha = lambda b: hashlib.sha256(b).hexdigest(); files = {}; HITS = []; NODE = os.path.dirname(shutil.which("node") or r"D:\Vabrik\runtime\node\node.exe")
def page(i, fs, licence="apache-2.0", **k):
    files.update({(i, f): b for f, b in fs.items()})
    return dict({"id": i, "createdAt": "2026-12-01T00:00:00.000Z", "likes": 3, "tags": ["license:" + licence], "siblings": [{"rfilename": f, "size": len(b), "lfs": {"sha256": sha(b), "size": len(b)}} for f, b in fs.items()]}, **k)
b = lambda s, k=300: (s.encode() + b" ") * k
def own(): h = json.dumps({"txtfusion.x.weight": {"dtype": "I8", "shape": [4], "data_offsets": [0, 4]}}).encode(); return struct.pack("<Q", len(h)) + h + b"wwww"
P = {p["id"]: p for p in [page("QuantStack/Wan2.2-TI2V-5B-GGUF", {"Wan2.2-TI2V-5B-Q8_0.gguf": b("five8", 500), "Wan2.2-TI2V-5B-Q4_K_M.gguf": b("five4"), "Wan2.2-TI2V-5B-F16.gguf": b("five16", 900), "VAE/Wan2.2_VAE.safetensors": b("no")}, pipeline_tag="text-to-video"),
    page("city96/umt5-xxl-encoder-gguf", {"umt5-xxl-encoder-Q8_0.gguf": b("words")}), page("Comfy-Org/Wan_2.2_ComfyUI_Repackaged", {"split_files/vae/wan2.2_vae.safetensors": b("vae22")}), page("Comfy-Org/Wan_2.1_ComfyUI_repackaged", {"split_files/vae/wan_2.1_vae.safetensors": b("vae21")}),
    page("QuantStack/Wan2.2-I2V-A14B-GGUF", {"HighNoise/Wan2.2-I2V-A14B-HighNoise-Q4_K_M.gguf": b("high4"), "LowNoise/Wan2.2-I2V-A14B-LowNoise-Q4_K_M.gguf": b("low4"), "LowNoise/Wan2.2-I2V-A14B-LowNoise-Q8_0.gguf": b("low8", 500)}, pipeline_tag="image-to-video"),
    page("half/Wan2.2-I2V-A14B-HighNoise-GGUF", {"Wan2.2-I2V-A14B-HighNoise-Q4_K_M.gguf": b("high4")}, pipeline_tag="image-to-video"),
    page("realrebelai/KREA-2_GGUFs", {"Turbo/Krea-2-Turbo-Q6_K.gguf": b("krea turbo"), "Base/Krea-2-Base-Q6_K.gguf": b("krea base")}, licence="other", pipeline_tag="text-to-image"), page("Qwen/Qwen3-VL-4B-Instruct-GGUF", {"Qwen3VL-4B-Instruct-Q4_K_M.gguf": b("qwen words")}),
    page("unsloth/MiniMax-H3-GGUF", {"MiniMax-H3-fl2va-UD-Q4_K_XL.gguf": b("h3"), "MiniMax-H3-ref2va-Q3_K_M.gguf": b("h3ref")}, licence="other", pipeline_tag="text-to-video"), page("leejet/MiniMax-H3-GGUF", {"qwen3vl_32b_minimax_h3-Q4_K_M.gguf": b("h3 words")}),
    page("Comfy-Org/HunyuanVideo_1.5_repackaged", {"split_files/diffusion_models/hunyuanvideo1.5_720p_t2v_fp16.safetensors": b("hv"), "split_files/text_encoders/qwen_2.5_vl_7b.safetensors": b("hv words"), "split_files/text_encoders/byt5_small_glyphxl_fp16.safetensors": b("hv letters"), "split_files/vae/hunyuanvideo15_vae_fp16.safetensors": b("hv vae")}, licence="other", pipeline_tag="text-to-video"),
    page("Comfy-Org/MiniMax-H3", {"vae/minimax_h3_video_vae_int8_convrot.safetensors": b("h3 vae"), "vae/minimax_h3_audio_vae_fp32.safetensors": b("h3 sound")}), page("somebody/Qwen-Image-Edit-2511-GGUF", {"Qwen-Image-Edit-2511-Q4_K_M.gguf": b("edit")}, pipeline_tag="image-to-image"),
    page("somebody/Mochi-1-GGUF", {"mochi-1-preview-Q8_0.gguf": b("mochi")}, pipeline_tag="text-to-video"), page("somebody/Wan2.1-T2V-1.3B-GGUF", {"wan2.1-t2v-1.3b-Q8_0.gguf": b("gated")}, pipeline_tag="text-to-video", gated="manual"),
    # (two packers of the same model, with the same names; one page says nothing of what it is for)
    page("one/Wan2.2-T2V-A14B-GGUF", {"HighNoise/Wan2.2-T2V-A14B-HighNoise-Q4_K_M.gguf": b("one high"), "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf": b("one low")}), page("two/Wan2.2-T2V-A14B-GGUF", {"HighNoise/Wan2.2-T2V-A14B-HighNoise-Q4_K_M.gguf": b("two high"), "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf": b("two low")}, pipeline_tag="text-to-video"),
    page("bad/Wan2.2-T2V-A14B-GGUF", {"LowNoise/C:Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf": b("away"), "HighNoise/C:Wan2.2-T2V-A14B-HighNoise-Q4_K_M.gguf": b("away")}, pipeline_tag="text-to-video"),
    page("somebody/stable-diffusion-3.5-large-gguf", {"sd3.5_large-Q4_0.gguf": b("sd35")}, pipeline_tag="text-to-image"), page("somebody/Qwen-Image-Distill-GGUF", {"Qwen_Image_Distill-Q4_K_M.gguf": b("fast")}, pipeline_tag="text-to-image"),
    page("somebody/Wan2.1-T2V-14B", {"diffusion_pytorch_model-00001-of-00006.safetensors": b("piece")}, pipeline_tag="text-to-video")]}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, x, code=200, h=()):
        self.send_response(code); self.send_header("Content-Length", str(len(x))); [self.send_header(*y) for y in h]; self.end_headers(); self.wfile.write(x)
    def do_GET(self):
        u = self.path; HITS.append(u); m = re.match(r"/([^/]+/[^/]+)/resolve/main/(.+)$", u); x = ZIP if u == "/sd.zip" else files.get((m.group(1), m.group(2))) if m else None
        if u.startswith("/api/models/"):
            j = P.get(u[12:].split("?")[0]); return self.send(json.dumps(j or {}).encode(), 200 if j else 404)
        if x is None: return self.send(b"{}", 404)
        r = re.match(r"bytes=(\d+)-(\d+)", self.headers.get("Range") or "")
        if not r: return self.send(x)
        a, e = int(r.group(1)), min(int(r.group(2)), len(x) - 1); self.send(x[a:e + 1], 206, [("Content-Range", "bytes %d-%d/%d" % (a, e, len(x)))])
z = io.BytesIO()
with zipfile.ZipFile(z, "w") as f: f.writestr("sd-server.exe", b"MZ stand-in")
ZIP = z.getvalue(); srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start(); B = "http://127.0.0.1:%d" % srv.server_port
with socket.socket() as s: s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]
put("llmroot.py", ""); put(r"st\settings.json", json.dumps({"publishers": [], "keepFreeGb": 1})); os.makedirs(J("app", "cards")); os.makedirs(J("models")); log = J("paint.log")
put(r"lab\qlab.py", "def vram_mib(): return (900, 0)\n"); put(r"lab\lcb\lcb.py", "")
put("pc.json", json.dumps({"cards": [{"name": "AMD Radeon RX 7900 XTX", "vendor": "amd", "gb": 24.0, "driver": "32.0.1"}], "ramGb": 63.7, "ramFreeGb": 50, "cpu": "x", "cores": 8, "threads": 16, "arch": "AMD64", "drive": "D:", "diskFreeGb": 300}))
env = dict(os.environ, OD_LLM=R, UPD_TEST="1", UPD_STATE=J("st"), UPD_GH=B, UPD_HF=B, UPD_NPM=B, UPD_NODE=NODE, UPD_IMAGE="no-such-server.exe", OD_FAKE_PC=J("pc.json"), UPD_LINE='{"online": true, "metered": false}', FAKE_PICTURES_LOG=log, UPD_SD_PORT=str(port),
    UPD_SD=json.dumps({"url": B + "/sd.zip", "sha": sha(ZIP), "size": len(ZIP), "dir": "sd.cpp-vulkan-test"}), UPD_SD_SERVER=json.dumps([os.path.join(NODE, "node"), os.path.join(os.path.dirname(HERE), "test", "fake-pictures.mjs")])); [env.pop(k, None) for k in ("UPD_CARDS", "UPD_MODELS")]
def run(*a):
    p = subprocess.run([sys.executable, os.path.join(HERE, "updates.py"), *a], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=120)
    if a[0] != "view": run.err = p.stderr[-900:]; run.ev = [json.loads(l) for l in p.stdout.splitlines()]
    return json.loads(p.stdout) if a[0] == "view" else p.returncode
V = lambda: run("view"); F = lambda i: next((f for f in V()["finds"] if f["id"] == i), {}); cj = lambda i: json.load(open(J("app", "cards", i + ".json"))); asked = lambda: [json.loads(x) for x in open(log)] if os.path.exists(log) else []; got = lambda k: [x for x in HITS[k:] if "/resolve/" in x or x == "/sd.zip"]
CH = next(r for r in json.load(open(os.path.join(os.path.dirname(HERE), "extensions", "recipes.json"), encoding="utf-8"))["list"] if r["name"] == "chroma-unlocked-v40-txt2img")
def look(link): run.rc = run("own", link); return V().get("own", {}).get("look") or {}
try:
    i = "QuantStack/Wan2.2-TI2V-5B-GGUF"; l = look("huggingface.co/" + i)
    ok("a video model of another kind: its files, the best for this PC first, and what comes with it", l.get("recipe") == "wan2-2-ti2v-5b-txt2video" and l["makes"] == "videos" and [(x["file"], x["best"], x["how"]) for x in l["builds"]] == [("Wan2.2-TI2V-5B-Q8_0.gguf", True, "split"), ("Wan2.2-TI2V-5B-F16.gguf", False, "split"), ("Wan2.2-TI2V-5B-Q4_K_M.gguf", False, "split")]
        and [p["part"] for p in l["needs"]] == ["text_path", "vae_path"] and "a trial clip shows whether it works" in l["also"] and "Apache 2.0" in l["also"] and not l.get("why"), (l, run.ev[-2:], run.err))
    ok("nothing is fetched before the owner says so", not got(0), got(0)); rc = run("own-take", "Wan2.2-TI2V-5B-Q8_0.gguf"); f = F(i); c = cj(f["card"]) if f.get("card") else {}; s = c.get("server", {}); q = asked()
    ok("taken: engine, file and parts are fetched, a trial clip is made, and it is in the list", rc == 0 and f["status"] == "added" and c["kind"] == "picture-server" and c["label"] == "Wan 2.2 TI2V 5B" and sorted(s["parts"]) == ["text_path", "vae_path"] and all(p.startswith("models") and os.path.isfile(J(p)) for p in [s["model"], *s["parts"].values()]), (rc, f.get("why"), run.ev[-3:], run.err))
    ok("its card says how it is made here", c.get("video") == {"recipe": "wan2-2-ti2v-5b-txt2video", "fps": 24, "seconds": 5, "most": 5, "shapes": {"wide": [1088, 608], "tall": [608, 1088], "square": [800, 800]}, "words": True, "first": True} and "A clip of 5 seconds takes about" in c["description"] and c["measured"]["film_s"] > 0, c)
    ok("the trial: harmless words, first the recipe's own length and then the usual five seconds", [(x["w"], x["h"], x["frames"], x["fps"]) for x in q] == [(1088, 608, 49, 24), (1088, 608, 121, 24)] and "boat" in q[0]["recipe"] and q[0]["files"]["model_path"].endswith("Q8_0.gguf") and q[0]["files"]["model_path"].startswith("models/"), q)
    res = V()["setup"]["run"]["results"][i]; ok("the clip and a picture of it are kept to look at", open(res["sample"], "rb").read(4) == b"\x1a\x45\xdf\xa3" and open(res["still"], "rb").read(4) == b"\x89PNG", res); ok("the page says afterwards that it is in the list", [x.get("have") for x in look("huggingface.co/" + i)["builds"]][0] == "list", look("huggingface.co/" + i).get("builds"))
    # two halves, a picture to begin with, and parts that are here already
    i = "QuantStack/Wan2.2-I2V-A14B-GGUF"; l = look(i); bs = {x["file"]: x for x in l.get("builds") or []}
    ok("a model in two halves is one line, as large as both", sorted(bs) == ["Wan2.2-I2V-A14B-LowNoise-Q4_K_M.gguf", "Wan2.2-I2V-A14B-LowNoise-Q8_0.gguf"] and bs["Wan2.2-I2V-A14B-LowNoise-Q4_K_M.gguf"]["size"] == 3300 and bs["Wan2.2-I2V-A14B-LowNoise-Q4_K_M.gguf"]["best"] and bs["Wan2.2-I2V-A14B-LowNoise-Q8_0.gguf"]["how"] is None and "other half" in bs["Wan2.2-I2V-A14B-LowNoise-Q8_0.gguf"]["note"], (l, run.ev[-2:], run.err))
    k = len(HITS); rc = run("own-take", l["builds"][0]["name"] if l.get("builds") else "x"); f = F(i); c = cj(f["card"]) if f.get("card") else {}; q = asked()[-1]
    ok("both are fetched, its reader of words is not fetched twice, and the trial begins with a drawn picture", rc == 0 and f["status"] == "added" and len(got(k)) == 3 and not [x for x in got(k) if "umt5" in x] and q["first"] > 100 and "HighNoise" in q["files"]["high_model_path"] and "LowNoise" in q["files"]["model_path"] and c["video"]["words"] is False and c["video"]["first"] is True, (rc, f.get("why"), got(k), q, run.ev[-3:], run.err))
    ok("a page with only one half says so", "one half" in look("half/Wan2.2-I2V-A14B-HighNoise-GGUF").get("why", ""), V().get("own")); ok("its files are not deleted while it is in the list", run("drop", i) == 1 and os.path.isfile(J(c["server"]["model"])), run.ev[-2:])
    # pictures: two kinds on one page
    i = "realrebelai/KREA-2_GGUFs"; l = look(i); ok("a page with two models: one is chosen, the other is named", l.get("recipe") == "krea2-turbo-txt2img" and len(l["builds"]) == 1 and "Krea 2 Raw" in l["also"] and "terms of their own" in l["also"], (l, run.err))
    l2 = look("https://huggingface.co/%s/blob/main/Base/Krea-2-Base-Q6_K.gguf" % i); ok("by the address of its file the other one is", l2.get("recipe") == "krea2-raw-txt2img" and l2["builds"][0]["best"], l2)
    look(i); env["FAKE_PICTURES_ROOM"] = str(900 * 900); k = len(asked()); rc = run("own-take", "Turbo/Krea-2-Turbo-Q6_K.gguf"); f = F(i); c = cj(f["card"]) if f.get("card") else {}
    ok("a graphics card that is too full: a smaller size becomes the usual one", rc == 0 and [x["w"] for x in asked()[k:]] == [1024, 768, 768] and c["pictures"]["shapes"]["square"] == [768, 768] and c["pictures"]["recipe"] == "krea2-turbo-txt2img" and c["pictures"]["steps"] == 8 and c["label"] == "Krea 2 Turbo", (rc, asked()[k:], c, f, run.ev[-2:], run.err)); env.pop("FAKE_PICTURES_ROOM")
    env.pop("FAKE_PICTURES_ROOM", None); first = f["card"]; l2 = look("https://huggingface.co/%s/blob/main/Base/Krea-2-Base-Q6_K.gguf" % i); rc = run("own-take", "Base/Krea-2-Base-Q6_K.gguf"); f = F(i); c2 = cj(f["card"]) if f.get("card") else {}
    ok("the other model of the page joins it in the list, and the first one stays with its file", rc == 0 and f["card"] != first and c2["pictures"]["recipe"] == "krea2-raw-txt2img" and cj(first)["pictures"]["recipe"] == "krea2-turbo-txt2img" and all(os.path.isfile(J(x["server"]["model"])) for x in (c2, cj(first))), (rc, f, run.ev[-2:], run.err))
    # two halves from two packers with the same names, one of them on a page that says nothing of itself; and what is left when the trial fails
    i = "one/Wan2.2-T2V-A14B-GGUF"; l = look(i); ok("a page that does not say what it is for is known by its files", l.get("recipe") == "wan2-2-t2v-a14b", (l, run.err)); rc = run("own-take", "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf"); one = cj(F(i)["card"]) if F(i).get("card") else {}
    i = "two/Wan2.2-T2V-A14B-GGUF"; look(i); env["FAKE_PICTURES_FLAT"] = "1"; rc2 = run("own-take", "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf"); ev2 = run.ev[-2:]; f = F(i); d = J(f.get("dir") or "x")
    ok("the same names from another packer do not get in each other's way", rc == 0 and rc2 == 1 and "came out empty" in f.get("why", "") and os.path.isdir(d) and len(os.listdir(d)) == 2 and open(J(one["server"]["parts"]["high_model_path"]), "rb").read() == b("one high"), (rc, rc2, f, ev2, run.err))
    look(i); run("own-take", "LowNoise/Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf"); env.pop("FAKE_PICTURES_FLAT"); rc = run("drop", i)
    ok("deleted after a second try that failed too: both halves are gone, the parts that others use are not", rc == 0 and not os.path.exists(d) and all(os.path.isfile(J(p)) for p in one["server"]["parts"].values()) and os.path.isfile(J(one["server"]["model"])), (rc, f, os.path.exists(d) and os.listdir(d), run.ev[-2:], run.err))
    ok("a name that Windows would read as another drive is no file of the page", not look("bad/Wan2.2-T2V-A14B-GGUF").get("builds"), V().get("own"))
    i = "unsloth/MiniMax-H3-GGUF"; l = look(i); ok("MiniMax H3: the file that makes clips, with sound, and who its licence leaves out", l.get("recipe") == "minimax-h3-text-to-av" and [x["file"] for x in l["builds"]] == ["MiniMax-H3-fl2va-UD-Q4_K_XL.gguf"] and [p["part"] for p in l["needs"]] == ["text_path", "vae_path", "audio_vae_path"] and "USA" in l["also"], (l, run.err))
    env["FAKE_PICTURES_FLAT"] = "1"; rc = run("own-take", "MiniMax-H3-fl2va-UD-Q4_K_XL.gguf"); f = F(i); ok("a trial that comes out black is said, and it is not in the list", rc == 1 and "came out empty" in f["why"] and not f.get("card"), f); env.pop("FAKE_PICTURES_FLAT")
    k = len(HITS); rc = run("trial", i); f = F(i); c = cj(f["card"]) if f.get("card") else {}; ok("tried again it goes on from there and fetches nothing twice", rc == 0 and f["status"] == "added" and not got(k) and "Makes videos with sound" in c["description"] and c["video"]["most"] == 8 and c["video"]["shapes"]["wide"] == [864, 480], (rc, f, got(k), run.ev[-2:], run.err))
    # (at a pace that would need too long)
    i = "Comfy-Org/HunyuanVideo_1.5_repackaged"; look(i); env.update(FAKE_PICTURES_PACE="700000,300", UPD_FILM_SLOW="1"); k = len(asked()); rc = run("own-take", "split_files/diffusion_models/hunyuanvideo1.5_720p_t2v_fp16.safetensors"); f = F(i); c = cj(f["card"]) if f.get("card") else {}
    ok("much too slow in its usual size: a smaller one becomes the usual one", rc == 0 and [x["w"] for x in asked()[k:]][:2] == [1280, 960] and c["video"]["shapes"]["wide"] == [960, 544], (rc, asked()[k:], f, run.ev[-2:], run.err)); [env.pop(x) for x in ("FAKE_PICTURES_PACE", "UPD_FILM_SLOW")]
    # honest words where it cannot
    for i, w in [("somebody/Qwen-Image-Edit-2511-GGUF", "pictures"), ("somebody/stable-diffusion-3.5-large-gguf", "only a part"), ("somebody/Qwen-Image-Distill-GGUF", "special form"), ("somebody/Mochi-1-GGUF", "cannot set up yet"), ("somebody/Wan2.1-T2V-1.3B-GGUF", "form"), ("somebody/Wan2.1-T2V-14B", "one .gguf or .safetensors file")]:
        l = look(i); ok("%s: said in words" % i.split("/")[1], w in l.get("why", "") and not l.get("builds"), (l, run.ev[-1:], run.err)); print("     " + l.get("why", ""))
    # a file on this PC
    here = J("models", "mine", "krea2_turbo_int8_convrot.safetensors"); os.makedirs(os.path.dirname(here)); open(here, "wb").write(own()); l = look(here); ok("a file in the models folder", l.get("recipe") == "krea2-turbo-txt2img" and l["builds"][0]["how"] and not l.get("why"), (l, run.ev[-1:], run.err))
    k = len(HITS); rc = run("own-take", l["builds"][0]["name"] if l.get("builds") else "x"); f = F(l.get("id", "")); c = cj(f["card"]) if f.get("card") else {}; ok("is set up where it lies, with a name that tells it from the other one", rc == 0 and f["status"] == "added" and not got(k) and os.path.samefile(J(c["server"]["model"]), here) and c["label"] != "Krea 2 Turbo", (rc, f, c, got(k), run.ev[-2:], run.err))
    # (Chroma is laid out as FLUX.1 is; and a file of LTX that is not the one we know)
    x = J("models", "mine", "Chroma1-HD.safetensors"); h = json.dumps({k: {"dtype": "I8", "shape": [4], "data_offsets": [0, 4]} for k in ("double_blocks.0.img_attn.norm.query_norm.scale", "single_blocks.0.linear1.weight")}).encode(); open(x, "wb").write(struct.pack("<Q", len(h)) + h + b"wwww"); k = len(HITS); run("own", x)
    ok("a Chroma file is not taken for FLUX.1", [u for u in HITS[k:] if "/api/models/" in u] and all(any(p["repo"] in u for p in CH["parts"]) for u in HITS[k:]) and not V()["own"].get("look"), (V().get("own"), HITS[k:]))
    x = J("models", "mine", "ltx-2-19b-dev-Q4_K_M.gguf"); s = lambda t: struct.pack("<Q", len(t)) + t.encode(); open(x, "wb").write(b"GGUF" + struct.pack("<IQQ", 3, 0, 1) + s("general.architecture") + struct.pack("<I", 8) + s("ltxv")); rc = run("own", x)
    ok("a video model that nobody here knows is not taken for one that answers in words", rc == 1 and "makes videos" in json.dumps(run.ev), run.ev[-2:]); [os.remove(J("models", "mine", x)) for x in ("Chroma1-HD.safetensors", "ltx-2-19b-dev-Q4_K_M.gguf")]
    ok("a file elsewhere: where to put it", (lambda p: (os.makedirs(os.path.dirname(p)), open(p, "wb").write(own()), "Move the file there" in look(p).get("why", ""))[2])(os.path.join(T, "far", "krea2_turbo_int8_convrot.safetensors")), V().get("own"))
    rc = run("own-folder"); names = [x["name"] for x in V()["own"].get("loose") or []]; ok("no part of these is offered as a loose file", rc == 0 and not [x for x in names if re.search("umt5|vae|high|qwen3vl", x, re.I)], names)
    # deleting
    i = "QuantStack/Wan2.2-I2V-A14B-GGUF"; rows = V().get("models") or V().get("away") or []; ok("what cards use is not called unused", not [r for r in rows if r.get("loose") and re.search("umt5|vae|HighNoise", r["file"], re.I)], rows)
finally: srv.shutdown(); shutil.rmtree(T, ignore_errors=True)
print("ALL PASS (%d checks)" % n if not bad else "%d of %d FAILED" % (bad, n)); sys.exit(bool(bad))
