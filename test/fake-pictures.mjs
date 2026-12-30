// Stand-in for the picture server (stable-diffusion.cpp's sd-server) in tests: the same addresses, key and job answers, and a small
// real PNG in the size asked for. For a model that makes videos it answers the script of films.mjs with test/clip.webm. Words in the prompt steer it: SLOW (steps take 400 ms), FAILS (the job fails), EMPTY (no picture). With FAKE_PICTURES_FLAT every picture is black.
import { readFileSync, appendFileSync } from "node:fs";
import http from "node:http";
import { deflateSync, crc32 } from "node:zlib";
const arg = (n, d) => { const i = process.argv.indexOf(n); return i < 0 ? d : process.argv[i + 1]; };
const key = readFileSync(arg("--api-key-file"), "utf8").trim(), log = process.env.FAKE_PICTURES_LOG;
if (process.argv.includes("--broken")) { console.error("[ERROR] could not load the model"); process.exit(1); }
const chunk = (t, d) => { const b = Buffer.alloc(12 + d.length); b.writeUInt32BE(d.length, 0); b.write(t, 4, "latin1"); d.copy(b, 8); b.writeUInt32BE(crc32(b.subarray(4, 8 + d.length)), 8 + d.length); return b; };
export function png(w, h, seed) {
  const h0 = Buffer.alloc(13); h0.writeUInt32BE(w, 0); h0.writeUInt32BE(h, 4); h0.set([8, 2, 0, 0, 0], 8);
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0, i = 0; y < h; y++) { i++; for (let x = 0; x < w; x++) { const d = Math.hypot(x - w * .68, y - h * .34) < h * .14; raw[i++] = d ? 250 : 40 + 150 * y / h + (seed % 60); raw[i++] = d ? 214 : 60 + 60 * y / h; raw[i++] = d ? 150 : 150 - 70 * y / h; } }
  if (process.env.FAKE_PICTURES_FLAT) raw.fill(0);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", h0), chunk("IDAT", deflateSync(raw, { level: 1 })), chunk("IEND", Buffer.alloc(0))]);
}
const jobs = new Map(); let n = 0;
// (a second of a boat with sound, 320 x 192)
// (as the engine makes it: with its script inside, in the block that lies empty in the file)
const clip = () => { const b = readFileSync(new URL("./clip.webm", import.meta.url)), words = Buffer.from('load_dit("models/a place of my own/film.gguf")'); let at = b.indexOf(Buffer.from("ec0100", "hex")); at = b.indexOf(Buffer.from("ec0100", "hex"), at + 1);
  const n = b.readUIntBE(at + 3, 6) + 9; b.writeUInt32BE(0x1254c367, at); b[at + 4] = 1; b.writeUIntBE(n - 12, at + 6, 6); b[at + 5] = 0; words.copy(b, at + 12); return b; };
http.createServer((q, s) => {
  const send = (c, o) => { const b = Buffer.from(typeof o === "string" ? o : JSON.stringify(o)); s.writeHead(c, { "content-type": "application/json", "content-length": b.length }); s.end(b); };
  if (q.url === "/") return send(200, "<!doctype html>");
  if (q.headers.authorization !== "Bearer " + key) return send(401, { error: { code: 401, message: "Invalid API Key" } });
  if (q.headers.origin) return send(403, { error: "Request origin is not allowed" });
  const l = []; q.on("data", (d) => l.push(d)); q.on("end", () => {
    const m = q.url.match(/^\/sdcpp\/v1\/jobs\/(\w+)(\/cancel)?$/);
    if (q.method === "POST" && q.url === "/sdcpp/v1/img_gen") {
      const b = JSON.parse(Buffer.concat(l).toString("utf8")), id = "job_" + ++n; if (log) appendFileSync(log, JSON.stringify(b) + "\n");
      if (!b.prompt || b.width % 16 || b.height % 16) return send(400, { error: { message: "bad request" } });
      jobs.set(id, { b, at: Date.now(), slow: /SLOW/.test(b.prompt) }); return send(202, { id, kind: "img_gen", status: "queued", poll_url: "/sdcpp/v1/jobs/" + id });
    }
    // making larger: the picture comes as bytes, the factor stands in the script
    if (q.method === "POST" && q.url === "/sdcpp/v1/dgl/jobs") {
      const b = JSON.parse(Buffer.concat(l).toString("utf8")), id = "job_" + ++n;
      if (/load_audio_vae/.test(b.source)) {
        const v = (k) => b.inputs[k].value, num = (r) => +b.source.match(r)?.[1], words = v("prompt");
        if (log) appendFileSync(log, JSON.stringify({ film: words, w: num(/latent_shape\(vae, width = (\d+)/) * 2, h: num(/latent_shape\(vae, width = \d+, height = (\d+)/) * 2, frames: num(/frames = (\d+)/), seed: num(/make_rng\("cuda", seed = (\d+)/),
          files: [...b.source.matchAll(/ load_\w+\("([^"]+)"/g)].map((m) => m[1]), first: b.inputs.first ? Buffer.from(v("first"), "base64").length : 0, framed: /fn encode_frame/.test(b.source) }) + "\n");
        jobs.set(id, { b: { prompt: words }, at: Date.now(), slow: /SLOW/.test(words), film: true, still: /still = image/.test(b.source) }); return send(202, { id, status: "queued" });
      }
      const pic = Buffer.from(b.inputs.picture.value, "base64");
      const f = +b.source.match(/shape\[1\] \* (\d)/)[1], w = pic.readUInt32BE(16), h = pic.readUInt32BE(20);
      if (log) appendFileSync(log, JSON.stringify({ upscale: f, w, h }) + "\n");
      jobs.set(id, { at: Date.now(), dgl: png(w * f, h * f, 1) }); return send(202, { id, status: "queued" });
    }
    const j = m && jobs.get(m[1]); if (!j) return send(404, "");
    if (m[2]) { j.cut = true; if (log) appendFileSync(log, JSON.stringify({ cancel: m[1] }) + "\n"); return send(200, { cancel_requested: true }); }
    if (j.cut) return send(200, { status: "cancelled", result: null, error: { code: "cancelled" } });
    if (j.dgl) return send(200, { status: "completed", result: { type: "dict", media: [{ name: "png", mime_type: "image/png", b64_json: j.dgl.toString("base64") }] } });
    if (j.film) {
      const k = Math.floor((Date.now() - j.at) / (j.slow ? 400 : 8));
      if (k < 11) return send(200, { status: "generating", progress: k < 8 ? { stage: "sampling", completed: k, total: 8 } : { stage: "sampling", completed: k - 8, total: 3 }, result: null });
      if (/FAILS/.test(j.b.prompt)) return send(200, { status: "failed", result: null, error: { code: "generation_failed", message: "not enough memory on the graphics card" } });
      return send(200, { status: "completed", result: { type: "dict", media: [{ name: "film", mime_type: "video/webm", b64_json: clip().toString("base64") }, ...(j.still ? [{ name: "still", mime_type: "image/png", b64_json: png(1280, 704, 1).toString("base64") }] : [])] } });
    }
    const total = j.b.sample_params.sample_steps, done = Math.floor((Date.now() - j.at) / (j.slow ? 400 : 8));
    if (done < total) return send(200, { status: "generating", progress: { stage: "sampling", completed: done, total, unit: "steps" }, result: null });
    if (/FAILS/.test(j.b.prompt)) return send(200, { status: "failed", result: null, error: { code: "generation_failed", message: "generate_image returned empty results" } });
    send(200, { status: "completed", result: { output_format: "png", images: /EMPTY/.test(j.b.prompt) ? [] : [{ index: 0, b64_json: png(j.b.width, j.b.height, j.b.seed).toString("base64") }] } });
  });
}).listen(+arg("--listen-port", "0"), "127.0.0.1", function () { console.log("listening on " + this.address().port); });
