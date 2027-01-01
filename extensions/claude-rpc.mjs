// Vabrik's Claude adapter ("Architect and Claude adapter"). Vabrik starts this file in place of
// Pi for a role on a Claude model; it speaks Pi's RPC protocol on stdin/stdout (requests get_state, prompt, get_messages,
// abort, get_session_stats, set_thinking_level; events agent_start, message_*, tool_execution_*, agent_settled,
// extension_ui_request), so Vabrik's sessions, approval cards, sub-agent runner and tools work unchanged.
//
// Each turn runs the Claude Code CLI once: `claude -p --output-format stream-json --verbose --include-partial-messages`
// with the role's flags from Vabrik (claude.rs: --tools per permission, --permission-mode manual, the deny rules, no
// --dangerously-skip-permissions), the prompt on stdin, --session-id on the first turn and --resume afterwards. The CLI
// signs in with its own subscription login in CLAUDE_CONFIG_DIR (<Vabrik root>\state\claude); this file never sees a key
// and never signs in.
//
// A loopback MCP server (127.0.0.1, random port, random bearer token, one per child) gives the CLI:
//   - approve: the --permission-prompt-tool. Every write, edit and command the CLI wants to run comes here first. Vabrik's
//     rules run before any card (git commits/pushes/network and gh: refused; .git folders, credential paths, the owner's main
//     folder for a worktree writer, writes outside the working folder: refused); reads inside the folder pass; everything
//     else becomes Vabrik's Allow/Deny card (H1APPROVE select), exactly as approve.ts does for local models.
//   - Vabrik's own tools for the role (delegate, fan_out, ask, dispatch, answer, escalate, inspect, sign_off): each call
//     becomes an ODTOOL input request, answered by Vabrik in Rust, which checks the role again.
// Every send to Anthropic is reported to Vabrik as an od_egress event (prompt, standing instructions when they change,
// each tool result), which Vabrik keeps as the project's egress log.
import { spawn } from "node:child_process";
import { randomBytes, randomUUID, createHash } from "node:crypto";
import { readFileSync, writeFileSync, existsSync, lstatSync, mkdirSync, readdirSync, statSync, unlinkSync } from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { GONE, SIGNED_OUT, job, makeLog, makeRules, makeToolbox, isOdTool, odToolList, mcpServer, plain, READS, EDITS, denied, gitAsk, soFar } from "./shared.mjs";
import { kill } from "./procs.mjs";
import { makeSteer, LEAVE_MS } from "./steer.mjs";

const conf = JSON.parse(process.env.OD_CLAUDE_CONF || "{}");
const CWD = conf.cwd || process.cwd();
const STATE = conf.stateDir || CWD;
/// how much this model holds, as its program says with every answer; until then what Vabrik was told. The owner's cap for this chat is less
let real = 0;
const ctxWindow = () => Math.min(conf.cap || Infinity, real || conf.contextWindow || 200000);

// ---------------------------------------------------------------- output (Pi RPC framing: one JSON object per line)
function out(o) { process.stdout.write(JSON.stringify(o) + "\n"); }
const log = makeLog(out);
function reply(id, command, data, error) {
  if (error) out({ type: "response", id, command, success: false, error: String(error) });
  else out({ type: "response", id, command, success: true, data: data ?? {} });
}

// ---------------------------------------------------------------- the session file (Pi's format, + the Claude session id)
let sid, claudeSession, file, messages = [], started = false;
function loadOrCreate() {
  if (conf.sessionFile && existsSync(conf.sessionFile)) {
    file = conf.sessionFile;
    for (const ln of readFileSync(file, "utf8").split("\n")) {
      let o; try { o = JSON.parse(ln); } catch { continue; }
      if (o.type === "session") { sid = o.id; claudeSession = o.claudeSession; }
      else if (o.type === "message" && o.message) messages.push(o.message);
      else if ((o.type === "turn_usage" || o.type === "od_usage") && o.model === conf.model && o.window > 0) real = o.window;
      else if (o.type === "claude_started") { started = true; claudeSession = o.claudeSession || claudeSession; }
    }
  }
  if (!sid) {
    sid = randomUUID();
    claudeSession = randomUUID();
    const dir = conf.sessionDir || STATE;
    mkdirSync(dir, { recursive: true });
    file = path.join(dir, new Date().toISOString().replace(/[:.]/g, "-") + "_" + sid + ".jsonl");
    writeFileSync(file, JSON.stringify({ type: "session", version: 3, id: sid, timestamp: new Date().toISOString(), cwd: CWD, provider: "claude", model: conf.model, claudeSession }) + "\n");
  }
  if (!claudeSession) claudeSession = randomUUID();
}
function keep(m) {
  messages.push(m);
  log(file, { type: "message", id: randomBytes(4).toString("hex"), timestamp: new Date().toISOString(), message: m });
}

// ---------------------------------------------------------------- Vabrik's dialogs (approval cards, ODTOOL)
const waiting = new Map(); // ui request id -> resolve
function ask(method, title, extra) {
  const id = randomUUID();
  return new Promise((resolve) => {
    waiting.set(id, resolve);
    out({ type: "extension_ui_request", id, method, title, ...extra });
  });
}

// ---------------------------------------------------------------- Vabrik's rules before any card (shared.mjs)
const { policy, webAllowed, judge, real: realPath } = makeRules(conf, CWD, STATE);
/// the CLI's flags for this turn: the policy decides web access and git commit. `git`: this chat is on Auto+, so git's own commands go too
function turnArgs(git) {
  const a = [...(conf.args || [])];
  const web = webAllowed();
  const ti = a.indexOf("--tools");
  if (ti >= 0 && web && !a[ti + 1].includes("WebFetch")) a[ti + 1] += ",WebFetch,WebSearch";
  const di = a.indexOf("--disallowedTools");
  if (di >= 0) {
    let d = a[di + 1].split(",");
    if (web) d = d.filter((x) => x !== "WebFetch" && x !== "WebSearch");
    else for (const x of ["WebFetch", "WebSearch"]) if (!d.includes(x)) d.unshift(x);
    if (policy()?.gitCommit && conf.mainFolder) d = d.filter((x) => x !== "Bash(git commit:*)");
    // (a chat of its own with the owner: git comes to the owner's card, shared.mjs)
    if (conf.ownerChat || git) d = d.filter((x) => !/^Bash\((git |gh:)/.test(x));
    a[di + 1] = d.join(",");
  }
  return a;
}
// Claude's tool names -> the names Vabrik's cards use
const NAMES = { Read: "read", Glob: "find", Grep: "grep", LS: "ls", Write: "write", Edit: "edit", MultiEdit: "edit", NotebookEdit: "edit", Bash: "bash" };

const outputs = new Set();
const mayGit = async (command) => (await ask("select", "H1APPROVE:" + JSON.stringify(gitAsk(command, CWD)), { options: ["Allow", "Deny"] })) === "Allow";
async function permission(toolName, input, toolUseId) {
  const deny = (message) => ({ behavior: "deny", message });
  const name = NAMES[toolName];
  if (!name) return deny("Blocked by Vabrik: " + toolName + " is not one of this role's tools.");
  const raw = input?.file_path ?? input?.notebook_path ?? input?.path;
  const isFile = READS.has(name) || EDITS.has(name);
  // (what a command printed that went on in the background: Claude's own program wrote it, and told the model where)
  if (name === "read" && typeof raw === "string" && outputs.has(realPath(path.resolve(CWD, plain(raw))).toLowerCase())) return { behavior: "allow", updatedInput: input };
  let j = judge(name, raw, input?.command, denyReads);
  if (j.git && (await mayGit(input?.command))) j = judge(name, raw, input?.command, denyReads, true);
  if (j.deny) return deny(j.deny);
  if (j.allow) return { behavior: "allow", updatedInput: input };
  const shown = { ...(input ?? {}) };
  if (isFile && typeof raw === "string") shown.path = raw;
  const payload = { id: toolUseId || randomUUID(), tool: name, input: shown, cwd: CWD, warn: j.warn };
  const choice = await ask("select", "H1APPROVE:" + JSON.stringify(payload), { options: ["Allow", "Deny"] });
  if (choice !== "Allow") return deny(denied(choice));
  return { behavior: "allow", updatedInput: input };
}

// ---------------------------------------------------------------- the loopback MCP server
const TOKEN = randomBytes(24).toString("hex");
const OD = new Set(conf.odTools || []);
const box = makeToolbox(conf, ask);
async function toolList() {
  const list = [...odToolList(OD), ...(await box.list())];
  list.push({ name: "approve", description: "Vabrik's permission check (used by Claude Code itself; not a tool to call).",
    inputSchema: { type: "object", properties: { tool_name: { type: "string" }, input: { type: "object" }, tool_use_id: { type: "string" } }, required: ["tool_name"] } });
  return list;
}
let stopAfter = null; // a tool result that ends the turn (Vabrik's refusal stop)
async function callTool(name, args, meta) {
  const text = (t, isError) => ({ content: [{ type: "text", text: String(t) }], isError: !!isError });
  if (name === "approve") {
    const r = await permission(args?.tool_name, args?.input ?? {}, args?.tool_use_id);
    return text(JSON.stringify(r), false);
  }
  // every Vabrik tool name goes to Vabrik, which checks the role (a dispatcher's sign_off is refused there)
  if (!isOdTool(name) && !box.has(name)) return text("Unknown Vabrik tool \"" + name + "\".", true);
  const call = meta?.["claudecode/toolUseId"] || randomUUID();
  const raw = await ask("input", "ODTOOL:" + JSON.stringify({ ...(args ?? {}), tool: name, call }), { placeholder: "" });
  if (raw === undefined || raw === null || raw === "") return text("Vabrik did not run this (stopped or cancelled).", true);
  let r; try { r = JSON.parse(String(raw)); } catch { r = { text: String(raw) }; }
  if (r.stop) stopAfter = call;
  const a = text(r.text ?? "", r.isError);
  // (a picture of a sound, a page, a part of a picture. Claude Code shows a tool's pictures to the model; the conversation here keeps the words)
  for (const p of r.pictures ?? []) a.content.push({ type: "image", data: p.data, mimeType: p.mimeType });
  return a;
}
const server = mcpServer(TOKEN, toolList, callTool);
let mcpFile = "";
function mcpConfig(port) {
  const dir = path.join(STATE, "claude-run");
  mkdirSync(dir, { recursive: true });
  // (each program has a file of its own: one that is just ending takes its file away, and that must not be the next one's)
  for (const n of readdirSync(dir)) {
    const m = n.startsWith("mcp-" + sid) && /^-(\d+)\.json$/.exec(n.slice(4 + sid.length));
    if (n === "mcp-" + sid + ".json") try { unlinkSync(path.join(dir, n)); } catch {}
    if (m) try { process.kill(Number(m[1]), 0); } catch (e) { if (e?.code === "ESRCH") try { unlinkSync(path.join(dir, n)); } catch {} }
  }
  mcpFile = path.join(dir, "mcp-" + sid + "-" + process.pid + ".json");
  // (timeout: a team member may work for an hour, and a card may wait for the owner overnight. Without it Claude's program gives up on a
  // tool that says nothing for five minutes, tells its model that it failed, and the work goes on unseen)
  writeFileSync(mcpFile, JSON.stringify({ mcpServers: { vabrik: { type: "http", timeout: 86400000, url: "http://127.0.0.1:" + port + "/mcp", headers: { Authorization: "Bearer " + TOKEN } } } }));
  return mcpFile;
}

// ---------------------------------------------------------------- egress (what goes to Anthropic)
function egress(kind, text, files) {
  const t = String(text ?? "");
  out({ type: "od_egress", kind, bytes: Buffer.byteLength(t), text: t, files: files || [] });
}
// Vabrik's check BEFORE a send (egress.rs): the provider switch, the secrets scan of the text, the standing instructions
// and the folder (files with a hit are denied to Read for this turn), the owner's card when something is found
let denyReads = [];
async function sendCheck(kind, text, system, files) {
  const raw = await ask("input", "H1SEND:" + JSON.stringify({ kind, text, system: system || null, files: files || [], workDir: CWD, scanFolder: true }), { placeholder: "" });
  let r; try { r = JSON.parse(raw ?? ""); } catch { r = null; }
  if (!r) return { allow: false, reason: "Vabrik did not answer the egress check; nothing was sent." };
  return r;
}
// Claude's program only says "denied by your permission settings": Vabrik's own words say which rule it was
const whyDenied = (name, input, text) => (/denied/i.test(text) && judge(name, input.file_path ?? input.path, "", denyReads).deny) || text;
let lastKept = "";
/// told to the model once, and again when the list changes: what it cannot read, so that it does not try and says so
function keptText() {
  const l = denyReads.slice(0, 20).join(", "), was = lastKept;
  lastKept = l;
  return l && l !== was ? "(Vabrik: these files are kept from you, because they may hold a secret: " + l + ". Work without them, do not try another way to read them, and tell the owner if you need one.)\n\n" : "";
}
const relDeny = (rel) => "Read(./" + String(rel).replace(/\\/g, "/") + ")";
let lastSystem = "";
function systemText() {
  const read = (f) => { try { return f ? readFileSync(f, "utf8").trim() : ""; } catch { return ""; } };
  return [conf.append || "", read(conf.rosterFile), read(conf.notesFile), read(conf.memoryFile), read(conf.mindFile)].filter(Boolean).join("\n\n");
}
// the task board digest (Vabrik writes it at the start of each architect turn): in front of the turn's prompt
function boardText() {
  try { return conf.boardFile ? readFileSync(conf.boardFile, "utf8").trim() : ""; } catch { return ""; }
}

// ---------------------------------------------------------------- one turn = one CLI run
let busy = false, child = null, aborted = false, thinking = conf.thinking || "high", lastTokens = 0;
const queue = [];
// what the owner writes while a turn runs (steer.mjs)
let turn = null;
const steer = makeSteer({ out, to: "claude", undo: async (m) => (await control("cancel_async_message", { message_uuid: m.id }))?.cancelled === true, check: (j) => sendCheck("prompt", j.text, null, j.scan),
  show: (m) => { if (turn) flush(turn); out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m }); } });
// a request to the running program itself, answered on its own line (2.1.358; seen on 31 Dec 2026). null: no answer in time, or it cannot do that
const asked = new Map();
function control(subtype, more) {
  const id = "od-" + randomUUID();
  return new Promise((done) => {
    const t = setTimeout(() => { asked.delete(id); done(null); }, 3000);
    asked.set(id, (v) => { clearTimeout(t); asked.delete(id); done(v); });
    if (!child?.stdin.writable) return asked.get(id)(null);
    child.stdin.write(JSON.stringify({ type: "control_request", request_id: id, request: { subtype, ...more } }) + "\n");
  });
}
/// the owner wrote while a command runs: the program lets the command go on in the background, hears the message, and answers. When the
/// command is done, the program tells the model so by itself; until then the run stays open
async function leave(st) {
  if (st.leaving) return;
  st.leaving = true;
  while (turn === st && steer.any) {
    if (steer.since && Date.now() - steer.since >= LEAVE_MS) for (const [id, name] of st.tools) {
      if (name !== "bash" || st.done.has(id) || st.went.has(id)) continue;
      st.asks.add(id);
      if ((await control("background_tasks", { tool_use_id: id }))?.backgrounded === true) went(st, id);
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  st.leaving = false;
}
/// it goes on in the background, whichever line of the program says so first. It keeps the time it was given (the program itself would
/// let it go on for half an hour)
function went(st, id) {
  if (!st.asks.has(id) || st.went.has(id)) return;
  st.went.add(id);
  st.left.set(id, "");
  st.stays = true;
  const all = Math.min(Number(st.inputs.get(id)?.timeout) || 120000, 600000);
  setTimeout(() => {
    if (turn !== st || !st.left.has(id) || !st.tasks.has(id)) return;
    st.left.set(id, all);
    control("stop_task", { task_id: st.tasks.get(id) });
  }, Math.max(0, (st.at.get(id) || Date.now()) + all - Date.now())).unref();
}
/// where the program writes what such a command prints, as it told the model: only its own file of that very command, and no link
function printed(st, id, text) {
  const f = [...text.matchAll(/Output is being written to: (.+?\.output)\b/g)].pop()?.[1], task = st.tasks.get(id);
  if (!f || !task || path.basename(f) !== task + ".output" || path.basename(path.dirname(f)) !== "tasks" || path.basename(path.dirname(path.dirname(f))) !== st.session) return "";
  try { return lstatSync(f).isFile() ? f : ""; } catch { return ""; }
}
let summing = false; // it sums up older messages right now
const roomOver = () => { if (summing) out({ type: "compaction_end", reason: "threshold", result: null, aborted: true, willRetry: false }); summing = false; };
const settled = (ab) => { roomOver(); steer.close(); turn = null; out({ type: "agent_settled", aborted: ab }); };

function binCommand(args) {
  const b = conf.bin;
  if (/\.(mjs|js)$/i.test(b)) return [conf.node || process.execPath, [b, ...args]];
  return [b, args];
}

// what goes along as itself: a picture or a PDF as a block of the message, in the order the message names them
function block(f) {
  const source = { type: "base64", media_type: f.mime, data: readFileSync(f.path).toString("base64") };
  return { type: f.mime === "application/pdf" ? "document" : "image", source };
}
// the run of the last answer stays a moment longer, for the next message that Claude expects (src\suggest.rs)
let last = null;
let tight = false;
async function lastGone() {
  const p = last; last = null;
  if (p) p.quiet = true;
  if (!p || p.exitCode !== null) return;
  const gone = new Promise((r) => p.on("close", r));
  kill(p.pid);
  await gone;
}
/// `anew`: the same message once more, in a new conversation
async function runTurn({ text, files, scan, before, suggest, anew }) {
  if (!anew) {
    busy = true; aborted = false; stopAfter = null;
    out({ type: "agent_start" });
    const user = { role: "user", content: [{ type: "text", text }], to: "claude", timestamp: Date.now() };
    out({ type: "message_start", message: user });
    keep(user);
    out({ type: "message_end", message: user });
  }
  const sys = systemText();
  const sysFile = path.join(STATE, "claude-run", "system-" + sid + ".md");
  try { writeFileSync(sysFile, sys); } catch {}
  const hash = createHash("sha256").update(sys).digest("hex");
  const b = boardText();
  const sent = before + (b ? "(Vabrik: the project's task board as of this turn. It is the record; trust it over your memory of the conversation.)\n" + b + "\n\n---\n\n" + text : text);
  // nothing leaves before Vabrik's check (Vabrik logs the prompt, the files and the instructions when they changed)
  const ck = await sendCheck("prompt", sent, hash !== lastSystem ? sys : null, scan);
  if (!ck.allow || aborted) {
    if (aborted) { settled(true); busy = false; }
    else finishError(String(ck.reason || "Vabrik blocked this send."));
    const next = queue.shift();
    if (next !== undefined) runTurn(next);
    return;
  }
  lastSystem = hash;
  denyReads = Array.isArray(ck.denyReads) ? ck.denyReads : [];
  const resume = started || messages.some((m) => m.role === "assistant" && m.claudeOk);
  const level = ["low", "medium", "high", "xhigh", "max"].includes(thinking) ? thinking : "high";
  // (Claude Code turns git away by itself, so it is asked before each turn; a chat set to Auto+ in the middle of one has git with the next)
  const runs = (conf.args || []).some((x) => /(^|,)Bash(,|$)/.test(String(x)));
  const ta = turnArgs(runs && !conf.ownerChat && (await mayGit("git commit")));
  if (denyReads.length) {
    const di = ta.indexOf("--disallowedTools");
    if (di >= 0) ta[di + 1] = [...ta[di + 1].split(",").filter(Boolean), ...denyReads.map(relDeny)].join(",");
    else ta.push("--disallowedTools", denyReads.map(relDeny).join(","));
  }
  // the policy "let cloud CLIs load project instruction files" (default off): no CLAUDE.md, no project settings
  const instr = !!policy()?.cliInstructions;
  if (!instr && !ta.includes("--setting-sources")) ta.push("--setting-sources", "user");
  // (words alone go in as plain text; with pictures or PDFs the message is one JSON line)
  const words = keptText() + sent;
  let input = words;
  // (Claude says what the next message could be only while its input stays open; seen with 2.1.358 on 28 Dec 2026)
  const next1 = suggest && !tight;
  // (... and only then does it take a message in between two steps: seen with 2.1.358 on 29 Dec 2026)
  const talks = !!conf.steers;
  if (files.length || next1 || talks) {
    try { input = JSON.stringify({ type: "user", message: { role: "user", content: [...files.map(block), { type: "text", text: words }] } }) + "\n"; }
    catch (e) { return ended("An attached file could not be read: " + e); }
    ta.push("--input-format", "stream-json");
    if (talks) ta.push("--replay-user-messages");
  }
  const args = [...ta, "--mcp-config", mcpFile, "--effort", level, "--append-system-prompt-file", sysFile,
    ...(resume ? ["--resume", claudeSession] : ["--session-id", claudeSession])];
  if (next1) args.push("--prompt-suggestions");
  // (without it the newer models send their thinking empty; with it a summary of it comes, which is all there is to have)
  // (a message that a model turns down is never answered by another one unasked: what happens then is the owner's choice, src\passon.rs)
  args.push("--settings", JSON.stringify({ showThinkingSummaries: true, switchModelsOnFlag: false }));
  await lastGone();
  const [cmd, argv] = binCommand(args);
  const env = cliEnv(instr);
  // (a program that asks nobody for its feature list leaves them off by itself)
  if (next1) env.CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION = "true";
  // (stopped while this was waiting for an answer: there was no program to end yet)
  if (aborted) {
    settled(true); busy = false;
    const next = queue.shift();
    if (next !== undefined) runTurn(next);
    return;
  }
  let p;
  try {
    p = spawn(cmd, argv, { cwd: CWD, env, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
  } catch (e) {
    return ended("Claude Code did not start: " + e);
  }
  child = p;
  let stderr = "";
  // (said by "close", which comes after it)
  p.on("error", (e) => { stderr = existsSync(CWD) ? "Claude Code did not start: " + e.message : "The folder of this chat is not there any more: " + CWD; });
  p.stderr.setEncoding("utf8").on("data", (d) => { stderr = (stderr + d).slice(-4000); });
  p.stdin.on("error", () => {}); // (a CLI that ends early closes its side while a big message is still on its way)
  if (next1 || talks) p.stdin.write(input); else p.stdin.end(input);
  const st = turn = newTurnState();
  owed = false;
  st.resumed = resume && !anew;
  const rl = readline.createInterface({ input: p.stdout });
  let over; const answered = new Promise((r) => { over = r; });
  p.on("close", over);
  if (talks) steer.open((m) => { p.stdin.write(JSON.stringify({ type: "user", uuid: m.id, message: { role: "user", content: [...m.job.files.map(block), { type: "text", text: m.job.text }] } }) + "\n"); });
  const last1 = (e) => {
    steer.close();
    if (next1 && !st.stays && !e.is_error && !aborted) { st.over = true; over(); setTimeout(() => p.stdin.end(), 8000).unref(); } else p.stdin.end();
  };
  let quiet = null;
  rl.on("line", (ln) => {
    let e; try { e = JSON.parse(ln); } catch { return; }
    if (e.type === "control_response") { const r = e.response || {}; asked.get(r.request_id)?.(r.subtype === "success" ? r.response || {} : null); return; }
    clearTimeout(quiet);
    if (e.type === "prompt_suggestion") { st.said = true; p.stdin.end(); if (!p.quiet) out({ type: "od_suggest", text: String(e.suggestion ?? e.text ?? "") }); return; }
    if (st.over) return;
    if (e.type === "user" && e.isReplay) { if (steer.here({ id: e.uuid, text: textOf(e.message?.content) })) owed = true; return; }
    onEvent(st, e, p);
    // (all that went on is over, and the model did not come back: then this was the end)
    if (e.type === "assistant" || e.type === "stream_event") st.rests = false;
    if (e.type === "system" && st.rests && !st.left.size && !aborted) quiet = setTimeout(() => last1(st.result), 20000);
    // (a command left running in the background may bring the model back once more: then the run's own end is the end)
    if (e.type === "assistant" && (e.message?.content || []).some((b) => b.type === "tool_use" && b.input?.run_in_background)) st.stays = true;
    if (e.type !== "result" || !(next1 || talks)) return;
    // (a command that goes on since the owner wrote: the model hears of its end and works on. The run is not at its end)
    if (st.left.size && !e.is_error && !aborted) { st.rests = true; return; }
    // (a message that came with the last words is answered by the same run; one it says nothing about goes with the next turn)
    if (steer.waits && !aborted) quiet = setTimeout(() => last1(e), 20000);
    else last1(e);
  });
  await answered;
  if (st.over && p.exitCode === null) {
    last = p;
    const t = setTimeout(() => kill(p.pid), 15000);
    p.on("close", () => { clearTimeout(t); if (last === p) last = null; if (!st.said && !p.quiet) out({ type: "od_suggest", text: "" }); });
  } else if (suggest && !st.said) out({ type: "od_suggest", text: "" });
  child = null;
  flush(st);
  // (it keeps its conversations for some weeks only, or its folder was emptied: a new one that is told what was said)
  if (st.resumed && !aborted && (st.lost || !st.result && GONE.test(stderr))) {
    clearTimeout(quiet);
    steer.close();
    claudeSession = randomUUID(); started = false; lastSystem = ""; lastKept = "";
    for (const m of messages) delete m.claudeOk;
    const t = soFar(messages.slice(0, -1));
    out({ type: "extension_ui_request", id: randomUUID(), method: "notify", notifyType: "warning", message: "Claude no longer has this conversation. A new one goes on from what stands here." });
    return runTurn({ text, files, scan, before: t ? t + "\n\n---\n\n" : before, suggest, anew: true });
  }
  if (!st.result && !aborted && !st.stopped) {
    const msg = (stderr.trim() || "Claude Code ended without a result").slice(-800);
    pushError(st, msg);
  }
  clearTimeout(quiet);
  settled(aborted);
  busy = false;
  const next = queue.shift();
  if (next !== undefined) runTurn(next);
}
// a turn that ended before the CLI ran: the next message waiting starts
function ended(msg) {
  finishError(msg);
  const next = queue.shift();
  if (next !== undefined) runTurn(next);
}
function finishError(msg) {
  const m = { role: "assistant", content: [], stopReason: "error", errorMessage: msg, provider: "claude", model: conf.model, usage: { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now() };
  out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m });
  settled(false);
  busy = false;
}
// (an error or a stop note carries no usage of its own: the turn's real usage comes from the CLI's result event)
function pushError(st, msg) {
  const m = { role: "assistant", content: [], stopReason: "error", errorMessage: msg, provider: "claude", model: conf.model, usage: { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now() };
  out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m });
}

// ---------------------------------------------------------------- stream-json -> Pi events
// The CLI sends one "assistant" event per content block, all with the same message id, and each carries the usage known
// at that moment (output tokens far too low early on). Vabrik shows ONE message per message id: blocks are merged,
// tool calls are shown as they arrive (their approval card may come before the message ends), the message ends when the
// next message starts, when the tool results come back, or at the end of the turn. Its usage is counted once per id, from
// the stream's message_start (input) and message_delta (final output); the turn's authoritative usage and cost come from
// the CLI's final "result" event (od_usage). A message with no content is never shown.
// the environment of the CLI, with the owner's level for summing up older messages (state\context.json, src\context.rs)
function cliEnv(instr) {
  const env = { ...process.env, CLAUDE_CONFIG_DIR: conf.configDir, DISABLE_AUTOUPDATER: "1", DISABLE_TELEMETRY: "1", DISABLE_ERROR_REPORTING: "1",
    CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK: "1", CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK: "1",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", MCP_TOOL_TIMEOUT: "86400000", MCP_TIMEOUT: "60000" };
  if (conf.node) env.PATH = path.dirname(conf.node) + path.delimiter + (process.env.PATH || "");
  if (!instr) env.CLAUDE_CODE_DISABLE_CLAUDE_MDS = "1"; else delete env.CLAUDE_CODE_DISABLE_CLAUDE_MDS;
  delete env.OD_CLAUDE_CONF;
  let room = {}; try { room = JSON.parse(readFileSync(path.join(STATE, "context.json"), "utf8")); } catch {}
  // (a cap for this chat holds in any case. The program takes no window under 100,000: below that the level goes down)
  if (conf.cap) {
    const at = Number.isInteger(room.at) && room.at >= 30 && room.at <= 95 ? room.at : 0, win = Math.max(100000, conf.cap);
    env.CLAUDE_CODE_AUTO_COMPACT_WINDOW = String(win);
    if (at || win !== conf.cap) env.CLAUDE_AUTOCOMPACT_PCT_OVERRIDE = String(Math.max(1, Math.round((at || 90) * conf.cap / win)));
  } else if (room.auto === false) env.DISABLE_AUTO_COMPACT = "1";
  else if (Number.isInteger(room.at) && room.at >= 30 && room.at <= 95) env.CLAUDE_AUTOCOMPACT_PCT_OVERRIDE = String(room.at);
  return env;
}
// the CLI summed up the older messages: what it kept it does not say
function madeRoom(e) {
  const m = e.compact_metadata || {};
  summing = false;
  const before = m.pre_tokens || null, after = m.post_tokens || null;
  log(file, { type: "made_room", timestamp: new Date().toISOString(), before, after });
  out({ type: "compaction_end", reason: m.trigger === "manual" ? "manual" : "threshold", result: { tokensBefore: before, estimatedTokensAfter: after }, aborted: false, willRetry: false });
}
// "Compact now": the CLI's own /compact on this chat's session, with no tool and nothing else said
async function compactNow(id, words) {
  if (busy) return reply(id, "compact", null, "This chat is at work. Compact it when the answer is there.");
  if (!(started || messages.some((m) => m.role === "assistant" && m.claudeOk))) return reply(id, "compact", null, "There is nothing to sum up yet.");
  words = String(words || "").replace(/\s+/g, " ").trim();
  busy = true; aborted = false;
  let end = null, done = false, stderr = "", refused = "";
  try {
    if (words) {
      const ck = await sendCheck("prompt", words, null, []);
      if (!ck.allow && !aborted) refused = String(ck.reason || "Vabrik blocked this send.");
      if (refused || aborted) throw new Error("not sent");
    }
    out({ type: "compaction_start", reason: "manual" });
    const model = conf.args[conf.args.indexOf("--model") + 1];
    const args = ["-p", "--verbose", "--output-format", "stream-json", "--model", model, "--restricted", "--strict-mcp-config", "--setting-sources", "user", "--permission-mode", "manual", "--tools", "", "--resume", claudeSession];
    await lastGone();
    const [cmd, argv] = binCommand(args);
    const p = spawn(cmd, argv, { cwd: CWD, env: cliEnv(false), windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
    child = p;
    p.stderr.on("data", (d) => { stderr = (stderr + d).slice(-2000); });
    p.stdin.on("error", () => {});
    p.on("error", (e) => { stderr += e; });
    p.stdin.end("/compact" + (words ? " " + words : ""));
    readline.createInterface({ input: p.stdout }).on("line", (ln) => {
      let e; try { e = JSON.parse(ln); } catch { return; }
      if (e.type === "system" && e.subtype === "compact_boundary") { done = true; madeRoom(e); }
      else if (e.type === "result") { end = e; turnUsage(e); }
    });
    await new Promise((r) => { p.on("close", r); p.on("error", r); });
  } catch (e) { stderr += e; }
  finally {
    child = null; busy = false; steer.close();
    if (!done) {
      const why = aborted ? "stopped" : refused || String((end?.is_error && end.result) || stderr.trim() || "Claude's program did not sum it up.").slice(0, 400);
      out({ type: "compaction_end", reason: "manual", result: null, aborted, willRetry: false, errorMessage: why });
      reply(id, "compact", null, why);
    } else reply(id, "compact", {});
    const next = queue.shift();
    if (next !== undefined) runTurn(next);
  }
}
// a question on the side while a turn runs (src\aside.rs): a run of its own with no tools and no session, so the work goes on as it is
async function aside(id, r) {
  let p = null, end = null, said = "", stderr = "";
  try {
    const ck = await sendCheck("prompt", String(r.text || ""), String(r.system || ""), []);
    if (!ck.allow) return reply(id, "aside", null, String(ck.reason || "Vabrik blocked this send."));
    const model = conf.args[conf.args.indexOf("--model") + 1];
    const [cmd, argv] = binCommand(["-p", "--verbose", "--output-format", "stream-json", "--model", model, "--restricted", "--strict-mcp-config", "--disable-slash-commands", "--setting-sources", "user",
      "--permission-mode", "manual", "--no-session-persistence", "--tools", "", "--effort", "low", "--append-system-prompt", String(r.system || "")]);
    p = spawn(cmd, argv, { cwd: CWD, env: cliEnv(false), windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
    asides.add(p);
    p.stderr.on("data", (d) => { stderr = (stderr + d).slice(-2000); });
    p.stdin.on("error", () => {});
    p.stdin.end(String(r.text || ""));
    readline.createInterface({ input: p.stdout }).on("line", (ln) => {
      let e; try { e = JSON.parse(ln); } catch { return; }
      if (e.type === "assistant") for (const b of e.message?.content || []) if (b.type === "text") said += b.text;
      if (e.type === "result") { end = e; turnUsage(e); }
    });
    await new Promise((done) => { p.on("close", done); p.on("error", (e) => { stderr += e; done(); }); });
  } catch (e) { stderr += e; }
  asides.delete(p);
  const text = String((!end?.is_error && end?.result) || said || "").trim();
  if (end && !end.is_error && text) return reply(id, "aside", { text });
  return reply(id, "aside", null, String((end?.is_error && end.result) || stderr.trim() || "Claude gave no answer.").slice(0, 300));
}
const asides = new Set();
function newTurnState() { return { cur: null, tools: new Map(), inputs: new Map(), result: null, stopped: false, usage: new Map(), counted: new Set(), done: new Set(), left: new Map(), leaving: false, asks: new Set(), went: new Set(), tasks: new Map(), at: new Map(), rests: false }; }
const odName = (n) => String(n || "").replace(/^mcp__vabrik__/, "");
function noteUsage(st, id, u, final) {
  if (!u || !id) return;
  const prev = st.usage.get(id) || {};
  const next = { ...prev };
  for (const k of ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"]) {
    if (typeof u[k] !== "number") continue;
    // message_delta's output count is final; the per-block events only ever grow
    next[k] = final && k === "output_tokens" ? u[k] : Math.max(prev[k] || 0, u[k]);
  }
  st.usage.set(id, next);
}
// What a newer Claude tells the person between two steps comes as a thinking block of its own, right before the call
// (platform.claude.com/docs, "Progress updates"). Of two in a row the first is its thinking and the second is for the reader: that one
// becomes text here, so that it is seen in the window, on the phone and in the terminal. One alone is its thinking, unless the
// owner has just written in the middle of the work and had no word since: then it is the answer.
let owed = false;
function startMsg(st, id) {
  st.cur = { id, blocks: [], kinds: [], say: -1, streamed: false, started: false, shown: new Set() };
}
const readers = (c, i) => i === c.say || (c.blocks[i]?.type === "thinking" && c.blocks[i - 1]?.type === "thinking");
/** a call follows: had the owner a word in this message? If not, the thought before it is the one */
function answer(c) {
  if (!owed) return;
  const i = c.blocks.length - 2, b = c.blocks[i];
  if (c.blocks.some((x, k) => (x.type === "text" && x.text) || readers(c, k))) owed = false;
  else if (b?.type === "thinking" && b.thinking) {
    owed = false;
    c.say = i;
    if (c.streamed) out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: i, delta: b.thinking } });
  }
}
// message_start goes out with the message's first content, never for an empty one
function begin(c) {
  if (c && !c.started) {
    c.started = true;
    out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
  }
}
const toolCallOf = (b) => ({ type: "toolCall", id: b.id, name: NAMES[b.name] || odName(b.name), arguments: b.input || {} });
function showTool(st, c, b, i) {
  if (c.shown.has(b.id)) return;
  begin(c);
  c.shown.add(b.id);
  const tc = toolCallOf(b);
  st.tools.set(b.id, tc.name);
  st.at.set(b.id, Date.now());
  if (b.input && typeof b.input === "object") st.inputs.set(b.id, b.input);
  out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: i, toolCall: tc } });
  out({ type: "tool_execution_start", toolCallId: b.id, toolName: tc.name, args: tc.arguments });
}
function flush(st) {
  const c = st.cur;
  if (!c) return;
  st.cur = null;
  const content = [];
  c.blocks.forEach((b, i) => {
    if (b.type === "text") {
      if (!b.text) return;
      if (!c.streamed) { begin(c); out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: i, delta: b.text } }); }
      content.push({ type: "text", text: b.text });
    } else if (b.type === "thinking") {
      if (!b.thinking) return;
      const told = readers(c, i);
      if (!c.streamed) { begin(c); out({ type: "message_update", assistantMessageEvent: { type: told ? "text_delta" : "thinking_delta", contentIndex: i, delta: b.thinking } }); }
      content.push(told ? { type: "text", text: b.thinking.trim() } : { type: "thinking", thinking: b.thinking });
    } else if (b.type === "tool_use") {
      // Vabrik's names (read, write, edit, bash, find, grep; delegate, ...), as Pi uses them
      showTool(st, c, b, i);
      content.push(toolCallOf(b));
    }
  });
  if (!content.length && !c.started) return; // nothing to show: no phantom empty reply
  if (content.some((b) => b.type === "text")) owed = false;
  let input = 0, output = 0;
  if (!st.counted.has(c.id)) {
    st.counted.add(c.id);
    const u = st.usage.get(c.id) || {};
    input = (u.input_tokens || 0) + (u.cache_read_input_tokens || 0) + (u.cache_creation_input_tokens || 0);
    output = u.output_tokens || 0;
    if (input + output > 0) lastTokens = input + output;
  }
  const hasTool = content.some((b) => b.type === "toolCall");
  const m = { role: "assistant", content, stopReason: hasTool ? "toolUse" : "stop", provider: "claude", model: conf.model, claudeOk: true,
    usage: { input, output, totalTokens: input + output }, timestamp: Date.now() };
  begin(c);
  keep(m);
  out({ type: "message_end", message: m });
}
// the pictures a tool gave back: Vabrik keeps them for the owner (src/seen.rs). The chat's file only says that there was one
const seen = (c) => (Array.isArray(c) ? c : []).filter((x) => x?.type === "image" && x.source?.type === "base64" && typeof x.source.data === "string")
  .map((x) => ({ type: "image", data: x.source.data, mimeType: x.source.media_type }));
function textOf(c) {
  if (typeof c === "string") return c;
  if (Array.isArray(c)) return c.map((x) => (x?.type === "text" ? x.text : x?.type === "image" ? "[image]" : "")).join("\n");
  return "";
}
// the turn's usage and cost from the CLI's result event (the numbers Anthropic counts): to Vabrik and the session file
// (one run of the CLI can end several turns, when a command left in the background brings the model back: its tokens are
// each turn's own, but its cost and its list of models are the whole run's so far, so what was counted before comes off)
function turnUsage(e, run = {}) {
  const u = e.usage || {};
  const input = u.input_tokens || 0, output = u.output_tokens || 0, cacheRead = u.cache_read_input_tokens || 0, cacheWrite = u.cache_creation_input_tokens || 0;
  const models = {}, own = Object.entries(e.modelUsage || {}).filter(([k, v]) => k.startsWith(conf.model) && v?.contextWindow > 0).map(([, v]) => v.contextWindow);
  if (own.length) real = Math.max(...own);
  for (const [k, v] of Object.entries(e.modelUsage || {})) {
    models[k] = { input: v.inputTokens || 0, output: v.outputTokens || 0, cacheRead: v.cacheReadInputTokens || 0, cacheWrite: v.cacheCreationInputTokens || 0, costUsd: v.costUSD || 0 };
  }
  const now = { cost: e.total_cost_usd, models: structuredClone(models) }, was = run.counted || { cost: 0, models: {} };
  run.counted = now;
  for (const [k, m] of Object.entries(models)) for (const f of Object.keys(m)) m[f] = Math.max(0, m[f] - (was.models[k]?.[f] || 0));
  const r = { type: "od_usage", provider: "claude", model: conf.model, usage: { input, output, cacheRead, cacheWrite, total: input + output + cacheRead + cacheWrite },
    costUsd: typeof now.cost === "number" ? Math.max(0, now.cost - (was.cost || 0)) : null, models, turns: e.num_turns || 0, ms: e.duration_ms || 0, ...(real ? { window: real } : {}) };
  out(r);
  log(file, { ...r, type: "turn_usage", timestamp: new Date().toISOString() });
}
/** should another model than the chosen one answer all the same, the chat says so, once for each */
const others = new Set();
function elsewho(id) {
  const bare = (m) => String(m || "").replace(/\[.*$/, "").replace(/-20\d{6}$/, ""), is = bare(id), want = bare(conf.model);
  if (!/^claude-/.test(is) || !/^claude-/.test(want) || is === want || others.has(is)) return;
  others.add(is);
  out({ type: "extension_ui_request", id: randomUUID(), method: "notify", message: "This was answered by " + is + ", not by " + want + ", which you chose. Claude's own program changed it.", notifyType: "warning" });
}
function onEvent(st, e, p) {
  switch (e.type) {
    case "stream_event": {
      const ev = e.event || {};
      if (e.parent_tool_use_id) return; // the CLI's own sub-agents are switched off; ignore if any
      if (ev.type === "message_start") {
        const id = ev.message?.id || "stream-" + randomUUID();
        if (st.cur && st.cur.id !== id) flush(st);
        if (!st.cur) startMsg(st, id);
        noteUsage(st, id, ev.message?.usage, false);
        elsewho(ev.message?.model);
      } else if (ev.type === "message_delta") {
        if (st.cur) noteUsage(st, st.cur.id, ev.usage, true);
      } else if (ev.type === "content_block_start") {
        if (st.cur) st.cur.kinds[ev.index ?? 0] = ev.content_block?.type;
      } else if (ev.type === "content_block_delta") {
        if (!st.cur) startMsg(st, "stream-" + randomUUID());
        const d = ev.delta || {}, i = ev.index ?? 0;
        if (d.type === "text_delta" && d.text) { st.cur.streamed = true; begin(st.cur); out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: ev.index ?? 0, delta: d.text } }); }
        else if (d.type === "thinking_delta" && d.thinking) {
          st.cur.streamed = true; begin(st.cur); st.cur.kinds[i] = "thinking";
          out({ type: "message_update", assistantMessageEvent: { type: st.cur.kinds[i - 1] === "thinking" ? "text_delta" : "thinking_delta", contentIndex: i, delta: d.thinking } });
        }
      }
      return;
    }
    case "assistant": {
      if (e.parent_tool_use_id) return;
      const m = e.message || {};
      const id = m.id || (st.cur ? st.cur.id : "msg-" + randomUUID());
      if (st.cur && st.cur.id !== id && !st.cur.id.startsWith("stream-")) flush(st);
      if (!st.cur) startMsg(st, id);
      else if (st.cur.id !== id) { const u = st.usage.get(st.cur.id); if (u) noteUsage(st, id, u, false); st.cur.id = id; }
      noteUsage(st, id, m.usage, false);
      for (const b of m.content || []) {
        // the same block may come again (whole-message events): keep one
        if (b?.type === "tool_use" && st.cur.blocks.some((x) => x.type === "tool_use" && x.id === b.id)) continue;
        if ((b?.type === "text" || b?.type === "thinking") && st.cur.blocks.some((x) => x.type === b.type && (x.text ?? x.thinking) === (b.text ?? b.thinking))) continue;
        st.cur.blocks.push(b);
        // a tool call is shown at once (its approval card may follow before the message ends)
        if (b?.type === "tool_use") { answer(st.cur); showTool(st, st.cur, b, st.cur.blocks.length - 1); }
      }
      return;
    }
    case "user": {
      if (e.parent_tool_use_id) return;
      flush(st);
      const content = e.message?.content;
      if (!Array.isArray(content)) return;
      for (const b of content) {
        if (b?.type !== "tool_result") continue;
        const name = st.tools.get(b.tool_use_id) || "tool", asked = st.inputs.get(b.tool_use_id) || {};
        st.done.add(b.tool_use_id);
        let text = b.is_error ? whyDenied(name, asked, textOf(b.content)) : textOf(b.content);
        if (st.asks.has(b.tool_use_id) && /^Command was manually backgrounded by user with ID: /.test(text)) went(st, b.tool_use_id);
        if (st.went.has(b.tool_use_id)) {
          const f = printed(st, b.tool_use_id, text);
          if (f) outputs.add(realPath(f).toLowerCase());
          text = "You wrote meanwhile, so this command goes on in the background.";
        }
        const r = { role: "toolResult", toolCallId: b.tool_use_id, toolName: name, content: [{ type: "text", text }], isError: !!b.is_error, timestamp: Date.now() };
        keep(r);
        out({ type: "tool_execution_end", toolCallId: b.tool_use_id, toolName: name, result: { content: [...r.content, ...seen(b.content)] }, isError: !!b.is_error });
        // a Read carries a file: Vabrik logs its path and hash (and scans it: "seen after send" if anything got past)
        const inp = st.inputs.get(b.tool_use_id) || {};
        const fp = name === "read" && !b.is_error && typeof inp.file_path === "string" ? [path.resolve(CWD, plain(inp.file_path))] : [];
        // (what a tool of the toolbox gave was checked and recorded before it went out: egress.rs, toolbox_leaves)
        if (!box.has(name)) egress("tool-result", "[" + name + "] " + text, fp);
        if (stopAfter && (b.tool_use_id === stopAfter || isOdTool(name))) {
          // Vabrik ended the turn (a refusal): no further model call
          st.stopped = true;
          kill(p.pid);
          const m = { role: "assistant", content: [{ type: "text", text: "(Vabrik stopped this turn after the tool result above.)" }], stopReason: "stop", provider: "claude", model: conf.model, claudeOk: true, usage: { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now() };
          out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m });
          stopAfter = null;
        }
      }
      return;
    }
    case "result": {
      flush(st);
      st.result = e;
      turnUsage(e, p);
      if (e.is_error) {
        const why = (Array.isArray(e.errors) ? e.errors : []).map((x) => (typeof x === "string" ? x : x?.message || "")).filter(Boolean).join("\n");
        const msg = String(e.result || e.error || why || e.subtype || "Claude Code reported an error");
        // (runTurn begins a new one)
        if (st.resumed && GONE.test(msg) && !st.usage.size && !st.tools.size) { st.lost = true; return; }
        pushError(st, SIGNED_OUT.test(msg) ? "Claude is not signed in on this PC (" + msg.slice(0, 200) + ")" : msg.slice(0, 2000));
      }
      return;
    }
    case "system":
      if (e.subtype === "init" && !started) {
        // the CLI has created its session: later turns --resume it
        started = true;
        log(file, { type: "claude_started", claudeSession });
      }
      if (e.subtype === "init") st.session = e.session_id;
      // (its service refused and the program asks again by itself, up to ten times and for minutes: said once, and not of a hiccup that is over in a second)
      if (e.subtype === "api_retry" && e.attempt >= 2 && !st.retried) { st.retried = true; out({ type: "extension_ui_request", id: randomUUID(), method: "notify", notifyType: "warning", message: "Claude's service is busy or cannot be reached. Claude's program keeps trying" + (e.max_retries ? ", up to " + e.max_retries + " times" : "") + "." }); }
      if (e.subtype === "task_started" && e.tool_use_id) st.tasks.set(e.tool_use_id, e.task_id);
      if (e.subtype === "task_updated" && e.patch?.is_backgrounded === true) for (const [id, t] of st.tasks) if (t === e.task_id) went(st, id);
      if (e.subtype === "task_notification" && st.left.has(e.tool_use_id)) {
        // (the owner sees what it printed where the command stands; the model is told by its program)
        const f = String(e.output_file || ""), all = st.left.get(e.tool_use_id), name = "bash";
        let t = ""; try { t = statSync(f).size > 8e6 ? "(It printed more than fits here: " + f + ")" : readFileSync(f, "utf8"); } catch {}
        if (t.length > 20000) t = t.slice(0, 4000) + "\n[...]\n" + t.slice(-15000);
        const r = { role: "toolResult", toolCallId: e.tool_use_id, toolName: name, content: [{ type: "text", text: t || "(It printed nothing.)" }], isError: e.status !== "completed", timestamp: Date.now() };
        st.left.delete(e.tool_use_id);
        keep(r);
        out({ type: "tool_execution_end", toolCallId: r.toolCallId, toolName: name, result: { content: r.content }, isError: r.isError });
        // (of one that was stopped the program tells the model nothing: seen on 31 Dec 2026)
        if (!["completed", "failed"].includes(e.status) && !aborted && child?.stdin.writable)
          child.stdin.write(JSON.stringify({ type: "user", uuid: randomUUID(), message: { role: "user", content: [{ type: "text", text: "(Vabrik: the command that went on in the background " + (all ? "ran into its time limit of " + Math.round(all / 1000) + " seconds and was stopped" : "was stopped") + ". What it printed until then is in " + f + ". Go on with your work.)" }] } }) + "\n");
      }
      if (e.subtype === "status" && e.status === "compacting") { summing = true; out({ type: "compaction_start", reason: "threshold" }); }
      if (e.subtype === "compact_boundary") madeRoom(e);
      return;
    // how full the owner's subscription is (src\plans.rs)
    case "rate_limit_event":
      // (close to the end of a plan nothing is spent on guesses)
      if (e.rate_limit_info) tight = !["allowed", undefined].includes(e.rate_limit_info.status);
      if (e.rate_limit_info) out({ type: "od_plan", provider: "claude", info: e.rate_limit_info });
      return;
    default:
      return;
  }
}

// ---------------------------------------------------------------- RPC requests from Vabrik
function onRequest(r) {
  if (r.type === "extension_ui_response") {
    const f = waiting.get(r.id);
    if (f) { waiting.delete(r.id); f(r.cancelled ? undefined : r.value); }
    return;
  }
  const id = r.id;
  switch (r.type) {
    case "get_state":
      return reply(id, "get_state", { sessionId: sid, sessionFile: file, thinkingLevel: thinking, isStreaming: busy,
        model: { id: conf.model, provider: "claude", contextWindow: ctxWindow() } });
    case "prompt": {
      if (busy && r.steer && conf.steers) { steer.add(job(r)); if (turn) leave(turn); return reply(id, "prompt", { disposition: "steered" }); }
      if (busy) { queue.push(job(r)); return reply(id, "prompt", { disposition: "queued" }); }
      reply(id, "prompt", { disposition: "started" });
      runTurn(job(r));
      return;
    }
    case "get_messages":
      return reply(id, "get_messages", { messages });
    case "get_session_stats":
      return reply(id, "get_session_stats", { contextUsage: { tokens: lastTokens, contextWindow: ctxWindow() } });
    case "set_thinking_level":
      thinking = String(r.level ?? thinking);
      return reply(id, "set_thinking_level", {});
    // the plan is used up and another account of the owner's goes on in this conversation (src\accounts.rs). `anew`: that one does not have it
    case "account":
      if (busy) return reply(id, "account", null, "It is at work.");
      conf.configDir = String(r.home);
      tight = false;
      if (r.anew) { started = false; claudeSession = randomUUID(); for (const m of messages) delete m.claudeOk; }
      return reply(id, "account", {});
    case "abort": {
      aborted = busy;
      queue.length = 0;
      steer.close();
      for (const [k, f] of waiting) { waiting.delete(k); f(undefined); }
      if (child) kill(child.pid);
      return reply(id, "abort", {});
    }
    case "steer_off":
      return void steer.off(String(r.qid || ""), r.look === true).then((ok) => reply(id, "steer_off", { ok }));
    case "clear_queue":
      steer.close();
      return reply(id, "clear_queue", {});
    case "compact":
      return void compactNow(id, r.customInstructions);
    case "aside":
      return void aside(id, r);
    default:
      return reply(id, r.type, null, "unsupported by the Claude adapter: " + r.type);
  }
}

function cleanup() {
  if (child) kill(child.pid);
  if (last) kill(last.pid);
  for (const p of asides) if (p) kill(p.pid);
  try { if (mcpFile) unlinkSync(mcpFile); } catch {}
}
process.on("exit", cleanup);

loadOrCreate();
server.listen(0, "127.0.0.1", () => {
  mcpConfig(server.address().port);
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (ln) => { let r; try { r = JSON.parse(ln); } catch { return; } onRequest(r); });
  rl.on("close", () => { cleanup(); process.exit(0); });
});
