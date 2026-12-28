// bringing chats over (extensions/bring.mjs), on made-up folders of the four programs: what is found, what comes along and what does not
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { spawnSync } from "node:child_process";
import { zstdCompressSync } from "node:zlib";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import { command, own, pretty } from "../extensions/bring.mjs";
let bad = 0, n = 0;
const ck = (what, ok, more = "") => { n++; if (!ok) bad++; console.log((ok ? "ok   " : "FAIL ") + what, ok ? "" : typeof more === "string" ? more : JSON.stringify(more).slice(0, 900)); };
const D = mkdtempSync(join(tmpdir(), "od-bring-")), home = (a) => join(D, a), OUT = join(D, "sessions"); mkdirSync(OUT);
const put = (f, rows, when) => { mkdirSync(dirname(f), { recursive: true }); const t = rows.map((r) => (typeof r === "string" ? r : JSON.stringify(r))).join("\n") + "\n"; writeFileSync(f, f.endsWith(".zst") ? zstdCompressSync(Buffer.from(t)) : t); if (when) utimesSync(f, when / 1000, when / 1000); };
const run = (o) => { const r = spawnSync(process.execPath, [fileURLToPath(new URL("../extensions/bring.mjs", import.meta.url))], { input: JSON.stringify(o), encoding: "utf8", maxBuffer: 1e8 }); if (r.status) console.log(r.stderr); return r.stdout.split("\n").filter(Boolean).map((l) => JSON.parse(l)).map((o) => { if (o.part) renameSync(o.part, o.file); return o; }); };
const T = Date.parse("2026-11-03T10:00:00Z"), at = (i) => new Date(T + i * 1000).toISOString();

// Claude Code
const A = "11111111-2222-4333-8444-555555555555", B = "11111111-2222-4333-8444-666666666666", cc = (type, i, message, more) => ({ type, timestamp: at(i), cwd: "D:\\my shop", sessionId: A, message, ...more });
const said = (id, ...content) => ({ id, role: "assistant", model: "claude-opus-5-6", content });
put(join(home("claude"), "projects", "D--my-shop", A + ".jsonl"), [
  { type: "queue-operation", operation: "enqueue", timestamp: at(0) }, cc("user", 0, { role: "user", content: "a note of the program" }, { isMeta: true }),
  cc("user", 1, { role: "user", content: [{ type: "text", text: "<ide_opened_file>shop.py is open</ide_opened_file>" }, { type: "text", text: "Fix the till <system-reminder>secret words</system-reminder>please" }, { type: "image", source: { data: "AAAA" } }] }),
  cc("assistant", 2, said("m1", { type: "thinking", thinking: "hidden thoughts" })), cc("assistant", 2, said("m1", { type: "text", text: "I look at it." })),
  cc("assistant", 3, said("m1", { type: "tool_use", id: "t1", name: "Read", input: { file_path: "D:\\my shop\\till.py" } })), cc("assistant", 3, said("m1", { type: "tool_use", id: "t2", name: "Bash", input: { command: "py test.py" } })),
  cc("user", 4, { role: "user", content: [{ type: "tool_result", tool_use_id: "t2", content: "1 failed", is_error: true }] }), cc("user", 5, { role: "user", content: [{ type: "tool_result", tool_use_id: "t1", content: [{ type: "text", text: "x".repeat(5000) }] }] }),
  cc("assistant", 6, said("s1", { type: "text", text: "a helper speaks" }), { isSidechain: true }), cc("user", 7, { role: "user", content: "This session is being continued" }, { isCompactSummary: true }),
  { type: "attachment", timestamp: at(7), attachment: { type: "queued_command", commandMode: "prompt", origin: { kind: "human" }, prompt: [{ type: "text", text: "And the tax" }] } }, cc("user", 7, { role: "user", content: "And the tax" }),
  { type: "attachment", timestamp: at(7), attachment: { type: "queued_command", commandMode: "prompt", origin: { kind: "peer" }, isMeta: true, prompt: "another chat speaks" } }, { type: "attachment", timestamp: at(7), attachment: { type: "queued_command", commandMode: "task-notification", prompt: "a task is done" } },
  cc("user", 7, { role: "user", content: "a program speaks" }, { origin: { kind: "task-notification" } }), "a broken line {", cc("assistant", 8, said("m2", { type: "tool_use", id: "t3", name: "Write", input: { file_path: "a", content: "y".repeat(9000) } })),
  cc("user", 9, { role: "user", content: "<command-name>/review</command-name><command-message>review</command-message><command-args>the till</command-args>" }), cc("user", 9, { role: "user", content: "<local-command-stdout>done</local-command-stdout>" }),
  cc("assistant", 10, said("m3", { type: "text", text: "All good." })), { type: "custom-title", customTitle: "The till", sessionId: A }]);
put(join(home("claude"), "projects", "D--my-shop", B + ".jsonl"), [cc("user", 1, { role: "user", content: "<task-notification>x</task-notification>" })]);
put(join(home("claude"), "projects", "D--my-shop", "agent-abc.jsonl"), [cc("user", 1, { role: "user", content: "a helper's task" })]);
put(join(home("claude"), ".credentials.json"), ["never read"]);
// Codex: the older form with what was typed noted apart, packed; the newer one without; a sub-agent's; one in the archive
const cx = (i, type, payload) => ({ timestamp: at(i), type, payload }), meta = (id, more) => cx(0, "session_meta", { id, timestamp: at(0), cwd: "D:\\game", originator: "codex_cli_rs", cli_version: "0.150.0", source: "cli", ...more });
const u = (i, text, more) => cx(i, "response_item", { type: "message", role: "user", content: [{ type: "input_text", text }], ...more }), a = (i, text) => cx(i, "response_item", { type: "message", role: "assistant", content: [{ type: "output_text", text }] });
const day = (h, d) => join(home("codex"), "sessions", "2026", "11", d, `rollout-2026-11-${d}T10-00-00-${h}.jsonl`);
put(day("c1", "03") + ".zst", [meta("c1"), cx(0, "turn_context", { cwd: "D:\\game", model: "gpt-6.3-astra" }), u(1, "<environment_context>\n<cwd>D:\\game</cwd>\n</environment_context>"), u(1, "typed by the program, no marks"), u(1, "Add a jump"), cx(1, "event_msg", { type: "user_message", message: "Add a jump", images: [] }),
  cx(2, "response_item", { type: "reasoning", summary: [{ type: "summary_text", text: "hidden" }] }), a(2, "On it."), cx(3, "response_item", { type: "function_call", name: "shell", arguments: JSON.stringify({ command: ["powershell.exe", "-Command", "cargo test"] }), call_id: "k1" }),
  cx(4, "response_item", { type: "function_call_output", call_id: "k1", output: JSON.stringify({ output: "2 passed", metadata: { exit_code: 1 } }) }), cx(5, "response_item", { type: "custom_tool_call", name: "apply_patch", call_id: "k2", input: "*** Begin Patch\n*** Update File: src/main.rs\n+jump\n*** End Patch" }), cx(5, "response_item", { type: "custom_tool_call_output", call_id: "k2", output: "Done!" }),
  a(6, "It jumps."), cx(7, "event_msg", { type: "user_message", message: "No, wrong" }), a(8, "Sorry."), cx(9, "event_msg", { type: "thread_rolled_back", num_turns: 1 }), cx(10, "event_msg", { type: "user_message", message: "Higher" }), a(11, "Higher now.")], T);
put(day("c2", "04"), [meta("c2"), u(1, "# AGENTS.md instructions for D:\\game\n\n<INSTRUCTIONS>\nx\n</INSTRUCTIONS>"), u(2, "What is this game?"), cx(3, "response_item", { type: "function_call", name: "exec_command", arguments: '{"cmd":"dir"}', call_id: "q" }), cx(3, "response_item", { type: "function_call_output", call_id: "q", output: [{ type: "input_text", text: "main.rs" }] }), cx(3, "response_item", { type: "web_search_call", action: { type: "search", query: "games" } }), a(4, "A runner.")], T + 9e7);
put(day("c3", "05"), [meta("c3", { source: { subagent: { thread_spawn: {} } } }), u(1, "a helper's task"), a(2, "x")]);
put(day("c5", "05"), [meta("c5"), u(1, "<environment_context>only</environment_context>")]);
put(join(home("codex"), "archived_sessions", "rollout-2026-10-01T10-00-00-c4.jsonl"), [meta("c4", { cwd: "D:\\old" }), u(1, "An old one"), a(2, "Yes.")], T - 9e9);
put(join(home("codex"), "session_index.jsonl"), [{ id: "c2", thread_name: "first name" }, { id: "c2", thread_name: "The runner" }]);
// OpenCode: both forms in one database; the newer one of a chat that is in both
mkdirSync(home("opencode"), { recursive: true }); const db = new DatabaseSync(join(home("opencode"), "opencode.db"));
db.exec("pragma journal_mode=wal; create table session(id text, parent_id text, directory text, title text, time_created int, time_updated int); create table message(id text, session_id text, time_created int, time_updated int, data text); create table part(id text, message_id text, session_id text, time_created int, time_updated int, data text);"
  + "create table session_v2(id text, parent_id text, directory text, title text, time_created int, time_updated int); create table session_message(id text, session_id text, type text, seq int, time_created int, time_updated int, data text); create table session_part(message_id text, session_id text, ordinal int, type text, call_id text, time_created int, time_updated int, data text)");
const ins = (t, ...v) => db.prepare(`insert into ${t} values(${v.map(() => "?").join()})`).run(...v.map((x) => (x && typeof x === "object" ? JSON.stringify(x) : x)));
ins("session", "s1", null, "D:/site", "Old form", T, T + 5); ins("session", "s1b", "s1", "D:/site", "A helper", T, T); ins("session", "s2", null, "D:/site", "old title", T, T);
ins("message", "a1", "s1", T, T, { role: "user" }); ins("part", "p1", "a1", "s1", T, T, { type: "text", text: "Make a page" }); ins("part", "p2", "a1", "s1", T, T, { type: "text", text: "by the program", synthetic: true });
ins("message", "a2", "s1", T + 1, T, { role: "assistant", modelID: "gpt-6.2-sol" }); ins("part", "p3", "a2", "s1", T, T, { type: "tool", tool: "write", callID: "w1", state: { status: "completed", input: { filePath: "D:/site/a.html" }, output: "ok" } }); ins("part", "p4", "a2", "s1", T, T, { type: "text", text: "Made." });
ins("session_v2", "s2", null, "D:/site", "New form", T, T + 9); ins("session_message", "b1", "s2", "user", 1, T, T, { text: "Change the colour" }); ins("session_message", "b2", "s2", "synthetic", 2, T, T, { text: "by the program" });
ins("session_message", "b3", "s2", "assistant", 3, T + 2, T, { model: { id: "claude-sonnet-5-6", providerID: "anthropic" }, content: [{ type: "text", text: "Blue." }, { type: "tool", id: "e1", name: "edit", state: { status: "error", input: { filePath: "D:/site/a.css" }, error: { message: "no such file" } } }] });
// Pi: a chat the owner went back in
const pe = (id, parentId, message) => ({ type: "message", id, parentId, timestamp: at(1), message });
put(join(home("pi"), "agent", "sessions", "--D--x--", "1.jsonl"), [{ type: "session", version: 3, id: "pi-1", cwd: "D:\\x" }, pe("1", null, { role: "user", content: "One" }), pe("2", "1", { role: "assistant", model: "qwen4", content: [{ type: "text", text: "wrong way" }] }), pe("3", "1", { role: "assistant", model: "qwen4", content: [{ type: "text", text: "right way" }] })]);

const homes = Object.fromEntries(["claude", "codex", "opencode", "pi"].map((x) => [x, home(x)])), found = run({ op: "find", homes }), of = (x) => found.find((f) => f.app === x)?.chats ?? [];
ck("the four programs are found", found.map((f) => f.name).join() === "Claude Code,Codex,OpenCode,Pi", found);
ck("Claude Code: the chat with its own title; none without a word of the owner's, none of a helper", of("claude").length === 1 && of("claude")[0].title === "The till" && of("claude")[0].cwd === "D:\\my shop" && of("claude")[0].at === T + 10000, of("claude"));
ck("Codex: packed, plain and from the archive, newest first; none of a sub-agent, none without a word of the owner's", of("codex").map((c) => c.title).join() === "The runner,Add a jump,An old one", of("codex"));
ck("OpenCode: both forms, the newer one of a chat that has both, no helper's", of("opencode").map((c) => c.title).join() === "New form,Old form" && of("opencode")[0].cwd === "D:\\site", of("opencode"));
ck("Pi: its chats", of("pi").length === 1 && of("pi")[0].title === "One", of("pi"));
ck("a program that is not here is not named", run({ op: "find", homes: { claude: join(D, "nowhere"), codex: "" } }).length === 0);

const want = found.flatMap((f) => f.chats.map((c) => ({ app: f.app, ...c }))), before = readFileSync(want[0].file, "utf8"), got = run({ op: "take", dir: OUT, want });
ck("each is written", got.length === want.length && got.every((g) => g.file && existsSync(g.file)), got);
const chat = (t) => { const g = got.find((x) => x.title === t), l = readFileSync(g.file, "utf8").trim().split("\n").map((x) => JSON.parse(x)); return { g, head: l[0], m: l.slice(1).map((x) => x.message), all: JSON.stringify(l) }; };
const short = (m) => m.map((x) => x.role[0] + ":" + x.content.map((b) => b.text?.slice(0, 40) ?? `[${b.name} ${b.arguments.path ?? b.arguments.file_path ?? b.arguments.command ?? b.arguments.query ?? ""}]`).join("|"));
let c = chat("The till");
ck("Claude Code: what was said and done, in order", JSON.stringify(short(c.m)) === JSON.stringify(["u:Fix the till please\n(a picture)", "a:I look at it.|[read D:\\my shop\\till.py]|[bash py test.py]", "t:" + "x".repeat(40), "t:1 failed", "u:And the tax", "a:[write a]", "t:(no answer was kept)", "u:/review the till", "a:All good."]), short(c.m));
ck("nothing the program put between the lines, no thoughts, no helper", !/another chat speaks|a task is done|a program speaks|secret words|hidden thoughts|helper speaks|shop\.py is open|being continued|a note of the program|AAAA/.test(c.all), c.all);
ck("long answers of tools and long files are cut", c.m[2].content[0].text.length < 2100 && c.m[5].content[0].arguments.content.length < 4100 && c.m[5].content[0].arguments.content.includes("more letters left out"));
ck("a failed tool stays one, every call has its answer right behind it", c.m[3].isError && c.m[2].toolCallId === "t1" && c.m[3].toolCallId === "t2" && c.m[1].stopReason === "toolUse" && c.m[8].stopReason === "stop");
ck("the answers say which model it was, and that it was elsewhere", c.m[1].provider === "import" && c.m[1].model === "Claude Opus 5.6");
ck("the head: a number of its own, the folder, where it came from", c.head.type === "session" && c.head.id === c.g.id && c.head.id !== A && c.head.cwd === "D:\\my shop" && c.head.from.key === A && c.g.said === 9, c.head);
ck("its file has the time of its last message", Math.abs(statSync(c.g.file).mtimeMs - (T + 10000)) < 2000);
ck("the program's own file is untouched", readFileSync(want[0].file, "utf8") === before);
c = chat("Add a jump");
ck("Codex, packed: what was typed, commands, patches; not what was taken back", JSON.stringify(short(c.m)) === JSON.stringify(["u:Add a jump", "a:On it.", "a:[bash cargo test]", "t:2 passed", "a:[edit src/main.rs]", "t:Done!", "a:It jumps.", "u:Higher", "a:Higher now."]), short(c.m));
ck("Codex: a command that failed, the model's name", c.m[3].isError && c.m[1].model === "GPT-6.3 Astra", c.m[1]);
c = chat("The runner"); ck("Codex, the newer form", JSON.stringify(short(c.m)) === JSON.stringify(["u:What is this game?", "a:[bash dir]", "t:main.rs", "a:[web_search games]", "t:", "a:A runner."]), short(c.m));
c = chat("Old form"); ck("OpenCode, the older form", JSON.stringify(short(c.m)) === JSON.stringify(["u:Make a page", "a:[write D:/site/a.html]", "t:ok", "a:Made."]) && c.m[1].model === "GPT-6.2 Sol", short(c.m));
c = chat("New form"); ck("OpenCode, the newer form", JSON.stringify(short(c.m)) === JSON.stringify(["u:Change the colour", "a:Blue.|[edit D:/site/a.css]", "t:no such file"]) && c.m[2].isError, short(c.m));
c = chat("One"); ck("Pi: only the way that was gone", JSON.stringify(short(c.m)) === JSON.stringify(["u:One", "a:right way"]), short(c.m));

// again, after it went on over there; and a very long one
put(join(home("pi"), "agent", "sessions", "--D--x--", "1.jsonl"), [{ type: "session", version: 3, id: "pi-1", cwd: "D:\\x" }, ...Array.from({ length: 5000 }, (_, i) => pe(String(i + 1), i ? String(i) : null, i % 2 ? { role: "assistant", model: "qwen4", content: [{ type: "text", text: "answer " + i }] } : { role: "user", content: "question " + i }))]);
const g2 = run({ op: "take", dir: OUT, want: [{ ...want.find((w) => w.app === "pi"), to: c.g.file }] })[0], l2 = readFileSync(c.g.file, "utf8").trim().split("\n").map((x) => JSON.parse(x));
ck("a chat that went on over there is written into the same place", g2.file === c.g.file && g2.id === c.g.id && l2[0].id === c.g.id, g2);
ck("of a very long one the newest part, and it says so", l2.length === 2002 && l2[1].message.content[0].text === "(This is a very long chat. Its first 3,000 messages and older steps with tools did not come along; all of it is still in Pi.)" && l2.at(-1).message.content[0].text === "answer 4999", [l2.length, l2[1].message.content[0].text]);
put(join(home("pi"), "agent", "sessions", "--D--x--", "1.jsonl"), [{ type: "session", version: 3, id: "pi-1", cwd: "D:\\x" }, pe("0", null, { role: "user", content: "the very first words" }), ...Array.from({ length: 3000 }, (_, i) => pe(String(i + 1), String(i), i % 2 ? { role: "toolResult", toolCallId: "c" + (i - 1), content: [{ type: "text", text: "out" }] } : { role: "assistant", model: "qwen4", content: [...(i % 100 ? [] : [{ type: "text", text: "step " + i }]), { type: "toolCall", id: "c" + i, name: "read", arguments: { path: "f" + i } }] }))]);
run({ op: "take", dir: OUT, want: [{ ...want.find((w) => w.app === "pi"), to: c.g.file }] }); const l3 = readFileSync(c.g.file, "utf8").trim().split("\n").map((x) => JSON.parse(x).message).slice(1);
ck("a long chat of many steps keeps all that was said, and its newest steps whole", l3[0].content[0].text.startsWith("(This is a very long chat. Its older steps with tools did not") && l3[1].content[0].text === "the very first words" && l3[2].content.map((b) => b.text).join() === Array.from({ length: 20 }, (_, i) => "step " + i * 100).join() && l3.length === 1003 && l3[3].content.at(-1).name === "read" && l3.at(-1).role === "toolResult" && l3.every((m, i) => m.role !== "toolResult" || l3[i - 1].content.some((b) => b.id === m.toolCallId)), [l3.length, l3[2], l3[3]]);
const no = run({ op: "take", dir: OUT, want: [{ app: "claude", key: "x", file: join(D, "gone.jsonl"), cwd: "", title: "x", at: 1 }, { ...want[0] }] });
ck("one that cannot be read does not stop the others", no[0].why && no[1].id, no);
ck("small things", own("<system-reminder>a</system-reminder> hi") === "hi" && own("<b>bold</b>") === "<b>bold</b>" && own("[Request interrupted by user]") === "" && command(["bash", "-lc", "ls -l"]) === "ls -l" && command(["git", "status"]) === "git status" && pretty("claude-haiku-5-5-20260901") === "Claude Haiku 5.5" && pretty("openai/gpt-6-luna") === "GPT-6 Luna" && pretty("qwen4") === "qwen4");
db.close(); rmSync(D, { recursive: true, force: true });
console.log(bad ? `bring-test: ${bad} FAILED` : `bring-test: ALL PASS (${n})`); process.exit(bad ? 1 : 0);
