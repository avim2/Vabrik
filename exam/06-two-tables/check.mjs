import { expect, json } from "../check.mjs";
const v = json("answer.json");
expect("the income of each ferry", ["heron", "otter", "newt"].map((k) => v.income?.[k]), [1162430, 781420, 732880]);
expect("the fullest day", [v.day, v.passengers], ["2026-10-26", 398]);
expect("rides that were too full", v.too_full, 8);
