import { expect, got, load, wrong } from "../check.mjs";
const { wrap } = await load("wrap.mjs");
if (typeof wrap !== "function") wrong("wrap is not exported");
const w = (t, n, want) => expect(JSON.stringify(t) + " at " + n, got(() => wrap(t, n)), want);
w("the frog sits on a stone", 10, ["the frog", "sits on a", "stone"]);
w("  the   frog  ", 10, ["the frog"]);
w("", 5, [""]);
w("   ", 5, [""]);
w("one\n\ntwo", 5, ["one", "", "two"]);
w("one\n", 5, ["one", ""]);
w("\n", 5, ["", ""]);
w("abcde fgh", 5, ["abcde", "fgh"]);
w("ab cde", 6, ["ab cde"]);
w("🐸🐸🐸 🐸🐸", 6, ["🐸🐸🐸 🐸🐸"]);
w("🐸🐸🐸🐸🐸", 2, ["🐸🐸", "🐸🐸", "🐸"]);
w("a well-known frog", 7, ["a well-", "known", "frog"]);
w("a well-known frog", 6, ["a", "well-", "known", "frog"]);
w("a well-known frog", 12, ["a well-known", "frog"]);
w("up-to-date pond", 6, ["up-to-", "date", "pond"]);
w("see up-to-date", 10, ["see up-to-", "date"]);
w("an extraordinary pond", 6, ["an", "extrao", "rdinar", "y pond"]);
w("abcdefgh i", 4, ["abcd", "efgh", "i"]);
w("abcdefghi j", 4, ["abcd", "efgh", "i j"]);
w("a b c", 1, ["a", "b", "c"]);
for (const n of [0, -1, 2.5, NaN, undefined, "5"]) {
  let e = null;
  try { wrap("a", n); } catch (x) { e = x; }
  if (!(e instanceof RangeError)) wrong(`a width of ${String(n)} throws no RangeError`);
}
