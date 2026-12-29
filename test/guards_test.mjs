// What the guards of the makers' programs let through and what they stop, on this PC: node test/guards_test.mjs
// (gemini-gate.mjs as a program of its own, as Gemini starts it; the rules of shared.mjs; how a program is ended)
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { makeRules } from "../extensions/shared.mjs";
import { WIN, kill, word } from "../extensions/procs.mjs";

const EXT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "extensions");
const T = realpathSync.native(mkdtempSync(path.join(tmpdir(), "vabrik-guards-"))), at = (...a) => path.join(T, ...a);
let bad = 0, n = 0;
const ok = (name, c, d = "") => { n++; if (!c) { bad++; console.log("FAIL " + name + "   " + String(d).slice(0, 400)); } };
for (const d of ["work/src", "other", "work2", "main", "it's $HOME", "hold/holdouts2"]) mkdirSync(at(...d.split("/")), { recursive: true });
for (const f of ["work/a.txt", "work/src/b.txt", "other/x.txt", "work2/x.txt", "main/m.txt", "hold/holdouts2/x.py"]) writeFileSync(at(...f.split("/")), "x");
try { symlinkSync(at("other"), at("work", "way-out"), WIN ? "junction" : "dir"); } catch {}

// ---- Gemini's guard
const conf = at("it's $HOME", "gate.json");
const gate = (tool, args, more = {}) => {
  writeFileSync(conf, JSON.stringify({ cwd: at("work"), readRoots: [at("work")], writeRoot: at("work"), perm: "write", canary: true, stateDir: at("state"), resultsDir: at("results"), ...more }));
  // through a shell, as Gemini does it, from a folder with signs in its name
  const cmd = [process.execPath, path.join(EXT, "gemini-gate.mjs"), conf].map(word).join(" ");
  const r = spawnSync(cmd, { shell: true, input: JSON.stringify({ toolCall: { name: tool, args }, cwd: at("work") }), encoding: "utf8", windowsHide: true });
  try { return JSON.parse(r.stdout); } catch { return { decision: "none", reason: r.stdout + r.stderr }; }
};
const url = (p) => "file://" + (WIN ? "/" : "") + p.replaceAll("\\", "/");
for (const p of ["a.txt", "src/b.txt", at("work", "a.txt"), url(at("work", "a.txt")), "./src/../a.txt"]) {
  const r = gate("view_file", { AbsolutePath: p }); ok("read allowed: " + p, r.decision === "allow", JSON.stringify(r));
}
// (inside of its own folder too: where Vabrik keeps the person's keys and sign-ins locked up)
for (const p of ["state/screen/keys.dat", "keys.dat", "research-keys.json", "creds.env"]) { const r = gate("view_file", { AbsolutePath: p }); ok("read refused: " + p, r.decision === "deny", JSON.stringify(r)); }
for (const p of ["monkeys.dat", "keys.md"]) { const r = gate("view_file", { AbsolutePath: p }); ok("read allowed: " + p, r.decision === "allow", JSON.stringify(r)); }
const outside = [at("other", "x.txt"), at("work2", "x.txt"), "../other/x.txt", url(at("other", "x.txt")), "way-out/x.txt", url(at("work")) + "/%2e%2e/other/x.txt", "~/x.txt", " " + at("other", "x.txt"), at("work", ".git", "config"), at("work", ".env"),
  ...(WIN ? ["\\\\pc\\share\\x.txt", "file://pc/share/x.txt"] : ["/etc/passwd", "//etc/passwd", "/", "file:/etc/passwd", "file://localhost/etc/passwd", "file://pc/etc/passwd", at("WORK", "a.txt")])];
for (const p of outside) for (const key of ["AbsolutePath", "SearchPath", "TargetFile", "Whatever"]) {
  if (key === "Whatever" && !/^[/~]|^[A-Za-z]:|^file:|^\\\\/.test(p)) continue;
  const r = gate("view_file", key === "Whatever" ? { AbsolutePath: "a.txt", [key]: p } : { [key]: p }); ok("read refused: " + key + " " + p, r.decision === "deny", JSON.stringify(r));
}
for (const p of [at("other", "n.txt"), "../n.txt", "way-out/n.txt", ".agents/hooks.json", at("work")]) {
  const r = gate("write_to_file", { TargetFile: p, CodeContent: "// words\n" }); ok("write refused: " + p, r.decision === "deny" && !/no answer/.test(r.reason), JSON.stringify(r));
}
// (inside it goes on to the owner's card: nobody is there to answer it)
let r = gate("write_to_file", { TargetFile: "n.txt", CodeContent: "/* words that begin with a stroke */" }); ok("a write inside goes to the card", r.decision === "deny" && /no answer from Vabrik/.test(r.reason), JSON.stringify(r));
r = gate("view_file", { AbsolutePath: at("main", "m.txt") }, { readRoots: [T], mainFolder: at("main") }); ok("the owner's folder stays closed to a copy", r.decision === "deny", JSON.stringify(r));
r = gate("view_file", { AbsolutePath: at("hold", "holdouts2", "x.py") }, { readRoots: [T], holdoutDir: at("hold", "holdouts2") }); ok("the hidden checks stay closed", r.decision === "deny", JSON.stringify(r));
r = gate("run_command", { CommandLine: "cat " + at("hold", "holdouts2", "x.py").toUpperCase() }, { perm: "run", holdoutDir: at("hold", "holdouts2") }); ok("... to a command too, in any spelling", r.decision === "deny" && /own state/.test(r.reason), JSON.stringify(r));

// ---- the rules of the other adapters
const rules = makeRules({ policyFile: at("none.json"), perm: "write", mainFolder: at("main"), holdoutDir: at("hold", "holdouts2") }, at("work"), at("state"));
const j = (name, raw, cmd) => rules.judge(name, raw, cmd);
ok("a read inside is allowed", j("read", "a.txt").allow === true);
for (const p of [at("other", "x.txt"), "../work2/x.txt", "way-out/x.txt", "~/x.txt", ...(WIN ? [] : ["/etc/passwd", "//etc/passwd", at("WORK", "a.txt")])]) ok("a read outside asks: " + p, j("read", p).ask === true, JSON.stringify(j("read", p)));
for (const p of [at("main", "m.txt"), at("MAIN", "m.txt"), "../main/m.txt"]) ok("the owner's folder is closed: " + p, !!j("read", p).deny, JSON.stringify(j("read", p)));
for (const p of [at("hold", "holdouts2", "x.py"), at("HOLD", "holdouts2", "x.py")]) ok("the hidden checks are closed: " + p, !!j("read", p).deny && !!j("bash", "", "cat " + p).deny, JSON.stringify(j("bash", "", "cat " + p)));

// ---- a program ends with everything it started
const nap = "setTimeout(() => {}, 60000)";
const p = spawn(process.execPath, ["-e", "const c = require('child_process').spawn(process.execPath, ['-e', " + JSON.stringify(nap) + "], { detached: " + !WIN + ", stdio: 'ignore' }); console.log(c.pid); " + nap], { stdio: ["ignore", "pipe", "ignore"], windowsHide: true });
const child = await new Promise((y) => p.stdout.once("data", (d) => y(Number(d))));
const lives = (pid) => { try { process.kill(pid, 0); } catch { return false; } if (WIN) return true; try { return !/\) Z/.test(readFileSync("/proc/" + pid + "/stat", "utf8")); } catch { return false; } };
const both = lives(p.pid) && lives(child);
const gone = new Promise((y) => p.once("exit", () => y(true)));
kill(p.pid);
const ended = await Promise.race([gone, new Promise((y) => setTimeout(() => y(false), 8000))]);
await new Promise((y) => setTimeout(y, 300));
ok("a program ends with what it started", both && ended && !lives(child), [both, ended, lives(child)].join(" "));
for (const x of [0, 1, -1, undefined, "x"]) kill(x);
ok("... and nothing else does", true);

rmSync(T, { recursive: true, force: true });
console.log(bad ? bad + " of " + n + " FAILED" : "ALL PASS (" + n + " checks)");
process.exit(bad ? 1 : 0);
