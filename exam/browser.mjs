// A page in the browser of this PC, without a window, a network or a trace: EXAM_BROWSER names it (Vabrik finds it). It is spoken to over a pipe
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { wrong } from "./check.mjs";

export async function page(file, work) {
  const exe = process.env.EXAM_BROWSER;
  if (!exe) wrong("no browser was named");
  const home = mkdtempSync(path.join(tmpdir(), "exam-page-"));
  const p = spawn(exe, ["--headless=new", "--remote-debugging-pipe", `--user-data-dir=${home}`, "--no-first-run", "--disable-gpu", "--disable-extensions", "--disable-background-networking", "--disable-sync", "--host-resolver-rules=MAP * ~NOTFOUND", "about:blank"], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"], windowsHide: true });
  const wait = new Map(), loud = [];
  let n = 0, rest = Buffer.alloc(0), loaded = null;
  p.stdio[4].on("data", (d) => {
    rest = Buffer.concat([rest, d]);
    for (let i; (i = rest.indexOf(0)) >= 0; rest = rest.subarray(i + 1)) {
      const m = JSON.parse(rest.subarray(0, i).toString("utf8"));
      if (m.id && wait.has(m.id)) { wait.get(m.id)(m); wait.delete(m.id); }
      if (m.method === "Runtime.exceptionThrown") loud.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
      if (m.method === "Page.loadEventFired") loaded?.();
    }
  });
  let session;
  const ask = (method, params = {}) => new Promise((ok, no) => {
    const id = ++n, late = setTimeout(() => no(new Error(method + " did not answer")), 15000);
    wait.set(id, (m) => { clearTimeout(late); m.error ? no(new Error(method + ": " + m.error.message)) : ok(m.result); });
    p.stdio[3].write(JSON.stringify({ id, method, params, ...(session ? { sessionId: session } : {}) }) + "\0");
  });
  const end = () => { try { p.kill(); } catch {} for (let i = 0; i < 20; i++) { try { rmSync(home, { recursive: true, force: true }); break; } catch { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100); } } };
  process.on("exit", end);
  p.on("error", (e) => wrong("the browser did not start: " + e.message));
  try {
    const { targetId } = await ask("Target.createTarget", { url: "about:blank" });
    session = (await ask("Target.attachToTarget", { targetId, flatten: true })).sessionId;
    await ask("Page.enable"); await ask("Runtime.enable");
    const tab = {
      loud,
      size: (width, height = 800) => ask("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }),
      dark: (on) => ask("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: on ? "dark" : "light" }] }),
      open: async () => { const l = new Promise((ok) => (loaded = ok)); await ask("Page.navigate", { url: pathToFileURL(file).href }); await Promise.race([l, new Promise((ok) => setTimeout(ok, 8000))]); await tab.rest(); },
      rest: (ms = 250) => new Promise((ok) => setTimeout(ok, ms)),
      run: async (f, ...args) => { const r = await ask("Runtime.evaluate", { expression: `(${f})(...${JSON.stringify(args)})`, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text); return r.result.value; },
      type: async (text) => { for (const c of text) await ask("Input.insertText", { text: c }); await tab.rest(); },
      key: async (key, code, vk) => { for (const type of ["keyDown", "keyUp"]) await ask("Input.dispatchKeyEvent", { type, key, code, windowsVirtualKeyCode: vk }); await tab.rest(80); },
    };
    await work(tab);
  } catch (e) { wrong("the page could not be looked at: " + e.message); }
  process.exit(0);
}
