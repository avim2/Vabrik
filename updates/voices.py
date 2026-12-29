"""The voices this PC can have: the small one that comes with Vabrik, more natural ones that need a graphics card, and a model that makes
a new voice from a description; and beside them the small model that gives sounds their names (src\\voice\\sounds.rs). Called by updates.py
(`voices`, `voices-get`, `voices-stop`, `voices-drop`), which owns the state and the downloads. The list names every file with its SHA-256;
nothing is fetched but what the owner asked for."""
import sysdep
import json, os, re, shutil, zipfile

KOKORO = {
    "af_alloy": "c4a6b876047fd7fb472edf4ebd63cfac7c3b958a7cae7c106e8f038ca6308c45", "af_aoede": "4a004c33430762e2461eedb2013fad808ef4ab3121f5300f554476caf58d8361",
    "af_bella": "f69d836209b78eb8c66e75e3cda491e26ea838a3674257e9d4e5703cbaf55c8b", "af_heart": "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b",
    "af_jessica": "a240a5e3c15b43563d6e923bdca8ef5613a23471d9b77653694012435df23bd8", "af_kore": "9be5221b6a941c04b561959b8ff0b06e809444dcc4ab7e75a7b23606f691819e",
    "af_nicole": "cd2191ab31b914ed7b318416b0e4440fdf392ddad9106a060819aa600a64f59a", "af_nova": "18778272caa0d0eebaea251c35fd635f038434f9eee5e691d02a174bd328414f",
    "af_river": "00a2bcf82b1d86e8f19902ede58c65ccf6c0e43b44b7d74fad54e5d8933c9c30", "af_sarah": "4409fbc125afabacc615d94db5398d847006a737b0247d6892b7a9a0007a2f0a",
    "af_sky": "4435255c9744f3f31659e0d714ab7689bf65d9e77ec1cce060f083912614f0b9", "am_adam": "162b035ed91cfc48b6046982184c645f72edcdd1b82843347f605d7bf7b15716", "am_echo": "3968b92c3c4cd1c4416dbded36c13eaa388a90d5788d02a13e4d781f5f8cf3c3",
    "am_eric": "e8b5be17edd1e3636901ce7598baafe2dc8dd8ff707a0c23bf9e461add7e2832", "am_fenrir": "c27989f741f7ee34d273a39d8a595cc0837d35f5ced9a29b7cc162614616df43",
    "am_liam": "52403be32fd047c6a44517cb0bcd6b134f2a18baa73e70ef41651e0eab921ade", "am_michael": "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1",
    "am_onyx": "da5d135b424164916d75a68ffb4c2abce3d7d5ccc82dd1ee6cf447ce286145e6", "am_puck": "fcf73c989033e9233e0b98713eca600c8c74dcc1614b37009d5450ff4a2274a0",
    "am_santa": "61150cf726ab6c5ed7a99f90a304f91f5a72c00c592e89ec94e5df11c319227a", "bf_alice": "08afa6ba24da61ea5e8efa139e5aadc938d83f0a6da5a900adaf763ac1da5573",
    "bf_emma": "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73", "bf_isabella": "3754352c4aaa46d17f27654ab7518d65b62ad6163a0f55a5f4330c2da2c4e94f",
    "bf_lily": "5e0ee32ebe64a467124976b14e69590746f1c4ce41a12b587a50c862edfea335", "bm_daniel": "6b3194bbceffb746733cbc22c8f593dd44e401a71d53895a2dca891bc595a1e8",
    "bm_fable": "f889083196807b4adb15e9204252165f503b8d33d3982e681c52443c49d798f1", "bm_george": "c4b235a4c1f2cd3b939fed08b899ce9385638b763f7b73a59616c4fc9bd6c9bc",
    "bm_lewis": "b8f671cef828c30e66fdf0b0756a76bba58f6bb3398cbbf27058642acbcedb97",
}
FIRST = ("am_michael", "am_fenrir", "am_puck", "bm_george")
def kokoro(n): return ("voice/models/voices/%s.bin" % n, "/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/voices/%s.bin" % n, KOKORO[n], 522240)
# a zip of which only named files are kept: (its marker file, folder, what to take, address, SHA-256, size)
ORT = {"dir": "voice/runtime/ort/onnxruntime-win-x64-1.32.0", "sub": "lib", "need": ("onnxruntime.dll",), "take": r"onnxruntime\.dll", "url": "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip",
       "sha": "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127", "size": 96945131, "what": "the program behind the small voice"}
AUDIO = {"dir": "voice/engines/audiocpp-0.9.9", "sub": "", "need": ("audiocpp_server.exe", "audiocpp_cli.exe", "ggml.dll", "model_specs/ming3_tts.json", "model_specs/qwen3_tts.json"), "take": r"[A-Za-z0-9_.-]+\.(exe|dll|json)|LICENSE",
         "url": "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.9/audio-v0.9.9-bin-windows-x64-vulkan-portable.zip", "sha": "99e8a05111441e504b9c3df7a4f8c4a3d79abc3fd2c4ea14e50d09e11718295f", "size": 59411087,
         "what": "the program behind the natural voices"}
CED = "/mispeech/ced-base/resolve/db3e14a8db4c21b56b165261c39649741a900e7f/"          # (this very edition of it, whatever is published later)
# what the owner may take off the PC again here: nothing else needs it
DROP = ("sounds",)
# id, name, what it is, graphics card it wants (GB; 0: none), programs, files (where it goes, address, SHA-256, size)
PACKS = [
    ("small", "Small voice (Kokoro)", "Comes with Vabrik. Runs on the processor of any PC. Licence Apache 2.0.", 0, [ORT], [
        ("voice/models/model.onnx", "/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main/onnx/model.onnx", "8fbea51ea711f2af382e88c833d9e288c6dc82ce5e98421ea61c058ce21a34cb", 325532232),
        ("voice/models/config.json", "/hexgrad/Kokoro-82M/resolve/main/config.json", "5abb01e2403b072bf03d04fde160443e209d7a0dad49a423be15196b9b43c17f", 2351),
        ("voice/models/us_gold.json", "https://raw.githubusercontent.com/hexgrad/misaki/main/misaki/data/us_gold.json", "dc414872a49a28ae6c141463d502fd945f3b2fde040484fdc47d00cc4612686f", 3000469),
        ("voice/models/us_silver.json", "https://raw.githubusercontent.com/hexgrad/misaki/main/misaki/data/us_silver.json", "de8f67be911bb6c659187b4a65fd966b6a30e56350e0f790d763210b053ac475", 3099517)] + [kokoro(n) for n in FIRST]),
    ("listen", "Speech recognition (Whisper)", "Turns what you say into text. Licence MIT.", 0, [], [
        ("voice/models/ggml-large-v3-turbo-q5_0.bin", "/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin", "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2", 574041195),
        ("voice/models/ggml-silero-v6.2.0.bin", "/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin", "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987", 885098)]),
    ("sounds", "Names for sounds (CED)", "Tells models what is heard besides speech: a bell, a dog, breaking glass, an engine. It knows 527 kinds of sound and can be wrong. Runs on the processor. Licence Apache 2.0.", 0, [ORT], [
        ("voice/sounds/ced-base/model.onnx", CED + "model.onnx", "1cb33c4300b6c52ae099a5af72058982e673ec79862855961b8b8c10eeaba74c", 86870208),
        ("voice/sounds/ced-base/config.json", CED + "config.json", "ac55e3cecfd75f3cd2e1b1a22ad3f74b4b197655efd7e3a14dd5228293b32dfb", 25059),
        ("voice/sounds/ced-base/preprocessor_config.json", CED + "preprocessor_config.json", "668fbf4f00f9e3915de04fc07a621434ef1746b933662840623a9701291ca55a", 384)]),
    ("more", "More small voices", "24 more American and British voices for the small voice model.", 0, [], [kokoro(n) for n in KOKORO if n not in FIRST]),
    ("natural", "Natural voice (Ming 3.0)", "Sounds much more like a person: two American and two British voices. It takes about 1.3 GB of the graphics card while it talks, which your models cannot use then, and gives it back when it is quiet or the card gets full. The small voice takes none. Licence MIT.", 8, [AUDIO], [
        ("voice/models-ming3/ming-3.0-tts-0.5b-bf16.gguf", "/audio-cpp/Ming-3.0-TTS-0.5B-GGUF/resolve/main/ming-3.0-tts-0.5b-bf16.gguf", "43f108a4e6bb54af13071d0cb345a094e0b011b3b8318d8fb2c61753733f5312", 2998284288)]),
    ("maker", "Voice maker (Qwen3-TTS)", "Makes a new voice from a description in your words. The natural voice then speaks with it. Licence Apache 2.0.", 8, [AUDIO], [
        ("voice/models-qwen3vd/qwen3-tts-12hz-1.7b-voicedesign-q8_0.gguf", "/audio-cpp/audio.cpp-gguf/resolve/main/Qwen3-TTS-12Hz-1.7B-VoiceDesign-GGUF/qwen3-tts-12hz-1.7b-voicedesign-q8_0.gguf", "b86e03d1d2077bbaed157ab7a7fc646c3e309e69afa52c5e1c86b622b4715057", 2817000064)]),
]
def packs(U):
    """(tests put small made-up files in the place of the real ones)"""
    t = os.environ.get("UPD_VOICE_PACKS") if U.TEST else None
    if not t: return PACKS if sysdep.NT else []          # (Vabrik for Linux has no voice yet: its programs there were not tried)
    return [(i, n, w, g, [dict(p, need=tuple(p["need"])) for p in ps], [tuple(f) for f in fs]) for i, n, w, g, ps, fs in json.loads(t)]
def at(U, rel): return os.path.join(U.LLM, *rel.split("/"))
def has(p, size):
    try: return os.path.getsize(p) == size
    except OSError: return False
def prog(U, p): return all(os.path.exists(at(U, "/".join(x for x in (p["dir"], p["sub"], n) if x))) for n in p["need"])
def left(U, ps, fs): return [p for p in ps if not prog(U, p)], [f for f in fs if not has(at(U, f[0]), f[3])]
def best(U):
    """the voice for this PC: the small one, which needs no graphics card. The natural one is proposed only where a model of a good size
    still has its room beside it (16 GB and more; the owner, 27 Dec 2026: "even having the voice take 1.3 is a sacrifice to most")"""
    c = U.hw.card(U.pc()); gb = c["gb"] if c else 0
    return "natural" if gb >= 15.5 and any(i == "natural" for i, *_ in packs(U)) else "small"
def show(U):
    V = U.st().setdefault("voices", {}); c = U.hw.card(U.pc()); gb = c["gb"] if c else 0; out = []
    for i, name, what, g, ps, fs in packs(U):
        lp, lf = left(U, ps, fs)
        out.append({"id": i, "name": name, "what": what, "card": g, "fits": not g or gb >= g - 0.5, "have": not lp and not lf, "size": sum(p["size"] for p in ps) + sum(f[3] for f in fs), "left": sum(p["size"] for p in lp) + sum(f[3] for f in lf)})
    V.update(list=out, best=best(U)); U.save()

def unzip(U, p):
    z = os.path.join(U.STATE, "dl", p["url"].rsplit("/", 1)[-1]); to = at(U, p["dir"])
    U.fetch(p["url"], z, p["sha"], p["size"], p["what"], True); tmp = to + ".new"; shutil.rmtree(tmp, ignore_errors=True)
    with zipfile.ZipFile(z) as f:
        names = f.namelist(); top = names[0].split("/")[0] + "/" if names and "/" in names[0] and all(n.startswith(names[0].split("/")[0] + "/") for n in names) else ""
        for n in f.infolist():
            # only the program's own files, in its own folder or one named folder below it: anything else in the archive stays there
            r = n.filename[len(top):]; m = re.fullmatch(r"(?:(lib|model_specs)/)?([^/\\:]+)", r)
            if n.is_dir() or not m or not re.fullmatch(p["take"], m[2]) or n.file_size > 400 << 20: continue
            d = os.path.join(tmp, m[1] or ""); os.makedirs(d, exist_ok=True)
            with f.open(n) as a, open(os.path.join(d, m[2]), "wb") as b: shutil.copyfileobj(a, b, 1 << 20)
    miss = [n for n in p["need"] if not os.path.exists(os.path.join(tmp, p["sub"], *n.split("/")))]
    if miss: raise U.Fail("%s is not what it should be (no %s)" % (p["what"], miss[0]))
    shutil.rmtree(to, ignore_errors=True); os.replace(tmp, to); os.remove(z)
def get(U, i):
    _, name, _, _, ps, fs = next(x for x in packs(U) if x[0] == i); lp, lf = left(U, ps, fs)
    for p in lp: unzip(U, p)
    for k, (rel, url, sha, size) in enumerate(lf):
        p = at(U, rel)
        if os.path.exists(p): os.remove(p)                     # (a file of another size: half of it, or another edition)
        U.fetch((U.HF if url.startswith("/") else "") + url, p, sha, size, name + (" (%d of %d)" % (k + 1, len(lf)) if len(lf) > 1 else ""), True)

def want(U, ids):
    names = [x[0] for x in packs(U)]; bad = [i for i in ids if i not in names]
    if bad: raise U.Fail("not in the list of voices: " + ", ".join(bad))
    V = U.st().setdefault("voices", {}); V["want"] = [i for i in names if i in set(ids) | set(V.get("want") or [])]; V["why"] = {}; U.save()
def drop(U, ids):
    """take one off this PC again: its own files, never a program that others use too"""
    if [i for i in ids if i not in DROP]: raise U.Fail("this cannot be deleted here")
    V = U.st().setdefault("voices", {}); V["want"] = [i for i in V.get("want") or [] if i not in ids]
    for i, name, _, _, _, fs in packs(U):
        if i not in ids: continue
        for rel, *_ in fs:
            for p in (at(U, rel), at(U, rel) + ".part", at(U, rel) + ".done.json"):
                try: os.remove(p)
                except FileNotFoundError: pass
                except OSError: show(U); raise U.Fail("%s is in use at the moment. Try again when no sound is being listened to" % name)
            try: os.rmdir(os.path.dirname(at(U, rel)))
            except OSError: pass
    show(U)
def go(U):
    """fetch what was asked for, one after the other; one that does not work does not stop the others"""
    V = U.st().setdefault("voices", {}); wait = None
    for i in list(V.get("want") or []):
        try: get(U, i)
        except U.Fail as e: V["why"][i] = str(e)
        except U.Wait as e: V["why"][i] = str(e); wait = e; continue
        V["want"].remove(i); show(U)
    show(U)
    if wait: raise wait
    if V["why"]: raise U.Fail("; ".join(V["why"].values()))
def act(U, cmd, a):
    if cmd == "voices": show(U); return
    if cmd == "voices-stop": U.st().setdefault("voices", {}).update(want=[], why={}); U.save(); return
    try: ids = json.loads(a[0]) if a else []
    except ValueError: ids = None
    if not isinstance(ids, list) or not all(isinstance(i, str) for i in ids): raise U.Fail("the order could not be read")
    if cmd == "voices-drop": drop(U, ids); return
    want(U, ids); go(U)
