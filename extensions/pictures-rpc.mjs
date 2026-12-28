// Vabrik's adapter for a model that makes pictures (pictures.rs). It speaks Pi's RPC protocol on stdin/stdout like the other
// adapters, so a chat with such a model is an ordinary chat for the rest of Vabrik (history, queue, Stop, phone).
//
// The owner writes what they want to see; the words go to the picture server on this PC (127.0.0.1, with its key), and the
// picture is saved in the chat's folder, under pictures\. The answer names the file, so it stands under it as a card.
// Nothing else can happen here: there is no file tool, no command and no web in this file.
//
// A picture model does not know the chat. What it can understand of one is read here: "another one", "wide", "the same, but at
// night", "3 pictures of ...", "1536x1024", "seed 7".
import { randomBytes, randomInt, randomUUID } from "node:crypto";
import { readFileSync, writeFileSync, appendFileSync, existsSync, mkdirSync, realpathSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

export const SHAPES = { square: [1024, 1024], wide: [1344, 768], tall: [768, 1344] };
const MOST = 4, STEP = 16;
const NUM = { one: 1, a: 1, two: 2, three: 3, four: 4, five: 5, six: 6 };
const shapeOf = (w) => ({ wide: "wide", wider: "wide", landscape: "wide", tall: "tall", taller: "tall", portrait: "tall", square: "square" })[w.toLowerCase()];
const side = (n, max) => Math.round(Math.min(max, Math.max(256, n)) / STEP) * STEP;

/// what a message asks for: { prompt, w, h, n, seed } or { say } when there is nothing to make. `last`: the picture before it
export function plan(text, last, conf = {}) {
  const shapes = { ...SHAPES, ...conf.shapes }, max = conf.maxSide || 2048;
  let t = String(text || "").replace(/\s+/g, " ").trim(), size = null, n = 1, seed = null;
  const bare = t.replace(/^(please|now|ok|okay|and)[ ,]+/i, "").replace(/[ ,]*(please)?[.! ]*$/i, "");
  const from = (o) => ({ prompt: last.prompt, w: last.w, h: last.h, n: 1, seed: null, ...o });
  // about the picture before this one
  let m = bare.match(/^(?:(?:make|try|show|give|do)(?: me)? )?(?:it |that |this )?(?:again|(?:(one|two|three|four|\d) )?(?:another|more|others?)(?: ones?| pictures?| tries| try)?|(?:an)?other one|a new try|retry|repeat)$/i);
  if (m) {
    if (!last) return { say: "There is no picture in this chat yet. Write what you want to see." };
    return from({ n: Math.min(MOST, Math.max(1, NUM[(m[1] || "").toLowerCase()] || +m[1] || 1)) });
  }
  m = bare.match(/^(?:(?:make|do|try) )?(?:it |that |this |the same(?:,)? |same |again )?(?:but )?(?:in |as )?(?:a )?(wide|wider|landscape|tall|taller|portrait|square)(?: one| format| picture| image)?$/i);
  if (m && last) { const [w, h] = shapes[shapeOf(m[1])]; return from({ w, h, seed: last.seed }); }
  m = t.match(/^(?:the same|same)(?: one| picture)?[ ,:;-]+(?:but |only |just |now )?(?:with |in |at )?(.+)$/i);
  if (m && last) {
    const add = t.slice(t.length - m[1].length), word = t.slice(0, t.length - add.length).match(/(with|in|at) $/i)?.[0] || "";
    return from({ prompt: last.prompt.replace(/[ ,.;]+$/, "") + ", " + (word + add).trim(), seed: last.seed });
  }
  // "make it snowy", "but at night", "now with a dog": the picture before it, changed ("now a red car" is a new one)
  m = t.match(/^(?:(?:please |now |and |then )*make (?:it|this|that|the picture)(?: look)?|but|(?:and |now )*(?:and|now)(?= (?:with|in|at|as|on|from|under) ))[ ,:]+(.+?)(?:,? please)?[.! ]*$/i);
  if (m && last && m[1].length > 1) return from({ prompt: last.prompt.replace(/[ ,.;]+$/, "") + ", " + m[1], seed: last.seed });
  // a new one: what is said about its form comes off, the rest goes to the model word for word
  t = t.replace(/[ ,;(]*\bseed[ :=]*(\d{1,9})\b\)?/i, (_, s) => { seed = +s; return ""; });
  t = t.replace(/[ ,;(]*\b(\d{3,4}) ?[x\u00d7] ?(\d{3,4})\b(?: ?(?:px|pixels?))?\)?/i, (_, w, h) => { size = [side(+w, max), side(+h, max)]; return ""; });
  t = t.replace(/^(?:make |draw |paint |create |generate |show )?(?:me )?(two|three|four|five|six|[2-9]) (?:different )?(?:pictures?|images?|photos?|versions?|drawings?|variants?|tries) (?:of |with |showing )?/i, (_, k) => { n = Math.min(MOST, NUM[k.toLowerCase()] || +k); return ""; });
  t = t.replace(/^(?:please )?(?:make|draw|paint|create|generate|show)(?: me)? (?:an? |the )?(?:(wide|tall|square|landscape|portrait) )?(?:picture|image)(?: of| showing| with)? /i, (_, s) => { if (s) size ||= shapes[shapeOf(s)]; return ""; });
  t = t.replace(/[,;.] *(?:in )?(wide|landscape|tall|portrait|square)(?: format| picture| image)?[.! ]*$/i, (_, s) => { size ||= shapes[shapeOf(s)]; return ""; });
  t = t.trim().replace(/^[,;: ]+/, "");
  if (!t) return last ? from({ w: size?.[0] || last.w, h: size?.[1] || last.h, n, seed }) : { say: "Write what you want to see." };
  const [w, h] = size || shapes.square;
  return { prompt: t, w, h, n, seed };
}
/// a file name from the first words of what was asked for
export function nameOf(prompt) {
  const w = prompt.normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim().split(" ").slice(0, 7).join(" ").slice(0, 60).trim();
  return !w || /^(con|prn|aux|nul|com\d|lpt\d)$/.test(w) ? "picture" : w;
}
const took = (ms) => (ms < 1500 ? "1 second" : ms < 90000 ? Math.round(ms / 1000) + " seconds" : Math.round(ms / 6000) / 10 + " minutes");

function main() {
  const conf = JSON.parse(process.env.OD_PICTURES_CONF || "{}");
  delete process.env.OD_PICTURES_CONF;

  // -------------------------------------------------------------- output (Pi RPC framing: one JSON object per line)
  const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
  const reply = (id, command, data, error) => out(error ? { type: "response", id, command, success: false, error: String(error) } : { type: "response", id, command, success: true, data: data ?? {} });

  // -------------------------------------------------------------- the session file (Pi's format)
  let sid, file, messages = [], last = null;
  if (conf.sessionFile && existsSync(conf.sessionFile)) {
    file = conf.sessionFile;
    for (const ln of readFileSync(file, "utf8").split("\n")) {
      let o; try { o = JSON.parse(ln); } catch { continue; }
      if (o.type === "session") sid = o.id;
      else if (o.type === "message" && o.message) { messages.push(o.message); if (o.message.picture?.prompt) last = o.message.picture; }
    }
  }
  if (!sid) {
    sid = randomUUID(); mkdirSync(conf.sessionDir, { recursive: true });
    file = path.join(conf.sessionDir, new Date().toISOString().replace(/[:.]/g, "-") + "_" + sid + ".jsonl");
    writeFileSync(file, JSON.stringify({ type: "session", version: 3, id: sid, timestamp: new Date().toISOString(), cwd: conf.cwd, provider: "local", model: conf.model }) + "\n");
  }
  function keep(m) {
    messages.push(m);
    try { appendFileSync(file, JSON.stringify({ type: "message", id: randomBytes(4).toString("hex"), timestamp: new Date().toISOString(), message: m }) + "\n"); } catch {}
  }
  const assistant = (content, stopReason, more) => ({ role: "assistant", content, stopReason, provider: "local", model: conf.model, usage: { input: 0, output: 0, totalTokens: 0 }, timestamp: Date.now(), ...more });
  function say(text, stopReason = "stop", more) {
    out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
    if (text) out({ type: "message_update", assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: text } });
    const m = assistant(text ? [{ type: "text", text }] : [], stopReason, more); keep(m); out({ type: "message_end", message: m });
  }

  // -------------------------------------------------------------- the picture server
  const key = () => { try { return readFileSync(conf.keyFile, "utf8").trim(); } catch { return ""; } };
  const call = (method, p, body) => new Promise((ok, no) => {
    const b = body === undefined ? null : Buffer.from(JSON.stringify(body));
    const r = http.request({ host: "127.0.0.1", port: conf.port, path: p, method, headers: { authorization: "Bearer " + key(), ...(b ? { "content-type": "application/json", "content-length": b.length } : {}) }, timeout: 60000 }, (s) => {
      const l = []; s.on("data", (d) => l.push(d)); s.on("error", no);
      s.on("end", () => {
        let j = null; try { j = JSON.parse(Buffer.concat(l).toString("utf8")); } catch {}
        s.statusCode < 300 ? ok(j || {}) : no(new Error(String(j?.error?.message || j?.message || (typeof j?.error === "string" ? j.error : "") || "the picture server answered " + s.statusCode).slice(0, 400)));
      });
    });
    r.on("timeout", () => r.destroy(new Error("the picture server does not answer"))); r.on("error", no); r.end(b || undefined);
  });
  const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  let job = null, aborted = false;
  async function paint(p, seed, told) {
    const guidance = { txt_cfg: conf.cfg ?? 1, ...(conf.distilled != null ? { distilled_guidance: conf.distilled } : {}) };
    const j = await call("POST", "/sdcpp/v1/img_gen", { prompt: p.prompt, negative_prompt: conf.negative || "", width: p.w, height: p.h, seed, batch_count: 1, output_format: "png", embed_image_metadata: false, sample_params: { sample_steps: conf.steps || 8, guidance, ...(conf.sampler ? { sample_method: conf.sampler } : {}) } });
    job = j.id;
    if (aborted) await call("POST", "/sdcpp/v1/jobs/" + job + "/cancel").catch(() => {});
    try {
      for (let bad = 0; ;) {
        await wait(conf.poll || 300);
        let s; try { s = await call("GET", "/sdcpp/v1/jobs/" + job); bad = 0; } catch (e) { if (++bad > 5) throw e; continue; }
        if (s.status === "completed") {
          const b = Buffer.from(String(s.result?.images?.[0]?.b64_json || ""), "base64");
          if (b.length < 100 || b.readUInt32BE(0) !== 0x89504e47) throw new Error("the picture server sent no picture");
          return b;
        }
        if (s.status === "cancelled") return null;
        if (s.status === "failed") throw new Error(String(s.error?.message || "the picture could not be made").slice(0, 400));
        told(s.progress || {});
      }
    } finally { job = null; }
  }
  /// a free place under the chat's folder. The folder has to be the one it looks like: a link that leads elsewhere is not followed
  function place(prompt) {
    const dir = path.join(conf.cwd, "pictures"); mkdirSync(dir, { recursive: true });
    if (path.relative(realpathSync(conf.cwd), realpathSync(dir)).toLowerCase() !== "pictures") throw new Error("the folder \"pictures\" in this chat's folder leads somewhere else");
    const base = nameOf(prompt);
    for (let i = 1; ; i++) { const n = base + (i > 1 ? " " + i : "") + ".png"; if (!existsSync(path.join(dir, n))) return { rel: "pictures\\" + n, full: path.join(dir, n) }; }
  }

  // -------------------------------------------------------------- one message
  let busy = false;
  const queue = [];
  async function run(text) {
    busy = true; aborted = false; out({ type: "agent_start" });
    for (let t = text; t !== undefined && !aborted; t = queue.shift()) await turn(t);
    out({ type: "agent_settled", aborted }); busy = false;
  }
  async function turn(text) {
    const user = { role: "user", content: [{ type: "text", text }], timestamp: Date.now() };
    out({ type: "message_start", message: user }); keep(user); out({ type: "message_end", message: user });
    const p = plan(text, last, conf);
    if (p.say) return say(p.say);
    const id = "pic_" + randomBytes(6).toString("hex"), args = { words: p.prompt, size: p.w + " x " + p.h, ...(p.n > 1 ? { pictures: p.n } : {}) };
    out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
    const tc = { type: "toolCall", id, name: "paint", arguments: args };
    out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: 0, toolCall: tc } });
    const a = assistant([tc], "toolUse"); keep(a); out({ type: "message_end", message: a });
    out({ type: "tool_execution_start", toolCallId: id, toolName: "paint", args });
    const done = [], t0 = Date.now(); let bad = "", was = "";
    const seed0 = p.seed ?? randomInt(1, 2 ** 31 - 8);
    for (let i = 0; i < p.n && !aborted; i++) {
      const tell = (g) => {
        const step = g.stage === "sampling" && g.total ? "step " + Math.min(g.total, (g.completed || 0) + 1) + " of " + g.total : ({ preparing: "loading", conditioning: "reading your words", vae_decode: "finishing", encoding: "finishing" })[g.stage] || "";
        const w = (p.n > 1 ? "picture " + (i + 1) + " of " + p.n + (step ? ", " : "") : "") + step;
        if (w && w !== was) out({ type: "tool_execution_update", toolCallId: id, toolName: "paint", args, partialResult: { content: [{ type: "text", text: (was = w) }] } });
      };
      try {
        const b = await paint(p, seed0 + i, tell);
        if (!b) break;
        const f = place(p.prompt); writeFileSync(f.full, b, { flag: "wx" }); done.push({ file: f.rel, seed: seed0 + i });
      } catch (e) { bad = String(e?.message || e); break; }
    }
    const ms = Date.now() - t0;
    const r = { role: "toolResult", toolCallId: id, toolName: "paint", content: [{ type: "text", text: done.length ? done.map((d) => d.file + ", seed " + d.seed).join("\n") : aborted ? "Stopped." : bad || "No picture." }], isError: !done.length, timestamp: Date.now() };
    keep(r); out({ type: "tool_execution_end", toolCallId: id, toolName: "paint", result: { content: r.content }, isError: r.isError });
    if (done.length) {
      last = { prompt: p.prompt, w: p.w, h: p.h, seed: done.at(-1).seed };
      const names = done.map((d) => "`" + d.file + "`");
      say((done.length > 1 ? done.length + " pictures" : "Your picture") + ", " + p.w + " x " + p.h + ", made in " + took(ms) + ": " + names.join(", ") + (bad ? "\n\nThe next one failed: " + bad : ""), "stop", { picture: { ...last, files: done.map((d) => d.file) } });
    } else if (!aborted) say("", "error", { errorMessage: "No picture: " + (bad || "the picture server sent none") });
  }

  // -------------------------------------------------------------- RPC requests from Vabrik
  function onRequest(r) {
    const id = r.id;
    switch (r.type) {
      case "extension_ui_response": return;
      case "get_state": return reply(id, "get_state", { sessionId: sid, sessionFile: file, thinkingLevel: "off", isStreaming: busy, model: { id: conf.model, provider: "local", contextWindow: conf.contextWindow || 4096 } });
      case "prompt": {
        if (r.images?.length) return reply(id, "prompt", null, (conf.label || "This model") + " makes pictures from words. It cannot look at one.");
        const text = String(r.message ?? "");
        if (busy) { queue.push(text); return reply(id, "prompt", { disposition: "queued" }); }
        reply(id, "prompt", { disposition: "started" }); run(text); return;
      }
      case "get_messages": return reply(id, "get_messages", { messages });
      case "get_session_stats": return reply(id, "get_session_stats", { contextUsage: { tokens: 0, contextWindow: conf.contextWindow || 4096 } });
      case "set_thinking_level": return reply(id, "set_thinking_level", {});
      case "abort": aborted = busy; queue.length = 0; if (job) call("POST", "/sdcpp/v1/jobs/" + job + "/cancel").catch(() => {}); return reply(id, "abort", {});
      case "compact": return reply(id, "compact", null, "A picture model does not read the chat; there is nothing to compact.");
      default: return reply(id, r.type, null, "unsupported by the picture adapter: " + r.type);
    }
  }
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (ln) => { let r; try { r = JSON.parse(ln); } catch { return; } onRequest(r); });
  rl.on("close", () => { const j = job; aborted = true; if (!j) process.exit(0); call("POST", "/sdcpp/v1/jobs/" + j + "/cancel").catch(() => {}).finally(() => process.exit(0)); });
}
if (process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase()) main();
