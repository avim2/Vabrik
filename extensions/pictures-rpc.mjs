// Vabrik's adapter for a model that makes pictures (pictures.rs). It speaks Pi's RPC protocol on stdin/stdout like the other
// adapters, so a chat with such a model is an ordinary chat for the rest of Vabrik (history, queue, Stop, phone).
//
// The owner writes what they want to see; the words go to the picture server on this PC (127.0.0.1, with its key), and the
// picture is saved in the chat's folder, under pictures\. The answer names the file, so it stands under it as a card.
// Nothing else can happen here: there is no file tool, no command and no web in this file.
//
// A picture model does not know the chat. What it can understand of one is read here: "another one", "wide", "the same, but at
// night", "3 pictures of ...", "1536x1024", "seed 7", "upscale it", "a harbour in 4k".
//
// A model that makes videos (conf.film, src/pictures.rs) goes the same way: what a message asks for and the script for the engine are in
// films.mjs, the clip is saved under videos\, and a picture sent along is what the clip begins with.
//
// A model that was set up by one of the engine's own recipes (conf.recipe, conf.film.recipe) goes the same way with that recipe: recipes.mjs.
//
// Larger than the picture model paints: the same server then runs SeedVR2 over the picture (UPSCALE, a script of fixed text; the
// picture goes in as bytes and comes back as bytes). Its two files lie under models\picture-parts\seedvr2.
import { randomBytes, randomInt, randomUUID } from "node:crypto";
import { readFileSync, writeFileSync, existsSync, mkdirSync, realpathSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { makeLog } from "./shared.mjs";
import { SCRIPT, bare, fit, framesOf, inputsOf, planFilm, sizeOf } from "./films.mjs";
import { jobOf, lengthOf, recipe } from "./recipes.mjs";

export const SHAPES = { square: [1024, 1024], wide: [1344, 768], tall: [768, 1344] };
const MOST = 4, STEP = 16;
const NUM = { one: 1, a: 1, two: 2, three: 3, four: 4, five: 5, six: 6 };
const shapeOf = (w) => ({ wide: "wide", wider: "wide", landscape: "wide", tall: "tall", taller: "tall", portrait: "tall", square: "square" })[w.toLowerCase()];

// "4k", "higher resolution", "hi-res": as a whole message about the picture before, or set off at the end of a new one
const BIG = "(?:4k|uhd|(?:a )?(?:higher|high|hi)[- ]?res(?:olution)?)";
const UPSCALE_IT = new RegExp("^(?:(?:can|could) you )?(?:please )?(?:(?:upscale|enlarge)(?: (?:it|that|this|the (?:last )?(?:picture|image|one)))?(?: (?:to |in )?(?:4k|uhd|([234]) ?x))?" +
  "|(?:(?:make|give|do|show|get|i want|i'd like)(?: me)? )?(?:(?:it|that|this|the same|same|the (?:last )?(?:picture|image|one)) )?(?:but )?(?:(?:in|as|at|to) )?(?:" + BIG + "|(?:a )?larger|upscaled)(?: (?:version|one|output|picture|image))?)$", "i");
const BIG_END = new RegExp("(?:[,;] *(?:(?:in|at) )?| (?:in|at) )" + BIG + "(?: please)?[.!? ]*$", "i");
const BIG_START = new RegExp("^((?:(?:please )?(?:make|draw|paint|create|generate|show)(?: me)? )?(?:an? |the )?)(?:4k|uhd|(?:higher|high|hi)[- ]?res(?:olution)?) (?=(?:picture|image|photo)\\b)", "i");
/// how many times larger a w x h picture is made: enough for 4K on its long side, at most about 17 million points (4096 x 4096)
export function factorFor(w, h, asked) {
  return Math.min(asked || Math.ceil(3840 / Math.max(w, h)), Math.floor(Math.sqrt(17e6 / (w * h))));
}

/// what a message asks for: { prompt, w, h, n, seed, big }, { upscale, factor } for the picture before, or { say } when there is nothing to make. `last`: the picture before it
export function plan(text, last, conf = {}) {
  const shapes = { ...SHAPES, ...conf.shapes }, max = conf.maxSide || 2048;
  let t = String(text || "").replace(/\s+/g, " ").trim(), size = null, n = 1, seed = null;
  const bare = t.replace(/^(please|now|ok|okay|and)[ ,]+/i, "").replace(/[ ,]*(please)?[.! ]*$/i, "");
  const from = (o) => ({ prompt: last.prompt, w: last.w, h: last.h, n: 1, seed: null, ...(last.big ? { big: true } : {}), ...o });
  const up = bare.replace(/[?.! ]+$/, "").replace(/[ ,]*please$/i, "").match(UPSCALE_IT);
  if (up) {
    if (!last?.files?.length) return { say: "There is no picture in this chat yet. Write what you want to see, with \"in 4k\" at the end for a large one." };
    return { upscale: true, factor: +up[1] || null };
  }
  // about the picture before this one
  let m = bare.match(/^(?:(?:make|try|show|give|do)(?: me)? )?(?:it |that |this )?(?:again|(?:(one|two|three|four|\d) )?(?:another|more|others?)(?: ones?| pictures?| tries| try)?|(?:an)?other one|a new try|retry|repeat)$/i);
  if (m) {
    if (!last) return { say: "There is no picture in this chat yet. Write what you want to see." };
    return from({ n: Math.min(MOST, Math.max(1, NUM[(m[1] || "").toLowerCase()] || +m[1] || 1)) });
  }
  m = bare.match(/^(?:(?:make|do|try) )?(?:it |that |this |the same(?:,)? |same |again )?(?:but )?(?:in |as )?(?:a )?(wide|wider|landscape|tall|taller|portrait|square)(?: one| format| picture| image)?$/i);
  if (m && last) { const [w, h] = shapes[shapeOf(m[1])]; return from({ w, h, seed: last.seed }); }
  m = t.match(/^(?:the same|same)(?: one| thing| scene| picture)?(?:[ ]*[,:;-]+ *| +(?=(?:but|only|just|now|with|without|in|at|as|on|and) ))(?:but |only |just |now )?(?:with |in |at )?(.+)$/i);
  if (m && last) {
    const add = t.slice(t.length - m[1].length), word = t.slice(0, t.length - add.length).match(/(with|in|at) $/i)?.[0] || "";
    return from({ prompt: last.prompt.replace(/[ ,.;]+$/, "") + ", " + (word + add).trim(), seed: last.seed });
  }
  // "make it snowy", "but at night", "now with a dog": the picture before it, changed ("now a red car" is a new one)
  m = t.match(/^(?:(?:please |now |and |then )*make (?:it|this|that|the picture)(?: look)?|but|(?:and |now )*(?:and|now)(?= (?:with|in|at|as|on|from|under) ))[ ,:]+(.+?)(?:,? please)?[.! ]*$/i);
  if (m && last && m[1].length > 1) return from({ prompt: last.prompt.replace(/[ ,.;]+$/, "") + ", " + m[1], seed: last.seed });
  // a new one: what is said about its form and size comes off, the rest goes to the model word for word
  let big = false;
  const large = () => { t = t.replace(BIG_END, () => { big = true; return ""; }).replace(BIG_START, (_, a) => { big = true; return a; }); };
  large();
  t = t.replace(/[ ,;(]*\bseed[ :=]*(\d{1,9})\b\)?/i, (_, s) => { seed = +s; return ""; });
  t = t.replace(/[ ,;(]*\b(\d{3,4}) ?[x\u00d7] ?(\d{3,4})\b(?: ?(?:px|pixels?))?\)?/i, (_, w, h) => { size = fit(+w, +h, max, conf.recipe ? 32 : STEP); return ""; });
  t = t.replace(/^(?:make |draw |paint |create |generate |show )?(?:me )?(two|three|four|five|six|[2-9]) (?:different )?(?:pictures?|images?|photos?|versions?|drawings?|variants?|tries) (?:of |with |showing )?/i, (_, k) => { n = Math.min(MOST, NUM[k.toLowerCase()] || +k); return ""; });
  t = t.replace(/^(?:please )?(?:make|draw|paint|create|generate|show)(?: me)? (?:an? |the )?(?:(wide|tall|square|landscape|portrait) )?(?:picture|image)(?: of| showing| with)? /i, (_, s) => { if (s) size ||= shapes[shapeOf(s)]; return ""; });
  t = t.replace(/[,;.] *(?:in )?(wide|landscape|tall|portrait|square)(?: format| picture| image)?[.! ]*$/i, (_, s) => { size ||= shapes[shapeOf(s)]; return ""; });
  large(); // "a cat in 4k, wide"
  t = t.trim().replace(/^[,;: ]+/, "");
  if (!t) return last ? from({ w: size?.[0] || last.w, h: size?.[1] || last.h, n, seed, ...(big ? { big } : {}) }) : { say: "Write what you want to see." };
  const [w, h] = size || shapes.square;
  return { prompt: t, w, h, n, seed, ...(big ? { big } : {}) };
}
/// a file name from the first words of what was asked for
export function nameOf(prompt) {
  const w = prompt.normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim().split(" ").slice(0, 7).join(" ").slice(0, 60).trim().replace(/( (a|an|the|of|on|in|at|to|by|for|from|with|and|or|its|into|onto|through|over|under|his|her|their))+$/, "");
  return !w || /^(con|prn|aux|nul|com\d|lpt\d)$/.test(w) ? "picture" : w;
}
/// The engine writes its script into a picture that a script made, and with it the places of the model's files. Nobody who is sent the picture needs that:
/// a PNG's pieces of text are left out. Anything unexpected: the picture stays as it is
export function plainPng(b) {
  const l = [b.subarray(0, 8)];
  for (let at = 8; at < b.length;) {
    const till = at + 8 < b.length ? at + 12 + b.readUInt32BE(at) : Infinity;
    if (till > b.length) return b;
    if (!/^(tEXt|zTXt|iTXt)$/.test(b.toString("latin1", at + 4, at + 8))) l.push(b.subarray(at, till));
    at = till;
  }
  return Buffer.concat(l);
}
/// what went wrong, in words that say what to do; anything unknown stays as the engine put it. `e`: an error of this program or the engine's own words
export function plain(e) {
  const t = String(e?.message || e), code = e?.code || "";
  if (/^(ECONNREFUSED|ECONNRESET|EPIPE)$/.test(code) || /socket hang up/.test(t)) return "the engine that makes them has stopped. Send your words again, and it starts anew";
  if (/OutOf(Device|Host|Pool)Memory|out of memory|not enough memory|failed to allocate/i.test(t)) return "the graphics card has not enough free memory for this. Ask for a smaller size, or close other programs that use the card";
  if (code === "ENOSPC") return "the drive is full. Make some room on it and send your words again";
  if (/^(ENOENT|ENOTDIR|EISDIR)$/.test(code)) return "a file or folder of this chat is not there any more. It may have been moved or deleted";
  if (/^(EACCES|EPERM|EROFS|EBUSY)$/.test(code)) return "this chat's folder cannot be written to. It may be read-only, or the file is open in another program";
  if (/seedvr2/i.test(t)) return "the two files that make a picture larger are not on this PC. They belong in models/picture-parts/seedvr2";
  return t;
}
const took = (ms) => (ms < 1500 ? "1 second" : ms < 90000 ? Math.round(ms / 1000) + " seconds" : Math.round(ms / 6000) / 10 + " minutes");

// SeedVR2 3B, one step, the VAE in tiles (from stable-diffusion.cpp's dgl-templates/seedvr2). Its paths are read from the
// server's folder, the main one.
const UPSCALE = (factor) => `
fn upscale_window(frames, dit, vae, embedding, rng) {
    shape = tensor::shape(frames)
    width = shape[1] * ${factor}
    height = shape[2] * ${factor}
    count = shape[3]
    aligned_width = math::ceil_div(width, 16) * 16
    aligned_height = math::ceil_div(height, 16) * 16
    planar = tensor::permute(tensor::cast(frames, "f32"), axes = [1, 2, 3, 0])
    scaled = tensor::clamp(tensor::interpolate(tensor::div(planar, 255.0), [width, height], mode = "bicubic"), min = 0, max = 1)
    padded = tensor::pad(scaled, [0, aligned_width - width, 0, aligned_height - height])
    pixels = tensor::reshape(padded, [aligned_width, aligned_height, count, 3, 1])
    tiles = tiling(tile_size_w = 768, tile_size_h = 768, target_overlap = 0.25)
    condition_latent = vae_to_dit_latents(vae, vae_encode(vae, pixels, rng = rng, posterior = "mode", tiling = tiles))
    encoded_shape = tensor::shape(condition_latent)
    mask = tensor::full([encoded_shape[0], encoded_shape[1], encoded_shape[2], 1, encoded_shape[4]], 1)
    condition = { crossattn = embedding, concat = tensor::concat([condition_latent, mask], axis = 3) }
    noise = tensor::randn_like(condition_latent, rng = rng)
    latent = sample(noise, tensor::vector([1.0, 0.0]), predict = predictor(dit, condition), method = "euler", rng = rng)
    decoded = vae_decode(vae, dit_to_vae_latents(vae, latent), dtype = "f32", tiling = tiles)
    cropped = tensor::crop(decoded, axes = [0, 1, 2], start = [0, 0, 0], size = [width, height, count])
    flat = tensor::reshape(cropped, [width, height, count, 3])
    return tensor::cast(tensor::mul(tensor::permute(flat, axes = [3, 0, 1, 2]), 255.0), "u8")
}

fn main(picture) {
    dit = load_dit("models/picture-parts/seedvr2/seedvr2_3b_int8_convrot.safetensors")
    vae = load_vae("models/picture-parts/seedvr2/seedvr2_ema_vae_fp16.safetensors")
    rng = make_rng("cuda", seed = 42)
    frames = tensor::unsqueeze(image::decode(picture, channels = 3), axis = 3)
    output = upscale_window(frames, dit, vae, seedvr2::positive_embedding(dit), rng)
    return {png = image::encode(output[:, :, :, 0], format = "png")}
}
`;

function main() {
  const conf = JSON.parse(process.env.OD_PICTURES_CONF || "{}");
  delete process.env.OD_PICTURES_CONF;

  // -------------------------------------------------------------- output (Pi RPC framing: one JSON object per line)
  const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
  const log = makeLog(out);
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
    log(file, { type: "message", id: randomBytes(4).toString("hex"), timestamp: new Date().toISOString(), message: m });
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
  const PNG = 0x89504e47, WEBM = 0x1a45dfa3;
  /// what a recipe made: its picture or its clip, whichever it hands back beside it
  const found = (kind) => (r) => (r?.media || []).map((m) => m?.b64_json || "").find((b) => { const x = Buffer.from(b.slice(0, 8), "base64"); return x.length > 3 && x.readUInt32BE(0) === kind; });
  /// sends a job and waits for it: the PNG (or film) that `pick` finds in its result, or null when it was stopped
  async function follow(at, body, pick, told, kind = PNG) {
    const j = await call("POST", at, body);
    job = j.id;
    if (aborted) await call("POST", "/sdcpp/v1/jobs/" + job + "/cancel").catch(() => {});
    try {
      for (let bad = 0; ;) {
        await wait(conf.poll || 300);
        let s; try { s = await call("GET", "/sdcpp/v1/jobs/" + job); bad = 0; } catch (e) { if (++bad > 5) throw e; continue; }
        if (s.status === "completed") {
          const b = Buffer.from(String(pick(s.result) || ""), "base64");
          if (b.length < 100 || b.readUInt32BE(0) !== kind) throw new Error(kind === PNG ? "the picture server sent no picture" : "the engine sent no film");
          return b;
        }
        if (s.status === "cancelled") return null;
        if (s.status === "failed") throw new Error(String(s.error?.message || "the picture could not be made").slice(0, 400));
        told(s.progress || {});
      }
    } finally { job = null; }
  }
  function paint(p, seed, told) {
    if (conf.recipe) return follow("/sdcpp/v1/dgl/jobs", jobOf(conf.recipe, { prompt: p.prompt, w: p.w, h: p.h, seed, files: conf.files }), found(PNG), told);
    const guidance = { txt_cfg: conf.cfg ?? 1, ...(conf.distilled != null ? { distilled_guidance: conf.distilled } : {}) };
    return follow("/sdcpp/v1/img_gen", { prompt: p.prompt, negative_prompt: conf.negative || "", width: p.w, height: p.h, seed, batch_count: 1, output_format: "png", embed_image_metadata: false, sample_params: { sample_steps: conf.steps || 8, guidance, ...(conf.sampler ? { sample_method: conf.sampler } : {}) } }, (r) => r?.images?.[0]?.b64_json, told);
  }
  const enlarge = (png, factor, told) => follow("/sdcpp/v1/dgl/jobs", { source: UPSCALE(factor), inputs: { picture: { type: "bytes", value: png.toString("base64") } } }, (r) => r?.media?.[0]?.b64_json, told);
  /// how many pictures a clip has
  const count = (secs) => (conf.film.recipe ? lengthOf(secs, recipe(conf.film.recipe) || { step: 1, plus: 0 }, conf.film.fps) : framesOf(secs, conf.film.fps));
  const shoot = (p, seed, first, told) => conf.film.recipe ? follow("/sdcpp/v1/dgl/jobs", jobOf(conf.film.recipe, { prompt: p.prompt, w: p.w, h: p.h, frames: count(p.secs), fps: conf.film.fps, seed, first, files: conf.film.files }), found(WEBM), told, WEBM) : follow("/sdcpp/v1/dgl/jobs", { source: SCRIPT({ w: p.w, h: p.h, frames: framesOf(p.secs, conf.film.fps), fps: conf.film.fps, seed, framed: !!first, files: conf.film.files }), inputs: inputsOf(p.prompt, first) },
    (r) => r?.media?.[0]?.b64_json, told, WEBM);
  /// the pictures of `files` (under the chat's folder) made larger, one tool step: { made, bad }
  async function larger(files, prompt, w, h, factor) {
    const size = w * factor + " x " + h * factor, id = "big_" + randomBytes(6).toString("hex"), args = { words: prompt, size, ...(files.length > 1 ? { pictures: files.length } : {}) };
    out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
    const tc = { type: "toolCall", id, name: "paint", arguments: args };
    out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: 0, toolCall: tc } });
    const a = assistant([tc], "toolUse"); keep(a); out({ type: "message_end", message: a });
    out({ type: "tool_execution_start", toolCallId: id, toolName: "paint", args });
    const made = []; let bad = "", was = "";
    for (let i = 0; i < files.length && !aborted; i++) {
      const tell = () => {
        const w = (files.length > 1 ? "picture " + (i + 1) + " of " + files.length + ", " : "") + "making it larger, about a minute";
        if (w !== was) out({ type: "tool_execution_update", toolCallId: id, toolName: "paint", args, partialResult: { content: [{ type: "text", text: (was = w) }] } });
      };
      try {
        tell();
        // only a picture of this chat's own folder "pictures" is read
        const from = path.join(conf.cwd, "pictures", path.win32.basename(files[i]));
        const b = await enlarge(readFileSync(from), factor, tell);
        if (!b) break;
        const f = place(prompt, " " + size); writeFileSync(f.full, plainPng(b), { flag: "wx" }); made.push(f.rel);
      } catch (e) { bad = plain(e); break; }
    }
    const r = { role: "toolResult", toolCallId: id, toolName: "paint", content: [{ type: "text", text: made.length ? made.join("\n") : aborted ? "Stopped." : bad || "No picture." }], isError: !made.length, timestamp: Date.now() };
    keep(r); out({ type: "tool_execution_end", toolCallId: id, toolName: "paint", result: { content: r.content }, isError: r.isError });
    return { made, bad, size };
  }
  /// a free place under the chat's folder. The folder has to be the one it looks like: a link that leads elsewhere is not followed
  function place(prompt, more = "", under = "pictures", end = ".png") {
    const dir = path.join(conf.cwd, under); mkdirSync(dir, { recursive: true });
    if (path.relative(realpathSync(conf.cwd), realpathSync(dir)).toLowerCase() !== under) throw new Error("the folder \"" + under + "\" in this chat's folder leads somewhere else");
    const base = nameOf(prompt).replace(/^picture$/, under === "videos" ? "clip" : "picture");
    for (let i = 1; ; i++) { const n = base + more + (i > 1 ? " " + i : "") + end; if (!existsSync(path.join(dir, n))) return { rel: under + path.sep + n, full: path.join(dir, n) }; }
  }

  // -------------------------------------------------------------- one message
  let busy = false;
  const queue = [];
  async function run(text, image) {
    busy = true; aborted = false; out({ type: "agent_start" });
    for (let t = { text, image }; t !== undefined && !aborted; t = queue.shift()) await (conf.film ? film(t.text, t.image) : turn(t.text));
    out({ type: "agent_settled", aborted }); busy = false;
  }
  /// a clip, or a few of them. `image`: the picture that came with the message
  async function film(text, image) {
    const user = { role: "user", content: [...(text ? [{ type: "text", text }] : []), ...(image ? [{ type: "image", data: image.data, mimeType: image.mimeType }] : [])], timestamp: Date.now() };
    out({ type: "message_start", message: user }); keep(user); out({ type: "message_end", message: user });
    const said = text.replace(/\n*<attached files="[\s\S]*$/, ""), size = image ? sizeOf(Buffer.from(image.data, "base64")) : null;
    if (image && !size) return say("A clip can begin with a PNG or JPEG picture. This one is neither.");
    // (some kinds only go by words, and some only go on from a picture)
    const words = conf.film.words !== false, begins = conf.film.recipe ? !!conf.film.first : true;
    if (image && !begins) return say("This model makes clips from words alone. Send your words without the picture.");
    // (the chat made pictures before, with another model: a message about the last one makes a clip that begins with it)
    const before = last && !last.secs ? { ...last, secs: conf.film.seconds || 5, seed: null, framed: undefined } : last, png = begins && !image && last && !last.secs ? last.files?.at(-1) : null;
    let own = null; if (png) try { own = readFileSync(path.join(conf.cwd, "pictures", path.win32.basename(png))); } catch {}
    let p = planFilm(said, before, conf.film, size), still = false;
    if (own && sizeOf(own)) { const q = planFilm(said, { ...before, still: true }, conf.film, sizeOf(own)), fresh = planFilm(said, null, conf.film); if (!q.say && (fresh.say || fresh.prompt !== q.prompt)) { p = q; still = true; } }
    if (p.say) return say(p.say);
    // (once more from the same picture: it stands with the message it came with, or in the chat's folder)
    const began = image ? user.timestamp : still ? path.win32.basename(png) : p.framed;
    const kept = (f) => { if (typeof f === "string") try { return readFileSync(path.join(conf.cwd, "pictures", path.win32.basename(f))).toString("base64"); } catch { return null; } return messages.find((m) => m.role === "user" && m.timestamp === f)?.content?.find?.((c) => c.type === "image")?.data; };
    const first = image?.data || (began ? kept(began) : null);
    if (began && !first) return say("The picture that this clip began with is not here any more. Send it again with your words.");
    if (first && !begins) return say("This model makes clips from words alone, and the clip before began with a picture. Write what should happen in a new one.");
    if (!first && !words) return say("This model begins each clip with a picture. Send one, and say what should happen in it.");
    const id = "clip_" + randomBytes(6).toString("hex"), args = { words: p.prompt, size: p.w + " x " + p.h, seconds: p.secs, ...(p.n > 1 ? { clips: p.n } : {}), ...(first ? { begins: still ? "with the last picture" : "with your picture" } : {}) };
    out({ type: "message_start", message: { role: "assistant", content: [], timestamp: Date.now() } });
    const tc = { type: "toolCall", id, name: "film", arguments: args };
    out({ type: "message_update", assistantMessageEvent: { type: "toolcall_end", contentIndex: 0, toolCall: tc } });
    const a = assistant([tc], "toolUse"); keep(a); out({ type: "message_end", message: a });
    out({ type: "tool_execution_start", toolCallId: id, toolName: "film", args });
    const done = [], t0 = Date.now(), seed0 = p.seed ?? randomInt(1, 2 ** 31 - 40000); let bad = "", was = "";
    const wide = conf.film.shapes?.wide || [1280, 704];
    // (told from what a usual clip took on this PC: twice as long takes about twice as long)
    const ms = conf.film.takes ? (conf.film.takes * 1000 * count(p.secs) * p.w * p.h) / (count(conf.film.seconds || 5) * wide[0] * wide[1]) : 0;
    for (let i = 0; i < p.n && !aborted; i++) {
      let fine = false, far = 0;
      const tell = (g) => {
        // (the second round of a recipe is not always one for the detail)
        if (g.stage === "sampling" && g.total) { if (far && (g.completed || 0) < far - 1) fine = true; far = g.completed || 0; }
        const second = conf.film.recipe ? "second part, step " : "adding detail, step ";
        const step = g.stage === "sampling" && g.total ? (fine ? second : "step ") + Math.min(g.total, (g.completed || 0) + 1) + " of " + g.total : fine ? "finishing" : far ? (conf.film.recipe ? "finishing" : "adding detail") : "loading";
        const w = (p.n > 1 ? "clip " + (i + 1) + " of " + p.n + ", " : "") + step + (ms > 20000 ? ", about " + took(ms) + (p.n > 1 ? " each" : " in all") : "");
        if (w !== was) out({ type: "tool_execution_update", toolCallId: id, toolName: "film", args, partialResult: { content: [{ type: "text", text: (was = w) }] } });
      };
      try {
        tell({});
        const b = await shoot(p, seed0 + i, first, tell);
        if (!b) break;
        const f = place(p.prompt, "", "videos", ".webm"); writeFileSync(f.full, bare(b), { flag: "wx" }); done.push({ file: f.rel, seed: seed0 + i });
      } catch (e) { bad = plain(e); break; }
    }
    const r = { role: "toolResult", toolCallId: id, toolName: "film", content: [{ type: "text", text: done.length ? done.map((d) => d.file + ", seed " + d.seed).join("\n") : aborted ? "Stopped." : bad || "No clip." }], isError: !done.length, timestamp: Date.now() };
    keep(r); out({ type: "tool_execution_end", toolCallId: id, toolName: "film", result: { content: r.content }, isError: r.isError });
    if (done.length) {
      last = { prompt: p.prompt, w: p.w, h: p.h, secs: p.secs, seed: done.at(-1).seed, files: done.map((d) => d.file), ...(first ? { framed: began } : {}) };
      const each = p.secs + (p.secs === 1 ? " second, " : " seconds, ") + p.w + " x " + p.h;
      say((done.length > 1 ? done.length + " clips" : "Your clip") + ", " + each + ", made in " + took(Date.now() - t0) + ": " + done.map((d) => "`" + d.file + "`").join(", ") +
        (p.cut ? "\n\nThis is the most that this model makes here: " + (conf.film.most || 10) + " seconds, and about " + wide[0] + " x " + wide[1] + " points." : "") + (bad ? "\n\nThe next one failed: " + bad : ""), "stop", { picture: last });
    } else if (!aborted) say("", "error", { errorMessage: "No clip: " + (bad || "the engine sent none") });
  }
  async function turn(text) {
    const user = { role: "user", content: [{ type: "text", text }], timestamp: Date.now() };
    out({ type: "message_start", message: user }); keep(user); out({ type: "message_end", message: user });
    // (after a clip, made with another model: its words and form hold, but there is no picture to make larger)
    const p = plan(text, last?.secs ? { prompt: last.prompt, w: last.w, h: last.h, seed: null } : last, conf);
    if (p.say) return say(p.say);
    if (p.upscale) {
      const factor = factorFor(last.w, last.h, p.factor);
      if (factor < 2) return say("The last picture, " + last.w + " x " + last.h + ", is already as large as this PC makes them.");
      const t1 = Date.now(), r = await larger(last.files, last.prompt, last.w, last.h, factor);
      if (r.made.length) say("Made larger, " + r.size + ", in " + took(Date.now() - t1) + ": " + r.made.map((f) => "`" + f + "`").join(", ") + (r.bad ? "\n\nThe next one failed: " + r.bad : ""), "stop", { picture: last });
      else if (!aborted) say("", "error", { errorMessage: "Not made larger: " + (r.bad || "the picture server sent none") });
      return;
    }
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
        const f = place(p.prompt); writeFileSync(f.full, plainPng(b), { flag: "wx" }); done.push({ file: f.rel, seed: seed0 + i });
      } catch (e) { bad = plain(e); break; }
    }
    const ms = Date.now() - t0;
    const r = { role: "toolResult", toolCallId: id, toolName: "paint", content: [{ type: "text", text: done.length ? done.map((d) => d.file + ", seed " + d.seed).join("\n") : aborted ? "Stopped." : bad || "No picture." }], isError: !done.length, timestamp: Date.now() };
    keep(r); out({ type: "tool_execution_end", toolCallId: id, toolName: "paint", result: { content: r.content }, isError: r.isError });
    if (done.length) {
      last = { prompt: p.prompt, w: p.w, h: p.h, seed: done.at(-1).seed, files: done.map((d) => d.file), ...(p.big ? { big: true } : {}) };
      let names = done.map((d) => "`" + d.file + "`"), size = p.w + " x " + p.h, more = bad ? "\n\nThe next one failed: " + bad : "";
      const factor = p.big && !aborted ? factorFor(p.w, p.h) : 1;
      if (factor > 1) {
        const r = await larger(last.files, p.prompt, p.w, p.h, factor);
        if (r.made.length) { names = r.made.map((f) => "`" + f + "`"); size = r.size; more += "\n\nThe " + p.w + " x " + p.h + " original is beside it."; }
        if (r.bad) more += "\n\nNot made larger: " + r.bad;
      }
      say((done.length > 1 ? done.length + " pictures" : "Your picture") + ", " + size + ", made in " + took(Date.now() - t0) + ": " + names.join(", ") + more, "stop", { picture: last });
    } else if (!aborted) say("", "error", { errorMessage: "No picture: " + (bad || "the picture server sent none") });
  }

  // -------------------------------------------------------------- RPC requests from Vabrik
  function onRequest(r) {
    const id = r.id;
    switch (r.type) {
      case "extension_ui_response": return;
      case "get_state": return reply(id, "get_state", { sessionId: sid, sessionFile: file, thinkingLevel: "off", isStreaming: busy, model: { id: conf.model, provider: "local", contextWindow: conf.contextWindow || 4096 } });
      case "prompt": {
        if (conf.film ? r.images?.length > 1 : r.images?.length) return reply(id, "prompt", null, (conf.label || "This model") + (conf.film ? " begins a clip with one picture, not with several." : " makes pictures from words. It cannot look at one."));
        const text = String(r.message ?? "");
        if (busy) { queue.push({ text, image: r.images?.[0] }); return reply(id, "prompt", { disposition: "queued" }); }
        reply(id, "prompt", { disposition: "started" }); run(text, r.images?.[0]); return;
      }
      case "get_messages": return reply(id, "get_messages", { messages });
      case "get_session_stats": return reply(id, "get_session_stats", { contextUsage: { tokens: 0, contextWindow: conf.contextWindow || 4096 } });
      case "set_thinking_level": return reply(id, "set_thinking_level", {});
      case "abort": aborted = busy; queue.length = 0; if (job) call("POST", "/sdcpp/v1/jobs/" + job + "/cancel").catch(() => {}); return reply(id, "abort", {});
      case "compact": return reply(id, "compact", null, (conf.film ? "A video" : "A picture") + " model does not read the chat; there is nothing to compact.");
      default: return reply(id, r.type, null, "unsupported by the picture adapter: " + r.type);
    }
  }
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (ln) => { let r; try { r = JSON.parse(ln); } catch { return; } onRequest(r); });
  rl.on("close", () => { const j = job; aborted = true; if (!j) process.exit(0); call("POST", "/sdcpp/v1/jobs/" + j + "/cancel").catch(() => {}).finally(() => process.exit(0)); });
}
if (process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase()) main();
