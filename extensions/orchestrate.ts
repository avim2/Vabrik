// Vabrik orchestration tools (phase 1). Loaded only into a project's orchestrator session.
// Registers delegate / fan_out / ask. Each call is handed to Vabrik through Pi's RPC extension-UI "input" dialog
// (title prefix "ODTOOL:" + JSON), and Vabrik answers with the sub-agents' reports (JSON: text, isError, stop, taskIds).
// This file runs no model, touches no file and no git: Vabrik does the work and enforces the rules (roster, max copies,
// the refusal block, the data boundary). There is deliberately no commit / push tool: those are the owner's buttons.
// The roster's job lines come from the file named by OD_ROSTER_FILE and are appended to the system prompt every turn,
// so roster edits reach the orchestrator at its next turn; the owner's notes on models (OD_NOTES_FILE) likewise.
import { readFileSync } from "node:fs";
import { Type } from "typebox";
import { DESCR, ROLE } from "./shared.mjs";

function roster(): string {
  try { return readFileSync(process.env.OD_ROSTER_FILE ?? "", "utf8"); } catch { return ""; }
}

// The owner's notes on the team's models (Vabrik writes OD_NOTES_FILE; empty when no model on the team has one).
// They sit in the standing system prompt every turn, which Pi's compaction never summarises. After a compaction the
// notes are also put back into the conversation itself, right after Pi's summary, on every later request (context hook),
// so a summary that dropped or softened them cannot be the last word.
function notes(): string {
  try { return readFileSync(process.env.OD_NOTES_FILE ?? "", "utf8").trim(); } catch { return ""; }
}
const NOTES_REATTACHED = "(Vabrik re-attached the owner's notes after the conversation was summarised.)";
let compacted = false;

// Project memory (the owner's brief, OD_MEMORY_FILE): in the standing system prompt every turn, and re-attached after a
// compaction like the notes. The task board digest (OD_BOARD_FILE, written by Vabrik at the start of every architect
// turn and at each dispatch): put into the conversation on every request, just before the turn's own message, so a model
// with weak memory reads its state from the board. It is not in the system prompt, so the cached prefix stays the same.
function memory(): string {
  try { return readFileSync(process.env.OD_MEMORY_FILE ?? "", "utf8").trim(); } catch { return ""; }
}
function board(): string {
  try { return readFileSync(process.env.OD_BOARD_FILE ?? "", "utf8").trim(); } catch { return ""; }
}
const MEMORY_REATTACHED = "(Vabrik re-attached the project memory after the conversation was summarised.)";
const BOARD_NOTE = "(Vabrik: the project's task board as of this turn. It is the record; trust it over your memory of the conversation.)";

async function hand(tool: string, params: any, call: string, signal: any, ctx: any) {
  const fail = (text: string) => ({ content: [{ type: "text", text }], isError: true, details: { taskIds: [] as string[] } });
  if (!ctx?.hasUI) return fail("Vabrik is not attached, so there is nobody to delegate to.");
  const payload = { ...params, tool, call };
  let raw: any;
  try {
    raw = await ctx.ui.input("ODTOOL:" + JSON.stringify(payload), "", { signal });
  } catch (e) {
    return fail("Vabrik did not run this: " + String(e));
  }
  if (raw === undefined || raw === null || raw === "") return fail("Vabrik did not run this (stopped or cancelled).");
  let r: any;
  try { r = JSON.parse(String(raw)); } catch { r = { text: String(raw) }; }
  return {
    content: [{ type: "text", text: String(r.text ?? "") }],
    isError: !!r.isError,
    terminate: !!r.stop,
    details: { taskIds: Array.isArray(r.taskIds) ? r.taskIds.map(String) : [] },
  };
}

export default function (pi: any) {
  pi.on("before_agent_start", async (event: any) => {
    const r = roster();
    const n = notes();
    const m = memory();
    if (!r && !n && !m) return undefined;
    return { systemPrompt: (event.systemPrompt ?? "") + (r ? "\n\n" + r : "") + (n ? "\n\n" + n : "") + (m ? "\n\n" + m : "") };
  });

  pi.on("session_compact", async () => { compacted = true; });

  pi.on("context", async (event: any) => {
    const n = notes();
    const m = memory();
    const b = board();
    const msgs: any[] = Array.isArray(event?.messages) ? event.messages : [];
    let at = -1;
    for (let i = msgs.length - 1; i >= 0; i--) {
      if (msgs[i]?.role === "compactionSummary") { at = i; break; }
    }
    const after = at >= 0 || compacted;
    if (!b && !(after && (n || m))) return undefined;
    const out = msgs.slice();
    // the board digest: just before this turn's own message (the last user message)
    if (b) {
      let u = -1;
      for (let i = out.length - 1; i >= 0; i--) {
        if (out[i]?.role === "user") { u = i; break; }
      }
      const msg = { role: "custom", customType: "od-board", content: BOARD_NOTE + "\n" + b, display: false, timestamp: Date.now() };
      if (u >= 0) out.splice(u, 0, msg); else out.push(msg);
      if (u >= 0 && u <= at) at += 1;
    }
    // after a compaction: the owner's notes and the project memory come back right after the summary
    if (after) {
      const back: any[] = [];
      if (n) back.push({ role: "custom", customType: "od-owner-notes", content: NOTES_REATTACHED + "\n" + n, display: false, timestamp: Date.now() });
      if (m) back.push({ role: "custom", customType: "od-memory", content: MEMORY_REATTACHED + "\n" + m, display: false, timestamp: Date.now() });
      out.splice(at + 1, 0, ...back);
    }
    return { messages: out };
  });

  // Which tools this child gets (Vabrik sets OD_TOOLS per role and refuses any other in Rust as well):
  //   orchestrator (architect, no dispatcher): delegate fan_out ask inspect sign_off
  //   architect (with a dispatcher):          dispatch answer inspect sign_off
  //   dispatcher:                             delegate fan_out ask escalate inspect (each work call names its plan step)
  const role = process.env.OD_ROLE ?? "orchestrator";
  const want = new Set((process.env.OD_TOOLS ?? "delegate,fan_out,ask").split(",").map((s) => s.trim()).filter(Boolean));
  const disp = role === "dispatcher";
  const step = () => ({
    ...(disp ? { step: Type.Number({ description: "the number of the plan step this work is for" }) } : {}),
    board_id: Type.Optional(Type.String({ description: "the board task this work is for (t-...): its text goes along, and the role goes on from its own files for it; without it Vabrik adds a task" })),
  });
  const fresh = () => ({ fresh: Type.Optional(Type.Boolean({ description: "true: the role does this one without its earlier tasks in mind (a role that remembers has them)" })) });
  const cloud = () => ({ cloud: Type.Optional(Type.Boolean({ description: "true: done in the cloud, on the maker's computers; only for a role with places there, and for work that needs nothing of this PC" })) });
  const matters = () => (disp ? {} : { matters: Type.Optional(Type.Boolean({ description: "true: two models of different makers build this piece at the same time and the better work is taken, where the project has that switched on; at most one piece for each message of the owner" })) });
  const done = () => (disp ? {} : { done: Type.Optional(Type.String({ description: "this task's definition of done (goes into the brief and onto the board)" })) });
  const reg = (t: any) => {
    if (!want.has(t.name)) return;
    pi.registerTool({ ...t, async execute(id: string, params: any, signal: any, _u: any, ctx: any) { return hand(t.name, params, id, signal, ctx); } });
  };

  reg({
    name: "delegate",
    label: "Delegate",
    description: "Hand one task to a role from the project's roster. The role works from your brief (one that remembers has its earlier tasks of this chat in front of it) and returns a plain-text report.",
    promptSnippet: "Hand one task to a roster role and get its report",
    promptGuidelines: ["Use delegate when a roster role fits the task; write a complete brief, because the role sees nothing else of this chat.",
      "If delegate, fan_out or ask reports that a role DECLINED a task, stop and tell the owner; never give that task to another role."],
    parameters: Type.Object({
      role: Type.String({ description: "role name from the roster" }),
      task: Type.String({ description: "the complete brief for the role" }),
      files: Type.Optional(Type.Array(Type.String(), { description: "files the role should look at" })),
      ...step(),
      ...done(),
      ...fresh(),
      ...matters(),
      ...cloud(),
    }),
  });

  reg({
    name: "fan_out",
    label: "Fan out",
    description: "Run several copies of one role in parallel (up to the role's max copies at once), one task each; returns every report.",
    promptSnippet: "Run several copies of a roster role in parallel, one task each",
    parameters: Type.Object({
      role: Type.String({ description: "role name from the roster" }),
      tasks: Type.Array(Type.String(), { description: "one complete brief per copy" }),
      at_once: Type.Optional(Type.Number({ description: "more side by side than the role is set to; only when the owner asked for many at once. They see a card first" })),
      ...step(),
      ...done(),
      ...fresh(),
      ...cloud(),
    }),
  });

  reg({
    name: "ask",
    label: "Ask",
    description: "Ask a role a short question (a verdict or a second opinion). The role reads but changes nothing.",
    promptSnippet: "Ask a roster role a short question",
    parameters: Type.Object({
      role: Type.String({ description: "role name from the roster" }),
      question: Type.String({ description: "the question, with the context the role needs" }),
      ...step(),
      ...fresh(),
    }),
  });

  // (only for a company's model, which goes on beside its team: abreast.rs)
  reg({
    name: "team_wait",
    label: "Wait for the team",
    description: "Wait for the next report of the work you handed out. Returns at once when one is there already, or when the owner has written to you. Call it when nothing else can start now.",
    promptSnippet: "Wait for the next report of your team",
    parameters: Type.Object({}),
  });

  // (the same: stopwork.rs)
  reg({
    name: "stop_work",
    label: "Stop work",
    description: "Stop work you handed out that still runs or waits for its turn: it is not wanted any more, or began with a wrong brief. It ends at once; what was written stays on its branch and does not go into the project.",
    promptSnippet: "Stop work that you handed out",
    parameters: Type.Object({
      id: Type.String({ description: "the board task (t-...) or the sub-agent (sub-...)" }),
      why: Type.String({ description: "one plain sentence, which the owner can read" }),
    }),
  });

  reg({
    name: "dispatch",
    label: "Dispatch",
    description: "Hand your plan to the dispatcher, which runs it with the roster's roles. Returns at the dispatcher's first escalation or its report.",
    promptSnippet: "Hand a plan (numbered steps) to the dispatcher",
    promptGuidelines: ["Write the plan and its steps yourself; the dispatcher runs them and must come back to you for any change.",
      "Only you can declare the work done: check the report and call sign_off, or answer the escalation to send it back."],
    parameters: Type.Object({
      plan: Type.String({ description: "the plan: goal, constraints, what done means" }),
      tasks: Type.Optional(Type.Array(Type.String(), { description: "the plan's steps, in order" })),
    }),
  });

  reg({
    name: "answer",
    label: "Answer",
    description: "Answer one of the dispatcher's escalations. Returns at the next escalation or the dispatcher's report.",
    promptSnippet: "Answer a dispatcher escalation",
    parameters: Type.Object({
      escalation: Type.String({ description: "the escalation id (e-...)" }),
      answer: Type.String({ description: "your decision or instructions" }),
      tasks: Type.Optional(Type.Array(Type.String(), { description: "steps to add to the plan" })),
    }),
  });

  reg({
    name: "escalate",
    label: "Escalate",
    description: "Ask the architect: a plan change, a disagreement between roles, or anything you cannot decide. Returns the architect's answer.",
    promptSnippet: "Ask the architect to decide",
    parameters: Type.Object({
      kind: Type.String({ description: "plan-change, disagreement or other" }),
      text: Type.String({ description: "what happened and what you need decided" }),
    }),
  });

  reg({
    name: "inspect",
    label: "Inspect",
    description: "Read a sub-agent's task, report, verdict and diff (or an escalation or run) by its id.",
    promptSnippet: "Read a sub-agent's report and diff by id",
    parameters: Type.Object({ id: Type.String({ description: "a sub-agent id (sub-...), escalation id (e-...) or run id (d-...)" }) }),
  });

  reg({
    name: "sign_off",
    label: "Sign off",
    description: "Declare work done after checking it. Only the architect can; it closes the dispatcher's run and marks board tasks done (the named ones, or every task in review).",
    promptSnippet: "Declare the work done (architect only)",
    parameters: Type.Object({
      summary: Type.String({ description: "what you accept as done" }),
      tasks: Type.Optional(Type.Array(Type.String(), { description: "board task ids to mark done (default: every task in review)" })),
      untested_reason: Type.Optional(Type.String({ description: "only when a task's latest run_tests failed or never ran, or no judge approved its last change: why you sign it off anyway (the owner sees it)" })),
      milestone: Type.Optional(Type.String({ description: "only when the owner can now try something they could not before: what they can do, in one plain sentence. They get a card of it, and you go on" })),
      next: Type.Optional(Type.String({ description: "with milestone: what you do next, in one sentence" })),
      pictures: Type.Optional(Type.Array(Type.String(), { description: "with milestone: up to 3 image files in the project folder that show it" })),
      enough: Type.Optional(Type.Boolean({ description: "true only when the owner said that it is good as it is: no other round begins" })),
    }),
  });

  reg({
    name: "run_tests",
    label: "Run tests",
    description: "Run the project's test command (the owner sets it; you cannot change it) and get pass/fail with the output. You run it in the project folder, or in a sub-agent's copy (sub) or a board task's (task); the result is recorded on the board task.",
    promptSnippet: "Run the project's tests (the owner's command)",
    promptGuidelines: ["Before sign_off, run_tests on the work you sign off: Vabrik refuses a sign-off whose latest test run failed or never ran unless you give untested_reason."],
    parameters: Type.Object({
      task: Type.Optional(Type.String({ description: "board task id (t-...): runs in its sub-agent's copy and records the result there" })),
      sub: Type.Optional(Type.String({ description: "sub-agent id: runs in its copy of the project" })),
    }),
  });

  // ---- the task board, decisions, contracts, brief proposals (Vabrik keeps them; see board.rs)
  reg({
    name: "board_list",
    label: "Board",
    description: "List the project's board tasks (id, status, kind, owner, title).",
    promptSnippet: "List the task board",
    parameters: Type.Object({ status: Type.Optional(Type.String({ description: "open, all, or one status: planned queued running blocked review done failed refused" })) }),
  });
  reg({
    name: "board_get",
    label: "Board task",
    description: "One board task in full: brief, definition of done, full report, report check, diff, verdicts, escalations, owner's notes, cost.",
    promptSnippet: "Read one board task with its full report",
    parameters: Type.Object({ id: Type.String({ description: "task id (t-...)" }) }),
  });
  reg({
    name: "board_add",
    label: "Add task",
    description: "Add a planned task to the board.",
    promptSnippet: "Add a task to the board",
    parameters: Type.Object({
      title: Type.String(),
      kind: Type.Optional(Type.String({ description: "code, review, reading, design, writing or other" })),
      role: Type.Optional(Type.String({ description: "the roster role that will do it" })),
      brief: Type.Optional(Type.String()),
      done: Type.Optional(Type.String({ description: "its definition of done" })),
    }),
  });
  reg({
    name: "board_update",
    label: "Update task",
    description: "Change a board task: status (not done: only sign_off makes a task done), owner role, a note; the architect also title, kind, brief, done, report.",
    promptSnippet: "Update a board task",
    parameters: Type.Object({
      id: Type.String(),
      status: Type.Optional(Type.String({ description: "planned, queued, running, blocked, review or failed" })),
      role: Type.Optional(Type.String()),
      note: Type.Optional(Type.String()),
      title: Type.Optional(Type.String()),
      kind: Type.Optional(Type.String()),
      brief: Type.Optional(Type.String()),
      done: Type.Optional(Type.String()),
      report: Type.Optional(Type.String()),
    }),
  });
  reg({
    name: "decision_log",
    label: "Log decision",
    description: "Record a decision with its reason (every role sees the latest decisions).",
    promptSnippet: "Record a decision and why",
    parameters: Type.Object({ decision: Type.String(), reason: Type.String(), task: Type.Optional(Type.String({ description: "the board task it concerns" })) }),
  });
  reg({
    name: "propose_brief",
    label: "Propose brief change",
    description: "Propose the project's brief (the full text): what the thing will be. The owner accepts it, unless you were told that it is yours to write.",
    promptSnippet: "Propose a change to the owner's project brief",
    parameters: Type.Object({ text: Type.String({ description: "the full proposed brief" }), reason: Type.String(), try: Type.Optional(Type.Array(Type.String(), { description: "short steps, in order, with which somebody sees that it works" })) }),
  });
  reg({
    name: "contract_set",
    label: "Role contract",
    description: "Write a role's contract: what done means for it and the parts every report must have (defaults: Files changed / Tests run / What I did NOT do / Open questions). Vabrik checks reports against it.",
    promptSnippet: "Write a role's contract",
    parameters: Type.Object({
      role: Type.String(),
      done: Type.Optional(Type.String({ description: "definition of done for this role (default by kind; code roles get the build/wiring rules)" })),
      parts: Type.Optional(Type.Array(Type.String(), { description: "required report parts" })),
    }),
  });
  // its own team (only where the owner switched that on: Vabrik names the tool then)
  reg({
    name: "team_plan",
    label: "Set up the team",
    description: DESCR.team_plan,
    promptSnippet: "Set up or change your team",
    parameters: Type.Object({
      why: Type.String(),
      roles: Type.Array(Type.Object(Object.fromEntries(Object.entries(ROLE).map(([n, [ty, description]]: any) => {
        const t = ty === "number" ? Type.Number({ description }) : ty === "boolean" ? Type.Boolean({ description }) : Type.String({ description });
        return [n, n === "name" ? t : Type.Optional(t)];
      })))),
      test_command: Type.Optional(Type.String()),
      shape: Type.Optional(Type.String({ description: "one (one maker for all of it) or team" })),
      minutes: Type.Optional(Type.Number({ description: "the time that the owner gave for the whole work, only when their words name one" })),
    }),
  });
  // approval rules and hidden checks (architect / orchestrator only; Vabrik refuses them for other roles in Rust too)
  reg({
    name: "propose_rule",
    label: "Propose rule",
    description: "Suggest an approval rule for this project (kind: edit-own-worktree, edit-file, test-command or command; role; path or exact command; reason). The owner accepts or rejects it; git, network, deletes and anything outside the project are never automatic.",
    promptSnippet: "Suggest an approval rule to the owner",
    parameters: Type.Object({
      kind: Type.String({ description: "edit-own-worktree, edit-file, test-command or command" }),
      reason: Type.String(),
      role: Type.Optional(Type.String({ description: "the role it is for (default: any role)" })),
      path: Type.Optional(Type.String({ description: "edit-file: the file" })),
      command: Type.Optional(Type.String({ description: "command: the exact command line" })),
    }),
  });
  reg({
    name: "publish_page",
    label: "Publish page",
    description: "Show the owner something made to be looked at: a report, a chart, a mock-up, a small tool. Markdown, or one self-contained HTML page (inline styles and scripts, data: pictures; it opens in a window without any network, so it loads nothing from outside, and in a project that must stay on this PC its scripts, links and forms are off too). Give content, or file (a path in the project; not from .git or a place for keys or secrets). The same title again makes a new version.",
    promptSnippet: "Publish a page for the owner to look at",
    parameters: Type.Object({
      title: Type.String(),
      content: Type.Optional(Type.String({ description: "the whole page: Markdown or HTML" })),
      file: Type.Optional(Type.String({ description: "instead of content: an .html, .svg, .md or .txt file in the project" })),
      about: Type.Optional(Type.String({ description: "one line: what it shows" })),
      change: Type.Optional(Type.String({ description: "one line: what is new in this version" })),
    }),
  });
  reg({
    name: "order_holdout",
    label: "Order hidden checks",
    description: "Order hidden acceptance checks for a board task: a read-only role on a different model than the coder writes them from the brief and definition of done only; Vabrik runs them on the coder's branch and Apply waits until they pass.",
    promptSnippet: "Order hidden acceptance checks for a task",
    parameters: Type.Object({
      task: Type.String({ description: "the board task (t-...)" }),
      checker: Type.Optional(Type.String({ description: "a read-only roster role on a different model than the coder" })),
      command: Type.Optional(Type.String({ description: "how to run them, with {checks_file} (default: python {checks_file})" })),
      guidance: Type.Optional(Type.String({ description: "what the checks must cover" })),
    }),
  });
  reg({
    name: "holdout_accept",
    label: "Accept despite checks",
    description: "Accept a task whose hidden checks failed (checks can be wrong), with your reason; the owner sees it.",
    promptSnippet: "Accept a task whose hidden checks failed, with a reason",
    parameters: Type.Object({ task: Type.String(), reason: Type.String() }),
  });
  reg({
    name: "holdout_hint",
    label: "Release a hint",
    description: "Release one hint about failing hidden checks to the coder (goes into its next brief for the task).",
    promptSnippet: "Release a hint about failing hidden checks",
    parameters: Type.Object({ task: Type.String(), hint: Type.String() }),
  });
}
