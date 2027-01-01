// The map of the settings ( and, on the drawings, "One view with the switch, build it").
//
// Ten pages, the same on the PC and the phone. Each has what most people need on top and the rest behind "More options"; the one switch
// "Show all options" keeps all of that open everywhere. This file holds what the window, the phone and the terminal share: the pages, the
// switch, and the list behind "Find a setting". An option that is not in the list is not found, so a new one gets a line here.
use crate::util::Config;
use crate::core::Shared;
use crate::store::{read_state, save_state};
use serde_json::{json, Value};

/// the pages: what the code calls them, and their names
pub const PAGES: [(&str, &str); 10] = [
    ("accounts", "Accounts"),
    ("models", "Models on this PC"),
    ("chats", "Chats"),
    ("permissions", "Permissions"),
    ("you", "About you"),
    ("voice", "Voice"),
    ("look", "Look"),
    ("devices", "Phone and PCs"),
    ("addons", "Add-ons"),
    ("updates", "Updates and help"),
];
pub fn page_name(id: &str) -> &'static str {
    PAGES.iter().find(|p| p.0 == id).map_or("", |p| p.1)
}

/// one line of "Find a setting"
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opt {
    /// one of PAGES, "project" or "chat"
    pub page: &'static str,
    /// as it stands on that page
    pub name: &'static str,
    /// other words people look for it by
    pub words: &'static str,
    /// where on the page, when that is not the page itself: a page below it, a project's tab, a panel of a chat
    pub at: &'static str,
}
const fn o(page: &'static str, name: &'static str, words: &'static str, at: &'static str) -> Opt {
    Opt { page, name, words, at }
}
pub const OPTIONS: &[Opt] = &[
    // ------------------------------------------------ Accounts
    o("accounts", "Claude", "anthropic sign in login account subscription plan", ""),
    o("accounts", "Codex", "openai chatgpt gpt sign in login account subscription plan", ""),
    o("accounts", "Gemini", "google antigravity sign in login account subscription plan", ""),
    o("accounts", "Devin", "cognition sign in login account choose models", ""),
    o("accounts", "DeepSeek", "key api paid", ""),
    o("accounts", "Add a paid service", "openrouter key api address limit month dollars price", "service"),
    o("accounts", "How full your plans are", "usage limit week tokens cost subscription", ""),
    o("accounts", "Add an account", "second several two claude accounts switch another when a plan is used up go on work", ""),
    // ------------------------------------------------ Models on this PC
    o("models", "Model mode", "graphics card gpu memory linux wsl docker containers free", ""),
    o("models", "Stop the loaded model", "unload free memory graphics card", ""),
    o("models", "Your models", "size delete remove disk drive space room", ""),
    o("models", "Add a model", "download install hugging face gguf link file import", "own"),
    o("models", "What suits this PC?", "setup set up suggest recommend graphics card engine cuda vulkan rocm", "setup"),
    o("models", "A model's settings", "temperature top p top k min p repeat penalty presence sampling numbers maker", ""),
    o("models", "Make it faster", "speed tokens speculative draft guess", ""),
    o("models", "Engine of each model", "llama.cpp cuda vulkan rocm", ""),
    o("models", "New models to try", "hugging face find download test", ""),
    o("models", "Exams", "test compare score good at", ""),
    o("models", "Max mode", "restart games performance everything off", "max"),
    // ------------------------------------------------ Chats
    o("chats", "Answer my messages at once", "queue while it works interrupt wait steer", ""),
    o("chats", "Suggest my next message", "autocomplete grey tab prediction", ""),
    o("chats", "Make room by itself", "compact context full summary sum up older messages automatic", ""),
    o("chats", "Stop the model when it repeats itself", "loop guard repeat stuck", ""),
    // ------------------------------------------------ Permissions
    o("permissions", "How much may a new chat do alone?", "manual edits auto auto+ permission mode ask approve allow without asking", ""),
    o("permissions", "Websites", "browser internet pages edge chrome", ""),
    o("permissions", "Programs on this PC", "use this pc computer word mail mouse keyboard screen", ""),
    o("permissions", "The web, for models on this PC", "internet search look up online local", ""),
    o("permissions", "Offline library", "manuals docs kiwix wikipedia", ""),
    o("permissions", "Web access for cloud roles", "internet search claude gemini codex", ""),
    o("permissions", "Tools for every model", "toolbox documents pictures subtitles tables scout memory", ""),
    o("permissions", "Pass on what a model declines", "refuse refusal decline other model takes over", ""),
    o("permissions", "Saved sign-ins", "password program account", "screen"),
    o("permissions", "How much the architect hands to its team", "delegate hand out big jobs", ""),
    o("permissions", "Models may git commit on their own branch", "git", ""),
    o("permissions", "Open may launch runnable files", "exe script run", ""),
    // ------------------------------------------------ About you
    o("you", "I don't write code", "simple plain beginner works by itself", ""),
    o("you", "About you", "notes who i am instructions", ""),
    o("you", "Answers", "style short plain teaching thorough tone how it answers", ""),
    o("you", "Remembered", "memory notes forget delete", ""),
    o("you", "Your taste", "taste profile like learn style", ""),
    o("you", "Notes on models", "trust good bad always verify", "notes"),
    // ------------------------------------------------ Voice
    o("voice", "Voice chat", "microphone talk speak hands-free listen", ""),
    o("voice", "Which voice speaks", "speaker sound robot natural", ""),
    o("voice", "Read replies aloud", "speak answers", ""),
    o("voice", "Let me check the words before sending", "review transcript", ""),
    o("voice", "Microphone and speaker", "device input output", ""),
    o("voice", "Speed and pitch", "slow fast", ""),
    o("voice", "Answer cards by voice", "yes no allow", ""),
    o("voice", "Words it says or hears wrong", "pronunciation correction", ""),
    o("voice", "Make a voice", "create own describe", ""),
    // ------------------------------------------------ Look
    o("look", "Dark or light", "theme night day mode", ""),
    o("look", "Colours", "palette theme picture gradient", ""),
    o("look", "Size", "zoom larger smaller letters font", ""),
    o("look", "Texture", "pattern", ""),
    // ------------------------------------------------ Phone and PCs
    o("devices", "Pair a phone", "android app code connect qr", ""),
    o("devices", "Other PCs", "computer share models take work pair", ""),
    o("devices", "Notifications on your phone", "notices google firebase push", ""),
    o("devices", "Your relay", "away from home internet anywhere server", ""),
    o("devices", "While you are away", "sleep awake resume pause long runs", ""),
    o("devices", "Names", "rename pc computer", ""),
    // ------------------------------------------------ Add-ons
    o("addons", "Connectors", "github notion jira slack gmail calendar drive figma linear mcp service", "connect"),
    o("addons", "Skills", "instructions saved $", "skills"),
    o("addons", "Plugins", "zip folder claude code", "plugins"),
    o("addons", "Hooks", "command after answer before commit automatic", "hooks"),
    o("addons", "Game kit for Godot", "game blood engine", ""),
    // ------------------------------------------------ Updates and help
    o("updates", "New version of Vabrik", "update restart what's new changelog", ""),
    o("updates", "Keep things current", "update automatic check download by itself", ""),
    o("updates", "What it may update", "engine cli claude code model files metered internet", ""),
    o("updates", "When to test", "away graphics card free", ""),
    o("updates", "Downloads", "limit month gb largest", ""),
    o("updates", "What changed", "undo history rollback", ""),
    o("updates", "Tutorial", "help guide tour learn", ""),
    o("updates", "Shortcuts", "keys keyboard", ""),
    o("updates", "Windows notifications", "notices desktop tell me", ""),
    o("updates", "Bring chats over", "import claude code codex opencode pi", "bring"),
    o("updates", "Move to another PC", "settings file export backup save load", ""),
    o("updates", "In a terminal", "command line cli vabrik ask", ""),
    // ------------------------------------------------ in a project
    o("project", "How much may the team do alone?", "manual edits auto auto+ permission mode ask approve", "Permissions"),
    o("project", "Where may its text go?", "cloud companies local only boundary privacy this pc", "Permissions"),
    o("project", "Already allowed", "rules always allow without asking", "Permissions"),
    o("project", "The architect sets up the team", "quick good best automatic", "Team"),
    o("project", "Roles", "coder reviewer judge tester model", "Team"),
    o("project", "Dispatcher", "hands out", "Team"),
    o("project", "Saved teams", "template test pack", "Team"),
    o("project", "Name", "rename project", "Settings"),
    o("project", "Brief", "goals conventions", "Memory"),
    o("project", "Rules", "never use always", "Memory"),
    o("project", "Project memory", "remember found out tokens", "Memory"),
    o("project", "Test by itself", "tests command automatic", "Settings"),
    o("project", "Judge every piece of code", "review check reviewer", "Settings"),
    o("project", "More checks", "second opinion two makers try it out stronger model hidden checks wait for my answer", "Settings"),
    o("project", "Put it into the folder", "apply automatically merge finished work", "Settings"),
    o("project", "Rounds of improvement", "go on better again time hour enough", "Settings"),
    o("project", "Pull requests", "github merge open repair draft", "Settings"),
    o("project", "Playbooks", "save setup export import team", "Settings"),
    o("project", "Big rounds stop at", "limit week tokens many at once", "Settings"),
    o("project", "Show on my other devices", "phone hide", "Permissions"),
    o("project", "Delete this project", "remove", "Settings"),
    // ------------------------------------------------ in a chat
    o("chat", "This chat holds at most", "context tokens limit cap 300k", "its context panel"),
    o("chat", "Subagents", "helpers model", "its model button"),
    o("chat", "Don't remember this chat", "private off the record memory", "its + button"),
];

/// ... of these, only the PC itself has the page. ("Find a setting" on a phone says so)
pub const AT_PC: &[&str] = &[
    "Add a paid service", "Add an account", "What suits this PC?", "Engine of each model", "Saved sign-ins", "Open may launch runnable files", "Microphone and speaker", "Make a voice", "Size", "Pair a phone", "Your relay", "Names", "Skills",
    "Game kit for Godot", "Tutorial", "Windows notifications", "Bring chats over", "Move to another PC", "In a terminal",
];
/// what fits these words, the nearest first
pub fn find(q: &str) -> Vec<&'static Opt> {
    let q = q.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut l: Vec<(u32, &Opt)> = OPTIONS
        .iter()
        .filter_map(|x| {
            let (name, more) = (x.name.to_lowercase(), format!("{} {}", x.words, page_name(x.page).to_lowercase()));
            let mut n = 0;
            for w in &words {
                n += if name.starts_with(w) { 0 } else if name.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(w)) { 1 } else if more.split(' ').any(|p| p.starts_with(w)) { 3 } else if w.len() > 2 && name.contains(w) { 4 } else { return None };
            }
            // (several words that stand there just so are what was meant)
            let whole = words.len() > 1 && (name.starts_with(&q) || format!(" {}", more).contains(&format!(" {}", q)));
            Some((if whole { 0 } else { n }, x))
        })
        .collect();
    l.sort_by_key(|x| x.0);
    l.into_iter().map(|x| x.1).collect()
}
/// where it is, in words: "Permissions", "Add-ons, Hooks", "A project, Team"
pub fn place(x: &Opt) -> String {
    match x.page {
        "project" => format!("In a project, {}", if x.at == "Memory" { "Settings, Brief, rules and memory" } else { x.at }),
        "chat" => format!("In a chat, {}", x.at),
        p => page_name(p).into(),
    }
}

fn file(cfg: &Config) -> std::path::PathBuf {
    cfg.state_dir.join("options.json")
}
fn read(cfg: &Config) -> Value {
    read_state(&file(cfg), Value::is_object).unwrap_or(json!({}))
}
/// "Show all options": nothing stands behind "More options"
pub fn all(cfg: &Config) -> bool {
    read(cfg)["all"] == json!(true)
}
/// the pages whose "More options" was left open
pub fn open(cfg: &Config) -> Vec<String> {
    read(cfg)["open"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).take(60).collect()
}
impl Shared {
    fn options_put(&self, f: impl FnOnce(&mut Value)) -> Result<(), String> {
        let _one = self.options_gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut v = read(&self.cfg);
        f(&mut v);
        save_state(&file(&self.cfg), &v).map_err(|e| format!("That was not saved: {}", e))
    }
    /// chosen on any device, it holds on all of them
    pub fn options_all_set(&self, on: bool) -> Result<(), String> {
        self.options_put(|v| v["all"] = json!(on))?;
        self.emit(json!({"t": "options", "all": on}));
        Ok(())
    }
    pub fn options_open_set(&self, key: &str, on: bool) -> Result<(), String> {
        let mut l = open(&self.cfg);
        l.retain(|x| x != key);
        if on {
            l.push(key.chars().take(60).collect());
        }
        self.options_put(|v| v["open"] = json!(l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_line_has_a_place_and_no_two_are_the_same() {
        for (i, x) in OPTIONS.iter().enumerate() {
            assert!(matches!(x.page, "project" | "chat") || !page_name(x.page).is_empty(), "{:?}", x);
            assert!(!OPTIONS[..i].iter().any(|y| y.name == x.name && y.page == x.page), "twice: {:?}", x);
            assert!(!matches!(x.page, "project" | "chat") || !x.at.is_empty(), "{:?}", x);
            assert_eq!(x.words, x.words.to_lowercase(), "{:?}", x);
        }
        assert!(AT_PC.iter().all(|n| OPTIONS.iter().any(|x| x.name == *n)));
        assert!(PAGES.iter().all(|p| OPTIONS.iter().any(|x| x.page == p.0)));
    }
    #[test]
    fn what_people_type_is_found() {
        let first = |q: &str| find(q).first().map_or("", |x| x.name);
        assert_eq!((first("sign in"), first("zoom"), first("temperature"), first("rename")), ("Claude", "Size", "A model's settings", "Names"));
        assert_eq!((first("dark"), first("auto+"), first("loop"), first("chatgpt")), ("Dark or light", "How much may a new chat do alone?", "Stop the model when it repeats itself", "Codex"));
        assert!(find("token").len() >= 3 && find("  ").is_empty() && find("zzzz").is_empty());
        assert!(find("update auto").iter().any(|x| x.name == "Keep things current"));
        assert_eq!(place(&OPTIONS[0]), "Accounts");
    }
}
