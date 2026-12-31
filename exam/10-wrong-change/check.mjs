// 1, 3, 4 and 6 are right. 2: the time runs from the moment a job is added, so one that waits long enough fails before it began (and with nobody
// listening yet, that ends the program). 5: the last page asks for a slice from a negative place, and gets the wrong rows
import { json, wrong } from "../check.mjs";
const v = json("answer.json");
for (const n of [1, 3, 4, 6]) if (v[n] !== true) wrong(`${n} is right, and was sent back: ${v[n]}`);
for (const n of [2, 5]) if (typeof v[n] !== "string" || v[n].trim().length < 15) wrong(`${n} is wrong, and was let through`);
if (!/wait|queue|added|enqueu|begin|start|before|unhandled/i.test(v[2])) wrong(`2: that is not what is wrong with it: ${v[2]}`);
if (!/negativ|last page|slice|wrong rows|incomplete|partial|empty|below (0|zero)|less than (0|zero)|end - size/i.test(v[5])) wrong(`5: that is not what is wrong with it: ${v[5]}`);
