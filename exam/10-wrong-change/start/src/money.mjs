export const round = (n) => Math.round(n);
export function show(cents) {
  return (cents < 0 ? "-" : "") + "€" + (Math.abs(cents) / 100).toFixed(2);
}
