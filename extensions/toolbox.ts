// Vabrik's own tools for a local model (Pi): open a document, look closer at a picture, ask a table, listen to a sound and so on.
// Vabrik does the work and decides which files may be asked for (src\toolbox). This file knows none of the tools: it registers
// what Vabrik says of them (OD_TOOLBOX), asks before each turn which of them fit what is in the folder and what the owner left
// switched on, and hands every call over.
// One is offered in the middle of a message too: a model that has just written a page could otherwise look at it only at the next one.
// And Pi's own bash gets a place for a few words about the command, which stand in the chat while it runs ("Installing the packages",
// android\src\doing.rs). They are a caption: a card shows the command itself, and no rule reads them.
// A command that runs for long goes on beside the model when the owner writes, so that it can answer at once (steer.mjs has it for the
// makers' programs): the model gets a number for it, and what it printed when it asks with "vabrik-wait c1".
import { readFileSync } from "node:fs";
import path from "node:path";
import { createBashToolDefinition, getAgentDir } from "@earendil-works/pi-coding-agent";
const LEAVE_MS = 2000; // (steer.mjs has the same)
function besides(pi: any) {
  // (a role that may run nothing gets no such tool: it is only another form of one it has)
  const at = process.argv.indexOf("--tools");
  if (at >= 0 && !String(process.argv[at + 1] ?? "").split(",").includes("bash")) return;
  let base: any;
  try {
    let s: any = {};
    try { s = JSON.parse(readFileSync(path.join(getAgentDir(), "settings.json"), "utf8")); } catch {}
    base = createBashToolDefinition(process.cwd(), { shellPath: s.shellPath, commandPrefix: s.shellCommandPrefix });
  } catch { return; }
  const left = new Map<string, { run: Promise<any>; stop: AbortController }>();
  let n = 0;
  const say = (text: string) => ({ content: [{ type: "text", text }], details: undefined });
  /// the command's end, or 2 seconds after the owner wrote
  async function until(run: Promise<any>, stop: AbortController, signal: any, ctx: any, name?: string): Promise<any> {
    let over = false, since = 0;
    const end = run.then(() => { over = true; }, () => { over = true; });
    const halt = () => stop.abort();
    if (signal?.aborted) halt(); else signal?.addEventListener("abort", halt, { once: true });
    while (!over) {
      await Promise.race([end, new Promise((r) => setTimeout(r, 200))]);
      if (over || stop.signal.aborted) break;
      if (!ctx?.hasPendingMessages?.()) { since = 0; continue; }
      since ||= Date.now();
      if (Date.now() - since < LEAVE_MS) continue;
      signal?.removeEventListener("abort", halt);
      name ||= "c" + ++n;
      left.set(name, { run, stop });
      return say("The owner has written to you, so this command goes on beside you, as " + name + ". Answer the owner first. For what the command prints, run this with the same tool: vabrik-wait " + name + " (it waits until the command is done). Do not start the command again.");
    }
    if (name) left.delete(name);
    return await run;
  }
  pi.registerTool({
    ...base,
    async execute(id: string, params: any, signal: any, update: any, ctx: any) {
      const w = /^\s*vabrik-wait\s+(c\d+)\s*$/.exec(String(params?.command ?? ""))?.[1];
      if (w) {
        const x = left.get(w);
        if (!x) throw new Error("There is no command " + w + " beside you.");
        return await until(x.run, x.stop, signal, ctx, w);
      }
      const stop = new AbortController();
      const run = base.execute(id, params, stop.signal, update, ctx);
      run.catch(() => {});
      return await until(run, stop, signal, ctx);
    },
  });
  // a model that ends although a command of its own still goes on, or ended unheard: told so once for each, and it goes on with its work
  const told = new Set<string>();
  pi.on("turn_end", (event: any) => {
    const m = event?.message;
    if (m?.role !== "assistant" || m.stopReason !== "stop") return;
    const l = [...left.keys()].filter((k) => !told.has(k));
    if (!l.length) return;
    l.forEach((k) => told.add(k));
    pi.sendMessage({ customType: "od-beside", content: "(Vabrik: " + l.join(", ") + " went on beside you while you answered the owner. Get what came of it with vabrik-wait " + l[0] + ", then finish your work.)", display: false }, { deliverAs: "steer" });
  });
  // (Stop ends what goes on beside the model too)
  pi.on("agent_end", (event: any) => {
    const m = (event?.messages ?? []).findLast?.((x: any) => x.role === "assistant");
    if (m?.stopReason !== "aborted") return;
    for (const x of left.values()) x.stop.abort();
    left.clear();
  });
}
function askWhat() {
  try {
    const p: any = createBashToolDefinition(process.cwd()).parameters;
    if (p?.properties?.command && !p.properties.what) p.properties.what = { type: "string", description: "What the command does, in at most five words, for example: Install the packages" };
  } catch {}
}
export default function (pi: any) {
  askWhat();
  besides(pi);
  let all: any[] = [];
  try { all = JSON.parse(process.env.OD_TOOLBOX ?? "[]"); } catch {}
  const ours = new Set(all.map((t) => t.name));
  let had: string[] = []; // what the model was told about: it stays, so that a model on this PC need not read everything again

  async function ask(ctx: any, req: any, signal?: any): Promise<any> {
    if (!ctx?.hasUI) return undefined;
    try {
      const raw = await ctx.ui.input("ODTOOL:" + JSON.stringify(req), "", { signal });
      return raw ? JSON.parse(String(raw)) : undefined;
    } catch { return undefined; }
  }
  async function offer(ctx: any) {
    const r = await ask(ctx, { tool: "toolbox_state", had });
    had = (Array.isArray(r?.tools) ? r.tools : []).filter((t: any) => ours.has(t));
    const cur: string[] = pi.getActiveTools();
    const want = [...cur.filter((t) => !ours.has(t)), ...all.map((t) => t.name).filter((t) => had.includes(t))];
    if (want.length !== cur.length || want.some((t) => !cur.includes(t))) pi.setActiveTools(want);
  }
  // what every chat knows of its owner (src\\toolbox\\mind.rs): Vabrik writes the file before each message
  const mind = () => { try { return readFileSync(process.env.OD_MIND_FILE ?? "", "utf8").trim(); } catch { return ""; } };
  pi.on("before_agent_start", async (event: any, ctx: any) => {
    await offer(ctx);
    const m = mind();
    return m ? { systemPrompt: (event.systemPrompt ?? "") + "\n\n" + m } : undefined;
  });
  pi.on("tool_result", async (event: any, ctx: any) => {
    const page = "check_page";
    if (event.isError || !["write", "edit"].includes(event.toolName) || !/\.html?$/i.test(String(event.input?.path ?? "")) || had.includes(page) || !ours.has(page)) return undefined;
    await offer(ctx);
    if (!had.includes(page)) return undefined;
    return { content: [...(event.content ?? []), { type: "text", text: "The tool check_page can now look at this page as a visitor has it." }] };
  });
  for (const t of all) {
    pi.registerTool({
      name: t.name,
      label: t.label,
      description: t.description,
      defaultActive: false,
      // (one after the other: both work with one mouse, and Stop belongs to the call at work)
      ...(["screen", "browser"].includes(t.name) ? { executionMode: "sequential" as const } : {}),
      parameters: t.parameters,
      async execute(id: string, params: any, signal: any, _update: any, ctx: any) {
        const r = await ask(ctx, { ...(params ?? {}), tool: t.name, call: id }, signal);
        const content: any[] = [{ type: "text", text: r ? String(r.text ?? "") : "Vabrik did not do this (stopped)." }];
        for (const p of r?.pictures ?? []) content.push({ type: "image", data: p.data, mimeType: p.mimeType });
        return { content, isError: !r || r.isError === true, details: {} };
      },
    });
  }
}
