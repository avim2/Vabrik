#!/usr/bin/env python3
"""Makes extensions\\recipes.json: the picture engine's own recipes for the kinds of picture and video models that Vabrik sets up by them.

  py -3 -X utf8 installer/recipes.py <folder of the engine>          make it
  py -3 -X utf8 installer/recipes.py <folder of the engine> check    is the file there the one that this engine gives?

stable-diffusion.cpp (MIT) carries a script for each kind of model it knows. The steps in them are kept as they are. Three things are changed, and nothing else:
the values at a script's top become the first lines of its main step, with only numbers and plain words in them; the words and the first picture are handed in
as inputs, not read from a file; and what was made is handed back as bytes, so that the engine reads nothing but the model's files and writes nothing at all.
A script that does more than that does not get in. extensions\\recipes.mjs puts in the size, the length and the places of the files; updates\\recipes.py finds
the recipe for a file and fetches the parts beside it. Nothing of this was tried with every model: a trial picture or clip on the person's own PC decides."""
import json, os, re, sys
HERE = os.path.dirname(os.path.abspath(__file__)); OUT = os.path.join(os.path.dirname(HERE), "extensions", "recipes.json")
TAG = "master-1339-75c49f8"
MAIN = ("model_path", "dit_path", "weights"); HIGH = "high_model_path"; GIVEN = ("prompt", "output_path", "first_frame_path")
C, W, Q4B, Q8B = "Comfy-Org/", "Comfy-Org/Wan_2.1_ComfyUI_repackaged", "Qwen/Qwen3-VL-4B-Instruct-GGUF", "Qwen/Qwen3-VL-8B-Instruct-GGUF"
# where the parts lie that a model needs beside its own file, by the names that the scripts give them. Pages without a form to fill in first
HOMES = {
    "ae.sft": (C + "Lumina_Image_2.0_Repackaged", "split_files/vae/ae.safetensors"),
    "flux2_ae.safetensors": (C + "flux2-dev", "split_files/vae/flux2-vae.safetensors"),
    "Qwen3-VL-4B-Instruct-Q4_K_M.gguf": (Q4B, "Qwen3VL-4B-Instruct-Q4_K_M.gguf"),
    "Qwen3-VL-4B-Instruct-mmproj-BF16.gguf": (Q4B, "mmproj-Qwen3VL-4B-Instruct-F16.gguf"),
    "Qwen2.5-VL-7B-Instruct-Q8_0.gguf": ("mradermacher/Qwen2.5-VL-7B-Instruct-GGUF", "Qwen2.5-VL-7B-Instruct.Q8_0.gguf"),
    "tokenizer_gpt_oss.json": ("openai/gpt-oss-20b", "tokenizer.json"),
    "tokenizer_qwen3.5.json": ("OpenMOSS-Team/MOSS-Image-Base", "tokenizer/tokenizer.json"),
    "gemma-3-12b-it-qat-UD-Q4_K_XL.gguf": ("unsloth/gemma-3-12b-it-GGUF", "gemma-3-12b-it-UD-Q4_K_XL.gguf"),
    "llada_vae.safetensors": ("inclusionAI/LLaDA-Image-Turbo", "vae/diffusion_pytorch_model.safetensors"),
    "mage_vae.safetensors": (C + "Mage-Flow", "vae/mage_flow_vae_bf16.safetensors"),
    "p-h3-image_text_connector.safetensors": ("PrunaAI/P-H3-Image", "text_connector/diffusion_pytorch_model.safetensors"),
    "Qwen3.5-9B-Q4_K_M.gguf": ("unsloth/Qwen3.5-9B-GGUF", "Qwen3.5-9B-Q4_K_M.gguf"),
    "Qwen3VL-8B-Instruct-Q4_K_M.gguf": ("Qwen/Qwen3-VL-8B-Instruct-GGUF", "Qwen3VL-8B-Instruct-Q4_K_M.gguf"),
    "byt5_small_glyphxl_fp16.safetensors": ("Comfy-Org/HunyuanVideo_1.5_repackaged", "split_files/text_encoders/byt5_small_glyphxl_fp16.safetensors"),
    "clip_g.safetensors": ("Comfy-Org/stable-diffusion-3.5-fp8", "text_encoders/clip_g.safetensors"),
    "clip_l.safetensors": ("Comfy-Org/stable-diffusion-3.5-fp8", "text_encoders/clip_l.safetensors"),
    "clip_vision_h.safetensors": ("Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/clip_vision/clip_vision_h.safetensors"),
    "gpt-oss-20b-UD-Q8_K_XL.gguf": ("unsloth/gpt-oss-20b-GGUF", "gpt-oss-20b-UD-Q8_K_XL.gguf"),
    "hunyuanvideo15_vae_fp16.safetensors": ("Comfy-Org/HunyuanVideo_1.5_repackaged", "split_files/vae/hunyuanvideo15_vae_fp16.safetensors"),
    "llada-image-turbo-connectors.safetensors": ("fszontagh/LLaDA-Image-Turbo-GGUF", "llada-image-turbo-connectors.safetensors"),
    "llada-image-turbo-text_encoder-q8_0.gguf": ("fszontagh/LLaDA-Image-Turbo-GGUF", "llada-image-turbo-text_encoder-q8_0.gguf"),
    "ltx-2.3-22b-dev_audio_vae.safetensors": ("unsloth/LTX-2.3-GGUF", "vae/ltx-2.3-22b-dev_audio_vae.safetensors"),
    "ltx-2.3-22b-dev_embeddings_connectors.safetensors": ("unsloth/LTX-2.3-GGUF", "text_encoders/ltx-2.3-22b-dev_embeddings_connectors.safetensors"),
    "ltx-2.3-22b-dev_video_vae.safetensors": ("unsloth/LTX-2.3-GGUF", "vae/ltx-2.3-22b-dev_video_vae.safetensors"),
    "ming_image_0.1_ling_mini_2.0_bf16.safetensors": ("Comfy-Org/Ming-Image", "text_encoders/ming_image_0.1_ling_mini_2.0_bf16.safetensors"),
    "ming_image_vae_bf16.safetensors": ("Comfy-Org/Ming-Image", "vae/ming_image_vae_bf16.safetensors"),
    "minimax_h3_audio_vae_fp32.safetensors": ("Comfy-Org/MiniMax-H3", "vae/minimax_h3_audio_vae_fp32.safetensors"),
    "minimax_h3_image_vae_fp16.safetensors": ("Comfy-Org/MiniMax-H3-Image", "vae/minimax_h3_image_vae_fp16.safetensors"),
    "minimax_h3_video_vae_int8_convrot.safetensors": ("Comfy-Org/MiniMax-H3", "vae/minimax_h3_video_vae_int8_convrot.safetensors"),
    "ministral-3-3b.safetensors": ("Comfy-Org/ERNIE-Image", "text_encoders/ministral-3-3b.safetensors"),
    "model.safetensors": ("google/flan-t5-large", "model.safetensors"),
    "ovis_2.5.safetensors": ("Comfy-Org/Ovis-Image", "split_files/text_encoders/ovis_2.5.safetensors"),
    "p-h3-image_vae_bf16.safetensors": ("PrunaAI/P-H3-Image-Comfy", "vae/p-h3-image_vae_bf16.safetensors"),
    "qwen3vl_32b_minimax_h3-Q4_K_M.gguf": ("leejet/MiniMax-H3-GGUF", "qwen3vl_32b_minimax_h3-Q4_K_M.gguf"),
    "qwen3vl_4b_bf16.safetensors": ("Comfy-Org/Fibo-2.0", "text_encoders/qwen3vl_4b_bf16.safetensors"),
    "qwen_2.5_vl_7b.safetensors": ("Comfy-Org/HunyuanVideo_1.5_repackaged", "split_files/text_encoders/qwen_2.5_vl_7b.safetensors"),
    "qwen_3_06b_base.safetensors": ("circlestone-labs/Anima", "split_files/text_encoders/qwen_3_06b_base.safetensors"),
    "qwen_3_4b.safetensors": ("Comfy-Org/z_image_turbo", "split_files/text_encoders/qwen_3_4b.safetensors"),
    "qwen_image_2.1_vae_bf16.safetensors": ("Comfy-Org/Qwen-Image-2.1", "vae/qwen_image_2.1_vae_bf16.safetensors"),
    "qwen_image_vae.safetensors": ("Comfy-Org/Qwen-Image_ComfyUI", "split_files/vae/qwen_image_vae.safetensors"),
    "t5xxl_fp16.safetensors": ("Comfy-Org/stable-diffusion-3.5-fp8", "text_encoders/t5xxl_fp16.safetensors"),
    "tokenizer.json": ("inclusionAI/Ming-Image-0.1-Design", "mllm/tokenizer.json"),
    "umt5-xxl-encoder-Q8_0.gguf": ("city96/umt5-xxl-encoder-gguf", "umt5-xxl-encoder-Q8_0.gguf"),
    "wan2.2_vae.safetensors": ("Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/vae/wan2.2_vae.safetensors"),
    "wan_2.1_vae.safetensors": ("Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"),
}
# how many pictures a clip of a kind can have: so many at a time, and so many more. And how long one may be at most, in seconds
STEP = {"wan2": (4, 1, 5), "wan2_2_i2v": (4, 1, 5), "wan2_2_ti2v": (4, 1, 5), "hunyuan_video": (4, 1, 5), "lingbot_video": (4, 1, 5), "ltxav": (8, 1, 10), "minimax_h3": (17, 5, 8)}
H3 = "leaves out people and companies in the EU, the UK, South Korea and the USA"
TERMS = {"minimax_h3": "Its licence %s. Read it on its page before you go on." % H3, "minimax_h3_image": "Its licence %s. Read it on its page before you go on." % H3,
    "p_h3_image": "It was made from MiniMax H3, whose licence %s. Read its terms on its page before you go on." % H3,
    "hunyuan_video": "Its licence leaves out the EU, the UK and South Korea. Read it on its page before you go on.",
    "ltxav": "Free to use, unless your company earns 10 million dollars a year or more and uses it for its business.",
    "sd3": "Free to use, unless your company earns 1 million dollars a year or more. Read its licence on its page."}
# what is taken, by the script's name: what the person reads, and what to know of it. (Flux 1 and 2, Z-Image and Stable Diffusion to XL are set up without
# a script: updates\\pictures.py. LTX-2.5: updates\\films.py)
TAKE = {
    "anima/anima-preview-txt2img": ("Anima", {}), "boogu_image/boogu-image-base-txt2img": ("Boogu Image", {}), "chroma/chroma-unlocked-v40-txt2img": ("Chroma", {"as": "chroma-unlocked chroma1-hd chroma1-base"}),
    "chroma_radiance/chroma1-radiance-v0-4-txt2img": ("Chroma1 Radiance", {}), "ernie_image/ernie-image-turbo-txt2img": ("ERNIE-Image Turbo", {}), "ernie_image/ernie-image-txt2img": ("ERNIE-Image", {}),
    "fibo2/fibo2-dev-txt2img": ("Fibo 2", {}), "flux3/flux3-image-klein-base-txt2img": ("FLUX.3 image klein base", {}), "flux3/flux3-image-klein-txt2img": ("FLUX.3 image klein", {}),
    "hidream_o1_image/hidream-o1-image-dev-txt2img": ("HiDream O1 Image", {}), "iris/iris-3b-txt2img": ("Iris 3B", {}), "krea2/krea2-raw-txt2img": ("Krea 2 Raw", {"as": "krea-2-base krea-2-raw"}), "krea2/krea2-turbo-txt2img": ("Krea 2 Turbo", {}),
    "lens/lens-turbo-txt2img": ("Lens Turbo", {}), "lens/lens-txt2img": ("Lens", {}), "llada_image/llada-image-turbo-txt2img": ("LLaDA-Image Turbo", {}), "longcat_image/longcat-image-txt2img": ("LongCat-Image", {}),
    "mage_flow/mage-flow-turbo-txt2img": ("Mage-Flow Turbo", {}), "ming_image/ming-image-0-1-design-txt2img": ("Ming-Image Design", {}), "minimax_h3_image/minimax-h3-image-txt2img": ("MiniMax H3 Image", {}),
    "moss_image/moss-image-base-txt2img": ("MOSS-Image Base", {}), "moss_image/moss-image-sft-txt2img": ("MOSS-Image SFT", {}), "nucleus_image/nucleus-image-txt2img": ("Nucleus-Image", {}), "ovis_image/ovis-image-txt2img": ("Ovis-Image", {}),
    "p_h3_image/p-h3-image-txt2img": ("P-H3 Image", {}), "qwen_image/qwen-image-txt2img": ("Qwen-Image", {}), "qwen_image_2.1/qwen-image-2-1-txt2img": ("Qwen-Image 2.1", {}), "sd3/sd3-5-large-txt2img": ("Stable Diffusion 3.5 Large", {}),
    "hunyuan_video/hunyuanvideo1-5-720p-txt2video": ("HunyuanVideo 1.5", {"set": {"fps": "24"}}), "ltx2/ltx-2-3-dev-txt2video": ("LTX-2.3", {"first": "ltx2/ltx-2-3-dev-img2video"}),
    "minimax_h3/minimax-h3-text-to-av": ("MiniMax H3", {"first": "minimax_h3/minimax-h3-first-last-frame"}), "wan/wan2-1-i2v-14b": ("Wan 2.1 I2V 14B", {}), "wan/wan2-1-t2v-1-3b": ("Wan 2.1 T2V 1.3B", {}), "wan/wan2-1-t2v-14b": ("Wan 2.1 T2V 14B", {}),
    "wan/wan2-2-i2v-a14b": ("Wan 2.2 I2V A14B", {}), "wan/wan2-2-t2v-a14b": ("Wan 2.2 T2V A14B", {}), "wan/wan2-2-ti2v-5b-fastwan-txt2video": ("FastWan 2.2 TI2V 5B", {"first": "wan/wan2-2-ti2v-5b-fastwan-img2video", "set": {"width": "1088", "height": "608", "fps": "24"}}),
    "wan/wan2-2-ti2v-5b-txt2video": ("Wan 2.2 TI2V 5B", {"first": "wan/wan2-2-ti2v-5b-img2video", "set": {"width": "1088", "height": "608", "frames": "49", "fps": "24", "cfg_scale": "5.0", "flow_shift": "5.0"}}),
}
# "set": what stands in the engine's script is an example, and the makers name other settings for their model. Wan 2.2 TI2V 5B is made for 720 lines, 24
# pictures a second, shift 5 and guidance 5: at the example's 480 lines its colours tip into green and a grid lies over the picture (seen here, 30 Dec 2026;
# at 608 lines it is good, and quicker than at 704). HunyuanVideo 1.5 and FastWan are made for 24 pictures a second too
def settle(name, vals, body, own, both=True):
    """a recipe with the settings of its makers"""
    for k, v in own.items():
        if k == "flow_shift":
            body, n = re.subn(r"\bflow_shift = [\d.]+", "flow_shift = " + v, body)
            if n != 1: raise SystemExit("%s: it has no shift to set" % name)
        elif k in vals: vals[k] = v
        elif both: raise SystemExit("%s: it has no %s to set" % (name, k))
    return vals, body


def scripts(folder):
    """{name: text} of the scripts inside the engine's program"""
    b = open(os.path.join(folder, "sd-server.exe" if os.path.exists(os.path.join(folder, "sd-server.exe")) else "sd-server"), "rb").read(); out = {}
    ms = list(re.finditer(rb"([\w.-]+/[\w.-]+)\.dgl[\x00\s]*(?=# version)", b))
    for m in ms:
        end = b.find(b"\0", m.end()); out[m.group(1).decode()] = b[m.end():end].decode("utf-8")
    return out


def parts(text):
    """what a script needs: [(name at its top, file)], and whether it needs more than files, words and one picture"""
    l = []; more = ""
    for head, key, val in re.findall(r"^[ \t]*# @input (\{.*\})[ \t]*\r?\n[ \t]*(\w+) = (.*?)[ \t]*\r?$", text, re.M):
        h = json.loads(head)
        if h.get("type") == "model" and not h.get("list"): l.append((key, json.loads(val).replace("\\", "/").split("/")[-1]))
        elif h.get("type") in ("image", "video", "audio") and key != "first_frame_path": more = more or h["type"]
    return l, more


def ready(name, text):
    """(values, steps, takes a picture) of a script. A script that does something else than expected stops the making"""
    def no(w): raise SystemExit("%s: %s" % (name, w))
    m = re.search(r"^var \{\r?\n(.*?)^\}\r?\n", text, re.M | re.S) or no("no values at its top"); body = text[m.end():].strip() + "\n"; vals = {}
    for s in map(str.strip, m.group(1).splitlines()):
        if not s or s.startswith("#"): continue
        k = re.fullmatch(r"(\w+) = (.*)", s) or no("a line at its top: " + s[:80])
        try: v = json.loads(k.group(2))
        except ValueError: no("a value that is reckoned: " + s[:80])
        # (kept as it is written there: the engine tells 6 from 6.0)
        if k.group(1) not in GIVEN and not (isinstance(v, (int, float)) or isinstance(v, str) and not re.search(r'["\\\x00-\x1f]', v) or isinstance(v, list) and all(isinstance(x, (int, float)) for x in v)): no("a value of another sort: " + s[:80])
        vals[k.group(1)] = k.group(2).strip()
    first = "first_frame_path" in vals; [vals.pop(k, None) for k in GIVEN]
    if first:
        if body.count("first_frame_path") != 1 or "image::load(first_frame_path)" not in body: no("its first picture is used in another way")
        body = body.replace("image::load(first_frame_path)", "image::decode(first, channels = 3)")
    n = [0]
    def film(m):
        f = re.match(r"\{frames = (\w+), fps_num = fps, fps_den = 1\}(?:, audio = (.+))?$", m.group(1)) or no("the clip is put together in another way: " + m.group(1)); n[0] += 1
        # (the engine saves a file with an empty sound, but refuses to hand over bytes with one: a silent clip names none)
        sound = ", audio = " + f.group(2) if f.group(2) and f.group(2).strip() != "{}" else ""
        return "    shown = tensor::shape(%s)\n    still = image::encode(tensor::reshape(%s[:, :, :, 0:1], [shown[0], shown[1], shown[2]]))\n    made = video::encode({frames = %s, fps_num = fps, fps_den = 1}%s, format = \"webm\")\n" % (f.group(1), f.group(1), f.group(1), sound)
    def pic(m): n[0] += 1; return "    made = image::encode(%s)\n" % m.group(1)
    body = re.sub(r"^    saved_path = video::save\(output_path, (.+)\)\r?\n", film, body, flags=re.M); body = re.sub(r"^    saved_path = image::save\(output_path, (.+)\)\r?\n", pic, body, flags=re.M)
    body, k = re.subn(r"^    return \{output_path = saved_path\}\r?$", "    return {made = made%s}" % (", still = still" if "still = " in body else ""), body, flags=re.M)
    if n[0] != 1 or k != 1: no("it hands back what it made in another way")
    # (nothing that reads or writes but the model's own files)
    for w in re.findall(r"\b(?:image|video|audio|tensor|file|io|os|net|http|script)::(?:load|save|read|write|open|fetch|get|run)\w*|\bimport\b|\binclude\b|output_path|saved_path", body): no("it reads or writes: " + w)
    if body.count("fn main() {") != 1: no("no plain main step")
    head = body[:body.index("fn main() {")]
    # (the values stand in the main step, so the steps before it may not lean on them)
    for f in re.finditer(r"^fn (\w+)\(([^)]*)\) \{\r?\n(.*?)^\}", head, re.M | re.S):
        own = set(re.findall(r"\w+", f.group(2))) | set(re.findall(r"^\s*(\w+) = ", f.group(3), re.M)); bare = re.sub(r'"[^"\n]*"', "", f.group(3))
        for k in vals:
            if k not in own and re.search(r"(?<![\w.])%s\b(?!\s*=)" % k, bare): no("%s uses %s" % (f.group(1), k))
    body = body.replace("fn main() {\n", "fn main(prompt%s) {\n@values@\n" % (", first" if first else ""))
    body = "\n".join(l.rstrip() for l in body.splitlines() if not l.strip().startswith("#")) + "\n"
    return vals, body, first


def make(folder):
    all_ = scripts(folder); out = []
    for name, (title, o) in TAKE.items():
        text = all_[name]; ps, more = parts(text); vals, body, first = ready(name, text); vals, body = settle(name, vals, body, o.get("set") or {}); kind = sorted(set(re.findall(r'load_dit\([^)]*?family = "([a-z0-9_.]+)"', text)) | set(re.findall(r'load_checkpoint\([^)]*?family = "([a-z0-9_.]+)"', text)))
        if more: raise SystemExit("%s: it needs a %s" % (name, more))
        main = next(k for k, _ in ps if k in MAIN); clip = "video::encode" in body
        r = {"name": name.split("/")[1], "title": title, "kind": kind[0] if kind else "", "makes": "videos" if clip else "pictures", "file": dict(ps)[main], "main": main, "words": not first, "values": vals, "steps": body,
             # (each part is on the card only while it works, and waits in main memory)
             "turns": len(re.findall(r"\bload_(?!lora)\w+\(", body)) == body.count('params_backend = "cpu"'),
             "parts": [{"key": k, "pair": True} if k == HIGH else dict(zip(("key", "repo", "path"), (k,) + HOMES[f])) for k, f in ps if k != main]}
        if o.get("as"): r["as"] = o["as"]
        if 'load_vae(model_path, family = "sd3")' in body: r["whole"] = True      # everything comes from the one file
        if clip: r["step"], r["plus"], r["most"] = STEP[r["kind"]]
        if r["kind"] in TERMS: r["terms"] = TERMS[r["kind"]]
        if first: r["first"] = {"values": {}, "steps": body}
        elif o.get("first"):
            p2, more = parts(all_[o["first"]]); v2, b2, f2 = ready(o["first"], all_[o["first"]]); v2, b2 = settle(name, v2, b2, o.get("set") or {}, False)
            if p2 != ps or more or not f2: raise SystemExit("%s: its other script needs other files" % name)
            r["first"] = {"values": {k: v for k, v in v2.items() if k not in ("width", "height", "frames", "fps") and vals.get(k) != v}, "steps": b2}
        out.append(r)
    # what the engine knows beside these: so that a file of it is not taken for one of the above
    same = lambda f: re.sub(r"[-_.](i?q\d\w*|int\d+\w*|bf16|f16|fp16|gguf|safetensors)$", "", re.sub(r"[-_.](gguf|safetensors)$", "", f.lower())).replace("_", "-"); done = {same(x["file"]) for x in out}; no = {}
    for name, text in all_.items():
        ps, more = parts(text); f = next((f for k, f in ps if k in MAIN), "")
        # (one file can have several scripts: that it changes pictures is said only where it does nothing else)
        if f and same(f) not in done and name not in TAKE: no.setdefault(f, []).append("edits" if more == "image" and "edit" in name else more or "other")
    no = {f: "other" if "other" in l or re.search(r"flux-?2-dev", f) else l[0] for f, l in no.items()}
    return {"engine": TAG, "from": "stable-diffusion.cpp, MIT, Copyright (c) 2023 leejet", "list": out, "not": [{"file": f, "why": w} for f, w in sorted(no.items())]}


if __name__ == "__main__":
    t = json.dumps(make(sys.argv[1]), ensure_ascii=False, indent=1) + "\n"
    if sys.argv[2:] == ["check"]: ok = open(OUT, encoding="utf-8").read() == t; print("recipes: %s" % ("as this engine gives them" if ok else "CHANGED: make them again")); sys.exit(not ok)
    open(OUT, "w", encoding="utf-8", newline="\n").write(t); d = json.loads(t); print("%s: %d kinds, %d bytes; %d others are known by name" % (OUT, len(d["list"]), len(t), len(d["not"])))
