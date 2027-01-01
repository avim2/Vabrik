// The file tools Vabrik gives to a CLI that has none of its own here (codex-rpc.mjs): read, ls, find, grep, edit, write
// and one command. They only do the work: whether a call is allowed is decided before (shared.mjs `judge`, the approval
// card), and `skip(path)` keeps withheld files, .git and credential files out of every listing and search. A search never
// follows a link, so it cannot leave its folder.
import { isUtf8 } from "node:buffer";
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, readdirSync, statSync, mkdirSync, existsSync } from "node:fs";
import path from "node:path";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { fileURLToPath } from "node:url";
import { WIN, group, killAll } from "./procs.mjs";

const MAX_TEXT = 100_000, MAX_LINES = 2000, MAX_LINE = 2000, MAX_FILE = 20 * 1024 * 1024, MAX_HITS = 200, MAX_FOUND = 1000, MAX_WALK = 200_000;
const HEAVY = new Set(["node_modules", ".git", "__pycache__", ".venv", "target"]);
const bad = (text) => ({ text, isError: true });
const binary = (b) => b.subarray(0, 8000).includes(0);

export function readText(abs, a) {
  const st = statSync(abs);
  if (st.isDirectory()) return bad("That is a folder; use ls.");
  if (st.size > MAX_FILE) return bad("That file is too large to read (" + Math.round(st.size / 1048576) + " MB). Use grep.");
  const b = readFileSync(abs);
  if (binary(b)) return bad("That is not a text file (" + st.size + " bytes).");
  const lines = b.toString("utf8").split("\n"), from = Math.max(1, Math.floor(Number(a?.offset) || 1)), want = Math.min(MAX_LINES, Math.max(1, Math.floor(Number(a?.limit) || MAX_LINES)));
  let t = "", i = from - 1;
  if (i >= lines.length) return bad("The file has " + lines.length + " lines.");
  for (; i < lines.length && i < from - 1 + want; i++) {
    const l = lines[i].length > MAX_LINE ? lines[i].slice(0, MAX_LINE) + " ...(line cut)" : lines[i];
    if (t.length + l.length > MAX_TEXT) break;
    t += (t || i > from - 1 ? "\n" : "") + l;
  }
  if (i < lines.length) t += "\n(lines " + from + " to " + i + " of " + lines.length + "; go on with offset " + (i + 1) + ")";
  return { text: t };
}

export function list(abs, skip) {
  const d = readdirSync(abs, { withFileTypes: true }).filter((e) => !skip(path.join(abs, e.name)));
  const names = d.map((e) => e.name + (e.isDirectory() ? "/" : e.isSymbolicLink() ? " (link)" : "")).sort((x, y) => x.localeCompare(y));
  return { text: names.length ? names.slice(0, MAX_FOUND).join("\n") + (names.length > MAX_FOUND ? "\n(" + (names.length - MAX_FOUND) + " more)" : "") : "(empty folder)" };
}

export function edit(abs, a) {
  let old = String(a.old_string ?? ""), neu = String(a.new_string ?? "");
  if (!old) return bad("old_string is empty. Use write to create a file.");
  const b = readFileSync(abs);
  if (binary(b)) return bad("That is not a text file.");
  const s = b.toString("utf8");
  // (written back as UTF-8, every letter of another encoding in it would be lost)
  if (!Buffer.from(s, "utf8").equals(b)) return bad("That file is not UTF-8, so edit would damage its letters. Change it with a command that keeps its encoding.");
  // a file with Windows line ends, quoted with plain ones: matched and written with its own
  if (!s.includes(old) && s.includes("\r\n") && !old.includes("\r")) { old = old.replace(/\n/g, "\r\n"); neu = neu.replace(/\r?\n/g, "\r\n"); }
  // (and so does a new text that takes the place of one line)
  else if (!/(^|[^\r])\n/.test(old) && 2 * s.split("\r\n").length > s.split("\n").length) neu = neu.replace(/\r?\n/g, "\r\n");
  const n = s.split(old).length - 1;
  if (!n) return bad("old_string was not found in the file. Read it again and quote it exactly.");
  if (n > 1 && a.replace_all !== true) return bad("old_string appears " + n + " times. Quote more of the text around it, or set replace_all.");
  writeFileSync(abs, a.replace_all === true ? s.split(old).join(neu) : s.replace(old, () => neu));
  return { text: "Changed " + (a.replace_all === true ? n + " places" : "1 place") + " in " + abs };
}
export function write(abs, a) {
  if (typeof a.content !== "string") return bad("content is missing");
  if (existsSync(abs) && statSync(abs).isDirectory()) return bad("That is a folder.");
  const was = existsSync(abs);
  mkdirSync(path.dirname(abs), { recursive: true });
  writeFileSync(abs, a.content);
  return { text: (was ? "Replaced " : "Created ") + abs + " (" + Buffer.byteLength(a.content) + " bytes)" };
}

/// one command, its whole process tree ended at the time limit; `running` holds the ids for a stop from outside, and `running.left` those
/// of what a command left running on purpose (`npm start &`): that goes on until Stop, or until the chat's program ends
export function run(command, o) {
  const limit = Math.min(600, Math.max(1, Number(o.seconds) || 120));
  return new Promise((done) => {
    const opt = { cwd: o.cwd, env: o.env, windowsHide: true, detached: !WIN, stdio: ["ignore", "pipe", "pipe"] };
    const p = o.bash ? spawn(o.bash, ["-c", command], opt) : spawn(process.env.ComSpec || "cmd.exe", ["/d", "/s", "/c", "\"" + command + "\""], { ...opt, windowsVerbatimArguments: true });
    let head = "", tail = "", cut = 0, late = false, over = false;
    // (the shell is done, but what it left running holds its output open: a moment for the last words, and no longer)
    let rest = null, till = 0, gone = null;
    const drain = () => { clearTimeout(rest); rest = setTimeout(() => { p.stdout.destroy(); p.stderr.destroy(); end(gone); }, Math.max(0, Math.min(300, till - Date.now()))); };
    const eat = (d) => {
      if (till) drain();
      let t = d.toString("utf8");
      if (head.length < MAX_TEXT / 5) { const k = t.slice(0, MAX_TEXT / 5 - head.length); head += k; t = t.slice(k.length); }
      tail += t;
      if (tail.length > MAX_TEXT / 5) { cut += tail.length - MAX_TEXT / 5; tail = tail.slice(-MAX_TEXT / 5); }
    };
    const end = (code, e) => {
      if (over) return; over = true;
      clearTimeout(timer); clearTimeout(rest); o.running?.delete(p.pid);
      if (p.pid && !late && group(p.pid)) o.running?.left?.add(p.pid);
      const text = head + (cut ? "\n(" + cut + " characters left out)\n" : "") + tail;
      if (e) return done(bad("The command did not start: " + e));
      done({ text: (late ? "Stopped after " + limit + " seconds.\n" : "Exit code " + code + "\n") + (text.trim() ? text : "(no output)"), isError: late || code !== 0 });
    };
    const timer = setTimeout(() => { late = true; killAll(p.pid); }, limit * 1000);
    if (p.pid) o.running?.add(p.pid);
    // (a letter that falls between two pieces stays whole)
    p.stdout.setEncoding("utf8").on("data", eat); p.stderr.setEncoding("utf8").on("data", eat);
    p.on("error", (e) => end(null, e)); p.on("close", (c) => end(c));
    p.on("exit", (c) => { gone = c; till = Date.now() + 2000; drain(); });
  });
}

// ---------------------------------------------------------------- find and grep: in a worker, so that a pattern that never ends can be stopped
function globRe(g) {
  let s = "";
  for (let i = 0; i < g.length; i++) {
    const c = g[i];
    if (c === "*") {
      if (g[i + 1] === "*") { i++; if (g[i + 1] === "/") { i++; s += "(?:.*/)?"; } else s += ".*"; }
      else s += "[^/]*";
    } else if (c === "?") s += "[^/]";
    else if (c === "{") { const j = g.indexOf("}", i); if (j < 0) { s += "\\{"; continue; } s += "(?:" + g.slice(i + 1, j).split(",").map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/\\\*/g, "[^/]*")).join("|") + ")"; i = j; }
    else s += c.replace(/[.+^$()|[\]\\}]/g, "\\$&");
  }
  return new RegExp("^" + s + "$", "i");
}
/// a pattern without a folder matches the name anywhere, one with a folder the path from the search's root
const matcher = (g) => { const p = String(g).replace(/\\/g, "/").replace(/^\.\//, ""), re = globRe(p); return p.includes("/") ? (rel) => re.test(rel) : (rel) => re.test(rel.split("/").pop()); };

/// `q.raw`: what was found as it is (search.ts), instead of as text; `q.most`: how many lines or files at most
export async function search(q, skip) {
  if (typeof q.pattern !== "string" || !q.pattern) return bad("pattern is missing");
  if (q.kind === "grep") { try { new RegExp(q.pattern); } catch (e) { return bad("That is not a valid regular expression: " + e.message); } }
  const w = new Worker(fileURLToPath(import.meta.url), { workerData: q });
  return await new Promise((done) => {
    const timer = setTimeout(() => { done(bad("The search took longer than 30 seconds and was stopped. Use a simpler pattern or a smaller folder.")); w.terminate(); }, 30000);
    const end = (r) => { clearTimeout(timer); done(r); w.terminate(); };
    // the worker asks about each file before it opens or names it
    w.on("message", (m) => { if (m.ask) w.postMessage(m.ask.map((f) => skip(f))); else end(m); });
    w.on("error", (e) => end(bad(String(e.message || e))));
  });
}
async function work(q) {
  const asked = [];
  parentPort.on("message", (a) => asked.shift()(a));
  const allowed = async (fs) => { if (!fs.length) return []; const a = await new Promise((r) => { asked.push(r); parentPort.postMessage({ ask: fs }); }); return fs.filter((_, i) => !a[i]); };
  const st = statSync(q.root), root = st.isDirectory() ? q.root : path.dirname(q.root), show = (f) => { const r = path.relative(q.base, f); return (r.startsWith("..") || path.isAbsolute(r) ? f : r).replace(/\\/g, "/"); };
  const fits = q.kind === "find" ? matcher(q.pattern) : q.glob ? matcher(q.glob) : () => true;
  // (what was not searched is told: "nothing found" would be more than is known)
  const hits = []; let seen = 0, more = false, looked = 0, large = 0, shut = 0, long = 0;
  const most = Math.min(q.kind === "grep" ? 1000 : 5000, Math.max(1, q.most || (q.kind === "grep" ? MAX_HITS : MAX_FOUND)));
  const re = q.kind === "grep" ? new RegExp(q.pattern, q.ignoreCase ? "i" : "") : null;
  const grep = (f) => {
    let b; try { if (statSync(f).size > MAX_FILE) { large++; return; } b = readFileSync(f); } catch { shut++; return; }
    // (UTF-16, as Windows PowerShell writes it, and the other way round. What is no UTF-8 is an older file of Windows)
    const wide = b[0] === 0xff && b[1] === 0xfe ? "utf-16le" : b[0] === 0xfe && b[1] === 0xff ? "utf-16be" : "";
    if (!wide && binary(b)) return;
    looked++;
    const ls = new TextDecoder(wide || (isUtf8(b) ? "utf-8" : "windows-1252")).decode(b).replace(/^\ufeff/, "").split(/\r?\n/);
    for (let i = 0; i < ls.length; i++) {
      const l = ls[i].slice(0, MAX_LINE), m = re.exec(l);
      if (!m) { long += ls[i].length > MAX_LINE ? 1 : 0; continue; }
      if (hits.length >= most) { more = true; return; }
      // (far behind in a long line: the part around it)
      const t = (m.index > 200 ? "..." + l.slice(m.index - 60) : l).trim().slice(0, 400);
      hits.push(q.raw ? { file: show(f), line: i + 1, text: t } : show(f) + ":" + (i + 1) + ": " + t);
    }
  };
  const dirs = st.isDirectory() ? [root] : [];
  if (!st.isDirectory()) for (const f of await allowed([q.root])) re ? grep(f) : hits.push(show(f));
  while (dirs.length && !more && seen < MAX_WALK) {
    const d = dirs.shift(); let es; try { es = readdirSync(d, { withFileTypes: true }); } catch { continue; }
    es.sort((x, y) => x.name.localeCompare(y.name)); seen += es.length;
    const files = [];
    for (const e of es) {
      const f = path.join(d, e.name);
      if (e.isDirectory()) { if (!HEAVY.has(e.name)) dirs.push(f); }
      else if (e.isFile() && fits(path.relative(root, f).replace(/\\/g, "/"))) files.push(f);
    }
    for (const f of await allowed(files)) {
      if (re) grep(f); else if (hits.length >= most) more = true; else hits.push(show(f));
      if (more) break;
    }
  }
  const n = hits.length, many = (n, one, more) => n + " " + (n === 1 ? one : more);
  const not = [large && many(large, "file is", "files are") + " larger than " + MAX_FILE / 1048576 + " MB", shut && many(shut, "file", "files") + " could not be opened", long && many(long, "line is", "lines are") + " longer than " + MAX_LINE + " letters (searched up to there)",
    !more && dirs.length && "there are more than " + MAX_WALK + " files and folders (give a path further in)"].filter(Boolean);
  const note = not.length ? "\n(Not searched: " + not.join("; ") + ".)" : "";
  if (q.raw) return parentPort.postMessage({ hits, more, looked, note });
  parentPort.postMessage({ text: (n ? hits.join("\n") + (more ? "\n(more than " + n + "; narrow the search)" : "") : "Nothing found.") + note });
}
if (!isMainThread && workerData?.root) work(workerData).catch((e) => parentPort.postMessage(bad(String(e.message || e))));
