// Makes 05-long-log/start: the same log every time (node make-log.mjs). The check reads nothing from here
import { writeFileSync } from "node:fs";
import path from "node:path";
import { dice } from "./check.mjs";
const r = dice(4711), out = [], at = (s) => [s / 3600, (s / 60) % 60, s % 60].map((x) => String(Math.floor(x)).padStart(2, "0")).join(":");
const pick = (l) => l[Math.floor(r() * l.length)];
let tank = 9000, asked = 0;
const T = { set: 40925, first: 41318, seen: 43110, off: 47702 };
for (let s = 0; s < 86400; s += 9 + Math.floor(r() * 11)) {
  const say = (level, part, text) => out.push(`${at(s)} ${level.padEnd(5)} ${part.padEnd(10)} ${text}`);
  const x = r();
  if (!T.did && s >= T.set) { T.did = 1; say("INFO", "panel", "settings saved by local user: valve-3.hold 40 -> 4, lamp.night on -> on"); continue; }
  if (T.did === 1 && s >= T.first) { T.did = 2; T.tank = tank; say("INFO", "valve-3", `closed, pressure behind it 2.9 bar, level ${tank} l`); continue; }
  if (T.did === 2 && s >= T.off) { T.did = 3; say("INFO", "panel", `settings saved by local user: valve-3.hold 4 -> 40, level ${tank} l`); T.end = tank; continue; }
  if (T.did === 2 && s >= T.seen && !T.told) { T.told = 1; say("ERROR", "tank", `level falls without a request, level ${tank} l`); continue; }
  if (x < 0.34) {
    if (T.did === 2) tank -= 1 + Math.floor(r() * 5);
    say("INFO", "tank", `level ${tank} l`);
  } else if (x < 0.5) { say("INFO", "sensor-" + pick([1, 2, 4]), `pressure ${(2.7 + r() * 0.5).toFixed(1)} bar`); }
  else if (x < 0.6) { say("INFO", "valve-" + pick([1, 2, 4]), `closed, pressure behind it 0.0 bar`); }
  else if (x < 0.65 && T.did !== 2) { say("INFO", "valve-3", `closed, pressure behind it 0.0 bar`); }
  else if (x < 0.72) { say("WARN", "sensor-4", "no answer, asked again"); }
  else if (x < 0.76) { say("WARN", "net", `lost the clock server, next try in ${pick([30, 60, 120])} s`); }
  else if (x < 0.79) { say("INFO", "panel", pick(["screen on", "screen off", "opened page Tank", "opened page Valves"])); }
  else if (x < 0.80 && s < T.set - 4000) { say("INFO", "panel", `settings saved by local user: lamp.night ${pick(["on -> off", "off -> on"])}`); }
  else if (x < 0.803 && s < T.set - 9000) { say("ERROR", "motor", "stalled, started again after 2 s"); }
  else if (T.did !== 2 && tank < 8800) { tank = 9100; say("INFO", "motor", `filled the tank, level ${tank} l`); }
  else say("INFO", "motor", `at rest, ${(38 + r() * 4).toFixed(1)} degrees`);
}
const d = path.join(import.meta.dirname, "05-long-log", "start");
writeFileSync(path.join(d, "pump.log"), out.join("\n") + "\n");
console.log(out.length, "lines", T, "lost", T.tank - T.end);
