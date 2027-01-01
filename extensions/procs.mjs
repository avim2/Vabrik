// What Vabrik's adapters need to know about the programs they start: how one is ended with everything it started, and how a
// place is written in a command that somebody else's program gives to a shell (its hooks). Windows and Linux do both differently.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";

export const WIN = process.platform === "win32";

/// who started whom, now (Linux)
function started() {
  const by = new Map();
  for (const d of readdirSync("/proc")) {
    if (!/^\d+$/.test(d)) continue;
    // (the name stands in brackets and may hold anything; behind them: the state, then who started it)
    try { const s = readFileSync("/proc/" + d + "/stat", "utf8"), who = Number(s.slice(s.lastIndexOf(")") + 2).split(" ")[1]); by.set(who, [...(by.get(who) || []), Number(d)]); } catch {}
  }
  return by;
}
/// ends a program and everything it started
export function kill(pid) {
  pid = Number(pid);
  if (!Number.isInteger(pid) || pid < 2) return;
  if (WIN) { try { execFileSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore", windowsHide: true }); } catch {} return; }
  // (each is held first, so that none of them starts another one meanwhile)
  const all = new Set(); let next = [pid];
  for (let i = 0; i < 50 && next.length; i++) {
    for (const p of next) { all.add(p); try { process.kill(p, "SIGSTOP"); } catch {} }
    let by = new Map(); try { by = started(); } catch {}
    next = [...all].flatMap((p) => by.get(p) || []).filter((p) => !all.has(p));
  }
  for (const p of all) { try { process.kill(p, "SIGKILL"); } catch {} }
}
/// ... and what a shell left behind that has ended itself (`npm start &`): nobody is the parent of that any more, but it is still in the
/// shell's group, if the shell was started with one of its own. (On Windows it ends with Vabrik)
export const group = (pid) => { if (WIN) return false; try { process.kill(-pid, 0); return true; } catch { return false; } };
export function killAll(pid) { kill(pid); if (group(pid)) try { process.kill(-pid, "SIGKILL"); } catch {} }
/// one word of a command for the shell of this PC. (On Linux nothing in it may be read as a sign: $, `, ")
export const word = (s) => (WIN ? "\"" + s + "\"" : "'" + String(s).replaceAll("'", "'\\''") + "'");
