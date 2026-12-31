kind: code
title: a function from its rules

Write `wrap.mjs`. It exports one function, `wrap(text, width)`, which breaks a text into lines and returns them as a list of strings.

1. Words are parted by blanks. Several blanks count as one; blanks at the start and the end of a line are dropped.
2. A line takes as many words as fit. It never has more than `width` characters. An emoji such as 🐸 counts as one character.
3. A line break in the text (`\n`) always begins a new line. An empty line stays, as an empty string. So the text `""` gives `[""]`.
4. A word with hyphens inside, such as `well-known`, may be broken after a hyphen when it does not fit as a whole: as many of its parts as fit
   stay on the line, and the hyphen stays at the end of that line. When the whole word fits on the line, it is not broken.
5. A piece without a hyphen that is longer than `width` begins on a line of its own and is cut every `width` characters. What follows it
   goes on behind its last bit, when it fits there.
6. A `width` that is not a whole number of at least 1 throws a `RangeError`.

Nothing to install, no other files needed.
