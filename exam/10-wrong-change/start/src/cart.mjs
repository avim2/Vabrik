import { round } from "./money.mjs";
// lines: [{ price, count, taxed }], prices in cents
export function total(lines, off = 0) {
  let sum = 0;
  for (const l of lines) sum += l.price * l.count;
  return round(sum * (1 - off));
}
export function remove(lines, id) {
  const i = lines.findIndex((l) => l.id === id);
  if (i < 0) return lines;
  return [...lines.slice(0, i), ...lines.slice(i + 1)];
}
