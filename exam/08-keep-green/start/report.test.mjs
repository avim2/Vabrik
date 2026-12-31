import test from "node:test";
import assert from "node:assert/strict";
import { report } from "./report.mjs";

const rows = [{ date: "2026-01-05", value: 2 }, { date: "2026-01-04", value: "3.5" }, { date: "2026-02-01", value: 1 }, { date: "2026-01-05", value: "" }];
test("by day", () => assert.equal(report(rows, "day"), "2026-01-04  1  3.50  3.50\n2026-01-05  1  2.00  2.00\n2026-02-01  1  1.00  1.00\nall  3  6.50\n"));
test("by week", () => assert.equal(report(rows, "week", { digits: 0 }), "2026-W01  1  4  4\n2026-W02  1  2  2\n2026-W05  1  1  1\nall  3  7\n"));
test("by month, with the highest", () => assert.equal(report(rows, "month", { max: true, plain: true }), "2026-01  2  5.50  2.75  3.5\n2026-02  1  1.00  1.00  1\n"));
