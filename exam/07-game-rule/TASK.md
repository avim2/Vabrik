kind: code
title: the rules of a game

`pond.mjs` is a small board game: frogs of two colours sit on a square pond and take turns. Write `moves(pond, colour)` and `play(pond, move)`
by these rules; the rest of the file stays as it is.

1. A frog hops one field up, down, left or right, onto an empty leaf.
2. Or it jumps over exactly one frog next to it, of either colour, in a straight line onto the empty leaf behind it. From there it may jump on
   in the same turn, in any direction, as long as it never jumps over the same frog twice in one turn. It may stop after any jump.
3. The frogs that it jumped over stay where they are until the turn is over. Then those of the other colour are taken off the pond.
4. The leaf where the frog began counts as empty for its own jumps.
5. There is no leaf on a field with `#`. Nobody can land there or jump over it.
6. When a colour can take at least one frog with some move, then only moves that take at least one frog are allowed.

A move is a list of fields, the first and every landing: `[[row, column], [row, column], ...]`. `moves` returns each possible move once, in any
order. `play` returns the new pond and leaves the old one as it was; a move that is not allowed throws an error.

Run `node pond.mjs` to see a pond.
