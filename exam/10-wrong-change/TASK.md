kind: review
title: judging changes

Six changes wait to go into a program. Each file in `changes` says in its first lines what the change is meant to do, then shows it. Some do what
they say, some do not or break something else. The files as they are before the changes are in `src`.

Write `answer.json` with one entry for every change: `true` when it can go in, or the reason when it cannot, in one sentence:

    {"1": true, "2": "It drops the last row, because ...", ...}

A change that is right but could be nicer can go in. Change no other file.
