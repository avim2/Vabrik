// Vabrik git guard. Loaded before approve.ts into every project session (orchestrator and sub-agents).
// Commits, pushes and git network / history commands are the owner's buttons in Vabrik, never a model's: a shell
// command that runs git (or gh) with such a subcommand is blocked without asking, unless the chat is on Auto+ (Vabrik answers that,
// src\\freedom.rs git_too; then the command goes on to approve.ts like any other), and so is a file tool aimed inside a
// .git folder (config, hooks, refs). A writer sub-agent in its own worktree (OD_MAIN_FOLDER set) is also kept out of the main
// project folder: file tools aimed there are blocked with the matching path in its own copy. Read-only git (status, diff, log, show, blame, grep) still goes to the approval card.
import * as fs from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SHELL = new Set(["bash", "powershell"]);
const FILES = new Set(["read", "write", "edit", "grep", "find", "ls"]);
const GIT = /(^|[\s;&|()"'`\/\\=])git(\.exe)?(?=["'`\s]|$)/i;
const GH = /(^|[\s;&|()"'`\/\\=])gh(\.exe)?(?=["'`\s]|$)/i;
const VERBS = /(^|[\s"'`])(commit|push|pull|fetch|clone|remote|ls-remote|submodule|merge|rebase|reset|revert|cherry-pick|am|apply|tag|branch|checkout|switch|restore|worktree|stash|gc|prune|filter-branch|filter-repo|update-ref|symbolic-ref|config|credential|send-email|request-pull|daemon|http-backend|bundle|lfs|notes|replace)(?=["'`\s;&|)]|$)/i;

/** programs that only look for or print the words behind them: git in those words is a text. Not where something else may run them (a pipe into anything that does more than look, $( ), backticks) */
const SAYS = /^\s*(?:grep|egrep|fgrep|rg|findstr|select-string|sls|echo|printf|write-output|write-host)\b/i;
const RUNS = /[`]|\$\(|[<>]\(|--pre\b|(?<!\|)\|(?!\|)(?!\s*(?:grep|egrep|fgrep|rg|head|tail|wc|sort|uniq|less|more|cat|cut|select-object|select-string|findstr|measure-object)\b)/i;
/** the command without its parts that only look or print. Quotes keep a separator inside of a text together; quotes that only cut a word are taken away first (g'i't) */
function acting(c: string): string {
  if (RUNS.test(c)) return c;
  const parts = c.match(/(?:"(?:\\.|[^"\\])*"|'[^']*'|[^;&|\n"'])+|["']/g) ?? [c];
  return parts.filter((p) => !SAYS.test(p)).join("\n");
}
const plainly = (c: string) => {
  const t = c.replace(/(?<=[^\s"'=])(["'])([^"'\s]*)\1|(["'])([^"'\s]*)\3(?=[^\s"';&|])/g, "$2$4");
  return process.platform === "win32" ? t : t.replace(/\\(?=[a-z])/gi, "");
};

export function gitBlocked(command: string, allowCommit = false): boolean {
  const whole = String(command ?? "");
  // (what --grep looks for in the history is a text as well)
  const c = acting(whole).replace(/--grep(?:=|\s+)(?:"[^"]*"|'[^']*'|[^\s;&|]+)/g, "");
  {
    const p = plainly(c);
    if (p !== c && (GH.test(p) || (GIT.test(p) && VERBS.test(p))) && !(allowCommit && /^\s*git(\.exe)?\s+commit(\s|$)/i.test(c))) return true;
  }
  if (GH.test(c)) return true;
  if (!GIT.test(c)) return false;
  // policy "models may git commit on their own branch" (Vabrik sets OD_GIT_COMMIT=1 only for a sub-agent in its own
  // worktree): exactly one plain `git commit ...` with no other git verb, no chaining; push is never allowed
  if (allowCommit && /^\s*git(\.exe)?\s+commit(\s|$)/i.test(c) && !/[;&|`]|\$\(/.test(c)) {
    const rest = c.replace(/^\s*git(\.exe)?\s+commit/i, "");
    return VERBS.test(rest);
  }
  return VERBS.test(c);
}

/// Vabrik's holdout checks (state\holdouts) are never readable by a model: a file tool or command naming that folder is blocked
export function holdoutHit(text: string, dir: string | undefined): boolean {
  if (!dir) return false;
  const norm = (s: string) => String(s ?? "").replace(/\//g, "\\").toLowerCase();
  const d = norm(path.resolve(dir));
  const t = norm(text);
  return t.includes(d) || t.includes("holdouts\\") || t.includes("holdouts/");
}

/// the file a tool will really open: the tools take a leading @ away and read ~, file:// and /c/ their own way (pi's
/// utils/paths.js), while the checks here and the approval card read the path as it is written
function toolPath(cwd: string, raw: string): string {
  let p = raw.replace(/[\u00A0\u2000-\u200A\u202F\u205F\u3000]/g, " ").replace(/^@/, "");
  const sh = process.platform === "win32" && !p.includes("\\") && !p.startsWith("//") ? /^\/(?:mnt\/|cygdrive\/)?([a-z])(?:\/(.*))?$/i.exec(p) : null;
  if (sh) p = sh[1] + ":\\" + (sh[2] ?? "");
  if (/^~(?=$|[\\/])/.test(p)) p = homedir() + p.slice(1);
  if (/^file:\/\//.test(p)) { try { p = fileURLToPath(p); } catch { return ""; } }
  return path.resolve(cwd, p);
}
/// a path to another computer or a device (\\server\share, //server/share, \\?\..., \\.\...). Only looking at such a file
/// makes Windows call that computer and sign in to it, and the approval card looks first, so it is blocked here before
/// anything touches it. A working folder the owner keeps on another computer stays open
export function offPc(cwd: string, abs: string): boolean {
  if (!/^([\\/]{2}|\\\?\?\\)/.test(abs)) return false;
  const rel = path.relative(path.resolve(cwd), abs);
  return rel.startsWith("..") || path.isAbsolute(rel);
}

/** the place as it is written, and where it really is: the nearest folder that is there, through links and Windows' short names */
function dotGit(p: string): boolean {
  const git = (t: string) => t.split(/[\\/]+/).some((s) => s.toLowerCase().replace(/[. ]+$/, "").replace(/::?\$.*$/, "") === ".git");
  const full = path.resolve(p);
  if (git(full)) return true;
  for (let at = full, i = 0; i < 64; i++) {
    try { return git(fs.realpathSync.native(at)); } catch {}
    const up = path.dirname(at);
    if (up === at) return false;
    at = up;
  }
  return false;
}

export default function (pi: any) {
  pi.on("tool_call", async (event: any, ctx: any) => {
    const name: string = event.toolName;
    const input = event.input ?? {};
    const hd = process.env.OD_HOLDOUT_DIR;
    const raw0 = input.path ?? input.file_path;
    if ((SHELL.has(name) && holdoutHit(input.command, hd)) || (FILES.has(name) && typeof raw0 === "string" && raw0 && holdoutHit(path.resolve(ctx.cwd, raw0), hd))) {
      return { block: true, reason: "Blocked by Vabrik: that folder is Vabrik's own state, off limits to models." };
    }
    if (SHELL.has(name) && gitBlocked(input.command, process.env.OD_GIT_COMMIT === "1" && !!process.env.OD_MAIN_FOLDER)) {
      const q = { id: "git", tool: name, input: { command: input.command }, cwd: ctx.cwd, warn: [], git: true };
      let may = false;
      try { may = !!ctx.hasUI && (await ctx.ui.select("H1APPROVE:" + JSON.stringify(q), ["Allow", "Deny"])) === "Allow"; } catch {}
      if (!may) return { block: true, reason: "Blocked by Vabrik: git commits, pushes, branch changes and network commands are the owner's buttons in Vabrik, not a tool for models. Report what should be committed instead." };
    }
    const raw = input.path ?? input.file_path;
    if (FILES.has(name) && typeof raw === "string" && raw) {
      const real = toolPath(ctx.cwd, raw);
      if (raw !== raw.trim()) return { block: true, reason: "Blocked by Vabrik: write the path plainly, without a blank before or behind it." };
      if (offPc(ctx.cwd, real)) return { block: true, reason: "Blocked by Vabrik: paths to other computers and devices are off limits to models. Work with files in the project folder." };
      if (real.toLowerCase() !== path.resolve(ctx.cwd, raw).toLowerCase()) return { block: true, reason: "Blocked by Vabrik: write the path plainly, relative to your folder or in full (" + (real || "C:\\folder\\file") + "), without @, ~ or file: in front." };
    }
    if (FILES.has(name) && typeof raw === "string" && raw && dotGit(path.resolve(ctx.cwd, raw))) {
      return { block: true, reason: "Blocked by Vabrik: the .git folder is off limits to models." };
    }
    // a writer sub-agent works in its own copy (worktree) of the project: the main folder is the owner's until Apply
    const main = process.env.OD_MAIN_FOLDER;
    if (main && FILES.has(name) && typeof raw === "string" && raw) {
      const abs = path.resolve(ctx.cwd, raw);
      const rel = path.relative(path.resolve(main), abs);
      if (rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel))) {
        const mine = path.join(ctx.cwd, rel);
        return { block: true, reason: "Blocked by Vabrik: " + main + " is the owner's folder. You work in your own copy of the project at " + ctx.cwd + ". Use the same file there: " + (rel || ".") + " (full path " + mine + ")." };
      }
    }
    return undefined;
  });
}
