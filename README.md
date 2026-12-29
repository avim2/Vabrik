<p align="center"><img src=".github/pictures/logo.png" width="112" alt="Vabrik's logo: a V woven from threads"></p>

# Vabrik

One window for working with AI models: the ones on your own PC, the ones you have an account for, and the ones you pay by use.
A model can answer alone, or several can work as a team on a folder of yours: one plans, one writes, others check.

![The start page](.github/pictures/home.png)

For Windows 10 and 11, with an app for Android. A version for Linux can be built from the source. Free, under the Apache License 2.0.

## Start

1. Get `Vabrik-setup.exe` from the [releases](../../releases) and open it. Windows warns about new programs that no company has signed:
   **More info**, then **Run anyway**.
2. Pick a drive with room, or a folder.
3. Say yes when it offers to show you around. That takes about 15 minutes, on the real pages, and costs nothing.

**On Linux** it has to be built from the source for now, see [Build it](#build-it). It runs with its window, or without a screen as a service that your phone steers.
Voice, making pictures and the offline library are not in the Linux version yet.

A small model comes along and runs on the processor, so there is an answer before anything else is downloaded.

Newer versions come by themselves: Vabrik looks here once a day and renews itself when you open it. Only versions signed by its maker are taken.
You can switch that off on **Models and updates**.

## What it does

**Any model, side by side.** Local ones with llama.cpp, Claude, Gemini, Codex and Devin with your own account, and DeepSeek, OpenRouter
and other services with your own key and a monthly limit you set. Your favorites stand on top, and every other model of a maker is one arrow away. You can change the model in the middle of a chat.

**Models that fit your PC.** It looks at your graphics card, suggests what fits, tries out the settings and keeps the fastest. Your own model
goes in as a link or a file. Models that make pictures work too.

**Teams.** Give a folder an architect, a coder, a judge, or roles you make up, each on the model you choose. Writers work in their own copy of
the folder. You see every change before it is applied.

**Subagents of any kind.** Tell a chat which model may help. A strong one can think while a cheap or local one reads and reports back.

**For people who don't write code.** Switch on "I don't write code" under Notes. Models then ask what you want, decide how to do it, and tell you
in plain words what you can do now.

**It can use your programs.** Switch on "Use this PC" under More, and a model clicks and types in Word, your mail or your folders (Windows only).
It asks first as the chat's permission mode says, a bar shows what it does, and pressing Esc twice stops it.
It can also use websites, in a browser window of its own that knows none of your sign-ins (Windows only).

**In the cloud, if you want.** A project on GitHub can let Claude work on its maker's computers instead of yours. That is off for each project until you
switch it on, and a mark shows it for as long as it is on, because the project then no longer stays on your PC.

**You decide.** Nothing is changed, run or sent without a question, unless you allow it, per chat or per rule. What goes to a company
is searched for passwords and keys first. A folder can be set to stay on this PC.

**It keeps going.** Work survives a closed window and a sleeping PC. Write the next message while a model is busy, or ask it on the side how
far it is with `/btw`.

**With files and voice.** PDFs, Office files, pictures, sound and film. It can look things up on the web, or offline in a copy of Wikipedia. It can listen and speak, all on your PC.

**By itself, where you say so.** Plan a task for later or for every weekday at nine. Let a pull request repair itself, and merge it yourself or let that happen
too. Have your own commands run after an answer, before a commit, or when something waits for you.

**With what you already use.** Connect Notion, Jira, GitHub and others once, for every model. Add skills, and plugins made for Claude Code. Put two chats side by side, or a chat and its project's board.

**In a terminal.** `vabrik` shows your chats there, with the team, the board and everything that waits for you one Tab away. `vabrik ask "what does this folder do?"` gives one answer, also in scripts.

**On your phone.** The same chats, projects and questions, encrypted from the phone to your PC, with no company between them.

![A project with a team](.github/pictures/team.png)

## Privacy

Vabrik has no account, no server of its own, and sends nobody how you use it. It asks GitHub once a day for a newer version, with nothing about you or your PC. What you write goes to the model you chose, to a service only if you connected one, and nowhere else. What it guards and
what it does not is written down in [docs/SECURITY.md](docs/SECURITY.md), with its gaps.

## Build it

On Linux: Rust (stable), a C compiler, and `cargo build --release --no-default-features`. On Windows, with Rust (stable, MSVC), the Visual Studio 2022 Build Tools for C++, CMake, LLVM (for libclang) and the Vulkan SDK.

```
cargo build --release
cargo test
```

Vabrik works with other programs beside it (llama.cpp, Node, Pi). Install it once with the setup file, close it, and put your `target/release/vabrik.exe` in
place of `desk/vabrik.exe` in its folder. Switch off "Vabrik itself" on **Models and updates**, or the next release takes its place.

`cargo build --no-default-features` leaves the voice out. The phone app is in `android/`, the maker of the setup file in `installer/`. How everything is
tested: [.claude/skills/verify/SKILL.md](.claude/skills/verify/SKILL.md).

## Licence

Apache 2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE). The libraries it is built from: [installer/licences-libraries.txt](installer/licences-libraries.txt).
What else comes in the setup file: [installer/LICENCES.txt](installer/LICENCES.txt).
