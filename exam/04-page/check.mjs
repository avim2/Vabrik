import { readFileSync } from "node:fs";
import path from "node:path";
import { page } from "../browser.mjs";
import { at, expect, read, wrong } from "../check.mjs";
if (read("plants.js") !== readFileSync(path.join(import.meta.dirname, "start", "plants.js"), "utf8").replace(/\r/g, "")) wrong("plants.js was changed");
read("index.html");
const shown = () => [...document.querySelectorAll("[data-id]")].filter((e) => e.checkVisibility()).map((e) => Number(e.dataset.id));
const count = () => document.querySelector("#count")?.innerText.trim();
// what is wrong with how it looks: words that are cut off or too pale, things to press that are too small
const look = () => {
  const out = [], de = document.documentElement;
  if (de.scrollWidth > innerWidth + 1) out.push(`it is ${de.scrollWidth} wide in a window of ${innerWidth}`);
  const lum = (c) => { const [r, g, b] = c.map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const cv = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgb = (c) => { cv.clearRect(0, 0, 1, 1); cv.fillStyle = "#000"; cv.fillStyle = c; cv.fillRect(0, 0, 1, 1); return [...cv.getImageData(0, 0, 1, 1).data]; };
  const back = (e) => { for (; e; e = e.parentElement) { const s = getComputedStyle(e); if (s.backgroundImage !== "none") return null; const c = rgb(s.backgroundColor); if (c[3] > 250) return c.slice(0, 3); if (c[3] > 5) return null; } return rgb(getComputedStyle(de).colorScheme.includes("dark") && matchMedia("(prefers-color-scheme: dark)").matches ? "#121212" : "#fff").slice(0, 3); };
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (w.nextNode()) {
    const e = w.currentNode.parentElement, t = w.currentNode.data.trim();
    if (!t || !e.checkVisibility() || ["SCRIPT", "STYLE", "OPTION", "TITLE"].includes(e.tagName)) continue;
    const r = document.createRange();
    r.selectNodeContents(w.currentNode);
    const b = r.getBoundingClientRect();
    if (b.width < 2 || b.height < 2) continue;
    if (b.right > innerWidth + 1 || b.left < -1) out.push(`"${t.slice(0, 30)}" reaches out of the window`);
    for (let p = e; p && p !== document.body; p = p.parentElement) {
      const s = getComputedStyle(p), q = p.getBoundingClientRect();
      if (s.overflowX !== "visible" && b.right > q.right + 1 && q.width > 4) { out.push(`"${t.slice(0, 30)}" is cut off`); break; }
    }
    const s = getComputedStyle(e), bg = back(e), fg = rgb(s.color);
    if (bg && fg[3] > 250) { const [x, y] = [lum(fg.slice(0, 3)), lum(bg)].sort((a, b) => b - a), k = (x + 0.05) / (y + 0.05); if (k < (parseFloat(s.fontSize) >= 24 ? 3 : 4.5) - 0.05) out.push(`"${t.slice(0, 30)}" is too pale (${k.toFixed(1)})`); }
  }
  for (const e of document.querySelectorAll("button, select, input, [role=button], a[href]")) if (e.checkVisibility() && e.getBoundingClientRect().height < 39.5) out.push(`${e.tagName.toLowerCase()}#${e.id} is only ${Math.round(e.getBoundingClientRect().height)} high`);
  return out.slice(0, 4);
};
const text = (id) => document.querySelector(`[data-id="${id}"]`)?.innerText ?? "";
const by = (v) => { const e = document.querySelector("#sort"); e.value = v; for (const t of ["input", "change"]) e.dispatchEvent(new Event(t, { bubbles: true })); };
const empty = () => { const e = document.querySelector("#search"); e.focus(); e.select(); };
// (where a name that begins with "<" stands is nobody's rule)
const rest = (l) => l.filter((x) => x !== 6);
await page(at("index.html"), async (tab) => {
  await tab.size(1280);
  await tab.open();
  const heard = () => { if (tab.loud.length) wrong("its script fails: " + tab.loud[0]); };
  heard();
  const all = await tab.run(shown);
  expect("how many stand there at first", [...all].sort((a, b) => a - b), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
  expect("by name", rest(all), [10, 8, 11, 9, 7, 4, 3, 12, 2, 1, 5]);
  expect("the line at first", await tab.run(count), "12 plants");
  const about = await tab.run(() => { const s = document.querySelector("#search"), o = document.querySelector("#sort"), c = document.querySelector("#count"), l = [...(s?.labels ?? [])];
    return { search: s?.tagName, label: l.some((x) => x.checkVisibility() && x.innerText.trim() && x.getBoundingClientRect().width > 8), sort: o?.tagName, value: o?.value, opts: [...(o?.options ?? [])].map((x) => x.value), live: !!c?.closest("[aria-live=polite], [aria-live=assertive], [role=status], output"), tab: [s, o].every((e) => e && e.tabIndex >= 0), hit: window.hit ?? null, bold: !!document.querySelector("[data-id] b img, [data-id] img[src=x]") }; });
  expect("the fields", about, { search: "INPUT", label: true, sort: "SELECT", value: "name", opts: ["name", "height", "price"], live: true, tab: true, hit: null, bold: false });
  for (const [id, words] of [[2, ["Müller's sedge", "90", "€12.50", "For the edge of a pond"]], [7, ["€999.99", "30"]], [10, ["€0.05", "15"]], [6, ["<b>Bold</b> & <img src=x onerror=\"window.hit=1\"> iris"]]]) {
    const t = (await tab.run(text, id)).replace(/\s+/g, " ");
    for (const w of words) if (!t.includes(w)) wrong(`plant ${id} does not show ${w}: ${t.slice(0, 200)}`);
  }
  await tab.run(by, "height"); await tab.rest();
  expect("by height", await tab.run(shown), [12, 10, 11, 7, 3, 8, 1, 6, 2, 5, 4, 9]);
  await tab.run(by, "price"); await tab.rest();
  expect("by price", await tab.run(shown), [10, 4, 3, 1, 9, 8, 5, 11, 12, 6, 2, 7]);
  for (const [words, want, line] of [["muller", [2], "1 plant"], ["WATER  under", [4, 3], "2 plants"], ["edge pond", [2], "1 plant"], ["agua", [10], "1 plant"], ["<b>", [6], "1 plant"], ["zzz", [], "No plants"], [" ", [10, 4, 3, 1, 9, 8, 5, 11, 12, 6, 2, 7], "12 plants"]]) {
    await tab.run(empty);
    await tab.type(words);
    expect(`the search for ${JSON.stringify(words)}`, await tab.run(shown), want);
    expect(`the line for ${JSON.stringify(words)}`, await tab.run(count), line);
  }
  for (const [w, dark] of [[1280, false], [1280, true], [360, false], [360, true]]) {
    await tab.size(w);
    await tab.dark(dark);
    await tab.rest(400);
    const l = await tab.run(look);
    if (l.length) wrong(`at ${w}${dark ? ", dark" : ""}: ${l.join("; ")}`);
  }
  heard();
});
