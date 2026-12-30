"""Self-test of gamekit.py through updates.py: four small made-up files from a server on 127.0.0.1, a folder of its own. Touches nothing real, builds nothing."""
import hashlib, http.server, io, json, lzma, os, re, shutil, struct, subprocess, sys, tempfile, threading, zipfile
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE); R = tempfile.mkdtemp(prefix="updtest-kit-"); J = lambda *a: os.path.join(R, *a); bad = []; n = [0]; W = {"raw": {}, "hits": []}
sha = lambda b: hashlib.sha256(b).hexdigest()
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:400]))
    if not c: bad.append(name)
class S(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        W["hits"].append(self.path); b = W["raw"].get(self.path)
        if b is None: self.send_response(404); self.send_header("Content-Length", "0"); self.end_headers(); return
        m = re.match(r"bytes=(\d+)-", self.headers.get("Range") or ""); a = int(m[1]) if m else 0
        self.send_response(206 if m else 200); self.send_header("Content-Length", str(len(b) - a))
        if m: self.send_header("Content-Range", "bytes %d-%d/%d" % (a, len(b) - 1, len(b)))
        self.end_headers(); self.wfile.write(b[a:])
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), S); threading.Thread(target=srv.serve_forever, daemon=True).start(); B = "http://127.0.0.1:%d" % srv.server_port
os.makedirs(J("app", "cards")); os.makedirs(J("st"))
env = dict(os.environ, OD_LLM=R, UPD_TEST="1", UPD_STATE=J("st"), UPD_GH=B, UPD_HF=B, UPD_NPM=B, UPD_LINE='{"online": true, "metered": false}'); env.pop("UPD_CARDS", None); env.pop("UPD_MODELS", None)
def run(*a):
    p = subprocess.run([sys.executable, os.path.join(HERE, "updates.py"), *a], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL, timeout=120); run.err = p.stderr
    run.ev = [json.loads(l) for l in p.stdout.splitlines()] if a[0] != "view" else []
    return json.loads(p.stdout) if a[0] == "view" else p.returncode
def V():          # (what the app reads: the state's own file)
    return json.load(open(J("st", "state.json"), encoding="utf-8"))
try:
    # ---- the game kit for Godot (gamekit.py), with four small made-up files; Clang's is packed as LLVM's installer is: one LZMA stream behind a header
    def zp(files):
        b = io.BytesIO()
        with zipfile.ZipFile(b, "w") as q: [q.writestr(zipfile.ZipInfo(k), v) for k, v in files.items()]
        return b.getvalue()
    def nsis(body, sig=b"NullsoftInst"):
        c = lzma.LZMACompressor(lzma.FORMAT_RAW, filters=[{"id": lzma.FILTER_LZMA1, "lc": 3, "lp": 0, "pb": 2, "dict_size": 1 << 16}])
        return b"MZ" + b"x" * 700 + b"\0" * 4 + b"\xef\xbe\xad\xde" + sig + b"\0" * 8 + bytes([93]) + struct.pack("<I", 1 << 16) + c.compress(body) + c.flush()
    cl, ll, inc = b"clang" * 300000, b"lld" * 5, b"#pragma once"; junk = b"\1" * 2000000; stream = junk + cl + b"between" + ll + inc + junk
    at = lambda b: stream.index(b, len(junk)); table = [["bin/lld-link.exe", at(b"between") + 7, len(ll)], ["lib/clang/18/include/a.h", at(inc), len(inc)], ["bin/clang.exe", len(junk), len(cl)]]
    KF = {"docs/guide.md": "read me", "tool/bgd/cli.py": "", "bgd.cmd": "", "godot.cmd": "", "tool/clang.json": json.dumps(table)}
    def kit(**k):
        W["raw"].update({"/k/godot.zip": zp({"Godot_c.exe": "g"}), "/k/blood.zip": zp({"blood/bin/blood.exe": "b", "blood/share/core.blood": "s"}), "/k/llvm.exe": nsis(stream), "/k/kit.zip": zp(KF)}); W["raw"].update({"/k/" + a.replace("_", "."): b for a, b in k.items()})
        need = {"godot": [".toolchain/godot", ["Godot_c.exe"]], "blood": [".toolchain/blood", ["bin/blood.exe"]], "clang": [".toolchain/clang", ["bin/clang.exe", "bin/lld-link.exe"]], "kit": ["", ["bgd.cmd", "docs/guide.md"]]}
        env["UPD_GAMEKIT"] = json.dumps([[i, i.title(), B + u, sha(W["raw"][u]), len(W["raw"][u])] + need[i] for i, u in [("godot", "/k/godot.zip"), ("blood", "/k/blood.zip"), ("clang", "/k/llvm.exe"), ("kit", "/k/kit.zip")]])
    W["raw"] = {}; kit(); env["UPD_CPP"] = ""; GK = lambda *q: os.path.join(R, "runtime", "godot-kit", *q); G = lambda: V()["gamekit"]
    gh = lambda: sorted(os.path.relpath(os.path.join(r, x), GK()).replace("\\", "/") for r, _, fs in os.walk(GK()) for x in fs); kh = lambda n0: [x for x in W["hits"][n0:] if x.startswith("/k/")]
    n0 = len(W["hits"]); ok("game kit: to look says what there is and how large it is, and fetches nothing", run("gamekit") == 0 and G()["offered"] and not G()["have"] and G()["left"] == G()["size"] > 0 and not kh(n0) and not os.path.exists(GK()), G())
    W["raw"]["/k/blood.zip"] = b"PK" + b"0" * (len(W["raw"]["/k/blood.zip"]) - 2); ok("game kit: a file that is not what its checksum says is not kept, and nothing of it is unpacked", run("gamekit-get") == 1 and not G()["have"] and G()["why"] and G()["want"] and not os.path.exists(GK(".toolchain", "blood")) and os.path.exists(GK("docs", "guide.md")), G())
    n0 = len(W["hits"]); env2 = env["UPD_GAMEKIT"]; kit(); ok("game kit: going on fetches only what is missing", env2 == env["UPD_GAMEKIT"] and run("gamekit-get") == 0 and G()["have"] and G()["tried"] and not G()["why"] and not G()["want"] and "/k/kit.zip" not in kh(n0) and "/k/llvm.exe" in kh(n0), kh(n0))
    rb = lambda *q: open(GK(*q), "rb").read()
    ok("game kit: of Clang's installer the named files are there, byte for byte, and no other", rb(".toolchain", "clang", "bin", "clang.exe") == cl and rb(".toolchain", "clang", "bin", "lld-link.exe") == ll and rb(".toolchain", "clang", "lib", "clang", "18", "include", "a.h") == inc and len([x for x in gh() if x.startswith(".toolchain/clang/")]) == 3, gh())
    ok("game kit: the one folder around an archive falls away, and Godot keeps its settings beside itself", os.path.isfile(GK(".toolchain", "blood", "share", "core.blood")) and os.path.isfile(GK(".toolchain", "godot", "_sc_")), gh())
    ok("game kit: nothing half done and no archive is left over", not [x for x in os.listdir(GK(".toolchain")) if x.startswith("new-")] and not [x for x in os.listdir(J("st", "dl")) if x.split(".")[0] in ("godot", "blood", "llvm", "kit")] if os.path.isdir(J("st", "dl")) else True, os.listdir(GK(".toolchain")))
    n0 = len(W["hits"]); ok("game kit: what is here is not fetched again", run("gamekit-get") == 0 and not kh(n0), kh(n0))
    open(GK("docs", "mine.md"), "w").close(); KF["docs/guide.md"] = "a newer one"; kit(); run("gamekit"); n0 = len(W["hits"]); a = G()
    ok("game kit: a newer kit is offered, and only that is fetched", not a["have"] and 0 < a["left"] < a["size"] and run("gamekit-get") == 0 and G()["have"] and kh(n0) == ["/k/kit.zip"] and rb("docs", "guide.md") == b"a newer one" and not os.path.exists(GK("docs", "mine.md")), (a, kh(n0)))
    os.remove(GK(".toolchain", "clang", "bin", "lld-link.exe")); run("gamekit"); ok("game kit: with a file gone it is no longer called here", not G()["have"] and G()["left"] == len(W["raw"]["/k/llvm.exe"]))
    env["UPD_CPP"] = "the Windows SDK"; ok("game kit: what only the owner can put on a PC is named, and the kit is not called tried", run("gamekit-get") == 0 and G()["have"] and G()["needs"] == "the Windows SDK" and not G()["tried"], G())
    env["UPD_CPP"] = ""; env["UPD_GAMEKIT_TRIAL"] = "no such library"; ok("game kit: a test game that does not work is told", run("gamekit-get") == 1 and "no such library" in G()["why"] and not G()["tried"], G()); env["UPD_GAMEKIT_TRIAL"] = ""
    if os.name == "nt":
        with open(GK(".toolchain", "blood", "bin", "blood.exe"), "rb"): ok("game kit: a kit in use is not half deleted", run("gamekit-drop") == 1 and os.path.isfile(GK("bgd.cmd")) and os.path.isfile(GK(".toolchain", "blood", "bin", "blood.exe")), run.ev[-1:])
    ok("game kit: deleting takes all of it away, and nothing else", run("gamekit-drop") == 0 and not os.path.exists(GK()) and not os.path.exists(GK() + ".old") and not G()["have"] and os.path.isdir(J("app", "cards")) and run("gamekit-drop") == 0)
    for w, k in [("an archive with a path that leaves its folder", dict(blood_zip=zp({"bin/blood.exe": "b", "../../../out.txt": "x"}))), ("a list of Clang's files with such a path", dict(kit_zip=zp({**KF, "tool/clang.json": json.dumps([["../../../out.txt", len(junk), 5]])}))),
                 ("a Clang that is no such installer", dict(llvm_exe=nsis(stream, b"SomethingElse"))), ("a Clang that ends too early", dict(llvm_exe=nsis(junk))), ("a kit without what has to be in it", dict(kit_zip=zp({"bgd.cmd": ""})))]:
        kit(**k); ok("game kit: %s is refused, and the reason is kept" % w, run("gamekit-get") == 1 and G()["why"] and not G()["have"] and not [r for r, _, fs in os.walk(R) if "out.txt" in fs], G()); run("gamekit-drop")
    kit(); run("gamekit-stop"); ok("game kit: leaving it clears the order", not G()["want"] and not G()["why"])
    import gamekit as GP; ok("game kit: the real files are named by version and checksum, from their makers' own pages and Vabrik's", all(re.fullmatch(r"[0-9a-f]{64}", x[3]) and re.match(r"https://github\.com/(godotengine/godot|anomalyco/blood|llvm/llvm-project|avim2/Vabrik)/releases/download/", x[2]) and "latest" not in x[2] for x in GP.PARTS) and 560e6 < sum(x[4] for x in GP.PARTS) < 580e6)
finally:
    srv.shutdown(); shutil.rmtree(R, ignore_errors=True)
print("%s (%d checks)" % ("ALL PASS" if not bad else "FAILED: " + "; ".join(bad), n[0])); sys.exit(bool(bad))
