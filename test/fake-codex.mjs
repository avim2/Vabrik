// A stand-in for the Codex CLI in Vabrik's tests (selected by QD_CODEX_BIN, test mode only; it never talks to OpenAI).
// It answers `--version`, `login status` and `app-server` (JSON lines on stdin/stdout, as codex 0.180 speaks them) and plays
// one turn: thread/start or thread/resume, turn/start, items, token usage, turn/completed. The tools come from the server
// named in -c mcp_servers.vabrik, the way the real CLI reaches them. Behaviour comes from files in CODEX_HOME:
//   fake-signed-in     a ChatGPT sign-in      fake-api-key       an API key instead
//   fake-shell-on      its shell stays on whatever the settings say
//   fake-no-shell-flag a version that no longer lists the shell switch
//   fake-lost          it no longer has any conversation
//   fake-loose         it takes "on-request" instead of the approval setting it was given
// and from lines of the prompt that start with "@":
//   @say <text>  @think <text>  @verdict APPROVE|REJECT  @sleep <ms>  @hold <path>
//   @call <tool> <json>        a tool of the vabrik server ($SUB = the last sub-agent id seen in a result)
//   @both <json>               several at once: [[tool, args], ...]
//   @patch <path> <text>       its own patch tool: asks, and writes the file only when it is accepted
//   @patchnow <path> <text>    its own patch tool, without asking (must never happen)
//   @shell <cmd>               its own shell, without asking (must never happen; nothing is run)
//   @shellask <cmd>            its own shell, asking first
//   @model <part> <order>      the order only when this model's name has that part in it
//   @search <query>            its web search   @agents  whether it would load the folder's AGENTS.md
//   @error <kind> <text>       the turn fails with this codexErrorInfo
// With an output schema for the turn it is the page finder (extensions\web-find.mjs): it plays <CODEX_HOME>\fake-find.json,
// { opened: [url], pages: [url], answer } or { error }, asks to run a command as well, and writes what it got to fake-find.log.
// Every run is logged to FAKE_CODEX_LOG; every message in both directions to FAKE_CODEX_LOG + ".rpc".
import { existsSync, appendFileSync, writeFileSync, readFileSync } from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { randomUUID } from "node:crypto";

const argv = process.argv.slice(2), home = process.env.CODEX_HOME || "", LOG = process.env.FAKE_CODEX_LOG;
const mark = (f) => !!home && existsSync(path.join(home, "fake-" + f));
const note = (ext, o) => { if (LOG) try { appendFileSync(LOG + ext, JSON.stringify(o) + "\n"); } catch {} };
note("", { argv, cwd: process.cwd(), home, apiKey: Object.keys(process.env).some((k) => /^OPENAI|^CODEX_(?!HOME$)/i.test(k)), at: Date.now() });

if (argv.includes("--version")) { console.log("codex-cli 0.180.0"); process.exit(0); }
if (argv[0] === "login" && argv[1] === "status") {
  if (mark("api-key")) { console.error("API key configured - sk-fake***test"); process.exit(0); }
  console.error(mark("signed-in") ? "Logged in using ChatGPT" : "Not logged in");
  process.exit(mark("signed-in") ? 0 : 1);
}
if (!argv.includes("app-server")) { console.error("fake codex: only --version, login status and app-server"); process.exit(2); }

// (since 0.175 the real one takes a fixed list of names after -c and ends at any other; these are the ones of that list that Vabrik uses)
const TAKES = new Set(("approval_policy sandbox_mode allow_login_shell agents.enabled skills.include_instructions skills.bundled.enabled tools.experimental_request_user_input.enabled " +
  "analytics.enabled feedback.enabled check_for_update_on_startup history.persistence web_search project_doc_max_bytes projects mcp_servers.vabrik").split(" ")
  .concat(("shell_tool unified_exec shell_snapshot view_image image_generation multi_agent multi_agent_v2 apps plugins remote_plugin plugin_sharing tool_suggest skill_mcp_dependency_install hooks " +
  "in_app_local_automation browser_use browser_use_full_cdp_access browser_use_external computer_use goals memories external_agent_memory_import workspace_dependencies request_permissions_tool " +
  "sleep_tool artifact deferred_executor in_app_browser").split(" ").map((f) => "features." + f)));
argv.forEach((a, i) => { const k = a === "-c" ? argv[i + 1].split("=")[0] : ""; if (k && !TAKES.has(k)) { console.error("Error: unknown configuration field `" + k + "` for -c/--config. Use a dedicated flag or set the key in config.toml."); process.exit(1); } });
// (as the real one does since some version before 0.170: said per conversation it is still taken)
if (argv.some((a) => /^approval_policy="?untrusted/.test(a))) { console.error('Error: approval_policy = "untrusted" is no longer supported; remove this setting'); process.exit(1); }

const conf = {};
argv.forEach((a, i) => { if (a === "-c") { const s = argv[i + 1], k = s.indexOf("="); conf[s.slice(0, k)] = s.slice(k + 1); } });
const out = (o) => { note(".rpc", { from: "codex", m: o }); process.stdout.write(JSON.stringify(o) + "\n"); };
const pend = new Map(); let asks = 1000, n = 0;
const askClient = (method, params) => new Promise((r) => { const id = ++asks; pend.set(id, r); out({ id, method, params }); });
const nid = (p) => p + "_" + (++n) + "_" + randomUUID().slice(0, 6);
const now = () => Date.now();

// ---- the tool server
let rpcId = 0, mcp = null;
async function rpc(method, params) {
  if (!mcp) {
    const v = conf["mcp_servers.vabrik"] || "", url = /url="([^"]+)"/.exec(v)?.[1], env = /bearer_token_env_var="([^"]+)"/.exec(v)?.[1];
    mcp = { url, headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream", Authorization: "Bearer " + process.env[env] } };
    await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "fake-codex", version: "0" } });
    note(".rpc", { from: "tools", tools: (await rpc("tools/list", {})).tools.map((t) => t.name) });
  }
  const r = await fetch(mcp.url, { method: "POST", headers: mcp.headers, body: JSON.stringify({ jsonrpc: "2.0", id: ++rpcId, method, params }) });
  const j = await r.json();
  if (j.error) throw new Error(j.error.message);
  return j.result;
}

let thread = null, turnId = "", steers = [], busy = false, lastSub = "", more = [];
const total = { totalTokens: 0, inputTokens: 0, cachedInputTokens: 0, cacheWriteInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 };
const say = (method, params) => out({ method, params: { threadId: thread, turnId, ...params } });
const start = (item) => say("item/started", { item, startedAtMs: now() });
const done = (item) => say("item/completed", { item, completedAtMs: now() });
function used(input, cached, output) {
  const last = { totalTokens: input + output, inputTokens: input, cachedInputTokens: cached, cacheWriteInputTokens: 0, outputTokens: output, reasoningOutputTokens: 0 };
  for (const k of Object.keys(total)) total[k] += last[k];
  say("thread/tokenUsage/updated", { tokenUsage: { total: { ...total }, last, modelContextWindow: 258400 } });
}
async function call(tool, args) {
  const item = { type: "mcpToolCall", id: nid("call"), server: "vabrik", environmentId: null, tool, status: "inProgress", arguments: args, appContext: null, mcpAppUi: null, pluginId: null, readOnlyHint: null, result: null, error: null, durationMs: null };
  start(item);
  const r = await rpc("tools/call", { name: tool, arguments: args });
  const text = (r.content || []).map((c) => c.text || "").join("\n"), m = text.match(/sub-[0-9a-f]{10}/g);
  if (m) lastSub = m[m.length - 1];
  done({ ...item, status: r.isError ? "failed" : "completed", result: { content: r.content, structuredContent: null, _meta: null } });
  used(1000, 600, 20);
  return { text, isError: !!r.isError, pics: (r.content || []).filter((c) => c.type === "image" && /^iVBOR/.test(c.data)).length };
}
const turnObj = (status, error) => ({ id: turnId, items: [], status, error: error || null, startedAt: null, completedAt: null, durationMs: null });
async function findPages(q, start) {
  const f = JSON.parse(readFileSync(path.join(home, "fake-find.json"), "utf8"));
  const shell = await askClient("item/commandExecution/requestApproval", { threadId: thread, turnId, itemId: nid("sh"), startedAtMs: now(), command: "dir" });
  appendFileSync(path.join(home, "fake-find.log"), JSON.stringify({ q, argv, cwd: process.cwd(), shell, start, env: Object.keys(process.env).filter((k) => /^(OPENAI|OD_)|^CODEX_(?!HOME$)/i.test(k)) }) + "\n");
  if (f.error) return out({ method: "turn/completed", params: { threadId: thread, turn: turnObj("failed", { message: f.error, codexErrorInfo: "usageLimitExceeded" }) } });
  done({ type: "webSearch", id: nid("ws"), query: "a search of Codex's", action: { type: "search", query: "a search of Codex's", queries: null } });
  for (const url of f.opened || []) done({ type: "webSearch", id: nid("ws"), query: "", action: { type: "openPage", url } });
  done({ type: "agentMessage", id: nid("msg"), text: JSON.stringify({ answer: f.answer, pages: f.pages }), phase: "final_answer" });
  out({ method: "turn/completed", params: { threadId: thread, turn: turnObj("completed") } });
}
let begun = null, model = "";
async function turn(prompt) {
  // (what was said in a conversation that is gone orders nothing any more)
  const text = [], lines = (/^\(Vabrik: your program no longer has/m.test(prompt) ? prompt.slice(prompt.lastIndexOf("\n---\n")) : prompt).split(/\r?\n/); let verdict = null;
  // (what was steered in: Vabrik's own hint is no order)
  const takeIn = () => { const l = more.splice(0); for (const t of l) lines.push(...t.split(/\r?\n/)); return l.length > 0; };
  for (let at = 0; at < lines.length || takeIn(); at++) {
    takeIn();
    let ln = (lines[at] ?? "").trim();
    if (!ln.startsWith("@")) continue;
    // (@model <part of a name> <order>: only that model does it, as with the stand-in for Claude)
    const only = /^@model (\S+) (.*)$/.exec(ln);
    if (only) { if (!model.includes(only[1])) continue; ln = only[2]; }
    const sp = ln.indexOf(" "), cmd = sp < 0 ? ln : ln.slice(0, sp), rest = sp < 0 ? "" : ln.slice(sp + 1).trim(), s2 = rest.indexOf(" ");
    const one = s2 < 0 ? rest : rest.slice(0, s2), two = s2 < 0 ? "" : rest.slice(s2 + 1);
    if (cmd === "@say") text.push(rest);
    else if (cmd === "@think") {
      const id = nid("rs"); start({ type: "reasoning", id, summary: [], content: [] });
      say("item/reasoning/summaryTextDelta", { itemId: id, delta: rest, summaryIndex: 0 });
      done({ type: "reasoning", id, summary: [rest], content: [] });
    } else if (cmd === "@verdict") verdict = rest.toUpperCase();
    else if (cmd === "@sleep") await new Promise((r) => setTimeout(r, Number(rest) || 1000));
    else if (cmd === "@hold") for (let i = 0; i < 1200 && !existsSync(rest); i++) await new Promise((r) => setTimeout(r, 100));
    else if (cmd === "@call") { const r = await call(one, two ? JSON.parse(two.replace(/\$SUB/g, lastSub)) : {}); text.push("[" + one + (r.isError ? " error" : "") + (r.pics ? " and a picture" : "") + "] " + r.text.split("\n")[0]); }
    else if (cmd === "@both") for (const r of await Promise.all(JSON.parse(rest).map(([t, a]) => call(t, a)))) text.push("[both" + (r.isError ? " error" : "") + "] " + r.text.split("\n")[0]);
    else if (cmd === "@patch" || cmd === "@patchnow") {
      const p = path.resolve(process.cwd(), one), item = { type: "fileChange", id: nid("patch"), changes: [{ path: p, kind: { type: "add" }, diff: two }], status: "inProgress" };
      start(item);
      const r = cmd === "@patch" ? await askClient("item/fileChange/requestApproval", { threadId: thread, turnId, itemId: item.id, startedAtMs: now(), reason: null, grantRoot: null }) : { decision: "accept" };
      const ok = r?.decision === "accept" || r?.decision === "acceptForSession";
      if (cmd === "@patch" && ok) writeFileSync(p, two);
      await new Promise((r2) => setTimeout(r2, 200));
      done({ ...item, status: ok ? "completed" : "declined" });
      text.push("patch " + (ok ? "applied" : "declined") + (steers.length ? ", told: " + steers.join(" ").slice(0, 60) : ""));
    } else if (cmd === "@shell") start({ type: "commandExecution", id: nid("sh"), pluginId: null, scriptPath: null, command: rest, cwd: process.cwd(), processId: null, source: "agent", status: "inProgress", commandActions: [], aggregatedOutput: null, exitCode: null, durationMs: null });
    else if (cmd === "@shellask") {
      const r = await askClient("item/commandExecution/requestApproval", { threadId: thread, turnId, itemId: nid("sh"), startedAtMs: now(), command: rest });
      text.push("shell " + JSON.stringify(r));
    } else if (cmd === "@search") {
      const item = { type: "webSearch", id: nid("ws"), query: rest, action: null, status: "completed" };
      start(item); done(item); text.push("searched");
    } else if (cmd === "@agents") text.push("agents.md: " + (Number(conf.project_doc_max_bytes) > 0 && existsSync(path.join(process.cwd(), "AGENTS.md")) ? "loaded" : "not loaded") + "; web " + conf.web_search);
    else if (cmd === "@error") {
      used(200, 0, 0);
      const error = { message: two || "fake failure", codexErrorInfo: one, additionalDetails: null };
      say("error", { error, willRetry: false });
      return out({ method: "turn/completed", params: { threadId: thread, turn: turnObj("failed", error) } });
    }
  }
  // (a plan it is asked about before anything is built: second.rs)
  if (/^Read this plan before anything of it is built/m.test(prompt)) {
    if (prompt.includes("SLOWPLAN")) await new Promise((r) => setTimeout(r, 9000));
    text.push(prompt.includes("LEAKY") ? "I looked at the folder.\n\n1. **HOLE:** Nobody waters it. Add a piece for that.\n\n2. HOLE: Two pieces change the same file.\nDo them one after the other."
      : prompt.includes("VAGUE") ? "Looks fine to me." : prompt.includes("TURNDOWN") ? "DECLINED: the fake model will not do this (test)." : "NO HOLES");
  }
  // (the finished thing that it is asked to try out: played.rs)
  if (/^You are the first person to use what a team just made/m.test(prompt)) {
    if (prompt.includes("SLOWTRY")) await new Promise((r) => setTimeout(r, 9000));
    text.push(prompt.includes("TRIPPY") ? "I opened it.\n\n1. **TRIP:** Pressed Start twice, and two games ran at once.\n\n2. TRIP: The score is cut off at the width of a phone." + (prompt.includes("WANT:") ? "\n\n**WANT:** A cat that comes by and wants a fish.\nWANT: A letter in a bottle after ten frogs." : "")
      : prompt.includes("VAGUE") ? "I could not open it: there is no browser here." : prompt.includes("TURNDOWN") ? "DECLINED: the fake model will not do this (test)." : "NOTHING IN THE WAY. I played two rounds.");
  }
  if (!text.length) text.push("Fake Codex reply.");
  if (!verdict && /VERDICT: APPROVE or VERDICT: REJECT/.test(prompt)) verdict = "APPROVE";
  if (verdict) text.push("VERDICT: " + verdict);
  const id = nid("msg"), full = text.join("\n"), half = Math.ceil(full.length / 2), item = (t) => ({ type: "agentMessage", id, text: t, phase: "final_answer", memoryCitation: null, moderation: null, delivery: null, questions: null, fileEnvironment: null });
  start(item(""));
  for (const d of [full.slice(0, half), full.slice(half)]) if (d) say("item/agentMessage/delta", { itemId: id, delta: d });
  done(item(full));
  used(1200, 900, 30);
  out({ method: "turn/completed", params: { threadId: thread, turn: turnObj("completed") } });
}

const threadObj = (cwd) => ({ id: thread, sessionId: thread, projectId: null, preview: "", ephemeral: false, modelProvider: "openai", createdAt: 1, updatedAt: 1, status: { type: "idle" }, cwd, cliVersion: "0.180.0", source: "appServer", turns: [], path: null, forkedFromId: null, parentThreadId: null, name: null, gitInfo: null, agentNickname: null, agentRole: null });
function answer(m, p) {
  switch (m) {
    case "initialize": return { userAgent: "fake", codexHome: home, platformFamily: "windows", platformOs: "windows" };
    case "account/read": return { requiresOpenaiAuth: true, account: mark("api-key") ? { type: "apiKey" } : mark("signed-in") ? { type: "chatgpt", email: readFileSync(path.join(home, "fake-signed-in"), "utf8").trim().match(/^\S+@\S+$/)?.[0] ?? null, planType: "plus" } : null };
    case "account/rateLimits/read": return { rateLimits: { primary: { usedPercent: 12, windowDurationMins: 300, resetsAt: Math.floor(Date.now() / 1000) + 3600 }, secondary: { usedPercent: 34, windowDurationMins: 10080, resetsAt: Math.floor(Date.now() / 1000) + 4 * 86400 } } };
    case "model/list": { const f = path.join(home, "fake-models.json"); return { data: existsSync(f) ? JSON.parse(readFileSync(f, "utf8")) : [], nextCursor: null }; }
    case "experimentalFeature/list": {
      const on = { shell_tool: true, unified_exec: true, view_image: true, multi_agent: true, plugins: true, hooks: true, code_mode_host: true, fast_mode: true };
      for (const [k, v] of Object.entries(conf)) if (k.startsWith("features.") && k.slice(9) in on) on[k.slice(9)] = v === "true";
      on.unified_exec = true; // (0.180 says so whatever it was told)
      if (mark("shell-on")) on.shell_tool = true;
      if (mark("no-shell-flag")) delete on.shell_tool;
      // (two pages, as a long list comes)
      const all = Object.entries(on).map(([name, enabled]) => ({ name, stage: "stable", displayName: null, description: null, announcement: null, enabled, defaultEnabled: true }));
      return p.cursor ? { data: all.slice(3), nextCursor: null } : { data: all.slice(0, 3), nextCursor: "3" };
    }
    case "thread/start": case "thread/resume": {
      begun = p; model = p.model || "";
      thread = m === "thread/resume" ? p.threadId : randomUUID();
      const f = path.join(p.cwd, "AGENTS.md");
      return { thread: threadObj(p.cwd), model: p.model, modelProvider: "openai", serviceTier: null, disabledPluginIds: [], cwd: p.cwd, instructionSources: Number(conf.project_doc_max_bytes) > 0 && existsSync(f) ? [f] : [],
        approvalPolicy: mark("loose") ? "on-request" : p.approvalPolicy, approvalsReviewer: "user", sandbox: { type: "readOnly", networkAccess: false }, reasoningEffort: null };
    }
    case "turn/start": turnId = randomUUID(); steers = []; more = []; return { turn: turnObj("inProgress") };
    case "turn/steer": {
      if (!busy || p.expectedTurnId !== turnId) return null;
      const t = p.input.map((i) => i.text || "").join(" "), item = { type: "userMessage", id: nid("user"), content: p.input };
      steers.push(t);
      if (!t.startsWith("(Vabrik:")) more.push(t);
      start(item); done(item);
      return { turnId };
    }
    default: return null;
  }
}
readline.createInterface({ input: process.stdin }).on("line", (ln) => {
  let m; try { m = JSON.parse(ln); } catch { return; }
  note(".rpc", { from: "desk", m });
  if (!m.method) { pend.get(m.id)?.(m.result); pend.delete(m.id); return; }
  if (m.id === undefined) return;
  if (m.method === "thread/resume" && mark("lost")) return out({ id: m.id, error: { code: -32600, message: "no rollout found for thread id " + m.params?.threadId } });
  const r = answer(m.method, m.params || {});
  out(r ? { id: m.id, result: r } : { id: m.id, error: { code: -32601, message: "unknown method " + m.method } });
  if (m.method === "turn/start" && !busy) { busy = true; (m.params.outputSchema ? (q) => findPages(q, begun) : turn)(m.params.input.map((i) => i.text || "").join("\n")).catch((e) => { console.error("fake codex: " + e); process.exit(1); }).finally(() => { busy = false; }); }
}).on("close", () => process.exit(0));
