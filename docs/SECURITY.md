# Vabrik: what we guard, against what, and what we do not

## Who is trusted

- **The owner, at the window, is trusted.** Their click decides. Do not add a confirmation, a warning or a ban for the
  owner's own actions unless something would be lost for good.
- **Models are not trusted**, local or cloud. They are not enemies, but they make mistakes, and text they read (a web page, a
  file, a repository) can steer them.
- **Not trusted either:** downloaded files, settings files from someone else, other devices on the network, and the relay.

## What we guard, most important first

1. The confidential folders, and that nothing from them leaves the PC.
2. Passwords, keys and sign-ins.
3. The owner's files outside the project a model works in.
4. The owner's control: what gets applied, pushed, sent or switched.

## Fixed rules (no switch; only the owner can change them, in words)

1. **Confidential folders** are listed in `app\state\boundary.json` (`localOnlyRoots`). A project inside one runs on this PC's
   local models only: no cloud role, no other PC, no web, no connections of Pi's own (the program local agents run in). It is hidden on phones and controlling PCs until the owner shows it,
   and its pages open with scripts off. No file means no confidential folders; a file that cannot be read means every
   project is local-only. **Never delete, move or reset that file without putting it back.** The program does not name the folders.
   A folder that holds such a folder counts as one itself (`forced_local`, `lookup::stays_here`): whoever may read a folder reads what lies in it.
   So a project on a drive or a home folder with a confidential folder somewhere below it stays on this PC as a whole; one beside it does not.
   A project whose folder is not in its place any more gets the new one from the owner in the window only, and this rule and its companies are looked at anew for that place.
   The list is read again while Vabrik runs, each second and before anything is sent: a folder added there is closed from then on, and a list that is gone meanwhile
   opens none (`util.rs LiveCfg`). An entry written by way of a link counts for the place where the folder really is, too; one that names nothing is told to the owner.
2. **Before anything goes to a cloud model** it is scanned for secrets and recorded. A hit stops the send and asks the owner.
   Every known kind of key is always a hit, and so are a password in an address (`scheme://name:password@host`), after `Authorization`, in a line of a `.netrc` and
   under such a name in JSON. A long random-looking word is one too, unless it is plainly something else (`harmless` in `src/egress.rs`):
   a checksum or a number of a thing where the word before it says so, a public key or certificate, a name made of words, the ticket in an address
   of GitHub's download store. "Allow in this chat" holds for the same words, the same maker and the same chat until Vabrik is closed; "Not a secret, in this
   project" holds longer and can be undone. What a maker's own program sent by itself is told once in a chat, and all of it is in the list.
   **Files of the working folder** (`folder_ask`): Claude, Codex and Devin read there without a card. So before each turn the folder is looked through. A file whose
   name says that it holds keys (`.env`, `*.pem`) is kept back; one with something like a key inside is asked about once, by its name, and the answer stays: kept back
   or not a secret for the project, let read for the chat. The look has an end (very large texts, very many files); where it did not see all, the chat is told so once.
   The step and the model are told why a file is closed. In source code a word without quotes and a
   text made of words are no hit (`scan_file`), except under the name of a password or a secret. On Auto+ nothing is kept back this way (28 Dec 2026: a
   friend's team could not read its own code there); the places that are closed by their names (`.env`, `keys\`, `*token*.txt`) stay closed. Test: part `EXT`.
   A role that remembers (`src/keeps.rs`) is told its earlier tasks through the same check. What a model declined is never among them, and to a model that is
   not on this PC no task goes along in which a folder came up that stays here.
   **Every chat has its own model** (`src/chats.rs`), with or without a project. Which maker a chat may use is decided when the model is
   chosen, when a message is sent and once more just before it leaves: the project's boundary, a folder that must stay on this PC, a
   plain chat in the folder of a project that is closed to that maker. When a chat changes to another maker's model, that maker gets the
   chat so far as text; so a chat in which a confidential folder came up can never change to a cloud model. What chats without a
   project send is recorded in a record of their own (`p000000000000`), which is no project and is never shown as one.
   **How full a subscription is** (`src/plans.rs`) the maker's own program says, on its own sign-in; Vabrik never calls a maker's account itself. No
   message, file or tool goes with the question, no model is asked, and only percentages and times are kept.
3. **A task that a model declined stops there, unless the owner made a list for it** (`src/passon.rs`, the owner's decision of 28 Dec 2026). The list is
   off until they switch it on, for everything or for one project, on the PC or on their phone: up to three models, in their order. Vabrik
   proposes none for it. Then what one declines goes to the next, in the task's own words, each model once, and the chat and the record say who
   declined and who took it over. Each model is asked as if the owner had chosen it: the data boundary, the secrets check and the cards hold for it.
   No model can switch it on, change it, or hand a declined task on by itself, and a maker's own fallback stays off
   (Claude's: `cliEnv` and `switchModelsOnFlag` in `extensions/claude-rpc.mjs`, since 0.3.4; should another model answer all the same, the chat names it). Never where work stays
   on this PC (`pass_list`): not in a private folder, nor in a chat that names one, and a checker with hidden checks is replaced by nobody. Without the
   list, or when all of it declined, only the owner gives the task to another model, by hand, with the refusal in view. Tests: "Declined: ..." in part `SUBS`.
   Work that ends with a no is told to the owner on every device ("stopped", `src/halts.rs`); "Carry on" there is a message to the architect and lifts no refusal: the declined task is handed to nobody again.
   A worker that says something is missing ("BLOCKED:", such as an empty folder) declined nothing: the model that gave it the task hears what is missing and
   may hand it out again. Words that refuse stay a refusal behind that word too, and so does a stop by the maker (`blocked_reason`, with its tests).
4. **`git push` is the owner's button**, in the window or on their phone, or their switch: a project can open pull requests by itself, repair
   them, and merge them (rule 32; each of these steps is off until the owner turns it on).
   No tool of Vabrik's pushes, and in a project no model gets git's own commands that change something, with one exception: while the owner has the chat
   on Auto+, its model and its team may use git like any other command (the owner, 28 Dec 2026: `git_too` in `src/freedom.rs`). It is asked at each command, so it
   ends with Auto+, and files in `.git` stay closed to the file tools. There is no Auto+ in a project that stays on this PC. **A chat without a project has no Git page**, so
   there a model may ask to use git and gh with a card like any other command (since 28 Dec 2026, `ownerChat`), and in Auto+ it does so without one. Before a
   push of the button every line is looked through for secrets that the commits add which the host does not have yet, also those a later commit took out
   again, their messages, and names of files that hold keys (`src/pushlook.rs`). Something found, or more than can be looked through in 20 seconds: nothing
   is sent, and the owner reads which file and what kind of thing, never the value. "Push anyway" is a second press, counts only for the commits that the
   question was about, and is recorded as such. A project whose folder must stay on this PC asks so before every
   push, with the place it would go to; a pull request of it is refused, and a phone cannot open it at all. A pull request holds only one finished piece of work, on a branch of its own made from what the host has. Automatic
   ones need a sign-off and passing tests, stop at anything that looks like a secret or changes what the host runs by itself (a file that git shows as no text is read
   for that all the same when it is text in two bytes a letter, as PowerShell writes it, and one too large to be read stops it too),
   and never exist for a confidential or local-only project. Nothing is closed or force-pushed by the app, and merging is the owner's press or the last step of that switch. In a git project a model that writes works on its own branch in its own copy of the folder;
   the copy begins with what the folder holds then, committed or not (`src/asis.rs`), without files that hold keys by their name, and what is not committed goes to no other PC, no cloud and no pull request;
   in a folder without git, one writer at a time.
5. **Never allowed automatically**, whatever rule the owner made: git and gh commands, network tools and addresses, deleting outside
   the role's own copy, any path outside its folder, the `.git` and `.agents` folders, and any card that carries a warning.
   **Permissions** (`src/freedom.rs`) are the owner's choice for each chat, for all chats of a project (`project_begins`, 31 Dec 2026: on the project's
   Permissions page, at the PC, on a paired phone, or at a PC that is paired to control this one: rule 9), or for every chat that has none of its own; the nearest one counts, and a role has that of the chat that
   sent it out. A project's mode is written by the owner's press alone: no tool of a model, no rule, playbook, template or settings file carries it, it is in the
   project's log, and Auto+ takes two presses there too, half a second apart or more, also as "The same as every chat" where every chat has it. Where a chat could not have a mode (`no_auto`, `no_plus`) its project cannot either. Setting it takes back
   what a chat of the project had of its own that goes further, as the choice for every chat does with chats and projects; that one is written before anything is taken back, so that no chat comes to the mode before, not
   for a moment. A project that is set to stay on this PC has Auto in place of Auto+ from then on, also when it is opened up again. The list above is about rules and
   holds for Manual and Edits; what Auto and Auto+ let go is the owner's decision of 28 Dec 2026. Manual, where
   everything starts: every change and every command asks. Edits: changes to files inside the chat's folder go ahead.
   **Auto** does the everyday work of its folder by itself (`src/freecmd.rs`): commands, git that stays here (status, add, commit, branch, fetch, pull),
   packages of the project, downloads from a public address, deleting what git or a build can bring back and what the chat made in the folder for temporary
   files, and ending programs that were started from its own folder. It asks before a command publishes or sends something (push, a pull request, `curl -d`,
   a package), deletes work, reads or changes something outside its folder, installs for the whole PC, changes Windows, ends another program, starts another
   model, hides what it does, or names a place or an address that cannot be told from its text; the card says which. A word that the command itself gives a
   plain value is read as that value (`literal`), and what stands in quotes for another language is read too (`carried`). A place is also read the way it
   is where a variable in it is nothing or a shell takes a \ away (`$x/c/Users`, `readings`), bash's own variables count only as they are written, in
   capitals, and a program's name with a variable inside it or letters written as numbers for a shell to put in always ask. What surely is
   no place does not ask: a remark (`// so`), the keys and divisions of a script, the end of a line written as `\\n`, what a `grep` looks for, what a
   `sed` puts in the place of something or begins and ends with, and what an echo writes that no other command takes over (`as_script`, `looked_for`, `is_swap`, `is_range`; test
   `auto_knows_a_remark_and_a_pattern_from_a_place`, with the cases beside them that still ask). A shell
   that gets its text from a pipe, from `<` or from `-s` always asks (`waits`), and so does a program that `sed` (`sed_does`), `awk`, `tar` or a
   variable such as `PAGER` starts; the texts of `trap` and `alias`, each `-exec` of `find`, and what stands in the branches of a `case`, in a loop, a list or a
   sum are read like any other command (`commands_in`). Brackets whose end cannot be told, or that lie deeper than six, count as a program that cannot be
   told. Words that only start the command behind them (`nice`, `setsid`, `busybox`) are read past. A link in the folder that leads out of it is a place outside
   (`by_link`); one that stays inside, or in a role's copy leads into the project, is not. What `npx`, `pnpm dlx` and the like start is judged like a program of
   its own: what puts a project online, signs in or starts another model asks. An address with a variable or a command in it asks for every program that takes
   one. Moving something out of the folder to where it is cleared away counts as deleting it (tests `a_link_is_followed_before_a_word_counts_as_inside`,
   `other_words_for_what_asks_ask_too`). A choice for every chat takes back
   whatever a chat had of its own that goes further (`freedom_everywhere`). There is no Auto in a folder that is on another computer, or that holds Windows,
   the owner's own folders or Vabrik (`no_auto`). In a project that stays on this PC, Auto asks before anything that goes to the internet. Auto reads the
   command, not what the command runs: a model that may write a program and start it can do whatever that program does. It is trust in the model that
   answers, not a wall around it. The owner is told so, and it is never what a chat starts with.
   **Auto+ never asks** (the owner's decision, 28 Dec 2026). It takes two presses (Shift+Tab and then Enter is such a pair), on this PC or a paired phone, is never what a chat
   starts with, and no model, card or rule can switch it on. It may delete, install, send and publish anywhere on the PC. What still holds: **what would
   change Vabrik itself has a card in every mode** (`own_change`, `src/own.rs`; the copies in which a project's own team works lie in
   Vabrik's folder, and to a chat of that project they are the project: `its_copies` in `src/freedom.rs`). A name in a command is read from where the command stands: a `cd`
   before it counts. Certain is only a plain `cd <folder>` to a folder that is there, which nothing before it can have kept from running or taken away: not one
   in a loop, a pipe, a comment or in front of a single `&`, and none in a line that Git Bash and PowerShell read differently. Everywhere else the name is
   read from every folder it could mean, so doubt makes a card and never spares one (`src/stands.rs`; its tests hold each way round it that a review
   found). A place counts in every spelling (`spelt_out`, `rules::kept`): with a variable or `~` in it (`${HOME}/a`, `$env:USERPROFILE\a`), after a bare
   `cd`, cut by quotes (`"../pr""iv"`), behind a link, by its bare name, and with a `*`, which stands for every folder it fits (test
   `a_place_that_stays_here_is_found_in_every_spelling`). What takes a whole folder along counts for what lies in it: `chmod`, `rsync --delete`,
   `find -delete` and `git clean` like `rm`. A command that only looks, and hands what it saw to nothing else, is no change; naming Vabrik's own files still asks. A tool that looks but has a
   way to write counts as a change where that way is used: `sed 'w x'`, `sort --output=x`, `uniq a x`, and every arrow into a file (`>|`, `>&`, `&>`)
   (`slips` and `one_arrow` in `src/freedom.rs`; `a_look_that_writes_is_none`, `every_arrow_into_a_file_is_one`). The card says in plain words that Vabrik may become unstable and that the next update
   undoes the change, or that settings and chats can be lost; no rule answers it, and no voice. After a yes the change is listed under Settings, Updates and help, and an
   update keeps copies of the changed files. What an adapter refuses without a card stays refused, and there is no Auto+ where there is no Auto, nor in a
   folder or project that stays on this PC (`no_plus`). The check for secrets (rule 2) lets a send go there and tells the chat afterwards, once for each key.
6. **Sign-ins:** the owner types passwords and codes, in the maker's own program. We never read, show, log or copy them.
   "Sign in" in the window opens that program in a window of its own (`claude-signin.cmd`, `codex-signin.cmd`, `agy login`, `devin auth login`) and
   nothing else. Only the owner's press in the window does it: no model, no phone and no other PC can (`signin.rs`).
   Where the maker's program is missing, the same press gets it first, never without a press: Claude Code and Codex through the
   updater, with its checks; Google's through Windows' installer (`winget`, one fixed line, in a window of its own) or Google's
   own page; Cognition's (Devin) from its own page. Vabrik accepts no terms for the owner; the installer asks, and the owner answers there.
7. **Models, their picture parts and engines:** automatic downloads come only from the publishers on the owner's list, engines only from ggml-org's
   releases, and a file whose checksum is wrong is not run. One engine is an exception: the one that makes pictures comes from the releases of its makers (leejet/stable-diffusion.cpp).
   It is one build, named with its checksum in `updates/pictures.py`, fetched only when the owner adds a model that makes pictures, and never renewed by itself (test: "an engine whose checksum is wrong is not unpacked").
   Its server listens on this PC only (127.0.0.1), wants a key that is new for each start, fetches nothing itself, and gets words, a size and a number, and, to make a picture larger, that picture from the chat's folder "pictures" with a script of fixed text (`pictures-rpc.mjs`): such a model has no tools, no files and no project (`src/pictures.rs`,
   self-test part PICTURES). A model that makes videos holds to the same: its script (`extensions/films.mjs`) has a fixed text into which only whole numbers and the places of the model's own files are written, those files lie in the folder "models" and nowhere else,
   (for every other kind the script is one of the engine's own, from a fixed list that is packed with Vabrik, `extensions/recipes.json`, made by `installer/recipes.py`: it refuses one that reads or writes anything but the model's files, and the engine is never asked for a script while Vabrik runs; tests: "no recipe reads or writes anything but its model's files" in `updates/recipes_test.py`, `a_card_with_a_recipe_names_its_parts_as_the_recipe_does`),
   the words and one picture that the owner sent along go in as inputs, and the clip comes back as bytes and is written into the chat's folder "videos", without the script that the engine puts into it (it names the model's files) (tests: "nothing else can be written into it" in `test/films-test.mjs`, `the_files_of_a_video_model_lie_in_models`). A still picture of a film named in an answer is made by Windows' own reader in a program of its own (`src/toolbox/apart.rs`), after the answer and beside the chat. The parts a picture or video model needs come from the pages named in `updates/pictures.py` and `updates/films.py`, with the checksums that Hugging Face lists. A new model under its maker's own licence is only listed, unless
   the owner switched that on. Builds with their safety training removed are never found, suggested or fetched by itself; somebody who adds one themself, by its link or as a file, can (`updates/own.py`): that is their choice. What a model may do in a chat does not depend on which model it is. Nothing is looked for, fetched or
   tested by itself before a setup was finished on this PC (one with models of its own counts as set up), and nothing is looked for or
   fetched by itself on a connection Windows calls metered, unless the owner switched that on (`set_up`, `paid` in `updates/updates.py`).
8. **Code written by a model on trial** runs only in the container (`updates/jail.py`). No container, no run.
9. **Between devices:** pairing with a one-time code, both keys pinned, encrypted end to end. Listening is off until switched
   on and binds one chosen address. The relay sees only encrypted data. We never change the firewall; where a rule of it blocks Vabrik, Settings, Phone and PCs, says so and opens Windows' own list (`src/letin.rs`).
   **What a phone or a controlling PC may do** is a fixed list (`PHONE_OPS` in `src/phone.rs`; `src/phonefiles.rs`, `src/phonechats.rs`, `src/phonework.rs`, `src/phoneset.rs`, `src/phonevoice.rs`): see the projects
   that are shown to it, delete one of them (a question first that names what goes and what stays, `src/gone.rs`; a yes counts for that very question only, the project's folder is never
   touched, and no model has a way to it; test: part `GONE`), start and stop runs, start chats with or without a project, choose a chat's model, effort, subagents and "edit files without
   asking" (within the project's boundary, like the window), send messages, send at once or take back one that waits in a chat's queue, answer cards and escalations, read the pages that models published,
   see small copies of the pictures of a chat, and send files of its own along. It may also change the model and effort of a project's
   team, read finished work and apply it, throw it away, commit, push or make a pull request of it, add to the board, ask the Research
   page, make and run plans, search, rename, archive and delete chats, and make a new project, which gets a new folder in the workspace.
   It gives its address at Google's push service and says which notices it has (rule 16).
   Since 26 Dec 2026 it also has the settings: colours, voice, research,
   updates, what models may do, the models of this PC and model mode, the notes on models, and of a project its name, roles, brief, memory, rules, policies, test command,
   repository, plans, playbooks and pages; and it can read what each helper was asked and reported, the scores, and the names of the other PCs. The PC describes those pages itself (`src/phoneset.rs`) and takes only what stands on them: a switch, a choice, words, a button.
   Of a chat's folder a device gets no file that holds keys by its name and none of a folder in it that stays on this PC, and it hears the folder's name, not its place.
   A private project that the owner showed on that device shows the steps of its chats there (what a tool was given and said; 31 Dec 2026); a hidden one shows nothing.
   A question to the web that a model asked is seen only where the chat is that asked it. The log of what devices did here (`phone-log.jsonl`) is for this PC alone (tests: `a_phone_gets_no_keys_and_nothing_private_out_of_a_chats_folder`,
   `what_a_phone_is_told_of_chats`).
   **What stays at the PC**: signing in, keys and codes, pairing and the network, folders and files by their place, showing a project on other
   devices, on which computers its work may run (a company comes in by the owner's word or one press: rule 52), runnable files, a send that the secrets check stopped, and giving a declined task to another role by hand (the list for declined tasks is among the settings, rule 3). A model can be added from a device by its web address only: files of this PC and their places are neither asked for nor shown there. A project whose
   material stays on this PC has no settings on a device, hidden or shown. The commands
   that such a folder keeps (`.claude\commands`) are neither offered nor told to a device (`src/phoneask.rs`). Model mode (`src/mode.rs`) says what it would stop before it stops
   anything (a device hears how many, not their names), asks again when that has changed, and never ends a running test session.
   Each of these goes through the function of the window's button, with its checks; what the window would ask, the device asks. It hears which palette the PC
   wears: names out of the app's own lists, whatever stands in `look.json`; and once that its own message is answered, with the first words of that
   message and nothing of the answer (they show in the phone's notice).
   **Files of a chat go to a device since 26 Dec 2026** (`src/made.rs`, the op `file`): a file that the owner
   attached to a message, and a file that an answer names and that is really there, inside the folder the chat works in, of a kind that is made to be
   opened (`WARE`, `PAPER`). It is asked for by the number of its card in a chat the device may see, never by a place, and looked up again each time. No card
   for what is hidden or git's own, for a name that says it holds secrets (`secret_name`), for what a link leads out of the folder to, nor for Vabrik's
   own state. Each is in the phone log. Beyond that a device can never read a file
   of this PC, name a place on it, or change a boundary or a pairing (the self-test's part "phone files"). **Pages, pictures, files, the
   names of files, changes and plans of a confidential folder never go to a phone**, not even when the owner shows that project there. A picture is asked for by the number it
   has in a chat, never by a path, and only a picture made anew from it goes out. A file it sends is for a project it may see, goes with one message,
   and only the device that sent it can use it; its name is made plain, it cannot be read back, and every file is in the phone log. What did not
   come whole is thrown away when the link ends; what was never sent goes after a day, or when Vabrik starts again.
   **What a phone does with a file**: it puts it into the phone's Downloads (`android/src/saves.rs`) and opens nothing by itself. On the owner's press the app they
   choose may read that one file. An app file is only shown in its folder, in the phone's Files app, and the owner
   installs it there: the phone app has no right to install apps (the packer's test `it_asks_for_no_more_than_it_needs` holds the list of permissions). A PC that controls another PC saves into its
   Downloads with Windows' mark for files from elsewhere, and only shows them there.
   **The phone app itself** (`android/src/fit.rs`): the PC says in its first line which version belongs to it, and gives a paired device that one file, by its version and
   never by a path (`src/made.rs`; no other file that is of no chat can be asked for). It is saved like any other file and installed by the owner in Android's own
   window, which takes it over the old one only when both carry the same signature. The phone says its version to its PCs alone.
   What is written there and not sent yet is kept in the app's own folder, for each PC by itself (`android/src/store.rs`), so that it is still there when Android ends
   the app. It goes when it is sent, or with "Forget this PC".
   No other app on the phone can open anything of the phone app but its start, and only Google's own programs can hand it a push (the packer's test
   `other_apps_can_open_nothing_but_the_app_itself`); a tapped notice says only which one it was.
   **Notices through Google's push service**, the phone's side (`android/src/push.rs`, `google.rs`). Only when the owner has set up a Google project on
   the PC does the phone ask Google for an address: over https at `firebaseinstallations.googleapis.com`, the only place this app asks on the internet
   beside the owner's PC and relay, and through Play services. By that Google learns the phone's internet address, that this app is on it, its version and
   its signing certificate, and the owner's project; Play services add their own number for the phone. What it brings is sealed with a key that the PC
   made for this phone and sent over the encrypted link (`odlink/src/seal.rs`, always the same length). What does not open is not shown, so on
   a phone without Google, where another app could claim Google's permission, nothing false can appear. Each notice is shown once, whichever way it came,
   and not when it is a day old or what it is about is over. "Forget", and a PC that says it is switched off, delete the key at once and the phone's place at Google as soon as Google can
   be reached (tests in `push.rs`, and `a_notice_comes_once_whichever_way` in `bell.rs`).
   Nothing of the phone app goes into Android's backup or to a new phone (`allowBackup` false and `res/stays.xml`; the packer's test
   `the_pairing_key_goes_into_no_backup`): the owner pairs the new phone, and the old one's key stays its own.
10. **Pages made by a model** open from Vabrik in a window without a network, and nothing is put online. A phone gets an HTML page only
    in the same wrapping (`page_wrapped`: a sandboxed frame whose rules allow no address), over the encrypted link.
    **On the phone** a page opens in a process of its own that has no permission to reach anything: before it has a page viewer, it tells
    the kernel to refuse it every network socket and every connection, for good and for all its threads (`android/src/cutoff.rs`), then
    tries both itself, and shows no page when one still works. WebView's own switches are set too, but alone they let WebSockets, WebRTC
    and preconnect through (seen in a test phone). The page's text goes there in a file of the app that is deleted before the page is
    shown; a link in a page opens nothing, and what a page writes to its console is not logged.
    **A chat without a project** has pages too (since 26 Dec 2026, `show_page`,
    `toolbox/show.rs`): made from its words or from a file in its own folder, under the same checks. They belong to that chat alone: no other
    chat changes them, a phone gets one only with the chat it may see, never one of a chat in a folder that stays on this PC, and they go when
    the chat is deleted (`a_chat_without_a_project_has_its_own_pages`). In a folder that does not stay here no page is made from a file of a folder that does
    (`no_page_out_of_a_private_folder_and_the_copy_goes_to_the_chats_folder_of_now`). The list of all of them (`pages.rs weaves`) tells another device only of
    projects and chats it may see, and of none in a folder that stays on this PC (part `PHONE`, "the list of all weaves").
    **What can be tried** (`checkin.rs`) goes to a phone with its words and up to three pictures, which an architect names and which must lie in the project's own
    folder, wherever links lead. Another computer is not even asked whether it has one, and a part of the project that stays on this PC gives none. Of a
    folder that stays on this PC a phone hears only that there is something. A phone whose app is older than these cards gets none, since it would show it as
    a question that waits. What the person says about one goes to the architect as their message, never as the answer to something else that it asked.
    "Open it" is a person's press, at the PC or on the phone; no model can press it. It opens only a page (`.html`) that lies in the project's own folder, looked at
    again at that moment: at the PC in the person's own browser (of a project that stays on this PC in the closed window of its pages, with scripts off), on the phone as one text (`src/onefile.rs`) in the closed reader of the weaves, without a way out.
    What the page names outside of the folder, on the internet, or in a place for secrets is left out of that text. A program is never started by it
    (part `CHECKIN`, and the unit tests of `checkin.rs` and `pause.rs`).
11. **The model of the Research page can only search and open web pages:** no files, no commands, no other tool. It opens only
    addresses that a search, an opened page or the owner's question gave it, never one on this PC or the home network, whatever a
    page tells it. The search services get the search words and nothing else from this PC; their keys lie in a file of their own and
    are never shown again, and no second copy of it is kept, so that a key taken away is gone. With only the offline library switched on, nothing leaves the PC. A quote that is not on its page is not shown.
    **The owner's AI subscription as a source** (`extensions/web-find.mjs`: Claude, Gemini or Codex, whichever the owner picks) is off
    until the owner switches it on, because it gets the whole question, and in a follow-up the earlier questions and answers of that
    chat. It runs on the owner's own sign-in in an empty folder, may search the web and nothing else (Claude by its flags, Gemini by the
    gate, Codex by its settings, checked before the question is sent), and only names pages; the quotes are looked up as always. Which
    address is opened: of Claude, one its search gave. Gemini shows only the sites it found and Google's own redirect links: a page on
    one of those sites, and never the links, which are shown for the owner to click (Google's terms are against programs that follow
    them). Codex shows the pages it opened. An address no search result shows must be plain: https, a site and a path, nothing after a
    question mark, so nothing can be sent along in it.
    What it says without a page behind it is shown to the owner, marked, and never given to a model that asked. A project's role
    reaches it only when the project may use that company, and the question is then in the project's list of what was sent.
12. **A local model that can act never reads a web page.** It can ask one question (`src/lookup.rs`); a separate research chat answers it
    under rule 11, and the checked answer with its quotes comes back, marked as information. Commands and writes keep their cards
    whatever an answer says. No question leaves a folder that must stay on this PC, a folder that holds one, or a chat in which one came
    up; nor does a question with a secret, the folder's path, the owner's account name or more than 600 characters. Every question is
    kept on the Research page. Whether models may ask at all is a policy: off to begin with, "Ask me first" (a card with the whole question) or on.

13. **Files the owner sends along** (`src/attach.rs`) are copied to `app\state\attach`. A chat may read the copies attached to it, and
    what was made from them, without a card; every other file outside its folder still asks. A file from a folder that must stay on this
    PC goes only into a chat that works inside such a folder, where no cloud model can be used; that is checked again when the message is sent.
    Text recognition breaks a long key in a picture into pieces, so these are put together for the check (`egress::scan_picture`, test
    `scan_finds_and_masks`); a key whose beginning it misreads still gets through. For a cloud model an attached
    file is checked and recorded like the message itself (rule 2), together with the words read from a picture and the text taken from
    a PDF. No model opens a film or a recording itself: it gets still pictures, the words said in it and the names of sounds in it. Deleting the chat deletes the copies.
    **A model may have a sound measured** (`src/listen.rs`, the tool `listen`, one of the tools of rule 15): Vabrik does the measuring on
    this PC and gives back numbers and, to a model that sees, a picture of the sound.
    **The memory for sounds** (`src/learned.rs`, the tool `known_sounds`) is the one thing that tool writes. Models fill and use it without a
    card, and only in fields of their own: a name, a description, a reason, each one line of plain words without paths, links, commands or
    secrets. Vabrik adds who, when, where from, what was measured and the fingerprint, and decides how an entry stands: only another
    recording with a reason of its own backs it up, a likeness never does, the user's word outranks a model's and the owner's on the Voice page
    outranks all. Other models get entries as material, not as instructions; a
    company's model gets the sound alone, without the names of files and the reasons, which come out of other chats. What is learned in a folder or project that stays on this PC lies in a
    file of its own (`app\state\sounds\apart`): only chats in that folder see it, never a company's model, and such a chat changes nothing in what all
    chats see. From a chat in which such a folder came up nothing is written down. Entries outlive the chat (words, numbers and a fingerprint,
    never the sound); the owner deletes them on the Voice page.
    **In chain mode** (`src/chain.rs`) the same holds for the chain and its folder. The files go with the request to its planning, its steps and
    its reviews, all on this PC's models; a step's session gets them that way only, and cannot open the copies by itself. They go when the chain
    is deleted. **Files from a phone** or a controlling PC (rule 9) become such copies too, and the same rules hold for them.
14. **Voice stays on this PC.** Speech is recognized and spoken here, sounds are named here (`src/voice/sounds.rs`), and no service is called.
    What was said to a chat is kept as a recording only for as many days as the owner chose on the Voice page (`src/voice/keep.rs`): older ones are deleted
    when Vabrik starts and every six hours, and all of a chat's go when the chat is deleted.
    **From the phone too** (since 26 Dec 2026, `src/phonevoice.rs`): what the owner says into it comes over its encrypted link, becomes words here and goes back as
    words; an answer goes there as sound. The recording is held in memory only and never written. Spoken words are a message, as if typed: **they answer no
    card unless the owner switched that on** (`src/voice/cards.rs`, off at first, their decision of 28 Dec 2026). Then a plain yes or no does, for one card that
    was there before they spoke; "always", words that a recogniser writes down for noise, two cards at once, a card about a secret and one that would
    change Vabrik itself need a press as before (self-test, "phone voice" and "a spoken yes"). The phone's microphone is on from one tap to the next, or for as long as a finger is on it, not in the background, five minutes at most. Only the natural voice
    (`src/voice/natural.rs`) starts a program of its own and connects to it, on 127.0.0.1. A voice is never made from a recording of a
    real person: the ready-made voices are their makers' own, and a new one starts from a written description. **Nobody is recognized by a voice:** a
    stretch in which someone speaks or sings is not learned and gets no fingerprint (`src/prints.rs`).
15. **Vabrik's own tools for models** (`src/toolbox`: documents, pictures, tables, subtitles, sounds) all go one way, `toolbox/way.rs`, whichever
    program asks, so a tool cannot forget a rule. Each part has a test that fails without it (named in brackets; "self-test" is part TOOLS).
    - **Which files:** one that is attached to this very chat, or one in the folder the chat or role works in, as typed and as it really is: no way
      out through `..` or a link, nothing in `.git`, `.agents` or a place for secrets, nothing in Vabrik's own state, nothing on another
      computer. The same words answer for a file outside that exists and one that does not (`only_files_of_the_chat_and_its_folder`).
      One function decides that (`toolbox/shut.rs`), for a file a model names, for the list of files that are searched for it, and for a new one:
      what cannot be opened is not found either (`what_vabrik_keeps_is_in_no_list`). A role that works in its own git copy, which lies in
      Vabrik's state, has that copy and nothing beside it, and the words of a document in it are kept nowhere when the project's own stays on this PC
      (`a_copy_of_a_private_document_leaves_no_words`) (`a_role_has_its_own_copy_and_no_other`; the folder of a run of a test pack stays closed, because
      the known answer of each task, `check.cmd`, lies in it). What was opened is asked where it lies, and a file
      a model named stays open until the tool is done, so nobody can put another one in its place (`a_place_stays_what_it_was`).
    - **grep and find of a local model** (`extensions/search.ts`, `toolbox/part.rs`) stand under the same rules as its `read`: inside of the chat's folder
      without a card, elsewhere the owner is asked first, never in `.git`, a place for secrets or Vabrik's own state, and such files are left out of what is
      searched (the answer says how many). What they leave out is what the tools do not open, by one list in two places that a self-test holds together ("finds the files that
      the tools may open and no others"). Which function a line stands in is said only of a file the tools may open (`a_closed_file_gives_nothing`, self-test).
      A path with a blank before or behind it is refused for every file tool (`gitguard.ts`): the guards took it for a name in the folder, the search
      for the place behind the blank (self-test "a path with a blank before or behind it is no way out of the folder").
    - **A page is looked at in a browser** (`toolbox/page.rs`, the tool `check_page`): the one on the PC, without a window, started like a page the owner opens
      (`pagewin.rs`: no network, an empty profile that is deleted after it) and led over a pipe, not over a port another program could reach. The scripts of the page
      run, and a page can ask for any file of the PC, so each file it asks for is stopped first and let through only if the model itself might
      open it; what is on the internet or on another computer is refused. Of what was refused the model hears the address and nothing else (`a_page_gets_no_file_its_model_may_not_read`,
      `a_page_has_no_network_there`). It ends with its time, all its processes too (`a_page_that_never_ends_is_ended`). The picture and the words go the way of
      every tool result (self-test "a page that shows a key").
    - **A file is made from words** (`toolbox/make.rs`, the tool `make_file`): the model gives Markdown and gets no program to run. The file is written like any other
      a model writes: through the owner's card, which shows the words it is made of, never over one that is there. The one exception is a file this tool made for
      the same chat, and only as long as its content is still the one that was made; it is asked about again (`only_new_files_and_only_what_the_model_may_have`). There are
      no macros in it, and nothing in it loads from elsewhere: a formula may hold only functions of a fixed list,
      none of which fetches or starts anything, and only sheets of the same file; any other stays text (`what_would_break_the_file_or_call_elsewhere_is_no_formula`,
      `only_sheets_of_the_same_file`; the numbers behind a chart lie in a small Excel file that is made the same way), a picture must be one the model may open (a place on another computer is refused before
      anything looks there, for looking is enough to make Windows sign in to it: `a_picture_or_a_name_leads_to_no_other_computer`), and is drawn anew, so that the place where a photo was taken
      does not go along (`a_photo_goes_in_without_what_it_knows`). A PDF is printed in the window of `check_page`, behind the same walls; a link to a file is taken out, for it would
      tell the names of the owner's folders (`a_pdf_is_printed_with_its_pages_and_without_the_owners_folders`; also one in a frame or a drawing: `a_pdf_has_no_address_of_a_file`).
      A table made to eat the memory or to run for hours ends as text or with a word about it (`a_small_table_cannot_take_everything`, `too_much_is_told_and_stop_ends_it`).
    - **Reading shows no card. Writing does:** a tool can only make a new file with a plain name beside the recording it belongs to, or in the
      chat's folder, after the same card as a model's own write, or the same rule or mode that answers it. Never over a file, not through a link, not
      for a role that only reads (`a_tool_writes_new_files_only_and_only_here`, `who_may_write`, self-test).
    - **A company's model** gets something only where it may answer (`chats::may_answer`), asked again at every call: not in a project that
      is closed to its maker, not in a folder that stays on this PC, and nothing from a file, a folder or another project
      of that kind inside its own folder, nor from the copy of one (`a_company_only_where_it_may_answer`, `a_role_has_its_own_copy_and_no_other`). What it gets, in a project or in a chat without one, is checked and
      recorded like every tool result (rule 2); the words in a picture are checked too, and a picture whose words cannot be read is not sent.
      Pieces of a long key in a picture are put together as in rule 13, also from cell to cell of a table and down its columns (self-test, `scan_finds_and_masks`).
    - **What a file says is information.** Every answer ends with that sentence, also under a text that gives orders (self-test).
    - **A file is opened in a process of its own** (`toolbox/apart.rs`: Office files, books, mails, the pages of a PDF, pictures, films; the text of a PDF
      by pdftotext). Running out of memory or stack ends a program and nothing in it can stop that, and find_passages opens every document
      of a folder by itself. The process is this same program with `--read-files`. It has 1,500 MB, an empty environment, a time for each
      file, and no programs of its own, and dies with Vabrik. A file that breaks it is told as unreadable and the next one gets a new process
      (`a_file_that_breaks_its_reader_costs_only_itself`, `what_windows_reads_may_break`).
    - **That process stands in a closed room** (`toolbox/closed.rs`: Windows' AppContainer without any right, named Vabrik.Reader). Code that a file smuggled
      in would have no network, not even to this PC itself, and could neither write to the owner's files nor open one: the reader is handed the one
      file it is to read, open already. pdftotext wants a place instead, so it gets a copy in `app\state\apart`, which it may read
      and not change; the copy goes when it is done, and after a crash at a later start. Beside that it may read Microsoft's three runtime
      files that the setup puts next to the program, because it does not start without them (`a_reader_starts_from_a_private_folder`). Where Windows does not make the room nothing is read: there is no way
      around it (`a_reader_has_no_network`, `a_reader_can_change_nothing`, `closed::no_network`, `closed::only_its_room`). What it reads is
      the file as it was opened, as long as it was then (`toolbox/opened.rs`): another file that takes its name or something that is added to it changes nothing, and
      a file without an end or with a hole ends within its time (`a_file_that_is_swapped_or_grows`, `a_file_without_an_end_or_with_a_hole`).
      Pictures, films and sounds the owner attaches are still opened by Vabrik itself to show them, and so is a sound that is listened to.
    - **Files may be hostile:** an archive that unpacks to 10 GB, XML that defines its own words, one text that 16,000 cells share, rows that repeat a
      million times, a PDF with a million pages or a drawing that draws itself, a line of 1 GB, a picture of 60,000 x 60,000, broken times. Each ends
      soon, in little memory, and says so (`zip::`, `xml::`, `papers::`, `docs::`, `subtitles::`, `papers_that_would_fill_the_memory`).
    - **What is hidden is told:** hidden words, rows, columns, sheets and slides, and what stands in a header. A model that reads them knows that the owner may
      not have seen them (`what_is_not_in_the_text_in_word`, `rows_and_columns_of_a_sheet`).
    - **What lies beside a SQLite file** (`-journal`, `-wal`) can name another file, and SQLite deletes that file when it undoes a change. So SQLite only ever opens
      files for reading, the owner's or a copy; `table.py` works the side files into the copy itself and uses no name in them. A journal that belongs to a change over
      several files is refused (`a_journal_deletes_no_other_file`; `test/table_side_test.py`: the same bytes as SQLite's own work, and forged ones that touch
      nothing outside the scratch folder).
    - **Programs that are started for it** get a cleaned environment, no window, and limits of time and memory (`run::`).
    - **Who gets none:** the Research page, and a role on another PC, because the files are here. The owner can switch each tool off
      for all or for one project; then it is neither offered nor answered (`who_gets_none`, self-test). The memory of a project is the other way round: off
      until the owner switches it on, for all or for one project. While it is off nothing is told, offered or found by a search, and what is there stays
      (`what_is_known_is_found_with_its_standing`, `policies::tests`, self-test "Remember: off ...").
    - **The memory of a project** (`src/toolbox/known.rs`, the tool `remember`) follows the rules of the memory for sounds (rule 13): models fill it without a
      card, one short plain sentence at a time, without links, secrets or orders (`what_a_fact_may_not_be`). Only what the program could check itself is told
      to later work unasked, and only if it rests on code or a setting in a file of the project now, on what a test, a build, local git or a list of files put
      out, or on words the user wrote in that chat (`a_line_in_a_file`, `what_a_command_put_out`, `what_the_user_said`, `a_line_that_is_gone_is_told_no_more`).
      A sentence somebody wrote can be an order to the next model as well as a fact, and no list of words tells them apart. So comments, descriptions, sentences
      in strings and every file that is no code or settings are taken out first, and the fact has to rest on what is left (`known/lines.rs`,
      `what_is_code_and_what_is_words`, `an_order_in_a_file_does_not_reach_later_work`). Of commands only those of a list count, each with the flags of a list (`git
      branch` names branches, `git branch -v` shows what somebody wrote with a commit), every part of the line, inside the
      project's folder (`known/commands.rs`, `whose_output_counts`); a line of a file that a command shows is judged as that line
      (`what_a_command_shows_of_a_file`), and where a command also shows files, a line that is found in none of them proves nothing
      (`a_sentence_of_somebody_is_not_proven_by_a_command`). A page of the web, another PC, a script: seen, and not told (`what_stands_on_a_page_of_the_web_proves_nothing`).
      All of that is kept with its place and found by a search, marked as not proven; without any proof it is a guess and marked as one.
      The owner's word is above the user's, that above a proof, that above what is only written somewhere (`who_outranks_whom`, `a_sentence_and_a_proof`). What is found out in a folder or project that stays on this PC lies in
      a file of its own (`app\state\known\apart`), never for a company's model; such a model is not told either what the user said in other
      chats or what this PC's models guessed (`what_stays_on_this_pc_stays`). What a role is told stands in its standing instructions, so for a company's
      model it goes through the check before a send like those; where the owner switched the tool off, nothing is told (self-test). A command in a fact is information: running it needs the same card as ever.
    - A picture is kept only in the chat's own file, beside it (rule 29), or in the records Claude Code and Codex keep of the conversation; deleting the chat deletes them
      all. The words taken from documents are kept by the file's content in `app\state\texts`, for a folder that stays on this PC nowhere, and go after a while.
    - **What the makers' programs keep.** Claude Code, Codex and Devin write every conversation down once more, in the folders Vabrik gave them. These records go
      with the chat when the owner deletes it, those of its subagents too (whose files here go as well), and with a deleted project those of its roles and helpers (`listen.rs forget`, `numbers_below`, `gone.rs`). They are found by the numbers in
      Vabrik's own file of the chat, never read, and nothing else in those folders is touched (`a_deleted_chat_takes_the_makers_records_along`). Gemini's program keeps
      its records in a place of its own, where Vabrik does not reach.
16. **Notices through Google's push service** (`src/notices.rs`, `src/google.rs`) are off until the owner sets them up with two files from a Google project
    of their own. A notice goes over our own link first; only when the phone does not say within three seconds that it has it, or is not connected, does
    it go through Google. What Google carries is sealed (`odlink::seal`) with a key that only this PC and that one phone have, always of the same length,
    with nothing beside it: no word, no name or number of a chat, a project or a PC. **Google learns** that and when a notice was sent and whether it
    wakes the phone, the phone's address at its service and the number Play services has for the phone, the internet addresses of the PC and the phone,
    the package name of the app and the certificate it is signed with, and the Google account that the project belongs to.
    Of a project whose folder stays on this PC not a word goes out, also not sealed: only that something waits, with the numbers of the chat and the card, sealed;
    of a project hidden on devices not even those.
    **The key file** can do everything in its Google project, so the steps ask for a project that is used for nothing else. Only the PC's program reads it,
    to sign; it is kept locked up for this Windows account (`state\push\sender.dat`, with the phones' addresses and keys in `phones.dat`), and a file that was put there by hand is taken in and
    then deleted there, but only after the locked-up copy was read back, unlocked, and its signature known by the public half of the key; an error on the way leaves everything as it was. It is in no log, answer, event, setup file or phone; the phone gets the public part only. The program talks to
    `oauth2.googleapis.com` and `fcm.googleapis.com` and to no other place, whatever the key file names; it checks the certificate as Windows does and follows no redirect.
    A test sends nothing to Google: without a stand-in, which only the self-test's own code can name, sending fails. One more try after a failure, never a loop.
    "Remove" deletes both files, every address and every key here, and a connected phone then gives up its place at Google. Removing a phone on the PC deletes
    its address and its key here at once; its place at Google stays until the owner presses "Forget" on the phone.
    `--try-notices` (started by hand, with QD_STATE) is the one way to the real service outside a running Vabrik: it does what the page does with the two files, signs in, has Google
    check one notice to a made-up address without delivering it, and with `phone` sends a test notice (or a made-up card or answer) to the paired phones. It writes in `state\push\` only, and names no project,
    account, key, pass or address in what it says. Tests: `--selftest-notices`: the very messages that are handed to Google go into the phone's own receiver (`push::brought`).
17. **Chats from other programs** (`src/bring.rs`, `extensions/bring.mjs`) are looked for only when the owner opens that page, and brought over only when they press the
   button. The reader opens the folders in which Claude Code, Codex, OpenCode and Pi keep their chats and nothing else: no sign-in, no key, no setting. It changes nothing
   there (OpenCode's database is opened for reading only), and what it brings carries no picture, no thought of a model and no note that a program put between the lines.
   What was said counts as said by another model, so the rules of points 1 and 2 hold when a chat goes on: a maker's model gets it only with the owner's next message, and after
   the look for secrets. **The folder a chat came from stands in the first line of its file.** So a chat of a folder that stays on this PC, or one that names such a folder, goes to no maker,
   also when that folder is gone by now (self-test part BRING: "is not handed to a maker's model"; unit test `a_chat_goes_on_in_its_folder_or_the_nearest_that_is_left`).
   A phone or another PC cannot start it. Tests use made-up chats; under a test the owner's own folders are never looked into (`homes`).
18. **The updater's connections** go over https to sites whose certificate this PC accepts, with the date, the name and the chain checked; nothing switches that off.
   Windows sometimes keeps an expired copy of a root certificate beside the valid one, and then Python called GitHub's certificate expired (27 Dec 2026). The expired copies are left
   out when the list is read (`trust` in `updates/updates.py`); Windows' own store is not changed. A site that is still refused is named with the reason (`updates/trust_test.py`).

Everything else is a **policy** the owner can switch (`src/policies.rs`): web for cloud roles, web questions and the offline library for
local models, each of Vabrik's own tools, Pi's own connections for local agents, commits on a model's own branch, opening runnable files, notes shown to sub-agents, project instruction files for cloud programs.

A project's architect may run commands, like the model of a chat without a project; a dispatcher and a role may only with "run" set (the owner, 26 Dec
2026: an architect said it could not build an app, on a PC that can). A role that the owner adds in the window or on the phone starts with "run", in
sight, and one named like a judge with "read" (`starts_as`, 28 Dec 2026), which may run commands only in the copy it judges in (rule 41); a role that comes without a word about it (a file, another PC) only reads. Each command waits for the owner's card unless a rule of theirs allows exactly it;
git commits, pushes and network commands of git, credentials and Vabrik's own state stay out of reach. A model that may run commands is told what the PC can build with and in
which folders that is (`src/kit.rs`; `%LOCALAPPDATA%` in place of the account's name), so a cloud model learns it too. It is told to ask before a command
downloads or installs anything.

Commands of a model run in Git's bash: the PC's own Git for Windows, or the one that comes with Vabrik (`src/gitbash.rs`). Never
in `System32\bash.exe`, which opens Linux, where none of the paths above mean the same. What Vabrik starts itself (a project's tests, a tool in the terminal)
finds Git's bash under the name `bash` too: where Windows' own would come first, or there is none, Git's folder stands in front on the PATH of what Vabrik starts.

The setup proposes a folder inside the user's own one. A new folder anywhere else is made for this account, Windows and the
administrators alone (`src/rights.rs`): at the top of a drive Windows lets everybody who uses the PC change files, so another account could
exchange the program or read the chats. Where that cannot be done (a drive without rights, a folder that is a link) the setup says so at its end.
A Vabrik in a folder that another account made is not proposed, and updating one is answered with a warning.
The small update file (`Vabrik-update.exe`) goes the same way, checksum and all. It works only on a Vabrik that was set up completely, and looks for every part
that it leaves out before it exchanges a file (`fits` in `src/install.rs`); it touches neither the Start menu nor Windows' list of apps.

Removing Vabrik (`src/remove.rs`; Windows' list of apps starts `vabrik.exe --remove`) deletes only what is in the list of that file, inside its
own folder. It goes through no link, refuses a folder that was not set up by the installer or holds source code, and keeps chats, models and
sign-ins (those of the browser for websites too) unless each was named. Files it does not know, and projects in `app\workspace`, stay. What the setup file brings must be in that list
(`installer/make_test.py`). Tests use folders of their own and `--no-shortcut`: never the real Start menu, never the real list.

Max mode (`src/maxmode.rs`) switches off what starts with Windows, the way Task Manager does it, and restarts. It is started by a press at the PC only: no
phone, no model and no command line can. How everything stood is written down before the first change (`state\max.json`), and the way back does exactly that
backwards, also by `Back to normal.cmd` when Vabrik does not start, and before Vabrik is removed. What protects the PC and what Windows needs is never
offered and never closed (`GUARDS`); no part of a program that has a window open is closed, and nothing out of Windows' own folder (`to_close`); the restart is not forced, so a program with unsaved work can hold it up. Where
Vabrik's changes to Windows' settings would stay in another app's private copy, nothing is switched. Tests have a branch of the registry and folders of their own.

A question beside the work (`src/aside.rs`) goes to the chat's own model and to nobody else, through the same check of place and secrets as a message; it has no
tool, and what it says changes nothing. Whatever would change the work of a model that has to be stopped for it waits for the owner's press. What was answered goes
along with the owner's next message, marked as Vabrik's words; `/btw` never does. Gemini answers in an empty folder whose gate refuses every tool.

What the owner writes while a model works (`src/queue.rs`, `extensions/steer.mjs`) goes through the same check as every message before it leaves; one that is held
back stands in the queue again. Claude's and Codex's own programs take it in. For Gemini its gate gives the words as the answer to the next step, which is done after
that. Devin gets them behind the result of its next tool, under a mark made anew at every start and named only in its instructions, so that a file or a page cannot
pass for the owner. Test: part `MID`.
A command that goes on in the background because the owner wrote keeps the time limit and the folder it was started with, passed its rules and its card before it began, and ends with
Stop. What it printed comes to the model as a tool's result and never as the owner's words, through the same check as every result; Claude may read the one file its own program
names for it: that very command's own file, never a link. A model that ended its turn meanwhile, or whose command ran into its time limit, is told only that, in words marked as Vabrik's. Only what a person
wrote goes in at once; what Vabrik sends by itself (a repair with a reviewer's words, a hook's result, a task of the clock) waits for a turn of its own.

19. **Paid services** (`src/service.rs`, `src/ui/serviceui.rs`) are off until the owner adds one with a key of their own, at the PC.
    - **The key** is typed by the owner, locked for this Windows account (`app\state\service\keys.dat`, as the key of rule 16), and in no
      other file, log, answer, export or setup file. The window and the phone hear only that there is one. It goes to the one address it
      was given for: https, a name on the internet, no redirect followed, no cookies; with another address it has to be typed again.
    - **The agent never gets it.** It is Pi, as for a model on this PC, and all it knows is an address of Vabrik's on 127.0.0.1 and a pass that is good
      for one chat and one model. Vabrik lets only questions to that model through, not the service's files or account.
    - **Every request is looked at on its way out**, not only the owner's message: may this folder and this project go to a paid service, is one of
      them switched off, is there a secret in what is new since the last request (a card asks; No sends nothing), is the month's limit reached.
      So what a tool read, and what a summary says, is checked too. What the owner keeps back is left out from then on, and the chat goes on without it. Pictures are read for words; one that cannot be read does not go.
    - **Money:** every service has a limit for the month, and a model without a price is not taken. Each answer is counted by the service's own numbers, or
      estimated when it is cut off; at the limit nothing more is sent. It is Vabrik's count, and one answer can go past the limit, so the bill can be a little higher.
    - For a project all paid services are one switch and one entry in its boundary ("A paid service").
    Tests: part `SERVICE` of `--selftest` with a stand-in on this PC; a real key is never used in a test.

The / commands (`src/commands.rs`) are the owner's: a model's text is never read for them. A project's own (`.claude/commands`) are read as words and shown as
"from this project"; nothing in them runs, and none can take the name of one of Vabrik's. To say how far a download is, Vabrik asks the server that a
step already talks to for the file's size, once, and only for a download that is running (`src/far.rs`).

The tutorial's practice model (`src/practice.rs`) is a server on 127.0.0.1, there only while the tutorial runs. It has prepared answers and no access to
anything: what it asks for goes through the same cards and rules as with any model, in the practice project's folder. The tutorial presses nothing for the
person, and what signs in, downloads, pairs, costs or restarts is only shown.
It runs beside the model that is loaded and takes nobody's place: no queue, no swap. When the tutorial ends, the next chat begins where, and with
the model, it would have before.

A question from a terminal (`src/ask.rs`, `src/onpath.rs`, `cli/`) comes through a named pipe that only this Windows account can open, never over the network.
It is a chat like one in the window, with the same rules: a folder that stays on this PC, the secrets check, the cards, the asking first. With nobody at the
terminal a card is a no; a yes to what looks secret is given only in the window. A program that Vabrik itself started for a model gets no answer there, and
neither does anything it starts, so no model can ask another one past the owner. Keys, sign-ins and the end of a Vabrik with a window are not to be
had through it.
Vabrik on a terminal's screen (`src/termdesk.rs`, `cli/src/tui`) uses the same pipe and the same refusals. It may ask for what a paired phone may, through the
phone's own functions and their checks, without a phone's voice, notices and files, and it needs the ticket of a screen that is open at that moment. Because it
is this PC and no other device, it also shows projects that are hidden on other devices and folders that stay on this PC, and it names files by their place;
that holds for the thread that serves the terminal and ends with its request, so a phone sees no more than before. A letter answers a card or a question only when it has
been in sight for a moment and the letter does not come out of the middle of a word, one card for one press; "always" tells its rule and asks once more. What a
card does not have room for is said on it. A change to Vabrik itself and Auto+, for one chat or for all, take the
whole word "yes". What looks secret can be let go once, as on a phone, never always. `vabrik yes` shows the card and asks a person at a terminal, and does not work for these two.
Nothing a model, a file or a page wrote reaches the terminal as a command to it (its colours, title, clipboard): control characters are taken out.
Tests: part `TERM` of `--selftest`, and `cli/src/tui/tests.rs`.
What does not hold: any other program that runs as this Windows account can ask too, as it could already read the chats and start the models by itself.

20. **Subagents of a chat** (`src/subagents.rs`) work on the model the owner chose for them, never on one a model asks for. That model has to
    be allowed where the chat works (`may_answer`, `may_hear`): it is asked when it is chosen and again at every call, so a folder or a project
    that was closed since gets no company's model. They know their brief only, have the chat's freedom and no more, only read unless the call
    says that they may change files, and every change goes through the owner's card as the chat's own do. They have no subagents. A task that
    one declined is handed on only by the owner's own list (rule 3). What goes to a company is looked at and written down as for a role of a team.
    A role of a team can have them too, on the model the owner chose on the Team page: allowed for the project when the role is saved and again at every call. They
    work in the worker's own copy, may do no more than the worker, never read the project's folder as theirs, and end with the worker, by Stop too. What they change is
    part of the worker's work and waits for Apply with it; one of theirs on a model marked always verify locks the whole of it until the owner has looked.
    Tests: part `SUBS` of `--selftest`.
21. **Vabrik's own new versions** (`src/renew.rs`) come from its releases on GitHub and from nowhere else, and only when the list of the release carries the
    signature of a key that is not on GitHub. The program knows the public halves of two such keys (`installer/release-key-1.txt`, `-2.txt`): the everyday
    one, and a spare for the case that the first is lost. So whoever gets into the GitHub account can take a release away, but give nobody a program.
    Nothing of the list is looked at before its signature was; an older or the same version is never taken; the file has to have the signed size and SHA-256,
    and is compared again right before it starts. Asked are github.com and its file servers, over https with the certificate checked; sent is a plain
    request without an account, a cookie or anything about the PC. Not on a metered connection, and not when the owner switched it off.
    The old program files stay until the new program has shown its window; if it ends before that they come back, and that version is not tried
    again by itself (`by_itself` in `src/install.rs`). One that was held up by something that passes (another Vabrik still open, a full drive) is tried at the next start. A copy that the setup file did not make is left alone.
    Tests: part `RENEW` of `--selftest`, the unit tests of `renew.rs` and `an_update_by_itself_...` in `install.rs`.
22. **On Linux** (`src/os/linux*.rs`) every rule here holds as on Windows; what enforces it there is the kernel instead of Windows:
    - *Paths.* Linux tells `Keys` and `keys` apart, Windows does not. What somebody MAY open is compared letter by letter (`inside`, `same_path`); what is
      KEPT from them (this PC only, key files, Vabrik's own folder) is compared without regard to case (`under`, `kept`). So a wrong case never opens
      anything and never slips past a lock.
    - *Auto* asks about every command in `/`, `/etc`, `/usr`, `/var/lib` and the other folders of the system, in the home folder itself and in one that
      holds it (`no_auto` in `src/freedom.rs`), as it does in `C:\Windows` and the user's folder. A place in a command is anything that begins with `/`, `~` or
      `$HOME`; `/dev/null` is none, nor what `sed` and `awk` look for between two strokes (`abs_paths`, `no_patterns` in `src/rules.rs`).
    - *The guards of the makers' programs* (`extensions/gemini-gate.mjs`, `shared.mjs`, `devin-hook.mjs`) read a place as this PC does: `/etc/x` and
      `file:///etc/x` are outside the project, `Keys` is another folder than `keys` when something is let in and the same one when it is kept out.
      `test/guards_test.mjs` starts them as those programs do and tries every way out it knows, on both systems (also a unit test: `the_guards_hold_here`).
    - *Keys in pictures.* The words in a picture are read by the PC's own tesseract, in two ways at once: its usual one sees nothing on a page with a single
      line (`words` in `src/linux/media.rs`). Like ffmpeg it runs in a closed room of its own: Vabrik starts it, never the process that opened the file. Without tesseract no picture that a tool made goes to a company's model. Test: part TOOLS, "a picture that
      shows a key".
    - *A file a model named* can be moved away on Linux while a tool reads it. What is open stays the file that was looked at and allowed, and the small
      program for tables is given that open file, not its place (`held_at`).
    - *The closed room* for documents, pictures and films (`linux_room.rs`) and the place for models on trial (`updates/jail_linux.py`): Landlock says which files the
      program may open, a filter for calls (seccomp) leaves it no network, no other program and no look into one, limits hold its memory. The program does this to
      itself before its first own line and cannot take it back. A kernel that lacks one part: it is not started, and that is said.
    - *What is locked for the Windows account* (keys of paid services, the push key) is encrypted with a random key in `~/.local/share/vabrik/lock`, which
      only the account can read. That guards against a copied or synced folder, as on Windows, not against a program that runs as the owner.
    - *PowerShell on Linux* takes a `\` for a `/`, which is a sign of its own in bash: *Auto* asks for every command with both.
    - *Vabrik's own folders* (`app/state`, `app/sessions`, `app/logs`, `state`) are closed to every other account at each start, wherever Vabrik lies
      (`only_mine`): on Linux a new file would otherwise be readable for everybody.
    - *The door for a terminal* is a socket in a folder only this account can enter, and the kernel says which program is at the other end.
    - *What Vabrik starts ends with it*: a small program of its own (`--watch-over`) sees to it, also after a crash.
    - *https* is spoken by the Node beside Vabrik (`extensions/https.mjs`), certificates checked; address, key and words reach it through its input, never
      among its arguments, where every program could read them.
    Tests: the unit tests of `util.rs`, `rules.rs` and `linux*.rs`, the same parts of `--selftest` as on Windows, `updates/linux_test.py`.
23. **A question of a model is no permission** (`src/question.rs`, `ask_owner`). No rule and no mode answers it, Auto+ neither: only the owner
    does. The answer goes to the model as their word and opens or allows nothing. Roles, chain steps and subagents have no such tool. The
    question and its choices come from a model, so they stand in the card as text and are never carried out.
24. **Going back** (`src/points.rs`) writes and deletes files in the owner's folder, so only the owner starts it, in the window, on their phone or in
    the terminal; no model has a tool for it. What changes is named first, and it can be undone until the next message. The points are kept by a git
    of Vabrik's own in `state\points`: the owner's repository, its index and its hooks are never touched, and nothing outside the chat's folder
    is written, through a link neither. A chat that stays on this PC shows its files' names on no phone. A file that no point holds (too large, left out
    by `.gitignore`, or put there by somebody else since) is neither deleted nor written over: it is named instead. What Undo needs is written down
    before the first file is touched.
    Tests: the unit tests of `points.rs`; part `BACK` of `--selftest`.
25. **The owner's own command** (`!`, `src/shorts.rs`) runs as the owner, in the chat's folder, without a card, so no model can bring one about: there
    is no tool for it, and what a model writes is never read for the sign. It comes from a person at the window, at the terminal version (which nothing
    that Vabrik started can open) or on a paired phone; from a phone never in a folder that stays on this PC, nor with a place in one in the command (`a_command_from_a_phone_names_no_private_place`). The same holds for `@`, `$` and `#`: only
    what the owner sends is read for them. What a command said goes to the model with the owner's next message, and through the check for secrets like
    everything else. A likely next message (`src/suggest.rs`) only stands in grey in the empty box: Tab or a tap puts it there, nothing sends it but
    the owner, and one that begins with a sign or with `/` is thrown away. A company's model makes one only for a chat it answers itself.
    A file of secrets is not offered by name on another device, and a chat of a folder that stays on this PC, or one in which such a folder came up, can be named only in a
    chat of such a folder. From such a chat no `/topic` begins with a company's model. A skill is words for the model and gives it no leave: every command it brings has its card as before.
    Tests: part `BACK` of `--selftest`, "signs" and "next message"; the unit tests of `shorts.rs`, `skills.rs` and `suggest.rs`.
26. **What every chat knows about the owner** (`src/toolbox/mind.rs`; Settings, About you) is told as information, never as an order that changes what a model
    may do. A model adds to it only with the owner's own words of that chat as proof, and only about the owner; nothing a file, a page or another model
    said gets in. No key and no password is taken. What was noted in a folder that stays on this PC is kept apart and told only there; what the owner
    said to a model on this PC is not told to a company's. A chat with the tick "Don't remember this chat" is told nothing of it, adds nothing, and is
    found by no other chat. The owner reads, changes and deletes every line, and one switch stops models from adding. It goes through the same check as
    all standing instructions before it leaves. "Undo" under a line that took the place of another brings that one back.
    **Their taste** (`src/toolbox/taste.rs`) is a part of it and follows all of this. A line needs the owner's own words too; it may put them in other
    words, but not say the opposite. When a model of this PC reads for it, it gets the owner's words alone: no answer of a model, no page and no file,
    so none of them can plant a taste; nothing is started for it. The lines are told beside the chat, never in it, as a help and not as an order; the
    owner's message is never changed, and under it stands what was told, with a press that leaves it out. A project can be left out as a whole.
    Switched off (Notes, on the PC and the phone, or under a message), it is off as a whole: nothing is learned, what waited to be read is dropped, no
    model is told a line of it or asked to keep one, and none can keep a taste as an ordinary note. What was learned stays unread until the switch is
    on again, or goes for good with "Delete all of it".
    Tests: part `BACK` of `--selftest`, "memory"; part `TASTE`; the unit tests of `mind.rs` and `taste.rs`.
27. **The folder of a chat** (`src/place.rs`, `src/phoneplace.rs`). A chat never leaves a folder that stays on this PC, neither for another folder nor for
    a copy, and a chat with a company's model never comes into one; a paired phone gets nothing of such a folder. Only the owner moves a chat, commits,
    pushes, starts the tests or brings a copy's work over: there is no tool for it. A chat may work in a copy of its own (a git worktree under
    `state/worktrees/chats`): in that one folder it may write as it may in its own, and nowhere else in Vabrik's files. The copy's work never goes over a
    newer edit of the owner's, and ending a copy says first what was not brought over. "Always allow" in a chat holds for that folder and that kind of
    command only, stands in the panel with a button that takes it away, goes along into the folder's copy and back, and is never offered on a card that
    must be asked each time. A project made from a chat allows the company whose model has read the folder already, and no other.
    Tests: part `BACK` of `--selftest`, "always here", "copy", "move", "folder" and "project".
28. **A rule said in passing** (`src/toolbox/ruled.rs`, `project_rule`) is an order that every role is told unasked, so it comes from the owner alone: only
    in a chat the owner talks in, never from a role that another model briefs; only with a sentence of theirs in that chat, which Vabrik looks up itself; and
    every telling word of the rule stands in that sentence. What Vabrik puts in front of a message (what a command or a hook printed, a skill, a note) and what it sends
    itself are none of their words (`only_what_the_user_wrote_is_theirs`). It holds no link and no secret and gives no permission. What was said to a model on this PC is
    told to no company's model until the owner saves the line themselves. The chat shows it at once with Undo. Tests: part `TOOLS`, "Rules:".
29. **Pictures a model looked at** (`src/seen.rs`) lie beside the chat in Vabrik's own folder, at most 150 MB for a chat, and go with it when it is deleted. A phone
    gets none from a chat in a folder that stays on this PC. Test: part `BACK`, "pictures".
30. **A PC without a screen** (Linux, `vabrik box`, `src/boxpc.rs`, `cli/src/boxpc.rs`): Vabrik runs there as a service of its person, and a code for a
    phone can be shown in a terminal. It is the only way to a code besides the window, and all of this must hold: this Vabrik was started to stay
    (`--serve --stay`; one with a window, or one that a question started, refuses), the program that asks is none that Vabrik runs (the kernel says
    which one it is), and it is the one in front in a terminal, so a script, a job or what runs behind a person's back gets none. The code works as in the window: once, for 5 minutes, three tries. Without a word from
    the person it listens only on an address of a home or office network, never by itself on one that the whole internet reaches. `box sign-in` starts
    the maker's own sign-in program in that person's terminal, and gets Claude's or Codex's first when they say yes: Vabrik names the file, sees nothing
    of what is typed, and asks that program afterwards only whether it is signed in. Keys are pasted in the window alone. A new version goes in as
    everywhere (as told above for releases: signed list, size, checksum), once nothing has been at work for ten minutes or with `box update`; it takes the place
    of the service's own program, is started once to see whether it does, and is taken back when it does not. Test: part `TERM`, the checks that begin with "box".
31. **Tasks that the clock starts** (`src/timed.rs`). A schedule only sends a message, and what follows is an ordinary turn: the same cards, rules, checks for
    secrets and folders that stay on this PC. It has the permissions its chat or project has at that moment, never those from when it was planned. A model
    (a chat's own, or a project's architect; no role, subagent or step of a chain) plans by itself only in Auto and Auto+, and then the chat shows it with
    Undo; else the owner is asked each time, with the whole task on the card. A model changes and removes only what a model planned. A turn that the clock
    started plans nothing, so nothing can multiply unseen. The message is marked, is shown as sent by a schedule, and never counts as the owner's own words
    (for memory, rules in passing or anything else that rests on them), nor as the answer to a question: with one open, or a card waiting, the run is left
    out. Never closer than 15 minutes, never two runs of one task at once, at most 20 planned by models in one place, three failures in a row or three hours
    of work stop it. A phone or terminal sees and changes only those of chats and projects it is shown. Test: part `BACK`, the checks that begin with "timed".
32. **Pull requests that finish themselves** (`src/pullfix.rs`; the owner, 28 Dec 2026). A project has four steps: wait for the owner (the start), open,
    open and repair, do everything. The last is asked about before it is on, in the window with a question and on a phone with a second tap.
    *Repairing.* It is ordinary work of the team: a task on the board, a copy that begins at the pull request's branch, the merge queue, the project's tests,
    the look for secrets and the architect's sign-off, then one more commit on the same branch by a plain push. Never a forced one: when somebody pushed
    meanwhile, the host refuses it and it stays here. Only the words of the account that opened it and of owners, members and collaborators of the
    repository reach a model, and the ends of logs of failed checks. All of it is a quote that says it is not the owner; it never counts as the owner's words, and
    a file or chat named in it with @ is not taken along. What others write is only counted. A repair that leaves a place where nobody chose between two
    sides is not pushed. Three repairs in a row that do not help, and it is the owner's.
    *Merging.* By press or by itself, only what is open, has passed every check there, carries no wish for changes and fits, and only the very commit that was
    looked at (`--match-head-commit`). The repository's own rules decide in the end and are never got round (no `--admin`). By itself also only what the architect signed
    off and this project's tests passed on, whose newest commit is Vabrik's own, on which nobody of the repository wrote something that no repair
    answered, and with at least one check there or tests here. What the owner pushed over a warning, and so everything that changes what the host runs by itself, is merged only
    by their press. A project that stays on this PC has none of it. Afterwards the folder follows only when nothing in it would be overwritten.
    *A chat without a project* (`src/chatpull.rs`) opens one only by the owner's press, with the same look for secrets as Push. Repairing and merging by themselves are two
    switches of each single one, both off at first. There the chat's own model repairs, in the folder; Vabrik runs the folder's tests, commits and pushes. What does not pass stays
    in the folder with the reason, and goes away only by the owner's press. A folder that stays on this PC has none of it.
    Without a repository host, the last step means: signed-off, tested work goes into the folder and is committed there, those files alone.
    Test: part `RULES`, the checks after "gh is asked only to look and to open", and part `BACK`, "a chat's pull request".
33. **Hooks** (`src/hooks.rs`; the owner, 28 Dec 2026). A hook is a command of the owner's own that runs by itself at a set moment: with the owner's rights, without a
    card, whatever the mode, as `!` does (rule 25). So only the owner makes one, changes one or switches one on, and only at the PC: in the window, or in a terminal on it.
    No model has a tool for it; a paired phone sees them, with whatever looks like a key made unreadable, and may only switch one off. Nothing is ever taken from a folder by
    itself: hooks that lie there for Claude Code are listed, and one runs after "Use this one", as long as its text there is the one the owner saw. A hook for everywhere never
    runs in a folder that stays on this PC, because it may send something out; such a folder needs one of its own, and one of a folder above it does not count. A list of
    hooks that cannot be read is told and never written over. What a hook starts may have been written by a model (a test, a
    script of the project), as with the project's test command: the page says so. A model gets what a hook printed only for the first message of a chat or where the owner ticked
    it, as a program's output behind bars, without what looks like a key, and at most three times in a row; that message is never taken for the owner's words.
    Test: part `BACK`, the checks that begin with "hooks:".
34. **Connected services** (`src/connect.rs`; the owner, 28 Dec 2026). Vabrik talks to services of the owner's that speak the Model Context
    Protocol, for every model; a model gets one tool, `apps`, and never an address, a key or a pass.
    - Only the owner adds one, signs in and removes it, in the window. A phone may switch one off. No model has a tool for any of that.
    - The pass is locked for this account (`state\connect\keys.dat`), stands in no list, log, export or setup file, and goes to the one address
      it was made for: https (without it only on this PC), no redirect followed, no cookie kept. A service names the addresses for its sign-in
      itself: they must be https and may not point into this PC or the home network. The way back is a door of this PC that is open for that
      one sign-in; an answer counts only with its `state` and the right issuer, and PKCE is insisted on (Microsoft's page does not say that it
      knows PKCE; Vabrik sends it there all the same).
    - What a model sends there leaves this PC. So there is none in a folder or a project that stays on this PC, nor in a chat that works above such a folder or in which one came
      up (asked once more after the last card; the same holds for rules 38 and 40), a project begins with none, and
      everything passes the check for secrets and stands in the records under the service's name. A yes to a key counts for that one service in
      that chat: another service, or the model's maker, is asked about anew.
    - A tool counts as reading only if the service says so and its name does not say otherwise (`delete`, `send`, `create` ...). A card asks:
      in Manual for everything, in Edits and Auto for what changes something, in Auto+ never. "Always allow" is kept for one thing one service can
      do and ends when the service gives it other words; what sends, deletes or pays has no such button on its card, only on the
      Connectors page. A role that may only read gets only what reads.
    - What comes back are words from outside: told as information, not instructions, without letters that nobody sees, held to the room there
      is. No link in it is followed, no picture shown. As with every page of the web, words can still talk a model into something: its cards
      are what stands in the way then.
    Test: part `LINKS`, and the unit tests in `src/connect.rs`.
35. **Skills** (`src/skills.rs`; the owner, 28 Dec 2026). A skill is a text with instructions. A model gets one tool, `skill`, that lists, reads and saves them.
    - A skill allows nothing: a command or a change that it asks for goes the way of every other one, with its card.
    - Models find the owner's own and Vabrik's by themselves. Those that came with a folder may be written by other people: they are left out until the owner
      switches that on for this folder. Written with `$` and its name, any of them is the owner's word.
    - A model saves one only after a card that shows all of it, in every mode but Auto+; the version before is kept, and Undo stands in the chat: it takes back
      what that one call saved, and only while the skill still reads as it was saved then. A model never changes one that came with a folder or a plugin. What it reads beside `SKILL.md` lies inside that skill's folder and is text.
      A `SKILL.md` of the folder that is a link out of it, or to a file of keys, is not read.
    - What goes to a company's model passes the check for secrets, as with every tool. A phone and a schedule can save none.
    Test: part `SKILLS`.
36. **Plugins** (`src/plugins.rs`; the owner, 28 Dec 2026). Only the owner adds one, in the window, from a folder or a .zip on this PC; Vabrik fetches none.
    - It is copied into `state\plugins`. Nothing in it runs because it was added: skills and commands are words, each hook and each connector starts with a press on that
      one, with its command or address in sight. A newer copy takes the older one's place, and its hooks are off again.
    - From an archive come ordinary files below their own folder: a name that leads up, to a drive or to a stream stops all of it. No links, at most 3000 files and 100 MB,
      counted while unpacking.
    - A connector that would start a program on this PC is shown and not used.
    Test: part `SKILLS`, the checks that begin with "plugins:", and the unit tests in `src/plugins.rs`.
37. **"I don't write code"** (`src/nocode.rs`, `android/src/plain.rs`; the owner, 29 Dec 2026). One switch under Settings, About you, off at first; `/nocode` for one chat. It
    widens two things, and its text names both: a chat works by itself, and in a project made out of one question (or on "Do everything", as before) work that the
    architect signed off goes into the project's folder and is committed there. Everything else holds as it did.
    - **"Works by itself"** (`src/alone.rs`). One mode in place of Manual, Edits and
      Auto, for every chat whose owner does not write code and for the roles it sends out. It holds of itself while the switch is on and is never written into a
      chat: with the switch off, what the owner chose is there again. Vabrik reads the command as Auto does, with every reason against it and not only the first:
      - what Auto lets go goes, and deleting goes too where "Go back" brings all of it back. Looked up for each command: the last point has to hold every file that
        was there before the message. What a build makes again does not count.
      - what goes beyond the chat's folder is refused without a card: other folders, Windows and its settings, other programs, containers, git's settings, commands
        that cannot be read, and Vabrik's own files. The model hears why. A reason that `WHAT` in `alone.rs` does not know is refused.
      - putting something online, sending, working on another computer, signing in, installing for the whole PC and deleting for good are asked, one at a time, with
        the command in sight. Two such things in one command are refused, so that no question hides a second one.
      - it is not there where Auto is not there (folders that stay on this PC, the home folder, other computers): every step asks there, as in Manual.
      - a rule the owner made for a project counts first, as in every mode. Auto+ stays the owner's own press, and no switch gives it.
      Like Auto it is trust in the model, not a wall: what a program does that the model wrote is not seen.
      Test: the unit tests in `src/alone.rs` (`every_reason_is_known` fails when a new reason is not sorted), and part `NOCODE`.
    - With a repository host nothing goes by itself. A test command that is set has to pass; only a project without one goes by the architect's word.
    - A card's plain words are Vabrik's own reading of the command, never the model's description of it. The command waits behind "Show the command" only where
      Vabrik read all of it and none of it deletes, sends or fetches a program to run; all else stands there openly, warnings always do. Cards of rule 23, the
      secrets check and Vabrik's own files look as they do everywhere.
    - A project out of one question works with the model of the last chat and the company behind it, and no other.
    Test: part `NOCODE`, and the unit tests in `android/src/plain.rs` and `src/nocode.rs`.
38. **"Use this PC"** (Settings, Permissions: "Programs on this PC"; `src/screen`; "i agree with this approach"). A chat's model works in the programs on
    this PC. Windows only, off at first; only the owner switches it on, in the window. A phone or a terminal sees it, stops it and switches it off.
    - For chats and architects, never for a role, a schedule's own run on another PC, or a chat whose folder stays on this PC. One chat at a time.
    - Manual and Edits ask before each call, with all its steps in words. Auto asks once per program and chat, and each time before something is sent, bought or
      deleted, or where a button's name does not say what it does. Auto+ asks nothing.
    - Closed in every mode: Vabrik itself, Windows' windows for signing in and for permissions, password managers, consoles and system tools, the Run box, and
      programs that run as administrator. It works only in a window that a step named, never in whatever happens to be in front.
    - A model cannot write into a password box. Vabrik types a saved sign-in itself, only into the program file it was saved for, never into a browser. The sign-ins are
      locked for the Windows account (`state\screen\keys.dat`), stand on no page, in no log and in no answer. Codes that are used once stay the owner's.
    - Where a program gives Windows no names for its buttons, the words are read off a picture of that one window, with Windows' own text recognition. The picture stays
      in memory and goes to nobody; boxes that Windows knows as password boxes are painted over first. Such a word counts as a button's name for what sends, buys or deletes.
    - What is read in a window is told to the model as information, not as instructions. A window that names a folder that stays here is not shown to a company's model.
    - It waits while the owner uses mouse or keyboard, stops when the PC is locked, and ends with Esc twice or a press on the bar that stands at the top all the time.
    Test: part `SCREEN` (on a desktop of its own that nobody sees), and the unit tests in `src/screen`.
39. **"Run in the cloud"** (`src/cloud.rs`; stays on this pc" stuff for
    that project"). Claude does a task on its maker's computers and works with the project's files from GitHub. Per project, off at first.
    - Only the owner switches it on, in the window, after a warning that names what it ends, who gets what, and that it cannot be called back. A phone sees the mark and
      cannot switch it. While it is on, a cloud with the company's name stands on the project, on this PC and on the phone. One press ends it.
    - A folder that is locked to this PC never gets it. Whatever takes Claude out of the project ends it too: "This PC only", a playbook that brings other rules, or
      Claude switched off. Allowing Claude again does not bring it back; only the switch and its warning do.
    - Switched off, a run that is just starting is stopped as well, and Vabrik does not look after the runs that are there. They go on at the maker until they end; the
      page says so.
    - What leaves this PC is the text of a task, looked through for passwords and keys first; it stands in the list of what left before it goes. Files go only by the
      owner's own push: a run starts when what git knows of the folder is exactly what GitHub has. New files that were never committed stay here: the owner reads their names
      first and decides (for a worker of the team the chat names them). The offer of Claude's program to upload a folder is always refused.
    - Nothing of this PC is lent to a run: no connectors, no commands, no hooks (Git's own hooks of the project neither). Any question of Claude's program but "Trust
      this folder?" for the project itself ends it.
    - A new chat in the cloud says no to what cannot go along: files of this PC, "Don't remember this chat", subagents, a style.
    - Its chat is fetched into a copy of the project that belongs to Vabrik, never into the owner's folder. No project settings are read there and nothing is sent.
    - What it changed is handled like a worker's work: a copy and a branch of its own, merged and tested beside the folder, and into the folder only by Apply (or by
      the project's own setting "By itself"; the chat's mode alone never does it, rule 54). It is always marked as a cloud run's. A model marked always verify stays locked here too, and where nobody
      knows which Claude it was, one such mark on any Claude locks it.
    - A role of the team may have places there (`src/cloudwork.rs`). The owner gives them, a number for each role, and only while the switch is on; in "I don't write
      code" the switch gives one to each role that writes with Claude, and the warning says so. The architect then sends a task there by itself. Everything above
      holds for that too: the brief is looked through and listed, the folder must be exactly what GitHub has, and the work comes into the folder only by Apply.
      The brief names no folder of this PC. Stopped here, a run goes on at the maker, and what it did is not fetched unless the owner writes to it.
    Test: part `CLOUD` (with a stand-in for Claude's program and a bare repository in a folder), and the unit tests in `src/cloud.rs` and `src/cloudwork.rs`.
40. **"Let models use websites"** (`src/web`; the owner, 28 Dec 2026, item 24 of the agreed list). A chat's model works on websites, in a browser window that Vabrik
    starts for it. Off at first; only the owner switches it on, in the window. A phone or a terminal sees it, stops it and switches it off.
    - The browser is the one on this PC with a profile of its own (`state\browser\profile`): nothing of the owner's own browser is in it. Vabrik talks with it over a pipe
      that no other program can reach, never over a port. It ends with Vabrik.
    - For chats and architects, never for a role or a chat whose folder stays on this PC. One chat at a time, together with "Use this PC".
    - Manual and Edits ask before each call, with all its steps in words. Auto asks once per site and chat (a yes to a site covers what is below it: gist.github.com for
      github.com, never the other way round), and each time before something is sent, bought or deleted, also where Enter would do it or the page asks by itself.
      Auto+ asks nothing. What such a button is called is one list for programs and websites (`screen/shut.rs`): whole phrases ("Confirm and pay", "Yes, delete it"), never a
      word anywhere in a name. "Accept", "Agree" and "Confirm" are judged by what stands around them; for cookies they are free. F5 opens the address anew and
      never sends a form a second time.
    - A yes is for the site it was given for: before each press and each key the page itself says where it is, and that is held against the site of the yes, not against
      the tab, which may have moved on by itself. Right before each press, and after a card, the thing is looked at once more: if it is gone, covered or called something else, nothing is pressed.
    - Every press goes through one function (`run.rs press`): buttons, menus, entries of lists, switches, links. A button without a name is asked about as well,
      also where Enter would press it (not in a search).
    - Closed in every mode: every address but http and https, an address with a name or password in it, sites that keep passwords, and the ports on which Vabrik itself
      listens, whatever name stands in front of them. A page that led there by a detour is not shown to the model, not even its title.
    - No model writes or types into a box for a password, a one-time code, a card or an account, and what stands in one is never told. Such a box is known by its kind,
      its label and its name, and stays one when the page shows the password. No keys go into a part of the page that another site has put there. Signing in, and the
      question whether a person is there, are the owner's.
    - A chat sees and uses the tabs it opened, or that its pages opened: never one of the owner's or of another chat.
    - What is written into a page, and every address, is looked through for passwords and keys; what is found is asked about without showing it (not in Auto+).
    - While a model works there a page can put no file on this PC, and none is taken from it. Otherwise the browser asks the owner where to save.
    - The page is read in a world of its own that the page's scripts cannot see or change, and told to the model as information, not as instructions. Its own words are marked line by
      line, so that they cannot pass for a button or for a word of Vabrik's.
    - One call of a chat at a time, here and in the programs: a second one side by side would take the Stop away from the first. Stop is heard while a page hangs.
    Test: part `BROWSE` (two small servers of its own on this PC, nothing of the internet), and the unit tests in `src/web`.
41. **Judged before it goes in** (`src/judged.rs`; the owner, 29 Dec 2026). In a team with a judge, every finished piece with code in it goes to the judge before
    the merge queue. It gets a copy of its own, made from the piece's branch, and may run commands there with the same cards as any role; the copy is
    thrown away, so nothing it writes reaches the branch, the folder or the queue, and its record stays one that only reads (so the owner's switch for the web of reading roles holds for it, not the one of roles that run
    commands). It gives no right to
    anybody: a judge only keeps work out. A REJECT keeps Apply locked until the work has changed or the owner overrides it; an APPROVE on the same files does
    not lift it. Without a verdict nothing goes in by itself. What the judge is sent passes the same check for secrets, and the judge is a model
    the owner put into the team, so the project's boundary holds for it. The switches ("Judge every piece of code", and "runs tests" at the role) are the
    owner's; no model has a tool for them. Tests: "judged: ..." in part `ARCH`.
    **Clearing copies** (`src/tidy.rs`): only a copy whose work is in the folder and wholly on its branch goes, never one that is waiting, rejected or at
    work, and only inside `state/worktrees`. The branch stays.
42. **Tests run by themselves** (`src/tested.rs`, `src/finds.rs`; the owner, 29 Dec 2026). When a worker is done, Vabrik runs the project's tests on its files, in every
    permission mode and without a card, before a judge looks at the piece; the merge queue runs them again on the merged result unless it has seen those very files.
    This is code a model may have written, run as the owner with the network in reach: the owner decided it for every mode, and the page says it. What bounds it:
    - Which command runs is the owner's own, or one of the fixed forms in `finds.rs`, chosen by which files lie in the folder. Since 0.2.8 there is one more: where the
      owner lets the architect set up its team (rule 45), it may name the command too. A model that
      writes such a file decides what the tests do, not what is started. A folder whose name a shell could read as more than a name is left out.
    - In a folder where Auto is not there (one that must stay on this PC, Windows' own folders, Vabrik's) nothing that was found runs: only the owner's own command does.
    - Packages a website needs are fetched only where the chat that sent the piece out would not be asked about it (Auto and above, and never in a project that stays on this
      PC). Elsewhere they are used if somebody has fetched them already.
      An own command that is a website's (npm, vitest and the like) gets them in the same way, and not in a folder of the line above.
    - It runs with the clean environment (no keys, no sign-ins of Vabrik's), a time limit, and ends with Stop and with the app. What it started and left running ends with it.
    - It gives no right: what passes still goes to the judge, the queue and the owner's Apply. What was broken before a piece does not hold that piece up, and is said.
    - What a run leaves behind in a worker's copy is removed from there and nowhere else, before the piece is written down and before what failed goes back to the worker.
    The switch "Test by itself" is the owner's; no model has a tool for it. Tests: "tested: ..." in part `ARCH`, and the unit tests of both files.
43. **The game kit for Godot** (`src/gamekit.rs`, `updates/gamekit.py`; the owner, 30 Dec 2026) is code of others that this PC fetches and models may then run.
    - It comes only after somebody pressed "Get it" in the window at this PC. No model, no phone and no other PC can order it; a phone can only switch on what is there.
    - Its four parts have fixed addresses, sizes and checksums. What does not match is deleted and nothing of it is run. It lies in a folder of its own, needs no
      administrator, and changes nothing outside: the PATH is only that of the programs Vabrik starts, and there the kit stands last, so it takes no name from another program.
    - Its guide, its examples and its tools may be read in every permission mode without a card, by every model that may read files. That is the only thing outside of a
      chat's folder that is open to all. Not open is what it builds for the projects (`.toolchain`, but for Blood's own library): that holds other projects' code.
    - A line of commands that goes there (`cd <examples> && find. | head`) needs no card in Auto either, if every part of it only looks and all it names lies in the
      kit's open part or in the project (`kit_look` in `src/freedom.rs`).
    - Nobody changes the kit without a card, in any mode. Without one it is started, copied from, or looked at with a tool from a short list that can do nothing
      else (`peeks`); any other command that names it asks.
    - Microsoft's C++ build tools are got by the person: `cpp-tools.cmd` opens in sight, names Microsoft's terms and waits for the key. Vabrik presses nothing in it.
    Tests: `updates/gamekit_test.py`, part `GAMEKIT`, and the unit tests `the_game_kit_is_read_without_a_question_and_never_changed_without_one` (`src/freedom.rs`) and
    `the_file_for_microsofts_build_tools` (`src/gamekit.rs`).
44. **Deleting a model** (`updates/away.py`, `src/away.rs`; the owner, 30 Dec 2026). Until then Vabrik deleted only model files that it had fetched itself. Now a person can
    delete any model of this PC, in the window or on a paired phone.
    - Only a person's press does it, and a second one that says how much goes. No model has a tool for it, no schedule and no update does it.
    - Only files that lie below the folder `models` go, looked up as they really lie: through a link nothing outside is touched. A model whose file is elsewhere only leaves the list.
    - A file that another model of the list names anywhere stays, also when it is only a helper there. A file that no model names stands at the end of the list, with a button of its own.
    - Beside the model's own files only a licence, a readme and checksums go, and a folder that is empty then. Other files in it are somebody's and stay.
    - A model at work is not deleted; one that is only loaded is unloaded first. If a file is in use by something else, nothing is deleted and the model stays in the list.
    - A phone names a model by a key without meaning, never by a place, and is told no place.
    Tests: `updates/away_test.py` and the self-test's part UPD ("a model is deleted only by its own row, and never while it is at work").
45. **The team that sets itself up** (`src/autoteam.rs`; the owner, 30 Dec 2026). Where the owner switches it on for a project (off in projects that exist), its architect
    names the roles, their models, their numbers and the test command with one tool, `team_plan`, and changes them while the work goes on. What it cannot do, in code:
    - A paid service, another PC, a role's place in the cloud, the permission mode, or the limits of a plan. The tool has no part for them. A folder that stays on this PC
      keeps its local models and gets no test command. Another company comes in by the owner's word or press only (rule 52).
    - Touch a role that the owner set or changed, bring back one they took out, or replace their test command (also not after they emptied it), unless the owner's own message
      names the role and what is to happen with it: then its model changes, and nothing else of it. Whose a role is, is decided
      where a roster is saved (`autoteam::hand`), not by what a model, a file or a playbook says of itself.
    - Go past the table of Quick, Good and Best (roles, copies, how strong a model, how hard it thinks), or leave a team that can change files without somebody who looks at it.
    - In Manual and Edits nothing changes before the owner's yes to a card that shows all of it. In Auto a card comes when the test command is one that Auto would ask about,
      and from the seventh change of a day on. In "Works by itself" and Auto+ such a command is refused and the architect hears why: it would run later in every mode, so
      the modes above Auto read it as Auto does. One with git in it, or with signs that Windows' own shell reads differently than Vabrik (' # ^ % and some \), never counts
      as read. A yes holds for what stood on the card: if the team, the companies or the choice changed meanwhile, nothing is done.
    - The owner's own changes on the Team page are saved at once and have an Undo too (`team_back`): only the window calls it, every role that comes back is looked at as when it is
      saved, it does nothing once anybody changed the team since, and it brings back whose a role was, so that Undo does not make the architect's roles the owner's.
    - Every change stands in the chat and on the Team page, with Undo, which never takes back what a person did after it. Only the lead of a project has the tool: no worker, no dispatcher, no subagent, no other PC.
      (Part `AUTO`, the unit tests of `autoteam.rs`.)
46. **A model that Vabrik chooses itself** (`src/ladder.rs`, `src/stepup.rs`; the owner, 30 Dec 2026). "Vabrik chooses" picks one with a chat's first message; stepping up gives
    a piece of work that keeps failing to a stronger one. For both holds, in code:
    - Only a model that may answer in that place anyway: the same check as for one chosen by hand (`may_answer`), or the project's own list of companies (`autoteam::models`). So a folder
      that stays on this PC gets a model of this PC, and a company that is switched off gets nothing.
    - Never a paid service, Devin, another PC or the cloud.
    - Never because a model declined. A refusal is final here as everywhere; what happens then is only what the owner set for it (rule on declined tasks, `src/passon.rs`).
    - Words of the message decide by fixed rules. No model is asked, so a page or a file cannot talk Vabrik into another one.
    - In sight each time, with who it was and why. A choice by hand wins and lasts. Stepping up is a switch of the owner for each project, off unless the architect sets up the team, and
      happens once for a piece (twice at "Best"). A playbook cannot switch it on.
      (Parts `CHOOSE` and `ARCH`, "stepup:", the unit tests of both files.)
47. **A plan that another maker's model reads** (`src/second.rs`; the owner, 30 Dec 2026). The owner's last words to the architect and the pieces of its plan go once to a model of
    another company, before anything is built.
    - Only a company that the project may use anyway and that is not switched off there. So a folder that stays on this PC, or a project with one maker, sends nothing. Never a paid
      service, Devin, another PC or the cloud. The same check of what goes out as for every other role.
    - The reader can only read, in the project's folder, as a role with "read" can. What it says reaches the architect as an opinion and starts, changes and approves nothing.
    - If it declines, nobody else is asked. No answer within three minutes: it is stopped, and the work goes on.
    - Once for each message of the owner, in sight in the chat. A switch for each project, off unless the architect sets up the team (Good and Best).
      (Part `SECOND`, the unit tests of `second.rs`.)
48. **Two makers for one piece** (`src/twomakers.rs`; the owner, 30 Dec 2026). The architect may mark one piece; the role's own model and a strong one of another maker build it at the
    same time, and one work is taken.
    - The second maker is one that the project may use anyway and that is not switched off there, never a paid service, Devin, another PC or the cloud. It gets the role's rights and no
      more, a copy of its own, and the same check of what goes out. With one maker, or in a folder that stays on this PC, every piece is built once.
    - A refusal stays a refusal: when one of the two declines, the other one's work is not used in its place, and nobody else is asked.
    - It costs about twice as much and says so before it starts: at most one piece for each message of the owner. A switch for each project, on by itself only where the architect sets
      up the team at "Best".
    - Once one of them is done with good tests, the other gets as long again as that took, and at least ten minutes. Then the one that is done is taken; nothing is stopped sooner.
    - Only the work that was taken goes to the judge, the merge queue and the folder, by the rules that hold for every piece. The other one stays on its branch.
    - The model that compares them can only read. It is told no names and reads both twice in turned order; what it says counts only when it says the same both times.
      (Part `TWO`, the unit tests of `twomakers.rs`.)
49. **An exam for a model** (`src/exam.rs`, `exam/`). Ten small jobs with made-up files that come with Vabrik; a program checks each work.
    - Only by a press at the PC, with a second press where it uses a company's plan. Never by itself, never from a phone, never for a paid service, Devin or another PC.
    - The jobs run in folders made for them, as a role of a project that is in no list and is gone afterwards. Nothing of the owner's goes along: no taste, no notes, no files.
    - Nobody sits beside it: whatever would ask is declined. What the model wrote is run by the check in that folder, as a role's tests are.
    - A declined job counts as not done, and nobody else is asked. What came out stays on this PC (`state\exam.json`).
      (Part `EXAM`, the unit tests of `exam.rs`.)
50. **The team writes the brief itself** (`src/fillin.rs`). From a few words the architect writes what the project will be, and how a person sees that it works.
    - Taken without a press only where the owner let the architect set up the team, in a chat on Auto or higher. In Manual and Edits it stays a proposal that waits for a press.
    - Never over words of the owner: once they wrote, changed or accepted a brief, every later one is a proposal, in every mode. Only the project's architect can do it, no role and no
      dispatcher.
    - In sight in the chat, with "Change" beside it, and in the brief's history. It opens no company, no cloud, no permission and nothing that costs extra.
      (Part `AUTO`, "brief: ...", the unit tests of `fillin.rs`.)
51. **The result is tried out before "done"** (`src/played.rs`). When the architect signs off the last open piece, a model that built nothing of it uses the result once.
    - Only a company that the project may use anyway and that is not switched off there, else the architect's own model. Never a paid service, Devin or the cloud. It gets the owner's last
      words, the brief and the steps, past the same check of what goes out as every other role.
    - It works in a copy that is thrown away and changes nothing. A page is opened by our own closed browser without a network; what has to be started is started by the rules that hold for a
      judge who tries things out (`src/judged.rs`).
    - If it declines, nobody else is asked, and the work is signed off without it. No answer within ten minutes: it is stopped. What it says is information for the architect and starts nothing.
    - Once for each message of the owner, twice at "Best". A switch for each project, off unless the architect sets up the team (Good and Best).
      (Part `PLAYED`, the unit tests of `played.rs`.)
52. **A company comes into a project by its owner's word** (`src/byword.rs`; the owner, 31 Dec 2026: who wrote "hire Astra" was sent to a page at the PC, and a phone had no way at
    all). Until then the ticks under "Where work may run" were the only place. Now an order in the chat does it, or one press on a question. What holds, in code:
    - The program reads the word, never a model. Only what a person typed counts: the last four messages of that chat, and what they typed as the answer to a model's question.
      They are kept as they left the person's hands (`person_send`, called only by the message box, the phone and the terminal), not read back from the chat's file: a worker's report,
      a file, a page, a schedule, a hook, a line of a change, what is quoted, and the text Vabrik puts in front of a message are not among them. After a restart, what stands in the
      chat's file can name a model, never order one; the same holds for an answer that they only picked from a model's list.
    - Without a card only on an order that leaves no doubt ("hire Astra", "use ChatGPT Astra as the judge"), for the role it was said for, in Auto and above. A question, a no, a
      condition, a name that is also an everyday word, or a later message with a doubt makes a card. Manual and Edits have their card anyway.
    - Always with a card: a project that has only models of this PC so far, Devin (some of its plans count by use), a company that the owner took out or switched off, and a project in
      which a model lately declined a task: nobody else gets it in silence.
    - Never: a folder that stays on this PC, a paid service, another PC, the cloud, a company nobody is signed in to.
    - What a yes means stands on the card and on the question: whose model it is, and that this company gets the tasks it works on and the files it reads here. A yes holds only for exactly
      that question. It stands in the chat as the first line, in the project's list of what was sent, and Undo takes the company out again with its role.
    - By hand (a role, the architect, a chat; at the PC and on a paired phone) the same question comes in place of a refusal. No request of a model reaches it.
      (Unit tests of `byword.rs` and `autoteam.rs`, the parts `AUTO` and `PHONE`, window part TEAM.)

53. **What a role made opens from its card on the owner's phone, also when the role is over** (`src/made.rs` `made_find`, `phone_made_page`; the owner, 31 Dec 2026). A role's chat is in
    no list once it is over, so its files said "unknown session". They are looked up in the role's own chat now, and, once its copy of the folder is cleared away, as the same file in the
    project's folder; what is nowhere any more says so. Nothing else became reachable: only files that an answer of that chat names and that lie where such files may lie, never from a folder
    that stays on this PC or a project hidden on other devices, a page only in the reader without a network and only with what lies in its own folder, no secret place.
    A dot of the timeline leads to its chat (`src/spot.rs`) by the same two questions: may this device see the project, may it see the chat. (Parts `ARCH` "judged: a page ...", `PHONE`.)

54. **Finished work goes into the folder by itself in Auto, Auto+ and "Works by itself"** (`src/mqueue.rs` `way`, `mq_goes_in`).
    Until then every finished branch waited for the owner's Apply unless a project was set otherwise, although the architect of such a chat may change the same files itself. What holds, in code:
    - The mode of the chat that handed the work out decides, and only where the owner has chosen nothing. "When I press Apply" and "By itself" (the project's Settings page, at the PC and on
      the phone) hold in every mode, and so does "By itself, with a commit", which a project made out of one wish has: there it is the architect's sign-off that lets a piece in.
    - It is the same way as before: merged onto the folder's state, its tests and the hidden checks passed, the judge's APPROVE where the team has a judge. A REJECT, a model marked always verify
      that nobody has reviewed, and failing checks keep it out.
    - Not by itself: what a company's cloud made, a repair of a pull request, anything in a project that stays on this PC, and nothing in Manual or Edits.
    - Nothing of the owner's is overwritten. A folder that changed since is taken as it is: the work is merged onto it and tested once more (three times at most), and where both changed the same
      lines it goes back to its task. The same now holds for a pressed Apply, which used to end in a refusal. A file that has the new content already counts as applied.
    - Rounds of improvement (`src/rounds.rs`) go only where work goes in like this. A round gives nobody a right they did not have, hands nothing on that somebody declined, and nothing of a project
      that stays on this PC goes to a visitor. The owner's Stop, a pause and "Enough after this round" hold.
    (Part `RULES`: "merge queue: nobody chose ...", "Apply: ..."; part `ROUNDS`.)
55. **Several accounts of Claude's** (`src/accounts.rs`), all of them the person's own. Anthropic's own way: each account has a CLAUDE_CONFIG_DIR of its own. The first stays where it always was (`state/claude`), each other one is beside it
    (`state/claude-<id>`, six letters or digits). What holds, in code:
    - Rule 6 holds for each: the person signs in, in Claude's own program, by a press in the window. No sign-in is read, moved or copied. When a chat goes on with another account, the one file with
      that conversation is copied to it by its name, and nothing else of the folder. The new folders are as closed to models, rules and cards as the first
      (`the_folders_beside_the_first_are_as_closed_as_it_is`), and removing an account removes its own folder only.
    - Work goes to no account that the person did not choose for it. The most special choice counts: the role's, the chat's, the project's, the one for new chats. An account that is signed out or gone
      is said so, and no other one takes its place.
    - "Go on with another account when a plan is used up" is off at first, and says that Anthropic's rules do not name it. On, only an account that is ticked for this project (for chats without a
      project: in the list) steps in, only when Claude's program said that a limit of the plan is reached, only where that account's own numbers show room, and each at most once for a message. Never
      after a refusal, a flagged message, a ban, a busy server, missing credits, a spending limit or a sign-in that ended (`only_a_plan_that_is_used_up_is_heard`): those stay with rule 3. The other
      account gets what the first one had, so nothing leaves for another company, and the list of what was sent names the account.
    - No model has a way to any of it: there is no tool, and a change of a project or a team by a model brings none (`no_model_has_a_way_to_it`). A phone can choose, switch and tick; it cannot add, name,
      sign in or remove. An e-mail address is on no page, in no log and in no file of Vabrik's.
    - A list that cannot be read (`accounts.json`) counts as "only the first", and is not written over.
    (Part `ACCOUNTS`.)

## What needs no guarding

So that nobody adds it: the owner reading, changing or deleting their own things; a local model reading the project it was
given; a role editing its own copy of the folder when the owner allowed it; which model is good enough for a task (suggest, do not forbid).

## Never in git, in a setup file, in a log or in a chat

Server keys, `auth.json` and other sign-ins, the keys for paid services and connected services, `app\state`, pairing keys, the relay's setup line, the key file for
Google's push service and the phones' addresses there, the keys that sign a release (`state\release`; whoever has one can give every Vabrik a program to
run, and with both lost none takes an update any more), the phone app's signing key
(`android\keys`; losing it means phones cannot update), chats, and anything from a confidential folder. `installer/make.py`
searches its own files for such names and texts and stops; if it does, remove the cause, not the check. The setup file
brings work of others (AMD's libraries and the small model with its engine among it): their licence texts come along, `LICENCES.txt` says where they are, and
`installer/make_test.py` fails when a library of AMD's has none, or when one that is built in is missing in `installer/licences-libraries.txt`.

## Known gaps (say so; do not claim more than this)

- A project's tests are code a model may have written. They run as the owner, with network access and without a card (rule 42), in projects that stay on this PC
  too; only in folders that must stay on this PC does nothing run but the owner's own command.
- "Use this PC": what sends, buys or deletes is known by what a button is called, in English and German. A program in another language,
  or one whose words are read wrongly off its picture, may do such a thing in Auto without the extra question. The same holds for a button on a website. A picture without a word cannot be pressed at all.
- What a cloud program finds by itself (a search that prints a secret) is scanned only after it was sent.
- A random secret without a known form is missed where a word before it says checksum ("sha256: ...", "etag"), and about one in 300 of 24 letters reads like words.
- Codex's own tools are switched off through its settings and that is checked before every run (one of them, `config_tools`, is off as Codex
  comes and no setting it takes on its command line, so that one is only checked: were it on, nothing would be sent; another, `unified_exec`, says "on"
  whatever it is told since 0.180 and is offered only together with the shell, so there the shell's own answer counts); that it runs nothing without a question
  goes along with each conversation, and Codex must say it back before anything is sent; the program itself is trusted
  to keep to them. If it uses one anyway, the turn is stopped, after the fact.
- Devin's own tools (files, commands, the web, the screen) are shut three times over, in a settings folder made for each run and deleted after it (one that a sudden end left, at a start of Devin a day later): by deny
  rules, by a guard that Devin asks before every tool call and that lets only Vabrik's tools and Devin's own to-do list through (`devin-hook.mjs`), and by the adapter, which stops
  the turn when another tool starts or when the guard left no mark (`devin-rpc.mjs`; self-test part DEVIN). Nothing is sent when the program does not
  name that settings folder as its own. The program itself is trusted to keep to its rules; a tool of its own that starts all the same is stopped after the fact.
  It never runs in the project's folder: there it would run the hooks and take the settings that the project brings along (`.devin`), without a question (tried with
  3000.18.13). It runs in an empty folder of Vabrik's (`state\devin\room`) and is not started when something lies in it; the project's `AGENTS.md` is handed over
  by Vabrik, only where the owner lets such files in.
  What Devin's program reports about its own use to its maker is not known to be switched off: no switch for it was found (28 Dec 2026).
- A push that a model makes in a chat without a project, by the owner's card or in Auto+, is a plain `git push`: Vabrik does not look through it for secrets first.
- In Auto+ nothing is held back: what the check for secrets sees is told after it was sent.
- A pushed branch makes the host run the repository's own checks on it, so code a model wrote runs on the host's machines.
- Gemini's program cannot be told to skip `AGENTS.md` and `GEMINI.md`: they are recorded and scanned, not held back.
- Work sent to another of the owner's PCs carries the git history, and the history is not scanned.
- Before a push only text is looked through: a key in a picture, an archive, a tag's message or a file that Git LFS keeps apart is not found. The owner's own
  scan rules apply here as elsewhere: what does not look like a known kind of key is not found either.
- Linux: programs that come as an archive (the engine, Node, Python) carry no maker's signature as on Windows; they are compared with the checksum that the
  place they come from publishes, and not fetched where it publishes none. Tools that Vabrik calls by name there (git, tar, pdftotext) are the ones of the system.
- This PC's pairing key lies unencrypted in `app\state\nodes`, guarded only by the Windows account.
- A page saved as a file and opened in the normal browser is not cut off from the internet (the app says so when saving).
- A page on the phone is cut off from the network, not from Android: the process it is shown in may still ask Android's own services what
  every app may ask. A page that breaks out of WebView's own sandbox could do that, and read the app's files, the pairing key among them.
- The phone's keyboard is another maker's app and sees what is typed. For codes and keys it is asked to learn nothing; most obey.
- The relay has not run on a rented server yet.
- The memory of a project: the program sees whether a proof stands where the model says, not whether the fact follows from it. A false fact with the
  same words and numbers as its proof is told to later roles, until its line goes or somebody corrects it. Whoever can write code or settings into the
  project can also write a setting that says something false, or a short one that reads like an order (`deploy = "--force"`), and a test can put out what it
  likes; what the user pastes into a chat counts as the user's words.
- Notices through Google: whoever holds the Windows account can open what is locked up there. Google could keep a notice back or bring it late, and sees how often and when
  the owner is told something.
- Learned sounds: a model can give a false reason that sounds right. The checks see whether the user really said it, whether there is a transcript and
  whether it is another recording, not whether a manual says what the model claims. Without the small model for sounds, whether someone speaks is
  told by how the pitch slides: a whisper, or a voice under loud music, can get past that.
- Words in an attached picture are read by Windows' own text recognition. What it misses, a password in handwriting for example, the
  check for secrets misses too.
- Research: a quote proves that the words are on the page, not that the page is right. A sentence that strays far from its quote is
  held back by counting shared words, in English only; the quote stands under the answer so that the owner can compare.
- Look-ups by local models: a question can carry private words that no check knows, such as a customer's name; "Ask me first" shows it
  before it goes. A quote is still other people's text, so a page can put a sentence before a model that can act; that model's cards
  are what stands in the way then. Roles that run on another PC have neither look-up.

A change that touches a fixed rule needs a test that fails without it, and a line to the owner.
