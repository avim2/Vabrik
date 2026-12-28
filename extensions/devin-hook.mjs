// Vabrik's guard inside Devin (devin.rs, devin-rpc.mjs). Devin runs it before every tool call and with every message. What
// passes stands in say.json, which the adapter writes into this run's own settings folder: the tools of the vabrik server and
// Devin's own to-do list, and its web search when the owner's policy lets it. Everything else is refused, also when that file
// is missing. With a message it hands over Vabrik's standing instructions.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const dir = process.argv[2] || "";
let s = "";
process.stdin.on("data", (d) => { s += d; });
process.stdin.on("end", () => {
  let o = {}, say = {};
  try { o = JSON.parse(s); } catch {}
  try { say = JSON.parse(readFileSync(path.join(dir, "say.json"), "utf8")); } catch {}
  if (o.hook_event_name === "UserPromptSubmit") {
    // (the adapter looks for this mark: without it the guard is not at work, and the turn is stopped)
    try { writeFileSync(path.join(dir, "guard.txt"), String(say.turn || "")); } catch {}
    if (say.system) console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: "UserPromptSubmit", additionalContext: say.system } }));
    return;
  }
  const t = String(o.tool_name || "");
  if (say.turn && (t.startsWith("mcp__vabrik__") || (say.pass || []).includes(t))) return;
  console.log(JSON.stringify({ decision: "block", reason: "This tool is switched off in Vabrik; that is a setting, not the owner refusing your work. Use the tools of the vabrik server." }));
});
