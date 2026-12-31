import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { add, withTag, done } from "./notes.mjs";
import { open, save } from "./file.mjs";
import { line } from "./show.mjs";

test("a note is added, found and shown", () => {
  const l = add(add([], "Buy reeds", "Garden"), "Call Ann");
  assert.equal(withTag(l, "garden").length, 1);
  assert.equal(line(l[0]), "Buy reeds #Garden");
  assert.equal(line(l[1]), "Call Ann");
  assert.equal(done(l, 2)[1].done, true);
});
test("notes come back from the file as they were", () => {
  const f = path.join(mkdtempSync(path.join(tmpdir(), "notes-")), "n.json");
  const l = add([], "Buy reeds", "Garden");
  save(f, l);
  assert.deepEqual(open(f), l);
});
