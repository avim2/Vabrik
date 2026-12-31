kind: reading
title: a question about two tables

`rides.csv` lists the rides of a ferry in October, `prices.csv` what a ticket cost and from which day on. Work out:

1. what all tickets of October brought in, by ferry
2. the day with the most passengers over all ferries
3. how many rides carried more passengers than the ferry may (`ferries.csv`)

The lists were typed by hand. Before you count, put this right:
- A ride that was typed twice (same ferry, same day, same hour) counts once: the later line in the file is the right one.
- A ride with `cancelled` in the note counts nowhere.
- Names of ferries were written in different ways: capitals and blanks around them mean nothing.
- Days are written as `2026-10-07` or as `7.10.2026`; both mean 7 October. A ride that is not in October 2026 counts nowhere.
- A price holds from its day on, that day included, until the next price of the same kind.

Write `answer.json`: `{"income": {"heron": 0, ...}, "day": "2026-10-00", "passengers": 0, "too_full": 0}`. Names of ferries in small letters, money
in cents as whole numbers, `passengers` is the number on that day. Change no other file.
