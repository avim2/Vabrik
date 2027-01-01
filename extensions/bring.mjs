// Chats from other programs on this PC: Claude Code, Codex, OpenCode and Pi (src/bring.rs, src/ui/bringui.rs).
//
// It only reads there. It looks into the folders where these programs keep their chats and into nothing else: no sign-in, no settings.
// A chat is written anew in the form every chat here has (one line of JSON for each message, as Pi keeps them), so any model can go on
// with it. What comes along: what was said, which tools were used on what, and the beginning of what they answered. What does not:
// pictures and files, what a model thought to itself, what the program itself put between the lines, the chats of sub-agents.
//
// One request on stdin, answers as lines of JSON on stdout:
//   {"op": "find", "homes": {"claude": dir, "codex": dir, "opencode": dir, "pi": dir}}
//     {"app": "claude", "name": "Claude Code", "chats": [{"key", "file", "cwd", "title", "at", "size"}]} for each program that is here
//   {"op": "take", "dir": <where chats belong here>, "want": [{"app", "key", "file", "cwd", "title", "at", "to"?: <file to write again>}]}
//     {"n": 0, "key", "id", "file", "part", "title", "said"} for each, or {"n": 0, "key", "why"}. It is written as `part`; whoever asked
//     gives it its name `file` when it is known there, so that nothing is ever half here
import { closeSync, createReadStream, existsSync, openSync, readFileSync, readSync, readdirSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { createInterface } from "node:readline";
import { randomBytes, randomUUID } from "node:crypto";
import { createZstdDecompress } from "node:zlib";
import { pathToFileURL } from "node:url";

const RESULT = 2_000, GIVEN = 4_000, SAID = 60_000; // letters of a tool's answer, of one thing given to a tool, of one text
const MOST = 2_000, LETTERS = 3_000_000; // messages and letters of one chat: half of it for the newest part, half for what was said before
export const NAMES = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode", pi: "Pi" };

const parse = (l) => { try { return JSON.parse(l); } catch { return null; } };
const ms = (t) => (typeof t === "number" ? t : Date.parse(t || "") || 0);
const cut = (t, n) => (t.length > n ? t.slice(0, n).replace(/[\ud800-\udbff]$/, "") + ` (${(t.length - n).toLocaleString("en-US")} more letters left out)` : t);
const line1 = (t, n = 70) => { const s = String(t || "").replace(/\s+/g, " ").trim(); return [...s].length > n ? [...s].slice(0, n - 3).join("").trimEnd() + "..." : s; };
const list = (d) => { try { return readdirSync(d, { withFileTypes: true }); } catch { return []; } };
const winPath = (p) => (/^[a-z]:\//i.test(p || "") ? p.replaceAll("/", "\\") : p || "");
/** claude-opus-5-6-20260901 -> Claude Opus 5.6, gpt-6.3-astra -> GPT-6.3 Astra */
export function pretty(id) {
  const s = String(id || "").split("/").pop().replace(/-\d{8}$/, "").replace(/\[.*\]$/, "");
  const cap = (w) => w.charAt(0).toUpperCase() + w.slice(1);
  let m = /^claude-([a-z]+)-(\d+)(?:-(\d+))?$/.exec(s);
  if (m) return `Claude ${cap(m[1])} ${m[2]}${m[3] ? "." + m[3] : ""}`;
  m = /^gpt-([\d.]+)((?:-[a-z]+)*)$/.exec(s);
  if (m) return `GPT-${m[1]}${m[2].split("-").filter(Boolean).map((w) => " " + cap(w)).join("")}`;
  return s;
}

/** the owner's own words in what stands as theirs: without what the program put there; "" when nothing of it is theirs */
export function own(text) {
  let t = String(text || "").replace(/<system-reminder>[\s\S]*?<\/system-reminder>/g, "").trim();
  const c = /<command-name>\s*([^<]*?)\s*<\/command-name>/.exec(t);
  if (c) return (c[1] + " " + (/<command-args>([\s\S]*?)<\/command-args>/.exec(t)?.[1] ?? "").trim()).trim();
  const b = /^<bash-input>([\s\S]*?)<\/bash-input>/.exec(t);
  if (b) return "! " + b[1].trim();
  if (/^(Caveat: The messages below|\[Request interrupted|# AGENTS\.md instructions|Warning: (The maximum number of|apply_patch was|Your account))/.test(t)) return "";
  // (one pair of marks around all of it: put there by a program, such as <environment_context>. <my-card> can be the person's own)
  const w = /^<([a-z][\w-]*)\b[^>]*>/i.exec(t);
  if (w && /_|^(local-command|command|bash|task|user-prompt|system|teammate|ide)-|^(skill|instructions)$/i.test(w[1]) && t.endsWith(`</${w[1]}>`)) return "";
  return t.trim();
}

/** a chat while it is put together */
class Chat {
  msgs = []; names = new Map(); left = 0; short = false; waited = "";
  /** `waiting`: it was written while the model worked. Some programs note such a message a second time when its turn comes */
  user(text, at, waiting) {
    const t = own(text).trim(), again = t === this.waited; if (waiting) this.waited = t;
    if (t && !again) this.msgs.push({ role: "user", content: [{ type: "text", text: cut(t, SAID) }], timestamp: at });
  }
  #said(model, at, key) {
    const l = this.msgs.at(-1);
    if (l?.role === "assistant" && key && l.key === key) return l;
    const m = { role: "assistant", content: [], provider: "import", model: pretty(model) || "Another program", timestamp: at, key };
    this.msgs.push(m); return m;
  }
  text(t, model, at, key) { if (t?.trim()) this.#said(model, at, key).content.push({ type: "text", text: cut(t, SAID) }); }
  tool(id, name, args, model, at, key) {
    const small = {};
    for (const [k, v] of Object.entries(args && typeof args === "object" ? args : { input: args ?? "" })) small[k] = typeof v === "string" ? cut(v, GIVEN) : JSON.stringify(v ?? null).length > GIVEN ? cut(JSON.stringify(v), GIVEN) : v;
    this.#said(model, at, key).content.push({ type: "toolCall", id, name, arguments: small }); this.names.set(id, name);
  }
  result(id, text, bad, at) {
    if (!this.names.has(id)) return; // (its call was left out)
    this.msgs.push({ role: "toolResult", toolCallId: id, toolName: this.names.get(id), content: [{ type: "text", text: cut(String(text || ""), RESULT) }], isError: !!bad, timestamp: at });
  }
  /** the owner took the last turns back */
  back(n) { while (n > 0 && this.msgs.length) if (this.msgs.pop().role === "user") n--; }
  /** calls without an answer get one and answers stand right behind their call, as every model needs it. Of a very long chat the newest part
   *  comes whole, and of what was before it only what was said */
  done() {
    const by = new Map(this.msgs.filter((m) => m.role === "toolResult").map((m) => [m.toolCallId, m]));
    let out = [];
    for (const m of this.msgs) {
      if (m.role === "toolResult") continue;
      const { key, ...rest } = m;
      if (m.role === "assistant") {
        const calls = m.content.filter((b) => b.type === "toolCall");
        out.push({ ...rest, stopReason: calls.length ? "toolUse" : "stop", usage: { input: 0, output: 0, totalTokens: 0 } });
        for (const c of calls) out.push(by.get(c.id) ?? { role: "toolResult", toolCallId: c.id, toolName: c.name, content: [{ type: "text", text: "(no answer was kept)" }], isError: false, timestamp: m.timestamp });
      } else out.push(rest);
    }
    const newest = (l) => { let from = l.length, room = LETTERS / 2; while (from > 0 && l.length - from < MOST / 2 && (room -= JSON.stringify(l[from - 1]).length) > 0) from--; return from; };
    let from = newest(out);
    while (from > 0 && from < out.length && out[from].role === "toolResult") from++; // (never an answer without its call)
    if (from > 0) {
      const said = [];
      for (const m of out.slice(0, from)) {
        const content = m.content.filter((b) => b.type === "text"), l = said.at(-1);
        if (m.role === "toolResult" || !content.length) continue;
        if (m.role === "assistant" && l?.role === "assistant" && l.model === m.model) l.content.push(...content); else said.push({ ...m, content, ...(m.role === "assistant" ? { stopReason: "stop" } : {}) });
      }
      let first = newest(said);
      if (first > 0) while (first < said.length && said[first].role !== "user") first++;
      this.left = first; this.short = true; out = [...said.slice(first), ...out.slice(from)];
    }
    return out;
  }
}

async function* rows(file) {
  const raw = createReadStream(file), s = file.endsWith(".zst") ? raw.pipe(createZstdDecompress()) : raw;
  let bad; raw.on("error", (e) => { bad = e; s.destroy(e); });
  try { for await (const l of createInterface({ input: s, crlfDelay: Infinity })) if (l) yield l; } finally { raw.destroy(); s.destroy(); }
  if (bad) throw bad;
}
/** the lines at the beginning and at the end of a file, without reading what is between them */
function ends(file, size, room) {
  const f = openSync(file, "r"), get = (at, n) => { const b = Buffer.alloc(n); return b.subarray(0, readSync(f, b, 0, n, at)).toString("utf8"); };
  try {
    if (size <= 2 * room) return [get(0, size).split("\n"), []];
    return [get(0, room).split("\n").slice(0, -1), get(size - room, room).split("\n").slice(1)];
  } finally { closeSync(f); }
}
const blocks = (c) => (typeof c === "string" ? [{ type: "text", text: c }] : Array.isArray(c) ? c : []);
const mine = (c) => blocks(c).map((b) => own(words([b]))).filter(Boolean).join("\n");
const words = (c) => blocks(c).map((b) => (typeof b?.text === "string" ? b.text : /image/.test(b?.type || "") ? "(a picture)" : "")).filter(Boolean).join("\n");

// ------------------------------------------------------------------------------------------------ Claude Code
const CLAUDE = { Read: "read", Glob: "find", Grep: "grep", LS: "ls", Write: "write", Edit: "edit", MultiEdit: "edit", NotebookEdit: "edit", Bash: "bash", PowerShell: "bash" };
/** what a program or another chat said there is not the owner's */
const others = (o) => o?.origin?.kind && o.origin.kind !== "human";
const aside = (o) => others(o) || o.isSidechain || o.isMeta || o.isCompactSummary || o.isVisibleInTranscriptOnly || o.isApiErrorMessage;
const claude = {
  find(home) {
    const out = [];
    for (const d of list(join(home, "projects")).filter((x) => x.isDirectory())) for (const f of list(join(home, "projects", d.name))) {
      if (!f.isFile() || !/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}\.jsonl$/.test(f.name)) continue; // (agent-*.jsonl: a sub-agent's)
      const file = join(home, "projects", d.name, f.name);
      try {
      const s = statSync(file);
      let cwd = "", first = "", title = "", at = 0;
      // (a chat can begin with a large picture)
      for (const room of [64 << 10, 2 << 20, 64 << 20]) {
        const [head, tail] = ends(file, s.size, room);
        for (const o of head.map(parse)) if (o) {
          cwd ||= o.cwd || "";
          if (!first && o.type === "user" && !aside(o)) first = mine(o.message?.content);
        }
        for (const o of [...head, ...tail].map(parse)) if (o) {
          title = o.customTitle || (o.type === "ai-title" && !title.startsWith("\0") ? o.aiTitle : "") || (o.type === "summary" ? o.summary : "") || title;
          if ((o.type === "user" || o.type === "assistant") && o.timestamp) at = ms(o.timestamp);
        }
        if ((cwd && first) || s.size <= 2 * room) break;
      }
      if (first) out.push({ key: basename(f.name, ".jsonl"), file, cwd, title: line1(title || first), at: at || s.mtimeMs, size: s.size });
      } catch {} // (one broken file does not hide the others)
    }
    return out;
  },
  async take(w, c) {
    const begun = new Map(); // where a message begins that others were written in place of
    for await (const l of rows(w.file)) {
      // (most lines of a long chat are neither; they are not even read as JSON)
      const waited = l.includes('"queued_command"');
      if (!waited && !l.includes('"type":"user"') && !l.includes('"type":"assistant"')) continue;
      const o = parse(l), m = o?.message, q = o?.attachment;
      if (waited && o?.type === "attachment" && q?.type === "queued_command" && !(aside(o) || others(q) || q.isMeta) && (q.commandMode ?? "prompt") === "prompt") c.user(mine(q.prompt), ms(o.timestamp), true);
      if (!m || aside(o)) continue;
      const at = ms(o.timestamp);
      if (o.type === "user") {
        const said = [];
        for (const b of blocks(m.content)) {
          if (b.type === "tool_result") c.result(b.tool_use_id, words(b.content), b.is_error, at);
          else said.push(b);
        }
        const t = mine(said);
        // (two messages with the same one before them: the owner went back, and wrote this one instead of the other)
        if (t && o.parentUuid) { const from = begun.get(o.parentUuid); if (from !== undefined) c.msgs.length = from; else begun.set(o.parentUuid, c.msgs.length); }
        c.user(t, at);
      } else if (o.type === "assistant") for (const b of blocks(m.content)) {
        if (b.type === "text") c.text(b.text, m.model, at, m.id);
        else if (b.type === "tool_use") c.tool(b.id, CLAUDE[b.name] || b.name, b.input, m.model, at, m.id);
      }
    }
  },
};

// ------------------------------------------------------------------------------------------------ Codex
/** a command as one line: ["powershell.exe", "-Command", "dir"] is dir */
export const command = (c) => (Array.isArray(c) ? (c.length > 2 && /^-(l?c|command|noprofile)$/i.test(c[1]) ? c.at(-1) : c.join(" ")) : String(c ?? ""));
function codexTool(p) {
  if (p.type === "local_shell_call") return ["bash", { command: command(p.action?.command) }];
  if (p.type === "web_search_call") return ["web_search", { query: p.action?.query || (p.action?.queries || []).join(", ") || p.action?.url || "" }];
  const patch = typeof p.input === "string" ? p.input : null;
  if (patch !== null) return p.name === "apply_patch" ? ["edit", { path: /^\*\*\* (?:Update|Add|Delete) File: (.+)$/m.exec(patch)?.[1]?.trim() || "", patch }] : [p.name, { input: patch }];
  const a = parse(p.arguments) ?? { input: p.arguments };
  return /^(shell|shell_command|exec_command|local_shell)$/.test(p.name) ? ["bash", { command: command(a.cmd ?? a.command) }] : p.name === "apply_patch" ? codexTool({ name: p.name, input: String(a.input ?? a.patch ?? "") }) : [p.name, a];
}
const codexSaid = (o) => { const l = parse(o); return typeof l?.output === "string" ? [l.output, (l.metadata?.exit_code ?? 0) !== 0] : [o, false]; };
const codex = {
  async find(home) {
    const out = [], name = new Map();
    try { for (const o of readFileSync(join(home, "session_index.jsonl"), "utf8").split("\n").map(parse)) if (o?.id && o.thread_name) name.set(o.id, o.thread_name); } catch {}
    const files = new Map();
    const walk = (d, deep) => { for (const f of list(d)) if (f.isDirectory() && deep) walk(join(d, f.name), deep - 1); else if (f.isFile() && /^rollout-.*\.jsonl(\.zst)?$/.test(f.name)) { const k = f.name.replace(/\.zst$/, ""); if (!files.has(k) || !f.name.endsWith(".zst")) files.set(k, join(d, f.name)); } };
    walk(join(home, "sessions"), 3); walk(join(home, "archived_sessions"), 0);
    for (const file of files.values()) {
      let s, meta, first = "", alt = "", n = 0;
      try {
        s = statSync(file);
        for await (const l of rows(file)) {
          const o = parse(l), p = o?.payload;
          if (o?.type === "session_meta") meta ??= p;
          else if (o?.type === "event_msg" && p?.type === "user_message") first = own(p.message);
          else if (o?.type === "response_item" && p?.role === "user") alt ||= mine(p.content);
          if (first || (alt && ++n > 40) || (!alt && ++n > 400)) break;
        }
      } catch { continue; } // (one broken file does not hide the others)
      if (!meta || !(first || alt) || meta.thread_source === "subagent" || meta.parent_thread_id || (meta.source && typeof meta.source === "object" && /sub_?agent/i.test(JSON.stringify(meta.source)))) continue;
      const key = basename(file).replace(/^rollout-|\.jsonl(\.zst)?$/g, "");
      out.push({ key, file, cwd: meta.cwd || "", title: line1(name.get(meta.id) || first || alt), at: s.mtimeMs, size: s.size });
    }
    return out;
  },
  async take(w, c) {
    // (where the program noted what its owner typed, that is taken: the other place also holds what it added by itself)
    let typed = false, model = "";
    for await (const l of rows(w.file)) if (l.includes('"user_message"') && parse(l)?.payload?.type === "user_message") { typed = true; break; }
    for await (const l of rows(w.file)) {
      const o = parse(l), p = o?.payload, at = ms(o?.timestamp);
      if (!p) continue;
      if (o.type === "turn_context") model = p.model || model;
      else if (o.type === "event_msg" && p.type === "user_message") c.user(p.message + (p.images?.length || p.local_images?.length ? "\n(a picture)" : ""), at);
      else if (o.type === "event_msg" && p.type === "thread_rolled_back") c.back(p.num_turns || 0);
      else if (o.type !== "response_item") continue;
      else if (p.type === "message" && p.role === "user") { if (!typed) c.user(mine(p.content), at); }
      else if (p.type === "message" && p.role === "assistant") c.text(words(p.content), model, at);
      else if (/^(function_call|custom_tool_call|local_shell_call|web_search_call)$/.test(p.type)) { const id = p.call_id || p.id || randomUUID(); c.tool(id, ...codexTool(p), model, at); if (p.type === "web_search_call") c.result(id, "", false, at); }
      else if (/^(function_call|custom_tool_call)_output$/.test(p.type)) c.result(p.call_id, ...(typeof p.output === "string" ? codexSaid(p.output) : [words(p.output?.content ?? p.output), p.output?.success === false]), at);
    }
  },
};

// ------------------------------------------------------------------------------------------------ OpenCode: a small database, in one of two forms
async function base(file, f) {
  const { DatabaseSync } = await import("node:sqlite");
  const d = new DatabaseSync(file, { readOnly: true });
  try { const has = new Set(d.prepare("select name from sqlite_master where type='table'").all().map((r) => r.name)); return f((q, ...a) => d.prepare(q).all(...a), has); } finally { d.close(); }
}
const OPEN = { read: "read", glob: "find", grep: "grep", list: "ls", write: "write", edit: "edit", patch: "edit", bash: "bash" };
const args = (a) => (a && typeof a === "object" && a.filePath ? { ...a, path: a.filePath, filePath: undefined } : a);
const opencode = {
  async find(home) {
    const out = new Map();
    for (const f of list(home).filter((x) => x.isFile() && /^opencode(-[\w.-]+)?\.db$/.test(x.name))) {
      const file = join(home, f.name);
      try {
        await base(file, (q, has) => {
          // (the newer form last: a chat that is in both is taken from there)
          for (const t of ["session", "session_v2"]) if (has.has(t)) for (const r of q(`select id, directory, title, time_updated from ${t} where parent_id is null`)) out.set(r.id, { key: r.id, file, cwd: winPath(r.directory), title: line1(r.title) || "A chat", at: Number(r.time_updated), size: Number(r.time_updated) });
        });
      } catch (e) { process.stderr.write(`${file}: ${e.message}\n`); }
    }
    return [...out.values()];
  },
  take: (w, c) => base(w.file, (q, has) => {
    const tool = (p, id, name, model, at, key) => {
      const s = p.state || {}, input = typeof s.input === "string" ? (parse(s.input) ?? { input: s.input }) : s.input;
      c.tool(id, OPEN[name] || name, args(input), model, at, key);
      c.result(id, s.output ?? s.error?.message ?? (typeof s.error === "string" ? s.error : words(s.content)), s.status === "error", at);
    };
    const now = has.has("session_message") ? q("select id, type, data, time_created from session_message where session_id = ? order by seq", w.key) : [];
    for (const r of now) {
      const d = parse(r.data) || {}, at = Number(r.time_created), model = d.model?.id || d.model?.modelID || "";
      if (r.type === "user") c.user(d.text, at);
      else if (r.type === "shell") { c.tool(r.id, "bash", { command: d.command || "" }, "", at, r.id); c.result(r.id, d.output, d.exit, at); }
      else if (r.type === "assistant") {
        const parts = has.has("session_part") ? q("select type, data from session_part where session_id = ? and message_id = ? order by ordinal", w.key, r.id).map((x) => ({ type: x.type, ...parse(x.data) })) : [];
        for (const p of parts.length ? parts : d.content || []) if (p.type === "text") c.text(p.text, model, at, r.id); else if (p.type === "tool") tool(p, p.id || randomUUID(), p.name, model, at, r.id);
      }
    }
    if (now.length || !has.has("message")) return;
    for (const r of q("select id, data, time_created from message where session_id = ? order by time_created, id", w.key)) {
      const m = parse(r.data) || {}, at = Number(r.time_created), said = [];
      for (const p of q("select id, data from part where message_id = ? order by id", r.id).map((x) => ({ id: x.id, ...parse(x.data) }))) {
        if (p.type === "text" && !p.synthetic && !p.ignored) m.role === "user" ? said.push(p.text) : c.text(p.text, m.modelID, at, r.id);
        else if (p.type === "tool") tool(p, p.callID || p.id, p.tool, m.modelID, at, r.id);
      }
      if (said.length) c.user(said.join("\n"), at);
    }
  }),
};

// ------------------------------------------------------------------------------------------------ Pi: the form is the one used here
const pi = {
  find(home) {
    const out = [];
    for (const d of list(join(home, "agent", "sessions")).filter((x) => x.isDirectory())) for (const f of list(join(home, "agent", "sessions", d.name))) {
      if (!f.isFile() || !f.name.endsWith(".jsonl")) continue;
      try {
      const file = join(home, "agent", "sessions", d.name, f.name), s = statSync(file), [head, tail] = ends(file, s.size, 256 << 10), l = head.map(parse).filter(Boolean);
      const h = l.find((o) => o.type === "session"), first = l.map((o) => (o.message?.role === "user" ? own(words(o.message.content)) : "")).find(Boolean), name = [...l, ...tail.map(parse)].filter((o) => o?.type === "session_info" && o.name).at(-1)?.name;
      if (h?.id && first) out.push({ key: h.id, file, cwd: h.cwd || "", title: line1(name || first), at: s.mtimeMs, size: s.size });
      } catch {} // (one broken file does not hide the others)
    }
    return out;
  },
  async take(w, c) {
    const all = []; for await (const l of rows(w.file)) { const o = parse(l); if (o && o.type !== "session") all.push(o); }
    // (every line names the one before it; what the owner went back from is not part of the chat)
    let way = all;
    if (all.length && all.every((o) => o.id && "parentId" in o)) { const by = new Map(all.map((o) => [o.id, o])); way = []; for (let o = all.at(-1), n = 0; o && n <= all.length; o = by.get(o.parentId), n++) way.unshift(o); }
    for (const { message: m, timestamp, id } of way.filter((o) => o.type === "message" && o.message)) {
      const at = ms(m.timestamp) || ms(timestamp);
      if (m.role === "user") c.user(words(m.content), at);
      else if (m.role === "toolResult") c.result(m.toolCallId, words(m.content), m.isError, at);
      else if (m.role === "assistant") for (const b of blocks(m.content)) if (b.type === "text") c.text(b.text, m.model, at, id); else if (b.type === "toolCall") c.tool(b.id, b.name, b.arguments, m.model, at, id);
    }
  },
};
export const APPS = { claude, codex, opencode, pi };

/** one chat, written in the form it has here; its file bears the time of its last message, so it stands where it belongs in the list */
export async function take(w, dir) {
  const c = new Chat(); await APPS[w.app].take(w, c);
  const msgs = c.done();
  if (!msgs.length) throw new Error("nothing was said in it");
  const iso = (t) => new Date(t || w.at || Date.now()).toISOString();
  const id = w.to ? parse(readFileSync(w.to, "utf8").split("\n", 1)[0])?.id : randomUUID();
  const lost = c.left ? `Its first ${c.left.toLocaleString("en-US")} messages and older steps with tools` : "Its older steps with tools";
  if (c.short) msgs.unshift({ role: "user", content: [{ type: "text", text: `(This is a very long chat. ${lost} did not come along; all of it is still in ${NAMES[w.app]}.)` }], timestamp: msgs[0].timestamp });
  const out = [JSON.stringify({ type: "session", version: 3, id, timestamp: iso(msgs[0].timestamp), cwd: w.cwd, from: { app: w.app, key: w.key, cwd: w.was ?? w.cwd } })];
  for (const m of msgs) out.push(JSON.stringify({ type: "message", id: randomBytes(4).toString("hex"), timestamp: iso(m.timestamp), message: m }));
  const file = w.to || join(dir, `${iso(msgs[0].timestamp).replace(/[:.]/g, "-")}_${id}.jsonl`), part = file + ".part", t = (w.at || Date.now()) / 1000;
  writeFileSync(part, out.join("\n") + "\n"); utimesSync(part, t, t);
  return { id, file, part, said: msgs.length };
}

async function main() {
  const say = (o) => process.stdout.write(JSON.stringify(o) + "\n"), ask = JSON.parse(readFileSync(0, "utf8"));
  if (ask.op === "find") for (const [app, home] of Object.entries(ask.homes || {})) {
    if (!home || !APPS[app] || !existsSync(home)) continue;
    let chats = [], why;
    try { chats = await APPS[app].find(home); } catch (e) { why = e.message; }
    if (chats.length || why) say({ app, name: NAMES[app], chats: chats.map((c) => ({ ...c, at: Math.round(c.at) || 0 })).sort((a, b) => b.at - a.at), why });
  }
  if (ask.op === "take") for (const [n, w] of ask.want.entries()) {
    try { say({ n, app: w.app, key: w.key, title: w.title, ...(await take(w, ask.dir)) }); } catch (e) { say({ n, app: w.app, key: w.key, why: e.message }); }
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
