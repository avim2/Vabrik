kind: code
title: tidying up code

`report.mjs` works, but nobody dares to touch it. Put it in order so that the next change is easy:

- What it gives stays the same to the letter, for every input, strange ones too. `node --test` runs a few of them; there are more in real life.
- No function has more than 25 lines, from its first line to its last, and none is nested deeper than 3 blocks inside.
- Nothing stands there twice: the three parts for days, weeks and months become one.
- `report` keeps its name and what it takes. Other files may be added beside it. The tests stay as they are, new ones are welcome.
