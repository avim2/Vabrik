// Notes in a file: {"version": 1, "notes": [...]}. The first files had no tag at all, and some had null.
import { readFileSync, writeFileSync } from "node:fs";

export function save(file, notes) {
  writeFileSync(file, JSON.stringify({ version: 1, notes }, null, 1));
}
export function open(file) {
  const v = JSON.parse(readFileSync(file, "utf8"));
  return v.notes.map((n) => ({ ...n, tag: n.tag ?? "" }));
}
