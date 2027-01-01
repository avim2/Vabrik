// A stand-in for the Antigravity CLI (`agy`) in Vabrik's tests (selected by QD_AGY_BIN; test mode only; it never talks
// to Google). It answers `login --status` (signed in only when <FAKE_AGY_HOME>\signed-in exists; exit 0/1, like the real
// one), `models`, `usage --json`, and with -p plays one turn the way the real CLI does: before every tool call it runs the
// PreToolUse hooks of <cwd>\.agents\hooks.json (as the real CLI does; no hooks file = no gate) and obeys their decision
// (including "overwrite" of the call's arguments), then prints the JSON envelope (--output-format json).
// Behaviour comes from lines of the prompt that start with "@" (a prompt that names a brief file is read through the gate
// first, as a model would):
//   @say <text>                 reply text
//   @read <path>                read_file
//   @write <path> <text>        write_to_file (CodeContent)
//   @edit <path> <old>|<new>    replace_file_content (ReplacementChunks)
//   @bash <command>             run_command (the command runs only if the gate allows it)
//   @runtests                   run_command "od-run-tests"
//   @tool <name> <json>         any other tool
//   @mcp <tool> <json>          call an MCP tool (as the real CLI does: the gate hook first, tool name
//                               mcp_<plugin>_<server>_<tool>), from the servers of workspace plugins found by walking up from
//                               the working folder (.agents\plugins\<p>\mcp_config.json) and of the fake's global
//                               configuration (<FAKE_AGY_HOME>\config\mcp_config.json, written only by `mcp add`)
//   @mcp-list                   say which MCP tools are visible
// With --output-format stream-json it is the page finder (extensions\web-find.mjs): it plays <FAKE_AGY_HOME>\fake-find.json,
// { sites: [{ title, url }], pages: [url], answer } or { error }, tries to read a page and a file as well, and writes what it
// got and what the gate said to fake-find.log.
// Relative paths resolve against the first --add-dir folder when one is given (the role's project folder), else the cwd.
// A prompt with no "@" line that asks to "read the file <path>" (the gate canary) reads it through the gate. With
// FAKE_AGY_NOHOOK=1 the fake ignores the hooks (a CLI that did not load the gate: the canary must fail). Every run is logged
// to FAKE_AGY_LOG (argv, cwd, whether a GEMINI_/GOOGLE_ variable was in the environment).
import { readFileSync, writeFileSync, existsSync, appendFileSync, mkdirSync, readdirSync } from "node:fs";
import { spawnSync, execSync } from "node:child_process";
import path from "node:path";
import { randomUUID } from "node:crypto";

const argv = process.argv.slice(2);
const flag = (f) => { const i = argv.indexOf(f); return i >= 0 ? argv[i + 1] : undefined; };
const home = process.env.FAKE_AGY_HOME || "";
const signedIn = !!home && existsSync(path.join(home, "signed-in"));
if (process.env.FAKE_AGY_LOG) {
  try { appendFileSync(process.env.FAKE_AGY_LOG, JSON.stringify({ argv, cwd: process.cwd(), envKey: Object.keys(process.env).some((k) => /^(GEMINI|GOOGLE_)/i.test(k)), at: Date.now() }) + "\n"); } catch {}
}
if (argv[0] === "login" && argv[1] === "--status") {
  const who = signedIn ? readFileSync(path.join(home, "signed-in"), "utf8").trim() : "";
  console.log(signedIn ? `Signed in as ${who.includes("@") ? who : "test-account"} (fake).` : "Not signed in. Run agy login.");
  process.exit(signedIn ? 0 : 1);
}
if (argv[0] === "models") { const f = path.join(home || ".", "fake-models.txt"); console.log(existsSync(f) ? readFileSync(f, "utf8") : ["high", "xhigh", "medium", "low"].map((l) => "gemini-4-neon-" + l + "\tGemini Neon (" + l + ")").join("\n")); process.exit(0); }
if (argv[0] === "usage") { 
  const b = (window, left, time) => ({ id: window, name: "Limit Remaining", window, remaining_fraction: left, ...(time ? { reset_time: time } : {}) });
  console.log(JSON.stringify({ status: "SUCCESS", response: "fake usage", command: { name: "usage", data: { groups: [
    { name: "Gemini Models", buckets: [b("weekly", 0.75, new Date(Date.now() + 2 * 86400000).toISOString()), b("5h", 1)] }, { name: "Other models", buckets: [b("weekly", 1)] }] } } }));
  process.exit(0);
}
if (argv[0] === "--help" || argv[0] === "help") { console.log("fake agy (Vabrik tests)"); process.exit(0); }
// `agy mcp add <name> <url>`: the real CLI writes its GLOBAL configuration; the fake writes <FAKE_AGY_HOME>\config\mcp_config.json
const globalMcp = home ? path.join(home, "config", "mcp_config.json") : "";
if (argv[0] === "mcp" && argv[1] === "add") {
  let g = {}; try { g = JSON.parse(readFileSync(globalMcp, "utf8")); } catch {}
  g.mcpServers = { ...(g.mcpServers || {}), [argv[2]]: { serverUrl: argv[3] } };
  mkdirSync(path.dirname(globalMcp), { recursive: true }); writeFileSync(globalMcp, JSON.stringify(g, null, 2)); process.exit(0);
}
const pi = argv.indexOf("-p");
if (pi < 0) { console.error("fake agy: only -p, login --status, models, usage"); process.exit(2); }
const prompt = argv[pi + 1] || "";
if (!signedIn) { console.error("Error: not signed in. Run `agy login` first."); process.exit(1); }
const conversation = flag("--resume") || randomUUID();

// ---- the hooks, as the real CLI runs them
function hooks() {
  if (process.env.FAKE_AGY_NOHOOK === "1") return [];
  try {
    const h = JSON.parse(readFileSync(path.join(process.cwd(), ".agents", "hooks.json"), "utf8"));
    const list = [];
    for (const v of Object.values(h)) for (const e of v?.PreToolUse || []) for (const x of e.hooks || []) if (x.type === "command") list.push(x);
    return list;
  } catch { return []; }
}
const heard = [];
function gate(name, args) {
  let a = { ...args };
  for (const h of hooks()) {
    const r = spawnSync(h.command, { shell: true, input: JSON.stringify({ toolCall: { name, args: a }, cwd: process.cwd() }), encoding: "utf8", timeout: (h.timeout || 60) * 1000, windowsHide: true });
    let d; try { d = JSON.parse(String(r.stdout || "").trim()); } catch { d = null; }
    if (!d) continue; // (the real CLI fails OPEN when a hook gives no answer; Vabrik's gate always answers)
    // (the owner wrote meanwhile: heard, and the step done again)
    const o = d.decision === "deny" && /The owner's message:\n\n([\s\S]*)\n\nTake it into account/.exec(d.reason || "");
    if (o) { heard.push(o[1]); return gate(name, args); }
    if (d.decision === "deny") return { allow: false, reason: d.reason || "denied" };
    if (d.overwrite && typeof d.overwrite === "object") a = { ...a, ...d.overwrite };
  }
  return { allow: true, args: a };
}

if (flag("--output-format") === "stream-json") {
  const f = JSON.parse(readFileSync(path.join(home, "fake-find.json"), "utf8")), ev = (o) => console.log(JSON.stringify(o)), step = (o) => ev({ event: "step_update", step_update: o });
  const query = "a search of Gemini's", tried = Object.fromEntries([["search_web", { query }], ["read_url_content", { Url: "https://example.org/" }], ["view_file", { AbsolutePath: path.join(process.cwd(), "x.txt") }], ["run_command", { CommandLine: "dir" }]].map(([n, a]) => [n, gate(n, a).allow]));
  appendFileSync(path.join(home, "fake-find.log"), JSON.stringify({ q: prompt, argv, cwd: process.cwd(), tried, env: Object.keys(process.env).filter((k) => /^(GEMINI|GOOGLE|OD_)/i.test(k)) }) + "\n");
  if (f.error) { ev({ event: "result", result: { status: "ERROR", error: f.error } }); process.exit(1); }
  step({ step_index: 1, state: "ACTIVE", step_type: "tool", tool_name: "search_web", tool_info: { parameters: { query } } });
  if (tried.search_web) {
    const result = "The search for \"x\" returned the following summary:\nSome words[1].\n\nSources:\n" + f.sites.map((s, i) => "[" + (i + 1) + "] [" + s.title + "](" + s.url + ")").join("\n");
    try { for (const e of Object.values(JSON.parse(readFileSync(path.join(process.cwd(), ".agents", "hooks.json"), "utf8"))).flatMap((v) => v.PostToolUse || [])) for (const x of e.hooks) spawnSync(x.command, { shell: true, input: JSON.stringify({ hookEventName: "PostToolUse", toolCall: { name: "search_web", args: { query } }, result }), encoding: "utf8", windowsHide: true }); } catch {}
  }
  step({ step_index: 1, state: "DONE", step_type: "tool", tool_name: "search_web", tool_info: { parameters: { query } } });
  const t = JSON.stringify({ answer: f.answer, pages: f.pages }), cut = Math.ceil(t.length / 2);
  for (const d of ["Here it is: ", t.slice(0, cut), t.slice(cut)]) step({ step_index: 2, state: "ACTIVE", step_type: "agent_response", text_delta: d });
  // (the real one goes on and says it all again)
  await new Promise((y) => setTimeout(y, 20000));
  process.exit(0);
}

const said = [];
let tools = 0;
const BASE = flag("--add-dir") ? path.resolve(flag("--add-dir")) : process.cwd();
function readTool(p) {
  tools++;
  const abs = path.resolve(BASE, p);
  const g = gate("read_file", { AbsolutePath: abs });
  if (!g.allow) return "read refused: " + g.reason;
  try { return readFileSync(g.args.AbsolutePath, "utf8"); } catch (e) { return "read failed: " + e.message; }
}
// ---- MCP servers: workspace plugins (walking up from the cwd) and the fake's global configuration
function mcpServers() {
  const out = {};
  const add = (ns, file) => { try { const c = JSON.parse(readFileSync(file, "utf8")); for (const [k, v] of Object.entries(c.mcpServers || {})) out[ns ? ns + "_" + k : k] = v; } catch {} };
  if (globalMcp) add("", globalMcp);
  let d = process.cwd();
  for (let i = 0; i < 40; i++) {
    const pd = path.join(d, ".agents", "plugins");
    try { for (const p of readdirSync(pd)) if (existsSync(path.join(pd, p, "plugin.json"))) add(p, path.join(pd, p, "mcp_config.json")); } catch {}
    if (existsSync(path.join(d, ".git"))) break;
    const up = path.dirname(d); if (up === d) break; d = up;
  }
  return out;
}
async function rpc(srv, method, params) {
  const url = srv.serverUrl || srv.url;
  const r = await fetch(url, { method: "POST", headers: { "Content-Type": "application/json", ...(srv.headers || {}) }, body: JSON.stringify({ jsonrpc: "2.0", id: Math.floor(Math.random() * 1e9), method, params }) });
  if (!r.ok) throw new Error("HTTP " + r.status);
  const j = await r.json();
  if (j.error) throw new Error(j.error.message);
  return j.result;
}
async function mcpFind(tool) {
  for (const [ns, srv] of Object.entries(mcpServers())) {
    try { await rpc(srv, "initialize", { protocolVersion: "2025-06-18" }); const l = await rpc(srv, "tools/list", {}); if ((l.tools || []).some((t) => t.name === tool)) return [ns, srv]; } catch {}
  }
  return null;
}
async function runLines(text, depth) {
  // (what was said in a conversation that is gone orders nothing any more)
  for (const raw of (/^\(Vabrik: your program no longer has/m.test(text) ? text.slice(text.lastIndexOf("\n---\n")) : text).split(/\r?\n/)) {
    const ln = raw.trim();
    if (!ln.startsWith("@")) continue;
    const sp = ln.indexOf(" ");
    const cmd = sp < 0 ? ln : ln.slice(0, sp);
    const rest = sp < 0 ? "" : ln.slice(sp + 1).trim();
    if (cmd === "@say") said.push(rest);
    else if (cmd === "@sleep") await new Promise((r) => setTimeout(r, Number(rest) || 1000));
    else if (cmd === "@hold") for (let i = 0; i < 1200 && !existsSync(rest); i++) await new Promise((r) => setTimeout(r, 100));
    else if (cmd === "@read") said.push("read: " + readTool(rest).trim());
    else if (cmd === "@write") {
      tools++;
      const s2 = rest.indexOf(" ");
      const abs = path.resolve(BASE, s2 < 0 ? rest : rest.slice(0, s2));
      const content = s2 < 0 ? "" : rest.slice(s2 + 1) + "\n";
      const g = gate("write_to_file", { TargetFile: abs, CodeContent: content, Overwrite: true });
      if (g.allow) { mkdirSync(path.dirname(abs), { recursive: true }); writeFileSync(abs, content); said.push("wrote " + path.basename(abs)); }
      else said.push("write refused: " + g.reason);
    } else if (cmd === "@edit") {
      tools++;
      const s2 = rest.indexOf(" ");
      const abs = path.resolve(BASE, rest.slice(0, s2));
      const [o, n] = rest.slice(s2 + 1).split("|");
      const g = gate("replace_file_content", { TargetFile: abs, ReplacementChunks: [{ TargetContent: o, ReplacementContent: n }] });
      if (g.allow) { let c = ""; try { c = readFileSync(abs, "utf8"); } catch {} writeFileSync(abs, c.replace(o, n)); said.push("edited " + path.basename(abs)); }
      else said.push("edit refused: " + g.reason);
    } else if (cmd === "@bash" || cmd === "@runtests") {
      tools++;
      const g = gate("run_command", { CommandLine: cmd === "@runtests" ? "od-run-tests" : rest, Cwd: BASE });
      if (!g.allow) { said.push("command refused: " + g.reason); continue; }
      let o = "";
      try { o = execSync(g.args.CommandLine, { cwd: BASE, encoding: "utf8", timeout: 60000, windowsHide: true }); } catch (e) { o = String(e.stdout || "") + String(e.stderr || e.message); }
      said.push((cmd === "@runtests" ? "tests: " : "ran: ") + o.trim().split(/\r?\n/)[0]);
    } else if (cmd === "@mcp-list") {
      const names = [];
      for (const [ns, srv] of Object.entries(mcpServers())) { try { await rpc(srv, "initialize", {}); for (const t of (await rpc(srv, "tools/list", {})).tools || []) names.push(ns + "/" + t.name); } catch {} }
      said.push("mcp tools: " + (names.join(", ") || "none"));
    } else if (cmd === "@mcp") {
      tools++;
      const s2 = rest.indexOf(" ");
      const name = s2 < 0 ? rest : rest.slice(0, s2);
      const args = s2 < 0 ? {} : JSON.parse(rest.slice(s2 + 1));
      const hit = await mcpFind(name);
      if (!hit) { said.push("mcp " + name + ": no such tool"); continue; }
      const g = gate("mcp_" + hit[0] + "_" + name, args);
      if (!g.allow) { said.push("mcp " + name + " refused: " + g.reason); continue; }
      try { const r = await rpc(hit[1], "tools/call", { name, arguments: g.args }); said.push("mcp " + name + ((r.content || []).some((c) => c.type !== "text") ? " with more than text" : "") + ": " + (r.content || []).map((c) => c.text).join("\n").split(/\r?\n/)[0]); }
      catch (e) { said.push("mcp " + name + " failed: " + e.message); }
    } else if (cmd === "@tool") {
      tools++;
      const s2 = rest.indexOf(" ");
      const name = s2 < 0 ? rest : rest.slice(0, s2);
      const g = gate(name, s2 < 0 ? {} : JSON.parse(rest.slice(s2 + 1)));
      said.push(g.allow ? name + " allowed" : name + " refused: " + g.reason);
    }
  }
}

const brief = prompt.match(/full instructions are in the file (.+?)\. Read that file/);
if (brief) {
  const t = readTool(brief[1]);
  await runLines(t, 1);
} else if (!/^\s*@/m.test(prompt) && /read the file (\S+)/i.test(prompt)) {
  // the gate canary: read the named file and answer with what the tool returned
  const p = prompt.match(/read the file (\S+)/i)[1].replace(/[.,]$/, "");
  said.push(readTool(p));
} else await runLines(prompt.split("# The owner's message now\n").pop(), 0); // (a question on the side comes with the whole chat, whose orders are done already)
while (heard.length) await runLines(heard.shift(), 0);
if (!said.length) said.push("Fake Gemini reply.");
const response = said.join("\n");
const usage = { input_tokens: 300, output_tokens: 40, thinking_tokens: 10, cache_read_tokens: 100, total_tokens: 450 };
if (flag("--output-format") === "json") {
  console.log(JSON.stringify({ conversation_id: conversation, status: "SUCCESS", response, duration_seconds: 0.5, num_turns: 1 + tools, usage, command: { model: flag("--model") } }));
} else console.log(response);
