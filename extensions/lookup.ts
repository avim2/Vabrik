// Two tools for a local model (Pi) in Vabrik, besides those for its folder:
//   library   looks something up in the offline library on this PC (manuals, Wikipedia) and returns the exact passages.
//             Nothing leaves this PC.
//   research  asks one question on the web. This file reaches no web page: Vabrik hands the question to a research chat of
//             its own (research-rpc.mjs: a separate conversation that can search and read and nothing else), and the answer
//             that comes back is the checked one, with its quotes and links, never a page.
// Which of them there are is decided by Vabrik for each turn (lookup.rs: the owner's switches, off for the web until the
// owner says otherwise, and closed for folders that must stay on this PC). Every question is checked there again when it is
// asked; what is refused is refused before the owner is bothered with a card.
import { lookUp, names } from "./manual.mjs";
import { NOTHING } from "./webread.mjs";

const OURS = ["library", "research"];

export default function (pi: any) {
  let conf: any = {};
  try { conf = JSON.parse(process.env.OD_LOOK ?? "{}"); } catch {}
  const last: any = {}; // the pages of the latest look-up, to read one of them further
  const has = (name: string) => (name === "library" ? conf.library === true : conf.web === "ask" || conf.web === "on");

  async function ask(ctx: any, req: any, signal?: any): Promise<any> {
    if (!ctx?.hasUI) return undefined;
    try {
      const raw = await ctx.ui.input("ODTOOL:" + JSON.stringify(req), "", { signal });
      return raw ? JSON.parse(String(raw)) : undefined;
    } catch { return undefined; }
  }
  const text = (t: string, isError = false) => ({ content: [{ type: "text", text: t }], isError, details: {} });
  // the tools the model is told about are the ones it may use now
  function fit() {
    const cur: string[] = pi.getActiveTools();
    const want = [...cur.filter((t) => !OURS.includes(t)), ...OURS.filter(has)];
    if (want.length !== cur.length || want.some((t) => !cur.includes(t))) pi.setActiveTools(want);
  }

  pi.on("before_agent_start", async (_event: any, ctx: any) => {
    const r = await ask(ctx, { tool: "look_state" });
    conf = r ? { ...conf, ...r } : { ...conf, web: "off" };
    fit();
    return undefined;
  });

  pi.on("tool_call", async (event: any, ctx: any) => {
    if (event.toolName !== "research") return undefined;
    const r = await ask(ctx, { tool: "look_check", question: event.input?.question });
    return r?.ok === true ? undefined : { block: true, reason: String(r?.text ?? "Vabrik is not attached, so the web cannot be asked.") };
  });

  const books = names(conf.books);
  pi.registerTool({
    name: "library",
    label: "Offline library",
    description: "Look something up in the offline library on this PC and get the exact passages: the signature of a function, an option, an error, how something is used" + (books.length ? ". It holds: " + books.join(", ") : "") + ". Search with few and exact words, and name the language or tool (\"python subprocess.run timeout\"). Nothing leaves this PC.",
    promptSnippet: "Look up exact documentation in the offline library",
    promptGuidelines: ["When you are not sure of a function's name, its arguments or an option, look it up with library before you use it"],
    defaultActive: has("library"),
    parameters: {
      type: "object",
      properties: {
        query: { type: "string", description: "What to look up: the name of a function, module, option or error, with the language or tool" },
        page: { type: "integer", description: "Only to read on: the number of a page from the last look-up" },
      },
      required: ["query"],
      additionalProperties: false,
    },
    async execute(id: string, params: any, signal: any, _u: any, ctx: any) {
      const r = await ask(ctx, { tool: "library", call: id, query: params?.query }, signal);
      if (!r?.library) return text(String(r?.text ?? "Vabrik did not open the offline library."), true);
      try {
        const x: any = await lookUp(params?.query, Number(params?.page) || 0, last, { library: r.library, books: r.books ?? [], signal });
        return text(x.text ?? x.error, !x.text);
      } catch (e: any) {
        return text("The offline library did not answer: " + String(e?.message ?? e), true);
      }
    },
  });

  pi.registerTool({
    name: "research",
    label: "Ask the web",
    description: "Ask one question whose answer is on the web and get a short answer with the words of the pages it rests on and their addresses. Vabrik searches and reads for you, which takes a minute or two; you cannot open pages yourself. For the documentation of a language or tool use library first if you have it. The question goes to search services: put no code of this project, no names of people, no paths and no keys into it.",
    promptSnippet: "Ask one question on the web and get a checked answer with quotes",
    defaultActive: has("research"),
    executionMode: "sequential",
    parameters: {
      type: "object",
      properties: { question: { type: "string", description: "One full question that makes sense without this conversation" } },
      required: ["question"],
      additionalProperties: false,
    },
    async execute(id: string, params: any, signal: any, _u: any, ctx: any) {
      const r = await ask(ctx, { tool: "research", call: id, question: params?.question }, signal);
      if (!r) return text("The question was not answered (stopped).", true);
      const t = String(r.text ?? "");
      if (r.isError) return text(t, true);
      // (a model asked the same three times in other words, a minute or two each: once more after "nothing", once more to be sure)
      return text(t + "\n\n" + (NOTHING.some((x) => t.includes(x)) ? "(This was searched with several wordings. The same question in other words looks in the same places: ask again only if you can name something more exact; else go on, and say what was not found.)" : "(The quotes are checked, so there is no need to ask again to confirm this.)"));
    },
  });
}
