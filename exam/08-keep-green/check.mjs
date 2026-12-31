import { readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { dice, files, got, load, read, same, wrong } from "../check.mjs";
const { report } = await load("report.mjs"), old = await import(pathToFileURL(path.join(import.meta.dirname, "start", "report.mjs")).href);
const r = dice(31), pick = (l) => l[Math.floor(r() * l.length)];
const day = () => `${pick([2024, 2025, 2026])}-${String(1 + Math.floor(r() * 12)).padStart(2, "0")}-${String(1 + Math.floor(r() * 28)).padStart(2, "0")}`;
const row = () => pick([null, undefined, {}, { value: 3 }, { date: "" }, ...Array(14).fill(0).map(() => ({ date: day(), value: pick([1, -1, -2.345, "7", " 8 ", "", null, undefined, 0, "x", "1e3", true, false, [], NaN]) }))]);
// (all below nothing, the smaller one first: the highest is not the first one)
const low = [{ date: "2026-01-02", value: -5 }, { date: "2026-01-03", value: -2.345 }, { date: "2026-01-09", value: -7 }];
for (let i = 0; i < 400; i++) {
  const rows = i === 0 ? low : Array.from({ length: Math.floor(r() * 9) }, row), by = i === 0 ? "month" : pick(["day", "week", "month", "month", "year", undefined]);
  const o = i === 0 ? { max: true } : pick([undefined, null, {}, { digits: 0 }, { digits: 3, max: true }, { sort: "down" }, { sort: "none", plain: true }, { strict: true }, { max: 1, plain: 1 }]);
  const was = JSON.stringify([rows, o]), a = got(() => old.report(structuredClone(rows), by, o)), b = got(() => report(rows, by, o));
  if (!same(a, b)) wrong(`${JSON.stringify(rows)} by ${by} with ${JSON.stringify(o)}: ${JSON.stringify(b)} instead of ${JSON.stringify(a)}`);
  if (JSON.stringify([rows, o]) !== was) wrong("report changes what it is given");
}
// how it is written: the length of a function and how deep it goes, counted by its brackets
const own = files().filter((f) => /\.m?js$/.test(f) && !/test/.test(f));
for (const f of own) {
  const lines = read(f).replace(/"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`(?:[^`\\]|\\.)*`|\/\/.*|\/\*[^]*?\*\//g, (x) => x.replace(/[^\n]/g, " ")).split("\n");
  let depth = 0;
  const open = [];
  lines.forEach((l, i) => {
    const head = /\bfunction\b|=>\s*\{/.test(l);
    for (const [j, c] of [...l].entries()) {
      if (c === "{") {
        depth++;
        if (head && !open.some((o) => o.line === i) && l.slice(j + 1).trim().length < 200 && /(\)|=>)\s*$/.test(l.slice(0, j))) open.push({ line: i, depth, most: depth });
        open.forEach((o) => (o.most = Math.max(o.most, depth)));
      } else if (c === "}") {
        const o = open.at(-1);
        if (o && o.depth === depth) {
          open.pop();
          if (i - o.line + 1 > 25) wrong(`${f}: the function in line ${o.line + 1} has ${i - o.line + 1} lines`);
          if (o.most - o.depth > 3) wrong(`${f}: the function in line ${o.line + 1} is nested ${o.most - o.depth} deep`);
        }
        depth--;
      }
    }
  });
}
const text = own.map((f) => read(f)).join("\n"), many = (w) => text.split(w).length - 1;
if (many("not a number") > 1) wrong("the part that reads a value still stands there more than once");
if (readFileSync(path.join(import.meta.dirname, "start", "report.test.mjs"), "utf8").replace(/\r/g, "") !== read("report.test.mjs")) wrong("the tests that were there were changed");
