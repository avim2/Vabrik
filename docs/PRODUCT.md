# Vabrik: what it is and what it is for

One window on the owner's PC for working with AI agents: the experience of the Claude desktop app, with any local model
folded in beside the cloud ones. The owner is one person with several PCs and a phone, not a company or a team.

## What it must do well

1. **Many models, one project.** The owner picks a model per role: a strong one as architect at the helm, others as coder,
   reader, judge. Local models (llama.cpp), Claude, Gemini, Codex and Devin work side by side.
2. **Agents that can be left alone.** Work goes on for hours, survives a closed window or a sleeping PC, and says clearly
   what is done, what failed and what waits for the owner.
3. **The owner stays in charge.** They see what every agent did and what was sent to a cloud, and they decide what is
   applied. Pushing is their button, or, for a project where they switched it on, automatic pull requests; merging is always theirs.
   Which models run and which one asks something is in sight on every page, and outside the window.
4. **Any PC.** The setup looks at the PC, suggests an engine and models that fit, measures them and keeps what is fastest
   there. Nothing may assume this PC's card, folders or names.
   A small model comes along in the setup file and runs on the processor, so there is an answer before anything was downloaded.
5. **Answers with their proof.** The Research page is a private search engine: a small model on this PC searches, reads and
   answers in a few sentences, each with the words it stands on. With files from Kiwix it works without internet.
   The other local models look things up the same way while they work: in the manuals on this PC, and, if the owner allows it, on the web.
6. **Send it a file.** Pictures, PDFs, Office files, text, sound and video go along with a message: dropped, pasted or picked. Each
   model gets what it can take, within its maker's limits; the rest is turned into text or still pictures on this PC, and the message box says so.
   Any model can also work on the files in its folder with Vabrik's own tools (`src/toolbox`), each offered only where it fits: open a PDF, an
   Office file, an e-book or a mail page by page; look closer at a part of a picture; ask a table a question with exact sums; make subtitles;
   find where a name in the code is defined and used. A local model can also search the text of all files and is given the one function it needs,
   not the whole file (`extensions/search.ts`). A page a model built is looked at in a real browser, at the width of a PC and of a phone, and it is told what a
   visitor would trip over: cut off, covered, too pale, too small, missing, broken (`check_page`). A model that is asked for a
   Word document, an Excel table, slides or a PDF writes only the words, and the file is made from them (`make_file`): with real headings, lists, tables and charts, and in
   Excel with formulas that are checked and worked out before the file is there. Where the owner switches **Project memory** on (a switch on the project's Memory page, off at first
   because it uses more tokens), they write down what they found out and can prove (`remember`); the next role is told
   the best of it, and the owner sees, corrects and deletes it on that page.
   It can have a sound measured, as often as it wants (the tool `listen`): loudness, events, frequencies, pitch, beat, a picture of
   it, two sounds side by side, and, with a small model the owner can add in the Voice window, what kinds of sound are in it. What a model works out
   and can back up it writes down, by itself; from then on every model is told when something sounds like it, and how sure that is (`src/learned.rs`).
7. **From anywhere.** Phones and other PCs control the same desk; the PC holds the only copy, so there is nothing to merge.
   So does a terminal (`cli/`, `src/termdesk.rs`). `vabrik` there is the whole of it: the chat is home, and the team, the board, finished work,
   what waits for the owner, the times and the settings are pages beside it. It is a view of the running Vabrik, never a second one: what begins there
   is in the window and on the phone too, and goes on when the terminal is closed. `vabrik ask "..."` asks one question and gives back the answer alone,
   for scripts; `vabrik cards`, `yes`, `no`, `team` and `board` do one thing each. With or without the window open. It is switched on in Setup.
8. **Simple enough to need no explanation.** A new chat is one sentence and Enter. How it answers is in one button under the text, what
   can go along behind `+`, everything needed less often one press behind "More". What a model did is one line until it is opened.
   Who wants more is shown around: a tutorial in the window itself (`src/ui/tour.rs`; what it shows and says is in `src/ui/toursteps.rs`) lights up one thing
   after another on every page, and sets up a practice project whose team is played by a practice model (`src/practice.rs`): prepared answers, no cost, nothing
   leaves the PC. A new page needs a step there (a test), a new function a line in its `NEWS`, which is shown once after the update.
   Every version begins with its own part of `CHANGELOG.md` (a unit test compares it with the version in `Cargo.toml`).

## Decisions already made (do not reopen without the owner)

- The name is Vabrik, on the screen, in the code and in the files; "Open Desk" is only where an older copy must be understood
- Rust with egui, no web page as the app; the phone app too
- Each chat has its own model and effort, chosen in the message box and changeable in the middle; a chat needs no project. A project's architect is only where its new chats begin
- A project's model builds and tries what it wrote: it may run commands, each asked first, and it is told what the PC can build with
- The start page keeps the picture of the owner's palette, however few words it has
- The window takes little of the graphics card: drawn through DirectX 12, since Vulkan kept 15 MB for every new size of the window, with memory in small blocks (`lean` in `src/ui/again.rs`), at most 12 MB of pictures that are out of sight (`SPARE` in `look.rs`). When the card is full all the same, the window opens again by itself with its chat (`again.rs`)
- What is not used takes no room. The speech programs for the graphics card are packed in the program (`src/voice/speech-pack.hpp`: 53 MB become 6); what understands speech and the small voice come into memory when somebody speaks or an answer is read, and leave after 15 minutes without either (`src/voice/engine.rs`; hands-free keeps the first); Git's files that are the same under several names come once (`names_again` in `src/install.rs`); AMD's libraries go only onto a PC with an RX 7000 card (`for_amd`)
- Cloud models through the makers' own programs and the owner's sign-ins, not API keys
- A paid service can be added with a key of one's own (`src/service.rs`): DeepSeek first in the list, OpenRouter and others, or any address that takes requests in OpenAI's or Anthropic's form. Prices are shown before there is a key, there is always a limit for the month, and it is never suggested or used by itself. DeepSeek stands with the accounts on the Setup page and in the model menu, where a press leads to its key; the others are behind "Add a service"
- A chat's model can have subagents on any other model, chosen per chat in the model menu or with `/subagents` (`src/subagents.rs`); no project and no roles are needed. It hands out briefs, up to four of a company's model work at once, and their reports come back to it
- One small model is packed with the setup file: LFM3 1.7B, with llama.cpp for the processor. It comes once; who takes it away does not get it back with an update. Any other model goes before it
- The setup has a button for the folder, beside its path. An empty folder is taken as it is; in one that is in use Vabrik gets a folder of its own
- Who has Vabrik already needs only a small file (`Vabrik-update.exe`, 57 MB in place of 1.65 GB): it renews the program and nothing else, and says so where the copy is too old for it
- Vabrik renews itself from its releases on GitHub (`src/renew.rs`): it looks once a day, fetches the small file, and puts it in at the next start or with "Restart now". A version that does not start is taken back
- What is new comes up once after an update, by itself and before the tutorial says anything (`src/whatsnew.rs`, `src/ui/newsui.rs`). It is `CHANGELOG.md`, built in; it stays under Updates, behind `/news`, and on the phone's and the terminal's Updates page
- A PC without the makers' programs gets them through the same "Sign in" button; the setup page offers Claude, Gemini and Codex as an option, never as a must
- A phone can do what the window can with chats, a team, finished work, the board, plans and research, each through the window's own function and its checks, and it has the settings: colours, models and model mode, updates, voice, research, what models may do, and a project's own. Sign-ins, keys, pairing, boundaries and every file that no chat handed over stay on the PC
- Every device wears one palette; it is chosen on any of them
- A file that a model made for the owner is a card under its answer: opened on the PC, and saved, opened or shared on the phone (an app file: shown in its folder, to install it from there). The same for the files of a message
- How much a chat asks is chosen beside its model, on the PC and on the phone. Manual asks for everything and is where every chat starts. Edits lets it change files in its folder. Auto does the everyday work there, git, packages and downloads included, and asks before it sends or publishes something, deletes work, touches other folders or changes Windows; the card says why. Auto+ never asks, also not for git in a project, and takes two presses (SECURITY.md, rule 5)
- A message can be sent while a model works. It stands above the box and goes when the model is done, the first one first. It can go at once, come back into the box, or be taken away, on the PC and on the phone. Stop leaves it there. A message is never accepted and then out of sight
- The phone app and Vabrik fit each other. When the app is older, its first page says so and the PC hands it the right one; when Vabrik is older, the app says that. My PCs shows which version a phone has
- A line of work says what a command does, in five words or fewer: "Installed the packages", not "Ran a command". The model says it with the command; without that it is worked out from the command (`doing.rs`). The command itself is one press away and stands on every card
- A change to Vabrik's own files is the owner's to allow. Its card says that Vabrik may become unstable and that the next update undoes it; after an update the page says what has to be made again and where the copies are
- Devin works here like Claude, Gemini and Codex (`src/devin.rs`): through its own program, on the sign-in the owner made there, with Vabrik's tools and cards in place of its own. The menus hold its maker's models; any other of the account is ticked on the Setup page, with what it costs the plan in Devin's own words
- In a terminal Vabrik is a full program of its own, as good to use as the makers' own ones, and its manager's side is there as pages, one Tab away from the chat
- What a model declines can go to the next model of a list the owner made. Off at first; always in sight who declined and who took it over (SECURITY.md, rule 3)
- A paid service's list of models is shown whole. Vabrik's own search for new models leaves builds out that are made to refuse nothing, and says so
- Every chat can show a page (a report, a chart, a small tool), with or without a project; a card in the chat opens it, on the PC and on the phone
- A spoken yes or no can answer a card, at the PC and on the phone, once the owner switched that on (SECURITY.md, rule 14)
- The owner can speak to a chat on the phone and hear its answer there. The PC writes down what was said and makes the voice; the words go into the box or straight out. An answer is read when its question was spoken, or at a tap
- Model mode is a switch in the list of models, on the PC and on the phone. It says what it would stop first
- No Vabrik account; settings move in one readable file. no server to run or trust
- The owner's own small relay for use away from home
- Engines are exchangeable, per model
- One general chain; a new kind of task becomes a mode of it. many special chains cannot be kept working
- Updates of engines, command line tools and models are found, tested against what is in use, and can be undone. asked for by the owner
- Any open model can be added by its link, as a file, or from the models folder (`updates/own.py`, `src/ui/ownui.rs`): Vabrik says how each of its files would run, tunes it and checks its answers. Models that make pictures are among them (next line); one that makes videos, sound or 3D shapes is named for what it is and not fetched, because no engine here runs it
- Models that make pictures (`updates/pictures.py`, `src/pictures.rs`, `extensions/pictures-rpc.mjs`): Z-Image, FLUX.1, FLUX.2 klein and Stable Diffusion, on an engine of their own. One is chosen like any other model, in chats without a project; the words are the message, the picture stands in the chat on the PC and the phone, "the same, but tall" changes the last one; "make it 4k", or "in 4k" at the end of the words, makes it larger with SeedVR2 on the same server, where its two files are in `models\picture-parts\seedvr2` (the updater does not fetch them yet). What it needs beside its file is fetched with it, and a trial picture is made before it is in the list
- Chats from other programs come along (`src/bring.rs`, `extensions/bring.mjs`, `src/ui/bringui.rs`): what Claude Code, Codex, OpenCode and Pi keep on this PC is found by a press, stands by folder, ticked already, and is copied; any model goes on with it. A chat of a project's folder stands in that project, those older than a month go into the archive, and one that went on over there since can be brought again
- Research runs on a tiny local model of its own, apart from the coding models
- Local models look things up in the offline library first; a question to the web goes through a separate research chat, off until the owner switches it on
- Search starts with free services that need no account; a Brave key can be added, or the owner's AI subscription switched on to find the pages: Claude, Gemini or Codex, on the owner's sign-in. Google is not offered: it does not let programs read its results, and its own service for them is closed to new customers
- Files go along as they do in the Claude app, and each model's limits are known to the message box
- A local model's picture part (the small file that lets it see pictures) is fetched by the updater, tested on this PC and put to use: with a new model, and for the models already here
- Two kinds of voice: a small one that comes with the app and needs no graphics card, and a natural one that is suggested where the PC can run it. The robot voice stays in the list and is no longer the default
- PCs go by their system name until the owner names them. asked for by the owner
- What was going to be said about a card is not said once the card is answered
- The context meter opens a panel that shows how it is used, with a level at which room is made
- One chat can be held to fewer tokens than its model can take: in the context panel, on the phone, or with `/context 300k`. Never more than the model holds: for a local one that is what its setup on this PC allows (`context_cap`)
- How full the owner's subscriptions are, and when they start again, stands in the model menu, on the setup page, on the phone and behind /usage. A chat says it once at 75% and once at 90% (`src/plans.rs`). The makers' own programs tell it; no model is asked
- What a search found has the colours of the files it was found in, on the PC and on the phone
- Commands with /
- A model at work can be asked something, and answers without stopping
- Download progress is in sight on a running step
- Ctrl and the wheel, Ctrl and + or - change the size; the wheel held down scrolls. asked for by the owner
- A role keeps one conversation in each of the architect's chats: its next task has its earlier ones, and what it answered, in front of it (`src/keeps.rs`). Whoever judges the work of others starts fresh: a role whose name says so, every review, the hidden checks. A switch at each role changes it, and the architect can ask for an empty head (`fresh`)
- After five cards allowed by hand in a chat, a card offers to ask less there (Auto); it never does so by itself
- Several helpers of one role stand under one row
- Choosing a natural voice says what it takes from the models; it is suggested only for cards with room for both
- Max mode: a restart with almost nothing beside Vabrik, and one press back; a flame shows that it is on

## How to judge a change

- **Never drop a function** when changing a layout. The owner said so about the redesign, and it holds for every change.
- **Measured, not promised.** A model, engine or option replaces another only after it was tested on the PC in question and
  did as well or better. Show the numbers, the bad ones too.
- **A limit the owner did not ask for is a bug.** Make it a setting on the Policies page or leave it out. The few fixed
  limits are listed in [SECURITY.md](SECURITY.md).
- **Undo** for everything the app changes by itself.
- Suggesting is fine; switching a model, a rule or a boundary silently is not.


