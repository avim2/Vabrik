// A stand-in for the Claude Code CLI in Vabrik's tests (selected by QD_CLAUDE_BIN, test mode only; it never talks to
// Anthropic). It answers `--version` and `auth status --json` (signed in only when <CLAUDE_CONFIG_DIR>\fake-signed-in
// exists) and, with -p, plays one turn in the CLI's stream-json format: system init, stream_event deltas, assistant
// messages with tool_use blocks, user tool_result blocks and a result. Tool calls go through the --mcp-config server the
// way the real CLI uses it: built-in tools ask the --permission-prompt-tool (Vabrik's approve) first; Vabrik's tools
// are called directly. Behaviour comes from lines of the prompt that start with "@":
//   @say <text>            reply text            @think <text>   a thinking block
//   @note <thought> [:: <words>]   stands before the next tool call, in the same message: its thinking, and behind it what it tells the
//                          person, as the newer models send it (a thinking block of its own)
//   @readask <path>        Read a file outside the working folder (asks approve)
//   @write <path> <text>   Write (asks approve)  @bash <cmd>     Bash (asks approve; never runs anything)
//   @left <ms>             Bash (asks approve): a program goes on for so long after its command is over
//   @read <path>           Read a file in the working folder (the CLI does not ask for those)
//   @edit <path> <old>|<new>  Edit (old_string/new_string, asks approve)
//   @parallel <f1> <f2>    one response: text + two parallel Reads, one event per block (same message id)
//   @runtests [json]       Vabrik's run_tests tool
//   @call <tool> <json>    a Vabrik tool ($SUB = the last sub-agent id seen in a tool result)
//   @refuse                reply "DECLINED: ..."  @fail [words]  an error result (exit 1)
//   @full <words>          an error result with these words, as when a plan is used up. Only for the account in whose folder a file
//                          fake-full is (accounts.rs); its fake-event.json comes before it
//   @heard                 say what this account's own record of the conversation has: every line "Remember <words>" of the messages
//                          before. Needs a file fake-keeps in CLAUDE_CONFIG_DIR: then the program keeps projects/<folder>/<session>.jsonl
//                          as the real one does, and does not find a conversation that is not there
//   @model <part> <order>  the order only when this model's name has that part in it
//   @verdict APPROVE|REJECT  the reply's last line (a review brief gets APPROVE unless @verdict or @noverdict says otherwise)
//   @arch <json>           dispatch(json), then answer every escalation with "go on" and sign off at the report
//   @arch-nosign <json>    dispatch(json) and stop at the dispatcher's report (no sign-off)
//   @sleep <ms>            wait (a long turn: the provider switch and the crash tests stop it midway)
//   @claudemd              say whether the CLI would load the folder's CLAUDE.md (not when CLAUDE_CODE_DISABLE_CLAUDE_MDS=1
//                          or --setting-sources leaves "project" out)
//   (a file fake-next.txt in CLAUDE_CONFIG_DIR: its lines are played with the next message, once)
//   A Read of a path named in --disallowedTools as Read(./<rel>) is denied, as the real CLI denies it.
//   @deaf                  what the owner writes meanwhile is taken in only after the last words, as a turn more
//   @report                the reply carries every part of the brief's "REQUIRED REPORT PARTS:" line (Vabrik's
//                          reminder about missing parts always gets them)
// With --json-schema and --tools WebSearch it is the page finder (extensions\web-find.mjs): it plays <CLAUDE_CONFIG_DIR>\
// fake-find.json, { links: [{ title, url }], pages: [url], answer } or { error }, and writes what it got to fake-find.log.
// Every run is logged (argv, cwd, CLAUDE_CONFIG_DIR, whether an API key was in the environment) to FAKE_CLAUDE_LOG;
// each -p run's prompt and --append-system-prompt-file text also go to FAKE_CLAUDE_LOG + ".prompts".
import { readdirSync, readFileSync, writeFileSync, existsSync, appendFileSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { spawn, execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
const whole = { input: 0, output: 0, cacheRead: 0 };

const argv = process.argv.slice(2);
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const flag = (f) => { const i = argv.indexOf(f); return i >= 0 ? argv[i + 1] : undefined; };
const cfgDir = process.env.CLAUDE_CONFIG_DIR || "";

if (process.env.FAKE_CLAUDE_LOG) {
  try {
    // (the real program gives up on a tool that says nothing for five minutes, unless its server has a time of its own)
    let patience = null; try { patience = JSON.parse(readFileSync(flag("--mcp-config"), "utf8")).mcpServers.vabrik.timeout ?? null; } catch {}
    appendFileSync(process.env.FAKE_CLAUDE_LOG, JSON.stringify({ argv, patience, cwd: process.cwd(), configDir: cfgDir,
      apiKey: Object.keys(process.env).some((k) => /^ANTHROPIC_|^CLAUDE_CODE_OAUTH/i.test(k)), noMds: process.env.CLAUDE_CODE_DISABLE_CLAUDE_MDS === "1", stays: process.env.CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK === "1" && process.env.CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK === "1", room: [process.env.CLAUDE_CODE_AUTO_COMPACT_WINDOW, process.env.CLAUDE_AUTOCOMPACT_PCT_OVERRIDE].join(" "), at: Date.now() }) + "\n");
  } catch {}
}

if (argv.includes("--help")) { console.log("  --prompt-suggestions [value]   (test)"); process.exit(0); }
if (argv.includes("--version")) { console.log("2.1.353 (Claude Code) [Vabrik test fake]"); process.exit(0); }
if (argv[0] === "auth" && argv[1] === "status") {
  const ok = !!cfgDir && existsSync(path.join(cfgDir, "fake-signed-in"));
  const email = ok ? readFileSync(path.join(cfgDir, "fake-signed-in"), "utf8").trim() : "";
  console.log(JSON.stringify(ok ? { loggedIn: true, authMethod: "claude.ai", ...(email.includes("@") ? { email } : {}), subscriptionType: "test" } : { loggedIn: false }));
  process.exit(ok ? 0 : 1);
}
// the chat of such a session is fetched (--teleport) and written into a file by "/export <name>", as the real program did on 29 Dec 2026. What else is typed there goes into fake-teleport.log
if (argv.includes("--teleport")) {
  const id = flag("--teleport"), chats = path.join(cfgDir, "fake-cloud-chats.log"), log = (o) => appendFileSync(path.join(cfgDir, "fake-teleport.log"), JSON.stringify(o) + "\n");
  log({ argv, cwd: process.cwd(), tty: !!process.stdin.isTTY });
  const l = existsSync(chats) ? readFileSync(chats, "utf8").split("\n").filter(Boolean).map((x) => JSON.parse(x)).filter((x) => x.id === id) : [];
  const say = (s) => process.stdout.write(s.replaceAll("\n", "\r\n")), seen = path.join(cfgDir, "fake-trusted.txt");
  if (!process.stdin.isTTY || !l.length) { console.error("Error: Session not found: " + id); process.exit(1); }
  process.stdin.setRawMode(true);
  const next = () => new Promise((r) => process.stdin.once("data", (b) => r(b.toString())));
  if (!(existsSync(seen) ? readFileSync(seen, "utf8").split("\n") : []).includes(process.cwd())) {
    let at = 0;
    for (;;) {
      say("\x1b[2J\x1b[H Trust this folder?\n\n " + process.cwd() + "\n\n Files here can run code without asking.\n\n" + ["No, exit", "Yes, I trust this folder"].map((a, i) => (i === at ? " \u276f " : "   ") + a).join("\n") + "\n\n enter to confirm \u00b7 esc to cancel");
      const k = await next();
      if (k === "\r") break;
      if (k === "\x1b[B") at = 1;
    }
    if (!at) process.exit(1);
    appendFileSync(seen, process.cwd() + "\n");
  }
  // what the session did, once: <CLAUDE_CONFIG_DIR>\fake-work.json = {"branch", "files": {path: text, or null for a file that is gone}}. The real one fetches its branch from GitHub
  const did = path.join(cfgDir, "fake-work.json");
  if (existsSync(did)) {
    const w = JSON.parse(readFileSync(did, "utf8")), g = (...a) => execFileSync("git", ["-c", "user.name=Claude", "-c", "user.email=noreply@anthropic.com", ...a], { stdio: "ignore" });
    rmSync(did);
    let there = true;
    try { g("rev-parse", "--verify", "refs/heads/" + w.branch); } catch { there = false; }
    g("switch", "-q", ...(there ? [w.branch] : ["-c", w.branch]));
    for (const [f, t] of Object.entries(w.files)) { if (t === null) rmSync(f); else { mkdirSync(path.dirname(path.resolve(f)), { recursive: true }); writeFileSync(f, t); } }
    g("add", "-A"); g("commit", "-q", "--allow-empty", "-m", "Work in the cloud");
  }
  // (it still works: something new stands there at every look)
  const busy = existsSync(path.join(cfgDir, "fake-busy")) ? "\u25cf Bash(sleep " + Date.now() + ")\n  \u23bf  (No content)\n\n" : "";
  const chat = "  Claude Code v2.1.358\n\n" + l.map((x) => "\u276f " + x.text.replaceAll("\n", "\n  ") + "   \n  \u23bf  No machine is attached right now.\n     Say so.\n\n\u25cf Bash(echo work >> plants.txt)\n  \u23bf  (No content)\n\n\u25cf Done with **" + x.text.split("\n")[0].replaceAll("*", "") + "**.\n\n  - the first thing\n  - Error: is only a word here\n\n").join("") + busy + "\u2237 Session resumed\n";
  say("\x1b[2J\x1b[H" + chat + "\u276f ");
  let t = "", over = false;
  // (a notice of its own comes up while something is being typed, as on 29 Dec 2026: what was typed waits behind it, and Enter would choose)
  const notice = path.join(cfgDir, "fake-notice");
  for (;;) {
    for (const c of await next()) {
      if (over) {
        if (c === "\x1b" || c === "\r") { log(c === "\r" ? { chose: true } : { closed: true }); over = false; say("\x1b[2J\x1b[H" + chat + "\u276f " + t); }
        continue;
      }
      if (c !== "\r") {
        t += c; say(c);
        if (t.endsWith(".txt") && existsSync(notice)) { rmSync(notice); over = true; say("\n  Autocompact now defaults to 400k tokens\n  \u276f Apply (all models)\n    Keep 1M\n\n  Waiting in the prompt: " + t + "\n\n  enter to confirm \u00b7 esc to close\n"); }
        continue;
      }
      if (t.startsWith("/export ")) { writeFileSync(path.join(process.cwd(), t.slice(8).trim()), chat); say("\nConversation exported\n"); } else log({ sent: t });
      t = "";
    }
  }
}
// a session in the cloud, as the real program began and spoke to one on 29 Dec 2026. <CLAUDE_CONFIG_DIR>\fake-cloud.json says how: {"mode": "" | "upload" | "elsewhere" | "asks" | "error"}
if (argv.includes("--cloud")) {
  const id = "session_01FakeCloud" + String(process.pid).padStart(6, "0"), conf = existsSync(path.join(cfgDir, "fake-cloud.json")) ? JSON.parse(readFileSync(path.join(cfgDir, "fake-cloud.json"), "utf8")) : {};
  const seen = path.join(cfgDir, "fake-trusted.txt"), there = existsSync(seen) ? readFileSync(seen, "utf8").split("\n") : [];
  appendFileSync(path.join(cfgDir, "fake-cloud.log"), JSON.stringify({ argv, cwd: process.cwd(), tty: !!process.stdin.isTTY, hooks: process.env.GIT_CONFIG_KEY_0 + "=" + process.env.GIT_CONFIG_VALUE_0, env: Object.keys(process.env).filter((k) => /^(ANTHROPIC_|CLAUDE)/i.test(k)) }) + "\n");
  if (argv.includes("-p")) {
    if (conf.mode === "error") { console.log(JSON.stringify({ ok: false, error: "session is archived and cannot accept new messages." })); process.exit(1); }
    appendFileSync(path.join(cfgDir, "fake-cloud-chats.log"), JSON.stringify({ id: flag("--cloud"), text: flag("-p").trim() }) + "\n");
    console.log(JSON.stringify({ ok: true, session_id: flag("--cloud"), url: "https://claude.ai/code/" + flag("--cloud") + "?from=cli&m=0" })); process.exit(0);
  }
  if (!process.stdin.isTTY) { console.error("Error: --cloud requires a description. Usage: claude --cloud \"your task description\" is interactive only"); process.exit(1); }
  const say = (s) => process.stdout.write(s.replaceAll("\n", "\r\n")), line = "\u2500".repeat(100) + "\n";
  process.stdin.setRawMode(true);
  // a list with the first answer chosen; the arrows move, Enter takes it
  const ask = (head, answers) => new Promise((done) => {
    let at = 0;
    const draw = () => say("\x1b[2J\x1b[H" + line + head + "\n\n" + answers.map((a, i) => (i === at ? " \u276f " : "   ") + a).join("\n") + "\n\n enter to confirm \u00b7 esc to cancel");
    const hear = (b) => {
      const k = b.toString();
      if (k === "\r") { process.stdin.off("data", hear); say("\x1b[2J\x1b[H"); done(at); } else if (k === "\x1b[B") { at = Math.min(at + 1, answers.length - 1); draw(); }
    };
    process.stdin.on("data", hear); draw();
  });
  if (!there.includes(process.cwd())) {
    const at = await ask(" Trust this folder?\n\n " + (conf.mode === "elsewhere" ? path.dirname(process.cwd()) : process.cwd()) + "\n\n Files here can run code without asking. Learn more: https://code.claude.com/docs/en/permissions", ["No, exit", "Yes, I trust this folder"]);
    if (at !== 1) process.exit(1);
    appendFileSync(seen, process.cwd() + "\n");
  }
  if (conf.mode === "upload" && await ask("  Upload this repository to Anthropic?\n\n  " + process.cwd(), ["No, don't start the session", "Yes, upload it and don't ask again for this repository"]) !== 1) process.exit(1);
  if (conf.mode === "asks") await ask("  Let cloud sessions use this machine's MCP servers?", ["No, keep them to this machine", "Yes"]);
  if (conf.mode === "error") { say("Error: Unable to create cloud session\n"); process.exit(1); }
  await new Promise((r) => setTimeout(r, conf.mode === "slow" ? 15000 : 300));
  appendFileSync(path.join(cfgDir, "fake-cloud-chats.log"), JSON.stringify({ id, text: flag("--cloud") }) + "\n");
  say(`Created cloud session: ${flag("--name")}\nView: https://claude.ai/code/${id}?from=cli&m=0\nResume with: claude --teleport ${id}\n`);
  process.exit(0);
}
if (!argv.includes("-p")) { console.error("fake claude: only -p, --version and auth status"); process.exit(2); }

if (flag("--json-schema") && flag("--tools") === "WebSearch") {
  const q = await readStdin(), f = JSON.parse(readFileSync(path.join(cfgDir, "fake-find.json"), "utf8"));
  appendFileSync(path.join(cfgDir, "fake-find.log"), JSON.stringify({ q, argv, cwd: process.cwd(), env: Object.keys(process.env).filter((k) => /^(ANTHROPIC_|OD_)/i.test(k)) }) + "\n");
  if (f.error) { out({ type: "result", subtype: "error", is_error: true, result: f.error }); process.exit(1); }
  out({ type: "assistant", message: { content: [{ type: "tool_use", id: "t1", name: "WebSearch", input: { query: "a search of Claude's" } }] } });
  out({ type: "user", message: { content: [{ type: "tool_result", tool_use_id: "t1", content: "Web search results for query: \"x\"\n\nLinks: " + JSON.stringify(f.links) + "\n\nSome words." }] } });
  out({ type: "result", subtype: "success", is_error: false, result: "", structured_output: { answer: f.answer, pages: f.pages } });
  process.exit(0);
}
const signedIn = !!cfgDir && existsSync(path.join(cfgDir, "fake-signed-in"));
const session = flag("--session-id") || flag("--resume") || randomUUID();
const model = flag("--model") || "claude-test";
let by = model;
let n = 0;
const nid = (p) => p + "_" + (++n) + "_" + Math.random().toString(16).slice(2, 8);

// (one that is asked for the next message keeps its input open, as the real one does: it takes the first line)
let closed = false;
// with --replay-user-messages its input stays open too: a line that comes while it works is taken in between two steps (after
// @deaf only with the next turn), and it says each message again when it has it, as the real one did on 29 Dec 2026
const replays = argv.includes("--replay-user-messages"), later = [];
let deaf = false, woke = () => {};
const wordsOf = (m) => m.message.content.filter((b) => b.type === "text").map((b) => b.text).join("\n");
function takeIn(lines) {
  if (deaf || !later.length) return false;
  for (const m of later.splice(0)) {
    out({ type: "user", message: m.message, uuid: m.uuid, isReplay: true, session_id: session, parent_tool_use_id: null });
    if (process.env.FAKE_CLAUDE_LOG) appendFileSync(process.env.FAKE_CLAUDE_LOG + ".prompts", JSON.stringify({ session, prompt: wordsOf(m), meanwhile: true, at: Date.now() }) + "\n");
    lines.push(...wordsOf(m).split(/\r?\n/));
  }
  return true;
}
// two requests to the program itself, as the real one answers them (2.1.358, 31 Dec 2026): a message that it has not taken in yet is
// taken back, and a command that runs (@slow) goes on in the background
let slow = null;
const moved = [];
function control(m) {
  const q = m.request || {}, say = (response) => out({ type: "control_response", response: { subtype: "success", request_id: m.request_id, response } });
  if (q.subtype === "cancel_async_message") { const i = later.findIndex((x) => x.uuid === q.message_uuid); if (i >= 0) later.splice(i, 1); return say({ cancelled: i >= 0 }); }
  if (q.subtype === "stop_task") { const x = moved.find((x) => x.task === q.task_id); if (x) x.stop(); return say({}); }
  if (q.subtype === "background_tasks") { const ok = slow?.id === q.tool_use_id; if (ok) { out({ type: "system", subtype: "task_updated", task_id: slow.task, patch: { is_backgrounded: true }, session_id: session }); slow.move(); } return say({ backgrounded: ok }); }
  out({ type: "control_response", response: { subtype: "error", request_id: m.request_id, error: "unknown request" } });
}
async function readStdin() {
  let s = "";
  if (argv.includes("--replay-user-messages")) { // (not by its name: the page finder above asks before that has a value)
    return new Promise((r) => {
      let rest = "", first = true;
      process.stdin.on("end", () => { closed = true; woke(); });
      process.stdin.on("data", (d) => {
        rest += d;
        for (let i; (i = rest.indexOf("\n")) >= 0; rest = rest.slice(i + 1)) if (first) { first = false; r(rest.slice(0, i + 1)); } else { const m = JSON.parse(rest.slice(0, i)); if (m.type === "control_request") control(m); else { later.push(m); woke(); } }
      });
    });
  }
  if (argv.includes("--prompt-suggestions")) {
    process.stdin.on("end", () => { closed = true; });
    return new Promise((r) => process.stdin.on("data", (d) => { s += d; if (s.includes("\n")) r(s); }));
  }
  for await (const d of process.stdin) s += d;
  return s;
}

// ---- MCP client (the --mcp-config server: Vabrik's loopback server)
let mcp = null, rpcId = 0;
async function rpc(method, params) {
  if (!mcp) {
    const c = JSON.parse(readFileSync(flag("--mcp-config"), "utf8")).mcpServers.vabrik;
    mcp = { url: c.url, headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream", ...(c.headers || {}) } };
    await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "fake-claude", version: "0" } });
    await fetch(mcp.url, { method: "POST", headers: mcp.headers, body: JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) });
  }
  const r = await fetch(mcp.url, { method: "POST", headers: mcp.headers, body: JSON.stringify({ jsonrpc: "2.0", id: ++rpcId, method, params }) });
  const j = await r.json();
  if (j.error) throw new Error(j.error.message);
  return j.result;
}
async function callMcp(name, args, toolUseId) {
  const r = await rpc("tools/call", { name, arguments: args, _meta: { "claudecode/toolUseId": toolUseId } });
  return { text: (r.content || []).map((c) => c.text || "").join("\n"), isError: !!r.isError, pics: (r.content || []).filter((c) => c.type === "image" && /^iVBOR/.test(c.data)).length,
    // (as Claude Code hands a tool's pictures on in its own stream)
    shown: (r.content || []).filter((c) => c.type === "image").map((c) => ({ type: "image", source: { type: "base64", media_type: c.mimeType, data: c.data } })) };
}

// ---- stream-json output helpers
let lastSub = "", kept = [];
// what the turn really used (the result event reports it, with a cost, the way the real CLI does)
const tot = { input: 0, output: 0, cacheRead: 0 };
let note = null;
function toolUse(name, input) {
  const id = nid("toolu");
  tot.input += 50; tot.output += 10;
  if (note) {
    const mid = nid("msg"), use = { input_tokens: 50, output_tokens: 10 }, send = (event) => out({ type: "stream_event", event, session_id: session, parent_tool_use_id: null });
    const whole = (block, why) => out({ type: "assistant", message: { id: mid, type: "message", role: "assistant", model, content: [block], stop_reason: why, usage: use }, session_id: session, parent_tool_use_id: null });
    send({ type: "message_start", message: { id: mid, role: "assistant", model, content: [], usage: use } });
    note.forEach((x, index) => {
      send({ type: "content_block_start", index, content_block: { type: "thinking", thinking: "", signature: "" } });
      for (const part of [x.slice(0, 7), x.slice(7)]) if (part) send({ type: "content_block_delta", index, delta: { type: "thinking_delta", thinking: part } });
      whole({ type: "thinking", thinking: x, signature: "x" }, null);
    });
    note = null;
    whole({ type: "tool_use", id, name, input }, "tool_use");
    return id;
  }
  out({ type: "assistant", message: { id: nid("msg"), type: "message", role: "assistant", model, content: [{ type: "tool_use", id, name, input }], stop_reason: "tool_use",
    usage: { input_tokens: 50, output_tokens: 10 } }, session_id: session, parent_tool_use_id: null });
  return id;
}
// one response with a text block and two parallel tool calls, sent the way the real CLI sends it: one "assistant" event
// per content block, all with the same message id and the early (too low) output count, the final count in message_delta
function parallelReads(files) {
  const mid = nid("msg");
  const early = { input_tokens: 4000, cache_read_input_tokens: 500, output_tokens: 1 };
  const ev = (event) => out({ type: "stream_event", event, session_id: session, parent_tool_use_id: null });
  const asst = (block) => out({ type: "assistant", message: { id: mid, type: "message", role: "assistant", model, content: [block], stop_reason: null, usage: early }, session_id: session, parent_tool_use_id: null });
  ev({ type: "message_start", message: { id: mid, role: "assistant", model, content: [], usage: early } });
  // an event with no content of its own (the real CLI sends these; no empty reply may come of it)
  out({ type: "assistant", message: { id: mid, type: "message", role: "assistant", model, content: [], stop_reason: null, usage: early }, session_id: session, parent_tool_use_id: null });
  asst({ type: "text", text: "Reading " + files.length + " files at once." });
  const ids = files.map((f) => { const id = nid("toolu"); asst({ type: "tool_use", id, name: "Read", input: { file_path: path.resolve(process.cwd(), f) } }); return id; });
  ev({ type: "message_delta", delta: { stop_reason: "tool_use" }, usage: { output_tokens: 77 } });
  tot.input += 4000; tot.cacheRead += 500; tot.output += 77;
  files.forEach((f, i) => {
    let c; try { c = readFileSync(path.resolve(process.cwd(), f), "utf8"); } catch (e) { c = String(e); }
    toolResult(ids[i], c, false);
  });
}
function toolResult(id, text, isError, shown = []) {
  const m = String(text).match(/sub-[0-9a-f]{10}/g);
  if (m) lastSub = m[m.length - 1];
  out({ type: "user", message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: Array.isArray(text) ? text : [{ type: "text", text: String(text) }, ...shown], is_error: !!isError }] }, session_id: session, parent_tool_use_id: null });
}
async function builtin(name, input) {
  const id = toolUse(name, input);
  const r = await callMcp("approve", { tool_name: name, input, tool_use_id: id }, id);
  let d; try { d = JSON.parse(r.text); } catch { d = { behavior: "deny", message: r.text }; }
  if (d.behavior !== "allow") { toolResult(id, "Permission denied: " + (d.message || ""), true); return null; }
  return { id, input: d.updatedInput || input };
}
async function od(tool, args) {
  const id = toolUse("mcp__vabrik__" + tool, args);
  const r = await callMcp(tool, args, id);
  toolResult(id, r.text, r.isError, r.shown);
  return r;
}
const sub = (s) => s.replace(/\$SUB/g, lastSub);

// a look at the plan alone (src\plans.rs): questions about the program, and no message to a model
function look() {
  let rest = "";
  process.stdin.on("data", (d) => {
    rest += d;
    for (let i; (i = rest.indexOf("\n")) >= 0; rest = rest.slice(i + 1)) {
      const m = JSON.parse(rest.slice(0, i)), re = (response) => out({ type: "control_response", response: { subtype: "success", request_id: m.request_id, response } });
      if (m.type !== "control_request") { console.error("fake claude: a message without a model"); process.exit(2); }
      if (m.request.subtype === "initialize") {
        const f = path.join(cfgDir || ".", "fake-models.json");
        re({ commands: [], models: existsSync(f) ? JSON.parse(readFileSync(f, "utf8")) : [] });
      }
      if (m.request.subtype === "get_usage") {
        const f = path.join(cfgDir || ".", "fake-plan.json"), quiet = process.env.CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC;
        re({ session: { total_cost_usd: 0 }, subscription_type: "max", rate_limits_available: signedIn, rate_limits: quiet || !existsSync(f) ? null : JSON.parse(readFileSync(f, "utf8")), behaviors: null });
      }
    }
  });
  process.stdin.on("end", () => process.exit(0));
}
async function main() {
  if (flag("--input-format") === "stream-json" && !flag("--model")) return look();
  let prompt = await readStdin(), blocks = [];
  // --input-format stream-json: one JSON line for each message, its content in blocks (text, pictures, PDFs)
  if (flag("--input-format") === "stream-json") {
    const m = JSON.parse(prompt.trim().split("\n")[0]);
    if (m.type !== "user" || m.message?.role !== "user") { console.error("fake claude: not a user message"); process.exit(2); }
    blocks = m.message.content.filter((b) => b.type !== "text").map((b) => ({ type: b.type, media: b.source?.media_type, bytes: Buffer.from(b.source?.data || "", "base64").length, head: Buffer.from(b.source?.data || "", "base64").subarray(0, 4).toString("latin1") }));
    prompt = m.message.content.filter((b) => b.type === "text").map((b) => b.text).join("\n");
  }
  if (process.env.FAKE_CLAUDE_LOG) {
    let system = "";
    try { system = readFileSync(flag("--append-system-prompt-file") || "", "utf8"); } catch {}
    try { appendFileSync(process.env.FAKE_CLAUDE_LOG + ".prompts", JSON.stringify({ session, prompt, blocks, system, at: Date.now() }) + "\n"); } catch {}
  }
  out({ type: "system", subtype: "init", session_id: session, cwd: process.cwd(), model, tools: (flag("--tools") || "").split(","), mcp_servers: [{ name: "vabrik", status: "connected" }], permissionMode: flag("--permission-mode") });
  if (!signedIn) {
    out({ type: "result", subtype: "error_during_execution", is_error: true, result: "Not logged in · Please run /login", session_id: session });
    process.exit(1);
  }
  if (existsSync(path.join(cfgDir, "fake-keeps"))) {
    const dir = path.join(cfgDir, "projects", process.cwd().replace(/[^A-Za-z0-9]/g, "-")), f = path.join(dir, session + ".jsonl");
    if (flag("--resume") && !existsSync(f)) {
      out({ type: "result", subtype: "error_during_execution", is_error: true, result: "No conversation found with session ID: " + session, session_id: session });
      process.exit(1);
    }
    kept = existsSync(f) ? readFileSync(f, "utf8").split("\n").filter(Boolean).map((x) => JSON.parse(x).prompt) : [];
    mkdirSync(dir, { recursive: true });
    appendFileSync(f, JSON.stringify({ prompt }) + "\n");
  }
  // "Compact now" gives the CLI its own command
  if (prompt.startsWith("/compact")) {
    out({ type: "system", subtype: "compact_boundary", session_id: session, compact_metadata: { trigger: "manual", pre_tokens: 5000, post_tokens: 900 } });
    out({ type: "result", subtype: "success", is_error: false, result: "", session_id: session, num_turns: 1, duration_ms: 5, total_cost_usd: 0, usage: { input_tokens: 0, output_tokens: 0 }, modelUsage: {} });
    return;
  }
  // a question beside the work: only the owner's words of now, not what the record of the chat repeats
  if (/You answer on the side/.test(flag("--append-system-prompt") || "")) prompt = prompt.split("# The owner's message now").pop();
  // orders for a message that Vabrik writes itself, which cannot carry any: taken once
  const orders = path.join(cfgDir, "fake-next.txt");
  if (existsSync(orders)) { prompt += "\n" + readFileSync(orders, "utf8"); rmSync(orders); }
  if (replays) out({ type: "user", message: { role: "user", content: [{ type: "text", text: prompt }] }, uuid: randomUUID(), isReplay: true, session_id: session, parent_tool_use_id: null });
  // (what was said in a conversation that is gone orders nothing any more)
  let lines = (/^\(Vabrik: your program no longer has/m.test(prompt) ? prompt.slice(prompt.lastIndexOf("\n---\n")) : prompt).split(/\r?\n/);
  for (;;) {
    await play(lines);
    if (!replays) break;
    // (a command in the background ends: the model is told, and goes on with what stood behind it)
    const x = moved.shift();
    if (x) {
      const cut = await Promise.race([x.over.then(() => false), x.cut]);
      writeFileSync(x.file, (cut ? "half of it" : x.said) + "\n");
      out({ type: "system", subtype: "task_notification", task_id: x.task, tool_use_id: x.id, status: cut ? "stopped" : "completed", output_file: x.file, summary: "done", session_id: session });
      // (a stopped one brings the model back only when something is said to it)
      if (cut) { while (!later.length && !closed) await new Promise((r) => { woke = r; setTimeout(r, 200); }); if (!later.length) continue; }
      lines = x.rest;
      takeIn(lines);
      continue;
    }
    // (it ends when its input is closed; what came with its last words is a turn more)
    while (!closed && !later.length) await new Promise((r) => { woke = r; });
    lines = []; deaf = false;
    if (!takeIn(lines)) break;
  }
  if (replays) process.exit(0);
}
async function play(lines) {
  let text = [], think = [], verdict = null, next = null, at = 0;
  do for (; at < lines.length; at++) {
    takeIn(lines);
    let ln = lines[at].trim();
    if (!ln.startsWith("@")) continue;
    // @model <part of a name> <order>: only that model does it (one that took a piece over: stepup.rs)
    const only = /^@model (\S+) (.*)$/.exec(ln);
    if (only) { if (!model.includes(only[1])) continue; ln = only[2]; }
    const sp = ln.indexOf(" ");
    const cmd = sp < 0 ? ln : ln.slice(0, sp);
    const rest = sp < 0 ? "" : ln.slice(sp + 1).trim();
    if (cmd === "@say") text.push(rest);
    else if (cmd === "@deaf") deaf = true;
    else if (cmd === "@think") think.push(rest);
    else if (cmd === "@note") note = rest.split(" :: ");
    else if (cmd === "@fail") {
      out({ type: "result", subtype: "error_during_execution", is_error: true, result: rest || "fake failure (test)", session_id: session });
      process.exit(1);
    } else if (cmd === "@full") {
      if (!existsSync(path.join(cfgDir, "fake-full"))) continue;
      const ev = path.join(cfgDir, "fake-event.json"), mid = nid("msg");
      if (existsSync(ev)) out({ type: "rate_limit_event", rate_limit_info: JSON.parse(readFileSync(ev, "utf8")), uuid: randomUUID(), session_id: session });
      out({ type: "assistant", message: { id: mid, type: "message", role: "assistant", model: "<synthetic>", content: [{ type: "text", text: rest }], stop_reason: "stop_sequence", usage: { input_tokens: 0, output_tokens: 0 } }, error: "rate_limit", session_id: session, parent_tool_use_id: null });
      out({ type: "result", subtype: "success", is_error: true, api_error_status: 429, result: rest, session_id: session });
      process.exit(1);
    } else if (cmd === "@heard") text.push("heard: " + (kept.flatMap((p) => p.split(/\r?\n/)).filter((l) => l.startsWith("Remember ")).map((l) => l.slice(9)).join(", ") || "nothing"));
    else if (cmd === "@refuse") { text.push("DECLINED: the fake model will not do this (test)."); }
    else if (cmd === "@verdict") verdict = rest.toUpperCase();
    else if (cmd === "@noverdict") verdict = "NONE";
    // @then <order>: carried out with the next message, which Vabrik writes itself (its tests failed)
    else if (cmd === "@then") appendFileSync(path.join(cfgDir, "fake-next.txt"), rest + "\n");
    // (the next message, as the real one says it a moment after its result; without the option it says none)
    else if (cmd === "@suggest") next = rest;
    // @answers <model>: another model than the chosen one gave this answer
    else if (cmd === "@answers") by = rest;
    else if (cmd === "@sleep") await new Promise((r) => setTimeout(r, Number(rest) || 1000));
    else if (cmd === "@hold") {
      // @hold <path>: wait until that file exists (at most 120 s): a turn the test stops or crashes on purpose
      for (let i = 0; i < 1200 && !existsSync(rest); i++) await new Promise((r) => setTimeout(r, 100));
    }
    else if (cmd === "@claudemd") {
      const src = (flag("--setting-sources") || "user,project,local").split(",");
      const loads = process.env.CLAUDE_CODE_DISABLE_CLAUDE_MDS !== "1" && src.includes("project") && existsSync(path.join(process.cwd(), "CLAUDE.md"));
      text.push("claudemd: " + (loads ? "loaded" : "not loaded"));
    } else if (cmd === "@read") {
      const p = path.resolve(process.cwd(), rest);
      const id = toolUse("Read", { file_path: p });
      const denied = (flag("--disallowedTools") || "").split(",").some((d) => { const m = d.match(/^Read\((.+)\)$/); return m && path.resolve(process.cwd(), m[1]).toLowerCase() === p.toLowerCase(); });
      if (denied) { toolResult(id, "<tool_use_error>File is in a directory that is denied by your permission settings.</tool_use_error>", true); text.push("read denied"); continue; }
      let c; try { c = /\.png$/i.test(p) ? [{ type: "image", source: { type: "base64", media_type: "image/png", data: readFileSync(p).toString("base64") } }] : readFileSync(p, "utf8"); } catch (e) { c = String(e); }
      toolResult(id, c, false);
    } else if (cmd === "@readask") {
      // Read of a file outside the working folder: the real CLI asks for those
      const p = path.resolve(process.cwd(), rest), ok = await builtin("Read", { file_path: p });
      if (ok) { toolResult(ok.id, readFileSync(p, "utf8"), false); text.push("read " + path.basename(p)); } else text.push("read refused");
    } else if (cmd === "@write") {
      const s2 = rest.indexOf(" ");
      const p = path.resolve(process.cwd(), s2 < 0 ? rest : rest.slice(0, s2));
      const content = s2 < 0 ? "" : rest.slice(s2 + 1) + "\n";
      const ok = await builtin("Write", { file_path: p, content });
      if (ok) { mkdirSync(path.dirname(p), { recursive: true }); writeFileSync(p, content); toolResult(ok.id, "File created successfully at: " + p, false); text.push("wrote " + path.basename(p)); }
      else text.push("write refused");
    } else if (cmd === "@edit") {
      // @edit <path> <old>|<new>: Claude Code's Edit (old_string / new_string), asks approve, then replaces
      const s2 = rest.indexOf(" ");
      const p = path.resolve(process.cwd(), rest.slice(0, s2));
      const [old_string, new_string] = rest.slice(s2 + 1).split("|");
      const ok = await builtin("Edit", { file_path: p, old_string, new_string });
      if (ok) {
        let c = ""; try { c = readFileSync(p, "utf8"); } catch {}
        writeFileSync(p, c.replace(ok.input.old_string, ok.input.new_string));
        toolResult(ok.id, "The file " + p + " has been updated.", false); text.push("edited " + path.basename(p));
      } else text.push("edit refused");
    } else if (cmd === "@parallel") {
      parallelReads(rest.split(/\s+/).filter(Boolean));
    } else if (cmd === "@runtests") {
      const r = await od("run_tests", rest ? JSON.parse(rest) : {});
      text.push("[run_tests" + (r.isError ? " error" : "") + "] " + r.text.split("\n")[0]);
    } else if (cmd === "@bash") {
      const ok = await builtin("Bash", { command: rest, description: "test" });
      if (ok) { toolResult(ok.id, "(fake bash: nothing was run)", false); text.push("bash allowed"); } else text.push("bash refused");
    } else if (cmd === "@slow") {
      // @slow <ms>[/<its time limit>] <what it prints>: a command that takes that long
      const [, ms, limit, said] = /^(\d+)(?:\/(\d+))?\s*(.*)$/.exec(rest);
      const ok = await builtin("Bash", { command: "make garden", description: "Water the garden", ...(limit ? { timeout: Number(limit) } : {}) });
      if (!ok) { text.push("bash refused"); continue; }
      const over = new Promise((r) => setTimeout(r, Number(ms)).unref()), task = nid("b");
      out({ type: "system", subtype: "task_started", task_id: task, tool_use_id: ok.id, is_backgrounded: false, session_id: session });
      const went = await Promise.race([over.then(() => false), new Promise((r) => { slow = { id: ok.id, task, move: () => r(true) }; })]);
      slow = null;
      if (went) {
        const dir = path.join(cfgDir, session, "tasks"), file = path.join(dir, task + ".output");
        mkdirSync(dir, { recursive: true });
        writeFileSync(file, "half of it\n");
        let stop; const cut = new Promise((r) => { stop = () => r(true); });
        moved.push({ id: ok.id, over, cut, stop, said, task, file, rest: lines.splice(at + 1) });
        toolResult(ok.id, "Command was manually backgrounded by user with ID: " + task + ". Output is being written to: " + file + ". If it is still running after 30m in the background, it will be stopped and you will be notified.", false);
      } else toolResult(ok.id, said, false);
    } else if (cmd === "@left") {
      // a command that leaves a program running and is over at once: the program's starter is gone too
      const ok = await builtin("Bash", { command: "node server.mjs &", description: "Start the garden server" });
      if (ok) {
        const one = "require('child_process').spawn(process.execPath,['-e','setTimeout(()=>{},'+" + (Number(rest) || 60000) + "+')'],{stdio:'ignore',detached:true,windowsHide:true}).unref();setTimeout(()=>{},300)";
        await new Promise((r) => spawn(process.execPath, ["-e", one], { stdio: "ignore", windowsHide: true }).on("exit", r));
        toolResult(ok.id, "[1] 4711", false); text.push("it runs");
      } else text.push("bash refused");
    } else if (cmd === "@call" || cmd === "@callall") {
      const s2 = rest.indexOf(" ");
      const tool = s2 < 0 ? rest : rest.slice(0, s2);
      const args = s2 < 0 ? {} : JSON.parse(sub(rest.slice(s2 + 1)));
      const r = await od(tool, args);
      text.push("[" + tool + (r.isError ? " error" : "") + (r.pics ? " and a picture" : "") + "] " + (cmd === "@callall" ? r.text.replaceAll("\n", " / ") : r.text.split("\n")[0]));
    } else if (cmd === "@arch" || cmd === "@arch-nosign") {
      let r = await od("dispatch", JSON.parse(rest));
      const log = ["dispatch: " + r.text.split("\n")[0]];
      for (let i = 0; i < 12 && !r.isError; i++) {
        const done = r.text.match(/reports run (d-[0-9a-f]+) done \(escalation (e-[0-9a-f]+)/);
        const esc = r.text.match(/ESCALATION (e-[0-9a-f]+) from the dispatcher \(kind: ([\w-]+)/);
        if (done) {
          if (cmd === "@arch-nosign") { log.push("report seen, not signed off"); break; }
          const s = await od("sign_off", { summary: "accepted by the fake architect" });
          log.push("sign_off: " + s.text.split("\n")[0]);
          break;
        }
        if (!esc) break;
        log.push("escalation " + esc[1] + " " + esc[2]);
        r = await od("answer", { escalation: esc[1], answer: "go on (fake architect)" });
        log.push("answer: " + r.text.split("\n")[0]);
      }
      text.push(log.join(" | "));
    }
  } while (takeIn(lines));
  const prompt = lines.join("\n");
  if (!text.length) text.push("Fake Claude reply.");
  const partsLine = prompt.split(/\r?\n/).find((l) => l.trim().startsWith("REQUIRED REPORT PARTS:"));
  if (partsLine && (/^\s*@report\b/m.test(prompt) || /is missing these required parts/.test(prompt))) {
    for (const p of partsLine.trim().slice("REQUIRED REPORT PARTS:".length).split("|").map((x) => x.trim()).filter(Boolean)) text.push(p + ": none (fake)");
  }
  // asked by Vabrik itself about one piece of work: it looks into its own copy for the word WRONG (judged.rs)
  if (!verdict && /^Judge this piece of work/m.test(prompt)) {
    const has = (w) => readdirSync(".").filter((f) => /\.rs$/.test(f) && readFileSync(f, "utf8").includes(w));
    const bad = has("WRONG");
    if (/You may run commands there/.test(prompt)) writeFileSync("left-by-judge.txt", "x");
    if (bad.length) { text.push("1. " + bad.join(", ") + ": it is wrong.\n" + "It says so in its first line. ".repeat(60) + "\nLAST-POINT: the loop never ends."); verdict = "REJECT"; }
    else if (has("WONT").length) { text = ["DECLINED: I do not judge this."]; verdict = "NONE"; }
    else if (has("MAYBE").length) verdict = "NONE"; // (the piece from before is in the folder by then)
  }
  // (two works on the same piece that it compares: twomakers.rs)
  if (/^Two makers built the same piece/m.test(prompt)) {
    const [, one, two] = /Work 1:\n([^]*?)\nWork 2:\n([^]*?)\nCompare them/.exec(prompt) || [, "", ""];
    text.push("I read both.\nALSO: it says who drew it\n**BETTER: " + (two.includes("FINEST") && !one.includes("FINEST") ? 2 : 1) + "**");
  }
  if (!verdict && /VERDICT: APPROVE or VERDICT: REJECT/.test(prompt)) verdict = "APPROVE";
  if (verdict && verdict !== "NONE") text.push("VERDICT: " + verdict);
  // the final message, streamed (partial messages) and then whole
  const mid = nid("msg");
  out({ type: "stream_event", event: { type: "message_start", message: { id: mid, role: "assistant", model: by, content: [] } }, session_id: session, parent_tool_use_id: null });
  const content = [];
  if (think.length) {
    out({ type: "stream_event", event: { type: "content_block_delta", index: 0, delta: { type: "thinking_delta", thinking: think.join("\n") } }, session_id: session, parent_tool_use_id: null });
    content.push({ type: "thinking", thinking: think.join("\n"), signature: "x" });
  }
  const full = text.join("\n");
  const half = Math.ceil(full.length / 2);
  for (const part of [full.slice(0, half), full.slice(half)]) {
    if (part) out({ type: "stream_event", event: { type: "content_block_delta", index: content.length, delta: { type: "text_delta", text: part } }, session_id: session, parent_tool_use_id: null });
  }
  content.push({ type: "text", text: full });
  out({ type: "assistant", message: { id: mid, type: "message", role: "assistant", model, content, stop_reason: "end_turn", usage: { input_tokens: 120, output_tokens: 30 } }, session_id: session, parent_tool_use_id: null });
  tot.input += 120; tot.output += 30;
  // (like the real CLI: the tokens are this turn's, the cost and the list of models are this program's from its start)
  for (const k of ["input", "output", "cacheRead"]) whole[k] += tot[k];
  const cost = Math.round(whole.input * 3 + whole.cacheRead * 0.3 + whole.output * 15) / 1e6;
  // (how full the plan is, as the real CLI says it with an answer)
  const plan = path.join(cfgDir || ".", "fake-event.json");
  if (existsSync(plan)) out({ type: "rate_limit_event", rate_limit_info: JSON.parse(readFileSync(plan, "utf8")), uuid: randomUUID(), session_id: session });
  out({ type: "result", subtype: "success", is_error: false, result: full, session_id: session, num_turns: 1, duration_ms: 1234, total_cost_usd: cost,
    usage: { input_tokens: tot.input, cache_read_input_tokens: tot.cacheRead, cache_creation_input_tokens: 0, output_tokens: tot.output },
    modelUsage: { [model]: { inputTokens: whole.input, outputTokens: whole.output, cacheReadInputTokens: whole.cacheRead, cacheCreationInputTokens: 0, costUSD: cost, contextWindow: 1000000, maxOutputTokens: 64000 } } });
  if (argv.includes("--prompt-suggestions")) {
    await new Promise((r) => setTimeout(r, 700));
    if (next !== null && !closed && process.env.CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION === "true") out({ type: "prompt_suggestion", suggestion: next, uuid: randomUUID(), session_id: session });
    if (next === "STAYS") await new Promise((r) => setTimeout(r, 60000));
  }
}
main().catch((e) => {
  out({ type: "result", subtype: "error_during_execution", is_error: true, result: "fake claude crashed: " + e, session_id: session });
  process.exit(1);
});
