// A stand-in for the Claude Code CLI in Vabrik's tests (selected by QD_CLAUDE_BIN, test mode only; it never talks to
// Anthropic). It answers `--version` and `auth status --json` (signed in only when <CLAUDE_CONFIG_DIR>\fake-signed-in
// exists) and, with -p, plays one turn in the CLI's stream-json format: system init, stream_event deltas, assistant
// messages with tool_use blocks, user tool_result blocks and a result. Tool calls go through the --mcp-config server the
// way the real CLI uses it: built-in tools ask the --permission-prompt-tool (Vabrik's approve) first; Vabrik's tools
// are called directly. Behaviour comes from lines of the prompt that start with "@":
//   @say <text>            reply text            @think <text>   a thinking block
//   @readask <path>        Read a file outside the working folder (asks approve)
//   @write <path> <text>   Write (asks approve)  @bash <cmd>     Bash (asks approve; never runs anything)
//   @left <ms>             Bash (asks approve): a program goes on for so long after its command is over
//   @read <path>           Read a file in the working folder (the CLI does not ask for those)
//   @edit <path> <old>|<new>  Edit (old_string/new_string, asks approve)
//   @parallel <f1> <f2>    one response: text + two parallel Reads, one event per block (same message id)
//   @runtests [json]       Vabrik's run_tests tool
//   @call <tool> <json>    a Vabrik tool ($SUB = the last sub-agent id seen in a tool result)
//   @refuse                reply "DECLINED: ..."  @fail          an error result (exit 1)
//   @verdict APPROVE|REJECT  the reply's last line (a review brief gets APPROVE unless @verdict or @noverdict says otherwise)
//   @arch <json>           dispatch(json), then answer every escalation with "go on" and sign off at the report
//   @arch-nosign <json>    dispatch(json) and stop at the dispatcher's report (no sign-off)
//   @sleep <ms>            wait (a long turn: the provider switch and the crash tests stop it midway)
//   @claudemd              say whether the CLI would load the folder's CLAUDE.md (not when CLAUDE_CODE_DISABLE_CLAUDE_MDS=1
//                          or --setting-sources leaves "project" out)
//   (a file fake-next.txt in CLAUDE_CONFIG_DIR: its lines are played with the next message, once)
//   A Read of a path named in --disallowedTools as Read(./<rel>) is denied, as the real CLI denies it.
//   @report                the reply carries every part of the brief's "REQUIRED REPORT PARTS:" line (Vabrik's
//                          reminder about missing parts always gets them)
// With --json-schema and --tools WebSearch it is the page finder (extensions\web-find.mjs): it plays <CLAUDE_CONFIG_DIR>\
// fake-find.json, { links: [{ title, url }], pages: [url], answer } or { error }, and writes what it got to fake-find.log.
// Every run is logged (argv, cwd, CLAUDE_CONFIG_DIR, whether an API key was in the environment) to FAKE_CLAUDE_LOG;
// each -p run's prompt and --append-system-prompt-file text also go to FAKE_CLAUDE_LOG + ".prompts".
import { readFileSync, writeFileSync, existsSync, appendFileSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";

const argv = process.argv.slice(2);
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const flag = (f) => { const i = argv.indexOf(f); return i >= 0 ? argv[i + 1] : undefined; };
const cfgDir = process.env.CLAUDE_CONFIG_DIR || "";

if (process.env.FAKE_CLAUDE_LOG) {
  try {
    appendFileSync(process.env.FAKE_CLAUDE_LOG, JSON.stringify({ argv, cwd: process.cwd(), configDir: cfgDir,
      apiKey: Object.keys(process.env).some((k) => /^ANTHROPIC_|^CLAUDE_CODE_OAUTH/i.test(k)), noMds: process.env.CLAUDE_CODE_DISABLE_CLAUDE_MDS === "1", room: [process.env.CLAUDE_CODE_AUTO_COMPACT_WINDOW, process.env.CLAUDE_AUTOCOMPACT_PCT_OVERRIDE].join(" "), at: Date.now() }) + "\n");
  } catch {}
}

if (argv.includes("--help")) { console.log("  --prompt-suggestions [value]   (test)"); process.exit(0); }
if (argv.includes("--version")) { console.log("2.1.353 (Claude Code) [Vabrik test fake]"); process.exit(0); }
if (argv[0] === "auth" && argv[1] === "status") {
  const ok = !!cfgDir && existsSync(path.join(cfgDir, "fake-signed-in"));
  console.log(JSON.stringify(ok ? { loggedIn: true, authMethod: "claude.ai", subscriptionType: "test" } : { loggedIn: false }));
  process.exit(ok ? 0 : 1);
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
let n = 0;
const nid = (p) => p + "_" + (++n) + "_" + Math.random().toString(16).slice(2, 8);

// (one that is asked for the next message keeps its input open, as the real one does: it takes the first line)
let closed = false;
async function readStdin() {
  let s = "";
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
  return { text: (r.content || []).map((c) => c.text || "").join("\n"), isError: !!r.isError, pics: (r.content || []).filter((c) => c.type === "image" && /^iVBOR/.test(c.data)).length };
}

// ---- stream-json output helpers
let lastSub = "";
// what the turn really used (the result event reports it, with a cost, the way the real CLI does)
const tot = { input: 0, output: 0, cacheRead: 0 };
function toolUse(name, input) {
  const id = nid("toolu");
  tot.input += 50; tot.output += 10;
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
function toolResult(id, text, isError) {
  const m = String(text).match(/sub-[0-9a-f]{10}/g);
  if (m) lastSub = m[m.length - 1];
  out({ type: "user", message: { role: "user", content: [{ type: "tool_result", tool_use_id: id, content: Array.isArray(text) ? text : [{ type: "text", text: String(text) }], is_error: !!isError }] }, session_id: session, parent_tool_use_id: null });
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
  toolResult(id, r.text, r.isError);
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
      if (m.request.subtype === "initialize") re({ commands: [], models: [] });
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
  let text = [], think = [], verdict = null, next = null;
  for (const raw of prompt.split(/\r?\n/)) {
    const ln = raw.trim();
    if (!ln.startsWith("@")) continue;
    const sp = ln.indexOf(" ");
    const cmd = sp < 0 ? ln : ln.slice(0, sp);
    const rest = sp < 0 ? "" : ln.slice(sp + 1).trim();
    if (cmd === "@say") text.push(rest);
    else if (cmd === "@think") think.push(rest);
    else if (cmd === "@fail") {
      out({ type: "result", subtype: "error_during_execution", is_error: true, result: "fake failure (test)", session_id: session });
      process.exit(1);
    } else if (cmd === "@refuse") { text.push("DECLINED: the fake model will not do this (test)."); }
    else if (cmd === "@verdict") verdict = rest.toUpperCase();
    else if (cmd === "@noverdict") verdict = "NONE";
    // (the next message, as the real one says it a moment after its result; without the option it says none)
    else if (cmd === "@suggest") next = rest;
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
  }
  if (!text.length) text.push("Fake Claude reply.");
  const partsLine = prompt.split(/\r?\n/).find((l) => l.trim().startsWith("REQUIRED REPORT PARTS:"));
  if (partsLine && (/^\s*@report\b/m.test(prompt) || /is missing these required parts/.test(prompt))) {
    for (const p of partsLine.trim().slice("REQUIRED REPORT PARTS:".length).split("|").map((x) => x.trim()).filter(Boolean)) text.push(p + ": none (fake)");
  }
  if (!verdict && /VERDICT: APPROVE or VERDICT: REJECT/.test(prompt)) verdict = "APPROVE";
  if (verdict && verdict !== "NONE") text.push("VERDICT: " + verdict);
  // the final message, streamed (partial messages) and then whole
  const mid = nid("msg");
  out({ type: "stream_event", event: { type: "message_start", message: { id: mid, role: "assistant", model, content: [] } }, session_id: session, parent_tool_use_id: null });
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
  const cost = Math.round((tot.input * 3 + tot.cacheRead * 0.3 + tot.output * 15) / 1000) / 1000;
  // (how full the plan is, as the real CLI says it with an answer)
  const plan = path.join(cfgDir || ".", "fake-event.json");
  if (existsSync(plan)) out({ type: "rate_limit_event", rate_limit_info: JSON.parse(readFileSync(plan, "utf8")), uuid: randomUUID(), session_id: session });
  out({ type: "result", subtype: "success", is_error: false, result: full, session_id: session, num_turns: 1, duration_ms: 1234, total_cost_usd: cost,
    usage: { input_tokens: tot.input, cache_read_input_tokens: tot.cacheRead, cache_creation_input_tokens: 0, output_tokens: tot.output },
    modelUsage: { [model]: { inputTokens: tot.input, outputTokens: tot.output, cacheReadInputTokens: tot.cacheRead, cacheCreationInputTokens: 0, costUSD: cost, contextWindow: 1000000, maxOutputTokens: 64000 } } });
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
