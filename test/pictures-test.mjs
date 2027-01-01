// node test/pictures-test.mjs : the picture adapter (extensions/pictures-rpc.mjs) against a stand-in for the picture server
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync, readdirSync, mkdirSync, symlinkSync } from "node:fs";
import os from "node:os"; import path from "node:path"; import readline from "node:readline"; import { fileURLToPath } from "node:url";
import { plan, nameOf, factorFor, plain as inWords } from "../extensions/pictures-rpc.mjs";
const HERE = path.dirname(fileURLToPath(import.meta.url)), T = mkdtempSync(path.join(os.tmpdir(), "od-pictures-")); let bad = 0, n = 0;
const ok = (w, c, x) => { n++; if (!c) { bad++; console.log("FAIL " + w, JSON.stringify(x)?.slice(0, 600)); } else console.log("ok   " + w); };
const is = (w, a, b) => ok(w, JSON.stringify(a) === JSON.stringify(b), { got: a, want: b });
// what a message asks for
const L = { prompt: "a red fox in snow", w: 1024, h: 1024, seed: 7 }, p = (t, l) => { const r = plan(t, l); return r.say ? "say" : [r.prompt, r.w, r.h, r.n, r.seed]; };
is("words go through as they are", p("A small desk by a window, soft light"), ["A small desk by a window, soft light", 1024, 1024, 1, null]);
is("the form at the end", p("a harbour at dawn, wide"), ["a harbour at dawn", 1344, 768, 1, null]); is("the form in a sentence", p("Make a tall picture of a lighthouse"), ["a lighthouse", 768, 1344, 1, null]);
is("a tall tree is no tall picture", p("a tall tree"), ["a tall tree", 1024, 1024, 1, null]); is("a town square neither", p("people on a town square"), ["people on a town square", 1024, 1024, 1, null]);
is("a size", p("a harbour 1920x1080"), ["a harbour", 1920, 1088, 1, null]); is("a size past the most", p("a map 9000x100"), ["a map", 2048, 256, 1, null]); is("too large, but in the form that was asked for", p("a harbour 3840x2160"), ["a harbour", 2048, 1152, 1, null]); is("... and upright", p("a tower 2160x3840"), ["a tower", 1152, 2048, 1, null]); is("a seed", p("a cat, seed 42"), ["a cat", 1024, 1024, 1, 42]);
is("several", p("three pictures of a cat"), ["a cat", 1024, 1024, 3, null]); is("not more than four", p("9 images of a cat")[3], 4); is("two dogs are one picture", p("two dogs"), ["two dogs", 1024, 1024, 1, null]);
is("draw me a", p("draw me a picture of a boat"), ["a boat", 1024, 1024, 1, null]); is("draw stays when it says no more", p("draw a boat"), ["draw a boat", 1024, 1024, 1, null]);
for (const t of ["again", "Another one", "another one please", "one more", "try again", "More", "make another", "do it again."]) is("one more try: " + t, p(t, L), ["a red fox in snow", 1024, 1024, 1, null]);
is("three more", p("three more", L)[3], 3); for (const t of ["wide", "make it wide", "the same but wide", "in landscape"]) is("the same, wide: " + t, p(t, L), ["a red fox in snow", 1344, 768, 1, 7]);
for (const [t, w] of [["make it snowy", "snowy"], ["Make it look like a painting.", "like a painting"], ["but at night", "at night"], ["now with a dog, please", "with a dog"]]) is("a change to the picture before: " + t, p(t, L), ["a red fox in snow, " + w, 1024, 1024, 1, 7]);
for (const t of ["now a red car", "butterflies on a flower", "make italian pasta", "and then a house"]) is("not a change but a new one: " + t, p(t, L).slice(0, 4), [t, 1024, 1024, 1]);
is("the same with a change keeps the seed", p("the same, but at night", L), ["a red fox in snow, at night", 1024, 1024, 1, 7]); is("same with", p("same with a blue scarf", L), ["a red fox in snow, with a blue scarf", 1024, 1024, 1, 7]);
is("again without a picture", p("again"), "say"); is("nothing", p("  "), "say"); is("new words are a new picture", p("a blue whale", L), ["a blue whale", 1024, 1024, 1, null]);
is("a name", nameOf("A red fox, asleep in fresh snow: morning light, photo"), "a red fox asleep in fresh snow"); is("a long one does not end on a small word", nameOf("a red boat rocks gently on a lake"), "a red boat rocks gently"); is("no way out of the folder", nameOf("..\\..\\x/../y"), "x y"); is("no name of a device", nameOf("CON"), "picture"); is("only signs", nameOf("???"), "picture"); is("another alphabet", nameOf("красная лиса"), "красная лиса");
// larger
const U = { ...L, files: ["pictures\\a red fox in snow.png"] };
for (const t of ["upscale", "upscale it", "Upscale the last picture to 4k", "enlarge it", "make it 4k", "Can you make it 4k?", "in 4k please", "4k", "higher resolution", "make it higher resolution", "a higher resolution version please", "the same but in 4k", "i want it in hi-res", "make it larger"]) is("the picture before, larger: " + t, plan(t, U), { upscale: true, factor: null });
is("a factor", plan("upscale it 2x", U), { upscale: true, factor: 2 }); is("nothing to make larger", p("make it 4k"), "say");
const b = (t, l) => { const r = plan(t, l); return [r.prompt, r.w, r.h, !!r.big]; };
is("a new one in 4k", b("a harbour at dawn in 4k", U), ["a harbour at dawn", 1024, 1024, true]); is("4k and wide", b("a cat, wide, 4k"), ["a cat", 1344, 768, true]); is("wide after 4k", b("a cat in 4k, wide"), ["a cat", 1344, 768, true]);
is("a 4k picture of", b("make me a 4k picture of a boat"), ["a boat", 1024, 1024, true]); is("high resolution at the end", b("a map, high resolution"), ["a map", 1024, 1024, true]);
for (const t of ["a 4k monitor on a desk", "a tv that says 4k", "upscale restaurant interior", "a larger dog"]) is("words about something else: " + t, b(t), [t, 1024, 1024, false]);
is("another one stays large", plan("again", { ...U, big: true }).big, true); is("how much larger", [factorFor(1024, 1024), factorFor(1344, 768), factorFor(768, 1344), factorFor(2048, 2048), factorFor(1024, 1024, 4), factorFor(2048, 2048, 4)], [4, 3, 3, 2, 4, 2]);
const err = (code, m) => inWords(Object.assign(new Error(m), { code }));
ok("what went wrong is told in words, not in the system's codes", [err("ECONNREFUSED", "connect ECONNREFUSED 127.0.0.1:1"), err("ENOENT", "ENOENT: no such file or directory, open 'C:\\x'"), err("ENOSPC", "ENOSPC: no space left on device, write"), err("EPERM", "EPERM: x"), inWords("line 40, column 5: ErrorOutOfDeviceMemory")].every((t) => t.length > 40 && !/E[A-Z]{4,}|ErrorOut|line \d|127\./.test(t)) && inWords(new Error("no such tensor")) === "no such tensor");
// the adapter
const keyFile = path.join(T, "key"), log = path.join(T, "log"), cwd = path.join(T, "chat"); writeFileSync(keyFile, "k-" + "1".repeat(20)); mkdirSync(cwd);
const srv = spawn(process.execPath, [path.join(HERE, "fake-pictures.mjs"), "--listen-port", "0", "--api-key-file", keyFile], { env: { ...process.env, FAKE_PICTURES_LOG: log } });
const port = await new Promise((r) => srv.stdout.on("data", (d) => { const m = String(d).match(/on (\d+)/); if (m) r(+m[1]); }));
function child(conf = {}) {
  const c = spawn(process.execPath, [path.join(HERE, "..", "extensions", "pictures-rpc.mjs")], { env: { ...process.env, OD_PICTURES_CONF: JSON.stringify({ cwd, sessionDir: path.join(T, "sessions"), port, keyFile, model: "zimage", label: "Z-Image", steps: 8, poll: 15, ...conf }) }, stdio: ["pipe", "pipe", "inherit"] });
  const ev = []; let id = 0; const wait = []; readline.createInterface({ input: c.stdout }).on("line", (l) => { const o = JSON.parse(l); ev.push(o); for (const w of [...wait]) if (w.f(o)) { wait.splice(wait.indexOf(w), 1); w.r(o); } });
  const until = (f, ms = 8000) => { const h = ev.find((o) => !o.seen && f(o)); if (h) { h.seen = true; return Promise.resolve(h); } return Promise.race([new Promise((r) => wait.push({ f, r: (o) => { o.seen = true; r(o); } })), new Promise((r) => setTimeout(() => r({ late: true }), ms))]); };
  const send = (type, o = {}) => { const i = "r" + ++id; c.stdin.write(JSON.stringify({ id: i, type, ...o }) + "\n"); return until((x) => x.type === "response" && x.id === i); };
  return { c, ev, until, send, ask: async (t, o) => { const from = ev.length; const r = await send("prompt", { message: t, ...o }); if (!r.success) return { r }; await until((x) => x.type === "agent_settled"); return { r, ev: ev.slice(from) }; } };
}
const text = (e) => e.filter((x) => x.type === "message_end" && x.message.role === "assistant").at(-1)?.message.content.map((c) => c.text || "").join("") || "";
const reqs = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []);
try {
  const a = child(), s0 = (await a.send("get_state")).data; ok("a chat begins", s0.sessionId && existsSync(s0.sessionFile) && !s0.isStreaming, s0);
  let r = await a.ask("a red fox in snow, wide"); const f1 = path.join(cwd, "pictures", "a red fox in snow.png");
  ok("the picture lies in the chat's folder", existsSync(f1) && readFileSync(f1).readUInt32BE(16) === 1344, readdirSync(cwd)); ok("the answer names the file", text(r.ev).includes("`pictures\\a red fox in snow.png`") && text(r.ev).includes("1344 x 768"), text(r.ev));
  ok("every step is told", r.ev.some((x) => x.type === "tool_execution_update" && /step \d of 8/.test(x.partialResult.content[0].text)), r.ev.filter((x) => x.type.startsWith("tool")));
  ok("start, tool, answer, end in order", r.ev.map((x) => x.type).filter((t, i, l) => t !== l[i - 1] && !/update|response/.test(t)).join(" ") === "agent_start message_start message_end message_start message_end tool_execution_start tool_execution_end message_start message_end agent_settled", r.ev.map((x) => x.type));
  const seed = reqs()[0].seed; await a.ask("another one"); ok("another one: the same words, another seed, a name of its own", reqs()[1].prompt === "a red fox in snow" && reqs()[1].seed !== seed && existsSync(path.join(cwd, "pictures", "a red fox in snow 2.png")), reqs()[1]);
  r = await a.ask("two pictures of a boat"); ok("two pictures", readdirSync(path.join(cwd, "pictures")).filter((x) => x.startsWith("a boat")).length === 2 && text(r.ev).startsWith("2 pictures"), text(r.ev));
  r = await a.ask("a FAILS cat"); ok("a failure is said", r.ev.some((x) => x.message?.errorMessage?.includes("empty results")) && !readdirSync(path.join(cwd, "pictures")).some((x) => /cat/.test(x)), r.ev.at(-2)); r = await a.ask("EMPTY"); ok("no picture is no success", r.ev.some((x) => /no picture/.test(x.message?.errorMessage || "")), r.ev.at(-2));
  ok("a picture sent along is refused", (await a.ask("what is this", { images: [{}] })).r.success === false);
  await a.send("prompt", { message: "a SLOW river" }); await a.until((x) => x.type === "tool_execution_update"); const q = await a.send("prompt", { message: "later" }); ok("a second message waits", q.data.disposition === "queued"); await a.send("abort"); const e = await a.until((x) => x.type === "agent_settled");
  ok("Stop ends the work at the server and what waited", e.aborted === true && reqs().at(-1).cancel && !readdirSync(path.join(cwd, "pictures")).some((x) => /river|later/.test(x)), [e, reqs().at(-1)]);
  await a.send("abort"); r = await a.ask("a green hill"); ok("after Stop it works again", existsSync(path.join(cwd, "pictures", "a green hill.png")), text(r.ev)); a.c.stdin.end();
  const b = child({ sessionFile: s0.sessionFile }); r = (await b.send("get_messages")).data.messages; ok("an opened chat has all it had", r.filter((m) => m.role === "user").length === 7 && r.every((m) => !JSON.stringify(m).includes("iVBOR")), r.length); await b.ask("again"); ok("and knows its last picture", reqs().at(-1).prompt === "a green hill", reqs().at(-1)); b.c.stdin.end();
  // larger
  const big = child({ cwd }); await big.ask("a small boat, wide"); r = await big.ask("make it 4k"); const bf = path.join(cwd, "pictures", "a small boat 4032 x 2304.png");
  ok("the picture before is made larger", existsSync(bf) && readFileSync(bf).readUInt32BE(16) === 4032 && text(r.ev).startsWith("Made larger, 4032 x 2304") && reqs().at(-1).upscale === 3, [text(r.ev), reqs().at(-1)]);
  await big.ask("again"); ok("and the next one is the small one again", reqs().at(-1).prompt === "a small boat", reqs().at(-1));
  r = await big.ask("a pier in 4k"); ok("asked for in 4k: painted, then made larger", existsSync(path.join(cwd, "pictures", "a pier.png")) && existsSync(path.join(cwd, "pictures", "a pier 4096 x 4096.png")) && text(r.ev).includes("4096 x 4096") && text(r.ev).includes("original is beside it"), text(r.ev)); big.c.stdin.end();
  // a kind that was set up by one of the engine's own recipes (recipes.mjs)
  const kr = child({ cwd, recipe: "krea2-turbo-txt2img", files: { model: "models/k/m.gguf", text_path: "models/picture-parts/t.gguf", vae_path: "models/picture-parts/v.safetensors" } }); r = await kr.ask("two pictures of a lantern in snow, 1000x700"); const kq = reqs().slice(-2);
  ok("a recipe: its own script with the words, the size and its files", kq.every((q) => q.recipe === "a lantern in snow" && q.w === 992 && q.h === 704 && q.files.model_path === "models/k/m.gguf" && q.files.vae_path) && kq[0].seed !== kq[1].seed && existsSync(path.join(cwd, "pictures", "a lantern in snow 2.png")) && text(r.ev).startsWith("2 pictures, 992 x 704"), [kq, text(r.ev)]);
  const plain = readFileSync(path.join(cwd, "pictures", "a lantern in snow.png")), larger = readFileSync(path.join(cwd, "pictures", "a pier 4096 x 4096.png")); ok("a picture carries nothing of the script the engine wrote into it", !plain.includes("models/") && !plain.includes("tEXt") && plain.readUInt32BE(16) === 992 && plain.subarray(-8, -4).toString() === "IEND" && !larger.includes("models/") && larger.readUInt32BE(16) === 4096);
  r = await kr.ask("a FAILS moth"); ok("what went wrong is said", r.ev.some((x) => /^No picture: .*no such tensor/.test(x.message?.errorMessage || "")), r.ev.at(-2)); kr.c.stdin.end();
  // the folder is what it looks like
  const c2 = path.join(T, "linked"), far = path.join(T, "far"); mkdirSync(c2); mkdirSync(far); symlinkSync(far, path.join(c2, "pictures"), "junction"); const d = child({ cwd: c2 }); r = await d.ask("a boat"); ok("a folder that leads elsewhere is not written to", !readdirSync(far).length && r.ev.some((x) => /leads somewhere else/.test(x.message?.errorMessage || "")), readdirSync(far)); d.c.stdin.end();
  writeFileSync(keyFile, "other"); const w = child({ sessionFile: undefined }); r = await w.ask("a boat at sea"); ok("without the right key there is nothing", r.ev.some((x) => /Invalid API Key/.test(x.message?.errorMessage || "")), r.ev.at(-2)); w.c.stdin.end();
  srv.kill(); const z = child(); r = await z.ask("a boat"); ok("no server: said, not hung", r.ev.some((x) => x.message?.errorMessage?.startsWith("No picture: the engine that makes them has stopped.")), r.ev.at(-2)); z.c.stdin.end();
} finally { srv.kill(); await new Promise((r) => setTimeout(r, 200)); rmSync(T, { recursive: true, force: true }); }
console.log((bad ? "FAILED " + bad : "ALL PASS") + " (" + n + " checks)"); process.exit(bad ? 1 : 0);
