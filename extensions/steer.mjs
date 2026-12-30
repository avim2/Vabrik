// A message of the owner's that reaches the model while it works (src/queue.rs, "in"), for the programs of the four makers. Pi
// takes such a message in between two steps by itself. Each of these programs has a way of its own, which its adapter gives here:
//   Claude   one more line on its open input; it says itself when the model has it
//   Codex    its request turn/steer; the message then stands in its conversation
//   Devin    behind the result of the next tool: every tool it has is Vabrik's (served.mjs)
//   Gemini   its gate holds the next step back once and says what the owner wrote (gemini-gate.mjs)
// Vabrik's check of what leaves this PC comes first, as for every message. What the model has taken in stands in the chat from
// there on. What it never got stays in Vabrik's queue and goes when the turn is over: an adapter never sends that by itself.
import { randomUUID } from "node:crypto";

/// check(job): Vabrik's check, { allow, reason }. show(message): it stands in the chat now
export function makeSteer({ check, show, out, to }) {
  let put = null, list = [], line = Promise.resolve();
  const drop = (m) => { const i = list.indexOf(m); if (i >= 0) list.splice(i, 1); return i >= 0; };
  async function one(m) {
    const how = put;
    if (!how || !list.includes(m)) return;
    const ck = await check(m.job);
    if (put !== how || !list.includes(m)) return;
    // (it waits as before, and the owner sees that it does)
    if (!ck.allow) return void (drop(m) && out({ type: "od_steer", qid: m.job.qid, ok: false, why: String(ck.reason || "") }));
    m.sent = true;
    try { await how(m); } catch { m.sent = false; }
  }
  const go = (m) => { line = line.then(() => one(m)).catch(() => {}); };
  return {
    add(job) { const m = { id: randomUUID(), job, sent: false }; list.push(m); if (put) go(m); },
    /// the program is up: what came before is given to it now
    open(f) { put = f; list.forEach(go); },
    /// the model has it: by its number, by its words, or the message itself
    here(x) {
      const l = list.filter((m) => m.sent && (m === x || m.id === x?.id || (x?.text && m.job.text && x.text.includes(m.job.text))));
      for (const m of l) if (drop(m)) show({ role: "user", content: [{ type: "text", text: m.job.text }], to, timestamp: Date.now(), qid: m.job.qid });
      return l.length > 0;
    },
    /// given to the program, and the model has not had it yet
    get waits() { return list.some((m) => m.sent); },
    close() { put = null; list = []; },
  };
}
