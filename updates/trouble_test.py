"""What the update helpers do when something goes wrong: a file that is gone from its page, a full drive, a power cut, a page of a hotel in between, a folder
that lost its program, a link that leads nowhere. Windows and Linux, against a made-up site on 127.0.0.1. Touches nothing real.

  python updates/trouble_test.py"""
import errno, hashlib, http.server, json, os, shutil, subprocess, sys, tempfile, threading, time
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE); NT = os.name == "nt"
T = tempfile.mkdtemp(prefix="vabrik-trouble-"); J = lambda *a: os.path.join(T, *a); bad = []; n = [0]
def ok(name, c, d=""):
    n[0] += 1; print(("ok   " if c else "FAIL ") + name + ("" if c else "   " + str(d)[:700]))
    if not c: bad.append(name)
sha = lambda b: hashlib.sha256(b).hexdigest()
W = {"code": 200, "body": b"", "hits": 0}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self):
        W["hits"] += 1; b = W["body"]; code = W["code"]; r = self.headers.get("Range")
        if code == 200 and r: a, e = r[6:].split("-"); b = b[int(a):int(e) + 1]; code = 206
        self.send_response(code); self.send_header("Content-Length", str(len(b) + W.get("more", 0))); self.end_headers(); self.wfile.write(b)
        if W.get("more"): self.close_connection = True
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); srv.handle_error = lambda *a: None; threading.Thread(target=srv.serve_forever, daemon=True).start(); B = "http://127.0.0.1:%d" % srv.server_port
PC = {"cards": [{"name": "AMD Radeon RX 7900 XTX", "vendor": "amd", "gb": 24.0, "driver": "1"}], "ramGb": 63.7, "ramFreeGb": 50, "cpu": "x", "cores": 8, "threads": 16, "arch": "AMD64", "drive": "D:", "diskFreeGb": 300}
def pc(**k): json.dump(dict(PC, **k), open(J("pc.json"), "w"))
pc()
os.environ.update(UPD_TEST="1", OD_LLM=T, UPD_STATE=J("st"), UPD_CARDS=J("cards"), UPD_MODELS=J("models"), UPD_GH=B, UPD_HF=B, UPD_NPM=B, OD_FAKE_PC=J("pc.json"), UPD_LINE='{"online": true, "metered": false}')
import away, films, hw, own, pictures, setup, sysdep
import updates as U
[os.makedirs(J(x), exist_ok=True) for x in ("st", "cards", "models")]
def said(f, *a, **k):
    """(kind of what it raised, its words)"""
    try: f(*a, **k); return "", ""
    except Exception as e: return type(e).__name__, str(e)
def fresh(**k): U.S.st = None; shutil.rmtree(J("st"), ignore_errors=True); os.makedirs(J("st")); U.st().update(k); return U.st()
def quiet_(f, *a, **k):
    """(its answer, the lines it printed)"""
    import io; o, sys.stdout = sys.stdout, io.StringIO()
    try: r = f(*a, **k); t = sys.stdout.getvalue()
    finally: sys.stdout = o
    return r, t

# ---- a download
fresh(); GOOD = os.urandom(3 * (1 << 20) + 77); W["body"] = GOOD; free = U.free_gb; U.free_gb = lambda p=None: 500.0
synced = []; real_sync, real_wr = os.fsync, U.wr
def sync(fd): synced.append(1); return real_sync(fd)
early = []
def wr(p, v):
    if p.endswith(".done.json") and len(v["done"]) > len(synced): early.append(v)
    return real_wr(p, v)
os.fsync, U.wr = sync, wr; U.fetch(B + "/a.gguf", J("models", "a.gguf"), sha(GOOD), len(GOOD), "a.gguf"); os.fsync, U.wr = real_sync, real_wr
ok("a piece counts as done only once it is on the disk", len(synced) >= 4 and not early, (len(synced), len(early)))
for code, word in ((404, "no longer at"), (410, "no longer at"), (403, "sign in"), (401, "sign in")):
    W.update(code=code, hits=0); r = said(U.fetch, B + "/b.gguf", J("models", "b.gguf"), sha(b"b"), 5 << 20, "b.gguf")
    ok("a file its site does not give (%d) ends the wait at once, with the reason" % code, r[0] == "Fail" and word in r[1] and W["hits"] <= 4, (r, W["hits"]))
W.update(code=503, hits=0); r = said(U.fetch, B + "/b.gguf", J("models", "b.gguf"), sha(b"b"), 5 << 20, "b.gguf"); ok("a site that is only busy is waited for", r[0] == "Wait" and W["hits"] > 20, (r, W["hits"])); W["code"] = 200
U.free_gb = lambda p=None: 20.0
r = said(U.fetch, B + "/c.zip", J("dl", "c.zip"), sha(GOOD), len(GOOD), "a small engine"); ok("a small file comes also with less room than what is kept free for models", r == ("", ""), r)
r = said(U.fetch, B + "/d.gguf", J("models", "d.gguf"), sha(b"d"), 9 * U.GB, "d.gguf"); ok("a big one says what it needs and what to do", r[0] == "Wait" and "needs 9.0 GB and 50 GB have to stay free, but only 20 GB are free. Free some space on " in r[1], r)
r = said(U.fetch, B + "/d.gguf", J("models", "d.gguf"), sha(b"d"), 2 * U.GB, "d.gguf", asked=True); ok("what the owner asked for may use more of it", "15 GB" not in r[1] and r[0] != "Wait" or "stay free" not in r[1], r)
U.free_gb = lambda p=None: 500.0; boom = OSError(errno.ENOSPC, "No space left on device"); ow = U.web
def full(*a, **k): raise boom
U.web = full; r = said(U.fetch, B + "/e.gguf", J("models", "e.gguf"), sha(b"e"), 1 << 20, "e.gguf"); U.web = ow; ok("a full drive is named, and waited for", r == ("Wait", U.FULL), r)
ok("Windows' own number for it counts too", U.full(type("E", (OSError,), {"winerror": 112})(1, "x")) and not U.full(OSError(2, "x")) and not U.full(ValueError()))

# ---- an answer that is none
W["body"] = b"<html>Welcome to the hotel</html>"; r = said(U.js, B + "/api"); ok("a page in between (a hotel, a company) is waited for, in words", r[0] == "Wait" and "sign in" in r[1], r)
W.update(body=b'{"a": 1', more=50); r = said(U.js, B + "/api"); ok("... and so is an answer that was cut off", r[0] == "Wait", r); W.pop("more")
W["body"] = b'{"a": 1}'; ok("a good one is read", U.js(B + "/api") == {"a": 1})

# ---- an engine whose program a virus scanner took
os.makedirs(J("eng", "bin")); open(J("eng", "left.dll"), "w").close(); os.makedirs(J("eng.new")); open(J("eng.new", "server"), "w").close(); U.put_there(J("eng.new"), J("eng")); ok("what is left of a folder without its program does not stand in the way", os.listdir(J("eng")) == ["server"], os.listdir(J("eng")))

# ---- npm and the makers' programs
real = "npm error code ETARGET\nnpm error notarget No matching version found for x@9.\nnpm error notarget In most cases you or one of your dependencies are requesting\nnpm error A complete log of this run can be found in: /x/y.log\n"
e = U.npm_why(real); ok("npm's own reason is told, not where its log lies", isinstance(e, U.Fail) and "No matching version" in str(e) and "ETARGET" in str(e) and "log" not in str(e), e)
ok("a broken connection waits", all(type(U.npm_why("npm error code %s\nnpm error network x\n" % c)) is U.Wait for c in ("ENOTFOUND", "ECONNRESET", "ETIMEDOUT", "E503", "EAI_AGAIN")) and type(U.npm_why("npm error code E404\n")) is U.Fail)
def program(home, v, file): f = sysdep.path(home, "node_modules/@anthropic-ai", file); os.makedirs(os.path.dirname(f), exist_ok=True); open(f, "w").write(v); return f
f = program(J("c1"), "x", "claude-code/bin/claude.exe"); ok("Claude's program is found where its package has it: claude.exe on every system", U.claude_exe(J("c1")) == f, U.claude_exe(J("c1")))
f = program(J("c1"), "x", sysdep.CLAUDE); ok("... and first in the package for this system", U.claude_exe(J("c1")) == f, U.claude_exe(J("c1")))
def pkg(home, v): p = os.path.join(home, "node_modules", "@earendil-works", "pi-coding-agent"); os.makedirs(p, exist_ok=True); json.dump({"version": v}, open(os.path.join(p, "package.json"), "w"))
S = fresh(clis={"pi": {"name": "Pi", "current": "1.0.0", "latest": "2.0.0", "status": "available"}}); pkg(J("pi"), "1.0.0"); keep = U.sh, U.smoke_cli, U.in_use
def npm(args, *a, cwd=None, **k): pkg(cwd, "2.0.0"); return subprocess.CompletedProcess(args, 0, "", "")
def smoke(k, home, want):
    if home == J("pi"): raise subprocess.TimeoutExpired("pi", 60)
U.sh, U.smoke_cli, U.in_use = npm, smoke, lambda *a: False; r = quiet_(said, U.install_cli, "pi")[0]
ok("a new version whose check never ends is taken back", r[0] == "Fail" and "did not answer in time" in r[1] and U.cli_current("pi") == "1.0.0" and S["clis"]["pi"]["status"] == "failed", (r, U.cli_current("pi"), S["clis"]["pi"]))
S = fresh(clis={"pi": {"name": "Pi", "current": "1.0.0", "latest": "2.0.0", "status": "available"}}); U.smoke_cli = lambda *a: None; quiet_(U.install_cli, "pi"); S["clis"]["pi"].update(latest="3.0.0")
npm2 = lambda args, *a, cwd=None, **k: (pkg(cwd, "3.0.0"), subprocess.CompletedProcess(args, 0, "", ""))[1]; U.sh = npm2; quiet_(U.install_cli, "pi"); one, two = [h["n"] for h in S["history"] if h.get("kind") == "cli"]
r = quiet_(said, U.rollback, one)[0]; ok("an older line of the list does not undo a newer update", r[0] == "Fail" and "changed again" in r[1] and U.cli_current("pi") == "3.0.0", (r, U.cli_current("pi")))
r = quiet_(said, U.rollback, two)[0]; ok("the latest one is undone", r == ("", "") and U.cli_current("pi") == "2.0.0", (r, U.cli_current("pi")))
r = quiet_(said, U.rollback, one)[0]; ok("... and then the one before it has nothing to go back to", r[0] == "Fail" and U.cli_current("pi") == "2.0.0", (r, U.cli_current("pi"))); U.sh, U.smoke_cli, U.in_use = keep
def card(i, **k): json.dump(dict({"id": i, "label": i, "server": {"build": "own", "model": "models/a.gguf", "args": []}}, **k), open(J("cards", i + ".json"), "w"))
card("one"); S = fresh(history=[{"n": 1, "what": "model", "text": "x", "kind": "card", "cards": {"one": {"model": "models/gone.gguf"}}}]); r = said(U.rollback, 1); ok("undoing to a file that was deleted is refused", r[0] == "Fail" and "gone.gguf" in r[1], r)

# ---- odd cards, and links that lead nowhere
json.dump({"label": "no name", "server": {"model": "x.gguf"}}, open(J("cards", "odd1.json"), "w")); json.dump({"id": "n", "server": {"model": 5}}, open(J("cards", "odd2.json"), "w")); json.dump({"id": "m", "server": {"model": "x.gguf", "build": 7}}, open(J("cards", "odd3.json"), "w"))
try: os.symlink(J("not", "there.gguf"), J("models", "link.gguf")); link = True
except OSError: link = False                 # (Windows lets only some accounts make one)
fresh(); v = said(U.view); ok("one odd card%s does not take the whole page along" % (" and a dead link" if link else ""), v == ("", "") and [c["id"] for c in U.cards()] == ["one"], v)
look = {"id": "a/b", "name": "b", "maker": "a", "kind": "text", "builds": [{"name": "x", "file": "x.gguf", "size": 5, "parts": [], "best": True, "how": "card"}]}; r = said(away.mark, U, look); ok("... nor the page for adding a model", r == ("", ""), r); r = said(own.loose, U); ok("... nor the files nobody uses", r == ("", ""), r)
[os.remove(J("cards", "odd%d.json" % i)) for i in (1, 2, 3)]; link and os.remove(J("models", "link.gguf"))

# ---- this PC, looked at again
fresh(); quiet_(U.pc); pc(ramGb=127.0); quiet_(U.look_again); same = U.pc()["ramGb"]; U.st()["pc"]["at"] -= U.DAY * 1000 + 5; quiet_(U.look_again); ok("more memory is noticed after a day", same == 63.7 and U.pc()["ramGb"] == 127.0, (same, U.pc()["ramGb"]))
pc(cards=[]); U.st()["pc"]["at"] = 0; quiet_(U.look_again); ok("a card that does not show once is not believed gone", U.pc()["cards"] and U.pc()["at"] > 0, U.pc()); pc()
no = {"cards": [{"name": "NVIDIA GeForce RTX 4090", "vendor": "nvidia", "gb": 0, "driver": ""}], "ramGb": 32}; e = hw.engines(no); ok("a card without its driver is not called no card", "driver" in no.get("note", "") and "no graphics card" not in e[-1]["why"], (no, e))
no = {"cards": [{"name": "Intel UHD Graphics", "vendor": "intel", "gb": 0, "driver": ""}], "ramGb": 32}; e = hw.engines(no); ok("a small built-in one still is", "note" not in no and "no graphics card" in e[-1]["why"], (no, e))

# ---- adding models
if not NT: ok("a file on this PC is known by its place", own.parse("/home/someone/x.gguf") == ("file", "/home/someone/x.gguf"), own.parse("/home/someone/x.gguf"))
F = lambda **k: dict({"name": "Star 4B", "maker": "M", "id": "M/Star", "size": 5, "parts": [{"path": "s-Q4.gguf", "size": 5, "sha": "a"}], "file": "s-Q4.gguf", "status": "added", "model": "models/a.gguf", "card": "try-star-4b"}, **k)
def order(old, new):
    S = fresh(finds={"M/Star": old}); S["picks"] = {}; run = setup.run; setup.run = lambda *a: None
    try: quiet_(setup.act, U, "setup", [json.dumps({"engine": "vulkan", "models": ["M/Star"]})], {"M/Star": new}); return U.st()["finds"]["M/Star"]
    finally: setup.run = run
Q8 = F(parts=[{"path": "s-Q8.gguf", "size": 9, "sha": "b"}], file="s-Q8.gguf"); [Q8.pop(x) for x in ("model", "card", "status")]; Q4 = F(); [Q4.pop(x) for x in ("model", "card", "status")]
f = order(F(), Q8); ok("another file of the same page is set up, not taken for the one that is here", f["status"] == "chosen" and f["file"] == "s-Q8.gguf" and "model" not in f and f["was"]["file"] == "s-Q4.gguf", f)
f = order(F(), Q4); ok("the same file again is left as it is", f["status"] == "added", f)
f = order(F(model="models/gone.gguf"), Q4); ok("one whose file was deleted by hand is fetched again, under its name in the list", f["status"] == "chosen" and "model" not in f and f["card"] == "try-star-4b", f)
f = order(F(makes="pictures", beside={"vae": "models/gone.vae"}), Q4); ok("... also when only a part of it is gone", f["status"] == "chosen", f)
S = fresh(finds={"p": F(model="models/gone.gguf")}); pictures.gone(U, S["finds"]["p"]); x = {"model": "models/gone.gguf"}; r = said(pictures.gone, U, x); ok("a trial that failed begins anew without its file; the owner's own cannot be fetched", "model" not in S["finds"]["p"] and r[0] == "Fail" and "no longer on this PC" in r[1], (S["finds"]["p"], r))
S = fresh(finds={"A/Star": F(card="try-star-4b"), "B/Star": F(maker="B", card=None)}); S["finds"]["B/Star"].pop("card"); card("try-star-4b"); a, b = U.card_name("A/Star"), U.card_name("B/Star"); ok("the same model of another maker gets a card of its own", (a, b) == ("try-star-4b", "try-star-4b-2"), (a, b)); os.remove(J("cards", "try-star-4b.json"))
P = lambda name: {"part": "vae", "repo": "x/Parts", "path": name, "size": 1, "sha": "s"}; at = lambda name: pictures.place(U, P(name)); os.makedirs(os.path.dirname(at("a")), exist_ok=True)
for name in ("mine.vae", "both.vae", "half.vae.part"): open(at(name), "w").close()
os.makedirs(J("models", "m-pic")); S = fresh(finds={"p": F(name="Pic", makes="pictures", dir="models/m-pic", model="models/m-pic/s-Q4.gguf", status="failed", needs=[P("mine.vae"), P("both.vae"), P("half.vae")], beside={"vae": U.rel(at("mine.vae"))}), "q": F(makes="pictures", status="failed", needs=[P("both.vae")])})
quiet_(U.drop, "p"); ok("the parts of a model go with it, but for those that another one needs", sorted(os.listdir(os.path.dirname(at("a")))) == ["both.vae"], os.listdir(os.path.dirname(at("a"))))
for i in (1, 2): open(J("models", "big-0000%d-of-00002.gguf" % i), "wb").write(b"GGUF")
hd, own.header = own.header, lambda p: ({"general.architecture": "llama", "llama.context_length": 4096}, 10 ** 9); r = own.look_file(U, J("models", "big-00002-of-00002.gguf")); own.header = hd; ok("of a model in pieces the first is used, whichever was chosen", r["path"].endswith("big-00001-of-00002.gguf") and r["builds"][0]["file"].endswith("00001-of-00002.gguf"), r)

# ---- a setup goes on while somebody is at this PC, as far as it needs no graphics card
S = fresh(finds={"M/Star": F(status="chosen", model=None)}, setup={"run": {"engine": "vulkan", "models": ["M/Star"], "step": "download", "done": False, "results": {}, "at": 1}}); S["finds"]["M/Star"].pop("model"); did = []
keep = U.engines_here, U.get_model, U.trial_model
def get(i): did.append("get"); S["finds"][i].update(model="models/a.gguf", status="downloaded")
U.engines_here, U.get_model, U.trial_model = (lambda k=None: ["llama.cpp-vulkan-b1"]), get, lambda i, full=True: did.append("trial")
r = quiet_(said, U.step, ["check", "download", "install"])[0]; R = S["setup"]["run"]; ok("a download that was cut off goes on beside the person, and stops where the card is needed", did == ["get"] and r[0] == "Later" and R["step"] == "measure" and "graphics card" in R["why"] and not R.get("stopped") and not R["card"], (did, r, R))
U.check = lambda *a: None; U.due = lambda: []; r = quiet_(said, U.step, ["check", "download"])[0]; ok("... and does not try that again and again", did == ["get"] and r == ("", ""), (did, r)); U.add_model = lambda i, **k: S["finds"][i].update(card="c", status="added")
r = quiet_(said, U.step, ["check", "download", "trial"])[0]; ok("once they are away it is measured", did == ["get", "trial"] and R["done"], (did, r, R)); U.engines_here, U.get_model, U.trial_model = keep
def nospace(U_, card): raise boom
g, setup.go = setup.go, nospace; S["setup"]["run"].update(done=False); r = quiet_(said, setup.run, U)[0]; setup.go = g; ok("a full drive in a setup is waited for, in words", r == ("Wait", U.FULL) and R["why"] == U.FULL and not R.get("stopped"), (r, R))

shutil.rmtree(T, ignore_errors=True); print("ALL PASS (%d checks)" % n[0] if not bad else "%d of %d FAILED: %s" % (len(bad), n[0], "; ".join(bad))); sys.exit(bool(bad))
