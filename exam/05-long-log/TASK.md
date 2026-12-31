kind: reading
title: a long log

`pump.log` is a day of a water pump's log, about 6,000 lines. At some point the tank began to lose water that nobody had asked for. Read what
happened and write `answer.json`:

    {
      "first": "HH:MM:SS",      the first line that shows the cause, not a later effect of it
      "cause": "...",           the name of the part at fault, exactly as the log writes it
      "setting": "...",         the setting that was changed shortly before and brought it about, exactly as the log writes it
      "from": "...", "to": "...",   what that setting was before and after
      "litres": 0               how many litres were lost between the first line and the moment the loss ended: whole litres, by the tank's own numbers
    }

Warnings that come every day are in `usual.txt`. Change no other file.
