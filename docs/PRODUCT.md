# Vabrik: what it is and what it is for

One window on the owner's PC for working with AI agents: the experience of the Claude desktop app, with any local model
folded in beside the cloud ones. The owner is one person with several PCs and a phone, not a company or a team.

## What it must do well

1. **Many models, one project.** The owner picks a model per role: a strong one as architect at the helm, others as coder,
   reader, judge. Local models (llama.cpp), Claude, Gemini, Codex and Devin work side by side.
2. **Agents that can be left alone.** Work goes on for hours, survives a closed window or a sleeping PC, and says clearly
   what is done, what failed and what waits for the owner.
3. **The owner stays in charge.** They see what every agent did and what was sent to a cloud, and they decide what is
   applied. Pushing is their button, or, for a project where they switched it on, automatic pull requests, which
   the team also repairs and Vabrik merges, as far as they allowed (four steps, from "Wait for me" to "Do everything").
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
- A big round (`src/swarm.rs`): when the owner asks for many at once, the architect may run more copies of a role than the role is set to (up to 32). One card first says how many, on which model, how much of the week's limit is used and where the round stops (80% unless the owner sets another number, on the card or in the project's settings). Past that number nothing new starts, in every permission mode; what is at work finishes. Auto+ shows no card. Models on the owner's own PCs keep the role's number
- One small model is packed with the setup file: LFM3 1.7B, with llama.cpp for the processor. It comes once; who takes it away does not get it back with an update. Any other model goes before it
- The setup has a button for the folder, beside its path. An empty folder is taken as it is; in one that is in use Vabrik gets a folder of its own
- Who has Vabrik already needs only a small file (`Vabrik-update.exe`, 57 MB in place of 1.65 GB): it renews the program and nothing else, and says so where the copy is too old for it
- Vabrik renews itself from its releases on GitHub (`src/renew.rs`): it looks once a day, fetches the small file, and puts it in at the next start or with "Restart now". A version that does not start is taken back
- What is new comes up once after an update, by itself and before the tutorial says anything (`src/whatsnew.rs`, `src/ui/newsui.rs`). It is `CHANGELOG.md`, built in; it stays under Updates, behind `/news`, and on the phone's and the terminal's Updates page
- A PC without the makers' programs gets them through the same "Sign in" button; the setup page offers Claude, Gemini and Codex as an option, never as a must
- A phone can do what the window can with chats, a team, finished work, the board, plans and research, each through the window's own function and its checks, and it has the settings: colours, models and model mode, updates, voice, research, what models may do, and a project's own. A press on a model of a project's graph opens its chat, also a worker's, which is there to be read. A project's page shows the whole team as the window does. On a phone that is folded open the menu stands beside the page, or one page fills the screen: the owner's choice, kept on that phone. Sign-ins, keys, pairing, boundaries and every file that no chat handed over stay on the PC
- Every device wears one palette; it is chosen on any of them
- A file that a model made for the owner is a card under its answer: opened on the PC, and saved, opened or shared on the phone (an app file: shown in its folder, to install it from there). The same for the files of a message
- How much a chat asks is chosen beside its model, on the PC and on the phone. Manual asks for everything and is where every chat starts. Edits lets it change files in its folder. Auto does the everyday work there, git, packages and downloads included, and asks before it sends or publishes something, deletes work, touches other folders or changes Windows; the card says why. Auto+ never asks, also not for git in a project, and takes two presses (SECURITY.md, rule 5)
- A message can be sent while a model works. It stands above the box and goes when the model is done, the first one first. It can go at once, come back into the box, or be taken away, on the PC and on the phone. "Send now" gives it to the model at its next step, whoever makes the model, and nothing is stopped for it (`extensions/steer.mjs`; only a file for Gemini or Devin has to stop them). Its words stand in one place: above the box while it waits, then in the chat. Stop leaves it there. A message is never accepted and then out of sight
- The phone app and Vabrik fit each other. When the app is older, its first page says so and the PC hands it the right one; when Vabrik is older, the app says that. My PCs shows which version a phone has
- A line of work says what a command does, in five words or fewer: "Installed the packages", not "Ran a command". The model says it with the command; without that it is worked out from the command (`doing.rs`). The command itself is one press away and stands on every card
- A change to Vabrik's own files is the owner's to allow. Its card says that Vabrik may become unstable and that the next update undoes it; after an update the page says what has to be made again and where the copies are
- Devin works here like Claude, Gemini and Codex (`src/devin.rs`): through its own program, on the sign-in the owner made there, with Vabrik's tools and cards in place of its own. The menus hold its maker's models; any other of the account is ticked on the Setup page, with what it costs the plan in Devin's own words
- In a terminal Vabrik is a full program of its own, as good to use as the makers' own ones, and its manager's side is there as pages, one Tab away from the chat
- When a team's work ends before it is done (a role declined a task, or the architect's model broke off), the chat's row says "Stopped early" with the reason, and every phone and terminal has it under Needs you: write how it goes on, or press "Carry on" (`src/halts.rs`).
- What goes on after its command is over (a server, a watcher) stands over the box of the chat it came from, in the sidebar, and with Stop on the For you page; so do the owner's own `!` commands and what Vabrik fetches. `/jobs`, also on the phone and in the terminal (`src/running.rs`, `src/ui/jobsui.rs`). The model hears of a Stop with the next message
- A task can be done later, once or regularly: in a chat, in a new chat each time, or in a project, whose architect hands it to the role it is for. The time is written in words ("every weekday at 9", "after task t-12") and shown as it was understood. By the owner on the Schedules page, a project's Work page or with `/schedule`, by a model with the tool `schedule`; phone and terminal have the page too (`src/timed.rs`, `src/when.rs`, `src/ui/timedui.rs`). Vabrik must be open; what was missed is made up for once, unless switched off
- A project can be paused, and it goes on by a press or at a time that was given with it. "After this step" lets each model finish what it has in hand; "Right away" stops them in the middle, keeps what they wrote and ends programs they started. Nothing ends as failed or stopped: a worker goes on in the same conversation, one that had not begun waits, the architect gets a message when its own turn was cut off, planned tasks wait too, and all of it outlives a restart. The button is in the project's head and in the menu of its row; A step that waits for the person's answer holds it as well, and it goes on when neither is left. `/pause`, `/pause now until 11:30` and `/resume` do the same in a chat, on the phone and in the terminal (`src/pause.rs`, `src/ui/pauseui.rs`)
- On a Linux PC without a screen Vabrik runs as a service, and a phone is its window (`vabrik box`, `src/boxpc.rs`, `cli/src/boxpc.rs`, `src/wordsetup.rs`). The setup file asks its two questions in the terminal, signing in is the maker's own program there, and a new version goes in when nothing is at work
- What a model declines can go to the next model of a list the owner made. Off at first; always in sight who declined and who took it over (SECURITY.md, rule 3)
- A model can ask with a card: one question, two to six answers to tap, room for own words, and "You decide" (`src/question.rs`). On the PC, the phone, in the terminal, and by voice where cards are answered by voice
- Every message of a chat is a place to go back to: the chat, the files, or both, with an undo (`src/points.rs`, `/rewind`). Under an answer stands how many files it changed; a press shows them line by line, and a line can be answered: it goes into the message box with its place
- The box knows four signs besides `/`: `@` names a file, a folder or another chat, `$` a skill, `!` runs a command as the owner, `#` and a blank remembers a line (`src/shorts.rs`, `src/atnames.rs`). Up brings the last message back, Shift+Tab goes through the permission modes; at Auto+ it asks for Enter first, so nobody passes through it on the way to Manual, `?` lists all keys. A line over the box says what will happen when it is no message
- A likely next message stands in grey in the empty box, and Tab takes it (`src/suggest.rs`). Claude says its own, a model that is loaded on this PC says one for the others, Codex its own when none is loaded. Off with one switch in the context panel
- A chat without a project has all of its folder too: files, git, tests, a separate copy to try things in, another folder, and "Make this a project". Press the folder's name under the box, or `/folder` (`src/place.rs`, `src/ui/placeui.rs`)
- Pull requests can finish themselves: opened, repaired when a check fails or somebody asks for changes, and merged. A project has four steps for it on its Git page (`src/pullfix.rs`), a chat two switches in its folder's panel (`src/chatpull.rs`). `/pr` leads to both
- Hooks: the owner's own commands run by themselves after an answer, after one that changed files, before a commit, when a task is done, when something waits, or when a chat begins (`src/hooks.rs`, `src/ui/hooksui.rs`, `/hooks`). One that fails can go to the model, so that it puts it right. Those written for Claude Code in a folder are taken over with one press each
- Connectors: services of the owner's (GitHub, Notion, Jira and Confluence, GitLab, Linear, Sentry, Figma, Slack, Gmail, Google Calendar and Drive, Azure DevOps, or any other with an address for connectors) for every model, with one sign-in (`src/connect.rs`, `src/ui/connectui.rs`, `/connectors`). Which chats and projects use one, and what each may do without asking, is set there
- Skills: saved instructions for one kind of work. Models find the right one by themselves, `$name` in a role's instructions gives it to that role, `/skill` has a model write down how something was done, and the Notes page has a form for them (`src/skills.rs`, `src/ui/skillui.rs`)
- "I don't write code" (Notes page, first start, `/nocode`): models ask what the thing is for, show no code and try their work themselves; one permission mode, "Works by itself", in place of Manual, Edits and Auto (`src/alone.rs`); cards in everyday words; "Saved" with "Open it" and "Go back"; a project begins with one question (`src/nocode.rs`)
- "Use this PC" (More, `/screen`; Windows only, off at first): a model works in the programs on this PC, by the names of their buttons and boxes and without moving the mouse where a program allows that. A bar at the top says what it does; Esc twice stops it; it waits while the owner uses the PC. Saved sign-ins are typed by Vabrik and never told (`src/screen`, `src/ui/screenui.rs`)
- "Let models use websites" (More, Use this PC; Windows and Linux, needs Edge or Chrome, off at first): a chat's model opens pages, reads, presses and writes in a browser window of its own that the owner sees. That window has a profile of its own, and the owner signs in there themself. Same cards, bar and Stop as for programs (`src/web`). the list of what the Claude app has (28 Dec)
- Plugins: a folder or a .zip with skills, commands, hooks and connectors, as made for Claude Code. Each hook and connector in it starts with a press of its own (`src/plugins.rs`, `src/ui/plugui.rs`, `/plugins`)
- Two things side by side: two chats, a chat and a project's board, or any page. Ctrl+click in the list, "Open beside" in a chat's menu, or `/beside`. In a window too narrow for both, one is shown and F6 changes to the other. A click or F6 changes the half that is written in; both stay where they are (`src/ui/besideui.rs`)
- Back and forward through the places one was at: chats, a project's pages, pages like Notes. Arrows at the left of the bar, Alt+Left and Alt+Right, the side buttons of a mouse; each half of a split window has its own. A place that is gone is passed by (`src/ui/wayui.rs`: it looks once a frame where one is, so nothing that opens a page has to know of it)
- `/topic` moves a side topic into its own chat, which begins with a short summary (`src/topic.rs`). A line over the message box names another chat that is at work in the same folder, with a way to a copy of its own
- One Notes page holds what models are to know: about the owner and how to answer (for all chats, or for one with `/style`), on each model, and the skills that are here (`src/ui/notesui.rs`, `src/toolbox/mind.rs`, `src/skills.rs`). Every chat knows the first part. Models may add to it, with the owner's own words as proof, until the switch is off; a tick keeps one chat out of it
- A paid service's list of models is shown whole. Vabrik's own search for new models leaves builds out that are made to refuse nothing, and says so
- What a model makes to be looked at is a **weave** (in the code and in its tools still a page)
- Every chat can show a weave (a report, a chart, a small tool), with or without a project; a card in the chat opens it, on the PC and on the phone
- All weaves of every project and chat stand in one list (More, Weaves; `/weaves`; the phone's menu; `src/pages.rs weaves`, `src/ui/weavesui.rs`). A press opens one where it was made
- A spoken yes or no can answer a card, at the PC and on the phone, once the owner switched that on (SECURITY.md, rule 14)
- The owner can speak to a chat on the phone and hear its answer there. The PC writes down what was said and makes the voice; the words go into the box or straight out. An answer is read when its question was spoken, or at a tap
- A click on the microphone starts and stops talking; held, it is talking for as long as it is held, and sends. The words appear in the box while they are spoken, can be corrected meanwhile, and stay until Enter; a second take goes behind the first (`src/ui/takeui.rs`). The same on the phone (`android/src/speech.rs`)
- The architect only acts as the architect: it plans, hands out, checks and decides, and every job goes to a role if one can do it. The project's Policies page has two milder settings and a box for the owner's own rule (`src/handover.rs`)
- "Never use X", said in a project's chat, becomes a rule that every role follows. The chat shows it with Undo; the Memory page lists them (`src/toolbox/ruled.rs`)
- A picture a model looks at is shown in the chat (`src/seen.rs`), and how much of the plan is used stands beside the model's name
- Model mode is a switch in the list of models, on the PC and on the phone. It says what it would stop first
- No Vabrik account; settings move in one readable file. no server to run or trust
- The owner's own small relay for use away from home
- Engines are exchangeable, per model
- One general chain; a new kind of task becomes a mode of it. many special chains cannot be kept working
- Updates of engines, command line tools and models are found, tested against what is in use, and can be undone. asked for by the owner
- Any open model can be added by its link, as a file, or from the models folder (`updates/own.py`, `src/ui/ownui.rs`): Vabrik says how each of its files would run, tunes it and checks its answers. Models that make pictures are among them (next line); one that makes videos, sound or 3D shapes is named for what it is and not fetched, because no engine here runs it
- Models that make pictures (`updates/pictures.py`, `src/pictures.rs`, `extensions/pictures-rpc.mjs`): Z-Image, FLUX.1, FLUX.2 klein and Stable Diffusion, on an engine of their own. One is chosen like any other model, in chats without a project; the words are the message, the picture stands in the chat on the PC and the phone, "the same, but tall" changes the last one; "make it 4k", or "in 4k" at the end of the words, makes it larger with SeedVR2 on the same server, where its two files are in `models\picture-parts\seedvr2` (the updater does not fetch them yet). What it needs beside its file is fetched with it, and a trial picture is made before it is in the list
- The models of this PC with their size, the free space of the drive, who uses each one, and Delete (`updates/away.py`, `src/away.rs`), under Updates in the window and on the phone. The button of a file on "Add a model" says whether it is here already, in the list already, or how much comes down
- Models that make videos (`updates/films.py`, `src/pictures.rs`, `extensions/films.mjs`): LTX-2.5 in its quick form, with sound, on the same engine. The words say what happens; "8 seconds", "tall", "two clips" say how; one picture can go along, and the clip begins with it. "the same, but at night", "longer" or "again" goes on from the last one, and after a picture that another model made in the same chat "make it move" begins with that picture. While it works the chat says which step it is at and about how long it takes. The clip stands in the chat with a still picture and its length, on the PC and the phone; a press opens the PC's own player. Files of the model that are in the models folder already are used where they are; the part that reads the words is made smaller here, because its maker publishes none that a card holds. 5 seconds unless the words say more, 10 at most. Other kinds of video models are told honestly as not possible yet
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
- The model menu has the person's favorites on top, and a row with an arrow for each maker: every model it serves, newest first. The makers' own programs are asked for their lists (every six hours at most; no model is asked), so a new one is there without an update. The star makes one a favorite; the phone, the terminal and every other menu of models have the same (`src/models.rs`)
- How full the owner's subscriptions are, and when they start again, stands in the model menu, on the setup page, on the phone and behind /usage. A chat says it once at 75% and once at 90% (`src/plans.rs`). The makers' own programs tell it; no model is asked
- What a search found has the colours of the files it was found in, on the PC and on the phone
- Commands with /
- A model at work can be asked something, and answers without stopping
- Download progress is in sight on a running step
- Ctrl+wheel up/down, or Ctrl with + and -, zooms the UI in and out; the wheel held down scrolls. The list of shortcuts says it in the owner's words
- A role keeps one conversation in each of the architect's chats: its next task has its earlier ones, and what it answered, in front of it (`src/keeps.rs`). Whoever judges the work of others starts fresh: a role whose name says so, every review, the hidden checks. A switch at each role changes it, and the architect can ask for an empty head (`fresh`)
- A judge looks at every finished piece of code before it goes in, may test it in a copy of its own, and its no holds until the work changes (`src/judged.rs`)
- How a role's model really does: how many of its pieces were right at the first try and how long one takes, from the project's tests and its judge. Said from five pieces on, where the model is chosen (PC and phone), and to the architect with the board. Changes nothing by itself, stays on this PC (`src/track.rs`). asked for on 29 Dec 2026
- An architect goes on beside its team (`src/abreast.rs`): a hand-out that takes longer comes back with who is at work and who is free, `team_wait` brings the next report, and what the person writes reaches it at once. A turn that ends leaves the team at work; the next report wakes the architect, also after a restart. A worker is stopped when nothing comes from it for an hour, or after six hours of work; what it did until then is kept. An architect on this PC waits as before: it shares the graphics card with its team
- A project's tests run by themselves in every permission mode; what fails goes back to whoever made it, up to three times, before a judge sees it (`src/tested.rs`). Vabrik finds how a project is tested (`src/finds.rs`); models write tests without asking, small and quick ones
- A game kit for Godot (`src/gamekit.rs`, `updates/gamekit.py`, `gamekit/`, `src/ui/kitui.rs`; Windows): Godot 4.8 with Blood, a compiled language for the parts of a game where very much moves at once. Not in the setup file. A project that uses Godot is asked once, in one line that names the size and what else it needs; "Not now" holds there. Its models find it by name and read its guide without a question; it is deleted under Updates, "Extras". Microsoft's build tools, which it needs, are got by the person's own hand
- What a team made that can be tried (`src/checkin.rs`, `src/ui/checkinui.rs`, the phone's `tries.rs`): the architect says so when it signs work off (`milestone`, `next`, `pictures`), and a card shows it on the project's page, under "For you" and on the phone, with "Good" and "Change this". The work goes on meanwhile; a project's switch "Wait for my answer" (off at first) lets the team rest. A newer one takes the last one's place, within forty minutes without a second notice
- The phone's timeline comes nearer with two fingers and moves with one (`android/src/part.rs`, `views.rs`); the PC sends only the part that is looked at, with the marks a small screen can show (`src/timeline.rs few_marks`). Where a model only waits for its team its bar is pale, here and at the PC
- On the phone a role leads to everything it did (`src/phoneset.rs`, page `p:subs:<role>`), each piece with its report and its chat, also long after it is over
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


