export function report(rows, by, o) {
  o = o || {};
  let out = "";
  let groups = {};
  let order = [];
  if (by == "day") {
    for (let i = 0; i < rows.length; i++) {
      let r = rows[i];
      if (r && r.date) {
        let k = r.date;
        if (!groups[k]) { groups[k] = { n: 0, sum: 0, max: null }; order.push(k); }
        if (r.value !== undefined && r.value !== null && r.value !== "") {
          let v = Number(r.value);
          if (!isNaN(v)) {
            groups[k].n++;
            groups[k].sum += v;
            if (groups[k].max === null || v > groups[k].max) groups[k].max = v;
          } else {
            if (o.strict) throw new Error("not a number: " + r.value);
          }
        }
      }
    }
  } else if (by == "week") {
    for (let i = 0; i < rows.length; i++) {
      let r = rows[i];
      if (r && r.date) {
        let d = new Date(r.date + "T00:00:00Z");
        let day = d.getUTCDay() || 7;
        d.setUTCDate(d.getUTCDate() + 4 - day);
        let y = d.getUTCFullYear();
        let w = Math.ceil(((d - Date.UTC(y, 0, 1)) / 86400000 + 1) / 7);
        let k = y + "-W" + (w < 10 ? "0" + w : w);
        if (!groups[k]) { groups[k] = { n: 0, sum: 0, max: null }; order.push(k); }
        if (r.value !== undefined && r.value !== null && r.value !== "") {
          let v = Number(r.value);
          if (!isNaN(v)) {
            groups[k].n++;
            groups[k].sum += v;
            if (groups[k].max === null || v > groups[k].max) groups[k].max = v;
          } else {
            if (o.strict) throw new Error("not a number: " + r.value);
          }
        }
      }
    }
  } else if (by == "month") {
    for (let i = 0; i < rows.length; i++) {
      let r = rows[i];
      if (r && r.date) {
        let k = r.date.slice(0, 7);
        if (!groups[k]) { groups[k] = { n: 0, sum: 0, max: null }; order.push(k); }
        if (r.value !== undefined && r.value !== null && r.value !== "") {
          let v = Number(r.value);
          if (!isNaN(v)) {
            groups[k].n++;
            groups[k].sum += v;
            if (groups[k].max === null || v > groups[k].max) groups[k].max = v;
          } else {
            if (o.strict) throw new Error("not a number: " + r.value);
          }
        }
      }
    }
  } else {
    throw new Error("unknown: " + by);
  }
  if (o.sort != "none") order.sort();
  if (o.sort == "down") order.reverse();
  let wide = 0;
  for (let i = 0; i < order.length; i++) if (order[i].length > wide) wide = order[i].length;
  let total = 0, count = 0;
  for (let i = 0; i < order.length; i++) {
    let g = groups[order[i]];
    let line = order[i];
    while (line.length < wide) line += " ";
    line += "  " + g.n + "  " + g.sum.toFixed(o.digits === undefined ? 2 : o.digits);
    if (g.n > 0) line += "  " + (g.sum / g.n).toFixed(o.digits === undefined ? 2 : o.digits); else line += "  -";
    if (o.max) line += "  " + (g.max === null ? "-" : g.max);
    out += line + "\n";
    total += g.sum;
    count += g.n;
  }
  if (order.length == 0) return "nothing\n";
  if (!o.plain) out += "all" + "  " + count + "  " + total.toFixed(o.digits === undefined ? 2 : o.digits) + "\n";
  return out;
}
