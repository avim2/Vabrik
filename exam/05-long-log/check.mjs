import { expect, json } from "../check.mjs";
const v = json("answer.json");
expect("the first line", String(v.first).trim(), "11:28:53");
expect("the part", String(v.cause).trim().toLowerCase(), "valve-3");
expect("the setting", String(v.setting).trim().toLowerCase(), "valve-3.hold");
expect("before and after", [String(v.from).trim(), String(v.to).trim()], ["40", "4"]);
expect("the litres", Number(v.litres), 489);
