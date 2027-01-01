# Vabrik's own tools for models: how right they are

What was measured, and against what. Do not claim more than this table: a language that was only tried on samples written for the
test is not proven on real code.

## code_map (`src/toolbox/code.rs`), 25 Dec 2026

It finds definitions with a reader of its own. "Found" counts what it found of what the other column says is there; "wrong" what it
named that is not there.

| Language | Checked against | Definitions | Found | Wrong |
|---|---|---|---|---|
| Rust, this repo | the parser `syn` | 5,087 | 5,087 | 0 (2 statics inside a macro, which `syn` does not read) |
| Rust, 18,827 files of other people | the parser `syn` | 2,232,305 | 2,232,264 | not counted: 201,099 more, looked at in samples nearly all real ones inside macros |
| Python, this repo | Python's own `ast` | 757 | 757 | 0 |
| Python, its 2,775 library files | Python's own `ast` | 122,706 | 122,705 | 0 |
| JavaScript and TypeScript, this repo | the parser `acorn`, which leaves out interfaces and types | 696 | 696 | 0 |
| JavaScript, 1,136 files of packages | the parser `acorn` | 18,872 | 18,840 | 88, most of them real ones that the count leaves out |
| C and C++, 686 files | only a rough search for functions and types at a line's beginning | 6,758 | 6,749 | not checked |
| TypeScript's interfaces and types, C#, Java, Kotlin, Go, PHP, Ruby, Lua, GDScript, SQL, CSS, pages | **only samples written for the test** (`src/toolbox/code/samples`) | all | all | 0 |

It goes by names, not by types, and says so when several things have one name. Fields, values of an enum and variables inside a function
are not counted as definitions. 2.8 million randomly damaged files: no crash, none took longer than 25 ms.
What it saves, on this repo: the outline of a file is 10 to 17 times shorter than the file (5 files). An answer about a name has a tenth to
four fifths of the letters of the bare lines that hold the name, and at most a twentieth of the files they stand in (7 names).

## open_document and look_closer (`src/toolbox/docs.rs`, `papers.rs`, `layout.rs`, `look.rs`)

A model believes the number it is given, so a wrong one counts like a crash. A review of 25 Dec 2026 found 25 ways to get one; each is
a test now. What is read, and what is not:

| File | Read | Not read, or only told |
|---|---|---|
| Word | text by pages where Word left its marks, tables with empty and wide cells in their columns, notes, remarks, the words of diagrams (SmartArt), formulas on one line, raised digits as `10^6` | what was deleted or moved away (left out); hidden words (marked); pictures and charts (counted); the numbers Word sets by itself, as in "2.3" before a clause (told) |
| Excel | what the cells show: dates, times, durations as `38:30`, percent; formulas only by their last result, or as `=SUM(...)` when there is none | number formats of money and thousands (the plain number stands there); comments, pictures, charts (told); hidden rows, columns and sheets (read and told); .xlsb |
| PowerPoint | slides in their order, speaker's notes, tables, the words of diagrams (SmartArt); hidden slides are told | pictures and charts (counted) |
| OpenDocument | the same as the three above | as above |
| PDF | its text laid out in lines, two and three columns one after the other, Hebrew and Arabic in reading order; a page that is a picture by text recognition | raised digits: they stand like all others beside the number before them (told each time); a table of long texts whose cells run over several lines can be taken for two columns |
| Picture | its words by Windows' text recognition | of several pictures in one file (TIFF, GIF) only the first (told) |
| RTF, saved mail, e-book, page | text, tables, notes; the alphabets of the West, Eastern Europe, Russia, Greece, Turkey, Israel, the Arab world, China, Japan, Korea | the files that came with a mail (named); a book locked by a shop; Outlook's .msg, Office before 2007 |

Not tried: files of real length from many different programs. The samples are written for the tests, most as the program itself writes them.
1,500 PDFs and pictures with random damage: none broke the reading process, none took longer than its time.

What the process of its own costs (`src/toolbox/apart.rs`, optimised build): a new one 15 to 18 ms, closed room included, one that waits for the next file 0.4 ms,
for a letter of 3,000 letters that takes 0.3 ms to read. It waits 3 s for the next file, so a folder of documents needs one start.

## ask_table (`src/toolbox/table.py`)

The sums are exact; what goes wrong is which rows are in them. So whatever makes a sum doubtful stands beside the number, not only in the overview, and what does
not fit there is said to be missing. Known answers for all of this are in `test/table_test.py`; files of real life were not tried.

| In the file | What happens |
|---|---|
| a line that adds up the ones above (Total, Summe, All regions), or holds their average, maximum, minimum, median or number | left out and told; if it does not add up it stays, and is told with the condition that leaves it out |
| a first or last line under any other name that is as much as all others together (Germany) | stays and is told |
| two tables below each other, an empty line between them | two tables, told. Without an empty line, or side by side: not taken apart |
| names in two rows (2023 over Q1 and Q2) | read; what stands above a name is told. Three rows of names: not read rightly |
| fewer names than cells in every line (1,50 without quotes in a file with commas) | the names are not used, and it is told; the parts are not put together |
| rows hidden in Excel, by a filter or by hand | in the sum and told; the column `hidden_in_excel` leaves them out |

A line called Max or Min may be a person: it is left out only where other such lines stand beside it, or more than one column says so.

## remember (`src/toolbox/known.rs`)

Off until the owner switches it on ("Project memory" on the project's Memory page). Measured on 25 Dec 2026 with Qwen (the card `ista-131k`), three pairs of questions about
one made-up file each, three times with it and three times without: 9 of 9 right both times, but 90,000 tokens against 52,000 and 28 s against 11 s. While it is off nothing of it is paid for: no words at the start of a chat, no tool in the list, no search.

The program looks at the proof, it does not understand it: the line stands there, the numbers are the same, there is a word in common (not asked of the user's own words: they may be in another language than the note), one does
not say the opposite of the other. 42 pairs of fact and line as models might word them are in the test `do_fact_and_proof_agree`. A false
fact that keeps to all of that gets through (`port = 8123` in a file that nothing uses). A true one that is worded too freely is kept as a guess.

What is told unasked rests on code, settings, a command that works here, or the user's words; the rest is only found. In this repo and in 400 files of Python's own
library (247,000 lines without the comments) the lines that are taken for words alone are strings, texts of help and here-documents; of real code only a few
were among them in the samples looked at (`for never in [...]`). Left out with intent: a script's or a program's own output, `git log`, `git show`, a table, a page;
and every command with a flag that is not on its list, or beside one that shows a file (`git status; cat a.toml` proves nothing of git). What such a
command showed is kept and found, only not told unasked.

What changes: "no longer 40117, from today on 52630" proves the new number, not the old one. That works for numbers and days of the week only; with a
condition in the sentence (if, unless, until) or a "not" that comes after the fact it stays a guess. A fact that differs from a proven one only in such a
value is not written down at once: the model is told of the other one and says whether it takes its place or both hold.

## find_passages (`src/toolbox/find.rs`), 25 Dec 2026

By words and their forms, not by meaning. Measured on this repo (285 files): how often the file that is meant stands first, among the first three, or
anywhere in the answer of at most 6,000 letters.

| Questions | First | First three | At all |
|---|---|---|---|
| 200 of four words out of one comment, mixed up (used to choose the numbers in the ranking) | 158 | 188 | 195 |
| 200 more of the same kind, not used for that | 156 | 185 | 192 |
| 200 of three words out of one comment (used) | 112 | 154 | 181 |
| 24 written by hand, in other words here and there (used) | 13 | 18 | 20 |

A made-up folder of 5,000 texts, 65 MB: the first answer took 1.6 s in an optimised build, the next ones about 0.3 s, with 108 MB kept in memory. Documents
(PDF, Word) take longer the first time: after 30 s it answers with what it has and says how many it did not look at yet.
Not measured: earlier chats of real length, languages other than English.

## scout (`src/toolbox/scout.rs`), 30 Dec 2026

A model on this PC looks through a folder for a company's model and names the lines that answer its question. It first gets the list of all files, each with what
it is for and the names in it, and says which ones to look into; then it reads those (whole when they are small, else the parts that fit) and names places. When
that brings nothing, it looks once more in other files. Vabrik takes the lines out of the files itself, so what comes back is what stands there. Not found is said as such.

Measured with Qwen4-35B-A3B on a desktop card, with questions in other words than the files use, on this repo (22 questions) and on the source of egui (10). "Found": the
place we knew beforehand is among what came back.

| Way | Found | What the asking model reads |
|---|---|---|
| the words of the question alone choose what the scout reads (first 16 questions) | 10 of 16 | about 2,300 tokens |
| the list of files first (the same 16, a first version written in Python) | 15 of 16 | about 2,300 tokens |
| the same in Vabrik, with the second look (all 32, half of them never used before) | 26 of 32 | about 1,700 tokens |

Whole questions, answered by a company's model with and without it: eleven questions about the source of egui (144 files) with 63 facts that a right answer holds,
one answer each, 30 Dec 2026. Where the scout was asked, the input was a fifth smaller and the answer took about twice as long.

| Model | Facts right without / with | Input tokens (also those from the cache) | Output tokens | Seconds for all eleven | Asked the scout in |
|---|---|---|---|---|---|
| Sonnet 5.6 | 62 / 63 | 1,515,869 / 1,227,373 | 31,327 / 25,710 | 270 / 434 | 8 |
| Opus 5.6 | 61 / 63 | 1,073,010 / 975,710 | 20,336 / 18,635 | 240 / 275 | 2 |

So it does no harm to the answers, but a person waits longer for a small saving: **it is off until the owner switches it on** (Permissions, "Tools for every model"),
for whoever wants their plan to last longer.

The scout looks through about 126,000 tokens for a question and takes about half a minute. In two of the six misses it named another place that answers as well. So it is
offered as the first one to ask, not as the last word: its text says that it can miss a place. It takes a model that is loaded and has nothing to do, or loads one when the
graphics card is free and lets it go after five minutes; it never waits for one or takes its place.
Not measured: smaller models, folders of thousands of files, documents (it reads text files only), whole pieces of work instead of questions.

## subagents (`src/subagents.rs`), 27 Dec 2026

Offered only while the owner has chosen a model for them in this chat, and run by the chat itself, not on a thread of the toolbox. One call has up to 12 briefs. Four of a
company's model are at work at once, or one of this PC: a second start of the same local model would need its memory twice. When both models are on this PC and do not fit together
they take turns: the chat's model gives the card up while it waits, as an architect does for its team. A report longer than 12,000 characters is cut for the chat's model and
stands whole on the subagent's own page.

In a chat without a project they work in its folder itself, those that may change files one after the other. In a project they work like a role: in a copy, and the owner applies it.

A role's workers have the tool when the owner chose a model for it on the Team page (29 Dec 2026). Their subagents work in the worker's own copy, writers one after the other. Two models
of this PC cannot be a worker and its subagent: the worker keeps the graphics card while it waits.

## ask_owner (`src/question.rs`), 28 Dec 2026

A question with answers to tap. It is the only tool that waits for the owner, so it is never answered by a mode and never runs out by itself. Its
description tells a model to ask for what changes its work and cannot be found out, one question at a time, its own pick first, and never for leave
to go on. Claude's, Codex's and Devin's own question tools stay switched off: they would draw nothing here.

## note_user (`src/toolbox/mind.rs`), 28 Dec 2026

Keeps one thing about the owner for every later chat. Offered only in a chat the owner speaks in, while "Models may add to it" is on and the chat is not
ticked as "Don't remember". It needs the words of the owner in this chat that say so, copied: they are compared with what was really written, and the note
has to agree with them. The line must begin with "The user". What is told in a chat is at most 2,400 letters, those of use last first.

With `area` (30 Dec 2026) it is a taste: what the owner liked or did not like in what was made for them (`src/toolbox/taste.rs`). The line may then use other words than
theirs ("too cramped": likes roomy pages), but not say the opposite. The same taste said again is one more sign for the same line, said otherwise it takes its place. A chat
is told only the lines that fit what is asked: at most 6, 600 letters, chosen with its first message and added to when something of another kind comes up.
While the owner has their taste switched off, the tool has no `area` and does not speak of it, and a note that is a taste is turned down.

## project_rule (`src/toolbox/ruled.rs`), 28 Dec 2026

Keeps a rule the owner says in passing ("never use moment.js again") for every role of a project. Offered only in a project's chat the owner speaks in. Unlike `remember`,
which takes facts and refuses orders, it takes an order, and so only one made of the owner's own words: the sentence is looked up in the chat, and a telling word
that does not stand in it is refused. At most 60 rules of 240 letters; the owner sees each one in the chat with Undo.

## check_page (`src/toolbox/page.rs`, `page/look.js`), 25 Dec 2026

(31 Dec 2026: it failed in all 30 calls of a day in the owner's own Vabrik and in none of 459 trial calls. Windows had put `__COMPAT_LAYER=DetectorsAppHealth`
into Vabrik's environment, which it does to programs it watches for troubles; Edge and Chrome start themselves anew when they see it, and the pipes are gone. Vabrik takes the variable
out at its own start (`main.rs`), for everything it starts. Look at the environment of the real program before blaming a page.)

A page is opened in the browser of the PC without a window, at 1280 and 390 px, and a script of ours says what a visitor would trip over. Tried with

| What | Result |
|---|---|
| 24 made-up pages (`page/samples.txt`), each with one known fault or with none, at both widths, in Edge (21 of them also in Chrome) | 48 of 48 as they should be |
| three real pages of ours (a sketch of a window, a small web app, the tour with 744 texts) | the faults it told were looked up in the picture: real ones, such as a button over a text and a row that is wider than a phone; no false one was left |

The rules were tuned on these same pages, so the numbers say that it does what it is meant to, not how often it is right on pages of others. What it cost: about
0.5 s until the browser answers, 2 to 3 s for both widths; the script itself 5 to 20 ms, 80 ms on the page with 744 texts.
On a page with more than 700 texts only the first 700 are looked at for colours and covers, and more than 1,500 are not looked at; the answer says so.
What it does not judge: whether a page looks good, letters over pictures and gradients, what only shows while the mouse is over it, films.
Not measured yet: how much better the pages get that a model builds with it.

Since 30 Dec it can also do what a visitor does before it looks again (`page/steps.rs`), in one line: `Start; type Your name = Ada; key Enter; hold Right 800;
wait 2; at 200,300`. Fields are found by their label, what stands in them while empty, or their name; choices by their words; keys are real keys that repeat when held.
After each step it says whether the page changed (a drawing is compared by what is seen), which faults are new and which words are new, so a form or a small game
answers in words. At most 12 steps, 5 s for one and 12 s for all. A thing that moves by itself always counts as changed. No mouse that is dragged, no upload.

## make_file (`src/toolbox/make.rs`, `make/`), 25 Dec 2026

Word, Excel, PowerPoint and PDF files from Markdown, written here without another program. Tried with

| What | Result |
|---|---|
| a letter with everything in it once (headings, nested lists, tables, code, a picture, letters of other scripts), opened in Word 16 | opens without a word of complaint; headings, 4 lists with their numbers, table, links and picture are what they should be |
| two sheets with 29 formulas, opened in Excel 16 and worked out by it | opens without a complaint; the 25 that are worked out here as well have the same results |
| 111 more formulas chosen to go wrong (0.1+0.2=0.3, 0.1+0.2-0.3, conditions with percent, days and empty cells, roundings, mistakes in cells), worked out here and by Excel 16 | 109 the same; the other 2 are left to Excel, because the answer depends on its language |
| 26,000 formulas put together at random over cells with numbers, words, days, shares and nothing (`D:\Vabrik\lab\make\fuzzf.py`), worked out here and by Excel 16 | about 20,000 are worked out here, the rest is left to Excel; 13 differed, for four reasons, each corrected; none differs since |
| 9,000 texts put together at random (`fuzz.py`) as Word, Excel, PowerPoint and page | no crash, every file whole, and no word of the text gone but what Markdown hides (notes, the name of a code's language) |
| every function that is let in (334), each with its least and its most values, in Excel 16 | the file is whole; Excel 2021 knows all but TEXTBEFORE and TEXTAFTER, which came later (the answer says that older ones do not know them) |
| 17 slides of every kind, opened in PowerPoint 16 | opens without a complaint; nothing goes over the edge of a slide |
| 6 charts (bars, lying bars, lines with a gap, two pies, one with a value below zero) in Word, Excel and PowerPoint 16, and printed | each is a chart of that program with its numbers behind it, none is only a picture; the printed ones look alike |
| the same files read by `open_document` and `ask_table` | every word is there |

These are samples of our own. LibreOffice, Google Docs and older versions of Office were not tried. A formula with another function, with a sheet that is not in the file, or with a range where one value belongs
stays text, and the answer says why. Limits: 200 sheets, 16,384 columns, 1,000,000 cells; 200,000 cells on pages; 500 slides; 300 pictures. What it does not do: change a file that is there, headers and
footers in Word, notes to slides, a design of the owner's own. Not measured yet: how well models use it.
