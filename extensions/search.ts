// grep and find for a local model (Pi). Pi's own two need programs that are not here (ripgrep and fd) and would fetch them from the
// internet: in 450 test runs all 641 calls failed. These take their place under the same names, so that every rule about grep and
// find holds for them as well (gitguard.ts, approve.ts: a folder outside of the chat's asks first). The search itself is the one the
// Codex adapter has (filetools.mjs); which part of the code a line stands in is asked of Vabrik (src\toolbox\part.rs), which also
// decides whether that file may be read. A role on another PC of the owner has no Vabrik to ask: it gets the lines alone.
import { existsSync, readdirSync } from "node:fs";
import path from "node:path";
import { search } from "./filetools.mjs";
import { makeRules, offPc, plain, secretPlace, under } from "./shared.mjs";

/// letters of an answer: when Vabrik says how much room there is, and when it does not
const ROOM = 12_000;
const LINE = 240;

type Hit = { file: string; line: number; text: string };

/// lines by file, each with the part it stands in the first time that part comes up
export function told(hits: Hit[], parts: any[], room: number): string {
  const by = new Map<string, Hit[]>();
  for (const h of hits) (by.get(h.file) ?? by.set(h.file, []).get(h.file)!).push(h);
  const of = (h: Hit) => parts.find((p) => p.file === h.file && p.lines?.includes(h.line));
  let out = "", left = 0, files = 0;
  for (const [file, l] of by) {
    let t = file + "\n", was: any;
    for (const h of l) {
      const p = of(h);
      const s = h.text.trim();
      const row = "  " + h.line + ": " + (s.length > LINE ? s.slice(0, LINE) + "..." : s) + (p && p !== was ? "   [in " + p.name + ", lines " + p.from + "-" + p.to + "]" : "") + "\n";
      was = p;
      if (out.length + t.length + row.length > room) { left++; continue; }
      t += row;
    }
    if (t.length > file.length + 1) { out += t; files++; }
  }
  return out.trimEnd() + (left ? "\n(" + left + " more lines in " + by.size + " files: there is no room for them. Give a path, a glob or a narrower pattern.)" : "");
}

/// are there FROM files in the folder or right under it? (a quick look: it comes before every message)
const FROM = 10;
function many(cwd: string): boolean {
  let n = 0;
  const count = (d: string, deep: number) => {
    let l: any[] = [];
    try { l = readdirSync(d, { withFileTypes: true }).slice(0, 200); } catch {}
    n += l.filter((e) => e.isFile()).length;
    for (const e of l) if (deep && n < FROM && e.isDirectory() && !/^(\.|node_modules$|target$)/.test(e.name)) count(path.join(d, e.name), deep - 1);
  };
  count(cwd, 2);
  return n >= FROM;
}

export default function (pi: any) {
  // what Vabrik's own tools do not open is not found either (src\toolbox\shut.rs decides there): its own folders, of which it tells here,
  // and the places for secrets in the folder of the chat
  const shut: any = (() => { try { return JSON.parse(process.env.OD_SHUT || "{}"); } catch { return {}; } })();
  const inOne = (l: any, abs: string) => Array.isArray(l) && l.some((d) => under(String(d), abs));
  const closed = (cwd: string, abs: string) => (inOne(shut.own, abs) && !inOne(shut.copy, abs)) || secretPlace(under(cwd, abs) ? path.relative(cwd, abs) : path.basename(abs));
  const rules = (cwd: string) => makeRules({ mainFolder: process.env.OD_MAIN_FOLDER || undefined, holdoutDir: process.env.OD_HOLDOUT_DIR || undefined }, cwd, "");
  const answer = (text: string, isError = false) => ({ content: [{ type: "text", text }], isError, details: undefined });

  async function find(kind: "grep" | "find", a: any, ctx: any) {
    // (gitguard.ts and approve.ts judged the path as it was written, so here it must mean the same)
    if (typeof a?.path === "string" && plain(a.path) !== a.path) return { bad: "Write the path plainly, without a blank or ~ in front." };
    const { judge } = rules(ctx.cwd);
    const j = judge("grep", a?.path, "", []);
    if (j.deny) return { bad: String(j.deny) };
    const cwd = judge("read", ctx.cwd, "", []).abs || ctx.cwd;
    let shutOut = 0;
    if (offPc(j.abs) && !under(ctx.cwd, j.abs)) return { bad: "Paths to other computers and devices are off limits to models." };
    if (inOne(shut.own, j.abs) && !inOne(shut.copy, j.abs)) return { bad: "That folder is Vabrik's own state, off limits to models." };
    if (!existsSync(j.abs)) return { bad: "There is no " + (a?.path ?? ".") + " here. find gives the files by name." };
    // (a pattern like "fn(" is meant as it stands)
    let literal = kind === "grep" && a?.literal === true, note = "";
    if (kind === "grep" && !literal) try { new RegExp(String(a?.pattern ?? "")); } catch { literal = true; note = "\n(Not a valid regular expression, so it was looked for as plain text.)"; }
    const pattern = literal ? String(a?.pattern ?? "").replace(/[.*+?^${}()|[\]\\]/g, "\\$&") : a?.pattern;
    const r: any = await search({ kind, root: j.abs, base: ctx.cwd, pattern, glob: a?.glob, ignoreCase: a?.ignoreCase === true, most: Math.floor(Number(a?.limit)) || undefined, raw: true }, (abs: string) => { const r: any = judge("read", abs, "", []); const no = !!r.deny || closed(ctx.cwd, abs) || closed(cwd, r.abs); shutOut += no ? 1 : 0; return no; });
    return r.isError ? { bad: String(r.text) } : { ...r, note: note + (r.note ?? "") + (shutOut ? "\n(" + shutOut + (shutOut === 1 ? " file that is" : " files that are") + " closed to models left out.)" : "") };
  }
  async function parts(ctx: any, id: string, hits: Hit[], whole: boolean, signal: any): Promise<any> {
    if (!ctx?.hasUI || !process.env.OD_TOOLBOX) return undefined;
    const files: Record<string, number[]> = {};
    for (const h of hits) (files[h.file] ??= []).push(h.line);
    try {
      const raw = await ctx.ui.input("ODTOOL:" + JSON.stringify({ tool: "toolbox_parts", call: id, files, whole }), "", { signal });
      return raw ? JSON.parse(String(raw)) : undefined;
    } catch { return undefined; }
  }

  // a chat of the owner's starts with read, edit, write and a shell: it gets these two as well as soon as its folder has files enough for
  // a search, so that looking for something needs no command and so no card. Once there they stay (the prompt need not be read again)
  let on = false;
  if (process.env.OD_SEARCH === "chat") pi.on("before_agent_start", async (_event: any, ctx: any) => {
    on ||= many(ctx.cwd);
    const cur: string[] = pi.getActiveTools();
    const want = [...cur.filter((t) => t !== "grep" && t !== "find"), ...(on ? ["grep", "find"] : [])];
    if (want.length !== cur.length || want.some((t) => !cur.includes(t))) pi.setActiveTools(want);
    return undefined;
  });
  pi.registerTool({
    name: "grep",
    label: "grep",
    description: "Search the text of files for a pattern (regular expression). Gives the lines with file and line number and, in code, the function or class each stands in with its lines. With whole: that function or class itself, so that you need not read the file. Leaves out .git, node_modules and target.",
    parameters: {
      type: "object",
      properties: {
        pattern: { type: "string", description: "What to look for: a regular expression, or plain text with literal" },
        path: { type: "string", description: "Folder or file to search (default: the working folder)" },
        glob: { type: "string", description: "Only these files: *.ts, src/**/*.rs" },
        ignoreCase: { type: "boolean", description: "Upper and lower case are the same" },
        literal: { type: "boolean", description: "The pattern is plain text" },
        whole: { type: "boolean", description: "Give the whole function or class around each match" },
        limit: { type: "integer", description: "The most lines (default 200)" },
      },
      required: ["pattern"],
    },
    async execute(id: string, a: any, signal: any, _update: any, ctx: any) {
      const r = await find("grep", a, ctx);
      if (r.bad) return answer(r.bad, true);
      const hits: Hit[] = r.hits;
      if (!hits.length) return answer("Nothing found" + (r.looked ? " in " + r.looked + " files." : ": no file there fits.") + r.note);
      const p = await parts(ctx, id, hits, a?.whole === true, signal);
      const more = (r.more ? "\n(There are more than " + hits.length + "; narrow the search or give a limit.)" : "") + r.note;
      if (p?.text) {
        // (what stands in a file that gave no part: too large, one of very many, outside of the folder)
        const rest = hits.filter((h) => p.bare?.includes(h.file));
        return answer(p.text + (rest.length ? "\n\nMore lines, without what stands around them:\n" + told(rest, [], Math.max(2_000, (p.room ?? ROOM) - p.text.length)) : "") + more);
      }
      return answer(told(hits, p?.parts ?? [], p?.room ?? ROOM) + more);
    },
  });
  pi.registerTool({
    name: "find",
    label: "find",
    description: "Find files by name. Gives their paths. Leaves out .git, node_modules and target.",
    parameters: {
      type: "object",
      properties: {
        pattern: { type: "string", description: "*.ts finds that name anywhere, src/**/*.test.ts from the folder on" },
        path: { type: "string", description: "Folder to search (default: the working folder)" },
        limit: { type: "integer", description: "The most files (default 1000)" },
      },
      required: ["pattern"],
    },
    async execute(_id: string, a: any, _signal: any, _update: any, ctx: any) {
      const r = await find("find", a, ctx);
      if (r.bad) return answer(r.bad, true);
      const l: string[] = r.hits;
      return answer(l.length ? l.join("\n") + (r.more ? "\n(more than " + l.length + "; narrow the search)" : "") + r.note : "No file has such a name." + r.note);
    },
  });
}
