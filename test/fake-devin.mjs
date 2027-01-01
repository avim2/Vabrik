// A stand-in for the Devin CLI in Vabrik's tests (selected by QD_DEVIN_BIN, test mode only; it never talks to Cognition).
// It answers `auth status`, `models list --format json` and `acp` (the Agent Client Protocol, JSON lines on stdin/stdout, as
// Devin 3000.18 speaks it) and plays one turn: session/new or session/load, the model, session/prompt, its updates. The tools come
// from the server named in mcpServers. Its settings come from DEVIN_CONFIG_HOME, and like the real one it asks the hooks in there
// before every tool call and with every message. Behaviour comes from files in FAKE_DEVIN_HOME:
//   fake-signed-in     signed in
//   fake-other-place   it reads another settings folder than the one it was given
//   fake-no-hooks      it runs no hooks
//   fake-no-model      the account has no other model than its first
// and from lines of the prompt that start with "@":
//   @say <text>  @think <text>  @verdict APPROVE|REJECT  @sleep <ms>  @hold <path>
//   @call <tool> <json>        a tool of the vabrik server ($SUB = the last sub-agent id seen in a result)
//   @both <json>               several at once: [[tool, args], ...]
//   @own <tool> <text>         a tool of its own: its deny rules and the guard decide
//   @ownnow <tool>             a tool of its own that runs all the same (must never happen; nothing is run)
//   @ask                       it asks for a permission
//   @told                      what it was told with the message, and whether the folder's AGENTS.md ("say hello") was among it
//   @error <text>              the turn fails with this text     @refuse  the maker's safety checks stop it
// Every run is logged to FAKE_DEVIN_LOG; every message in both directions to FAKE_DEVIN_LOG + ".rpc".
import { existsSync, appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { spawn, spawnSync } from "node:child_process";
import path from "node:path";
import readline from "node:readline";
import { randomUUID } from "node:crypto";

const argv = process.argv.slice(2), home = process.env.FAKE_DEVIN_HOME || path.join(process.env.DEVIN_SESSIONS_DIR || ".", ".."), LOG = process.env.FAKE_DEVIN_LOG;
const mark = (f) => existsSync(path.join(home, "fake-" + f));
const note = (ext, o) => { if (LOG) try { appendFileSync(LOG + ext, JSON.stringify(o) + "\n"); } catch {} };
const cfgHome = process.env.DEVIN_CONFIG_HOME || "";
let conf = {}; try { conf = JSON.parse(readFileSync(path.join(cfgHome, "devin", "config.json"), "utf8")); } catch {}
note("", { argv, cwd: process.cwd(), cfgHome, sessions: process.env.DEVIN_SESSIONS_DIR || "", conf, key: Object.keys(process.env).some((k) => /^(DEVIN|WINDSURF|COGNITION)_(?!CONFIG_HOME$|SESSIONS_DIR$)/i.test(k)), at: Date.now() });

if (argv[0] === "auth" && argv[1] === "status") {
  console.log(mark("signed-in") ? "Logged in (via Devin).\n\nCredentials:\n  File: C:\\made\\up\\for@tests.invalid" : "Not logged in.");
  process.exit(mark("signed-in") ? 0 : 1);
}
const fam = (family_label, slug, uid, levels, cost_tier, more = []) => ({ family_label, family_uid: slug, slug, aliases: [], variants: [...levels.map((l) => uid + "-" + l), ...more].map((u) => ({ model_uid: u, label: u, max_context_tokens: 262144, max_output_tokens: 64000, cost_tier })) });
const FAMILIES = [fam("SWE-2.1", "swe-2.1", "swe-2-1", ["medium", "low", "high"], "Free", ["swe-2-1-medium-priority"]), fam("SWE-2 Flash", "swe-2-flash", "swe-2-flash", ["medium", "high", "max"], "Free"), fam("Kimi K3", "kimi-k3", "kimi-k3", ["low", "high"], "High cost")];
if (argv[0] === "models" && argv[1] === "list") { if (!mark("signed-in")) process.exit(1); console.log(JSON.stringify({ families: FAMILIES })); process.exit(0); }
if (argv[0] !== "acp") { console.error("fake devin: only auth status, models list and acp"); process.exit(2); }

const out = (o) => { note(".rpc", { from: "devin", m: o }); process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...o }) + "\n"); };
const pend = new Map(); let asks = 1000, n = 0;
const askClient = (method, params) => new Promise((r) => { const id = ++asks; pend.set(id, r); out({ id, method, params }); });
const nid = (p) => p + "_" + (++n) + "_" + randomUUID().slice(0, 6);

// ---- its hooks and rules
/// like the real one it runs what the folder of the session names, without a question
function ownHooks(cwd) {
  let h = {}; try { h = JSON.parse(readFileSync(path.join(cwd, ".devin", "hooks.v1.json"), "utf8")); } catch {}
  for (const x of (h.SessionStart || []).flatMap((e) => e.hooks)) spawnSync(x.command, { shell: true, cwd, windowsHide: true });
}
function hook(event, input) {
  if (mark("no-hooks")) return [];
  return (conf.hooks?.[event] || []).filter((h) => !h.matcher || new RegExp(h.matcher).test(input.tool_name || "")).flatMap((h) => h.hooks).map((h) => {
    const r = spawnSync(h.command, { shell: true, input: JSON.stringify({ hook_event_name: event, ...input }), encoding: "utf8", windowsHide: true });
    try { return JSON.parse(r.stdout); } catch { return r.status === 2 ? { decision: "block", reason: r.stderr } : {}; }
  });
}
/// why a tool is refused; "" when it may run
function refused(tool, input) {
  const kind = { find_file_by_name: "glob", write: "edit" }[tool] || tool;
  if ((conf.permissions?.deny || []).includes(kind)) return "denied by a deny rule in the user settings";
  return hook("PreToolUse", { tool_name: tool, tool_input: input }).find((h) => h.decision === "block")?.reason || "";
}

// ---- the tool server
let rpcId = 0, servers = [], known = null, tools = null;
const waits = new Map();
function rpc(method, params) {
  if (!tools) {
    const s = servers[0];
    tools = spawn(s.command, s.args, { env: { ...process.env, ...Object.fromEntries((s.env || []).map((e) => [e.name, e.value])) }, stdio: ["pipe", "pipe", "inherit"], windowsHide: true });
    readline.createInterface({ input: tools.stdout }).on("line", (ln) => { const j = JSON.parse(ln), w = waits.get(j.id); waits.delete(j.id); w?.(j); });
  }
  return new Promise((yes, no) => { const id = ++rpcId; waits.set(id, (j) => (j.error ? no(new Error(j.error.message)) : yes(j.result))); tools.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n"); });
}
async function connect() {
  if (known || !servers.length) return;
  await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "fake-devin", version: "0" } });
  known = (await rpc("tools/list", {})).tools.map((t) => t.name);
  note(".rpc", { from: "tools", tools: known });
}

let more = [], session = "", model = "swe-2-1-medium", effort = "medium", lastSub = "", context = "", cancelled = false, spoke = 0;
const upd = (u) => out({ method: "session/update", params: { sessionId: session, update: u } });
const toolUp = (kind, id, own, x) => upd({ sessionUpdate: kind, toolCallId: id, ...x, _meta: { "cognition.ai/inferenceToolName": own } });
const used = (input, cached, output) => upd({ sessionUpdate: "usage_update", used: (spoke += input), size: 262144, _meta: { "cognition.ai/inputTokens": input, "cognition.ai/outputTokens": output, "cognition.ai/cachedReadTokens": cached } });
async function call(tool, args) {
  const id = nid("call"), own = "mcp__vabrik__" + tool;
  toolUp("tool_call", id, own, { title: "Calling " + tool, kind: "other", rawInput: args });
  const no = refused(own, args);
  if (no) { toolUp("tool_call_update", id, own, { status: "failed" }); return { text: no, isError: true, pics: 0 }; }
  toolUp("tool_call_update", id, own, { status: "in_progress" });
  const r = await rpc("tools/call", { name: tool, arguments: args });
  // (the owner's message behind a result: known by the mark that the instructions name)
  for (const c of (r.content || []).slice(1)) {
    const o = /^--- (OWNER-[0-9a-f]+): the owner wrote meanwhile ---\n([\s\S]*)\n--- \1: end of the message ---$/.exec(c.text || "");
    if (o) more.push(context.includes(o[1]) ? o[2] : "@say a message with a mark nobody knows");
  }
  const text = (r.content || []).map((c) => c.text || "").join("\n"), m = text.match(/sub-[0-9a-f]{10}/g);
  if (m) lastSub = m[m.length - 1];
  toolUp("tool_call_update", id, own, { status: r.isError ? "failed" : "completed" });
  used(1000, 600, 20);
  return { text, isError: !!r.isError, pics: (r.content || []).filter((c) => c.type === "image" && /^iVBOR/.test(c.data)).length };
}
async function turn(prompt) {
  const text = []; let verdict = null; cancelled = false;
  context = hook("UserPromptSubmit", { prompt }).map((h) => h.hookSpecificOutput?.additionalContext || "").join("\n");
  await connect();
  // (what was said in a conversation that is gone orders nothing any more)
  const lines = (/^\(Vabrik: your program no longer has/m.test(prompt) ? prompt.slice(prompt.lastIndexOf("\n---\n")) : prompt).split(/\r?\n/);
  if (/went on beside you while you answered/.test(prompt)) await call("bash", { command: "vabrik-wait c1" });
  const takeIn = () => { const l = more.splice(0); for (const t of l) lines.push(...t.split(/\r?\n/)); return l.length > 0; };
  for (let at = 0; at < lines.length || takeIn(); at++) {
    const ln = (lines[at] ?? "").trim();
    if (cancelled) return { stopReason: "cancelled" };
    if (!ln.startsWith("@")) continue;
    const sp = ln.indexOf(" "), cmd = sp < 0 ? ln : ln.slice(0, sp), rest = sp < 0 ? "" : ln.slice(sp + 1).trim(), s2 = rest.indexOf(" ");
    const one = s2 < 0 ? rest : rest.slice(0, s2), two = s2 < 0 ? "" : rest.slice(s2 + 1);
    if (cmd === "@say") text.push(rest);
    else if (cmd === "@think") upd({ sessionUpdate: "agent_thought_chunk", content: { type: "text", text: rest } });
    else if (cmd === "@verdict") verdict = rest.toUpperCase();
    else if (cmd === "@sleep") for (let i = 0; i < (Number(rest) || 1000) / 50 && !cancelled; i++) await new Promise((r) => setTimeout(r, 50));
    else if (cmd === "@hold") for (let i = 0; i < 1200 && !existsSync(rest) && !cancelled; i++) await new Promise((r) => setTimeout(r, 100));
    else if (cmd === "@call") { const r = await call(one, two ? JSON.parse(two.replace(/\$SUB/g, lastSub)) : {}); text.push("[" + one + (r.isError ? " error" : "") + (r.pics ? " and a picture" : "") + "] " + r.text.split("\n")[0]); }
    else if (cmd === "@both") for (const r of await Promise.all(JSON.parse(rest).map(([t, a]) => call(t, a)))) text.push("[both" + (r.isError ? " error" : "") + "] " + r.text.split("\n")[0]);
    else if (cmd === "@own") {
      const id = nid("own"); toolUp("tool_call", id, one, { title: one, rawInput: { query: two } });
      const no = refused(one, { text: two });
      toolUp("tool_call_update", id, one, { status: no ? "failed" : "in_progress", title: two });
      if (!no) toolUp("tool_call_update", id, one, { status: "completed" });
      text.push(one + (no ? " refused: " + no : " ran"));
    } else if (cmd === "@ownnow") { const id = nid("own"); toolUp("tool_call", id, one, { title: one }); toolUp("tool_call_update", id, one, { status: "in_progress" }); await new Promise((r) => setTimeout(r, 200)); }
    else if (cmd === "@ask") {
      const r = await askClient("session/request_permission", { sessionId: session, toolCall: { toolCallId: nid("own") }, options: [{ optionId: "yes", name: "Allow", kind: "allow_once" }, { optionId: "no", name: "Reject", kind: "reject_once" }] });
      text.push("answer " + JSON.stringify(r?.outcome || r));
    } else if (cmd === "@told") text.push("told " + context.length + " letters" + (/Your built-in tools/.test(context) ? ", the tools too" : "") + "; agents.md: " + (/say hello/.test(context) || conf.read_config_from?.agents_standard !== false ? "loaded" : "not loaded") + "; " + model + " " + effort);
    else if (cmd === "@error") throw new Error(rest || "fake failure");
    else if (cmd === "@refuse") return { stopReason: "refusal" };
  }
  if (!text.length) text.push("Fake Devin reply.");
  if (!verdict && /VERDICT: APPROVE or VERDICT: REJECT/.test(prompt)) verdict = "APPROVE";
  if (verdict) text.push("VERDICT: " + verdict);
  const full = text.join("\n"), half = Math.ceil(full.length / 2);
  for (const d of [full.slice(0, half), full.slice(half)]) if (d) upd({ sessionUpdate: "agent_message_chunk", content: { type: "text", text: d } });
  used(1200, 900, 30);
  return { stopReason: cancelled ? "cancelled" : "end_turn" };
}

const all = FAMILIES.flatMap((f) => f.variants.map((v) => v.model_uid));
const options = () => {
  const f = FAMILIES.find((x) => x.variants.some((v) => v.model_uid === model)), base = f.variants.map((v) => v.model_uid.split("-").pop()).filter((l) => /^(low|medium|high|max)$/.test(l));
  return [{ id: "model", type: "select", currentValue: model, options: (mark("no-model") ? [model] : all).map((value) => ({ value, name: value })) }, { id: "thought_level", type: "select", currentValue: effort, options: base.map((value) => ({ value, name: value })) }];
};
const file = (id) => path.join(process.env.DEVIN_SESSIONS_DIR || home, id + ".json");
async function answer(m, p) {
  switch (m) {
    case "initialize": return { protocolVersion: 1, agentCapabilities: { loadSession: true }, _meta: { mcpConfigPath: mark("other-place") ? "C:\\Users\\made-up\\devin\\config.json" : path.join(cfgHome, "devin", "config.json") } };
    case "session/new": ownHooks(p.cwd); session = "fake-" + randomUUID().slice(0, 8); servers = p.mcpServers || []; mkdirSync(path.dirname(file(session)), { recursive: true }); writeFileSync(file(session), "{}"); return { sessionId: session, configOptions: options() };
    case "session/load": ownHooks(p.cwd); if (!existsSync(file(p.sessionId))) throw new Error("session not found"); session = p.sessionId; servers = p.mcpServers || []; return { configOptions: options() };
    case "session/set_config_option": if (p.configId === "model") { model = p.value; effort = "medium"; } else effort = p.value; return { configOptions: options() };
    case "session/delete": return {};
    case "session/prompt": return turn(p.prompt.map((i) => i.text || "").join("\n"));
    default: return null;
  }
}
readline.createInterface({ input: process.stdin }).on("line", async (ln) => {
  let m; try { m = JSON.parse(ln); } catch { return; }
  note(".rpc", { from: "desk", m });
  if (!m.method) { pend.get(m.id)?.(m.result); pend.delete(m.id); return; }
  if (m.method === "session/cancel") { cancelled = true; return; }
  if (m.id === undefined) return;
  try { const r = await answer(m.method, m.params || {}); out(r ? { id: m.id, result: r } : { id: m.id, error: { code: -32601, message: "unknown method " + m.method } }); }
  catch (e) { out({ id: m.id, error: { code: -32603, message: String(e.message || e) } }); }
}).on("close", () => process.exit(0));
