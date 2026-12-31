import test from "node:test";
import assert from "node:assert/strict";
import { free } from "./free.mjs";

test("two bookings leave three free times", () => {
  assert.deepEqual(free([{ from: 60, to: 120 }, { from: 180, to: 200 }], 0, 240), [{ from: 0, to: 60 }, { from: 120, to: 180 }, { from: 200, to: 240 }]);
});
test("a short booking inside a long one frees nothing", () => {
  assert.deepEqual(free([{ from: 60, to: 200 }, { from: 90, to: 100 }], 0, 240), [{ from: 0, to: 60 }, { from: 200, to: 240 }]);
});
