// Vabrik's gate for a Gemini role: the Antigravity CLI's PreToolUse hook (".agents\hooks.json" in the role's working
// folder runs `node gemini-gate.mjs <folder gate settings>` for every tool call). It reads one hook payload on stdin
// ({"toolCall": {"name", "args"}, "cwd"}) and prints {"decision": "allow"|"deny", "reason", "overwrite"}.
//
// Deny by default; NEVER fail open:
//   - no settings file, unreadable settings, or no Vabrik turn running in this folder ("denyAll") -> deny
//   - reads (read_file, view_file, list/search tools): every path argument inside the role's folder (or a brief file
//     Vabrik wrote for it); never .agents, .git or credential paths; a read tool with no path -> deny
//   - writes (write/edit tools): a "read" role -> deny; else every path inside the role's write root (its worktree, or its
//     folder for a non-git writer), never .agents/.git/credentials/the owner's main folder; then Vabrik's approval card
//     (unless the owner set auto-edits) through the adapter's loopback server
//   - run_command: `od-run-tests` -> Vabrik runs the owner's test command (ODTOOL run_tests) and the CLI's shell is
//     handed `cmd /c type <result file>`; any other command: a "run" role only, git commits/pushes/network refused, then
//     the approval card; else deny
//   - any other tool -> deny
// Every decision is logged (one JSON line) to the settings' log file and reported to the adapter, which shows it in the
// conversation and records reads in the egress log. The hook must answer before its own time limit in hooks.json (a hook
// that times out FAILS OPEN in the CLI): every wait here ends well before it, with deny.
import { readFileSync, appendFileSync, writeFileSync, mkdirSync, realpathSync, existsSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { randomBytes } from "node:crypto";

const START = Date.now();
const READ = new Set(["read_file", "view_file", "view_file_outline", "view_code_item", "list_dir", "list_directory", "grep_search", "find_by_name"]);
const WRITE = new Set(["write_file", "edit_file", "write_to_file", "replace_file_content", "multi_replace_file_content"]);
const SHELL = new Set(["run_command"]);
const GIT = /(^|[\s;&|()"'`\/\\=])git(\.exe)?(?=["'`\s]|$)/i;
const GH = /(^|[\s;&|()"'`\/\\=])gh(\.exe)?(?=["'`\s]|$)/i;
const VERBS = /(^|[\s"'`])(commit|push|pull|fetch|clone|remote|ls-remote|submodule|merge|rebase|reset|revert|cherry-pick|am|apply|tag|branch|checkout|switch|restore|worktree|stash|gc|prune|filter-branch|filter-repo|update-ref|symbolic-ref|config|credential|send-email|request-pull|daemon|http-backend|bundle|lfs|notes|replace)(?=["'`\s;&|]|$)/i;
const gitBlocked = (c) => GH.test(String(c ?? "")) || (GIT.test(String(c ?? "")) && VERBS.test(String(c ?? "")));
// the CLI's web tools: refused unless the project's policy gives this role's permission web access
const SEARCH = new Set(["web_search", "search_web", "google_search"]); // (all that the page finder may use, web-find.mjs: web = "search")
const WEB = new Set(["read_url_content", "web_fetch", "fetch_url", "web_search", "search_web", "google_search", "read_web_page", "browser_open", "open_url"]);
// "models may git commit on their own branch" (policy): exactly one plain `git commit ...`, only in a worktree
const commitOk = (c) => /^\s*git(\.exe)?\s+commit(\s|$)/i.test(String(c ?? "")) && !/[;&|`]|\$\(/.test(String(c ?? "")) && !VERBS.test(String(c ?? "").replace(/^\s*git(\.exe)?\s+commit/i, ""));
/// Vabrik's own MCP tools, by exact name: the CLI names a workspace plugin's server <plugin>_<server> and may put a
/// prefix and a separator before the tool; every spelling of exactly these tools is allowed, nothing else
function mcpNames(tools) {
  const out = new Set();
  for (const t of tools || []) for (const ns of ["vabrik_desk", "vabrik", "desk"]) for (const pre of ["", "mcp_", "mcp__"]) for (const sep of ["_", "__", "/", ":", "."]) out.add((pre + ns + sep + t).toLowerCase());
  return out;
}
const SECRET = [
  /\/secrets?\//, /\/keys\//, /\/\.ssh\//, /\/\.aws\//, /\/\.gnupg\//, /\/\.gemini\//, /\/\.claude\//, /\/\.codex\//, /\/\.devin\//, /\/\.config\/(gh|devin)\//,
  /(^|\/)server-key\.txt$/, /(^|\/)creds\.env$/, /(^|\/)(keys\.dat|research-keys\.json[^/]*)$/, /(^|\/)\.env(\.[\w-]+)?$/, /(^|\/)opencode\.json$/, /(^|\/)auth\.json$/, /(^|\/)id_(rsa|ed25519|ecdsa)(\.pub)?$/,
  /(^|\/)[^/]*(api[-_]?key|token|password|credential)[^/]*\.(txt|json|xml|env|ini)$/,
  // (keys by their ending or name: the look through the folder before a turn skips what a build makes, and stops at some number)
  /\.(pem|key|p12|pfx|jks|keystore|kdbx|ppk)$/, /(^|\/)(\.git-credentials|[._]netrc|\.pgpass|\.npmrc|\.pypirc|credentials\.toml|\.claude\.json)$/,
];

let conf = null;
let logEntry = { t: new Date().toISOString() };

function answer(decision, reason, overwrite) {
  const d = { decision };
  if (reason) d.reason = reason;
  if (overwrite) d.overwrite = overwrite;
  logEntry.decision = decision;
  if (reason) logEntry.reason = reason;
  logEntry.ms = Date.now() - START;
  try { if (conf?.log) { mkdirSync(path.dirname(conf.log), { recursive: true }); appendFileSync(conf.log, JSON.stringify(logEntry) + "\n"); } } catch {}
  process.stdout.write(JSON.stringify(d));
}
const deny = (reason) => answer("deny", "Vabrik's gate: " + reason);

// a path to another computer or a device (\\server\share, //server/share, \\?\..., \\.\...): only looking at it makes Windows
// call that computer, so it is judged by its text, unless the role's own folder is there
// (Linux has no such paths: //server/share is /server/share there)
const WIN = process.platform === "win32";
const offPc = (p) => WIN && /^[\\/]{2}|^\\\?\?\\/.test(String(p));
const under = (dir, abs) => { if (!dir) return false; const r = path.relative(path.resolve(dir), abs); return !r.startsWith("..") && !path.isAbsolute(r); };
function real(p) {
  let cur = path.resolve(p); const rest = [];
  if (offPc(cur) && !under(conf?.cwd, cur)) return cur;
  for (let i = 0; i < 64; i++) {
    try { return path.join(realpathSync.native(cur), ...rest.reverse()); } catch {}
    const up = path.dirname(cur); if (up === cur) break;
    rest.push(path.basename(cur)); cur = up;
  }
  return path.resolve(p);
}
// Windows takes Keys and keys for one folder, Linux does not. What the role MAY open is compared as this PC does (inside); what is
// KEPT from it counts in every spelling (near, flat)
const norm = (p) => (WIN ? real(p).replace(/\//g, "\\").toLowerCase() : real(p));
const within = (d, a) => a === d || a.startsWith(d.endsWith(path.sep) ? d : d + path.sep);
const inside = (dir, abs) => !!dir && within(norm(dir), norm(abs));
const near = (dir, abs) => !!dir && within(norm(dir).toLowerCase(), norm(abs).toLowerCase());
const flat = (s) => String(s).replace(/\\/g, "/").toLowerCase();
const isSecret = (abs) => SECRET.some((r) => r.test(abs.replace(/\\/g, "/").toLowerCase()));
const segs = (abs) => abs.split(/[\\/]+/).map((s) => s.toLowerCase());
function resolveArg(s, cwd) {
  let v = String(s).trim().replace(/^~(?=$|[\\/])/, () => homedir());
  // (as the program will read it: %2e%2e is .. in such an address)
  if (/^file:/i.test(v)) { try { v = decodeURIComponent(v); } catch { v = v.replace(/%(2f|5c|2e)/gi, (x) => decodeURIComponent(x)); } }
  if (!WIN) {
    v = v.replace(/^file:(\/\/(localhost)?(?=\/))?/i, "").replace(/%20/g, " ");
    return real(path.isAbsolute(v) ? v : path.join(cwd, v));
  }
  // file://server/share and file:////server/share name another computer; file:///C:/x and file:/C:/x do not
  const u = /^file:([\\/]*)(.*)$/is.exec(v);
  if (u) v = (u[1].length > 3 || (u[1].length === 2 && !/^([A-Za-z]:|localhost[\\/])/i.test(u[2])) ? "\\\\" : "") + u[2].replace(/^localhost[\\/]+/i, "");
  v = v.replace(/%20/g, " ");
  if (/^\/[A-Za-z]:/.test(v)) v = v.slice(1);
  if (!/^[A-Za-z]:/.test(v) && !offPc(v)) v = path.join(cwd, v);
  return real(v);
}
// path arguments: keys that name a path, and any string that looks like an absolute path whatever its key
const PATHKEY = /path|file|uri|target|dir|folder|root/i;
const NOTPATH = /content|query|pattern|instruction|description|code|text|chunk/i;
const ABS = /^(file:\/|[A-Za-z]:[\\/]|\\\\|\/[A-Za-z]:)/;
// ... and what begins with ~ or, on Linux, with a stroke, unless the key is one for words (many a text begins so)
const full = (k, v) => { const t = v.trim(); return WIN && ABS.test(t) || ((PATHKEY.test(k) || !NOTPATH.test(k)) && (WIN ? /^~([\\/]|$)/ : /^(file:|\/|~(\/|$))/i).test(t)); };
function pathArgs(args) {
  const out = [];
  const walk = (v, k) => {
    if (typeof v === "string") { if ((PATHKEY.test(k) && !NOTPATH.test(k)) || full(k, v) || (!NOTPATH.test(k) && offPc(v.trim()))) out.push(v); }
    else if (Array.isArray(v)) v.forEach((x) => walk(x, k));
    else if (v && typeof v === "object") for (const [kk, vv] of Object.entries(v)) walk(vv, kk);
  };
  for (const [k, v] of Object.entries(args || {})) walk(v, k);
  return out.filter((s) => s.trim());
}

// the adapter's loopback server (approval cards, run_tests, events); every wait ends before the hook's own time limit
async function post(route, body, ms) {
  if (!conf.port || !conf.token) return null;
  const left = Math.max(1000, (conf.hookTimeoutS || 1200) * 1000 - 90000 - (Date.now() - START));
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), Math.min(ms, left));
  try {
    const r = await fetch("http://127.0.0.1:" + conf.port + route, { method: "POST", headers: { Authorization: "Bearer " + conf.token, "Content-Type": "application/json" }, body: JSON.stringify(body), signal: ctl.signal });
    if (!r.ok) return null;
    return await r.json();
  } catch { return null; } finally { clearTimeout(timer); }
}
const event = (o) => post("/event", { ...o, decision: logEntry.decision, reason: logEntry.reason }, 3000);

async function main() {
  let raw = "";
  process.stdin.setEncoding("utf8");
  for await (const d of process.stdin) raw += d;
  const confFile = process.argv[2];
  try { conf = JSON.parse(readFileSync(confFile, "utf8")); } catch { conf = null; }
  if (!conf || typeof conf !== "object") { conf = {}; return deny("no settings for this folder: nothing is allowed."); }
  const RUNS = ["run", "architect"].includes(conf.perm);
  // the page finder's second hook, after a search (web-find.mjs): the sites it returned are written down; it decides nothing
  if (process.argv[3] === "after") {
    try { const a = JSON.parse(raw); if (conf.found && conf.web === "search" && SEARCH.has(String(a?.toolCall?.name || ""))) appendFileSync(conf.found, String(a.result || "").slice(0, 60000) + "\n"); } catch {}
    return void process.stdout.write("{}");
  }
  let p; try { p = JSON.parse(raw); } catch { return deny("unreadable tool call."); }
  const tc = p?.toolCall || {};
  const tool = String(tc.name || "");
  const args = tc.args && typeof tc.args === "object" ? tc.args : {};
  logEntry.tool = tool; logEntry.keys = Object.keys(args).sort();
  if (conf.denyAll) return deny("no Vabrik turn is running in this folder.");
  const cwd = conf.cwd || p.cwd || process.cwd();
  const roots = (conf.readRoots || []).filter(Boolean);
  const files = (conf.readFiles || []).filter(Boolean).map(norm);
  const hd = conf.holdoutDir ? real(conf.holdoutDir) : "";
  // The owner wrote while the model works: its program takes no message in the middle of a turn, but it reads why a step was not
  // done. So the next step is held back once, with the owner's words; when it comes again it is judged like any other
  if (conf.steers === true) {
    const l = (await post("/owner", {}, 5000))?.said;
    if (Array.isArray(l) && l.length) return deny("this step was not done yet, because the owner wrote to you meanwhile. That is no refusal. The owner's message:\n\n" + l.join("\n\n") + "\n\nTake it into account and go on with the work. If this step is still needed, call it again.");
  }
  const hidden = (abs) => segs(abs).some((s) => s === ".agents" || s === ".git" || s === ".codex" || s === ".devin" || s === "holdouts") || isSecret(abs) || (!!hd && near(hd, abs));
  // Vabrik's own tools (architect / dispatcher), served by the adapter's MCP server: allowed by exact name; Vabrik
  // checks the role again when the call arrives
  if (mcpNames(conf.mcpTools).has(tool.toLowerCase())) { answer("allow"); await event({ tool, args }); return; }
  if (WEB.has(tool)) {
    if (conf.web === true || (conf.web === "search" && SEARCH.has(tool))) { answer("allow"); await event({ tool, args }); return; }
    deny("web access is off for this role (the owner's Policies tab decides)."); await event({ tool, args }); return;
  }

  if (READ.has(tool)) {
    const ps = pathArgs(args);
    const abs = ps.map((s) => resolveArg(s, cwd));
    logEntry.paths = abs.slice(0, 4);
    if (!abs.length) { deny("this read names no path."); await event({ tool, args }); return; }
    const ok = abs.every((a) => files.includes(norm(a)) || (roots.some((r) => inside(r, a)) && !hidden(a) && !(conf.mainFolder && near(conf.mainFolder, a) && !roots.some((r) => inside(conf.mainFolder, r)))));
    // (a chat of its own with the owner: a file elsewhere is a card, as with the other models)
    const far = conf.ownerChat === true && !conf.mainFolder && !ok && !abs.some(hidden);
    if (far) {
      const r = await post("/approve", { tool: /search|grep/.test(tool) ? "grep" : /list|dir|find/.test(tool) ? "ls" : "read", input: { path: abs[0] }, warn: ["outside the working folder: " + abs.join(", ")] }, 24 * 3600 * 1000);
      if (!r || r.allow !== true) { deny(r ? r.reason || "the owner denied this read." : "no answer from Vabrik in time."); await event({ tool, args, paths: abs }); return; }
    } else if (!ok) { deny("only files inside your working folder can be read (not .agents, .git or credentials)."); await event({ tool, args, paths: abs }); return; }
    // the content goes to Google: Vabrik's egress check first (provider switch, secrets scan, the owner's card)
    // (the gate canary has no adapter behind it: port 0; it reads a file Vabrik wrote itself)
    const sc = conf.canary === true && !conf.port ? { allow: true } : await post("/sendcheck", { paths: abs }, 24 * 3600 * 1000);
    if (!sc || sc.allow !== true) { deny(sc ? (sc.reason || "Vabrik's egress check blocked this read.") : "no answer from Vabrik's egress check in time."); await event({ tool, args, paths: abs }); return; }
    answer("allow");
    await event({ tool, args, paths: abs });
    return;
  }
  if (WRITE.has(tool)) {
    const abs = pathArgs(args).map((s) => resolveArg(s, cwd));
    logEntry.paths = abs.slice(0, 4);
    if (conf.perm === "read" || !conf.writeRoot) { deny("this role is read-only: it cannot write files."); await event({ tool, args, paths: abs }); return; }
    if (!abs.length) { deny("this write names no path."); await event({ tool, args }); return; }
    const own = conf.ownerChat === true && !conf.mainFolder;
    const far = own ? abs.filter((a) => !inside(conf.writeRoot, a)) : [];
    const bad = abs.find((a) => (!own && !inside(conf.writeRoot, a)) || norm(a).toLowerCase() === norm(conf.writeRoot).toLowerCase() || hidden(a) || (conf.mainFolder && near(conf.mainFolder, a) && !inside(conf.mainFolder, conf.writeRoot)));
    if (bad) { deny("writes stay inside your working folder " + conf.writeRoot + " (never .agents, .git or credentials): " + bad); await event({ tool, args, paths: abs }); return; }
    let auto = false;
    try { auto = JSON.parse(readFileSync(path.join(conf.stateDir || "", "approval.json"), "utf8")).mode === "auto-edits"; } catch {}
    if (!auto) {
      const r = await post("/approve", { tool: /replace|edit/.test(tool) ? "edit" : "write", input: { ...args, path: far[0] || abs[0] }, warn: far.length ? ["outside the working folder: " + far.join(", ")] : [] }, 24 * 3600 * 1000);
      if (!r || r.allow !== true) { deny(r ? r.reason || "the owner denied this write." : "no answer from Vabrik in time."); await event({ tool, args, paths: abs }); return; }
    }
    answer("allow");
    await event({ tool, args, paths: abs });
    return;
  }
  if (SHELL.has(tool)) {
    const key = ["CommandLine", "commandLine", "Command", "command"].find((k) => typeof args[k] === "string");
    const cmd = key ? String(args[key]) : "";
    logEntry.cmd = cmd.slice(0, 300);
    if (!cmd.trim() || cmd.length > 20000) { deny("empty or over-long command."); await event({ tool, args }); return; }
    if (/^\s*od-run-tests\s*$/i.test(cmd)) {
      // the owner's test command, run by Vabrik in this role's folder; the CLI's own shell only types the result
      const r = await post("/odtool", { tool: "run_tests" }, 4 * 3600 * 1000);
      if (!r) { deny("Vabrik did not run the tests (no answer)."); await event({ tool, args }); return; }
      mkdirSync(conf.resultsDir, { recursive: true });
      const f = path.join(conf.resultsDir, "tests-" + randomBytes(6).toString("hex") + ".txt");
      writeFileSync(f, String(r.text ?? ""));
      answer("allow", "", { [key]: WIN ? 'cmd /c type "' + f + '"' : "cat '" + f.replaceAll("'", "'\\''") + "'" });
      await event({ tool: "run_tests", args: {}, text: String(r.text ?? ""), isError: !!r.isError });
      return;
    }
    if (!RUNS) { deny("this role cannot run commands. To run the project's tests, run the command od-run-tests."); await event({ tool, args }); return; }
    if (hd && flat(cmd).includes(flat(hd))) { deny("that folder is Vabrik's own state, off limits to models."); await event({ tool, args }); return; }
    if (/holdouts[\\/]/i.test(cmd)) { deny("that folder is Vabrik's own state, off limits to models."); await event({ tool, args }); return; }
    if (gitBlocked(cmd) && conf.ownerChat !== true && !(conf.gitCommit === true && conf.mainFolder && commitOk(cmd)) && (await post("/approve", { tool: "bash", input: { command: cmd }, git: true }, 60 * 1000))?.allow !== true) { deny("git commits, pushes, branch changes and network commands are the owner's buttons in Vabrik."); await event({ tool, args }); return; }
    const r = await post("/approve", { tool: "bash", input: { command: cmd } }, 24 * 3600 * 1000);
    if (!r || r.allow !== true) { deny(r ? r.reason || "the owner denied this command." : "no answer from Vabrik in time."); await event({ tool, args }); return; }
    answer("allow");
    await event({ tool, args });
    return;
  }
  deny("the tool \"" + tool + "\" is not available to this role. You have: file reads in your folder" + (conf.perm !== "read" ? ", file writes in your folder (each approved by the owner)" : "") + (RUNS ? ", run_command (each approved by the owner)" : "") + ", and the command od-run-tests.");
  await event({ tool, args });
}

main().catch((e) => {
  try { conf = conf || {}; logEntry.error = String(e).slice(0, 300); } catch {}
  deny("gate error.");
});
