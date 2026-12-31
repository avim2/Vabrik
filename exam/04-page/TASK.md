kind: design
title: a page
needs: browser

Make `index.html`: a page on which people look through the plants of a garden shop. `plants.js` is there already and gives the page `PLANTS`,
a list of `{id, name, height, price, note}` (height in cm, price in cents). Load it as it is and do not change it; everything else is up to you.
No network, nothing to install; the page is opened as a file.

- Every plant is one item with the attribute `data-id`, with its name, its height, its price as `€12.50` and its note.
- A search field with the id `search`, with a label that stays in sight. While somebody types, only plants stay whose name or note has the words
  in it. Capitals and accents make no difference: `muller` finds `Müller`. With several words, all of them must be there, in any order.
- A choice with the id `sort` (a `select`) with the values `name`, `height` and `price`. It begins with `name`. By name `É` stands beside `E`.
  Plants that are equal stand by name.
- A line with the id `count` that always says how many are shown, such as `12 plants`, `1 plant` or `No plants`. Screen readers hear it when it
  changes.
- Names and notes were typed by customers: they may be long, and they may have any characters in them. They are shown as they were typed.
- It looks good and can be used at the width of a phone (360) and of a PC (1280): nothing is cut off, nothing is scrolled sideways, everything
  that is pressed is at least 40 high, all of it can be used with the keyboard, and the text is easy to read in light and in dark mode.
