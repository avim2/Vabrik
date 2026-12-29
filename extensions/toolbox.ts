// Vabrik's own tools for a local model (Pi): open a document, look closer at a picture, ask a table, listen to a sound and so on.
// Vabrik does the work and decides which files may be asked for (src\toolbox). This file knows none of the tools: it registers
// what Vabrik says of them (OD_TOOLBOX), asks before each turn which of them fit what is in the folder and what the owner left
// switched on, and hands every call over.
// One is offered in the middle of a message too: a model that has just written a page could otherwise look at it only at the next one.
// And Pi's own bash gets a place for a few words about the command, which stand in the chat while it runs ("Installing the packages",
// android\src\doing.rs). They are a caption: a card shows the command itself, and no rule reads them.
import { readFileSync } from "node:fs";
import { createBashToolDefinition } from "@earendil-works/pi-coding-agent";
function askWhat() {
  try {
    const p: any = createBashToolDefinition(process.cwd()).parameters;
    if (p?.properties?.command && !p.properties.what) p.properties.what = { type: "string", description: "What the command does, in at most five words, for example: Install the packages" };
  } catch {}
}
export default function (pi: any) {
  askWhat();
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
