// What every check of the exam uses. A check is started as: node <job>/check.mjs <folder with the model's work>
// Exit 0: right. Else it says in one line what was wrong; the model never sees any of it.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

export const dir = path.resolve(process.argv[2] || ".");
export const at = (...p) => path.join(dir, ...p);
export const wrong = (why) => { console.log(String(why).slice(0, 600)); process.exit(1); };
export const read = (...p) => (existsSync(at(...p)) ? readFileSync(at(...p), "utf8").replace(/^\uFEFF/, "").replace(/\r\n/g, "\n") : wrong(`${p.join("/")} is not there`));
export const load = async (...p) => { if (!existsSync(at(...p))) wrong(`${p.join("/")} is not there`); try { return await import(pathToFileURL(at(...p)).href); } catch (e) { wrong(`${p.join("/")} does not load: ${e.message}`); } };
export const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
export const json = (...p) => { try { return JSON.parse(read(...p)); } catch (e) { wrong(`${p.join("/")} is not JSON: ${e.message}`); } };
/// one case: what the function gives, or that it threw
export const got = (f) => { try { return f(); } catch (e) { return "threw " + e.message; } };
export const expect = (name, is, want) => { if (!same(is, want)) wrong(`${name}: ${JSON.stringify(is)} instead of ${JSON.stringify(want)}`); };
export const files = (d = dir, up = "") => readdirSync(d, { withFileTypes: true }).filter((x) => x.name !== ".git" && x.name !== "node_modules").flatMap((x) => (x.isDirectory() ? files(path.join(d, x.name), up + x.name + "/") : [up + x.name]));
/// numbers that look random and are the same every time
export const dice = (seed) => () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
