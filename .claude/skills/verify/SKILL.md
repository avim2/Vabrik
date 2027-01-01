---
name: verify
description: How to check that a change to Vabrik really works - which test fits which change, how long it takes, what a pass looks like, and what the tests cannot show. Use before saying that any change here is done, and before committing or installing.
---

# Check a change to Vabrik

Run from the working copy (the working copy) in Git Bash. Choose by what was changed; a change in two rows needs both.

| Changed | Run | Takes | Passes with |
|---|---|---|---|
| `updates/*.py` | `py -3 -X utf8 updates/updates_test.py` | 1 min | `ALL PASS` |
| the game kit for Godot: `updates/gamekit.py`, `src/gamekit.rs`, `src/ui/kitui.rs` | `py -3 -X utf8 updates/gamekit_test.py`, the self-test (part GAMEKIT), the window test from stage 2050 | 1 min | `ALL PASS` |
| a model's settings (its maker's, the usual ones, one's own): `updates/maker.py`, `src/sets.rs` | `py -3 -X utf8 updates/maker_test.py`, the unit tests `sets::`, the self-test (part UPD), the window test from stage 600 | 1 min | `ALL PASS` |
| deleting a model, sizes and free space: `updates/away.py`, `src/away.rs` | `py -3 -X utf8 updates/away_test.py`, the unit test `away::`, the self-test (part UPD), the window test from stage 600 | 1 min | `ALL PASS` |
| the team that sets itself up: `src/autoteam.rs`, `src/ui/autoui.rs` | the unit tests (`autoteam::`), the self-test (parts AUTO, ARCH, NOCODE and SWARM), the window test from stage 2090 (and 1750) | 5 min | `ALL PASS` |
| the owner's taste: `src/toolbox/taste.rs`, `src/ui/tasteui.rs` | the unit tests (`taste::`), the self-test (parts TASTE and BACK), the window test from stage 2110 | 3 min | `ALL PASS` |
| the scout: `src/toolbox/scout.rs`, `scout_reader` in `src/toolbox/way.rs` | the unit tests (`scout::`), the self-test (part SCOUT) | 1 min | `ALL PASS` |
| "Vabrik chooses": `src/ladder.rs` | the unit tests (`ladder::`), the self-test (parts CHOOSE and CHATS), the window test from stage 2130 | 2 min | `ALL PASS` |
| stepping up: `src/stepup.rs` | the unit tests (`stepup::`), the self-test (part ARCH, "stepup:") | 3 min | `ALL PASS` |
| a second opinion on a plan: `src/second.rs` | the unit tests (`second::`), the self-test (part SECOND; the stand-in for Codex reads the plan), window stage 2000 | 1 min | `ALL PASS` |
| the look at a page, and what a visitor does there first: `src/toolbox/page.rs`, `src/toolbox/page/` | the unit tests (`toolbox::page`; real browser, no window), `toolbox::tests` (how long the tools' texts are), the self-test (part TOOLS) | 1 min | `ALL PASS` |
| two makers for one piece: `src/twomakers.rs` | the unit tests (`twomakers::`), the self-test (part TWO; the stand-ins for Claude and Codex build it, Claude's other model compares), window stage 2000 | 1 min | `ALL PASS` |
| an exam for a model: `src/exam.rs`, `src/ui/examui.rs`, `exam/` | the unit tests (`exam::`), the self-test (part EXAM), the window test from stage 2150; after a change to a job: its right solution has to pass and works with one mistake have to fail. A real one without the window: `vabrik.exe --try-tools <model> --exam` (uses the plan) | 2 min | `ALL PASS` |
| the result is tried out before "done": `src/played.rs`; a few words become a brief: `src/fillin.rs` | the unit tests (`played::`, `fillin::`), the self-test (parts PLAYED and AUTO; the stand-in for Codex is the visitor), window stages 2000 and 2090 | 1 min | `ALL PASS` |
| the lists of models, and those an account may not use: `src/models.rs`, `src/barred.rs`, the sign-in checks | the unit tests (`models::`, `barred::`), the self-test (part PICK: the stand-ins for Claude, Codex and Gemini say whose sign-in it is, and another one is signed in), window stage 1900 | 1 min | `ALL PASS` |
| where the next piece of a task begins, and what goes along from the board: `src/judged.rs` (`goes_on`), `src/board.rs` (`with_brief`) | the unit tests (`judged::`, `board::`), the self-test (part ARCH, "judged:" and "tested:") | 3 min | `ALL PASS` |
| what a team made that can be tried: `src/checkin.rs`, `src/ui/checkinui.rs`, `android/src/tries.rs`; its page as one text for the phone: `src/onefile.rs` | the unit tests (`checkin::`, `onefile::`, `pause::`), the self-test (parts CHECKIN, PLAYED and PAUSE), the window test from stage 2070, the phone app's tests (`what_can_be_tried`) | 1 min | `ALL PASS` |
| what lies in the game kit: `gamekit/` | `py -3 -X utf8 installer/gamekit.py` (packs it and writes its checksum down), then `py -3 -X utf8 installer/gamekit.py check` | seconds | no complaint. A kit that is public already needs a new number |
| the way to the web of the updater, its certificates: `web`, `fetch`, `trust` in `updates/updates.py` | `py -3 -X utf8 updates/trust_test.py` (needs Git for its `openssl`) | 2 s | `ALL PASS` |
| picture parts: `updates/eyes.py` | `py -3 -X utf8 updates/eyes_test.py` | 10 s | `ALL PASS` |
| any Rust | `./cargo.sh build --release --offline -j 12`, then `./cargo.sh test --offline --release -j 12` | 2 min for the build | `test result: ok` |
| what the app does | `./target/release/vabrik.exe --selftest > shots/selftest.txt` | 6-9 min | `ALL PASS` |
| the same, several parts at once | `QD_TEST_LANE=1 QD_SELFTEST_ONLY=NODES,TOOLS ./target/release/vabrik.exe --selftest`, each run with a lane of its own (1 to 9: its stand-ins get other ports). TL reads what PROJECTS, ARCH, CODEX, RESEARCH, FIX, RULES, EXT and PB recorded, so it goes with them | as long as the longest part | `ALL PASS` in each |
| phone, pairing, relay, and everything a phone may ask for (`src/phone*.rs`) | `./target/release/vabrik.exe --selftest-phone` | 1 min | `ALL PASS` |
| notices through Google (`src/notices.rs`, `src/google.rs`): against a stand-in, never the real service | `./target/release/vabrik.exe --selftest-notices` | 1 min | `ALL PASS` |
| the owner's own files at the real Google, only when the owner or the coordinator starts it | `QD_STATE=<state folder> ./target/release/vabrik.exe --try-notices [phone [card&#124;answer]]` | seconds | `Files: yes`, `Sign-in at Google: yes`, `Sending: allowed` |
| a chat's model, effort and history: `src/chats.rs`, the `*-rpc.mjs` programs | `./target/release/vabrik.exe --selftest-chats` (also a part of the self-test: CHATS) | 1 min | `ALL PASS` |
| the adapters of the makers' programs: `extensions/*-rpc.mjs`, `served.mjs`, `filetools.mjs`, `shared.mjs` | `node test/adapters-test.mjs` (also a unit test: `the_adapters_go_on`), `node test/guards_test.mjs` | 30 s | `ALL PASS` |
| chats from other programs: `extensions/bring.mjs`, `src/bring.rs`, `src/ui/bringui.rs` | `node test/bring-test.mjs`, the self-test (part BRING), the window test (`QD_UITEST_FROM=1050` for these steps alone). Only made-up chats: never the owner's | 1 min | `ALL PASS` |
| commands, context, answers beside the work, max mode, zoom, a full graphics card: `src/commands.rs`, `context.rs`, `aside.rs`, `maxmode.rs`, `src/ui/{slashui,roomui,maxui,wheel,again}.rs`, `src/phoneask.rs`, `android/src/ask.rs` | the unit tests, the self-test (part CHATS holds `selftest_ask.rs`; the phone's part), the window test (`QD_UITEST_FROM=1600` for these steps alone), the phone app's own tests. Never the real max mode: a test has a place of its own |
| the tutorial: `src/ui/tour.rs`, `toursteps.rs`, `src/practice.rs`; any page or control it points at | the unit tests, then the window test (`QD_UITEST_FROM=1200` for these steps alone) | 3 min | `ALL PASS`, and you looked at some of `tour-*.png` |
| `vabrik ask`: `src/ask.rs`, `askname.rs`, `onpath.rs`, `cli/` | `./cargo.sh build --release --offline --manifest-path cli/Cargo.toml --target-dir cli/target`, the unit tests, then the self-test (part TERM) | 1 min | `ALL PASS` |
| paid services: `src/service.rs`, `src/ui/serviceui.rs`; anything a request to a company goes through (`egress.rs`) | the unit tests, the self-test (part SERVICE), the window test (`QD_UITEST_FROM=1300` for these steps alone) | 2 min | a stand-in for the service on 127.0.0.1, only in a test; never a real key, never money |
| Vabrik's own new versions: `src/renew.rs`, `by_itself` in `src/install.rs`, `installer/release.py` | the unit tests, the self-test (part RENEW), the window test (`QD_UITEST_FROM=1400`). For a change to the exchange or the signature also a real one: a program built with `OD_VERSION=0.0.9` in an install of your own takes the newest release |
| how long a role may work: `too_long` and `run_sub_inner` in `src/projects.rs`; an architect beside its team: `src/abreast.rs` | the unit tests (`projects::`), the self-test (parts STILL, ABREAST, REOPEN) | 3 min | `ALL PASS` |
| a chat's subagents: `src/subagents.rs`; how a role is run (`run_sub` in `projects.rs`) | the unit tests, the self-test (part SUBS; for `run_sub` also PROJECTS), the window test (`QD_UITEST_FROM=1300`) | 2 min | `ALL PASS` |
| `extensions/webread.mjs`, `research-rpc.mjs`, `web-find.mjs`, `manual.mjs`, `lookup.ts`, `src/lookup.rs` | `node test/research-test.mjs`, then the self-test (part RESEARCH) | 30 s | `ALL PASS` |
| files in the message box: `src/attach.rs`, `media.rs`, the `*-rpc.mjs` programs | the self-test (part ATTACH), then the window test (`QD_UITEST_ATT_ONLY=1` for these steps alone) | 1 min | `ALL PASS` |
| files in chain mode: `src/chain.rs`, `D:\Vabrik\chain\qchain.py` (outside git; the setup file takes it from there) | `py -3 -X utf8 test/qchain_test.py`, then as for files in the message box | 15 s | `ALL PASS` |
| files from the phone: `src/phonefiles.rs`, `android/src/files.rs`, `net.rs` | the unit tests, `--selftest-phone`, then the phone's screens, below | 3 min | `ALL PASS`, and you looked at `phone-files*.png` |
| voices: `src/voice/`, `updates/voices.py` | the self-test (parts NATURAL and VOICE), then `updates_test.py` | 3 min | `ALL PASS`, and you listened to one |
| Vabrik's own tools for models: `src/toolbox/`, `extensions/toolbox.ts`, and in the `*-rpc.mjs` programs and `shared.mjs` what lists them | the unit tests (`toolbox::`), for tables also `D:\Vabrik\runtime\python\python.exe -X utf8 test/table_test.py`, then the self-test (parts TOOLS and LISTEN); by hand `./target/release/vabrik.exe --tool <folder> <tool> '<JSON>' [--sees] [--picture <file>]`, which is what a model would get. A change in what `apart.rs` opens: try it so on a file that does not lie in the folder for temporary files, where a process with few rights may do more | 3 min | `ALL PASS`; for `look_closer` you looked at a picture it made |
| measuring sounds: `src/listen.rs`, `src/spectrum.rs` | the unit tests (`spectrum::`, `listen::`), then the self-test (part LISTEN); by hand `./target/release/vabrik.exe --listen <file> [from] [to] [--low Hz] [--high Hz] [--with file2] [--picture out.png]` | 1 min | `ALL PASS`, and you looked at a picture it drew |
| the memory for sounds: `src/learned.rs`, `src/prints.rs`, `src/ui/learnedui.rs` | the unit tests (`learned::`, `prints::`), the self-test (part LISTEN), the window test (`voice-learned.png`). After a change to the fingerprint or its lines: the ignored test `measure_the_memory` on a folder of made-up and Windows sounds, and its rates into `src/prints.rs` | 4 min | `ALL PASS`, and the rates are not worse |
| names for sounds: `src/voice/sounds.rs` | the unit tests (`sounds::`; the real model is only tried where it is on the PC), then `updates_test.py` | 1 min | `test result: ok` |
| anything on screen | `./target/release/vabrik.exe --ui-test 'shots' > shots/out.txt` | 15 min | `ALL PASS`, and you looked at the pictures |
| the same in pieces that run side by side | the same command with `QD_TEST_LANE=<1 to 9>` (ports of its own), `QD_UITEST_FROM=<stage>` and `QD_UITEST_WAY=<from:to,from:end>` (the parts it leaves out), each into a folder of its own; `QD_UITEST_CLEAN_PAGE`, `QD_UITEST_CLEAN_SIZE` and `QD_UITEST_CLEAN_ONLY=1` share the walk over all pages among them. Every run ends with lines `BEEN` and `NOT BEEN`: together the pieces must have been everywhere the whole test is | 5-9 min | every piece `ALL PASS`, and no part or page that none of them reached |
| notices outside the window | `./target/release/vabrik.exe --notice-test` shows one real Windows notice | 10 s | you saw it |
| pages made by models | `py -3 test/pagecheck/check.py <new folder>` with `CARGO_TARGET_DIR` set as for the build | | its own report |
| what goes into the setup file, texts that look like a key or an address | `py -3 -X utf8 installer/make_test.py` | seconds | `ALL PASS` |
| setup file, installer | `android/build-apk.ps1` (it stops without the phone app), `py -3 -X utf8 installer/make.py`, then the trial install below | 12-16 min | the files match |
| the small update file (`HEAVY` in `installer/make.py`, `fits` in `src/install.rs`) | `py -3 -X utf8 installer/make.py --update-only`, then onto a folder that an older setup file made: `Vabrik-update.exe --quiet --dir <folder>` | 6 min | the program's files match, all else is as it was |
| engines, model settings, tuning | a run on the real card, below | | measured numbers |

On 25 Dec 2026 the counts were 189 (unit), 168 (updates), 900 (self-test), 423 (window) and 71 (phone). They grow. A smaller number means a
part was left out, for example by a `QD_SELFTEST_SKIP_...`, `QD_SELFTEST_ONLY` or `QD_UITEST_..._ONLY` variable.

## Before you start

- **Others use this PC.** The build and the tests need most of the processor, and a run with a real model needs the whole
  card. Look for a running `llama-server` or game, and ask whoever is using the PC.
- Do not build while a test runs: the test uses the program you would replace.
- The window test opens a real window on the owner's screen. It does not touch their mouse or keyboard.
- Windows does its maintenance at 2 am (updates, a restore point). A window test at that minute once waited over 40 s for a program to start.

## Reading the result

- `grep ^FAIL shots/out.txt` lists what failed; a failed window step leaves a picture `shots/fail-*.png`.
- Find out why before running again. A check that passes only sometimes is a fault, in the app or in the test.
- For a change on screen, open the pictures in `shots/` and look: overlaps, cut words, wrong colours. Look at a light palette as well.
- A new behaviour needs its own check, and that check must fail without the change.

## The phone app

It has its own Cargo project (`android/`), with tests of its own: `cargo test --release --offline` there, and in `android/pack` (what packs the
APK; it also writes and checks the app's few Java classes, and compares every name of Android's that the app uses with the SDK). `cargo build --release --offline` there makes the simulator. Then
`./target/release/vabrik.exe --phone-demo '<folder>' --sim '<path of vabrik-phone-sim.exe>'` pairs it with a desk of made-up
projects and saves its screens at 412 x 915; `--sim control` does the same with the window of a PC that controls another one. It picks files
by itself (`--pick` stands in for the system's picker) and sends them. `android/build-apk.ps1` makes the APK. The simulator cannot show what
only Android does: the file and photo pickers, the camera, notices, the keyboard, emoji, sharing, the page viewer. For those there is
`android/build-apk.ps1 -Lab -Keys <a folder of your own>`: `out/lab.apk` shows a screen with every kind of text field and a button for each of them
(`android/src/lab.rs`), and writes what happens to the phone's log (`adb logcat | grep LAB`). Try it on a phone or a virtual device with a real
keyboard app: a misspelled word must be corrected, a tapped suggestion must replace the word, and nothing may be lost or doubled when you type
fast, turn the phone or leave the app and come back; a finger held on a word must choose it and offer Cut, Copy, Paste. The
field for a code must put the keyboard into its private mode every time (Google's shows a hat), and the next ordinary field out of it, with
and without closing the keyboard between them. After a fresh install the first tap answers Android's question about notices. Never on a virtual device that belongs to other work, and never with real texts.

Every screen in every state, without a PC and in half a minute: `vabrik-phone-sim.exe --state <empty folder> --show <folder>
[--width 1180 --height 800]` (`android/src/show.rs`; made-up content). Look at the pictures: cut words, a sheet whose buttons are cut off, a
box that does not grow with its text were all found this way. A new screen or state gets a scene there.

An older app must go on working with a newer desk, and the reverse: the demo also runs with the simulator of the last version, or with the last
`vabrik.exe` and the new simulator, which then leaves the screens with files out.

## With a real model

The tests above use a stand-in model. `--live-test <folder>` and `--live-test2 <folder>` use the real local models. Automatic updates must
stay off during such a run (`updates::HOLD`), or a test can start a download.
For an engine or an option, compare it with what is in use: right answers first, then speed, then a nearly full context. One
fast run is not enough; an option can be fast at one setting and three times slower beside it.

Files to a real model: `--try-files <local|chain|claude|codex|gemini> <card or model id> <question> <file> ...`. `local` starts that card
on this PC, `chain` lets it work on the question as a chain in a tiny made-up program. The others use the owner's subscription, and the files go to that company: use made-up ones.

Vabrik's own tools with a real model: `--try-tools <card or model id> <folder> "<question>" [--project] [--without <tool>|all]...` works in a copy of the folder,
denies every card, and prints one line of JSON: the answer, how it ended, seconds, calls, tokens, and each tool that was used. `--try-tools <card or model id> --tasks <file>` does many
with one start of the model: the file is a list of `{"folder", "question", "without", "project"}`, and each gives one line of JSON. Questions with the same project name share a made-up project and what was remembered in it, so `remember` is measured with two: one that finds something out, one that needs it. With `"subagents": {"provider", "id"}` it is
a chat whose model may hand work to that one (`src/subagents.rs`). A tool earns its place by the same
questions with and without it: right answers first, then tokens, then time.

## Real questions to the Research page

The tests use a stand-in web. For the quality of answers ask real questions, but few: the free services count requests per home
address (Stack Exchange 300 a day, OpenAlex about 100). On 24 Dec 2026 a round of test questions used both up, and Stack Exchange
turned the owner's address away for a while. Leave a source off when it is not what you test, and never loop over questions.

`vabrik.exe --screenshot <file.png> --shot-ask "<question>"` asks one question in the real program with the real model and saves a
picture of the answer. The question stays in the owner's list, so delete it afterwards.

The look-ups of the other local models are tried the same way: `vabrik.exe --try-lookups <card id> "<question>" ...` gives a real model
each question in a chat of its own, with the web on and no cards, and prints what it looked up, what it was given and what it
answered. `without=answers` before the questions leaves that source off, `with=plan` turns the subscription on, and `as-set` uses a copy of the owner's own choices. It uses sessions and settings of its own and deletes them. The graphics card must be free.

## Trial install

`Vabrik-setup.exe --quiet --dir <new folder> --no-shortcut`, compare the scripts with the repo by checksum. Then remove it again with its own
`desk\vabrik.exe --remove --quiet --no-shortcut` (`--chats --models --sign-ins` take those along; without `--quiet` it asks): the folder is empty or gone, and what was named to stay is there. The program inside
differs from the installed one on purpose: it is built without this PC's paths.

## Installing on this PC

1. Commit in `desk-next`, naming each file (`git add -A` would take stray files along).
2. In the installed copy: `git fetch -q ../desk-next main && git merge -q --ff-only FETCH_HEAD`.
3. Only if Rust changed: with Vabrik closed, copy `target/release/vabrik.exe` to `D:\Vabrik\desk\vabrik.exe` and compare with `cmp`.

## Say what was not checked

Name it in the report. Usually that is: a real phone, a second real PC, real Claude, Gemini or Codex runs, a pull request on a
real host (the tests use a folder as the host and a stand-in for `gh`), the PC really going to
sleep, and any graphics card other than the one it ran on.
