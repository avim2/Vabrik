"""What a new install does not carry and can fetch afterwards: the small model that runs on the processor of any PC (LFM3 1.7B by LiquidAI, its own
licence; it is passed on with its text). It lies in a release of its own on Vabrik's page, so that it does not come anew with every version. Called by
updates.py (`small-get`, `small-stop`), which owns the state and the downloads. Every file is named here with its SHA-256; nothing is fetched but what
the owner asked for, in the setup's window or here. The voice is fetched the same way by voices.py."""
import json, os, shutil, sysdep, zipfile

PAGE = "https://github.com/avim2/Vabrik/releases/download/parts-1/"
CARD = "lfm3-1.7b"
# where it goes, address, SHA-256, size
FILES = [("models/lfm3-1.7b/LICENSE", PAGE + "LFM3-1.7B-LICENSE.txt", "4d28ca14dedc0b3d0fcc2b3339f0e79931faa33874f3d24f522183a8fc70068c", 10574),
         ("models/lfm3-1.7b/LFM3-1.7B-QAD-Q4_0.gguf", PAGE + "LFM3-1.7B-QAD-Q4_0.gguf", "43a7d09a0e9cba91b63eb7052488b9564569bddfd65754d2e426465e572a7452", 1049615680)]
NAME = "The small model"
def files(U):
    """(tests put small made-up files in the place of the real ones)"""
    t = os.environ.get("UPD_PARTS") if U.TEST else None
    return [tuple(f) for f in json.loads(t)] if t else FILES
def at(U, rel): return os.path.join(U.LLM, *rel.split("/"))
def there(p, size):
    try: return os.path.getsize(p) == size
    except OSError: return False
def card(U): return os.path.join(U.LLM, "app", "cards", CARD + ".json")
def engine(U):
    """the engine its card names comes with every setup file"""
    c = U.rd(os.path.join(U.HERE, "small", CARD + ".json"), {}); d = (c.get("server") or {}).get("build") or "-"
    return c if os.path.exists(os.path.join(U.LLM, d, sysdep.exe("llama-server"))) else None
def show(U):
    left = [f for f in files(U) if not there(at(U, f[0]), f[3])]; S = U.st().get("small") or {}
    return {"have": not left and os.path.exists(card(U)), "left": sum(f[3] for f in left), "why": S.get("why", ""), "can": engine(U) is not None}
def get(U):
    c = engine(U)
    if not c: raise U.Fail("the engine for the small model is not here any more. The whole setup file brings it back; chats, models and settings stay")
    for rel, url, sha, size in files(U):
        p = at(U, rel)
        if there(p, size): continue
        if os.path.exists(p): os.remove(p)                     # (a file of another size: another edition)
        U.fetch(url, p, sha, size, NAME, True)
    if not os.path.exists(card(U)): U.wr(card(U), c)
    U.log("the small model is here")
def act(U, cmd, a):
    S = U.st().setdefault("small", {}); S["why"] = ""; U.save()
    if cmd == "small-stop": return
    try: get(U)
    except (U.Fail, U.Wait) as e: S["why"] = str(e); U.save(); raise
