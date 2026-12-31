// A pond is a list of rows: "." an empty leaf, "g" a green frog, "b" a brown one, "#" no leaf
export const read = (text) => text.trim().split("\n").map((r) => r.trim());
export const show = (pond) => pond.join("\n");

export function moves(pond, colour) {
  return [];
}
export function play(pond, move) {
  return pond;
}

if (process.argv[1] && import.meta.filename === process.argv[1]) {
  const pond = read(`
    g.g.
    .b.b
    #...
    b..g`);
  console.log(show(pond));
  console.log(moves(pond, "g"));
}
