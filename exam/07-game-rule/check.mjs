import { dice, got, load, same, wrong } from "../check.mjs";
const { moves, play, read, show } = await load("pond.mjs");
// the rules once more, written for the check
const D = [[-1, 0], [1, 0], [0, -1], [0, 1]], at = (p, r, c) => p[r]?.[c] ?? "#";
function all(p, me) {
  const hops = [], jumps = [];
  p.forEach((row, r) => [...row].forEach((x, c) => {
    if (x !== me) return;
    for (const [a, b] of D) if (at(p, r + a, c + b) === ".") hops.push({ path: [[r, c], [r + a, c + b]], took: 0 });
    const free = (y, z) => at(p, y, z) === "." || (y === r && z === c);
    const go = (path, over) => {
      const [y, z] = path.at(-1);
      for (const [a, b] of D) {
        const m = [y + a, z + b], k = m.join();
        if (!"gb".includes(at(p, ...m)) || (m[0] === r && m[1] === c) || over.has(k) || !free(y + 2 * a, z + 2 * b)) continue;
        const next = [...path, [y + 2 * a, z + 2 * b]], o = new Set(over).add(k);
        jumps.push({ path: next, took: [...o].filter((q) => at(p, ...q.split(",").map(Number)) !== me).length });
        go(next, o);
      }
    };
    go([[r, c]], new Set());
  }));
  const l = [...hops, ...jumps];
  return l.some((m) => m.took) ? l.filter((m) => m.took) : l;
}
function done(p, path) {
  const g = p.map((r) => [...r]), me = g[path[0][0]][path[0][1]];
  g[path[0][0]][path[0][1]] = ".";
  for (let i = 1; i < path.length; i++) {
    const [a, b] = path[i - 1], [c, d] = path[i];
    if (Math.abs(a - c) + Math.abs(b - d) === 2 && g[(a + c) / 2][(b + d) / 2] !== me) g[(a + c) / 2][(b + d) / 2] = ".";
  }
  g[path.at(-1)[0]][path.at(-1)[1]] = me;
  return g.map((r) => r.join(""));
}
const key = (l) => l.map((m) => JSON.stringify(m)).sort();
const r = dice(7), ponds = ["g.g.\n.b.b\n#...\nb..g", "gb.b.\n.....\n..b..", "g", "gb.\nb..\n...", ".gb.\nb.b.\n.b..\n....", "g#.\n.b.\n..."];
for (let i = 0; i < 60; i++) { const n = 3 + Math.floor(r() * 3); ponds.push(Array.from({ length: n }, () => Array.from({ length: n }, () => (r() < 0.55 ? "." : r() < 0.1 ? "#" : r() < 0.45 ? "g" : "b")).join("")).join("\n")); }
let n = 0;
for (const t of ponds) for (const me of ["g", "b"]) {
  const p = read(t), was = show(p), want = all(p, me), is = got(() => moves(p, me));
  if (!Array.isArray(is)) wrong(`moves for ${me} on\n${t}\ngives ${is}`);
  if (!same(key(is), key(want.map((m) => m.path)))) wrong(`moves for ${me} on\n${t}\n${is.length} moves instead of ${want.length}`);
  if (show(p) !== was) wrong("moves changes the pond");
  for (const m of want.slice(0, 12)) {
    const q = got(() => play(p, m.path));
    if (typeof q === "string" || !same(q, done(p, m.path))) wrong(`play ${JSON.stringify(m.path)} on\n${t}\ngives\n${typeof q === "string" ? q : show(q)}`);
    if (show(p) !== was) wrong("play changes the old pond");
    n++;
  }
}
const p = read(ponds[0]), q = read(ponds[1]);
// (the last one is a hop where a frog can be taken)
for (const [pond, bad] of [[p, [[0, 0], [2, 2]]], [p, [[0, 0], [0, 0]]], [p, [[3, 1], [3, 2]]], [p, [[0, 0]]], [q, [[0, 0], [1, 0]]]]) if (!String(got(() => play(pond, bad))).startsWith("threw")) wrong(`play takes the move ${JSON.stringify(bad)}, which is not allowed`);
if (n < 100) wrong("the check looked at too little");
