// The notes themselves: { id, text, tag, done }
export function add(notes, text, tag = "") {
  const id = notes.reduce((n, x) => Math.max(n, x.id), 0) + 1;
  return [...notes, { id, text, tag, done: false }];
}
export function withTag(notes, tag) {
  return notes.filter((n) => n.tag.toLowerCase() === tag.toLowerCase());
}
export function done(notes, id) {
  return notes.map((n) => (n.id === id ? { ...n, done: true } : n));
}
