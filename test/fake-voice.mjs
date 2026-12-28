// Stand-in for audio.cpp's two programs in the voice tests (src\selftest_natural.rs, src\ui\voicetest.rs): the server that speaks and the
// tool that makes a voice from a description. It speaks tones: 300 Hz for a ready-made voice, 500 Hz for one the owner made.
//   node fake-voice.mjs <folder> <the arguments of the real program>
// In the folder: log.jsonl (what it was asked), card.json ({free, total} bytes, or null: no card), and files that make it misbehave:
// slow (slower than speech), crash (the server ends at once), mute (the maker makes nothing).
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
const [dir, ...a] = process.argv.slice(2), arg = (n) => (a.includes(n) ? a[a.indexOf(n) + 1] : undefined), has = (f) => fs.existsSync(path.join(dir, f));
const log = (o) => fs.appendFileSync(path.join(dir, "log.jsonl"), JSON.stringify({ ...o, pid: process.pid }) + "\n");
const wav = (s, hz, sr = 44100) => {
  const n = Math.round(s * sr), b = Buffer.alloc(44 + n * 2);
  b.write("RIFF"); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(sr, 24); b.writeUInt32LE(sr * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(9000 * Math.sin((2 * Math.PI * hz * i) / sr)), 44 + i * 2);
  return b;
};
if (a.includes("--list-devices")) {
  const c = has("card.json") ? JSON.parse(fs.readFileSync(path.join(dir, "card.json"), "utf8")) : { free: 15e9, total: 16e9 };
  const d = [{ backend: "cpu", index: 0, name: "CPU", type: "cpu", memory: { free_bytes: 1e10, total_bytes: 6e10 } }];
  if (c) d.unshift({ backend: "vulkan", index: 0, name: "Vulkan0", type: "gpu", memory: { free_bytes: c.free, total_bytes: c.total } });
  console.log(JSON.stringify({ schema_version: 1, devices: d }));
} else if (arg("--task") === "vdes" || a.some((x) => x.startsWith("template_name="))) {
  log({ make: a });
  setTimeout(() => { if (!has("mute")) fs.writeFileSync(arg("--out"), wav(3, 500)); }, 300);
} else {
  log({ start: a, secrets: Object.keys(process.env).filter((k) => /TOKEN|SECRET|API_KEY/i.test(k)) });
  if (has("crash")) process.exit(3);
  http.createServer((q, r) => {
    if (q.url === "/health") return void r.end('{"status":"ok"}');
    let b = "";
    q.on("data", (c) => (b += c)).on("end", () => {
      const o = JSON.parse(b), s = Math.max(0.6, o.input.length / 15);
      log({ say: o });
      setTimeout(() => r.writeHead(200, { "Content-Type": "audio/wav" }).end(wav(s, o.voice_ref ? 500 : 300)), has("slow") ? s * 2000 : s * 40);
    });
  }).listen(+arg("--port"), arg("--host"));
}
