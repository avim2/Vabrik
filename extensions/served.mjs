// What Vabrik's adapters for makers' own agent programs share (codex-rpc.mjs, devin-rpc.mjs): Pi's RPC framing, the chat's
// file, Vabrik's dialogs, the tools that Vabrik serves in place of the program's own, and the conversation as the window shows
// it. The program itself gets no hands: whatever it does comes through callTool here, behind Vabrik's rules and cards, and
// what a tool returns is scanned for secrets before it leaves.
import { kill, killAll } from "./procs.mjs";
import { randomBytes, randomUUID } from "node:crypto";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import path from "node:path";
import { makeLog, makeRules, makeToolbox, isOdTool, odToolList, mcpServer, READS, EDITS, denied, gitAsk, soFar } from "./shared.mjs";
import * as ft from "./filetools.mjs";
import { makeSteer, LEAVE_MS } from "./steer.mjs";

export { kill, killAll };
export const rd = (f) => { try { return f ? readFileSync(f, "utf8").trim() : ""; } catch { return ""; } };

/// conf: what Vabrik gave the adapter. provider: "codex" | "devin". childEnv: the environment for the commands it runs.
/// What changes while it runs (busy, aborted, ...) is read and set on the object that comes back.
export function serveAll({ conf, provider, childEnv }) {
const threadType = provider + "_thread", okKey = provider + "Ok";
const CWD = conf.cwd || process.cwd();
const STATE = conf.stateDir || CWD;
const WRITES = ["write", "run", "architect"].includes(conf.perm);
const RUNS = ["run", "architect"].includes(conf.perm);
let busy = false, aborted = false;

// ---------------------------------------------------------------- output (Pi RPC framing: one JSON object per line)
function out(o) { process.stdout.write(JSON.stringify(o) + "\n"); }
function reply(id, command, data, error) {
  if (error) out({ type: "response", id, command, success: false, error: String(error) });
  else out({ type: "response", id, command, success: true, data: data ?? {} });
}
const notify = (message, notifyType = "info") => out({ type: "extension_ui_request", id: randomUUID(), method: "notify", message, notifyType });

// ---------------------------------------------------------------- the session file (Pi's format, + the number of the conversation in the maker's program)
let sid, thread = "", file, messages = [];
function loadOrCreate() {
  if (conf.sessionFile && existsSync(conf.sessionFile)) {
    file = conf.sessionFile;
    for (const ln of readFileSync(file, "utf8").split("\n")) {
      let o; try { o = JSON.parse(ln); } catch { continue; }
      if (o.type === "session") sid = o.id;
      else if (o.type === "message" && o.message) messages.push(o.message);
      else if (o.type === threadType) thread = o.thread;
    }
  }
  if (!sid) {
    sid = randomUUID();
    const dir = conf.sessionDir || STATE;
    mkdirSync(dir, { recursive: true });
    file = path.join(dir, new Date().toISOString().replace(/[:.]/g, "-") + "_" + sid + ".jsonl");
    writeFileSync(file, JSON.stringify({ type: "session", version: 3, id: sid, timestamp: new Date().toISOString(), cwd: CWD, provider, model: conf.model }) + "\n");
  }
}
const log = makeLog(out), record = (o) => log(file, o);
function keep(m) {
  messages.push(m);
  record({ type: "message", id: randomBytes(4).toString("hex"), timestamp: new Date().toISOString(), message: m });
}

// ---------------------------------------------------------------- Vabrik's dialogs (approval cards, ODTOOL, H1SEND)
const waiting = new Map(); // ui request id -> resolve
function ask(method, title, extra) {
  const id = randomUUID();
  return new Promise((resolve) => { waiting.set(id, resolve); out({ type: "extension_ui_request", id, method, title, ...extra }); });
}
/// Vabrik's check BEFORE a send (egress.rs): the provider switch, the secrets scan, the owner's card when something is
/// found; Vabrik logs the send. No answer = not sent.
async function sendCheck(kind, text, more) {
  const raw = await ask("input", "H1SEND:" + JSON.stringify({ kind, text, workDir: CWD, ...more }), { placeholder: "" });
  let r; try { r = JSON.parse(raw ?? ""); } catch { r = null; }
  return r || { allow: false, reason: "Vabrik did not answer the egress check; nothing was sent." };
}

// what the owner writes while a turn runs (steer.mjs)
const steer = makeSteer({ out, to: provider, check: (j) => sendCheck("prompt", j.text, { files: j.scan }),
  show: (m) => { flush(); out({ type: "message_start", message: m }); keep(m); out({ type: "message_end", message: m }); } });
let turn = 0; // counts the turns
const settled = () => { turn++; steer.close(); left.clear(); gone.clear(); out({ type: "agent_settled", aborted }); };

// ---------------------------------------------------------------- the tools
const { policy, webAllowed, inside, real, judge } = makeRules(conf, CWD, STATE);
const S = { type: "string" }, N = { type: "number" }, B = { type: "boolean" };
const tool = (name, description, props, required) => ({ name, description, inputSchema: { type: "object", properties: props, required }, annotations: { readOnlyHint: READS.has(name) } });
const FILE_TOOLS = [
  tool("read", "Read a text file. offset (first line, from 1) and limit (number of lines) are for long files.", { path: S, offset: N, limit: N }, ["path"]),
  tool("ls", "List a folder.", { path: S }, []),
  tool("find", "Find files by name pattern, e.g. **/*.rs or src/*.ts. Searches the working folder unless path is given.", { pattern: S, path: S }, ["pattern"]),
  tool("grep", "Search file contents with a regular expression. path limits it to a folder or file, glob to matching names.", { pattern: S, path: S, glob: S, ignore_case: B }, ["pattern"]),
  ...(WRITES ? [
    tool("edit", "Replace old_string by new_string in a file. old_string must appear exactly once, unless replace_all is true.", { path: S, old_string: S, new_string: S, replace_all: B }, ["path", "old_string", "new_string"]),
    tool("write", "Create a file or replace its whole content.", { path: S, content: S }, ["path", "content"]),
  ] : []),
  ...(RUNS ? [tool("bash", "Run one command in the working folder (" + (conf.bash ? "bash" : "Windows cmd") + "). timeout is in seconds (default 120, at most 600). Returns the exit code and the output. what: what the command does, in at most five words, for example: Install the packages.", { command: S, what: S, timeout: N }, ["command"])] : []),
];
const FILE_NAMES = new Set(FILE_TOOLS.map((t) => t.name));
const OD = new Set((conf.odTools || []).filter(isOdTool));
const box = makeToolbox(conf, ask);
const toolList = async () => [...FILE_TOOLS, ...odToolList(OD), ...(await box.list())];
// commands that go on beside the model since the owner wrote: name -> what comes of it
const left = new Map();
let lefts = 0;
/// the owner wrote, and it could not be taken in for a moment; or `over`
const written = async (over) => { while (!over() && !(steer.since && Date.now() - steer.since >= LEAVE_MS)) await new Promise((r) => setTimeout(r, 200)); };
async function beside(run, name) {
  let over = false;
  run.then(() => { over = true; });
  await Promise.race([run, written(() => over || aborted)]);
  if (over || aborted) { left.delete(name); return await run; }
  name ||= "c" + ++lefts;
  left.set(name, run);
  return { text: "The owner has written to you, so this command goes on beside you, as " + name + ". Answer the owner first. For what the command prints, run this with the same tool: " + WAIT + " " + name + " (it waits until the command is done). Do not start the command again." };
}
const WAIT = "vabrik-wait", waits = (c) => /^\s*vabrik-wait\s+(c\d+)\s*$/.exec(String(c ?? ""))?.[1];
/// for a model that ended although something of its own still goes on: what to say to it, once for each
function unread() {
  const l = [...left.keys()];
  left.forEach((run, k) => gone.set(k, run)); left.clear();
  return l.length ? "(Vabrik: " + l.join(", ") + " went on beside you while you answered the owner. Get what came of it with " + WAIT + " " + l[0] + ", then finish your work.)" : "";
}
const gone = new Map();
let denyReads = [], stopTurn = null, unfit = null, running = Object.assign(new Set(), { left: new Set() });
/// ends every command, also those that a command left running
const stopAll = () => { for (const pid of [...running, ...running.left]) killAll(pid); running.clear(); running.left.clear(); };
const content = (t, isError) => ({ content: [{ type: "text", text: String(t) }], isError: !!isError });

/// one of the file tools or bash: judged, asked about, done, and its result checked before it leaves
async function fileTool(name, a, id) {
  const raw = a?.path, at = turn;
  // (a card can be answered after its turn has ended: nobody waits for that step any more)
  const late = () => turn !== at || aborted ? content("Vabrik did not run this: its turn is over.", true) : null;
  if (EDITS.has(name) && (typeof raw !== "string" || !raw.trim())) return content("path is missing", true);
  if (name === "bash" && !String(a?.command ?? "").trim()) return content("command is missing", true);
  const w = name === "bash" ? waits(a.command) : null, on = w ? left.get(w) || gone.get(w) : null;
  if (w && !on) return content("There is no command " + w + " beside you.", true);
  let j = w ? {} : judge(name, raw, a?.command, denyReads);
  if (j.git && (await ask("select", "H1APPROVE:" + JSON.stringify(gitAsk(a?.command, CWD)), { options: ["Allow", "Deny"] })) === "Allow") j = judge(name, raw, a?.command, denyReads, true);
  if (late()) return late();
  if (j.deny) return content(j.deny, true);
  if (j.ask) {
    const choice = await ask("select", "H1APPROVE:" + JSON.stringify({ id, tool: name, input: { ...a }, cwd: CWD, warn: j.warn }), { options: ["Allow", "Deny"] });
    if (late()) return late();
    if (choice !== "Allow") return content(denied(choice), true);
    // the owner allowed this path: it must still lead to the same file (a folder may have been swapped for a link meanwhile)
    if (name !== "bash" && real(j.abs).toLowerCase() !== j.abs.toLowerCase()) return content("Blocked by Vabrik: that path now leads somewhere else.", true);
  }
  const skip = (abs) => !!judge("read", abs, "", denyReads).deny;
  let r;
  try {
    if (name === "read") r = ft.readText(j.abs, a);
    else if (name === "ls") r = ft.list(j.abs, skip);
    else if (name === "find" || name === "grep") r = await ft.search({ kind: name, root: j.abs, base: CWD, pattern: a.pattern, glob: a.glob, ignoreCase: !!a.ignore_case }, skip);
    else if (name === "edit") r = ft.edit(j.abs, a);
    else if (name === "write") r = ft.write(j.abs, a);
    else if (w) r = await beside(on, w);
    else r = await beside(ft.run(String(a.command), { cwd: CWD, bash: conf.bash, seconds: a.timeout, env: childEnv(), running }));
  } catch (e) { r = { text: String(e?.message || e), isError: true }; }
  // what the tool found goes to the maker only after Vabrik's scan
  const ck = await sendCheck("tool-result", "[" + name + "] " + r.text, { files: name === "read" && !r.isError ? [j.abs] : [] });
  if (!ck.allow) return content("(Vabrik withheld this result: " + (ck.reason || "blocked") + ")", true);
  return content(r.text, r.isError);
}
async function callTool(name, args) {
  if (aborted || !busy) return content("Vabrik did not run this (stopped or cancelled).", true);
  const no = unfit?.();
  if (no) return content(no, true);
  const id = "call-" + randomBytes(6).toString("hex");
  if (!FILE_NAMES.has(name) && !isOdTool(name) && !box.has(name)) return content("Unknown tool \"" + name + "\".", true);
  showCall(id, name, args ?? {});
  let r;
  if (FILE_NAMES.has(name)) r = await fileTool(name, args ?? {}, id);
  else {
    // every Vabrik tool name goes to Vabrik, which checks the role
    const raw = await ask("input", "ODTOOL:" + JSON.stringify({ ...(args ?? {}), tool: name, call: id }), { placeholder: "" });
    let o; try { o = raw ? JSON.parse(String(raw)) : null; } catch { o = { text: String(raw) }; }
    r = o ? content(o.text ?? "", o.isError) : content("Vabrik did not run this (stopped or cancelled).", true);
    // (a picture of a sound, a page, a part of a picture, for the model; the conversation here keeps the words)
    for (const p of o?.pictures ?? []) r.content.push({ type: "image", data: p.data, mimeType: p.mimeType });
    if (o?.stop) stopTurn?.();
  }
  showResult(id, name, r.content[0].text, r.isError, r.content.slice(1));
  if (behind) r.content.push(...behind().map((text) => ({ type: "text", text })));
  return r;
}
let behind = null; // what goes along behind a tool's result (Devin: the owner's message)
const TOKEN = randomBytes(24).toString("hex");
const server = mcpServer(TOKEN, toolList, callTool);
let port = 0;

// ---------------------------------------------------------------- the conversation as Vabrik shows it
const NONE = { input: 0, output: 0, totalTokens: 0 };
const assistant = (c, stopReason, more) => ({ role: "assistant", content: c, stopReason, provider, model: conf.model, usage: NONE, timestamp: Date.now(), ...more });
let cur = null; // the message being written: { text, think, textOn }
function begin() {
  if (cur) return;
  cur = { text: "", think: "" };
  out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
}
function delta(kind, d) {
  if (!d) return;
  begin();
  if (kind === "text") cur.text += d; else cur.think += d;
  out({ type: "message_update", assistantMessageEvent: { type: kind === "text" ? "text_delta" : "thinking_delta", contentIndex: kind === "text" ? 1 : 0, delta: d } });
}
function flush(call) {
  if (!cur && !call) return;
  begin();
  const c = [];
  if (cur.think) c.push({ type: "thinking", thinking: cur.think });
  if (cur.text) c.push({ type: "text", text: cur.text });
  if (call) c.push(call);
  cur = null;
  const m = assistant(c, call ? "toolUse" : "stop", { [okKey]: true });
  keep(m);
  out({ type: "message_end", message: m });
}
function showCall(id, name, args) {
  const tc = { type: "toolCall", id, name, arguments: args };
  begin();
  out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: 2, toolCall: tc } });
  flush(tc);
  out({ type: "tool_execution_start", toolCallId: id, toolName: name, args });
}
// (`pics`: what the model was shown beside the words. Vabrik keeps them for the owner: src/seen.rs. The chat's file has the words only)
function showResult(id, name, text, isError, pics = []) {
  const r = { role: "toolResult", toolCallId: id, toolName: name, content: [{ type: "text", text }], isError: !!isError, timestamp: Date.now() };
  keep(r);
  out({ type: "tool_execution_end", toolCallId: id, toolName: name, result: { content: [...r.content, ...pics] }, isError: !!isError });
}
function say(text, stopReason, errorMessage) {
  const m = assistant(text ? [{ type: "text", text }] : [], stopReason, errorMessage ? { errorMessage } : { [okKey]: true });
  // (its words go the way of every answer: what only stands in the last line is not shown while the chat is open)
  out({ type: "message_start", message: { ...m, content: [] } });
  if (text) out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: 1, delta: text } });
  keep(m); out({ type: "message_end", message: m });
}


/// the maker's program no longer has this conversation, so a new one begins: what was said until now goes in front of the message, through
/// the same check as everything that leaves
async function anew(sent) {
  const t = soFar(messages.slice(0, -1));
  if (!t) return sent;
  const ck = await sendCheck("prompt", t, {});
  if (!ck.allow) throw new Error(ck.reason || "Vabrik blocked this send.");
  return t + "\n\n---\n\n" + sent;
}

return { steer, settled, anew, stopAll, unread, set behind(v) { behind = v; }, out, reply, notify, loadOrCreate, record, keep, ask, sendCheck, waiting, policy, webAllowed, inside, real, server, TOKEN, running, messages, begin, delta, flush, say, CWD, STATE, WRITES, RUNS,
  get sid() { return sid; }, set sid(v) { sid = v; },
  get thread() { return thread; }, set thread(v) { thread = v; },
  get file() { return file; }, set file(v) { file = v; },
  get denyReads() { return denyReads; }, set denyReads(v) { denyReads = v; },
  get stopTurn() { return stopTurn; }, set stopTurn(v) { stopTurn = v; },
  // (why no tool may run now; "" when it may)
  set unfit(v) { unfit = v; },
  get busy() { return busy; }, set busy(v) { busy = v; },
  get aborted() { return aborted; }, set aborted(v) { aborted = v; },
  get cur() { return cur; }, set cur(v) { cur = v; },
  get port() { return port; }, set port(v) { port = v; },
};
}
