// Vabrik's Codex adapter (codex.rs). Vabrik starts this file in place of Pi for a role on an OpenAI model; it speaks
// Pi's RPC protocol on stdin/stdout, like claude-rpc.mjs, so sessions, approval cards, the sub-agent runner and the
// transcripts work unchanged.
//
// Each turn runs `codex app-server` once (JSON lines on stdin/stdout, the interface OpenAI gives to other programs):
// initialize, account/read, experimentalFeature/list, thread/start or thread/resume, turn/start, then its events until
// turn/completed. The CLI signs in with its own ChatGPT login in CODEX_HOME (<Vabrik root>\state\codex); this file never
// sees a key, never signs in, and refuses an API-key login.
//
// CODEX HAS NO HANDS OF ITS OWN HERE. Its shell can read any file on the PC without asking, so everything it could act with
// is off (codex.rs FEATURES_OFF: shell, image viewer, sub-agents, apps, plugins, hooks, browser, ...), the folder is marked
// untrusted (its .codex settings are not loaded), the sandbox is read-only, and its built-in patch tool is always declined.
// It works through the tools that served.mjs serves on a loopback MCP server (127.0.0.1, random port, bearer token): read, ls,
// find, grep; edit and write for a role that may write; bash for one that may run commands; and Vabrik's own tools for
// the role. Each call goes through Vabrik's rules (shared.mjs) and its Allow/Deny card, and what a tool returns is
// scanned for secrets BEFORE it goes to OpenAI.
// Before the first prompt the CLI itself is asked which features are on: if one that must be off is on, or the switch for
// its shell is gone in a newer version, nothing is sent. If it uses a tool of its own all the same, the turn is stopped.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import path from "node:path";
import readline from "node:readline";
import { GONE, job } from "./shared.mjs";
import { serveAll, kill, rd } from "./served.mjs";

const conf = JSON.parse(process.env.OD_CODEX_CONF || "{}");
let ctxWindow = conf.contextWindow || 272000;
function childEnv() {
  const env = { ...process.env, GIT_TERMINAL_PROMPT: "0" };
  for (const k of Object.keys(env)) if (/^(OD_|CODEX|OPENAI)/i.test(k)) delete env[k];
  if (conf.node) env.PATH = path.dirname(conf.node) + path.delimiter + (process.env.PATH || "");
  return env;
}
const V = serveAll({ conf, provider: "codex", childEnv });
const { steer, settled, unread, anew, stopAll, out, reply, notify, record, keep, sendCheck, waiting, policy, webAllowed, inside, real, server, TOKEN, running, messages, delta, flush, say, CWD, WRITES, RUNS } = V;

// ---------------------------------------------------------------- the CLI
const toml = (s) => JSON.stringify(String(s)); // a JSON string is a TOML basic string
/// this turn's settings, after Vabrik's fixed ones (codex.rs codex_args): the tool server, web search as the policy says,
/// the project's instruction files only when the policy lets them in, and no trust for the folder
function turnArgs() {
  const instr = !!policy()?.cliInstructions;
  // (Codex compares folder names in small letters on Windows)
  const roots = [...new Set([CWD, ...(conf.roots || [])].flatMap((r) => [r, r.toLowerCase()]))].map((r) => toml(r) + "={trust_level=\"untrusted\"}").join(",");
  const c = (k, v) => ["-c", k + "=" + v];
  return [...(conf.args || []), ...c("web_search", webAllowed() ? "\"live\"" : "\"disabled\""), ...c("project_doc_max_bytes", instr ? "32768" : "0"), ...c("projects", "{" + roots + "}"),
    ...c("mcp_servers.vabrik", "{url=" + toml("http://127.0.0.1:" + V.port + "/mcp") + ",bearer_token_env_var=\"OD_CODEX_MCP\",required=true,default_tools_approval_mode=\"approve\",startup_timeout_sec=30,tool_timeout_sec=86400,supports_parallel_tool_calls=true}")];
}
/// a run of the app-server: request(method, params) -> result, notifications and questions go to the handlers
function serve(onNote, onAsk, own) {
  const js = /\.(mjs|js)$/i.test(conf.bin);
  const args = [...(own || turnArgs()), "app-server"];
  const p = spawn(js ? conf.node || process.execPath : conf.bin, js ? [conf.bin, ...args] : args, { cwd: CWD, windowsHide: true, stdio: ["pipe", "pipe", "pipe"],
    env: { ...childEnv(), CODEX_HOME: conf.home, OD_CODEX_MCP: TOKEN } });
  const open = new Map(); let n = 0, err = "", gone = false;
  const send = (o) => { if (!gone) p.stdin.write(JSON.stringify(o) + "\n"); };
  p.stdin.on("error", () => {});
  p.stderr.on("data", (d) => { err = (err + d).slice(-4000); });
  const done = new Promise((r) => { const end = () => { gone = true; for (const f of open.values()) f.no(new Error("Codex ended" + (err.trim() ? ": " + err.trim().slice(-600) : ""))); open.clear(); r(); }; p.on("close", end); p.on("error", (e) => { err += String(e); end(); }); });
  readline.createInterface({ input: p.stdout }).on("line", (ln) => {
    let m; try { m = JSON.parse(ln); } catch { return; }
    if (m.method && m.id !== undefined) {
      const r = onAsk(m.method, m.params || {});
      send(r === undefined ? { id: m.id, error: { code: -32601, message: "Vabrik does not offer this" } } : { id: m.id, result: r });
    } else if (m.method) onNote(m.method, m.params || {});
    else if (open.has(m.id)) { const f = open.get(m.id); open.delete(m.id); m.error ? f.no(new Error(String(m.error.message || "refused"))) : f.yes(m.result || {}); }
  });
  return { pid: p.pid, done, notify: (method) => send({ method }), stderr: () => err.trim(),
    request: (method, params) => new Promise((yes, no) => { if (gone) return no(new Error("Codex ended" + (err.trim() ? ": " + err.trim().slice(-600) : ""))); const id = ++n; open.set(id, { yes, no }); send({ id, method, params }); }) };
}
/// what the CLI says about itself, checked before anything is sent: a ChatGPT sign-in, and every tool of its own off
async function checkCli(cx) {
  await cx.request("initialize", { clientInfo: { name: "vabrik", title: "Vabrik", version: "1.0.0" }, capabilities: null });
  cx.notify("initialized");
  const acc = (await cx.request("account/read", { refreshToken: false })).account;
  if (!acc) throw new Error("Codex is not signed in on this PC");
  if (acc.type !== "chatgpt") throw new Error("Codex is signed in without a ChatGPT plan (" + String(acc.type) + "). Vabrik uses sign-ins only, never API keys: sign in again with ChatGPT.");
  const on = new Map();
  for (let cursor = null, i = 0; i < 20; i++) {
    const r = await cx.request("experimentalFeature/list", { cursor, limit: 200 });
    for (const f of r.data || []) on.set(f.name, !!f.enabled);
    if (!(cursor = r.nextCursor)) break;
  }
  const bad = (conf.featuresOff || []).filter((f) => on.get(f));
  if (bad.length || on.get("shell_tool") !== false) {
    throw new Error("Vabrik did not start Codex: " + (bad.length ? "its own tools could not be switched off (" + bad.join(", ") + ")" : "this version no longer says whether its shell is off") + ". Nothing was sent. A Vabrik update may be needed for this Codex version.");
  }
}

// ---------------------------------------------------------------- one turn
let cx = null, thinking = conf.thinking || "medium", lastTokens = 0, lastSystem = "";
const queue = [];
const OWN_TOOLS = "Your tools here are the ones of the vabrik server: read, ls, find and grep for files" + (WRITES ? ", edit and write to change them" : "; you change nothing") + (RUNS ? ", bash for commands" : "") +
  ". Your built-in shell and patch tools are switched off in Vabrik and are always declined; that is a setting, not the owner refusing your work. Paths are relative to the working folder " + CWD + ".";
const systemText = () => [conf.append || "", rd(conf.rosterFile), rd(conf.notesFile), rd(conf.memoryFile), rd(conf.mindFile), OWN_TOOLS].filter(Boolean).join("\n\n");
// a stop by OpenAI's own safety checks is a refusal of the task: final, shown to the owner, never handed to another model
const REFUSED = new Set(["cyberPolicy", "bioPolicy", "misalignmentPolicyViolation"]);
const LIMIT = new Set(["usageLimitExceeded", "rateLimitExceeded", "sessionBudgetExceeded", "organizationSpendLimitExceeded", "projectSpendLimitExceeded"]);
// items of a thread that are not a tool of the CLI's own
const FINE = new Set(["userMessage", "hookPrompt", "agentMessage", "plan", "reasoning", "contextCompaction", "fileChange", "sleep", "functionCallOutput"]);

// a question on the side while a turn runs (src\aside.rs): a server and a thread of their own, without Vabrik's tools, the web or
// the project's files; whatever it asks for is declined. The work goes on as it is
const asides = new Set();
async function aside(id, r) {
  let c = null, said = "";
  try {
    const ck = await sendCheck("prompt", String(r.text || ""), { system: String(r.system || ""), files: [] });
    if (!ck.allow) return reply(id, "aside", null, String(ck.reason || "Vabrik blocked this send."));
    let end; const finished = new Promise((ok) => { end = ok; });
    const onNote = (m, p) => {
      if (m === "item/completed" && p.item?.type === "agentMessage") said += (said ? "\n\n" : "") + (p.item.text || "");
      else if ((m === "item/started" || m === "item/completed") && p.item?.type && !FINE.has(p.item.type)) end({ why: "Codex used a tool here, so it was stopped." });
      else if (m === "turn/completed") end({ turn: p.turn || {} });
    };
    const onAsk = (m) => /requestApproval$/.test(m) ? { decision: "decline" } : /Approval$/.test(m) ? { decision: "denied" } : undefined;
    const bare = [...(conf.args || []), "-c", "web_search=\"disabled\"", "-c", "project_doc_max_bytes=0", "-c", "projects={" + toml(CWD) + "={trust_level=\"untrusted\"}," + toml(CWD.toLowerCase()) + "={trust_level=\"untrusted\"}}"];
    c = serve(onNote, onAsk, bare); asides.add(c);
    c.done.then(() => end({ why: "Codex ended without an answer." }));
    await checkCli(c);
    const th = await c.request("thread/start", { model: conf.model, cwd: CWD, approvalPolicy: "untrusted", approvalsReviewer: "user", sandbox: "read-only", ephemeral: true, developerInstructions: String(r.system || "") });
    if (th.approvalPolicy !== "untrusted" || th.sandbox?.type !== "readOnly") throw new Error("Codex did not take the read-only settings. Nothing was sent.");
    const lv = (conf.levels || []).includes("low") ? "low" : conf.levels?.[0] || "medium";
    await c.request("turn/start", { threadId: String(th.thread?.id || ""), input: [{ type: "text", text: String(r.text || ""), text_elements: [] }], effort: lv, summary: "none" });
    const f = await finished;
    if (f.why || f.turn?.status === "failed") throw new Error(f.why || String(f.turn?.error?.message || "Codex gave no answer."));
    reply(id, "aside", said.trim() ? { text: said.trim() } : null, said.trim() ? undefined : "Codex gave no answer.");
  } catch (e) { reply(id, "aside", null, String(e?.message || e).slice(0, 300)); }
  finally { if (c) { kill(c.pid); asides.delete(c); } }
}
async function runTurn({ text, files, scan, before }) {
  V.busy = true; V.aborted = false;
  out({ type: "agent_start" });
  const user = { role: "user", content: [{ type: "text", text }], to: "codex", timestamp: Date.now() };
  out({ type: "message_start", message: user }); keep(user); out({ type: "message_end", message: user });
  try { await turn(text, files, scan, before); }
  catch (e) { flush(); if (!V.aborted) say("", "error", String(e?.message || e).slice(0, 2000)); }
  for (const pid of running) kill(pid);
  running.clear();
  if (cx) { const c = cx; cx = null; kill(c.pid); await c.done; }
  settled();
  V.busy = false;
  const next = queue.shift();
  if (next !== undefined) runTurn(next);
}
async function turn(text, files, scan, before) {
  const sys = systemText(), hash = createHash("sha256").update(sys).digest("hex"), b = rd(conf.boardFile);
  let sent = before + (b ? "(Vabrik: the project's task board as of this turn. It is the record; trust it over your memory of the conversation.)\n" + b + "\n\n---\n\n" + text : text);
  // nothing leaves before Vabrik's check (files it flags in the folder are withheld from the tools this turn)
  const ck = await sendCheck("prompt", sent, { system: hash !== lastSystem ? sys : null, files: scan, scanFolder: true });
  if (V.aborted) return;
  if (!ck.allow) throw new Error(ck.reason || "Vabrik blocked this send.");
  V.denyReads = Array.isArray(ck.denyReads) ? ck.denyReads : [];
  let turnId = "", end, declined = 0, base = null, total = null, stopped = false, retried = false, webSeen = new Set();
  let finished = new Promise((r) => { end = r; });
  const stop = (why) => { if (stopped) return; stopped = true; if (cx) kill(cx.pid); end({ why }); };
  V.stopTurn = () => stop("(Vabrik stopped this turn after the tool result above.)");
  const strange = (what) => stop("!Vabrik stopped this turn: Codex used a tool of its own that must be off here (" + what + "). This Codex version may need a Vabrik update.");
  const onNote = (m, p) => {
    const it = p.item || {};
    switch (m) {
      case "item/agentMessage/delta": return delta("text", p.delta);
      case "item/reasoning/summaryTextDelta": return delta("think", p.delta);
      case "item/reasoning/summaryPartAdded": if (V.cur?.think) delta("think", "\n\n"); return;
      case "item/started": case "item/completed":
        if (it.type === "mcpToolCall") { if (it.server !== "vabrik") strange("server " + it.server); return; }
        // (what the owner wrote meanwhile stands in its conversation: seen with 0.180 on 29 Dec 2026, also while the last answer comes)
        if (it.type === "userMessage" && steer.here({ text: (it.content || []).map((c) => c.text || "").join("\n") })) return;
        if (it.type === "webSearch" && webAllowed()) {
          if (m === "item/completed" && !webSeen.has(it.id)) { webSeen.add(it.id); out({ type: "od_egress", kind: "web-search", bytes: Buffer.byteLength(String(it.query || "")), text: String(it.query || ""), files: [] }); }
          return;
        }
        if (it.type && !FINE.has(it.type)) return strange(it.type);
        if (it.type === "fileChange" && it.status === "completed") return strange("a file change that was not declined");
        if (m === "item/completed" && it.type === "agentMessage") {
          // (a reply that was not streamed is shown whole)
          if (it.text && !(V.cur?.text || "").includes(it.text)) delta("text", (V.cur?.text ? "\n\n" : "") + it.text);
          flush();
        }
        return;
      case "thread/tokenUsage/updated": {
        const u = p.tokenUsage || {};
        if (!u.total) return;
        if (!base) { base = {}; for (const k of Object.keys(u.total)) base[k] = u.total[k] - (u.last?.[k] || 0); }
        total = u.total; lastTokens = u.last?.totalTokens || lastTokens; ctxWindow = u.modelContextWindow || ctxWindow;
        return;
      }
      case "model/rerouted": return notify("OpenAI answered with " + p.toModel + " instead of " + p.fromModel + " (" + String(p.reason) + ").", "warning");
      // (it asks again by itself: said once a turn, so that a long silence has a reason)
      case "error": if (p.willRetry && !retried) { retried = true; notify("Codex's service is busy or cannot be reached. Codex keeps trying.", "warning"); } return;
      case "thread/compacted": return notify("Codex compacted its context.");
      case "turn/completed": return end({ turn: p.turn || {} });
      default: return;
    }
  };
  const onAsk = (m) => {
    switch (m) {
      case "item/fileChange/requestApproval":
        // its built-in patch tool: declined; the first time it is told which tools to use instead
        if (!declined++ && turnId) cx?.request("turn/steer", { threadId: V.thread, expectedTurnId: turnId, input: [{ type: "text", text: "(Vabrik: " + OWN_TOOLS + ")", text_elements: [] }] }).catch(() => {});
        return { decision: "decline" };
      case "item/commandExecution/requestApproval": strange("shell command"); return { decision: "cancel" };
      case "applyPatchApproval": case "execCommandApproval": return { decision: "denied" };
      case "item/permissions/requestApproval": return { permissions: {}, scope: "turn" };
      case "item/tool/requestUserInput": return { answers: {} };
      case "mcpServer/elicitation/request": return { action: "decline", content: null, _meta: null };
      case "item/tool/call": return { contentItems: [], success: false };
      default: return undefined;
    }
  };
  cx = serve(onNote, onAsk);
  cx.done.then(() => end({ why: stopped || V.aborted ? "" : "!Codex ended without a result" + (cx?.stderr() ? ": " + cx.stderr().slice(-800) : "") }));
  await checkCli(cx);
  const common = { model: conf.model, cwd: CWD, approvalPolicy: "untrusted", approvalsReviewer: "user", sandbox: "read-only", developerInstructions: sys };
  let th = null;
  if (V.thread) {
    // (its folder was emptied, or the number is from another PC: a new one that is told what was said)
    try { th = await cx.request("thread/resume", { threadId: V.thread, excludeTurns: true, ...common }); }
    catch (e) { if (V.aborted || !GONE.test(String(e?.message || e))) throw e; V.thread = ""; sent = await anew(sent); if (V.aborted) return; notify("Codex no longer has this conversation. A new one goes on from what stands here.", "warning"); }
  }
  th ||= await cx.request("thread/start", common);
  // the settings that count, as the CLI understood them (a managed setting on this PC could say otherwise)
  if (th.approvalPolicy !== "untrusted" || th.sandbox?.type !== "readOnly" || (th.approvalsReviewer ?? "user") !== "user") throw new Error("Vabrik did not start Codex: it did not take the read-only settings. Nothing was sent.");
  const own = (th.instructionSources || []).filter((f) => inside(CWD, real(f)) || (conf.mainFolder && inside(conf.mainFolder, real(f))));
  if (own.length && !policy()?.cliInstructions) throw new Error("Vabrik did not start Codex: it loaded the project's instruction files although the policy says not to (" + own.join(", ") + "). Nothing was sent.");
  if (!V.thread) { V.thread = String(th.thread?.id || ""); record({ type: "codex_thread", thread: V.thread }); }
  if (V.aborted) return;
  lastSystem = hash;
  // (pictures go along by their place on this PC; it takes no other file with a message)
  const pics = (l) => l.filter((f) => f.mime.startsWith("image/")).map((f) => ({ type: "localImage", path: f.path }));
  const effort = (conf.levels || []).includes(thinking) ? thinking : "medium";
  const start = async (text, files) => { turnId = (await cx.request("turn/start", { threadId: V.thread, input: [{ type: "text", text, text_elements: [] }, ...pics(files)], effort, summary: "auto" })).turn?.id || ""; };
  await start(sent, files);
  steer.open((m) => cx.request("turn/steer", { threadId: V.thread, expectedTurnId: turnId, input: [{ type: "text", text: m.job.text, text_elements: [] }, ...pics(m.job.files)] }));
  let r = await finished;
  // (it answered the owner and ended, while a command of its own went on: it is told so, and goes on: served.mjs)
  for (let u; r.turn?.status === "completed" && !r.turn.error && !V.aborted && !stopped && (u = unread()); r = await finished) {
    flush();
    finished = new Promise((x) => { end = x; });
    cx.done.then(() => end({ why: stopped || V.aborted ? "" : "!Codex ended without a result" }));
    await start(u, []);
  }
  steer.close();
  flush();
  usage(base, total);
  if (V.aborted) return;
  if (r.why) return r.why[0] === "!" ? say("", "error", r.why.slice(1)) : say(r.why, "stop");
  const e = r.turn?.error;
  if (r.turn?.status === "failed" || e) {
    const kind = typeof e?.codexErrorInfo === "string" ? e.codexErrorInfo : "", msg = String(e?.message || "Codex reported an error").slice(0, 1500);
    if (REFUSED.has(kind)) return say("DECLINED: OpenAI's safety checks stopped this task (" + kind + "): " + msg, "stop");
    throw new Error(kind === "unauthorized" ? "Codex is not signed in on this PC (" + msg.slice(0, 200) + ")" : LIMIT.has(kind) ? "Codex: your plan's limit is reached (" + msg + ")" : msg);
  }
}
/// the turn's tokens, from the thread's running total before and after (cached input apart, as for the other providers)
function usage(base, total) {
  if (!base || !total) return;
  const d = (k) => Math.max(0, (total[k] || 0) - (base[k] || 0));
  const cacheRead = d("cachedInputTokens"), cacheWrite = d("cacheWriteInputTokens"), input = Math.max(0, d("inputTokens") - cacheRead - cacheWrite), output = d("outputTokens");
  const r = { type: "od_usage", provider: "codex", model: conf.model, usage: { input, output, cacheRead, cacheWrite, total: input + output + cacheRead + cacheWrite }, costUsd: null, models: {}, turns: 1, ms: 0 };
  out(r);
  record({ ...r, type: "turn_usage", timestamp: new Date().toISOString() });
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
      return reply(id, "get_state", { sessionId: V.sid, sessionFile: V.file, thinkingLevel: thinking, isStreaming: V.busy, model: { id: conf.model, provider: "codex", contextWindow: ctxWindow } });
    case "prompt": {
      if (V.busy && r.steer) { steer.add(job(r)); return reply(id, "prompt", { disposition: "steered" }); }
      if (V.busy) { queue.push(job(r)); return reply(id, "prompt", { disposition: "queued" }); }
      reply(id, "prompt", { disposition: "started" });
      runTurn(job(r));
      return;
    }
    case "get_messages": return reply(id, "get_messages", { messages });
    case "get_session_stats": return reply(id, "get_session_stats", { contextUsage: { tokens: lastTokens, contextWindow: ctxWindow } });
    case "set_thinking_level": thinking = String(r.level ?? thinking); return reply(id, "set_thinking_level", {});
    case "abort": {
      V.aborted = V.busy;
      queue.length = 0;
      steer.close();
      for (const [k, f] of waiting) { waiting.delete(k); f(undefined); }
      stopAll();
      if (cx) kill(cx.pid);
      return reply(id, "abort", {});
    }
    case "steer_off": return void steer.off(String(r.qid || ""), r.look === true).then((ok) => reply(id, "steer_off", { ok }));
    case "clear_queue": steer.close(); return reply(id, "clear_queue", {});
    case "aside": return void aside(id, r);
    case "compact": return reply(id, "compact", null, "Codex manages its own context (it compacts by itself).");
    default: return reply(id, r.type, null, "unsupported by the Codex adapter: " + r.type);
  }
}
function cleanup() { stopAll(); for (const a of asides) kill(a.pid); if (cx) kill(cx.pid); }
process.on("exit", cleanup);

V.loadOrCreate();
server.listen(0, "127.0.0.1", () => {
  V.port = server.address().port;
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (ln) => { let r; try { r = JSON.parse(ln); } catch { return; } onRequest(r); });
  rl.on("close", () => { cleanup(); process.exit(0); });
});
