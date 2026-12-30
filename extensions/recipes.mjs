// The picture engine's own recipes for kinds of picture and video models that Vabrik has no script of its own for (recipes.json, made by
// installer/recipes.py from stable-diffusion.cpp's scripts, MIT, see LICENCES). A model that was set up by one (updates/recipes.py) has its name on its card.
// The steps are the engine's. What is written into them here: whole numbers for size, length and seed, and the places of the model's own files. The
// words and the first picture go in as inputs, and what was made comes back as bytes, as with films.mjs.
import { readFileSync, realpathSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { at, inputsOf, whole } from "./films.mjs";
let all = null;
export const recipe = (name) => (all ||= JSON.parse(readFileSync(new URL("./recipes.json", import.meta.url), "utf8")).list).find((r) => r.name === name) || null;
/// how many pictures a clip of so many seconds has: this kind makes them so many at a time, and so many more
export const lengthOf = (secs, r, fps) => Math.max(1, Math.round((secs * fps - r.plus) / r.step)) * r.step + r.plus;

/// { source, inputs } for the engine. `files`: { model, <the name of each part in the script>: its place }. `first`: a picture in base64
export function jobOf(name, { prompt, w, h, frames, fps, seed, first, files, still }) {
  const r = recipe(name); if (!r) throw new Error("This model was set up by a recipe that this Vabrik does not have. Set it up once more.");
  const how = first ? r.first : r.words ? r : null; if (!how) throw new Error(first ? "This model makes a clip from words alone." : "This model begins each clip with a picture.");
  const v = { ...r.values, ...(how === r ? {} : how.values), [r.main]: at(files.model), width: whole(w), height: whole(h), ...("seed" in r.values ? { seed: whole(seed) } : {}) };
  if ("frames" in v) { v.frames = whole(frames); v.fps = whole(fps); }
  for (const p of r.parts) v[p.key] = at(files[p.key]);
  // (a function as the second argument: "$" in a place means nothing)
  // (a picture of the clip is only for the trial, to see that it is not empty)
  const steps = still ? how.steps : how.steps.replace(/^    (?:shown|still) = .*\n/gm, "").replace(", still = still}", "}");
  return { source: steps.replace("@values@", () => Object.entries(v).map(([k, x]) => "    " + k + " = " + x).join("\n")), inputs: inputsOf(prompt, first) };
}
/// the trial of the setup (updates/recipes.py) is made with the same script: --job-in, and {name, prompt, w, h, frames, fps, seed, still, first, files} as input
if (process.argv[2] === "--job-in" && process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const q = JSON.parse(readFileSync(0, "utf8"));
  process.stdout.write(JSON.stringify(jobOf(q.name, q)));
}
