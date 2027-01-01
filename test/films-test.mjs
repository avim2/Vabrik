// node test/films-test.mjs : what a message to a model that makes videos asks for (extensions/films.mjs), the script for the engine, and
// the adapter (extensions/pictures-rpc.mjs) against the stand-in for the engine
import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync, readdirSync, mkdirSync } from "node:fs";
import os from "node:os"; import path from "node:path"; import readline from "node:readline"; import { fileURLToPath } from "node:url";
import { bare, planFilm, sizeOf, framesOf, SCRIPT, inputsOf } from "../extensions/films.mjs";
const HERE = path.dirname(fileURLToPath(import.meta.url)), T = mkdtempSync(path.join(os.tmpdir(), "od-films-")); let bad = 0, n = 0;
const ok = (w, c, x) => { n++; if (!c) { bad++; console.log("FAIL " + w, JSON.stringify(x)?.slice(0, 700)); } else console.log("ok   " + w); };
const is = (w, a, b) => ok(w, JSON.stringify(a) === JSON.stringify(b), { got: a, want: b });
// what a message asks for: words, size, seconds, how many, seed
const L = { prompt: "A red boat on a lake", w: 1280, h: 704, secs: 5, seed: 9 }, p = (t, l, pic) => { const r = planFilm(t, l, {}, pic); return r.say ? "say" : [r.prompt, r.w, r.h, r.secs, r.n, r.seed, ...(r.cut ? ["cut"] : [])]; };
is("words go through as they are", p("A dog runs on the beach, barking"), ["A dog runs on the beach, barking", 1280, 704, 5, 1, null]);
is("a length in the sentence", p("make me an 8-second clip of a dog on the beach"), ["a dog on the beach", 1280, 704, 8, 1, null]);
is("a length at the end", p("A bell rings, 7 seconds"), ["A bell rings", 1280, 704, 7, 1, null]);
is("a moment in the clip is no length", p("A dog waits. After two seconds the door opens"), ["A dog waits. After two seconds the door opens", 1280, 704, 5, 1, null]);
is("a film studio is no form", p("a cat in a film studio looks up"), ["a cat in a film studio looks up", 1280, 704, 5, 1, null]);
is("tall", p("a tall video of rain on a window"), ["rain on a window", 704, 1280, 5, 1, null]); is("tall, short words", p("make a short vertical 6 second video of rain"), ["rain", 704, 1280, 6, 1, null]);
is("a tall tree is no tall clip", p("a tall tree falls"), ["a tall tree falls", 1280, 704, 5, 1, null]); is("square at the end", p("3 clips of a cat, square"), ["a cat", 960, 960, 5, 3, null]);
is("a seed", p("a bell rings, seed 7"), ["a bell rings", 1280, 704, 5, 1, 7]); is("longer than it can", p("a storm, 60 seconds"), ["a storm", 1280, 704, 10, 1, null, "cut"]);
is("a size past the most is made to fit", p("a wave 1920x1080"), ["a wave", 1280, 704, 5, 1, null, "cut"]); is("too large keeps its form", p("a wave 3840x2160"), p("a wave 1920x1080")); is("a small size", p("a wave 640x384"), ["a wave", 640, 384, 5, 1, null]);
for (const [t, w] of [["8 seconds", [L.prompt, 1280, 704, 8, 1, 9]], ["make it 8 seconds long", [L.prompt, 1280, 704, 8, 1, 9]], ["longer", [L.prompt, 1280, 704, 10, 1, 9]], ["shorter please", [L.prompt, 1280, 704, 3, 1, 9]], ["tall", [L.prompt, 704, 1280, 5, 1, 9]],
  ["again", [L.prompt, 1280, 704, 5, 1, null]], ["two more", [L.prompt, 1280, 704, 5, 2, null]], ["another clip", [L.prompt, 1280, 704, 5, 1, null]], ["the same, but at night", ["A red boat on a lake, at night", 1280, 704, 5, 1, 9]], ["make it snowy", ["A red boat on a lake, snowy", 1280, 704, 5, 1, 9]]]) is("about the one before: " + t, p(t, L), w);
for (const t of ["again", "8 seconds", "in 4k", "", "  "]) is("nothing to do it with: " + JSON.stringify(t), p(t), "say"); is("not larger", p("make it 4k", L), "say");
is("a picture alone moves by itself", p("", null, [800, 1200]).slice(1), [704, 1280, 5, 1, null]); is("with a picture \"tall\" is not about the clip before", p("she waves, 3 seconds", L, [1000, 1000]), ["she waves", 960, 960, 3, 1, null]);
is("again from the same picture", planFilm("again", { ...L, framed: 77 }).framed, 77);
// how people really write it: [message, words, w, h, seconds, how many, seed]
const NEW = [["A runner finishes the race in 9.8 seconds"], ["A drop falls for 2.5 seconds.", "A drop falls", 1280, 704, 2.5], ["The clock shows 12.30 s"], ["a cat for 8 seconds", "a cat", 1280, 704, 8], ["a cat 8 seconds long", "a cat", 1280, 704, 8],
  ["a dog runs, 8 seconds please", "a dog runs", 1280, 704, 8], ["8 seconds, a dog barks", "a dog barks", 1280, 704, 8], ["an 8 second clip where a dog barks", "a dog barks", 1280, 704, 8], ["half a minute of rain", "rain", 1280, 704, 10], ["a boat, 1 minute", "a boat", 1280, 704, 10],
  ["The same man walks into a bar"], ["a field of 100 x 200 meters"], ["plants seed 12 in the ground"], ["a ball in 1920x1080", "a ball"], ["a man counts to 5"], ["in 3 seconds the door opens"], ["A film crew walks along the beach"], ["A dog (brown), tall", "A dog (brown)", 704, 1280],
  ["A bell rings softly. Tall, 3 seconds", "A bell rings softly", 704, 1280, 3], ["can you make a clip of a horse?", "a horse"], ["three 8 second clips of rain", "rain", 1280, 704, 8, 3], ["Portrait, a woman smiles", "a woman smiles", 704, 1280], ["A man asks \"how are you?\""], ["a square is drawn on a blackboard"],
  ["I want to see a dragon over a castle, wide, ten seconds", "a dragon over a castle", 1280, 704, 10], ["A woman says \"three seconds left\" and runs"], ["well lit rooms in an old house"]];
for (const [t, w = t, x = 1280, h = 704, s = 5, k = 1] of NEW) is("new: " + t, p(t).slice?.(0, 5), [w, x, h, s, k]);
const N_ = "A red boat on a lake", AFTER = [["make the video longer", N_, 1280, 704, 10], ["make the clip 8 seconds", N_, 1280, 704, 8], ["make the video tall", N_, 704, 1280, 5], ["same, but longer", N_, 1280, 704, 10], ["the same but at night, 8 seconds", N_ + ", at night", 1280, 704, 8],
  ["make it tall and 8 seconds", N_, 704, 1280, 8], ["make it 2 seconds longer", N_, 1280, 704, 7], ["can you make it longer?", N_, 1280, 704, 10], ["once more", N_, 1280, 704, 5, 1, null], ["redo", N_, 1280, 704, 5, 1, null], ["again, but at night", N_ + ", at night"], ["again, tall", N_, 704, 1280],
  ["without sound", N_ + ", without sound"], ["add a dog", N_ + ", with a dog"], ["at night", N_ + ", at night"], ["with a dog, 8 seconds", N_ + ", with a dog", 1280, 704, 8], ["The same man walks into a bar", "The same man walks into a bar", 1280, 704, 5, 1, null], ["the same thing, but at night", N_ + ", at night"],
  ["At night a wolf howls on a hill", "At night a wolf howls on a hill", 1280, 704, 5, 1, null], ["make the boat blue", N_ + ", the boat blue"], ["two clips", N_, 1280, 704, 5, 2, null], ["make it 8 seconds and add a dog", N_ + ", with a dog", 1280, 704, 8]];
for (const [t, w, x = 1280, h = 704, s = 5, k = 1, seed = 9] of AFTER) is("after a clip: " + t, p(t, L).slice?.(0, 6), [w, x, h, s, k, seed]);
for (const [t, w, s = 5, k = 1] of [["8 seconds", "The scene comes to life", 8], ["two clips", "The scene comes to life", 5, 2], ["make it move", "The scene comes to life"], ["again", N_], ["the same, but at night", N_ + ", at night"], ["she waves, 8 seconds", "she waves", 8]]) { const r = p(t, L, [900, 600]); ok("with a picture: " + t, String(r[0]).startsWith(w) && r[3] === s && r[4] === k, r); }
for (const t of ["How long can it be?", "thanks!", "make a video"]) is("no clip about nothing: " + t, p(t, L), "say");
is("the engine's steps of eight pictures", [1, 5, 10].map((s) => framesOf(s, 24)), [25, 121, 241]);
const jpg = Buffer.from("ffd8ffe000104a46494600010100000100010000ffc00011080120020003012200021101031101", "hex"); is("the size of a JPEG", sizeOf(jpg), [512, 288]); is("no picture", sizeOf(Buffer.from("GIF89a, not one")), null);
// the script: numbers and places only, the words never in it
const files = { model: "models/ltx/a.gguf", text: "models/ltx/t.gguf", vae: "models/ltx/v.safetensors", audio: "models/ltx/s.safetensors", upscaler: "models/ltx/u.safetensors" }, q = { w: 1280, h: 704, frames: 121, fps: 24, seed: 5, files };
ok("the script names its files", SCRIPT(q).includes('load_dit("models/ltx/a.gguf"') && !SCRIPT(q).includes("encode_frame") && SCRIPT({ ...q, framed: true }).includes("encode_frame"));
const no = (o) => { try { SCRIPT({ ...q, ...o }); return false; } catch { return true; } };
ok("nothing else can be written into it", no({ seed: "1) evil(" }) && no({ w: 1.5 }) && ['models/a" x', "models/../b.gguf", "C:/a.gguf", "models/a\nb", "models\\a.gguf"].every((f) => no({ files: { ...files, vae: f } })));
is("the words are an input", inputsOf('say "hi" }\0', null), { prompt: { type: "string", value: 'say "hi" }' } });
const said = spawnSync(process.execPath, [path.join(HERE, "..", "extensions", "films.mjs"), "--job", JSON.stringify({ ...q, prompt: "A boat", secs: 5, still: true })]); let job = {}; try { job = JSON.parse(said.stdout); } catch {}
ok("the setup gets the same script, with a still", job.source === SCRIPT({ ...q, still: true }) && job.inputs.prompt.value === "A boat", String(said.stderr).slice(0, 300));

// the adapter
const cwd = path.join(T, "chat"), keyFile = path.join(T, "key"), log = path.join(T, "log"); mkdirSync(cwd); writeFileSync(keyFile, "k1");
const srv = spawn(process.execPath, [path.join(HERE, "fake-pictures.mjs"), "--api-key-file", keyFile], { env: { ...process.env, FAKE_PICTURES_LOG: log } });
const port = await new Promise((r) => srv.stdout.on("data", (d) => { const m = String(d).match(/on (\d+)/); if (m) r(+m[1]); }));
function child(conf = {}) {
  const c = spawn(process.execPath, [path.join(HERE, "..", "extensions", "pictures-rpc.mjs")], { env: { ...process.env, OD_PICTURES_CONF: JSON.stringify({ cwd, sessionDir: path.join(T, "sessions"), port, keyFile, model: "ltx", label: "LTX-2.5", poll: 10, film: { files, fps: 24, seconds: 5, most: 10, takes: 120 }, ...conf }) } });
  const ev = []; let id = 0; readline.createInterface({ input: c.stdout }).on("line", (l) => ev.push(JSON.parse(l)));
  const until = async (f, ms = 8000) => { for (const t0 = Date.now(); Date.now() - t0 < ms;) { const h = ev.find((o) => !o.seen && f(o)); if (h) { h.seen = true; return h; } await new Promise((r) => setTimeout(r, 5)); } return {}; };
  const send = (type, o = {}) => { const i = "r" + ++id; c.stdin.write(JSON.stringify({ id: i, type, ...o }) + "\n"); return until((x) => x.type === "response" && x.id === i); };
  return { c, ev, until, send, ask: async (t, o) => { const from = ev.length; const r = await send("prompt", { message: t, ...o }); if (!r.success) return { r }; await until((x) => x.type === "agent_settled"); return { r, ev: ev.slice(from) }; } };
}
const text = (e) => e.filter((x) => x.type === "message_end" && x.message.role === "assistant").at(-1)?.message.content.map((c) => c.text || "").join("") || "";
const reqs = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []), made = () => (existsSync(path.join(cwd, "videos")) ? readdirSync(path.join(cwd, "videos")) : []);
try {
  const a = child(), s0 = (await a.send("get_state")).data;
  let r = await a.ask("a red boat on a lake, 3 seconds");
  ok("the clip lies in the chat's folder", made().join() === "a red boat on a lake.webm" && readFileSync(path.join(cwd, "videos", made()[0])).readUInt32BE(0) === 0x1a45dfa3, made());
  ok("the answer names it, its length and its size", text(r.ev).includes("a red boat on a lake.webm`") && /^Your clip, 3 seconds, 1280 x 704, made in /.test(text(r.ev)), text(r.ev));
  is("the engine got the words, the size and the files", (({ film, w, h, frames, files: f, first, framed }) => [film, w, h, frames, f, first, framed])(reqs()[0]), ["a red boat on a lake", 1280, 704, 73, Object.values(files), 0, false]);
  const kept = readFileSync(path.join(cwd, "videos", made()[0])), clean = readFileSync(new URL("./clip.webm", import.meta.url));
  ok("the clip carries nothing of the script the engine wrote into it, and is the same otherwise", kept.equals(clean) && !kept.includes("models/") && !bare(clean.subarray(0, 300)).equals(Buffer.alloc(300)) && bare(clean.subarray(0, 300)).equals(clean.subarray(0, 300)) && bare(Buffer.from("no clip at all")).toString() === "no clip at all", [kept.length, clean.length]);
  const steps = r.ev.filter((x) => x.type === "tool_execution_update").map((x) => x.partialResult.content[0].text);
  ok("where it stands is told, with about how long", steps.some((s) => /^step \d of 8, about \d+ (seconds|s|min)/.test(s)) && steps.some((s) => /^adding detail, step \d of 3/.test(s)), steps);
  await a.ask("the same, but at night"); ok("the same with a change: the same seed and length", reqs()[1].film === "a red boat on a lake, at night" && reqs()[1].seed === reqs()[0].seed && reqs()[1].frames === 73, reqs()[1]);
  const pic = jpg.toString("base64"); r = await a.ask("it drifts away\n\n<attached files=\"f1\" note=\"x\">\n<file name=\"a.jpg\">\nThe picture is with this message (number 1).\n</file>\n</attached>", { images: [{ type: "image", data: pic, mimeType: "image/jpeg" }] });
  ok("a clip begins with the picture that came along, and only the words are its words", reqs()[2].film === "it drifts away" && reqs()[2].first === jpg.length && reqs()[2].framed, reqs()[2]);
  a.c.stdin.end(); const b = child({ sessionFile: s0.sessionFile }); await b.ask("again"); ok("again after the chat was closed: from the same picture", reqs()[3].film === "it drifts away" && reqs()[3].first === jpg.length && reqs()[3].seed !== reqs()[2].seed, reqs()[3]);
  // a chat that made pictures before, with another model: "make it move" begins with the last one, and the other way round there is none to enlarge
  const png = Buffer.concat([Buffer.from("89504e470d0a1a0a0000000d49484452", "hex"), Buffer.from([0, 0, 4, 0, 0, 0, 4, 0, 8, 2, 0, 0, 0]), Buffer.alloc(200)]), mixed = path.join(T, "sessions", "mixed.jsonl"); mkdirSync(path.join(cwd, "pictures")); writeFileSync(path.join(cwd, "pictures", "a harbour.png"), png);
  writeFileSync(mixed, [{ type: "session", id: "m1" }, { type: "message", message: { role: "assistant", content: [{ type: "text", text: "Your picture" }], picture: { prompt: "a harbour", w: 1024, h: 1024, seed: 3, files: ["pictures\\a harbour.png"] } } }].map((x) => JSON.stringify(x)).join("\n") + "\n");
  const d = child({ sessionFile: mixed }); await d.ask("make it move"); let q1 = reqs().at(-1); ok("after a picture: a clip that begins with it", /^a harbour/.test(q1.film) && q1.first === png.length && q1.framed && q1.w === q1.h, q1);
  await d.ask("the same, but at night"); q1 = reqs().at(-1); ok("and the next one too", /at night$/.test(q1.film) && q1.first === png.length, q1); await d.ask("A dog barks"); q1 = reqs().at(-1); ok("a new clip has nothing to do with it", q1.film === "A dog barks" && !q1.first, q1); d.c.stdin.end();
  const g = child({ sessionFile: mixed, film: undefined }); r = await g.ask("upscale it"); ok("a clip is no picture that could be made larger", /no picture in this chat yet/.test(text(r.ev)), text(r.ev)); g.c.stdin.end();
  ok("two pictures are refused in words", /one picture/.test((await b.send("prompt", { message: "x", images: [{ data: pic }, { data: pic }] })).error || ""));
  r = await b.ask("this", { images: [{ type: "image", data: Buffer.from("GIF89a, not one").toString("base64"), mimeType: "image/gif" }] }); ok("what is no PNG or JPEG is said", /PNG or JPEG/.test(text(r.ev)), text(r.ev));
  r = await b.ask("a FAILS cat"); ok("a failure is said, and nothing is left", r.ev.some((x) => /^No clip: the graphics card has not enough free memory/.test(x.message?.errorMessage || "")) && !made().some((x) => /cat/.test(x)), r.ev.at(-2));
  const n0 = made().length; await b.send("prompt", { message: "two clips of a SLOW river" }); await b.until((x) => x.type === "tool_execution_update" && /step 2/.test(x.partialResult.content[0].text)); const e = (await b.send("abort"), await b.until((x) => x.type === "agent_settled"));
  ok("Stop ends the work at the engine and leaves no half clip", !!e.type && reqs().at(-1).cancel && made().length === n0, [e, reqs().at(-1), made()]); b.c.stdin.end();
  // a kind that was set up by one of the engine's own recipes (recipes.mjs)
  const parts = { model: "models/wan/m.gguf", text_path: "models/picture-parts/t.gguf", vae_path: "models/picture-parts/v.safetensors" };
  const wan = (more) => child({ film: { recipe: "wan2-2-ti2v-5b-txt2video", files: parts, fps: 16, seconds: 2, most: 5, shapes: { wide: [832, 480], tall: [480, 832], square: [640, 640] }, takes: 60, words: true, first: true, ...more } });
  const w1 = wan(); r = await w1.ask("a green kite over a field"); let q2 = reqs().at(-1);
  ok("a recipe: the words, the usual size and length of its kind, and its files by its own names", q2.recipe === "a green kite over a field" && q2.w === 832 && q2.h === 480 && q2.frames === 33 && q2.fps === 16 && q2.files.model_path === parts.model && q2.files.text_path === parts.text_path && q2.files.vae_path === parts.vae_path && Object.keys(q2.files).length === 3, q2);
  ok("its clip lies in the chat's folder, without the script", /^Your clip, 2 seconds, 832 x 480, made in /.test(text(r.ev)) && readFileSync(path.join(cwd, "videos", "a green kite over a field.webm")).equals(clean), text(r.ev));
  r = await w1.ask("a green kite over a field, 10 seconds, 1920x1080"); q2 = reqs().at(-1); ok("no longer and no larger than its kind makes them, and that is said", q2.frames === 81 && q2.w * q2.h <= 640 * 640 && q2.w % 32 === 0 && /the most that this model makes here: 5 seconds, and about 832 x 480/.test(text(r.ev)), [q2, text(r.ev)]);
  await w1.ask("it flies away", { images: [{ type: "image", data: pic, mimeType: "image/jpeg" }] }); q2 = reqs().at(-1); ok("with a picture: the recipe's own script for that", q2.first === jpg.length && q2.recipe === "it flies away", q2); w1.c.stdin.end();
  const w2 = wan({ first: false }); let n2 = reqs().length; r = await w2.ask("it flies away", { images: [{ type: "image", data: pic, mimeType: "image/jpeg" }] }); ok("a kind that goes by words alone says so", /words alone/.test(text(r.ev)) && reqs().length === n2, text(r.ev)); w2.c.stdin.end();
  const w3 = wan({ recipe: "wan2-2-i2v-a14b", words: false, files: { ...parts, high_model_path: "models/wan/h.gguf" } }); r = await w3.ask("a kite"); ok("a kind that begins with a picture asks for one", /begins each clip with a picture/.test(text(r.ev)) && reqs().length === n2, text(r.ev));
  r = await w3.ask("a kite", { images: [{ type: "image", data: pic, mimeType: "image/jpeg" }] }); q2 = reqs().at(-1); const st2 = r.ev.filter((x) => x.type === "tool_execution_update").map((x) => x.partialResult.content[0].text);
  ok("and makes it from both of its halves", q2.files.high_model_path === "models/wan/h.gguf" && q2.first === jpg.length && st2.some((s) => /^second part, step \d of 6/.test(s)), [q2, st2]); w3.c.stdin.end();
  const w4 = wan({ recipe: "no-such-one" }); r = await w4.ask("a kite"); ok("a recipe that this Vabrik does not have is said", r.ev.some((x) => /does not have/.test(x.message?.errorMessage || "")), r.ev.at(-2)); w4.c.stdin.end();
  const w5 = child({ sessionFile: mixed, film: { ...{ recipe: "wan2-2-ti2v-5b-txt2video", files: parts, fps: 16, seconds: 2, most: 5, shapes: { wide: [832, 480], tall: [480, 832], square: [640, 640] }, words: true, first: false } } }); n2 = reqs().length; r = await w5.ask("make it move"); ok("nor does it begin with the chat's last picture where it cannot", reqs().slice(n2).every((x) => !x.first), reqs().at(-1)); w5.c.stdin.end();
} finally { srv.kill(); await new Promise((r) => setTimeout(r, 200)); rmSync(T, { recursive: true, force: true }); }
console.log((bad ? "FAILED " + bad : "ALL PASS") + " (" + n + " checks)"); process.exit(bad ? 1 : 0);
