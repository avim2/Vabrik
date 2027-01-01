// The adapters between Vabrik and the makers' programs, driven as Vabrik drives them, against programs that only play one: node test/adapters-test.mjs
// (what happens when a program is not there, has lost a conversation, or is stopped at an awkward moment; and the tools of filetools.mjs)
import { spawn } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";
import { edit, run } from "../extensions/filetools.mjs";
import { GONE, SIGNED_OUT, soFar } from "../extensions/shared.mjs";
import { WIN, word } from "../extensions/procs.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url)), EXT = path.join(HERE, "..", "extensions");
const wait = (ms) => new Promise((y) => setTimeout(y, ms));

// ---- this file plays the makers' programs too
if (process.argv.includes("--play")) {
  const a = process.argv, log = (o) => appendFileSync(process.env.PLAY_LOG, JSON.stringify(o) + "\n"), out = (o) => console.log(JSON.stringify(o));
  const resume = a[a.indexOf("--resume") + 1] ?? "", fresh = !a.includes("--resume");
  if (a.includes("--gemini")) {
    log({ fresh, resume, prompt: a[a.indexOf("-p") + 1] });
    if (process.env.PLAY === "slow" && fresh && !existsSync(process.env.PLAY_LOG + ".once")) { writeFileSync(process.env.PLAY_LOG + ".once", ""); await wait(60000); }
    if (!fresh && resume.startsWith("gone")) { console.error("Error: conversation " + resume + " not found"); process.exit(1); }
    out({ conversation_id: "c-new", status: "SUCCESS", response: "Heard." }); process.exit(0);
  }
  let said = ""; process.stdin.setEncoding("utf8"); for await (const d of process.stdin) said += d;
  log({ fresh, resume, prompt: said });
  if (!fresh && resume.startsWith("gone")) { out({ type: "result", subtype: "error_during_execution", is_error: true, errors: ["No conversation found with session ID: " + resume] }); process.exit(1); }
  out({ type: "system", subtype: "init", session_id: "s" });
  if (process.env.PLAY === "busy") for (const attempt of [1, 2, 3]) out({ type: "system", subtype: "api_retry", attempt, max_retries: 10, retry_delay_ms: 1, error_status: 529, error: "server_error" });
  if (process.env.PLAY === "sums") { out({ type: "system", subtype: "status", status: "compacting" }); await wait(60000); }
  out({ type: "assistant", message: { id: "m1", role: "assistant", content: [{ type: "text", text: "Heard." }], usage: { input_tokens: 1, output_tokens: 1 } } });
  out({ type: "result", subtype: "success", is_error: false, result: "Heard.", usage: {} });
  process.exit(0);
}

const T = realpathSync.native(mkdtempSync(path.join(tmpdir(), "vabrik-adapters-"))), at = (...a) => path.join(T, ...a);
let bad = 0, n = 0;
const ok = (name, c, d = "") => { n++; if (!c) { bad++; console.log("FAIL " + name + "   " + (typeof d === "string" ? d : JSON.stringify(d)).slice(0, 900)); } };
for (const d of ["work", "state", "home", "sessions"]) mkdirSync(at(d), { recursive: true });
let no = 0;
/// one adapter; `answer`: what comes back for a question of its
function start(kind, conf, env = {}, answer = {}) {
  const log = at("play-" + ++no + ".jsonl"); writeFileSync(log, "");
  const p = spawn(process.execPath, [path.join(EXT, kind + "-rpc.mjs")], { cwd: T, stdio: ["pipe", "pipe", "pipe"], windowsHide: true,
    env: { ...process.env, ["OD_" + kind.toUpperCase() + "_CONF"]: JSON.stringify({ cwd: at("work"), stateDir: at("state"), sessionDir: at("sessions"), model: "m", policyFile: at("none.json"), ...conf }), PLAY_LOG: log, ...env } });
  const got = []; let err = ""; p.stderr.on("data", (d) => { err += d; });
  const send = (o) => p.stdin.write(JSON.stringify(o) + "\n");
  readline.createInterface({ input: p.stdout }).on("line", (l) => {
    const e = JSON.parse(l); got.push(e);
    if (e.type !== "extension_ui_request" || e.method === "notify") return;
    const t = String(e.title), k = t.startsWith("H1SEND:") ? "send" : t.startsWith("H1APPROVE:") ? "card" : "other";
    const v = k in answer ? answer[k](e) : k === "send" ? JSON.stringify({ allow: true }) : "Deny";
    if (v !== undefined) send({ type: "extension_ui_response", id: e.id, value: v });
  });
  const until = async (f, ms = 20000) => { const end = Date.now() + ms; while (!got.some(f) && Date.now() < end && p.exitCode === null) await wait(20); return got.some(f); };
  return { p, got, send, until, err: () => err, log: () => readFileSync(log, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)),
    settled: (k = 1) => until(() => got.filter((e) => e.type === "agent_settled").length >= k), count: (t) => got.filter((e) => e.type === t).length,
    errors: () => got.filter((e) => e.type === "message_end" && e.message.errorMessage).map((e) => e.message.errorMessage), notes: () => got.filter((e) => e.method === "notify").map((e) => e.message),
    end: () => new Promise((y) => { if (p.exitCode !== null) return y(); p.once("exit", y); p.stdin.end(); }) };
}
const PLAY = fileURLToPath(import.meta.url);
const chat = (name, l) => { const f = at("sessions", name + ".jsonl"); writeFileSync(f, l.map((o) => JSON.stringify(o) + "\n").join("")); return f; };
const said = (role, text, more = {}) => ({ type: "message", id: "a", message: { role, content: [{ type: "text", text }], timestamp: 1, ...more } });
const users = (s) => s.got.filter((e) => e.type === "message_end" && e.message.role === "user").length;

// ---- the maker's program, or the chat's folder, is not there: an answer that says so, and the adapter goes on
for (const [name, conf, want] of [["program", { bin: at("no-such-program.exe") }, /did not start/], ["folder", { bin: PLAY, cwd: at("no-such-folder") }, /folder of this chat is not there/]]) {
  const s = start("claude", { args: ["--play"], ...conf });
  s.send({ type: "prompt", id: 1, message: "Hello" });
  await s.settled(); await wait(300);
  ok("claude, no " + name + ": said once", s.errors().length === 1 && want.test(s.errors()[0]) && s.count("agent_settled") === 1, [s.errors(), s.count("agent_settled"), s.err()]);
  s.send({ type: "get_state", id: 2 });
  ok("claude, no " + name + ": it still answers", await s.until((e) => e.command === "get_state", 5000), s.err());
  await s.end();
}

// ---- Claude no longer has the conversation: a new one that knows what was said
{
  const f = chat("lost", [{ type: "session", version: 3, id: "s-1", claudeSession: "gone-1", cwd: at("work") }, { type: "claude_started", claudeSession: "gone-1" }, said("user", "The garden is blue"), said("assistant", "Noted.", { provider: "claude", claudeOk: true })]);
  const s = start("claude", { bin: PLAY, args: ["--play"], sessionFile: f });
  s.send({ type: "prompt", id: 1, message: "Which colour?" });
  await s.settled(); await wait(200);
  const l = s.log();
  ok("claude, a lost conversation: a new one is told what was said", l.length === 2 && !l[0].fresh && l[1].fresh && l[1].prompt.includes("The garden is blue") && l[1].prompt.trim().endsWith("Which colour?"), l);
  ok("... once, without an error, and it is said", s.count("agent_settled") === 1 && s.count("agent_start") === 1 && users(s) === 1 && !s.errors().length && s.notes().some((t) => /no longer has this conversation/.test(t)), [s.errors(), s.notes()]);
  s.send({ type: "prompt", id: 2, message: "And now?" });
  await s.settled(2);
  const id = readFileSync(f, "utf8").split("\n").filter((x) => x.includes("claude_started")).map((x) => JSON.parse(x).claudeSession).pop();
  ok("... and the next message goes on with that one", s.log().length === 3 && s.log()[2].resume === id && id !== "gone-1", [s.log()[2], id]);
  await s.end();
}
// ---- stopped while Vabrik is still asked something: the program never starts
{
  let s; s = start("claude", { bin: PLAY, args: ["--play", "--tools", "Read,Bash"] }, {}, { card: () => { setTimeout(() => s.send({ type: "abort", id: 9 }), 50); return undefined; } });
  s.send({ type: "prompt", id: 1, message: "Hello" });
  await s.settled(); await wait(500);
  ok("claude, stopped before it began: nothing went out", !s.log().length && s.count("agent_settled") === 1 && s.got.find((e) => e.type === "agent_settled").aborted === true, [s.log(), s.got.slice(-3)]);
  await s.end();
}
// ---- its service is busy
{
  const s = start("claude", { bin: PLAY, args: ["--play"] }, { PLAY: "busy" });
  s.send({ type: "prompt", id: 1, message: "Hello" });
  await s.settled();
  ok("claude, its service is busy: that is said once, and the answer comes", s.notes().filter((t) => t.includes("keeps trying, up to 10 times")).length === 1 && !s.errors().length, s.notes());
  await s.end();
}
// ---- stopped while it sums up
{
  const s = start("claude", { bin: PLAY, args: ["--play"] }, { PLAY: "sums" });
  s.send({ type: "prompt", id: 1, message: "Hello" });
  await s.until((e) => e.type === "compaction_start");
  s.send({ type: "abort", id: 2 });
  await s.settled();
  ok("claude, stopped while it sums up: that is over too", s.count("compaction_start") === 1 && s.count("compaction_end") === 1, s.got.slice(-4));
  await s.end();
}
// ---- Codex has lost it
{
  writeFileSync(at("home", "fake-signed-in"), ""); writeFileSync(at("home", "fake-lost"), "");
  // (the settings Vabrik starts it with: src/codex.rs, FEATURES_OFF)
  const src = readFileSync(path.join(HERE, "..", "src", "codex.rs"), "utf8"), names = (k) => src.match(new RegExp("const " + k + ":[^=]*=[^\"]*([^\\]]*)\\]"))[1].match(/"[a-z_]+"/g).map((x) => x.slice(1, -1));
  const off = names("FEATURES_OFF").filter((x) => !names("ONLY_ASKED").includes(x)).flatMap((x) => ["-c", "features." + x + "=false"]);
  const f = chat("codex", [{ type: "session", version: 3, id: "s-2", cwd: at("work") }, { type: "codex_thread", thread: "gone-2" }, said("user", "The garden is blue"), said("assistant", "Noted.", { provider: "codex", codexOk: true })]);
  const s = start("codex", { bin: path.join(HERE, "fake-codex.mjs"), home: at("home"), sessionFile: f, args: off, perm: "read" }, { FAKE_CODEX_LOG: at("codex.log") });
  s.send({ type: "prompt", id: 1, message: "Which colour?" });
  await s.settled();
  const rpc = readFileSync(at("codex.log.rpc"), "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((x) => x.m?.method === "turn/start").map((x) => x.m.params.input[0].text);
  ok("codex, a lost conversation: a new one is told what was said", rpc.length === 1 && rpc[0].includes("The garden is blue") && rpc[0].endsWith("Which colour?") && !s.errors().length && s.notes().some((t) => /no longer has/.test(t)), [rpc, s.errors(), s.notes(), s.err()]);
  await s.end();
}
// ---- Gemini: stopped in its first answer, and lost
{
  mkdirSync(at("work", ".agents"), { recursive: true });
  const gate = at("state", "gate.json");
  writeFileSync(at("work", ".agents", "hooks.json"), JSON.stringify({ "vabrik-gate": { PreToolUse: [{ hooks: [{ command: "node gemini-gate.mjs " + word(gate) }] }] } }));
  const wrap = at("agy.mjs"); // (it gives the program no words of its own)
  writeFileSync(wrap, "process.argv.push('--play', '--gemini'); await import(" + JSON.stringify(pathToFileURL(PLAY).href) + ");");
  const conf = { bin: wrap, gateConf: gate, resultsDir: at("state"), briefsDir: at("state") };
  let s = start("gemini", conf, { PLAY: "slow" });
  s.send({ type: "prompt", id: 1, message: "The garden is blue" });
  for (let i = 0; i < 400 && !s.log().length; i++) await wait(25);
  s.send({ type: "abort", id: 2 });
  await s.settled();
  s.send({ type: "prompt", id: 3, message: "Which colour?" });
  await s.settled(2);
  let l = s.log();
  ok("gemini, stopped in the first answer: the next message brings it along", l.length === 2 && l[1].fresh && l[1].prompt.includes("The garden is blue") && l[1].prompt.endsWith("Which colour?"), [l, s.errors(), s.err()]);
  await s.end();
  const f = chat("gemini", [{ type: "session", version: 3, id: "s-3", cwd: at("work") }, { type: "gemini_conversation", id: "gone-3" }, said("user", "The garden is blue"), said("assistant", "Noted.", { provider: "gemini" })]);
  s = start("gemini", { ...conf, sessionFile: f });
  s.send({ type: "prompt", id: 1, message: "Which colour?" });
  await s.settled(); l = s.log();
  ok("gemini, a lost conversation: a new one is told what was said", l.length === 2 && l[1].fresh && l[1].prompt.includes("The garden is blue") && !s.errors().length && users(s) === 1, [l, s.errors(), s.err()]);
  await s.end();
}
// ---- a yes that comes after its turn is over runs nothing (served.mjs, in a program of its own: what it says goes to its output)
{
  const f = at("late.mjs");
  writeFileSync(f, `import { serveAll } from ${JSON.stringify(pathToFileURL(path.join(EXT, "served.mjs")).href)};
import { existsSync } from "node:fs";
const V = serveAll({ conf: ${JSON.stringify({ cwd: at("work"), stateDir: at("state"), sessionDir: at("sessions"), model: "m", perm: "run", policyFile: at("none.json") })}, provider: "codex", childEnv: () => process.env });
V.loadOrCreate(); V.busy = true;
V.server.listen(0, "127.0.0.1", async () => {
  const r = fetch("http://127.0.0.1:" + V.server.address().port + "/mcp", { method: "POST", headers: { Authorization: "Bearer " + V.TOKEN, "Content-Type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "write", arguments: { path: "late.txt", content: "x" } } }) }).then((x) => x.text());
  while (!V.waiting.size) await new Promise((y) => setTimeout(y, 10));
  const [k, yes] = [...V.waiting][0];
  V.settled(); V.busy = false; V.busy = true; // (the next turn has begun)
  V.waiting.delete(k); yes("Allow");
  const t = await r;
  console.error(JSON.stringify({ t, there: existsSync(${JSON.stringify(at("work", "late.txt"))}) })); process.exit(0);
});`);
  const p = spawn(process.execPath, [f], { stdio: ["ignore", "ignore", "pipe"], windowsHide: true }); let e = ""; p.stderr.on("data", (d) => { e += d; });
  const t = setTimeout(() => p.kill(), 15000); await new Promise((y) => p.on("close", y)); clearTimeout(t);
  ok("a yes after the end of its turn writes nothing", /turn is over/.test(e) && /"there":false/.test(e), e);
}

// ---- the tools
{
  const f = at("work", "west.txt"), was = Buffer.from("Gr\xfc\xdfe\r\nold\r\n", "latin1"); writeFileSync(f, was);
  const r = edit(f, { old_string: "old", new_string: "new" });
  ok("edit: a file that is not UTF-8 stays as it is", r.isError && readFileSync(f).equals(was), r);
  writeFileSync(f, "one\r\ntwo\r\n"); edit(f, { old_string: "two", new_string: "two\nthree" });
  ok("edit: one line becomes two in a file with Windows line ends", readFileSync(f, "utf8") === "one\r\ntwo\r\nthree\r\n", JSON.stringify(readFileSync(f, "utf8")));
  writeFileSync(f, "one\ntwo\n"); edit(f, { old_string: "two", new_string: "two\nthree" });
  ok("edit: ... and stay plain in one without", readFileSync(f, "utf8") === "one\ntwo\nthree\n");
  // a letter that falls between two pieces
  const half = at("half.mjs"); writeFileSync(half, "const b = Buffer.from('\u00e4'); process.stdout.write(b.subarray(0, 1)); setTimeout(() => process.stdout.write(b.subarray(1)), 200);");
  const q = (p) => "\"" + p + "\"";
  let o = await run(q(process.execPath) + " " + q(half), { cwd: T, env: process.env });
  ok("run: a letter in two pieces is one letter", o.text.includes("\u00e4") && !o.text.includes("\ufffd"), o);
  // a server that was left running holds the output open
  const nap = at("nap.mjs"); writeFileSync(nap, "import { writeFileSync } from 'node:fs'; writeFileSync(" + JSON.stringify(at("nap.pid")) + ", String(process.pid)); console.log('up'); setTimeout(() => {}, 60000);");
  const leave = at("leave.mjs"); writeFileSync(leave, "import { spawn } from 'node:child_process'; const p = spawn(process.execPath, [" + JSON.stringify(nap) + "], { stdio: 'inherit', windowsHide: true }); p.unref(); setTimeout(() => process.exit(0), 1500);");
  const t0 = Date.now(), running = Object.assign(new Set(), { left: new Set() });
  o = await run(q(process.execPath) + " " + q(leave), { cwd: T, env: process.env, running, seconds: 30 });
  ok("run: what a command leaves running does not hold it up", /Exit code 0/.test(o.text) && /up/.test(o.text) && Date.now() - t0 < 15000 && !running.size && (WIN || running.left.size === 1), [o, Date.now() - t0]);
  try { process.kill(Number(readFileSync(at("nap.pid"), "utf8")), "SIGKILL"); } catch {}
}
ok("words that say a conversation is gone", ["No conversation found with session ID: x", "no rollout found for thread id x", "session x not found"].every((t) => GONE.test(t)) && !["model not found: x", "the file does not exist"].some((t) => GONE.test(t)));
ok("words that say nobody is signed in", ["Not logged in", "Invalid API key \u00b7 Please run /login", "OAuth token has expired"].every((t) => SIGNED_OUT.test(t)) && !["src/login.ts: syntax error", "the sign in page failed its test"].some((t) => SIGNED_OUT.test(t)));
{
  const l = Array.from({ length: 200 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: [{ type: "text", text: "part " + i + " " + "x".repeat(2000) }] })), t = soFar(l);
  ok("a long conversation keeps its beginning and its end", t.length < 70000 && t.includes("part 0 ") && t.includes("part 199 ") && !t.includes("part 20 ") && /more left out here/.test(t) && soFar([]) === "", t.length);
}

await wait(200);
rmSync(T, { recursive: true, force: true, maxRetries: 5 });
console.log(bad ? bad + " of " + n + " FAILED" : "ALL PASS (" + n + " checks)");
process.exit(bad ? 1 : 0);
