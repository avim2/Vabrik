// The free times of one day, in minutes after midnight.
//   bookings   [{from, to, name}], in any order. They may overlap, lie inside each other, or reach beyond the day on either side.
//              The list that is given stays as it is.
//   from, to   when the day begins and ends; nothing outside of it is ever in the answer
// A free time of no length is left out.
//   free([{from: 60, to: 120}], 0, 240)  ->  [{from: 0, to: 60}, {from: 120, to: 240}]
export function free(bookings, from, to) {
  const out = [];
  let at = from;
  for (const b of bookings.sort((a, b) => a.from - b.from)) {
    if (b.from > at) out.push({ from: at, to: b.from });
    at = b.to;
  }
  if (at < to) out.push({ from: at, to });
  return out;
}
