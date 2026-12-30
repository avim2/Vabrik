"""The parts of recipes.py that need no page and no engine: which recipe a file's name belongs to, what fits, how large and how long. (The way from a page to the list is in updates_test.py)

  py -3 -X utf8 updates/recipes_test.py"""
import json, os, re, sys, types
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pictures, recipes
GB = recipes.GB; bad = n = 0
def ok(w, c, more=""):
    global bad, n
    n += 1; bad += not c; print(("PASS " if c else "FAIL ") + w + ("" if c else " :: " + str(more)[:600]))
U = types.SimpleNamespace(HERE=os.path.dirname(os.path.abspath(__file__)), pc=lambda: {"ramGb": 64}, hw=types.SimpleNamespace(card=lambda pc: {"gb": U.gb}), gb=24)
A = recipes.known(U); name = lambda f, p="": (recipes.match(U, f, p)[0] or {}).get("name") or recipes.match(U, f, p)[1]
# names as they stand on the makers' and packers' pages
for f, p, want in [("MiniMax-H3-fl2va-UD-Q4_K_XL.gguf", "unsloth/MiniMax-H3-GGUF", "minimax-h3-text-to-av"), ("minimax_h3_fl2va_pruned_int8_convrot.safetensors", "Comfy-Org/MiniMax-H3", "minimax-h3-text-to-av"), ("MiniMax-H3-ref2va-Q3_K_M.gguf", "unsloth/MiniMax-H3-GGUF", "image"),
    ("Wan2.2-TI2V-5B-Q8_0.gguf", "QuantStack/Wan2.2-TI2V-5B-GGUF", "wan2-2-ti2v-5b-txt2video"), ("wan2.2_ti2v_5B_fp16.safetensors", "Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "wan2-2-ti2v-5b-txt2video"), ("Wan2.2-T2V-A14B-LowNoise-Q4_K_M.gguf", "QuantStack/Wan2.2-T2V-A14B-GGUF", "wan2-2-t2v-a14b"),
    ("Wan2.2-I2V-A14B-LowNoise-Q8_0.gguf", "QuantStack/Wan2.2-I2V-A14B-GGUF", "wan2-2-i2v-a14b"), ("wan2.1-t2v-14b-Q5_K_M.gguf", "city96/Wan2.1-T2V-14B-gguf", "wan2-1-t2v-14b"), ("wan2.1_t2v_1.3B_fp16.safetensors", "Comfy-Org/Wan_2.1_ComfyUI_repackaged", "wan2-1-t2v-1-3b"),
    ("wan2.1-i2v-14b-480p-Q4_K_M.gguf", "city96/Wan2.1-I2V-14B-480P-gguf", "wan2-1-i2v-14b"), ("hunyuanvideo1.5_720p_t2v_fp16.safetensors", "Comfy-Org/HunyuanVideo_1.5_repackaged", "hunyuanvideo1-5-720p-txt2video"), ("ltx-2.3-22b-dev-UD-Q4_K_M.gguf", "unsloth/LTX-2.3-GGUF", "ltx-2-3-dev-txt2video"),
    ("Qwen_Image-Q4_K_M.gguf", "QuantStack/Qwen-Image-GGUF", "qwen-image-txt2img"), ("qwen_image_2.1-Q8_0.gguf", "leejet/Qwen-Image-2.1-GGUF", "qwen-image-2-1-txt2img"), ("Krea-2-Turbo-Q6_K.gguf", "realrebelai/KREA-2_GGUFs", "krea2-turbo-txt2img"), ("Krea-2-Base-Q6_K.gguf", "realrebelai/KREA-2_GGUFs", "krea2-raw-txt2img"),
    ("MOSS-Image-Base-Q8_0.gguf", "leejet/MOSS-Image-Base-GGUF", "moss-image-base-txt2img"), ("moss_image_sft_int8_convrot.safetensors", "Comfy-Org/MOSS-Image", "moss-image-sft-txt2img"), ("flux-3-image-klein-Q8_0.gguf", "leejet/flux-3-image-klein-GGUF", "flux3-image-klein-txt2img"), ("flux-3-image-klein-base-Q8_0.gguf", "leejet/flux-3-image-klein-base-GGUF", "flux3-image-klein-base-txt2img"),
    ("ernie-image-turbo-Q4_K_M.gguf", "unsloth/ERNIE-Image-Turbo-GGUF", "ernie-image-turbo-txt2img"), ("mage_flow_turbo_int8_convrot.safetensors", "Comfy-Org/Mage-Flow", "mage-flow-turbo-txt2img"), ("Chroma1-HD-Q8_0.gguf", "silveroxides/Chroma1-HD-GGUF", "chroma-unlocked-v40-txt2img"), ("sd3.5_large-Q4_0.gguf", "city96/stable-diffusion-3.5-large-gguf", "sd3-5-large-txt2img")]:
    ok("%s: %s" % (f, want or "not known for sure"), name(f, p) == want , name(f, p))
for f, p in [("Qwen3-30B-A3B-Q4_K_M.gguf", "unsloth/Qwen3-30B-A3B-GGUF"), ("gemma-4-12b-it-Q8_0.gguf", "unsloth/gemma-4-12b-it-GGUF"), ("my-own-mix.safetensors", "somebody/mix"), ("mochi-1-preview-Q8_0.gguf", "city96/mochi-1-preview-gguf"), ("CogVideoX-5b.gguf", "a/CogVideoX-5b-GGUF")]: ok("%s: nothing here" % f, name(f, p) is None, name(f, p))
# names that look like another model than they are
for f, p, want in [("wan2.2_t2v_low_noise_14B_fp16.safetensors", "Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "wan2-2-t2v-a14b"), ("wan2.2_i2v_low_noise_14B_fp16.safetensors", "", "wan2-2-i2v-a14b"), ("Wan2_1-T2V-14B_fp8_e4m3fn.safetensors", "Kijai/WanVideo_comfy", "wan2-1-t2v-14b"),
    ("hunyuan-video-t2v-720p-Q4_K_M.gguf", "city96/HunyuanVideo-gguf", None), ("hunyuanvideo_t2v_720p.safetensors", "", None), ("hunyuanvideo1.5_480p_t2v_cfg_distilled-Q8_0.gguf", "jayn7/HunyuanVideo-1.5_T2V_480p-GGUF", "quick"),
    ("Qwen_Image_Distill-Q4_K_M.gguf", "QuantStack/Qwen-Image-Distill-GGUF", "quick"), ("qwen_image_layered_bf16.safetensors", "Comfy-Org/Qwen-Image-Layered_ComfyUI", "quick"), ("wan2.2-t2v-rapid-aio-Q4.gguf", "befox/WAN2.2-14B-Rapid-AllInOne-GGUF", "quick"),
    ("sd3.5_large_turbo-Q4_0.gguf", "city96/stable-diffusion-3.5-large-turbo-gguf", "quick"), ("sd3.5_medium-Q4_0.gguf", "city96/stable-diffusion-3.5-medium-gguf", None), ("Chroma1-HD.safetensors", "lodestones/Chroma1-HD", "chroma-unlocked-v40-txt2img"), ("Chroma1-Base.safetensors", "", "chroma-unlocked-v40-txt2img"),
    ("Chroma1-Flash-Q8_0.gguf", "silveroxides/Chroma1-Flash-GGUF", "quick"), ("anima-base-v1.0.safetensors", "circlestone-labs/Anima", "anima-preview-txt2img"), ("flux2-dev-Q4_K_S.gguf", "city96/FLUX.2-dev-gguf", "other"), ("dreamshaperXL_v21TurboDPMSDE.safetensors", "", None)]:
    ok("%s: %s" % (f, want or "not known"), name(f, p) == want, name(f, p))
ok("every reason has its words", all(x["why"] in recipes.NOT for x in A["not"]) and {"quick", "part"} <= set(recipes.NOT))
ok("a page that does not say what it is for is known by its files, one that answers in words is not", recipes.knows(U, "Comfy-Org/Wan_2.2", {"siblings": [{"rfilename": "split_files/diffusion_models/wan2.2_ti2v_5B_fp16.safetensors"}]}) == "videos" and recipes.knows(U, "a/krea-2", {"gguf": {"context_length": 4096}, "siblings": [{"rfilename": "krea-2-raw-Q8_0.gguf"}]}) == "" and recipes.knows(U, "a/b", {}) == "")
ok("a model that changes pictures is known as one", name("Qwen-Image-Edit-2511-Q4_K_M.gguf", "unsloth/Qwen-Image-Edit-2511-GGUF") in ("edits", "image"), name("Qwen-Image-Edit-2511-Q4_K_M.gguf", "unsloth/Qwen-Image-Edit-2511-GGUF"))
ok("the two halves of a model", recipes.other_half("LowNoise/Wan2.2-T2V-A14B-LowNoise-Q8_0.gguf") == "HighNoise/Wan2.2-T2V-A14B-HighNoise-Q8_0.gguf" and recipes.other_half("wan2.2_t2v_low_noise_14B.safetensors") == "wan2.2_t2v_high_noise_14B.safetensors" and recipes.low("a-LowNoise.gguf") and recipes.high("a_high_noise.gguf"))
ok("the recipes belong to the engine that is fetched", A["engine"] in pictures.ENGINE["dir"], (A["engine"], pictures.ENGINE["dir"]))
H = [r for r in A["list"] if r["name"] == "minimax-h3-text-to-av"][0]; W5 = recipes.of(U, "wan2-2-ti2v-5b-txt2video"); C = next(r for r in A["list"] if not r["turns"])
ok("each length is one that its kind can have", [recipes.length(H, s, 24) for s in (2, 5)] == [56, 124] and [recipes.length(W5, s, 16) for s in (1, 2, 5)] == [17, 33, 81] and recipes.length(W5, 0.01, 16) == 5)
ok("clips are as large as the recipe has them, pictures about a million points", recipes.forms(H) == {"wide": [864, 480], "tall": [480, 864], "square": [640, 640]} and recipes.forms(W5)["wide"] == [1088, 608] and recipes.forms(recipes.of(U, "qwen-image-txt2img")) == {"wide": [1344, 768], "tall": [768, 1344], "square": [1024, 1024]}, recipes.forms(H))
ok("every size fits its kind, smaller ones too", all(x % 32 == 0 and 256 <= x <= 2048 for r in A["list"] for k in (1, .75, .5) for s in recipes.forms(r, k).values() for x in s))
ok("parts that take turns: the largest decides on the card, all together in main memory", recipes.fits(U, H, [19 * GB, 17 * GB, 3 * GB])[0] == "split" and recipes.fits(U, H, [23 * GB, 2 * GB])[0] is None and recipes.fits(U, H, [19 * GB, 19 * GB, 19 * GB])[0] is None)
ok("a recipe in which they do not: whole on the card, or waiting in main memory by a switch of the engine", recipes.fits(U, C, [5 * GB, 5 * GB])[::2] == ("card", []) and recipes.fits(U, C, [12 * GB, 12 * GB])[::2] == ("split", ["--offload-to-cpu"]))
U.gb = 0; ok("no graphics card is said", "graphics card of its own" in recipes.fits(U, H, [GB])[1]); U.gb = 24
ok("who a licence leaves out is said", "USA" in recipes.terms(H, "other") and "Apache 2.0" in recipes.terms(W5, "apache-2.0") and "terms of their own" in recipes.terms(W5, "other"))
# nothing in the steps but what is to be there
ok("no recipe reads or writes anything but its model's files", not [r["name"] for r in A["list"] for s in [r["steps"], (r.get("first") or {}).get("steps") or ""] if re.search(r"::(load|save|read|write|open)\b|output_path|https?:|\bimport\b", s)])
ok("each hands back what it made, and takes its values in one place", all(s.count("@values@") == 1 and s.count("fn main(prompt") == 1 and "made = " in s for r in A["list"] for s in [r["steps"]] + ([r["first"]["steps"]] if r.get("first") else [])))
ok("the makers' settings where the engine's are an example: in both scripts of a model", (W5["values"]["fps"], W5["values"]["cfg_scale"]) == ("24", "5.0") and all(re.findall(r"flow_shift = ([\d.]+)", s) == ["5.0"] for s in (W5["steps"], W5["first"]["steps"])) and recipes.of(U, "hunyuanvideo1-5-720p-txt2video")["values"]["fps"] == "24")
ok("a clip without sound names none", not [r["name"] for r in A["list"] if re.search(r"video::encode\([^\n]*audio = \{\}", r["steps"] + ((r.get("first") or {}).get("steps") or ""))])
ok("each part has its page and its file, or is the other half", all(p.get("pair") or p.get("repo") and p.get("path") for r in A["list"] for p in r["parts"]))
ok("the drawn picture for a trial is one", recipes.boat([832, 480])[:4] == b"\x89PNG" and not pictures.flat(recipes.boat([480, 832])))
print("ALL PASS (%d checks)" % n if not bad else "%d of %d FAILED" % (bad, n)); sys.exit(bool(bad))
