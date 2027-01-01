# Vabrik: how it looks and speaks

The owner wants it bold and pretty, "sleek and slick", and dislikes a merely useful look. The picture behind it is a desk:
a dark surface, sheets and cards on it, paper for what matters, a lamp for what waits.

## Colours have fixed meanings (`src/ui/palette.rs`, `src/ui/theme.rs`)

| Name | Means | Rule |
|---|---|---|
| `PAPER` with `INK` | the page's main action | one filled button on a page; every other button is quiet |
| `WAIT` (amber) | something waits for the owner | nothing else may use it |
| `OK`, `WARN`, `BAD` | good (also: a new reply), look again, wrong | the same in every palette |
| `LOGO2` (violet) | another of the owner's PCs, and the Desk voice | |
| `ACCENT` | links, selection, what is running | |
| `CODE_TEXT`, `CODE_NUM` | in a piece of code: text in quotes, numbers (`android/src/ink.rs`; its words are `ACCENT`, its comments `MUTED`) | nowhere else |

There are 31 palettes, each in dark and light. So never write a colour into a page: use the names above, and look at the
page in a light palette too.

## Lettering

- Text is Hanken Grotesk, in the program itself (`assets/fonts`, SIL Open Font License), on the PC and on the phone: the owner chose it on 26 Dec 2026
  for its calm ("a bit wider and nicely spaced"). Lines of a text stand 1.45 to 1.55 letter sizes apart (small grey ones 1.42), never tighter. Code is Geist Mono, also
  their choice and also in the program, a comment in its slanted cut. Icons are Segoe Fluent Icons, from Windows; where these are missing (Linux) Vabrik draws the same signs itself (`assets/icons/make.py`: a new icon is drawn there too); Segoe UI, Consolas and Roboto stand
  behind for signs that these two lack. Use the helpers
  (`sans`, `bold`, `display`, `din`, `mono`, `icons`).
- No narrow or industrial font: the owner turned Bahnschrift down.

## Layout

- **Buttons are as wide as their words.** Related buttons share one row and wrap only when they really do not fit. Never
  stretch a button across the page, on the phone either.
- What waits for the owner comes first on every overview.
- What can be pressed looks like it. On the phone every chat in a list stands in a box of its own, see-through, so that the palette's picture goes on behind
  the list (28 Dec 2026), and the open one's is lit with the palette's pencil (the owner,
  26 Dec 2026: "not immediately obvious that all of the line items are interactive"). Lines with a picture in front (Search, a project) need none.
- The palette comes up behind the message box like light from below, on every page that has one, brighter while the chat's
  model works, and then its upper end rises and sinks slowly (29 Dec 2026) and the light at its foot stands still; the owner's own messages stand on the palette's colours and change them on their way up. On the phone and at the PC (28 Dec 2026: the
  owner chose it out of three pictures). Above the box every quiet word must read on it in all palettes, light and dark: `unread` in `palette.rs`,
  asked by a test on both sides. At rest it costs nothing.
  Vabrik's own colours, and "gradient off", have none of it.
- A list on the phone runs on as any Android list does: as fast as the finger was, faster with every flick, and a finger on it stops it and presses
  nothing (`android/src/flick.rs`; every list that goes up and down is drawn with `flick::list`).
- The sidebar holds New chat, Search, what waits and what is at work (only while there is something), Projects, Chats. All else is one
  press further: at its foot stand "More" (Research, Weaves, Schedules, Archived chats: what is opened to work with) and "Settings" (all that can be set). In a window narrower than 760 it is away and slides in over the page.
- Which models are at work, and since when, is at the top of the sidebar on every page. A chat that asks something, has a new reply
  or failed says so in its row until it was opened. The window's title and the taskbar say it too, and Windows shows a notice when
  Vabrik is not in front.
- A notice of the phone leads to the thing it is about, and goes away by itself when that is seen or answered anywhere.
- What the owner did on purpose is no error: after their own Stop the phone's chat says "You stopped this" in the small grey of a
  side note, not in red.
- A project's Permissions are one page (31 Dec 2026): what waits for a yes, how much the team may do alone, where its text may go, what needs no card any more,
  then what was changed for this project, and the rest behind "More options" (`src/ui/permitui.rs`).
- Two levels of tabs: Home, Work (Board, Changes, Timeline, Records), Files (Files, Weaves, Git), Team, Permissions, Settings. A new feature joins one of these; it does not get a tab
  of its own at the top. (Permissions got one because people look for it when something was refused.) The phone uses the same names for the same pages.
- What is only read now and then is a line on Records, and the brief with its rules and memory a line on the project's Settings. Such a page has the way back up above it (`homeui::above`).
- Changes shows the work, not the switches about it. How finished work goes in and what is checked before stand on the project's Settings (`src/ui/projset.rs`), and "Change" leads there.
- Team (`src/ui/teamui.rs`): one line for each role with its work and its model; a press opens it. Nothing has to be saved: a change is kept as soon as the hand is off the field, "Saved" and
  "Undo" stand beside "Add a role", and Undo brings back whose a role was as well. A role without a name waits until it has one.
- A choice of a few at the right end of a line reads from left to right (`theme::seg`).
- Nothing may push the page down under the pointer: messages float.
- The long explanation sits behind the small "i" or on hover. On the page there is one line.
- A menu shows only what applies: a model's effort levels are that model's, not a general list.
- It must work at the smallest window, 640 x 420, and in the phone app at 412 x 915.
- Every button, switch and icon has a name a screen reader can say.

## Settings (31 Dec 2026)

One Settings with ten pages, the same names in the same order in the window, on the phone and in `/settings`: Accounts, Models on this PC; Chats, Permissions,
About you, Voice, Look; Phone and PCs, Add-ons, Updates and help (`src/options.rs` `PAGES`, `src/ui/settingsui.rs`, `src/phoneset.rs` `set_root`).

- **One place for each option.** Where it is needed elsewhere too, a line there leads to it. What belongs to one project is in the project, what belongs to one
  chat is in the chat; the search says so.
- **What most people need stands on the page; the rest behind "More options"** at its end, a line that names what is in it. An option that somebody changed
  stands in sight, so nobody has to look for what they did. It moves only when the page is opened anew, never under the pointer.
- **"Show all options"** at the foot of the list opens every fold for good. It is no second mode: the pages, names and order are the same (the owner chose
  this over a normal and an expert view).
- **"Find a setting"** knows every option by its name and by other words people use for it. A new option needs a line in `OPTIONS`; a test asks for its place.
  What is found comes into sight and glows once.
- A page is a column 760 wide beside the list, 208. In a window without room for both, the list comes first and a page has an arrow back.
- A setting is one line: its name, under it what On and Off do, and the switch or choice at the right. No page has tabs of its own.
- A phone cannot switch on what only the owner at the PC may (websites, programs, a new pairing, a sign-in): it says where that is, instead of leaving it out.
- The window test opens the pages with every fold open; `QD_UITEST_FOLDED=1` shows them as they are at first.

## The message box and the chat (window)

- Under the text stand `+`, one pill with the model and how hard it thinks, the microphone, and one round button that sends or stops.
  Each opens one panel right above itself (`src/ui/pickui.rs`), and a press beside the panel closes it. A new setting for "how it
  answers" goes into the panel of the pill, a new way to give it something goes behind `+`. No second row of buttons.
- Where a new chat starts is a quiet word above the box. It never has to be answered.
- The top of a chat on the phone (`home.rs chat_name`, `chat_keys`):
  its name in quiet letters, under it its project, which a press opens; at the right one shape with two keys, the ring of the context and
  the dots. Behind the dots what the project has stands first, side by side: project, weaves, changes, board, team. While the PC is not
  there, that is said in place of the project.
- A chat's name begins with a large letter, unless its first word is a name of its own (`util.rs capital`).
- A model, an effort and permissions (Manual, Edits, Auto, Auto+; a button of its own beside the model; for somebody who does not write code only the words "Works by itself") belong to one chat (`src/chats.rs`; the phone uses the same functions). A new chat
  begins with the last choice. A message whose model is not loaded yet stands in the chat and says what it waits for.
- A message for a chat that is at work goes into its queue (`src/queue.rs`; `composer.rs queue_rows`, on the phone `compose.rs queue_rows`):
  one row each above the box, with one button in words ("Send now", "Stop and send", or "Send" when nothing works), a pencil and a cross.
  The button says what really happens: the model takes the message in at its next step; only with a file Gemini and Devin have to be stopped for it.
  With "Answer my messages at once" on, the row is there only until the model has the message, which mostly takes a second or two; then it stands in the chat, and the
  answer right below it. A command that went on meanwhile says so where it stands, and shows what it printed once it is done.
- A command, in a card or in an opened step, has the colours of its language (`code_block_in`, `ink.rs`); so has a file that was read.
- Where a model is signed out, "Sign in" stands beside the words that say so, on whatever page (`theme::notice`, `theme::sign_in`). It opens the
  maker's own program (`src/signin.rs`); when the owner comes back to the window, Vabrik looks again by itself.
- One button is the whole way in. Its word says what the press does (`theme::sign_words`): "Sign in"; "Get Claude and sign in"
  where the program is missing; "Getting Claude..." while it comes; "Try again" after a failure; "Get it from Google" for
  Gemini. One line under it (`theme::sign_line`) says from whom the program comes, how far it is, or why it did not come.
  When the program has come, its sign-in opens without another press. Signed in, the setup page offers "Start a chat".
- The start page has the picture of the owner's palette with the logo on it, the question, and what waits. In a low window there are fewer
  chats, then a lower picture, so that nothing is cut or has to be scrolled; the picture stays. Picture, card, chats and message box begin and end on the same two lines. Simpler means fewer presses and fewer
  words, never less colour.
- The search box at the top right is there only while it is used (Ctrl+F, or its small button in a chat), and goes with the page or chat
  that is left. "Search" at the left is always there.
- The owner's message is a bubble (on the palette's colours; `PAPER2`, the palette's paper, with Vabrik's own) as wide as its words, its pictures above the text as pictures. An answer has no box.
- What a model did between two answers is one quiet line in plain words (`steps::say`) that opens to everything. Errors, cards and
  whatever waits for the owner are never folded.
- An answer beside the work (only where the model itself could not hear the owner in time; `render_aside`; `steps::beside`, the same on every device) stands behind a line of its own, so that it is no part of what the
  model does. The owner's words over it are their bubble, as everywhere, and nothing stands under it. A message that waits, or that the model has, stands there and not here a second time: the
  answer only names it ("About your message ...").
- `/` in an empty box shows the commands above it (`slashui.rs`, on the phone `ask.rs`): name, what it takes, what it does; one line each. Everything a command does
  can also be reached with the mouse.
- The meter in the bar opens the panel at the right (`roomui.rs`): what fills the context, when room is made, "Compact now". A narrow window lays it over the chat.
- Several helpers of one role stand under one row with their count and how they stand (`groups` in `projui.rs`); what waits for the owner is said first.
- Text that is being written flows evenly, a whole word at a time (`Flow`, `so_far`, nothing else), and a word that stands somewhere does not hop to the next row. The page above it does not glide (the owner, 31 Dec 2026): it stands still while a line fills and moves up by that line, at once, when the next one begins (`android/src/follow.rs`, for the window and the phone). A new line and its room come in one picture: the list itself is one late, so that picture is laid out once more before it is shown. It does not go back for a little either: the room of a line that comes and goes, such as "Working", is kept. `nothing_trembles_while_an_answer_is_written` holds all of it with the timing of a real answer. The view follows the end only if it was
  at the end.

## The flame

A small orange flame (`FLAME`, `android/src/flame.rs`, the same drawing in both) stands in the bar of every page, on the PC and on the phone, for as long as max
mode is on, and is used for nothing else. A press opens the page with the way back. It does not move.

## Movement

Panels, folds and new messages come in within 150 ms (`pace` and `ease` in `theme.rs`), and not at all when Windows is told to stop
animations. Nothing moves for its own sake: no pulsing dot, no glow. Only the words of what is at work breathe, one place per chat.

## Sizes

- A one-line box is as wide as the longest thing it usually holds: `fit_field(ui, &mut text, "65535", "")`. Never a number of pixels.
- The mouse pointer is a hand over everything that can be pressed (`src/ui/pointer.rs` decides it for all of them, so no button has to). What only catches clicks,
  such as the ground of a panel over the page, is marked with `pointer::ground` and keeps the arrow. The page tests go over every button and look.
- A name that is cut ends in "…" and shows whole under the pointer (`one_line` with a hover text).
- The window test walks every page at three sizes and with larger letters, and fails when a text is wider than its box, runs out of its
  place or lies on another (`src/ui/cleantest.rs`). A new page belongs in its list.
- Gaps and corners are `HAIR` 2, `TIGHT` 4, `GAP` 8, `PAD` 12, `WIDE` 16, `APART` 24 and `SMALL` 8, `BOX` 14, `ROUND` half the height,
  `SHEET` 28, all in `theme.rs`. A test (`src/ui/eventest.rs`) finds a bare number anywhere else in `src/ui`; an exception has a comment
  `// uneven:` that says why.
- Icons of a column stand in the middle of its first `WORDS` (32) points, the words after them begin there (`row_icon`).

## Words

- Plain, short sentences, spoken to not "Pending user action".
- Say what happened, why, and what can be done now. A failed step gives its reason and a way on (Try again, Undo).
- **Helper texts**. Their two examples: "Zoom UI in and out" and
  "Cycle through permission modes (manual/edit/auto/auto+)". So a shortcut, a command, a tooltip or the line under a setting
  - begins with what it does: Start, Show, Open, Choose, Set, Run, Save, Edit;
  - uses the usual name of the thing: permission mode, context, queue, tokens, subagents, commit, archive; not a picture of it ("how much this chat asks", "put away");
  - gives the choices in brackets when there are a few, and an example when one says more than a sentence;
  - says who does it: "the model", "Vabrik", "your message"; never an "it" or a "this" whose owner has to be guessed ("Goes when this is done");
  - for a switch says what On does and what Off does.
- Name things by what the owner sees: a PC by its name, a model by its label, never a port, an id or a flag.
- No blame, no exclamation marks, no "simply".

## Colour

Simpler means fewer presses and fewer words, never less colour. What gives Vabrik its face stays in every change of the look:

- the palette's picture with its texture and the logo on it, on the start page above "What are we working on?", in the window and on
  the phone. With little room (a card waits, the keyboard, a low window) it gets flatter; it does not go away;
- the palette behind the sidebar and behind the phone's menu, and the logo in the palette's colours;
- the logo is cloth on a loom (`src/ui/logo.rs`: one description for the window, the phone, the phone's launcher and the program's own
  icon in `build.rs`): seven faint threads, and a dark piece in each makes the V. On a light look the tile has the two colours and
  the V is ink; on a dark look the tile is dark and the threads have the colours. Below 40 points: five thick threads, no cloth. The
  taskbar's picture and the program's icon are always the light one;
- the logo's show: on the start page, once after
  the start and again when the logo is pressed, the V is laid dot by dot and each dot drops to its length with a small bounce. Two
  seconds, then nothing is drawn any more. With animations off in Windows or on the phone it stands still from the start;
- the phone wears the look the PC has (`src/ui/palette.rs` is one file for both).

## Less (owner, 25 Dec 2026: a list of common faults in pages made by models, "take what you can")

After a page is done: look at its picture, then take something more away.

- Delete every text one can act without. An explaining line below a label goes into the tooltip, or goes.
- One word for one thing on every page. Each fact once per page. A box has one label. A button names what it does: "Create project".
- No slogans, no small line above a heading, no words in capitals only, no "01 02", no words joined by a dot or a bar.
- No count, time or bar nobody acts on. The fewest borders, never one inside another, no coloured line at the edge as decoration.
- A dot or a badge only for what one should notice: it waits, works, failed or is new. Never for the normal case.
- Beyond the palette's own picture and the logo ("Colour", above): no glow, no gradient, no pulsing dot, no icon as decoration. What is at work says so in words, and only those words move.
- What does not apply is not there. A page that has nothing shows a button only if the owner can fill it from there.
- What belongs together stands close; a control stands next to what it changes; one thing dominates a page.
- Nothing shifts on hover, choice or loading, and the weight of letters never changes on choice.
- The whole row is the button. A long list shows its first few and "Show more". No sheet over a sheet.
- Machine letters only for code, commands and paths.

What somebody needs for a decision about safety stays, and no function is dropped: it moves behind `+`, the model button or "...".

## Even (owner, 25 Dec 2026: a clip of a designer cleaning up a page made by a model)

What makes a page look made by a model is unevenness, not a lack of decoration. Clean up in this order:

1. **Gaps** come from one row of sizes: 4, 8, 12, 16, 24 (2 only between a label and its second line). The same kind of gap has the same
   size everywhere: between boxes, between a heading and what it heads, from the edge to the content.
2. **Corners** come from three sizes: 8 for something small inside a box, 14 for a box, half the height for a button or a pill. The sheet
   and the message box have 28. What lies inside a rounded box has a smaller corner than the box.
3. **One surface.** Parts of a page are told apart by space or one thin line, not by grey ground, white cards and shadows together.
   Several small boxes that belong together become one strip with thin lines.
4. **Left edges meet.** Heading, icon, button and row of one column start on one line; the words after the icons on a second. No third.
5. **Boxes in one row are equally high,** and the same thing (a number, a state, an icon) is in the same place in each.
6. **A chart or a number answers a question the owner has.** Otherwise it goes, however good it looks.

The values stand in `theme.rs` and are used by name, so that a page cannot invent its own.

## The voice

The app speaks like a calm person, not like a machine. The owner picks the voice from a list and hears each one before choosing:
first the voices they had made, then the ready-made ones, the robot last. Without a choice the app takes the best one the PC can
run. A voice is never a copy of a real person.

## Before calling a page finished

Look at its picture from the window test (see the `verify` skill), and show the owner before and after when the look changed.
