# The chain program itself (D:\Vabrik\chain\qchain.py) with the real Pi and the real step gate, against a stand-in model that
# answers from a script: a tiny project is planned, changed in three steps and reviewed. What is checked: a request with files
# (a long text and a picture) reaches every question, every session and the review; the old --request still works; a step
# session cannot open the files from their place. No model and no network: the stand-in listens on this PC only.
#   py -3 -X utf8 test/qchain_test.py [<qchain.py>]
import base64, http.server, importlib.util, json, os, re, shutil, struct, subprocess, sys, tempfile, threading, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = HERE
while not os.path.exists(os.path.join(ROOT, "llmroot.py")): ROOT = os.path.dirname(ROOT)
QCHAIN = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "chain", "qchain.py")
bad = 0; count = 0
def ok(name, cond, detail=""):
    global bad, count
    count += 1; bad += not cond
    print(("ok   " if cond else "FAIL ") + name + ("" if cond else "   " + str(detail)[:900])); sys.stdout.flush()

base = tempfile.mkdtemp(prefix="vabrik-qchain-"); repo = os.path.join(base, "proj")
def put(rel, text, root=repo):
    f = os.path.join(root, rel); os.makedirs(os.path.dirname(f), exist_ok=True); open(f, "w", encoding="utf-8", newline="\n").write(text); return f

# ---------------------------------------------------------------- the project
put("src/a.mjs", "export const hello = () => 'hello';\n")
put("README.md", "A greeting.\n")
SMOKE = """import * as a from '../src/a.mjs';
let bad = 0; const t = (n, f) => { let r = false; try { r = f(); } catch {} if (!r) bad++; console.log((r ? 'PASS ' : 'FAIL ') + n); };
t('says hello', () => a.hello() === 'hello');
// more
if (!bad) console.log('ALL PASS'); process.exitCode = bad ? 1 : 0;
"""
put("test/smoke.mjs", SMOKE)
put("qchain.json", json.dumps({"test_cmd": "node test/smoke.mjs", "test_files": ["test/smoke.mjs"], "all_pass": "ALL PASS", "untestable": ["README.md"], "map": ["src/*", "test/*", "README.md"]}))
PLAN = {"acceptance": {"behaviour": "bye() says bye", "check": "node test/smoke.mjs 2>&1 | grep -qF 'PASS says bye'"}, "steps": [
    {"id": 1, "goal": "Add the check says bye", "files": ["test/smoke.mjs"], "check": "node test/smoke.mjs 2>&1 | grep -qF 'FAIL says bye'", "depends_on": []},
    {"id": 2, "goal": "Add bye() to src/a.mjs", "files": ["src/a.mjs"], "check": "node test/smoke.mjs 2>&1 | grep -qF 'PASS says bye'", "depends_on": [1]},
    {"id": 3, "goal": "Mention bye in README.md", "files": ["README.md"], "check": "grep -qF 'and a goodbye' README.md", "depends_on": [2]}]}

# ---------------------------------------------------------------- the picture and the long text that go with the request
def png(w, h, rgb):
    ch = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + ch(b"IDAT", zlib.compress(b"".join(b"\0" + bytes(rgb) * w for _ in range(h)))) + ch(b"IEND", b"")
pic = os.path.join(base, "attach", "0123456789ab", "a picture.png"); os.makedirs(os.path.dirname(pic)); open(pic, "wb").write(png(24, 16, (200, 40, 40)))
B64 = base64.b64encode(open(pic, "rb").read()).decode()
LONG = "Add bye() beside hello().\n\n<attached>\n<file name=\"notes.txt\">\nFIRST-LINE\n" + "a \"quoted\" line of the notes\n" * 1400 + "LAST-LINE\n</file>\n</attached>"
ask_file = os.path.join(base, "request.json"); json.dump({"request": LONG, "pictures": [{"path": pic, "mime": "image/png"}]}, open(ask_file, "w", encoding="utf-8"))

# ---------------------------------------------------------------- the stand-in model
CALLS = []; N_CTX = [131072]
def words(m):
    c = m.get("content"); return c if isinstance(c, str) else "".join(x.get("text") or "" for x in c or [] if x.get("type") == "text")
def pics(m):
    c = m.get("content"); return [x["image_url"]["url"] for x in c if x.get("type") == "image_url"] if isinstance(c, list) else []
def question(p):
    for key, mark in [("behaviour", "Restate it as behaviour"), ("files", "Which files must change"), ("changes", "List the changes needed in THIS file"), ("tests", "List 2 to 4 new named checks"),
                      ("plan", "Turn this into an ordered plan"), ("merge", "Merge them into a list"), ("review", "Look ONLY for problems")]:
        if mark in p: return key
    return "?"
ANSWER = {"behaviour": "bye() returns bye.", "files": '["src/a.mjs"]', "changes": "- add bye()", "tests": "NAME: says bye", "plan": json.dumps(PLAN),
          "review": "FILE(S): README.md\nSEVERITY: CLEANUP", "merge": '[{"title": "a word twice", "files": ["README.md"], "symptom": "none", "evidence": "x", "severity": "CLEANUP", "reviewers": [1, 2, 3]}]', "?": "?"}
def session(msgs):
    """one turn of a step session: the next tool call, or the last words"""
    first = words(next(m for m in msgs if m["role"] == "user")); done = [words(m) for m in msgs if m["role"] == "tool"]
    if "New checks were just added" in first: return "AUDIT: 0 problems."
    step = int(re.search(r"Your step \((\d) of 3\)", first).group(1)); n = len(done)
    if step == 1 and n == 0: return ("edit", {"path": "test/smoke.mjs", "edits": [{"oldText": "// more", "newText": "t('says bye', () => a.bye() === 'bye');"}]})
    if step == 2 and n == 0: return ("read", {"path": pic})                       # (the gate must refuse this)
    if step == 2 and n == 1: return ("write", {"path": "src/a.mjs", "content": "export const hello = () => 'hello';\nexport const bye = () => 'bye';\n"})
    if step == 3 and n == 0: return ("write", {"path": "README.md", "content": "A greeting and a goodbye.\n"})
    return "NOTE: done step %d" % step
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def out(self, b, kind="application/json"):
        self.send_response(200); self.send_header("Content-Type", kind); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self): self.out(json.dumps({"default_generation_settings": {"n_ctx": N_CTX[0]}, "total_slots": 1}).encode())
    def do_POST(self):
        q = json.loads(self.rfile.read(int(self.headers["Content-Length"]))); msgs = [m for m in q["messages"] if m["role"] != "system"]
        if not q.get("stream"):
            k = question(words(msgs[-1])); CALLS.append({"what": k, "text": words(msgs[-1]), "pics": pics(msgs[-1]), "plain": isinstance(msgs[-1]["content"], str)})
            return self.out(json.dumps({"choices": [{"message": {"content": ANSWER[k]}}]}).encode())
        a = session(msgs); first = next(m for m in msgs if m["role"] == "user")
        CALLS.append({"what": "session", "text": words(first), "pics": pics(first), "tools": [words(m) for m in msgs if m["role"] == "tool"]})
        d = {"role": "assistant", "content": a} if isinstance(a, str) else {"role": "assistant", "tool_calls": [{"index": 0, "id": "c%d" % len(CALLS), "type": "function", "function": {"name": a[0], "arguments": json.dumps(a[1])}}]}
        ev = [{"choices": [{"index": 0, "delta": d}]}, {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop" if isinstance(a, str) else "tool_calls"}], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}]
        self.out(b"".join(b"data: " + json.dumps(dict(e, id="x", object="chat.completion.chunk", created=1, model="m")).encode() + b"\n\n" for e in ev) + b"data: [DONE]\n\n", "text/event-stream")
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start(); at = "http://127.0.0.1:%d" % srv.server_address[1]
agent = os.path.join(base, "agent"); os.makedirs(agent)
json.dump({"providers": {"local": {"baseUrl": at + "/v1", "api": "openai-completions", "apiKey": "none", "compat": {"supportsStore": False, "supportsDeveloperRole": False, "supportsReasoningEffort": False, "maxTokensField": "max_tokens"},
           "models": [{"id": "m", "name": "m", "reasoning": False, "input": ["text", "image"], "contextWindow": 131072, "maxTokens": 8000}]}}}, open(os.path.join(agent, "models.json"), "w"))

def run(*args):
    del CALLS[:]
    r = subprocess.run([sys.executable, "-X", "utf8", QCHAIN, *args, "--events", "--endpoint", at, "--agent-dir", agent, "--model", "local/m"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
    evs = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
    return evs, list(CALLS), r.stdout[-1500:] + r.stderr[-1500:]
last = lambda evs, k: next((e for e in reversed(evs) if e["ev"] == k), {})
PLANNING = ["behaviour", "files", "changes", "tests", "plan"]

try:
    plan1, plan2 = os.path.join(base, "p1.json"), os.path.join(base, "p2.json")
    evs, calls, out = run("plan", repo, "--request", "Add bye() \"beside\" hello()", "--out", plan1)
    ok("a request on the command line is planned as before, in plain words", last(evs, "plan").get("clean") is True and [c["what"] for c in calls] == PLANNING and all(c["plain"] and "Add bye() \"beside\" hello()" in c["text"] for c in calls), out)

    evs, calls, out = run("plan", repo, "--request-file", ask_file, "--out", plan2)
    ok("a request from a file, with its files, is planned", last(evs, "plan").get("clean") is True and [c["what"] for c in calls] == PLANNING, out)
    ok("every planning question holds the whole text and the picture as it is", bool(calls) and all("FIRST-LINE" in c["text"] and "LAST-LINE" in c["text"] and c["pics"] == ["data:image/png;base64," + B64] for c in calls), [(c["what"], len(c["text"]), len(c["pics"])) for c in calls])

    evs, calls, out = run("run", repo, "--plan", plan2, "--request-file", ask_file)
    d = last(evs, "done"); ses = [c for c in calls if c["what"] == "session"]
    ok("the plan runs to its end: three steps, the review, the tests pass", d.get("ok") is True and d.get("steps_passed") == 3 and d.get("gate") == "no breaking findings left", out)
    ok("a message longer than a Windows command line reaches the step sessions whole, with the picture", len(LONG) > 32767 and len(ses) >= 7 and all("FIRST-LINE" in c["text"] and "LAST-LINE" in c["text"] and len(c["pics"]) == 1 and c["pics"][0].startswith("data:image/png;base64,") for c in ses),
       [(len(c["text"]), len(c["pics"])) for c in ses])
    seen = [t for c in ses for t in c["tools"] if "Blocked" in t]
    ok("a step session cannot open the file from its place on this PC", bool(seen) and all("only files in this repository" in t for t in seen), [c["tools"] for c in ses])
    revs, merge = [c for c in calls if c["what"] == "review"], [c for c in calls if c["what"] == "merge"]
    ok("the three reviews see the picture and the text; the question that merges them does not need it", len(revs) == 3 and all(c["pics"] == ["data:image/png;base64," + B64] and "LAST-LINE" in c["text"] for c in revs) and len(merge) == 1 and not merge[0]["pics"], [(c["what"], len(c["pics"])) for c in calls])

    evs, calls, out = run("run", repo, "--plan", plan2, "--no-gate")
    ses = [c for c in calls if c["what"] == "session"]
    ok("a plan that is run on its own keeps its request and its picture", last(evs, "done").get("ok") is True and bool(ses) and all("LAST-LINE" in c["text"] and c["pics"] for c in ses), out)

    # a small window: the code that stands beside a long request gets less room, and the question still fits
    spec = importlib.util.spec_from_file_location("qchain", QCHAIN); q = importlib.util.module_from_spec(spec); spec.loader.exec_module(q)
    q.CTX.update(n_ctx=32768); req = "x" * 9000; q.PICS[:] = [{"path": pic, "mime": "image/png"}]; q.ask = lambda *a, **k: "[]"
    small = put("small.py", "# a line of a file\n" * 2600, base); half = q.show_file(base, "small.py", req, "a test")
    ok("a long request takes its room from the code beside it", len(req) + 4500 + len(half) < (32768 - 9000 - 2500) * 2.8 and "too many to show whole" in half, len(half))

    os.remove(pic); evs, calls, out = run("run", repo, "--plan", plan2, "--request-file", ask_file)
    ok("a picture that is gone ends it at once, in words", "no longer there" in out and not calls and not last(evs, "work"), out)
finally:
    srv.shutdown(); shutil.rmtree(base, ignore_errors=True)
    if os.path.exists(base): subprocess.run(["cmd", "/c", "rd", "/s", "/q", base], capture_output=True)
print("ALL PASS (%d)" % count if not bad else "%d of %d FAILED" % (bad, count)); sys.exit(bool(bad))
