// Vabrik's Gemini adapter ("Claude fixes, run_tests, Gemini adapter"). Vabrik starts this file
// in place of Pi for a roster role on a Gemini model; it speaks Pi's RPC protocol on stdin/stdout (requests get_state,
// prompt, get_messages, abort, get_session_stats, set_thinking_level; events agent_start, message_*, tool_execution_*,
// agent_settled, extension_ui_request, od_egress, od_usage), so the sub-agent runner, approvals and transcripts work as
// for any role.
//
// Each turn runs the Antigravity CLI once: `agy --model <m> --print-timeout <n>s --output-format json -p <prompt>`, with
// `--resume <conversation>` after the first turn. The CLI signs in with its own Google login; this file never sees a key.
// The CLI prints only its final answer (and usage), so that is what the conversation shows; the tool calls in between are
// known only from Vabrik's gate (gemini-gate.mjs, the CLI's PreToolUse hook), which reports each one (and its decision)
// to this file's loopback server. Their results are not visible to Vabrik.
//
// The gate's settings for the working folder are written for each turn, under a per-folder lock (two Gemini roles in one
// folder take turns), and replaced by a deny-all setting when the turn ends: between turns the folder's gate allows nothing.
// A turn does not run if the folder's .agents\hooks.json is not Vabrik's gate.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { randomBytes, randomUUID } from "node:crypto";
import { readFileSync, writeFileSync, existsSync, mkdirSync, unlinkSync, openSync, closeSync, statSync } from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { GONE, SIGNED_OUT, job, makeLog, makeToolbox, odToolList, soFar } from "./shared.mjs";
import { kill, word } from "./procs.mjs";
import { makeSteer } from "./steer.mjs";

const conf = JSON.parse(process.env.OD_GEMINI_CONF || "{}");
const CWD = conf.cwd || process.cwd();
const STATE = conf.stateDir || CWD;
const CTX_WINDOW = 1000000;
const PROMPT_MAX = 20000;
const EGRESS_TEXT_MAX = 200000;

function out(o) { process.stdout.write(JSON.stringify(o) + "\n"); }
const log = makeLog(out);
function reply(id, command, data, error) {
  if (error) out({ type: "response", id, command, success: false, error: String(error) });
  else out({ type: "response", id, command, success: true, data: data ?? {} });
}

// ---------------------------------------------------------------- the session file (Pi's format + the CLI's conversation id)
let sid, conversation = "", file, messages = [];
// files the owner sent along in this chat (attach.rs): the gate lets the model read those besides its folder
const may = [];
function loadOrCreate() {
  if (conf.sessionFile && existsSync(conf.sessionFile)) {
    file = conf.sessionFile;
    for (const ln of readFileSync(file, "utf8").split("\n")) {
      let o; try { o = JSON.parse(ln); } catch { continue; }
      if (o.type === "session") sid = o.id;
      else if (o.type === "message" && o.message) messages.push(o.message);
      else if (o.type === "gemini_conversation" && o.id) conversation = o.id;
      else if (o.type === "attached") may.push(...(o.files || []));
    }
  }
  if (!sid) {
    sid = randomUUID();
    const dir = conf.sessionDir || STATE;
    mkdirSync(dir, { recursive: true });
    file = path.join(dir, new Date().toISOString().replace(/[:.]/g, "-") + "_" + sid + ".jsonl");
    writeFileSync(file, JSON.stringify({ type: "session", version: 3, id: sid, timestamp: new Date().toISOString(), cwd: CWD, provider: "gemini", model: conf.model }) + "\n");
  }
}
function keep(m) {
  messages.push(m);
  log(file, { type: "message", id: randomBytes(4).toString("hex"), timestamp: new Date().toISOString(), message: m });
}

// ---------------------------------------------------------------- Vabrik's dialogs
const waiting = new Map();
/// `res`: the gate waits for the answer there. When it gives up (or its step was stopped), the card goes too: nobody would hear a Yes
function ask(method, title, extra, res) {
  const id = randomUUID();
  return new Promise((resolve) => {
    waiting.set(id, resolve); out({ type: "extension_ui_request", id, method, title, ...extra });
    res?.on("close", () => { if (waiting.delete(id)) { out({ type: "card_gone", id }); resolve(); } });
  });
}
function egress(kind, text) {
  const t = String(text ?? "").slice(0, EGRESS_TEXT_MAX);
  out({ type: "od_egress", kind, bytes: Buffer.byteLength(String(text ?? "")), text: t });
}
// Vabrik's check BEFORE a send (egress.rs): the provider switch, the secrets scan of the text and the files, the
// owner's card when something is found; Vabrik logs the send (with the files' paths and hashes)
async function sendCheck(kind, text, files) {
  const raw = await ask("input", "H1SEND:" + JSON.stringify({ kind, text, files: files || [], workDir: conf.workDir || CWD }), { placeholder: "" });
  let r; try { r = JSON.parse(raw ?? ""); } catch { r = null; }
  return r || { allow: false, reason: "Vabrik did not answer the egress check; nothing was sent." };
}

// ---------------------------------------------------------------- the gate's loopback server (127.0.0.1, random port + token)
const TOKEN = randomBytes(24).toString("hex");
let port = 0;
const shown = (args) => { const o = {}; for (const [k, v] of Object.entries(args || {})) o[k] = typeof v === "string" && v.length > 4000 ? v.slice(0, 4000) + "..." : v; return o; };
// one gate decision in the conversation: the tool call and what the gate did (the CLI does not report the tool's result)
function showTool(ev) {
  const id = "gate-" + randomBytes(5).toString("hex");
  const name = ev.tool === "run_tests" ? "run_tests" : String(ev.tool || "tool");
  const tc = { type: "toolCall", id, name, arguments: shown(ev.args) };
  const m = { role: "assistant", content: [tc], stopReason: "toolUse", provider: "gemini", model: conf.model, usage: { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now() };
  out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
  out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: 0, toolCall: tc } });
  keep(m);
  out({ type: "message_end", message: m });
  out({ type: "tool_execution_start", toolCallId: id, toolName: name, args: tc.arguments });
  const denied = ev.decision !== "allow";
  const text = ev.tool === "run_tests" || ev.mcp ? String(ev.text || "") : denied ? "DENIED by Vabrik's gate: " + String(ev.reason || "") : "Allowed by Vabrik's gate. (The Antigravity CLI does not report the tool's result to Vabrik.)";
  const r = { role: "toolResult", toolCallId: id, toolName: name, content: [{ type: "text", text }], isError: denied || !!ev.isError, timestamp: Date.now() };
  keep(r);
  out({ type: "tool_execution_end", toolCallId: id, toolName: name, result: { content: r.content }, isError: r.isError });
  // what went to Google: an allowed read sends the file's content; an allowed command sends its output (not visible here)
  // (an allowed read was checked and logged before the gate allowed it: /sendcheck)
  if (!denied && name === "run_command") {
    egress("command", "(the command's output went to Gemini; Vabrik cannot see it) " + String(ev.args?.CommandLine ?? ev.args?.command ?? ""));
  } else if ((name === "run_tests" || ev.mcp) && !box.has(name)) {
    // (what a tool of the toolbox gave was checked and recorded before it went out: egress.rs, toolbox_leaves)
    egress("tool-result", "[" + name + "] " + String(ev.text || ""));
  }
}
// ---------------------------------------------------------------- Vabrik's tools for an architect / dispatcher (MCP)
// The CLI reaches them through a workspace plugin Vabrik writes into this child's private working folder (never the
// CLI's global configuration): .agents\plugins\vabrik\mcp_config.json names this loopback server and its bearer token.
const OD = new Set((conf.odTools || []).filter((t) => t !== "run_tests" || conf.mcp));
const box = makeToolbox(conf, ask);
const mcpTools = async () => [...odToolList(OD), ...(await box.list())];
async function mcpCall(name, args) {
  const text = (t, isError) => ({ content: [{ type: "text", text: String(t) }], isError: !!isError });
  if (!OD.has(name) && !box.has(name)) return text("Unknown Vabrik tool \"" + name + "\".", true);
  const call = "mcp-" + randomBytes(5).toString("hex");
  const raw = await ask("input", "ODTOOL:" + JSON.stringify({ ...(args ?? {}), tool: name, call }), { placeholder: "" });
  if (raw === undefined || raw === null || raw === "") return text("Vabrik did not run this (stopped or cancelled).", true);
  let r; try { r = JSON.parse(String(raw)); } catch { r = { text: String(raw) }; }
  showTool({ tool: name, args, decision: "allow", text: r.text, isError: r.isError, mcp: true });
  // (Antigravity's documents say nothing of pictures in a tool's answer, so no tool makes one for it: attach.rs can())
  return text(r.text ?? "", r.isError);
}
async function mcpRoute(msg) {
  const one = async (m) => {
    if (m.id === undefined || m.id === null) return null;
    const ok = (result) => ({ jsonrpc: "2.0", id: m.id, result });
    switch (m.method) {
      case "initialize": return ok({ protocolVersion: m.params?.protocolVersion || "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "vabrik", version: "1.0.0" } });
      case "ping": return ok({});
      case "tools/list": return ok({ tools: await mcpTools() });
      case "tools/call": return ok(await mcpCall(m.params?.name, m.params?.arguments));
      default: return { jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "method not found" } };
    }
  };
  return Array.isArray(msg) ? (await Promise.all(msg.map(one))).filter(Boolean) : await one(msg);
}
function writePlugin() {
  if (!conf.pluginDir || !(OD.size || box.names.length)) return;
  mkdirSync(conf.pluginDir, { recursive: true });
  writeFileSync(path.join(conf.pluginDir, "plugin.json"), JSON.stringify({ name: "vabrik", description: "Vabrik's tools for this role (loopback, this run only)" }, null, 2));
  writeFileSync(path.join(conf.pluginDir, "mcp_config.json"), JSON.stringify({ mcpServers: { desk: { serverUrl: "http://127.0.0.1:" + port + "/mcp", url: "http://127.0.0.1:" + port + "/mcp", type: "http", headers: { Authorization: "Bearer " + TOKEN } } } }, null, 2));
}
// the project's policies (web access, git commit), read again at every turn
function policy() { try { return JSON.parse(readFileSync(conf.policyFile, "utf8")); } catch { return {}; } }
const LEVEL = (p) => (p === "architect" || p === "write" ? "write" : p === "run" ? "run" : "read");
// an architect's or dispatcher's standing context (roster, owner's notes, project memory, board), fresh each turn
function context() {
  const parts = [];
  for (const [k, title] of [["rosterFile", "ROSTER"], ["notesFile", "OWNER'S NOTES"], ["memoryFile", "PROJECT MEMORY"], ["mindFile", "THE USER"], ["boardFile", "TASK BOARD"]]) {
    if (!conf[k]) continue;
    try { const t = readFileSync(conf[k], "utf8").trim(); if (t) parts.push(title + ":\n" + t); } catch {}
  }
  return parts.length ? "[Vabrik context for this turn]\n" + parts.join("\n\n") + "\n[end of context]\n\n" : "";
}

const server = createServer((req, res) => {
  if (req.headers.authorization !== "Bearer " + TOKEN || req.method !== "POST") { res.writeHead(401).end(); return; }
  let body = "";
  req.setEncoding("utf8");
  req.on("data", (d) => { body += d; if (body.length > 20e6) req.destroy(); });
  req.on("end", async () => {
    let b; try { b = JSON.parse(body); } catch { res.writeHead(400).end(); return; }
    const send = (o) => { const s = JSON.stringify(o); res.writeHead(200, { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(s) }).end(s); };
    if (req.url === "/mcp") {
      const a = await mcpRoute(b);
      if (!a || (Array.isArray(a) && !a.length)) { res.writeHead(202).end(); return; }
      return send(a);
    }
    // what the owner wrote since the last step: the gate gives it to the model in place of this step (gemini-gate.mjs)
    if (req.url === "/owner") return send({ said: mail.splice(0).filter((m) => steer.here(m)).map((m) => m.job.text) });
    if (req.url === "/event") { try { if (!b.mcp) showTool(b); } catch {} return send({ ok: true }); }
    if (req.url === "/approve") {
      // Vabrik's Allow/Deny card, as for any role
      const input = b.input || {};
      const payload = { id: "gate-" + randomBytes(5).toString("hex"), tool: b.tool, input, cwd: CWD, warn: (Array.isArray(b.warn) ? b.warn : []).map(String), ...(b.git === true ? { git: true } : {}) };
      const choice = await ask("select", "H1APPROVE:" + JSON.stringify(payload), { options: ["Allow", "Deny"] }, res);
      return send({ allow: choice === "Allow", reason: String(choice || "").startsWith("Deny:") ? String(choice).slice(5).trim() : "" });
    }
    if (req.url === "/sendcheck") {
      // the gate asks before it lets a read through: the file's content is what goes to Google
      const files = (Array.isArray(b.paths) ? b.paths : []).slice(0, 16).map(String);
      const parts = files.slice(0, 4).map((p) => { let body = ""; try { const s = statSync(p); body = s.isFile() ? readFileSync(p, "utf8") : "(a folder listing)"; } catch { body = "(unreadable)"; } return p + "\n" + body; });
      const r = await sendCheck("file-read", parts.join("\n\n"), files.filter((p) => { try { return statSync(p).isFile(); } catch { return false; } }));
      return send({ allow: r.allow === true, reason: String(r.reason || "") });
    }
    if (req.url === "/odtool" && b.tool === "run_tests") {
      const raw = await ask("input", "ODTOOL:" + JSON.stringify({ tool: "run_tests", call: "gate-" + randomBytes(5).toString("hex") }), { placeholder: "" });
      if (raw === undefined || raw === null || raw === "") return send({ text: "Vabrik did not run the tests (stopped or cancelled).", isError: true });
      let r; try { r = JSON.parse(String(raw)); } catch { r = { text: String(raw) }; }
      return send({ text: String(r.text ?? ""), isError: !!r.isError });
    }
    res.writeHead(404).end();
  });
});

// ---------------------------------------------------------------- the folder's gate: lock, settings, hook check
const lockFile = () => conf.gateConf + ".lock";
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };
async function lockFolder() {
  for (;;) {
    if (aborted) return false;
    try { const fd = openSync(lockFile(), "wx"); writeFileSync(fd, JSON.stringify({ pid: process.pid, at: Date.now() })); closeSync(fd); holding = true; return true; } catch {}
    try {
      const l = JSON.parse(readFileSync(lockFile(), "utf8"));
      if (!alive(l.pid) || Date.now() - (l.at || 0) > 3 * 3600 * 1000) unlinkSync(lockFile());
    } catch { try { unlinkSync(lockFile()); } catch {} }
    await new Promise((r) => setTimeout(r, 250));
  }
}
let holding = false;
function unlockFolder() {
  if (!holding) return; // another child's turn may be running in this folder: its settings stay
  holding = false;
  try { writeFileSync(conf.gateConf, JSON.stringify({ denyAll: true })); } catch {}
  try { const l = JSON.parse(readFileSync(lockFile(), "utf8")); if (l.pid === process.pid) unlinkSync(lockFile()); } catch {}
}
function hookIsOurs() {
  try {
    const h = JSON.parse(readFileSync(path.join(CWD, ".agents", "hooks.json"), "utf8"));
    const keys = Object.keys(h);
    const cmd = h["vabrik-gate"]?.PreToolUse?.[0]?.hooks?.[0]?.command || "";
    return keys.length === 1 && cmd.includes("gemini-gate.mjs") && cmd.includes(word(conf.gateConf));
  } catch { return false; }
}

// ---------------------------------------------------------------- one turn = one CLI run
let busy = false, child = null, aborted = false, thinking = conf.thinking || "high", lastTokens = 0;
const queue = [];
// what the owner writes while a turn runs (steer.mjs); mail: checked, and for the next step
let mail = [];
const back = (m) => { const i = mail.indexOf(m); if (i >= 0) mail.splice(i, 1); return i >= 0; };
const steer = makeSteer({ out, to: "gemini", undo: back, check: (j) => (j.files.length || j.may.length ? { allow: false, reason: "files" } : sendCheck("prompt", j.text, j.scan)),
  show: (m) => { out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m }); } });
const settled = () => { steer.close(); out({ type: "agent_settled", aborted }); };
function binCommand(args) {
  const b = conf.bin;
  if (/\.(mjs|js)$/i.test(b)) return [conf.node || process.execPath, [b, ...args]];
  return [b, args];
}
function assistant(text, usage, error) {
  const m = { role: "assistant", content: text ? [{ type: "text", text }] : [], stopReason: error ? "error" : "stop", errorMessage: error || undefined, provider: "gemini", model: conf.model,
    usage: usage || { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now() };
  out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
  if (text) out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: text } });
  keep(m);
  out({ type: "message_end", message: m });
}
// the CLI's JSON envelope: {conversation_id, status, response, duration_seconds, num_turns, usage{...}}
function parseEnvelope(s) {
  const t = String(s || "").trim();
  for (const cand of [t, t.slice(t.indexOf("{"), t.lastIndexOf("}") + 1)]) {
    try { const v = JSON.parse(cand); if (v && typeof v === "object") return v; } catch {}
  }
  return null;
}

/// `anew`: the same message once more, in a new conversation
async function runTurn({ text, scan, may: files, before, anew }) {
  if (!anew) {
    busy = true; aborted = false;
    out({ type: "agent_start" });
    const user = { role: "user", content: [{ type: "text", text }], to: "gemini", timestamp: Date.now() };
    out({ type: "message_start", message: user }); keep(user); out({ type: "message_end", message: user });
  }
  const first = !conversation;
  // (its number comes only with a finished answer: after a Stop in the first one the program knows nothing of what was said)
  if (first && !anew && !before) { const t = soFar(messages.slice(0, -1)); if (t) before = t + "\n\n---\n\n"; }
  const sent = (first && conf.append ? conf.append + "\n\n---\n\n" : "") + before + context() + text;
  const ck = await sendCheck("prompt", sent, scan);
  if (!ck.allow || aborted) {
    if (!aborted) assistant("", null, String(ck.reason || "Vabrik blocked this send."));
    settled(); busy = false;
    const next = queue.shift(); if (next !== undefined) runTurn(next);
    return;
  }
  if (files.length) {
    may.push(...files);
    log(file, { type: "attached", files });
  }
  // a long brief goes into a file the gate lets this role read (the CLI takes the prompt as one argument)
  let prompt = sent, briefFile = "";
  if (sent.length > PROMPT_MAX) {
    mkdirSync(conf.briefsDir, { recursive: true });
    briefFile = path.join(conf.briefsDir, "brief-" + sid + "-" + randomBytes(3).toString("hex") + ".md");
    writeFileSync(briefFile, sent);
    prompt = "Your full instructions are in the file " + briefFile + ". Read that file with your file-reading tool first, then do exactly what it says.";
  }
  const done = (msg) => { if (msg) assistant("", null, msg); settled(); busy = false; const next = queue.shift(); if (next !== undefined) runTurn(next); };
  if (!(await lockFolder())) return done("");
  if (!hookIsOurs()) { unlockFolder(); return done("Vabrik's gate hook is missing or changed in " + path.join(CWD, ".agents", "hooks.json") + ": the turn was not run."); }
  const gate = { denyAll: false, cwd: CWD, readRoots: conf.readRoots || [CWD], readFiles: [...(briefFile ? [briefFile] : []), ...may], writeRoot: conf.writeRoot || null, perm: conf.perm || "read",
    mainFolder: conf.mainFolder || null, log: conf.gateLog, port, token: TOKEN, stateDir: STATE, resultsDir: conf.resultsDir, hookTimeoutS: conf.hookTimeoutS || 1200, owner: process.pid,
    mcpTools: [...OD, ...box.names], holdoutDir: conf.holdoutDir || null, web: !!policy()?.webCloud?.[LEVEL(conf.webAs || conf.perm)], gitCommit: !!policy()?.gitCommit, ownerChat: conf.ownerChat === true, steers: conf.steers === true };
  try { writeFileSync(conf.gateConf, JSON.stringify(gate)); } catch (e) { unlockFolder(); return done("Vabrik could not write the gate's settings: " + e); }
  const args = ["--model", (conf.levels || []).includes(thinking) ? conf.model + "-" + thinking : conf.model, "--print-timeout", (conf.printTimeoutS || 1800) + "s", "--output-format", "json", ...(conf.addDirs || []).flatMap((d) => ["--add-dir", d]), ...(conversation ? ["--resume", conversation] : []), "-p", prompt];
  const [cmd, argv] = binCommand(args);
  const env = { ...process.env };
  delete env.OD_GEMINI_CONF;
  let p;
  try { p = spawn(cmd, argv, { cwd: CWD, env, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] }); }
  catch (e) { unlockFolder(); return done("The Antigravity CLI did not start: " + e); }
  child = p;
  mail = [];
  steer.open((m) => { mail.push(m); });
  let stdout = "", stderr = "";
  // (said by "close", which comes after it)
  p.on("error", (e) => { stderr = existsSync(CWD) ? "The Antigravity CLI did not start: " + e.message : "The folder of this chat is not there any more: " + CWD; });
  p.stdout.setEncoding("utf8").on("data", (d) => { if (stdout.length < 4e6) stdout += d; });
  p.stderr.setEncoding("utf8").on("data", (d) => { stderr = (stderr + d).slice(-4000); });
  const code = await new Promise((r) => p.on("close", r));
  steer.close();
  child = null;
  unlockFolder();
  if (briefFile) { try { unlinkSync(briefFile); } catch {} }
  if (aborted) return done("");
  const env2 = parseEnvelope(stdout);
  if (env2?.conversation_id && env2.conversation_id !== conversation) {
    conversation = String(env2.conversation_id);
    log(file, { type: "gemini_conversation", id: conversation });
  }
  const u = env2?.usage || {};
  const input = u.input_tokens || 0, output = (u.output_tokens || 0) + (u.thinking_tokens || 0), cacheRead = u.cache_read_tokens || 0;
  const total = u.total_tokens || input + output + cacheRead;
  if (env2?.usage) {
    lastTokens = input + cacheRead;
    out({ type: "od_usage", provider: "gemini", model: conf.model, usage: { input, output, cacheRead, cacheWrite: 0, total }, costUsd: null,
      models: { [conf.model]: { input, output, cacheRead, cacheWrite: 0, costUsd: 0 } }, turns: env2.num_turns || 0, ms: Math.round((env2.duration_seconds || 0) * 1000) });
  }
  const ok = code === 0 && (!env2 || !env2.status || /success/i.test(String(env2.status)));
  if (!ok) {
    const msg = (String(env2?.response || env2?.error || "") + "\n" + stderr + "\n" + (env2 ? "" : stdout)).trim().slice(-1500) || "the Antigravity CLI ended with exit " + code;
    // (it no longer has the conversation: a new one that is told what was said)
    if (conversation && !anew && !env2?.usage && GONE.test(msg)) {
      conversation = "";
      const t = soFar(messages.slice(0, -1));
      out({ type: "extension_ui_request", id: randomUUID(), method: "notify", notifyType: "warning", message: "Gemini no longer has this conversation. A new one goes on from what stands here." });
      return runTurn({ text, scan, may: files, before: t ? t + "\n\n---\n\n" : before, anew: true });
    }
    return done(SIGNED_OUT.test(msg) ? "Gemini is not signed in on this PC (" + msg.slice(0, 200) + ")" : msg);
  }
  // the CLI prints only the final answer: that is the reply (with its usage)
  const reply = env2 ? String(env2.response ?? "") : stdout.trim();
  assistant(reply || "(the Antigravity CLI returned no text)", { input: input + cacheRead, output, totalTokens: total });
  done("");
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
      return reply(id, "get_state", { sessionId: sid, sessionFile: file, thinkingLevel: thinking, isStreaming: busy, model: { id: conf.model, provider: "gemini", contextWindow: CTX_WINDOW } });
    case "prompt": {
      if (busy && r.steer) { steer.add(job(r)); return reply(id, "prompt", { disposition: "steered" }); }
      if (busy) { queue.push(job(r)); return reply(id, "prompt", { disposition: "queued" }); }
      reply(id, "prompt", { disposition: "started" });
      runTurn(job(r));
      return;
    }
    case "get_messages": return reply(id, "get_messages", { messages });
    case "get_session_stats": return reply(id, "get_session_stats", { contextUsage: { tokens: lastTokens, contextWindow: CTX_WINDOW } });
    // (the next message goes to the model with that effort: Google's program has a name for each)
    case "set_thinking_level": thinking = String(r.level ?? thinking); return reply(id, "set_thinking_level", {});
    case "abort": {
      aborted = busy;
      queue.length = 0;
      steer.close();
      for (const [k, f] of waiting) { waiting.delete(k); f(undefined); }
      if (child) kill(child.pid);
      return reply(id, "abort", {});
    }
    case "steer_off": return void steer.off(String(r.qid || ""), r.look === true).then((ok) => reply(id, "steer_off", { ok }));
    case "clear_queue": steer.close(); return reply(id, "clear_queue", {});
    case "compact": return reply(id, "compact", null, "The Antigravity CLI manages its own context.");
    default: return reply(id, r.type, null, "unsupported by the Gemini adapter: " + r.type);
  }
}

function cleanup() {
  if (child) kill(child.pid);
  unlockFolder();
}
process.on("exit", cleanup);

loadOrCreate();
server.listen(0, "127.0.0.1", () => {
  port = server.address().port;
  try { writePlugin(); } catch {}
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (ln) => { let r; try { r = JSON.parse(ln); } catch { return; } onRequest(r); });
  rl.on("close", () => { cleanup(); process.exit(0); });
});
