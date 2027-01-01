// What the tutorial shows, in order (tour.rs draws it). A step names what is lit up by the key the tests know it by (uitest::probe), says in at
// most two short sentences what it is and what to do, and goes on when it was done. A page that is in no chapter fails a test: whoever adds a
// page adds its step here, and whoever adds a function adds a line to NEWS.
use super::pickui::Fly;
use super::projui::Tab;
use super::App;
use crate::practice;
use crate::util::str_of;
use serde_json::json;

/// where a step is
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    /// where the one before was
    Stay,
    Start,
    /// the chat, the project or the chain that was begun in the tutorial
    Chat,
    Lead,
    Chain,
    Fly(Fly),
    Proj(Tab),
    ForYou,
    Research,
    Updates,
    Own,
    Setup,
    /// the page for a paid service, with one chosen and nothing typed
    Service,
    Bring,
    Notes,
    Timed,
    Hooks,
    Connect,
    Plug,
    Weaves,
    Pcs,
    /// a page of Settings (options.rs), and the page of the first model on this PC
    Set(&'static str),
    Model,
    NewProject,
    Search,
    Max,
}
pub type Is = fn(&App) -> bool;
pub struct Step {
    pub go: Go,
    /// what is lit (tour.rs, lit); nothing: the card stands alone
    pub at: &'static str,
    pub name: &'static str,
    pub say: &'static str,
    /// it goes on by itself when this is so; None: with Next
    pub until: Option<Is>,
    /// what is put ready for it
    pub begin: Option<fn(&mut App)>,
}
pub struct Chapter {
    pub id: &'static str,
    pub name: &'static str,
    /// in a line, for the map
    pub about: &'static str,
    /// it goes on with the practice project of the chapter "team"
    pub project: bool,
    pub steps: &'static [Step],
}
const fn look(go: Go, at: &'static str, name: &'static str, say: &'static str) -> Step {
    Step { go, at, name, say, until: None, begin: None }
}
const fn act(go: Go, at: &'static str, name: &'static str, say: &'static str, until: Is) -> Step {
    Step { go, at, name, say, until: Some(until), begin: None }
}
const fn ready(s: Step, begin: fn(&mut App)) -> Step {
    Step { begin: Some(begin), ..s }
}

pub const CHAPTERS: &[Chapter] = &[
    Chapter { id: "chat", name: "A chat", about: "Models, permissions, files, commands", project: false, steps: &[
        act(Go::Start, "pill", "The model", "This button shows which model answers. Press it.", |a| a.pick.open == Some(Fly::Model)),
        act(Go::Fly(Fly::Model), "pick:local/practice", "Pick one", "Models on this PC and models of a company stand in one list. Pick the practice model.", |a| a.pick.next.model.as_ref().is_some_and(|m| m["id"] == json!(practice::CARD))),
        look(Go::Fly(Fly::Model), "think:*", "Effort", "How long it thinks before it answers. More takes longer and is often better."),
        act(Go::Start, "free", "Permissions", "This says what it may do without asking you. Press it.", |a| a.pick.open == Some(Fly::Free)),
        look(Go::Fly(Fly::Free), "fly", "Four modes", "Manual asks for everything. Edits writes files, Auto works alone in its folder. Auto+ never asks."),
        ready(act(Go::Start, "send", "Send", "A message is ready in the box. Press the arrow.", |a| a.tour.chat.is_some()), |a| {
            a.msg = practice::FIRST.into();
            a.tour.chat = None;
        }),
        act(Go::Chat, "allow:", "It asks first", "It wants to write a file. Read what it is, then press Allow.", |a| a.tour_file("garden.txt")),
        act(Go::Chat, "work", "What it did", "All its steps are folded into this line. Press it to open them.", |a| a.tour_open_steps()),
        act(Go::Chat, "room:meter", "Its memory", "This shows how full this chat's context is. Press it.", |a| a.room.open),
        look(Go::Stay, "room:panel", "What fills it", "Everything the model reads with each message, by size. Older messages are summed up before it is full."),
        ready(act(Go::Chat, "plus", "Files and more", "Files, plans, research and talking are behind the plus. Press it.", |a| a.pick.open == Some(Fly::Add)), |a| a.room.open = false),
        look(Go::Fly(Fly::Add), "fly", "Behind the plus", "You can also drop files anywhere on the window. Each model gets them in a form it can read."),
        ready(look(Go::Chat, "slashes", "Commands", "A / in the box lists every command. Keep typing to find one, by its name or by what it does."), |a| {
            a.pick.open = None;
            a.msg = "/".into();
            a.focus_msg = true;
        }),
        ready(look(Go::Chat, "msgbox", "While it works", "Keep writing. The model answers you from what it knows by then, and goes on with its work."), |a| a.msg.clear()),
    ] },
    Chapter { id: "models", name: "Models", about: "What fits this PC, and any model of your own", project: false, steps: &[
        look(Go::Setup, "setuppc", "This PC", "Vabrik looks at your graphics card, memory and drive. What fits comes from that."),
        look(Go::Setup, "setup:model:*|setupnolist", "Suggestions", "Models that fit, with their size. What you tick is downloaded, then measured here to find its best settings."),
        look(Go::Setup, "setupown", "Any other model", "Give a link or a file. You are told if it is too big for this PC."),
        look(Go::Set("models"), "setupbtn", "Your models", "Every model on this PC has a line here. Press one for all about it."),
        // (the list of Devin's models closes: with it open the five do not fit into one light)
        ready(look(Go::Set("accounts"), "sub:claude+sub:gemini+sub:codex+sub:devin+svc:deepseek", "Accounts", "Claude, Gemini, Codex and Devin work with the plan you have, DeepSeek with a key. All of it is optional."), |a| a.pj.devin.open = false),
        look(Go::Set("accounts"), "svcadd", "Paid services", "OpenRouter and others work with a key of yours. You pay them for what you use."),
        look(Go::Service, "setup:svcmodel:*", "What it costs", "Every model shows its price, in dollars for a million tokens. That is about 750,000 words."),
        look(Go::Service, "svckey", "Your key", "You make it on their site and paste it here. It stays locked on this PC and is never shown again."),
        look(Go::Service, "svclimit", "Your limit", "When the month has cost this much, nothing more is sent. /usage says what a chat has cost."),
        look(Go::Set("updates"), "setupterminal", "In a terminal", "Switch this on, and vabrik in any terminal shows your chats, your team and the board."),
        look(Go::Set("updates"), "updcheck", "Updates", "New versions of Vabrik, the engines and your models. Nothing is exchanged without you."),
        look(Go::Fly(Fly::Model), "mode", "Model mode", "It frees the graphics card for a large model. What would be closed is shown first."),
    ] },
    Chapter { id: "team", name: "Your own team", about: "A project with roles you make up", project: false, steps: &[
        act(Go::Start, "newproject", "A project", "A project is a folder with a team of models. Press the plus.", |a| a.pj.dlg.is_some() || a.be.practice_project().is_some()),
        ready(act(Go::NewProject, "np:create", "The practice project", "Its name and folder are filled in. Press Create.", |a| a.be.practice_project().is_some()), |a| a.tour_fill_dialog()),
        look(Go::Proj(Tab::Team), "team:architect", "The architect", "You talk to the architect. It plans, gives out the work and checks it. Press its line to change its model."),
        act(Go::Proj(Tab::Team), "addrole", "The first role", "Everybody else is a role. Press Add a role.", |a| !a.tour_roles().is_empty()),
        ready(look(Go::Proj(Tab::Team), "role:0:name+role:0:job+role:0:perm:run|role:0:name+role:0:job", "The coder", "This one is filled in: a name, what it may do, and one line about its work."), |a| a.tour_role(0, "coder", "write", "writes the page and says what it did")),
        act(Go::Proj(Tab::Team), "addrole", "One of your own", "Roles are not a fixed list. Add another.", |a| a.tour_roles().len() >= 2),
        act(Go::Proj(Tab::Team), "role:1:name+role:1:job", "Your own role", "Give it any name you like. In the line below, say what it does.", |a| a.tour_named(1)),
        act(Go::Proj(Tab::Team), "addrole", "One more", "Add a third role.", |a| a.tour_roles().len() >= 3),
        act(Go::Proj(Tab::Team), "role:2:name+role:2:job", "Your second one", "Name it and say what it does. A critic, a poet, a safety officer: anything.", |a| a.tour_named(2)),
        look(Go::Proj(Tab::Team), "role:2:perm:read+role:2:perm:run", "What it may do", "Read, write, or run commands. Its model, its effort and how many may work at once are here too."),
        look(Go::Proj(Tab::Team), "role:2:remembers", "What it remembers", "On: one chat for all its tasks. Off: a fresh chat for each task, best for a role that judges others."),
        look(Go::Proj(Tab::Team), "addrole", "Saved by itself", "What you change here is saved at once. \"Undo\", beside this button, takes it back."),
    ] },
    Chapter { id: "rules", name: "House rules", about: "Notes, permissions and what leaves the PC", project: true, steps: &[
        look(Go::Proj(Tab::Team), "cat:local/practice", "Notes about a model", "Write down what a model is good or bad at. The architect reads it before it gives out work."),
        look(Go::Proj(Tab::Rules), "begins:all+begins:auto|page", "How much it may do alone", "What every chat of this project begins with. A single chat can still be set to ask more."),
        look(Go::Proj(Tab::Rules), "rules:list|page", "Already allowed", "What you allowed for good. \"Always allow\" on a card adds a line here, and the bin takes it away."),
        look(Go::Proj(Tab::Settings), "queue:modes|page", "A project's settings", "Whether finished work waits for you, how it is tested and judged, and deleting the project."),
        look(Go::Proj(Tab::Memory), "mem:brief", "Memory", "The brief every role gets, and what they found out. You can change and delete all of it."),
        look(Go::Proj(Tab::Egress), "page", "Sent to companies", "Every word that went to a company's model. It is empty here: this project stays on your PC."),
    ] },
    Chapter { id: "work", name: "The team at work", about: "From one sentence to a finished change", project: true, steps: &[
        ready(act(Go::Lead, "send", "Tell the architect", "The order is ready in the box. Press the arrow.", |a| a.tour_ordered()), |a| a.msg = practice::TEAM.into()),
        act(Go::Proj(Tab::Board), "board:columns", "The board", "The architect splits the work, and your roles take it. Each task moves to the right by itself.", |a| a.tour_team_done()),
        act(Go::Proj(Tab::Board), "card:t-2", "A task", "Press it to see its brief, its report and what was changed.", |a| a.pj.board_sel.is_some()),
        look(Go::Stay, "board:detail", "In full", "The report has to have these parts. One with a gap goes back once."),
        ready(act(Go::Proj(Tab::Queue), "queue:apply:", "Take the change", "The coder worked in a copy. Nothing reaches your folder before you press Apply.", |a| a.tour_applied()), |a| a.pj.board_sel = None),
        look(Go::Proj(Tab::Files), "page", "Files", "Every file of the project, and who changed it."),
        look(Go::Proj(Tab::Pages), "page", "Weaves", "Reports, charts and mock-ups the models made. A weave opens in a window without internet."),
        look(Go::Proj(Tab::Git), "page", "Git", "Every change can be taken back. Pushing is your button, or a pull request if you switch it on."),
        look(Go::Proj(Tab::Home), "page", "Home", "Where the project stands, on one page."),
    ] },
    Chapter { id: "chain", name: "Chain mode", about: "A plan with a test for every step", project: true, steps: &[
        ready(act(Go::Fly(Fly::Add), "chainbtn", "Plan it first", "For bigger changes: the model makes a plan, and every step has to pass a test. Press it.", |a| a.tour_planned()), |a| a.msg = practice::CHAIN.into()),
        act(Go::Chain, "page", "It asks itself", "Small questions, one at a time, make a plan that a small model can follow.", |a| a.tour_chain_is(&["plan_ready", "running", "done"])),
        act(Go::Chain, "runplan", "Read the plan", "You can change every step. Then press Run.", |a| a.tour_chain_is(&["running", "done"])),
        act(Go::Chain, "page", "Step by step", "Step 2 fails its test once, so it is thrown away and done again. That is what the tests are for.", |a| a.tour_chain_is(&["done"])),
        look(Go::Chain, "apply|page", "The result", "It was made in a copy. Look at the changes, then take them or leave them."),
    ] },
    Chapter { id: "back", name: "Looking back", about: "Timeline, scores, chats and what waits", project: true, steps: &[
        look(Go::Proj(Tab::Timeline), "tl:lanes", "Timeline", "Who worked when, and what waited for what. Drag along it, or play it again."),
        look(Go::Proj(Tab::Score), "page", "Scores", "How each model did in each role, from your own work. It helps to choose the next one."),
        look(Go::Proj(Tab::Records), "page", "Records", "What was asked, said, sent and measured. Kept for later, nothing you have to look at."),
        look(Go::Proj(Tab::Escalations), "page", "Questions", "Questions a role could not decide alone, and how they were answered."),
        look(Go::Proj(Tab::Sessions), "page", "Chats", "Every talk of every role, word for word, and what a role declined."),
        look(Go::ForYou, "page", "For you", crate::os::says("All that waits for you, from every project. Vabrik also tells you in Windows and on the phone.", "All that waits for you, from every project. Vabrik also tells you on this PC and on the phone.")),
    ] },
    Chapter { id: "tools", name: "More tools", about: "Research, pictures, voice, search", project: false, steps: &[
        look(Go::Research, "resq", "Research", "Ask a question and get a short answer with its sources. With files from Kiwix it works without internet."),
        look(Go::Fly(Fly::Add), "voice:mode|voice:settings|fly", "Talk", "Speak instead of typing, and have answers read to you. All of it happens on this PC."),
        look(Go::Fly(Fly::Model), "fly", "Pictures and videos", "A model that makes pictures or videos stands in the same list. Pick it and write what you want to see."),
        look(Go::Fly(Fly::Model), "helpers", "Subagents", "A model can hand pieces of its work to another one. Choose which, for each chat, and ask for them in your message."),
        look(Go::Search, "palette", "Search", "Finds words in every chat, and every page and command. Ctrl+K opens it."),
    ] },
    Chapter { id: "around", name: "Everywhere", about: "Phone, other PCs, colours, max mode", project: false, steps: &[
        look(Go::Pcs, "phoneshow|nodeslisten|page", "Your phone", "The phone app shows and steers everything here. You pair it once with a code."),
        look(Go::Pcs, "notices", "Notices", "The phone tells you when something waits for you or is done."),
        look(Go::Set("look"), "look:panel", "Colours", "31 palettes, light and dark, and the size of everything. The logo takes the colours too."),
        look(Go::Bring, "page", "Bring chats over", "Chats from Claude Code, Codex, OpenCode or Pi can go on here. They are copied."),
        look(Go::Timed, "timed:new", "Schedules", "Plan work for later, once or regularly. Vabrik sends it to a chat or to a project's architect at its time."),
        look(Go::Set("permissions"), "setfree:manual+setfree:auto|page", "For every chat", "The mode a new chat begins with. Below it: websites, and the programs on this PC."),
        look(Go::Set("addons"), "skillsbtn", "Add-ons", "What makes models able to do more: services you connect, and instructions you saved."),
        look(Go::Connect, "page", "Connectors", "Connect services such as GitHub, Notion or Jira. Every model can use them then, and asks before it changes something."),
        look(Go::Hooks, "hooks:new", "Hooks", "Have your own commands run by themselves, such as a formatter after an answer that changed files."),
        look(Go::Notes, "notes:nocode", "I don't write code", "For people who know what they want, not how it is made. Models then ask, decide how, and show no code."),
        look(Go::Notes, "notes:you", "Notes", "What every model knows about you. In a chat, a line that begins with # comes here too."),
        #[cfg(windows)]
        look(Go::Max, "page", "Max mode", "It restarts the PC with almost nothing else running, for the largest models. A flame shows that it is on."),
        look(Go::Fly(Fly::Foot), "fly", "More", "What you open to work with: research, weaves, schedules, and the chats you put away."),
        look(Go::Set("chats"), "set:find", "Settings", "Everything you can set stands on ten pages. Type a word here to find one, such as voice or tokens."),
        look(Go::Set("chats"), "set:all", "Show all options", "Off: rare options stand behind a line at the end of each page. On: every page shows all it has."),
        look(Go::Set("updates"), "tourbtn", "The tutorial", "It is always here, whole or in parts."),
    ] },
];

/// what is new since a day, for those who know the rest: shown once after the update
pub const NEWS: &[(&str, &[Step])] = &[("2026-12-27", &[
    look(Go::Set("accounts"), "svcadd", "Paid services", "New: DeepSeek, OpenRouter and others with a key of your own, and a limit for each month."),
    look(Go::Set("updates"), "setupterminal", "In a terminal", "New: vabrik ask gets an answer from any of your models in a terminal. Switch it on here."),
    look(Go::Set("updates"), "tourbtn", "The tutorial", "New: a tour through everything, with a project to practise on. It is always here."),
]), ("2026-12-27 b", &[
    look(Go::Fly(Fly::Model), "helpers", "Subagents", "New: this chat's model can hand pieces of its work to any other model. Choose which one here, or write /subagents."),
]), ("2026-12-27 c", &[
    look(Go::Updates, "renew", "New versions", "New: Vabrik renews itself when you open it. Here you see what is new, and can switch it off."),
]), ("2026-12-28", &[
    look(Go::Fly(Fly::Free), "free", "Fewer questions", "New: Auto does the everyday work in its folder by itself. It asks before it sends, publishes or deletes work."),
    look(Go::Fly(Fly::Free), "free", "Never ask", "New: Auto+ never asks, so it can do anything on this PC. It takes two presses."),
    look(Go::Start, "newproject", "Roles remember", "New: a role of a project keeps its conversation. Judges start fresh. There is a switch at each role."),
    look(Go::Fly(Fly::Model), "fly", "Your subscriptions", "New: see how much of each subscription is used. A chat tells you when one is nearly used up."),
    look(Go::Start, "msgbox", "A chat's memory", "New: hold one chat to fewer tokens. Write /context 300k, or press the meter in the chat."),
]), ("2026-12-28 b", &[
    look(Go::Set("permissions"), "policy:app:onDecline", "A declined task", "New: another model can take over what one declines. You choose which, and the chat says who did it."),
    look(Go::Fly(Fly::Free), "free", "Git in a project", "New: on Auto+ a project's models can use git too. In the other modes it stays with your buttons."),
]), ("2026-12-28 c", &[
    look(Go::Set("accounts"), "sub:devin", "Devin", "New: the models of your Devin plan can work here too. You sign in yourself, and choose which ones stand in the menus."),
]), ("2026-12-28 d", &[
    look(Go::Set("updates"), "setupterminal", "All of it in a terminal", "New: type vabrik in a terminal for your chats, team, board and settings. Tab goes from page to page."),
    look(Go::Set("accounts"), "svc:deepseek", "DeepSeek", "New: DeepSeek is listed with the other accounts. Add your own key, and you pay them for what you use."),
]), ("2026-12-28 e", &[
    look(Go::Start, "msgbox", "Going back", "New: /rewind, or the arrow beside a message, takes the chat and its files back to before it."),
    look(Go::Start, "msgbox", "What it changed", "New: a line under an answer opens its changes. Press one of them to say something about it."),
    look(Go::Start, "msgbox", "Questions", "New: a model can ask with answers to tap. Not even Auto+ answers them: they are yours."),
    look(Go::Start, "msgbox", "Signs in the box", "New: type @ for a file or chat, $ for a skill, # to save a note. Press ? in an empty box for all shortcuts."),
    look(Go::Start, "where", "The chat's folder", "New: press the folder's name under the box for its files, git, tests and a separate copy to try things in."),
    look(Go::Start, "msgbox", "Next message", "New: a likely next message stands in grey in the empty box. Tab takes it, and nothing is sent by itself."),
    look(Go::Notes, "notes:you", "Notes", "New: tell every model about you and how to answer, in one place. You can leave single chats out of it."),
]), ("2026-12-28 f", &[
    look(Go::Start, "msgbox", "Talking", "New: click the microphone to start and stop talking. Your words appear as you speak, and you can fix them."),
    look(Go::Start, "msgbox", "Rules in passing", "New: say \"never use this\" in a project's chat, and it becomes a rule for the team. Undo is beside it."),
    look(Go::Start, "msgbox", "Pictures it saw", "New: a picture a model looks at is shown in the chat. How much of your plan is used stands beside the model."),
]), ("2026-12-28 g", &[
    look(Go::ForYou, "page", "Still running", "New: programs a model's command left running, such as a server, are listed here with Stop. /jobs opens it too."),
    look(Go::Timed, "timed:new", "Schedules", "New: have a task done later or regularly, such as every weekday at 9. Models can plan too, and you can undo it."),
    look(Go::Start, "msgbox", "Pull requests", "New: they can be repaired and merged from here, and even by themselves. Write /pr. You set how far they go."),
    look(Go::Hooks, "hooks:new", "Hooks", "New: your own commands can run by themselves, such as your tests after each answer. Write /hooks."),
]), ("2026-12-29 a", &[
    look(Go::Connect, "page", "Connectors", "New: connect GitHub, Notion, Jira and others once, and every model can use them. Write /connectors."),
    look(Go::Stay, "page", "Side by side", "New: hold Ctrl and click a chat or a project in the list to open it beside the open one. F6 switches sides."),
    look(Go::Plug, "page", "Plugins", "New: add skills, commands and hooks that somebody put together, also those made for Claude Code. Write /plugins."),
    look(Go::Set("addons"), "skillsbtn", "Skills", "New: models find your saved instructions by themselves. /skill has a model write down how something was done."),
]), ("2026-12-29 b", &[
    look(Go::Notes, "notes:nocode", "I don't write code", "New: switch this on and models ask what you want to make, decide how, and show no code. For one chat: /nocode."),
    look(Go::Weaves, "page", "All weaves", "New: the reports, charts and small tools of every project and chat are in one list. It is under More, or write /weaves."),
]), ("2026-12-29 c", &[
    look(Go::Set("permissions"), "pcuse:on", "Programs on this PC", "New: models can work in the programs on this PC, such as Word or your mail. Switch it on here. Esc twice stops it."),
]), ("2026-12-30", &[
    look(Go::Fly(Fly::Model), "maker:*|fly", "Every model", "New: your favorites stand on top. The arrow beside Claude, Gemini or Codex opens every model it serves."),
    look(Go::Set("permissions"), "pcuse:web", "Websites", "New: models can also use websites, in a browser window that knows nothing of your own. Switch it on here."),
    look(Go::Proj(Tab::Git), "cloud:card|page", "In the cloud", "New: for a project on GitHub, Claude can do tasks on its maker's computers. It is off until you switch it on here."),
    look(Go::Proj(Tab::Settings), "swarmrow|page", "Big rounds", "New: ask the architect for many at once. A card first shows how much of your week is used, and where it stops."),
]), ("2026-12-30 b", &[
    look(Go::Start, "way:back", "Back", "New: this arrow leads back to the place you were at before. Alt+Left does the same."),
    look(Go::Start, "newproject", "Pause a project", "New: every project has a Pause button. Its team rests, and carries on when you press Resume or at a time you give."),
]), ("2026-12-31", &[
    look(Go::Notes, "notes:nocode", "Works by itself", "New: with this on, chats work alone in their folder. They ask only before something goes online or is gone for good."),
    look(Go::Proj(Tab::Team), "addrole", "Some run in the cloud", "New: once a project may use the cloud, a role that writes with Claude also gets a number for there."),
]), ("2026-12-31 b", &[
    look(Go::Proj(Tab::Settings), "queue:judging|page", "Judged first", "New: a team's judge looks at each finished piece of code before it goes into the folder. Here you can switch it off."),
]), ("2026-12-31 c", &[
    look(Go::Proj(Tab::Settings), "tests:section|page", "Tests by themselves", "New: Vabrik tests each finished piece and sends back what fails. Nothing to set up. Here you can switch it off."),
]), ("2026-12-31 d", &[
    look(Go::Proj(Tab::Settings), "tests:section|page", "Something to try", "New: a card shows what your team made that you can try. The team goes on meanwhile. Here you can let it wait for your answer."),
    look(Go::Set("addons"), "kit:up|page", "Games with Godot", "New: an extra for games where very much moves at once. A project that uses Godot asks you once. Nothing comes before your yes."),
]), ("2026-12-31 e", &[
    look(Go::Set("models"), "upd:space|page", "Your models", "New: see how much room each model takes and how much the drive has left. Delete the ones you no longer want."),
]), ("2026-12-31 f", &[
    look(Go::Proj(Tab::Team), "team:auto|page", "The team sets itself up", "New: the architect picks its helpers for what you want to make. You say how much it may use: Quick, Good or Best."),
    look(Go::Own, "own:text|page", "Pictures and videos", "New: paste the link of most models that make pictures or videos, such as Wan or Krea. Vabrik fetches the parts and tries it."),
]), ("2026-12-31 g", &[
    look(Go::Model, "setsline:|page", "Settings by its maker", "New: each model shows whose settings it uses. Take its maker's with one press, or write your own numbers."),
    look(Go::Model, "setsfast:|page", "Make a model faster", "New: one press tries how far ahead a model can guess, and keeps the fastest way. Its answers stay its own."),
]), ("2026-12-31 h", &[
    look(Go::Notes, "notes:taste|page", "Your taste", "New: Vabrik learns what you like from your own words and tells models what fits. Change a line here, or turn it all off."),
    look(Go::Fly(Fly::Model), "pick:choose|fly", "Vabrik chooses", "New: it picks a model and an effort that fit your first message, says which and why, and you can change it."),
    look(Go::Proj(Tab::Settings), "queue:stepup|page", "Stuck? A stronger one", "New: when a piece fails again and again, a stronger model takes it over. It uses more of your plan. Here you switch it on."),
    look(Go::Proj(Tab::Settings), "queue:second+queue:two|page", "Two makers", "New: another maker's model reads the plan first, and two makers can build the piece that matters most. Each has a switch."),
]), ("2026-12-31 i", &[
    look(Go::Set("models"), "exam:go:|page", "An exam for a model", "New: ten small jobs that Vabrik checks by itself. They show what a model is good at before you give it real work."),
    look(Go::Proj(Tab::Settings), "queue:tryout|page", "Tried out first", "New: before a team says it is done, a model that built nothing of it uses the result as you would. Here you switch it on."),
    look(Go::Proj(Tab::Rules), "tab:rules|page", "Permissions", "New: a project's permissions have a tab of their own: what runs by itself, and what models may do."),
]), ("2026-12-31 j", &[
    look(Go::Proj(Tab::Home), "checkin:kept|page", "Try what they made", "New: when a team is done, a card shows what it made. Open it, look, and say \"Good\" or what to change."),
]), ("2026-12-31 k", &[
    look(Go::Chat, "msgbox", "Talk while it works", "New: write while a model works. It answers you itself, from all it knows by then, and goes on."),
    look(Go::Proj(Tab::Home), "projdelete|page", "Delete a project", "New: this deletes a project. It asks first and says what goes. The folder with your files stays."),
]), ("2026-12-31 l", &[
    look(Go::Set("chats"), "set:find", "Settings", "New: all settings are on ten pages, in one place. Type a word here to find one, such as voice or tokens."),
    look(Go::Set("chats"), "set:all", "Show all options", "New: pages show what you need most. The rest is behind \"More options\", or always there with this switch on."),
    look(Go::Proj(Tab::Rules), "begins:all+begins:auto|page", "A project's own mode", "New: choose how much a team may do alone, for the whole project. Where its text may go is on this page too."),
    look(Go::Proj(Tab::Settings), "queue:modes|page", "A project's settings", "New: what happens with finished work, its tests, the brief and the project's name are on one page now."),
    look(Go::Proj(Tab::Team), "team:architect|page", "One line for each role", "New: press a role to see and change all of it. It is saved at once, and \"Undo\" takes it back."),
])];

/// a card holds two short sentences, not more
pub const LONGEST: usize = 130;

impl App {
    fn tour_file(&self, n: &str) -> bool {
        self.tour.chat.as_ref().and_then(|c| self.convs.get(c)).is_some_and(|c| !c.working) && self.desk.cards.is_empty() && self.tour.seen_card && !n.is_empty()
    }
    fn tour_rec(&self) -> Option<std::sync::Arc<serde_json::Value>> {
        let pid = self.be.practice_project()?;
        self.pj.projects.iter().find(|p| str_of(p, "id") == pid).cloned()
    }
    /// the roles as they stand on the page, saved or not
    pub(super) fn tour_roles(&self) -> Vec<serde_json::Value> {
        let Some(p) = self.tour_rec() else { return vec![] };
        self.pj.drafts.get(str_of(&p, "id")).cloned().unwrap_or_else(|| p["roster"].as_array().cloned().unwrap_or_default())
    }
    fn tour_named(&self, n: usize) -> bool {
        let r = self.tour_roles();
        // (not in the middle of a word: a moment after the last letter)
        r.get(n).is_some_and(|r| str_of(r, "name").trim().chars().count() > 1 && str_of(r, "job").trim().chars().count() > 3) && self.tour.typed.is_some_and(|t| t.elapsed().as_millis() > 1200)
    }
    fn tour_board(&self) -> Vec<serde_json::Value> {
        self.tour_rec().and_then(|p| p["board"].as_array().cloned()).unwrap_or_default()
    }
    fn tour_ordered(&self) -> bool {
        self.tour.lead.as_ref().and_then(|c| self.convs.get(c)).is_some_and(|c| c.working) || !self.tour_board().is_empty()
    }
    fn tour_team_done(&self) -> bool {
        self.tour_board().len() >= 3 && self.tour.lead.as_ref().and_then(|c| self.convs.get(c)).is_none_or(|c| !c.working)
    }
    fn tour_applied(&self) -> bool {
        self.be.cfg.workspace.join("practice").join("index.html").metadata().is_ok_and(|m| m.len() > 500)
    }
    fn tour_planned(&self) -> bool {
        self.tour.chain.is_some()
    }
    fn tour_chain_is(&self, l: &[&str]) -> bool {
        self.tour.chain.as_ref().and_then(|c| self.chains.get(c)).is_some_and(|c| l.contains(&str_of(c, "state")))
    }
    fn tour_open_steps(&self) -> bool {
        self.tour.pressed.as_deref().is_some_and(|k| k.starts_with("work"))
    }
    fn tour_fill_dialog(&mut self) {
        let d = match self.be.practice_files() {
            Ok(d) => d,
            Err(e) => {
                self.pj.dlg = None;
                self.alert = Some(e);
                return self.tour_end();
            }
        };
        if let Some(n) = self.pj.dlg.as_mut() {
            (n.name, n.folder, n.orch, n.cloud) = (practice::PROJECT.into(), d.to_string_lossy().into_owned(), format!("local/{}", practice::CARD), false);
        }
    }
    fn tour_role(&mut self, n: usize, name: &str, may: &str, job: &str) {
        let Some(pid) = self.be.practice_project() else { return };
        if let Some(r) = self.pj.drafts.get_mut(&pid).and_then(|d| d.get_mut(n)).filter(|r| str_of(r, "name").is_empty()) {
            (r["name"], r["permission"], r["job"]) = (json!(name), json!(may), json!(job));
            self.pj.dirty.insert(pid);
        }
    }
}
