# the own-model module without a network: links, files of a page, the header of a file, what fits
import os, struct, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import own
bad = 0
def ck(n, ok, more=""):
    global bad; bad += not ok; print(("ok   " if ok else "FAIL ") + n, "" if ok else more)
P = own.parse
for t, w in [("https://huggingface.co/unsloth/Qwen4-35B-A3B-GGUF", ("page", "unsloth/Qwen4-35B-A3B-GGUF", None, None)),
    ("huggingface.co/a/b/blob/main/sub%20dir/x-Q4_K_M.gguf?download=true", ("page", "a/b", "sub dir/x-Q4_K_M.gguf", None)),
    ("https://huggingface.co/a/b/tree/main", ("page", "a/b", None, None)), ("hf.co/a/b:Q4_K_M", ("page", "a/b", None, "Q4_K_M")),
    ("ollama run hf.co/a/b:Q5_K_S", ("page", "a/b", None, "Q5_K_S")), ("llama-server -hf a/b:Q4_0", ("page", "a/b", None, "Q4_0")), ("a/b", ("page", "a/b", None, None)),
    ('"D:\\my models\\x.gguf"', ("file", "D:\\my models\\x.gguf")), ("D:/m/x.gguf", ("file", "D:/m/x.gguf")), ("just words", None), ("", None), ("https://example.org/a/b", None), ("https://huggingface.co.evil.example/a/b", None), ("https://huggingface.co/a", None)]:
    ck("link %r" % t, P(t) == w, P(t))
f = lambda s: {"size": s, "sha": "x"}
g = own.groups({"a-Q4.gguf": f(5), "q8/a-Q8-00001-of-00002.gguf": f(6), "q8/a-Q8-00002-of-00002.gguf": f(7), "mmproj-a.gguf": f(1), "b-00001-of-00003.gguf": f(2), "a-imatrix.gguf": f(1), "mtp-a-Q4.gguf": f(1)})
ck("files of a page", sorted((x["name"], x["size"], x["whole"]) for x in g) == [("a-Q4.gguf", 5, True), ("b", 2, False), ("q8/a-Q8", 13, True)], g)
G = 10 ** 9; R = {"card": 20, "split": 50, "ram": 0}
ck("fits on the card", own.fits(19 * G, R, False, 45)[0] == "card"); ck("shares with memory", own.fits(30 * G, R, True, 45)[0] == "split"); ck("too big", own.fits(60 * G, R, True, 90)[0] is None); ck("over the limit", own.fits(50 * G, R, True, 45)[0] is None)
import types
U = types.SimpleNamespace(NOMINAL={"IQ2": 2.5, "Q2": 2.9, "Q4": 4.8, "Q8": 8.5}); ck("how fine a file is", own.coarse(U, "a/M-UD-IQ2_XXS.gguf", 3.3) == 2.5 and own.coarse(U, "M-Q4_K_M.gguf", 6) == 4.8 and own.coarse(U, "M.gguf", 4.1) == 4.1 and own.grain(2.5).startswith("low") and own.grain(4.8) == "good" and own.grain(0) == "")
def s(x): b = x.encode(); return struct.pack("<Q", len(b)) + b
def gguf(p, kv, dims, cut=0):
    b = b"GGUF" + struct.pack("<IQQ", 3, len(dims), len(kv))
    for k, t, v in kv: b += s(k) + struct.pack("<I", t) + v
    for n, d in dims: b += s(n) + struct.pack("<I", len(d)) + b"".join(struct.pack("<Q", x) for x in d) + struct.pack("<IQ", 0, 0)
    open(p, "wb").write(b[:len(b) - cut])
with tempfile.TemporaryDirectory() as d:
    p = os.path.join(d, "x.gguf"); kv = [("general.architecture", 8, s("qwen4")), ("general.name", 8, s("My model")), ("tokenizer.list", 9, struct.pack("<IQ", 8, 2) + s("a") + s("bb")), ("nums", 9, struct.pack("<IQ", 5, 3) + b"\0" * 12), ("qwen4.context_length", 4, struct.pack("<I", 4096)), ("last", 7, b"\1")]
    gguf(p, kv, [("a", (10, 20)), ("b", (7,))]); h, n = own.header(p); ck("header", h["general.name"] == "My model" and h["qwen4.context_length"] == 4096 and h["last"] is True and n == 207, (h, n))
    def broken(what):
        try: own.header(p); return False
        except (ValueError, struct.error): return True
    gguf(p, kv, [("a", (10, 20))], 9); ck("a file cut short is refused", broken(p))
    open(p, "wb").write(b"PK\3\4" + b"\0" * 100); ck("another kind of file is refused", broken(p))
    open(p, "wb").write(b"GGUF" + struct.pack("<IQQ", 3, 2 ** 60, 1)); ck("a wild number is refused", broken(p))
    open(p, "wb").write(b"GGUF" + struct.pack("<IQQ", 3, 1, 1) + struct.pack("<Q", 2 ** 62)); ck("a wild length is refused", broken(p))
    for i in (1, 2): open(os.path.join(d, "m-0000%d-of-00002.gguf" % i), "wb").write(b"x")
    ck("pieces", len(own.pieces(os.path.join(d, "m-00001-of-00002.gguf"))) == 2); os.remove(os.path.join(d, "m-00002-of-00002.gguf")); ck("a missing piece", own.pieces(os.path.join(d, "m-00001-of-00002.gguf")) is None)
# models that make pictures (pictures.py): the family by its names and by what lies in the file, and how it runs here
import json, pictures
Q = pictures
for t, w in [("unsloth/Z-Image-Turbo-GGUF", "z-image-turbo"), ("Tongyi-MAI/Z-Image", "z-image"), ("z_image_turbo-Q4_K_M.gguf", "z-image-turbo"), ("black-forest-labs/FLUX.2-klein-4B", "flux2-klein-4b"), ("leejet/FLUX.2-klein-base-9B-GGUF", "flux2-klein-base-9b"),
    ("city96/FLUX.2-dev-gguf", ""), ("leejet/FLUX.1-schnell-gguf", "flux1-schnell"), ("flux1-dev-Q8_0.gguf", "flux1-dev"), ("black-forest-labs/FLUX.1-Kontext-dev", ""), ("stabilityai/stable-diffusion-xl-base-1.0", "sdxl"), ("stabilityai/sdxl-turbo", "sdxl-turbo"),
    ("ByteDance/SDXL-Lightning", "sdxl-quick"), ("stable-diffusion-v1-5/stable-diffusion-v1-5", "sd1"), ("Manojb/stable-diffusion-2-1-base", "sd2"), ("Qwen/Qwen-Image-Edit", ""), ("unsloth/Qwen4-35B-A3B-GGUF", ""), ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "")]:
    ck("picture family of %s" % t, Q.family(t) == w, Q.family(t))
def safe(p, names, n=None):
    h = json.dumps(dict({"__metadata__": {"format": "pt"}}, **{k: {"dtype": "F16", "shape": v, "data_offsets": [0, 0]} for k, v in names.items()})).encode(); open(p, "wb").write(struct.pack("<Q", len(h) if n is None else n) + h)
SD = {"model.diffusion_model.input_blocks.0.weight": [4], "first_stage_model.decoder.weight": [4]}; LL = "double_blocks.0.img_attn.weight"
with tempfile.TemporaryDirectory() as d:
    p = os.path.join(d, "x.safetensors")
    for names, name, w in [(dict(SD, **{"cond_stage_model.x": [1], "model.diffusion_model.input_blocks.1.attn2.to_k.weight": [320, 768]}), "dream", ("sd1", True)), (dict(SD, **{"cond_stage_model.x": [1], "model.diffusion_model.input_blocks.1.attn2.to_k.weight": [320, 1024]}), "dream", ("sd2", True)),
        (dict(SD, **{"conditioner.embedders.0.x": [1]}), "myMix_v3", ("sdxl", True)), (dict(SD, **{"conditioner.embedders.0.x": [1]}), "myMix_lightning", ("sdxl-quick", True)), ({LL: [1], "single_blocks.0.x": [1], "guidance_in.in_layer.weight": [1]}, "f", ("flux1-dev", False)),
        ({"model.diffusion_model." + LL: [1], "model.diffusion_model.single_blocks.0.x": [1], "text_encoders.t5xxl.x": [1], "vae.x": [1]}, "f", ("flux1-schnell", True)), ({LL: [1], "single_blocks.0.x": [1], "double_stream_modulation_img.lin.weight": [1], "img_in.weight": [3072, 128]}, "k", ("flux2-klein-4b", False)),
        ({"cap_embedder.0.weight": [1], "noise_refiner.0.x": [1]}, "z_image_turbo_bf16", ("z-image-turbo", False)), ({"lora_unet_x.lora_down.weight": [1], "lora_unet_x.alpha": [1]}, "sdxl style", ("", False)), ({"model.layers.0.self_attn.q_proj.weight": [1]}, "a model of words", ("", False))]:
        safe(p, names); ck("what lies in a file: %s %s" % (w[0] or "none we know", name), Q.by_parts(Q.tensors(p), name) == w, Q.by_parts(Q.tensors(p), name))
    def odd():
        try: Q.tensors(p); return False
        except ValueError: return True
    safe(p, {"a": [1]}, 2 ** 40); ck("a wild length in such a file is refused", odd()); open(p, "wb").write(b"\0" * 5); ck("one that is cut short too", odd()); safe(p, {}); ck("and an empty one", odd())
class PC:                      # a PC with this much on its graphics card and in main memory
    def __init__(s, card, ram): s.c, s.r = card, ram; s.hw = s
    def pc(s): return {"ramGb": s.r}
    def card(s, _): return {"gb": s.c} if s.c else None
how = lambda card, ram, size, parts: Q.fits(PC(card, ram), size * G, parts * G)
ck("a picture model fits on the card", how(24, 64, 7.2, 2.8)[0] == "card" and how(16, 32, 7.2, 2.8)[0] == "card"); ck("or its parts wait in main memory", how(12, 32, 7.2, 2.8)[0] == "split" and how(12, 32, 7.2, 2.8)[2] == ["--offload-to-cpu"] and how(8, 32, 3.8, 2.8)[0] == "split")
ck("or it is too big", how(8, 32, 7.2, 2.8)[0] is None and how(12, 12, 7.2, 2.8)[0] is None); ck("no graphics card, no pictures", how(0, 64, 3, 0)[0] is None and "graphics card" in how(0, 64, 3, 0)[1])
ck("the engine is one build, by its checksum, from its makers' own releases", len(Q.ENGINE["sha"]) == 64 and Q.ENGINE["url"].startswith("https://github.com/leejet/stable-diffusion.cpp/releases/download/" + Q.ENGINE["tag"] + "/"), Q.ENGINE)
# models that make videos (films.py)
import films
for t, w in [("unsloth/LTX-2.5-GGUF", "ltx-2.5"), ("ltx-2.5-22b-distilled-Q6_K.gguf", "ltx-2.5"), ("Lightricks/LTXv-2.5", "ltx-2.5"), ("ltx-video-0.9", ""), ("wan2.2-ti2v-5b", ""), ("MiniMax-H3", "")]: ck("video family of %s" % t, films.family(t) == w, films.family(t))
roll = lambda card, ram: films.fits(PC(card, ram), int(16.6 * G), int(17.7 * G), int(14.1 * G))
ck("a video model takes turns with its parts", roll(24, 64)[0] == "split"); ck("or is too big for the card, or for main memory", roll(16, 64)[0] is None and "graphics card" in roll(16, 64)[1] and roll(24, 32)[0] is None and "main memory" in roll(24, 32)[1]); ck("no graphics card, no videos", roll(0, 64)[0] is None)
ck("its parts are known by name", films.part("ltx-2.5-audio-vae-bf16.safetensors") and films.part("GEMMA4-12b-with-proj-ltx-2.5-Q8_0.gguf") and not films.part("ltx-2.5-22b-distilled-Q6_K.gguf"))
os.environ.update(OD_LLM=os.path.join(tempfile.gettempdir(), "no-vabrik"), UPD_TEST="1"); sys.argv = ["updates.py"]; import updates
L = lambda *n: "\r\n".join('"%s","4","Console","1","9 K"' % x for x in n)
ck("a model server that runs is seen, one that makes pictures too", updates.busy(L("a.exe", "llama-server.exe")) and updates.busy(L("SD-Server.exe")) and not updates.busy(L("a.exe", "my-sd-server.exe")) and not updates.busy("")); ck("a test looks for its own", updates.busy(L("x.exe"), "X.exe") and not updates.busy(L("llama-server.exe"), "x.exe"))
print("%s" % ("ALL PASS" if not bad else "%d FAILED" % bad)); sys.exit(bool(bad))
