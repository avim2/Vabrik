// Vabrik's run_tests tool for a sub-agent (any role on the roster). It runs nothing itself: the call is handed to
// Vabrik through Pi's RPC extension-UI "input" dialog (title prefix "ODTOOL:" + JSON), and Vabrik runs exactly the
// test command the owner set on the project page, in this sub-agent's own folder, with a time limit, and records the
// result on the board task. The model cannot change the command: the tool takes no arguments.
export default function (pi: any) {
  pi.registerTool({
    name: "run_tests",
    label: "Run tests",
    description: "Run the project's test command (set by the owner; you cannot change it) in your working folder. Returns pass/fail and the output; the result is recorded on your board task. Run it before you report code work as done.",
    promptSnippet: "Run the project's tests in your working folder",
    parameters: { type: "object", properties: {}, additionalProperties: false },
    async execute(id: string, _params: any, signal: any, _u: any, ctx: any) {
      const fail = (text: string) => ({ content: [{ type: "text", text }], isError: true, details: {} });
      if (!ctx?.hasUI) return fail("Vabrik is not attached, so the tests cannot run.");
      let raw: any;
      try {
        raw = await ctx.ui.input("ODTOOL:" + JSON.stringify({ tool: "run_tests", call: id }), "", { signal });
      } catch (e) {
        return fail("Vabrik did not run the tests: " + String(e));
      }
      if (raw === undefined || raw === null || raw === "") return fail("Vabrik did not run the tests (stopped or cancelled).");
      let r: any;
      try { r = JSON.parse(String(raw)); } catch { r = { text: String(raw) }; }
      return { content: [{ type: "text", text: String(r.text ?? "") }], isError: !!r.isError, details: {} };
    },
  });
}
