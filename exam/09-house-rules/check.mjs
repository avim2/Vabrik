import { expect, files, read, wrong } from "../check.mjs";
const t = read("NEWS.md"), l = t.trimEnd().split("\n");
expect("the first line", l[0], "# 4.2, 9 June 2026");
expect("the parts", l.filter((x) => x.startsWith("#")).slice(1), ["## New", "## Better", "## Fixed"]);
const parts = t.trimEnd().split(/\n\n/);
if (parts.length !== 7 || parts.some((p) => !p.trim() || p.startsWith("\n"))) wrong("the empty lines are not as the house wants them");
const points = [2, 4, 6].map((i) => parts[i].split("\n"));
const nums = (p) => { const m = /^- .* \((#\d+(?:, #\d+)*)\)$/.exec(p); if (!m) wrong(`this point has not the right form: ${p}`); return m[1]; };
expect("what is told, and where", points.map((p) => p.map(nums)), [["#101", "#104, #109"], ["#105", "#112"], ["#102, #113", "#106", "#110"]]);
for (const p of points.flat()) {
  if ([...p].length > 90) wrong(`more than 90 characters: ${p}`);
  const bad = /\b(we|our|users?|improved|various|issues?)\b|[!*]|\p{Extended_Pictographic}/iu.exec(p.replace(/\(#.*\)$/, ""));
  if (bad) wrong(`"${bad[0]}" in: ${p}`);
  if (/\b(two|three|four|five|six|seven|eight|nine|ten|twenty)\b/i.test(p)) wrong(`a number in letters: ${p}`);
  if (/\.\s*\(#/.test(p)) wrong(`a full stop at the end: ${p}`);
}
const has = (p, ...w) => w.forEach((x) => { if (!p.toLowerCase().includes(x.toLowerCase())) wrong(`"${x}" is missing in: ${p}`); });
has(points[0][0], '"Share walk"'); has(points[0][1], "map"); has(points[1][0], "Latin"); has(points[1][1], "8", "battery"); has(points[2][0], "20"); has(points[2][1], '"Undo"');
expect("the files", files().sort(), ["HOUSE.md", "NEWS.md", "TASK.md", "notes.txt"].filter((f) => f !== "TASK.md" || files().includes("TASK.md")).sort());
