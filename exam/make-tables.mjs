// Makes 06-two-tables/start and prints the right answer (node make-tables.mjs)
import { writeFileSync } from "node:fs";
import path from "node:path";
import { dice } from "./check.mjs";
const r = dice(99), pick = (l) => l[Math.floor(r() * l.length)], n = (a, b) => a + Math.floor(r() * (b - a + 1));
const may = { heron: 60, otter: 45, newt: 30 }, rides = [];
const day = (m, d) => (r() < 0.3 ? `${d}.${m}.2026` : `2026-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`);
const name = (f) => pick([f, f, f, f[0].toUpperCase() + f.slice(1), f.toUpperCase(), " " + f, f + " "]);
for (const [m, d] of [[9, 29], [9, 30], ...Array.from({ length: 31 }, (_, i) => [10, i + 1]), [11, 1], [11, 2]])
  for (const hour of [8, 11, 14, 17]) for (const f of ["heron", "otter", "newt"]) {
    if (r() < 0.25) continue;
    const one = () => { const all = n(4, may[f] + (r() < 0.12 ? 9 : 0)), kids = n(0, Math.floor(all / 3)); return { m, d, hour, f, big: all - kids, kids, note: r() < 0.06 ? pick(["cancelled", "Cancelled, fog", "storm: cancelled"]) : r() < 0.05 ? pick(["late", "school class"]) : "" }; };
    rides.push(one());
    if (r() < 0.07) rides.push({ ...one(), again: 1 });
  }
// (a second line of the same ride stands somewhere later)
const later = rides.filter((x) => x.again), list = rides.filter((x) => !x.again);
for (const x of later) { const i = list.findIndex((y) => y.m === x.m && y.d === x.d && y.hour === x.hour && y.f === x.f); list.splice(n(i + 1, Math.min(list.length, i + 40)), 0, x); }
const prices = [["2026-09-01", "adult", 450], ["2026-09-01", "child", 200], ["2026-10-05", "adult", 480], ["2026-10-20", "child", 250], ["2026-10-20", "adult", 420], ["2026-11-01", "adult", 400]];
const d = path.join(import.meta.dirname, "06-two-tables", "start");
writeFileSync(path.join(d, "rides.csv"), "day,hour,ferry,adults,children,note\n" + list.map((x) => `${day(x.m, x.d)},${x.hour}:00,${name(x.f)},${x.big},${x.kids},${x.note.includes(",") ? `"${x.note}"` : x.note}`).join("\n") + "\n");
writeFileSync(path.join(d, "prices.csv"), "from,kind,cents\n" + [3, 0, 5, 1, 4, 2].map((i) => prices[i].join(",")).join("\n") + "\n");
writeFileSync(path.join(d, "ferries.csv"), "ferry,may_carry\nHeron,60\nOtter,45\nNewt,30\n");
// the answer, from what was made and not from the files
const last = new Map(list.map((x) => [[x.m, x.d, x.hour, x.f].join(), x])), ok = [...last.values()].filter((x) => x.m === 10 && !/cancelled/i.test(x.note));
const cost = (kind, x) => prices.filter((p) => p[1] === kind && p[0] <= `2026-10-${String(x.d).padStart(2, "0")}`).sort((a, b) => (a[0] < b[0] ? -1 : 1)).at(-1)[2];
const income = { heron: 0, otter: 0, newt: 0 }, days = {};
for (const x of ok) { income[x.f] += x.big * cost("adult", x) + x.kids * cost("child", x); days[x.d] = (days[x.d] || 0) + x.big + x.kids; }
const top = Object.entries(days).sort((a, b) => b[1] - a[1]);
console.log(JSON.stringify({ income, day: `2026-10-${top[0][0].padStart(2, "0")}`, passengers: top[0][1], too_full: ok.filter((x) => x.big + x.kids > may[x.f]).length }), "next", top[1], "lines", list.length, "twice", later.length);
