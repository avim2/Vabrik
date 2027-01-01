// The team sets itself up. In a project whose switch is on, its architect names the roles it needs with one tool (team_plan), and changes
// them while the work goes on. The person says only how much it may cost: Quick, Good or Best.
//
// What the model may do ends here, in code, whatever it asks for (SECURITY.md, rule 45):
//   companies      those the project may use already, and one more when its owner names one of its models (byword.rs). Nothing that is
//                  paid by use, no other PC, nothing in the cloud
//   by hand        a role that the person set is not touched, and one they took out does not come back
//   how many       the table below (Aim::limits); more at once than that stays the big round's card (swarm.rs)
//   a judge        whoever can change files has somebody who looks at it
//   the test command   read like any command of its chat in the chat's own mode; the person's own one always wins
// In Manual and Edits a card shows the team first and nothing changes before "Start". In the other modes it begins at once, and the chat
// and the Team page say what was changed, with Undo.
use crate::arch::ToolCtx;
use crate::byword::Word;
use crate::core::{LiveKind, Shared};
use crate::freedom::Freedom;
use crate::keeps::judges;
use crate::ladder::weight;
use crate::notes::mkey;
use crate::projects::{is_cloud_provider, mref_of, one_line};
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NAME: &str = "team_plan";
/// changes in a day before it has to ask
const A_DAY: u64 = 6;
const DAY: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Aim {
    Quick,
    #[default]
    Good,
    Best,
}
impl Aim {
    pub const ALL: [Aim; 3] = [Aim::Quick, Aim::Good, Aim::Best];
    pub fn word(self) -> &'static str {
        match self {
            Aim::Quick => "quick",
            Aim::Good => "good",
            Aim::Best => "best",
        }
    }
    pub fn from_word(w: &str) -> Option<Aim> {
        Aim::ALL.into_iter().find(|a| a.word() == w)
    }
    pub fn of(rec: &Value) -> Aim {
        Aim::from_word(str_of(&rec["auto"], "aim")).unwrap_or(Aim::Good)
    }
    pub fn title(self) -> &'static str {
        match self {
            Aim::Quick => "Quick",
            Aim::Good => "Good",
            Aim::Best => "Best",
        }
    }
    pub fn say(self) -> &'static str {
        match self {
            Aim::Quick => "A small team on lighter models, looked at once at the end. Uses the least of your plans.",
            Aim::Good => "Up to six roles, each finished piece looked at by a judge.",
            Aim::Best => "The strongest models, up to ten roles, and a second look at the whole at the end. Uses the most of your plans.",
        }
    }
    /// roles at the start, roles at most, copies of one role
    pub fn limits(self) -> (usize, usize, u64) {
        match self {
            Aim::Quick => (2, 3, 1),
            Aim::Good => (3, 6, 3),
            Aim::Best => (4, 10, 5),
        }
    }
    /// the weight of model that a role gets when the architect names none
    fn weight(self, writes: bool, judge: bool) -> u8 {
        match self {
            Aim::Quick => 1 + u8::from(writes),
            Aim::Good => 2 + u8::from(judge),
            Aim::Best => 3,
        }
    }
    /// how hard its roles think at most
    fn effort(self) -> &'static str {
        match self {
            Aim::Quick => "medium",
            Aim::Good => "high",
            Aim::Best => "xhigh",
        }
    }
}
pub fn on(rec: &Value) -> bool {
    rec["auto"]["on"] == json!(true)
}
/// a role that the person set themselves, or one of a time before this
pub fn by_hand(r: &Value) -> bool {
    r["by"] != json!("auto")
}
const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
/// not more than the aim allows. "": as much as it allows
fn held(aim: Aim, want: &str) -> &'static str {
    let at = |w: &str| LEVELS.iter().position(|l| *l == w);
    let most = at(aim.effort()).unwrap_or(4);
    LEVELS[at(want).unwrap_or(most).min(most)]
}
/// the models that its roles may have, in the order of the menus: of the companies that this project may use, signed in and in the person's plan, and nothing that costs by use or runs elsewhere
pub fn models(rec: &Value, rows: &[Value]) -> Vec<Value> {
    let cloud = rec["boundary"]["mode"] == json!("cloud-ok");
    let may = |p: &str| match p {
        "local" => true,
        "node" | crate::service::PROVIDER => false,
        _ if rec["egressOff"][p] == json!(true) => false,
        _ => cloud && is_cloud_provider(p) && rec["boundary"]["providers"].as_array().is_some_and(|a| a.contains(&json!(p))),
    };
    rows.iter().filter(|r| may(str_of(r, "provider")) && r["enabled"] == json!(true) && crate::barred::open(r) && (r["provider"] == json!("local") || r["signin"] == json!("signed-in"))).cloned().collect()
}
/// the model for a role whose architect named none
pub(crate) fn pick(rec: &Value, rows: &[Value], records: &[Value], aim: Aim, role: &Value) -> Option<Value> {
    let lead = &rec["architect"];
    let (home, lead_id) = mref_of(lead);
    // (models of this PC take turns on one graphics card: a second one would only be loaded and unloaded)
    if home == "local" {
        return Some(json!({"provider": "local", "id": lead_id}));
    }
    let judge = judges(str_of(role, "name"));
    // (all of it in one hand is a strong one's, and the leader's own is one that this person has and trusts)
    let one = alone(rec, role) && aim != Aim::Quick;
    let want = if one { 3 } else { aim.weight(str_of(role, "permission") != "read", judge) };
    let kind = crate::score::role_kind(role, None);
    let l: Vec<&Value> = rows.iter().filter(|r| r["provider"] != json!("local")).collect();
    // (fresh eyes: a judge from another company where the project may use one)
    let other = judge && l.iter().any(|r| r["provider"] != json!(home));
    l.into_iter()
        .enumerate()
        .min_by_key(|(n, r)| {
            ((r["provider"] == json!(home)) == other, crate::ladder::heavy(r).abs_diff(want), !(one && r["id"] == json!(lead_id)), crate::ladder::dear(str_of(r, "id")), r["fav"] != json!(true), crate::ladder::missed(records, kind, r), *n)
        })
        .map(|(_, r)| json!({"provider": r["provider"], "id": r["id"]}))
}
/// is this role the one maker of the whole? (rounds.rs)
fn alone(rec: &Value, role: &Value) -> bool {
    rec["auto"]["shape"] == json!("one") && str_of(role, "permission") != "read"
}
/// how hard a role thinks: what was asked for, held to what the owner chose. The one maker of the whole has nobody to catch what it missed
fn thinks(rec: &Value, aim: Aim, role: &Value, want: &str) -> &'static str {
    if alone(rec, role) && aim == Aim::Good { "high" } else { held(aim, want) }
}
fn named<'a>(rows: &'a [Value], want: &str) -> Option<&'a Value> {
    let w = want.trim().to_lowercase();
    let is = |r: &&Value| [str_of(r, "id").to_lowercase(), str_of(r, "label").to_lowercase(), mkey(r).to_lowercase()].contains(&w);
    rows.iter().find(is)
}

fn said(notes: &[String]) -> String {
    notes.iter().map(|n| format!("{} ", n)).collect()
}
/// a plan, read and held to what is allowed
#[derive(Debug, Default)]
pub struct Plan {
    pub roster: Vec<Value>,
    /// for the person: one line for each role that is new, different or gone
    pub lines: Vec<String>,
    /// for the architect: what Vabrik did not do as it was asked
    pub notes: Vec<String>,
    /// a model of a maker that is not in the project yet, and what the owner said of it. One for each maker
    pub lets: Vec<(Value, crate::byword::Word)>,
}
/// what stands on the card for a role: its model, how hard it thinks, how many at once, what it may do
fn facts(r: &Value, labels: &HashMap<String, String>) -> [String; 4] {
    let n = r["maxCopies"].as_u64().unwrap_or(1);
    [
        labels.get(&mkey(&r["model"])).cloned().unwrap_or_else(|| mref_of(&r["model"]).1),
        if str_of(r, "thinking").is_empty() { String::new() } else { format!("effort {}", str_of(r, "thinking")) },
        if n > 1 { format!("up to {} at once", n) } else { "one at a time".into() },
        match str_of(r, "permission") {
            "run" => "changes files and runs commands",
            "write" => "changes files",
            _ => "only reads",
        }
        .into(),
    ]
}
fn role_line(r: &Value, was: Option<&Value>, labels: &HashMap<String, String>) -> String {
    let now = facts(r, labels);
    let why = [str_of(r, "why"), str_of(r, "job")].into_iter().find(|t| !t.is_empty()).unwrap_or("");
    let Some(was) = was else {
        return format!("{}, {}: {}", str_of(r, "name"), now.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), why);
    };
    let mut l: Vec<String> = facts(was, labels).into_iter().zip(now).filter(|(a, b)| a != b).map(|(a, b)| format!("{} (before: {})", b, a)).collect();
    if was["job"] != r["job"] {
        l.push(format!("its job: {}", str_of(r, "job")));
    } else if l.is_empty() {
        l.push(why.into());
    }
    format!("Changed: {}, {}", str_of(r, "name"), l.join(", "))
}
/// what the reading of a plan has to know beside the project
pub struct Around<'a> {
    /// the models it may use
    pub rows: &'a [Value],
    /// those of makers that are not in the project: only by the owner's word (byword.rs)
    pub others: &'a [Value],
    /// what the owner wrote in this chat
    pub said: &'a crate::byword::Said,
    pub records: &'a [Value],
    pub labels: &'a HashMap<String, String>,
    /// a role that has work right now
    pub busy: &'a dyn Fn(&str) -> bool,
    /// a role as the project would keep it (projects.rs validate_role)
    pub fit: &'a dyn Fn(&Value) -> Result<Value, String>,
}
pub fn read(rec: &Value, asked: &[Value], a: &Around) -> Result<Plan, String> {
    let Around { rows, others, said: theirs, records, labels, busy, fit } = *a;
    let aim = Aim::of(rec);
    let (start, most, copies) = aim.limits();
    let low = |r: &Value| str_of(r, "name").to_lowercase();
    // (one maker for all of it: rounds.rs)
    let single = rec["auto"]["shape"] == json!("one");
    let mut out = Plan { roster: rec["roster"].as_array().cloned().unwrap_or_default(), ..Plan::default() };
    let gone: Vec<String> = rec["auto"]["gone"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_lowercase)).collect();
    if asked.len() > 16 {
        return Err("Too many roles in one call.".into());
    }
    // the model that was named: one of the project's, or one of another maker
    let mut lets: Vec<(Value, crate::byword::Word)> = vec![];
    let mut take = |w: &str, role: &str| -> Result<Value, String> {
        let m = named(rows, w).or_else(|| named(others, w)).or_else(|| crate::byword::find(rows, w)).or_else(|| crate::byword::find(others, w)).cloned().ok_or_else(|| {
            let ids = |l: &[Value]| l.iter().map(|r| str_of(r, "id")).collect::<Vec<_>>().join(", ");
            let more = if others.is_empty() { String::new() } else { format!(" The owner may also name one of these: {}.", ids(others)) };
            format!("There is no model \"{}\" here. This project may use: {}.{}", one_line(w, 60), ids(rows), more)
        })?;
        if rows.contains(&m) {
            return Ok(m);
        }
        let p = str_of(&m, "provider");
        if m["signin"] != json!("signed-in") || m["enabled"] != json!(true) {
            return Err(format!("{} cannot work yet: nobody is signed in to {} on this PC. Tell the owner in one sentence that they can sign in under Settings, Accounts, and go on with the models you have.", str_of(&m, "label"), crate::projects::provider_name(p)));
        }
        let word = theirs.word(&m, role);
        match lets.iter_mut().find(|x| x.0["provider"] == m["provider"]) {
            Some(x) if word > x.1 => *x = (m.clone(), word),
            Some(_) => {}
            None => lets.push((m.clone(), word)),
        }
        Ok(m)
    };
    for a in asked {
        let name = one_line(str_of(a, "name").trim(), 40);
        if name.is_empty() {
            return Err("Every role needs a name.".into());
        }
        let at = out.roster.iter().position(|r| low(r) == name.to_lowercase());
        if single && at.is_none() && judges(&name) && a["gone"] != json!(true) {
            out.notes.push(format!("No \"{}\": with one maker nobody looks at each piece. It looks itself, its tests run, and a first visitor uses the whole.", name));
            continue;
        }
        let was = at.map(|i| out.roster[i].clone());
        if let Some(w) = was.as_ref().filter(|w| by_hand(w)) {
            // (their role, and their word: "use Opus for the coder")
            let m = Some(str_of(a, "model").trim()).filter(|m| !m.is_empty()).map(|m| named(rows, m).or_else(|| named(others, m)).or_else(|| crate::byword::find(rows, m)).or_else(|| crate::byword::find(others, m)));
            match (at, m.flatten().filter(|m| theirs.moves(m, &name))) {
                (Some(i), Some(m)) if m["id"] != w["model"]["id"] || m["provider"] != w["model"]["provider"] => {
                    let m = take(str_of(m, "id"), &name)?;
                    let mut r = w.clone();
                    r["model"] = json!({"provider": m["provider"], "id": m["id"]});
                    let r = fit(&r)?;
                    out.lines.push(role_line(&r, Some(w), labels));
                    out.roster[i] = r;
                }
                _ => out.notes.push(format!("\"{}\" was set by the owner and stays as it is. It changes when they say so in the chat, by its name.", name)),
            }
            continue;
        }
        if a["gone"] == json!(true) || a["gone"] == json!("true") {
            match at {
                Some(_) if busy(&name) => out.notes.push(format!("\"{}\" is still at work, so it stays for now.", name)),
                Some(i) => {
                    out.lines.push(format!("{} leaves the team", str_of(&out.roster.remove(i), "name")));
                }
                None => {}
            }
            continue;
        }
        if was.is_none() && gone.contains(&name.to_lowercase()) && !theirs.back(&name) {
            out.notes.push(format!("The owner took \"{}\" out of the team, so it does not come back unless they ask for it by its name.", name));
            continue;
        }
        let base = was.clone().unwrap_or_else(|| json!({"by": "auto"}));
        let mut r = base.clone();
        r["name"] = json!(if was.is_some() { str_of(&base, "name").to_string() } else { name.clone() });
        for (k, n) in [("job", 300), ("why", 160)] {
            let t = one_line(str_of(a, k).trim(), n);
            if !t.is_empty() {
                r[k] = json!(t);
            }
        }
        if str_of(&r, "job").is_empty() {
            return Err(format!("Say in one sentence what \"{}\" does (job).", name));
        }
        let rights = match (str_of(a, "rights"), str_of(&base, "permission")) {
            // (a judge builds and tests in a copy of its own, and changes nothing: judged.rs)
            _ if judges(&name) => "read",
            (w @ ("read" | "write" | "run"), _) => w,
            ("", "") => "run",
            ("", w) => w,
            (w, _) => return Err(format!("rights is read, write or run, not \"{}\".", one_line(w, 30))),
        };
        r["permission"] = json!(rights);
        match str_of(a, "model").trim() {
            "" if r["model"].is_object() => {}
            "" => r["model"] = pick(rec, rows, records, aim, &r).ok_or("No model is ready for a role: tell the owner to look at Setup.")?,
            w => {
                let m = take(w, &name)?;
                // (what they name themselves is theirs to spend)
                if aim == Aim::Quick && weight(str_of(&m, "id")) == 3 && !theirs.by_name(&m, &name) {
                    return Err(format!("The owner chose Quick, so \"{}\" is too costly for a role here. Name a lighter one, or none and Vabrik picks it.", str_of(&m, "id")));
                }
                // (Mythos and Fable can go beyond what the plan pays for, and nobody is asked then: only the owner brings one in)
                let known = m["id"] == rec["architect"]["id"] || m["id"] == base["model"]["id"];
                if crate::ladder::dear(str_of(&m, "id")) && !known && !theirs.by_name(&m, &name) {
                    r["model"] = pick(rec, rows, records, aim, &r).ok_or("No model is ready for a role: tell the owner to look at Setup.")?;
                    out.notes.push(format!("{} may cost the owner extra, so it comes in only when they name it. {} is \"{}\" now.", str_of(&m, "label"), str_of(&r["model"], "id"), name));
                } else {
                    r["model"] = json!({"provider": m["provider"], "id": m["id"]});
                }
            }
        }
        let want = a["copies"].as_u64().or(str_of(a, "copies").trim().parse().ok()).or(r["maxCopies"].as_u64()).unwrap_or(1).max(1);
        let may = if r["model"]["provider"] == json!("local") { 1 } else { copies };
        if want > may {
            out.notes.push(format!("\"{}\" works {} at once at most here.", name, may));
        }
        r["maxCopies"] = json!(want.min(may));
        r["thinking"] = json!(thinks(rec, aim, &r, [str_of(a, "effort"), str_of(&base, "thinking")].into_iter().find(|t| !t.is_empty()).unwrap_or("")));
        let r = fit(&r)?;
        if was.as_ref() == Some(&r) {
            continue;
        }
        out.lines.push(match &was {
            w => role_line(&r, w.as_ref(), labels),
        });
        match at {
            Some(i) => out.roster[i] = r,
            None => out.roster.push(r),
        }
    }
    out.lets = lets;
    if out.lines.is_empty() {
        return Ok(out);
    }
    // (the person's own roles are theirs to count)
    let n = out.roster.iter().filter(|r| !by_hand(r)).count();
    let (may, first) = if rec["auto"]["began"].is_u64() { (most, "") } else { (start, " to begin with; more can join later, when work waits for them") };
    let had = rec["roster"].as_array().into_iter().flatten().filter(|r| !by_hand(r)).count();
    if n > may && n > had {
        return Err(format!("{}{} roles are too many: the owner chose {}, which is {} at most{}. Put jobs together, or leave out what is not needed yet.", said(&out.notes), n, aim.title(), may, first));
    }
    let writers = out.roster.iter().filter(|r| matches!(str_of(r, "permission"), "write" | "run")).count();
    if single && writers != 1 {
        return Err(format!("{}shape \"one\" is one role that writes, and this would be {}. Name exactly one, take the others out (gone), or set shape to \"team\".", said(&out.notes), writers));
    }
    if !single && writers > 0 && !out.roster.iter().any(crate::judged::can_try) {
        return Err(format!("{}Somebody has to look at what is made: add a role such as \"judge\" or \"reviewer\", with read rights. It gets a copy of its own to build and test in.", said(&out.notes)));
    }
    Ok(out)
}

/// the models of makers that are not in the project, which its owner can let in by naming one. None where it stays on this PC
pub fn others(rec: &Value, rows: &[Value], shut: bool) -> Vec<Value> {
    if shut {
        return vec![];
    }
    rows.iter().filter(|r| crate::byword::LET.contains(&str_of(r, "provider")) && !crate::byword::is_in(rec, str_of(r, "provider")) && crate::barred::open(r)).cloned().collect()
}
/// for the architect of such a project, with its team
pub fn told(rec: &Value, rows: &[Value], records: &[Value], shut: bool) -> String {
    if !on(rec) {
        return String::new();
    }
    let aim = Aim::of(rec);
    let (start, most, copies) = aim.limits();
    let rec_line = |r: &Value| {
        let mut t = format!("{} ({})", str_of(r, "id"), ["", "light", "usual", "strong"][crate::ladder::heavy(r) as usize]);
        if r["fav"] == json!(true) {
            t.push_str(", a favorite of the owner");
        }
        for (kind, k) in [("code", "code"), ("review", "review")] {
            if let Some(l) = crate::track::line(records, kind, &mkey(r)) {
                t.push_str(&format!(", {}: {}", k, l));
            }
        }
        t
    };
    let list: Vec<String> = models(rec, rows).iter().map(|r| format!("  - {}", rec_line(r))).collect();
    let mut more: Vec<String> = vec![];
    let ready: Vec<Value> = others(rec, rows, shut).into_iter().filter(|r| r["signin"] == json!("signed-in") && r["enabled"] == json!(true)).collect();
    for p in crate::byword::LET {
        let l: Vec<&str> = ready.iter().filter(|r| r["provider"] == json!(p)).map(|r| str_of(r, "id")).take(12).collect();
        if !l.is_empty() {
            more.push(format!("{}: {}", crate::byword::called(p), l.join(", ")));
        }
    }
    let more = if more.is_empty() {
        String::new()
    } else {
        format!("- Not in this project yet, and only for a role that the owner wants one of them for, by name: {}. Then call team_plan with it at once. Vabrik lets its maker in on the owner's word, or puts one question to them itself. Do not ask them first, and never send them to a page for it.\n", more.join("; "))
    };
    format!(
        "\nYou set up this team yourself, with team_plan. The owner chose \"{}\": {} roles at most to begin with, {} later, {} of one role at once.\n\
- {}Start with the fewest roles that can begin; add one when work waits for it, and take one out (gone) that has nothing left to do. Name only what is new or different.\n\
- Name a model only for a reason; without one Vabrik picks it. The models this project may use:\n{}\n{}\
{}- Say in `why`, in one plain sentence for the owner, what the team is for. They see it.\n\
- What the owner set or took out stays so, until they name it in the chat. The cloud and what costs extra are theirs to allow.\n\
- One maker or a team: when one strong model can hold the whole of it in its head (a page, a small game, a tool, a script), set shape \"one\" in team_plan: one role that writes, no judge. Give it the whole job in one brief, with the owner's own words and what is planned for later, and nothing before that: it plans, builds, tests and looks itself, and keeps what it knows from round to round. Handing pieces to each other costs more time there than it saves. Shape \"team\" is for work whose parts are large and can be made side by side.\n\
- How a team works: ask each role one short question before it starts on something big; settle the design and what the parts share first; then let roles work side by side, each in files of its own; have one role put the parts together; and before you say it is done, have the judge look at the whole as the person who will use it. Say what nobody could test.\n",
        aim.title(),
        start,
        most,
        copies,
        if rec["auto"]["began"].is_u64() { "" } else { "There is no team yet: before you hand out anything, call team_plan. If you must know something first that changes what is made, ask the owner that. " },
        list.join("\n"),
        more,
        crate::rounds::told(rec)
    )
}

/// what a test command has against it in the mode of its chat. Ok: it may run as it is there
enum Cmd {
    Fine,
    /// a person has to look at it
    Asks(String),
    /// this mode asks nobody
    Never(String),
}

/// what a test command does not need, and what would make this reading of it wrong: Windows' own shell runs it, and that one takes
/// quotes, # and \ differently than the shell that Vabrik reads commands for
fn odd(cmd: &str) -> Option<&'static str> {
    let c: Vec<char> = cmd.chars().collect();
    let plain = |x: Option<&char>| x.is_some_and(|x| x.is_alphanumeric() || matches!(x, '.' | '_' | '-'));
    let first = |s: &str| s.split_whitespace().next().is_some_and(|w| w.contains([',', ';', '=']));
    if cmd.contains(['\'', '#', '^', '%']) || cmd.matches('"').count() % 2 == 1 || c.iter().enumerate().any(|(i, x)| *x == '\\' && !plain(c.get(i + 1))) || cmd.split(['&', '|', '(', ')']).any(first) {
        return Some("it holds signs that Windows' own shell reads differently, such as ' # ^ or %");
    }
    cmd.to_lowercase().split(|x: char| !x.is_alphanumeric()).any(|w| w == "git").then_some("it uses git, which a test does not need")
}

impl Shared {
    pub(crate) fn team_rows(&self) -> Vec<Value> {
        let mut l = self.catalogue();
        self.models_mark(&mut l);
        l
    }
    /// what the architect of a project with the switch on is told about it: with its team
    pub(crate) fn autoteam_told(&self, rec: &Value) -> String {
        if !on(rec) {
            return String::new();
        }
        told(rec, &self.team_rows_of(rec), &self.score_records(), self.forced_local(Path::new(str_of(rec, "folder"))))
    }
    /// it runs later without a card, in every chat and mode of the project. So every mode reads it as Auto does
    fn team_cmd(&self, pid: &str, cmd: &str, free: Freedom) -> Cmd {
        let no = |w: String| if free > Freedom::Auto { Cmd::Never(w) } else { Cmd::Asks(w) };
        if let Some(w) = odd(cmd) {
            return no(w.into());
        }
        let kind = LiveKind::Orch { pid: pid.into() };
        let c = self.lock();
        let dir = c.projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
        let card = json!({"tool": "bash", "input": {"command": cmd}, "cwd": dir});
        match crate::freedom::goes(&self.cfg, &c.projects, &kind, &dir, &card, Freedom::Auto) {
            Ok(_) => Cmd::Fine,
            Err(w) => no(w.unwrap_or_else(|| "it is a command that this mode asks about".into())),
        }
    }
    /// the architect's tool. A card first where its mode asks; the answer says what stands now, and what was not done as it was asked
    pub(crate) fn team_plan(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let no = |t: String| json!({"text": t, "isError": true});
        let one = {
            let mut l = self.team_at.lock().unwrap_or_else(|e| e.into_inner());
            l.insert(ctx.pid.clone())
        };
        if !one {
            return no("Your last change to the team is not through yet. One at a time.".into());
        }
        struct Turn<'a>(&'a Shared, &'a str);
        impl Drop for Turn<'_> {
            fn drop(&mut self) {
                self.0.team_at.lock().unwrap_or_else(|e| e.into_inner()).remove(self.1);
            }
        }
        let _turn = Turn(self, &ctx.pid);
        match self.team_plan_one(ctx, p) {
            Ok(t) => json!({"text": t}),
            Err(t) => no(t),
        }
    }
    fn team_plan_one(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let pid = ctx.pid.as_str();
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        if !on(&rec) {
            return Err("The team of this project is the owner's to set up: they can let you do it with a switch on its Team page.".into());
        }
        let why = one_line(str_of(p, "why").trim(), 240);
        if why.is_empty() {
            return Err("Say in one plain sentence for the owner what this team is for (why).".into());
        }
        // (the time that the owner named for the whole work, and whether one maker does it: rounds.rs)
        let minutes = p["minutes"].as_u64().or(str_of(p, "minutes").trim().parse().ok()).unwrap_or(0);
        let shape = Some(str_of(p, "shape").trim()).filter(|s| matches!(*s, "one" | "team"));
        let asked = match &p["roles"] {
            Value::Array(a) => a.clone(),
            // (some programs hand a list over as words)
            Value::String(s) => serde_json::from_str::<Value>(s).ok().and_then(|v| v.as_array().cloned()).ok_or("roles is a list: one entry for each role, with name and job.")?,
            Value::Null if !str_of(p, "test_command").trim().is_empty() || minutes > 0 || shape.is_some() => vec![],
            _ => return Err("roles is a list: one entry for each role, with name and job.".into()),
        };
        let all = self.team_rows_of(&rec);
        let (rows, more) = (models(&rec, &all), others(&rec, &all, self.forced_local(Path::new(str_of(&rec, "folder")))));
        let labels = self.labels();
        let mut plan = {
            let (records, busy, said) = (self.score_records(), |n: &str| at_work(&rec, n), self.said_in(&ctx.parent));
            // (a role is looked at as if its maker were in: whether it comes in is decided below)
            let mut open = rec.clone();
            let mut rec = rec.clone();
            if let Some(s) = shape {
                rec["auto"]["shape"] = json!(s);
            }
            for m in &more {
                crate::byword::put(&mut open, str_of(m, "provider"), "");
            }
            let fit = |r: &Value| self.validate_role(&open, r);
            read(&rec, &asked, &Around { rows: &rows, others: &more, said: &said, records: &records, labels: &labels, busy: &busy, fit: &fit })?
        };
        let free = {
            let c = self.lock();
            let (dir, shut) = (PathBuf::from(str_of(&rec, "folder")), crate::freedom::locked(&c.projects, pid));
            crate::freedom::holds(&self.cfg, &dir, shut, self.freedom_of(&c, Some(&LiveKind::Orch { pid: pid.into() }), &ctx.parent))
        };
        // ---- the test command
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let mut cmd = one_line(str_of(p, "test_command").trim(), 1000);
        let mut doubt = String::new();
        if !cmd.is_empty() {
            let own = rec["tests"]["cmd"].is_string() && rec["tests"]["by"] != json!("architect") && !crate::tested::found(&rec);
            let not = if rec["auto"]["noCmd"] == json!(true) {
                Some("The owner took the test command out. Vabrik runs the tests it finds.".to_string())
            } else if own {
                Some("The owner has set a test command themselves, so that one stays.".to_string())
            } else if self.forced_local(&folder) || crate::freedom::locked(&self.lock().projects, pid) {
                Some("In a folder that stays on this PC only the owner sets a test command. Vabrik runs the tests it finds.".into())
            } else if rec["tests"]["cmd"] == json!(cmd) {
                Some(String::new())
            } else {
                match self.team_cmd(pid, &cmd, free) {
                    Cmd::Fine => None,
                    Cmd::Asks(w) => {
                        doubt = w.trim_end_matches('.').to_string();
                        None
                    }
                    Cmd::Never(w) => Some(format!("The test command was not set: {}. Name one that only builds and tests in the project's folder.", w)),
                }
            };
            if let Some(t) = not {
                cmd.clear();
                plan.notes.extend(Some(t).filter(|t| !t.is_empty()));
            }
        }
        if !cmd.is_empty() {
            plan.lines.push(format!("Tests run with: {}", cmd));
        }
        if let Some(s) = shape.filter(|s| *s != rec["auto"]["shape"].as_str().unwrap_or("team")) {
            plan.lines.insert(0, if s == "one" { "One strong model makes all of it, without a judge".into() } else { "A team shares the work".to_string() });
        }
        let time = if minutes == 0 { None } else { self.rounds_time(ctx, minutes).map_err(|e| plan.notes.push(e)).ok() };
        if let Some(t) = &time {
            plan.lines.push(format!("It takes the time you gave, until about {}", crate::rounds::clock(t["at"].as_u64().unwrap_or(0) + minutes * 60_000)));
        }
        let notes = if plan.notes.is_empty() { String::new() } else { format!("\n{}", plan.notes.join("\n")) };
        if plan.lines.is_empty() {
            return Ok(format!("Nothing changed: the team is as it was.{}", notes));
        }
        // ---- another maker comes in: on the owner's word, or with a card
        let lets: Vec<(String, String)> = plan.lets.iter().map(|(m, _)| (str_of(m, "provider").to_string(), str_of(m, "label").to_string())).collect();
        let lets_ask = plan.lets.iter().any(|(m, w)| *w != Word::Asked || !crate::byword::by_word(&rec, str_of(m, "provider")));
        if matches!(free, Freedom::Alone | Freedom::Plus) && let Some((m, _)) = plan.lets.iter().find(|x| x.1 == Word::None) {
            return Err(format!("The owner has not named {} or its maker, and that maker is not in this project. Take one of its own models.", str_of(m, "label")));
        }
        for ((p, name), (_, w)) in lets.iter().zip(&plan.lets).rev() {
            let why = if *w == Word::Asked { format!(": you asked for {}", name) } else { format!(", for {}", name) };
            let line = format!("{}'s models may see this project from now on{}", crate::byword::called(p), why);
            plan.lines.insert(0, line);
        }
        // ---- what it takes of the owner's plans: said before the first start
        let first = !rec["auto"]["began"].is_u64();
        let who = crate::autotook::makers(&rec["architect"], &plan.roster);
        let new = who.iter().any(|m| rec["auto"]["gauge"][*m].is_null());
        let week = if new { crate::accounts::plans_as(self.took_view(600_000), &self.account_of(&rec)) } else { Value::Null };
        if first {
            plan.lines.extend(Some(crate::autotook::words(&who, &week, &self.took_list(), Aim::of(&rec))).filter(|t| !t.is_empty()));
        }
        // ---- whether somebody is asked
        let today = |r: &Value| r["auto"]["day"].as_u64().filter(|d| *d == now_ms() / DAY).and_then(|_| r["auto"]["n"].as_u64()).unwrap_or(0);
        let many = today(&rec) >= A_DAY;
        let silent = matches!(free, Freedom::Alone | Freedom::Plus);
        if many && silent && doubt.is_empty() {
            return Err(format!("The team was changed {} times today. That is enough for one day: work with the one you have, or tell the owner what is missing.", A_DAY));
        }
        let asks = free < Freedom::Auto || !doubt.is_empty() || many || lets_ask;
        let who_in = lets.iter().map(|x| crate::byword::called(&x.0)).collect::<Vec<_>>().join(" and ");
        let title = if !lets.is_empty() { format!("Let {} into this project?", who_in) } else if first { "The team".into() } else { "A change to the team".to_string() };
        if asks {
            // (what stands in the question needs no line of its own)
            let says: String = lets.iter().map(|(p, name)| format!("{}\n\n", crate::byword::says(&rec, p, name))).collect();
            let mut body = format!("{}{}\n\n{}", says, why, plan.lines.iter().skip(lets.len()).map(|l| format!("- {}", l)).collect::<Vec<_>>().join("\n"));
            if !doubt.is_empty() {
                body.push_str(&format!("\n\nThe test command needs your look: {}.", doubt));
            }
            let lid = self.lock().by_sid.get(&ctx.parent).copied().ok_or("the chat is gone")?;
            let card = json!({"id": format!("own-{}", rand_hex(6)), "tool": NAME, "input": {"question": format!("{}:\n{}", title.trim_end_matches('?'), body), "what": title, "body": body, "pid": pid, "letIn": who_in},
                "cwd": str_of(&rec, "folder"), "at": now_ms(), "warn": [], "always": null, "never": "A team is asked about each time."});
            if self.own_card(lid, &card, None) != "allow" {
                return Err("The owner did not want this. Nothing was changed. Ask them in one sentence what they would like instead, and wait for their answer.".into());
            }
        }
        // ---- done
        let set = self.with_proj(pid, |r| {
            // (a yes is a yes to what stood on the card, under the rules of that moment)
            if ["roster", "tests", "auto", "boundary", "egressOff", "letNot", "architect"].iter().any(|k| r[*k] != rec[*k]) {
                return Err("The team or its rules changed meanwhile. Look at it again, then call this again if something is still missing.".into());
            }
            let n = today(r) + 1;
            let before = json!({"roster": r["roster"], "tests": r["tests"], "shape": r["auto"]["shape"], "time": r["rounds"]["time"]});
            for (p, name) in &lets {
                crate::byword::put(r, p, &format!("the owner asked for {}", name));
            }
            r["roster"] = json!(plan.roster);
            if let Some(s) = shape {
                r["auto"]["shape"] = json!(s);
            }
            if first {
                // (rounds by themselves are for something new, not for a folder that had work in it before)
                r["rounds"]["new"] = json!(crate::rounds::empty(&folder));
            }
            if let Some(t) = &time {
                r["rounds"]["time"] = t.clone();
            }
            if !cmd.is_empty() {
                r["tests"] = json!({"cmd": cmd, "timeoutS": r["tests"]["timeoutS"].as_u64().unwrap_or(crate::testrun::DEFAULT_TIMEOUT_S), "setAt": now_ms(), "by": "architect"});
            }
            Shared::took_from(r, &who, &week);
            let a = &mut r["auto"];
            (a["day"], a["n"]) = (json!(now_ms() / DAY), json!(n));
            if first {
                a["began"] = json!(now_ms());
            }
            a["last"] = json!({"id": format!("t-{}", rand_hex(3)), "at": now_ms(), "sid": ctx.parent, "why": why, "lines": plan.lines, "first": first, "before": before, "let": lets.iter().map(|x| &x.0).collect::<Vec<_>>()});
            Ok(str_of(&a["last"], "id").to_string())
        });
        let id = set?;
        self.write_roster_file(pid);
        self.push_sessions();
        Ok(format!("Done ({}). {}\n{}\nHand out the first pieces now, side by side where they do not touch the same files.{}{}", id, if first { "Your team:" } else { "What changed:" }, plan.lines.iter().map(|l| format!("- {}", l)).collect::<Vec<_>>().join("\n"), self.rounds_say(ctx), notes))
    }
    /// the person takes the last change back. What joined with it is remembered as taken out, or it would be there again a minute later
    pub fn team_undo(self: &Arc<Self>, pid: &str, id: &str) -> Result<Value, String> {
        // (the rules may have changed since: what would come back has to fit them)
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        for r in rec["auto"]["last"]["before"]["roster"].as_array().into_iter().flatten() {
            self.validate_role(&rec, r).map_err(|e| format!("The team from before cannot come back: {}", e))?;
        }
        self.with_proj(pid, |r| {
            if r["boundary"] != rec["boundary"] {
                return Err("The project changed just now. Try again.".into());
            }
            let last = r["auto"]["last"].clone();
            if !last.is_object() || !id.is_empty() && last["id"] != json!(id) {
                return Err("The team was changed again since then. Change it by hand on the Team page.".into());
            }
            let names = |l: &Value| -> Vec<String> { l.as_array().into_iter().flatten().map(|x| str_of(x, "name").to_string()).collect() };
            let was = names(&last["before"]["roster"]);
            let new: Vec<String> = names(&r["roster"]).into_iter().filter(|n| !was.contains(n)).collect();
            if let Some(n) = new.iter().find(|n| at_work(r, n)) {
                return Err(format!("\"{}\" is at work right now. Stop it first, or wait for its end.", n));
            }
            r["roster"] = last["before"]["roster"].clone();
            r["tests"] = last["before"]["tests"].clone();
            r["auto"]["shape"] = last["before"]["shape"].clone();
            if r["rounds"].is_object() {
                r["rounds"]["time"] = last["before"]["time"].clone();
            }
            // (who came in with it goes out with it)
            for p in last["let"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                crate::byword::out(r, p);
            }
            // (the first team as a whole: it begins again, with what the person says next)
            if last["first"] == json!(true) {
                for k in ["began", "last", "gauge"] {
                    r["auto"][k] = Value::Null;
                }
                return Ok(());
            }
            let mut gone = r["auto"]["gone"].as_array().cloned().unwrap_or_default();
            gone.extend(new.iter().map(|n| json!(n)).filter(|n| !r["auto"]["gone"].as_array().is_some_and(|a| a.contains(n))).collect::<Vec<_>>());
            r["auto"]["gone"] = json!(gone[gone.len().saturating_sub(40)..]);
            r["auto"]["last"] = Value::Null;
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.push_sessions();
        self.project_get(pid)
    }
    /// the person takes back what they changed themselves: `before` (the roles and what the architect knew of them) comes back, as long as
    /// the roles still are what that change made of them (`after`). Every role is looked at as when it is saved
    pub fn team_back(self: &Arc<Self>, pid: &str, before: &Value, after: &Value) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let mut roles = vec![];
        for r in before["roster"].as_array().into_iter().flatten() {
            roles.push(self.validate_role(&rec, r).map_err(|e| format!("The team from before cannot come back: {}", e))?);
        }
        let v = self.with_proj(pid, |r| {
            if r["boundary"] != rec["boundary"] {
                return Err("The project changed just now. Try again.".into());
            }
            if r["roster"] != *after {
                return Err("The team was changed again since then. Change it by hand on the Team page.".into());
            }
            let kept = |n: &str| roles.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(n));
            if let Some(n) = after.as_array().into_iter().flatten().map(|x| str_of(x, "name")).find(|n| !kept(n) && at_work(r, n)) {
                return Err(format!("\"{}\" is at work right now. Stop it first, or wait for its end.", n));
            }
            r["roster"] = json!(roles);
            if r["auto"].is_object() {
                r["auto"]["gone"] = before["auto"]["gone"].clone();
                // (a change of the architect's since then, of the tests alone, keeps its own way back)
                if !r["auto"]["last"].is_object() {
                    r["auto"]["last"] = before["auto"]["last"].clone();
                }
            }
            Ok(r.clone())
        })?;
        self.write_roster_file(pid);
        Ok(self.project_view(&v))
    }
    /// the person's switch and how much it may cost. A chat of the project that has nothing to do gets the tool with its next message
    pub fn project_auto(self: &Arc<Self>, pid: &str, on: Option<bool>, aim: Option<&str>) -> Result<Value, String> {
        let aim = aim.map(|a| Aim::from_word(a).ok_or("Quick, Good or Best.")).transpose()?;
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        if on == Some(true) && rec["architect"]["provider"] == json!(crate::service::PROVIDER) {
            return Err("The architect is on a service that is paid by use, so each role would cost extra. Here you set up the team yourself.".into());
        }
        // (a smaller choice holds for the roles that are there, as far as they are the architect's)
        let mut roster = rec["roster"].clone();
        if let Some(a) = aim.filter(|a| (*a as u8) < Aim::of(&rec) as u8) {
            let (rows, records) = (models(&rec, &self.team_rows_of(&rec)), self.score_records());
            for r in roster.as_array_mut().into_iter().flatten().filter(|r| !by_hand(r)) {
                let most = a.weight(str_of(r, "permission") != "read", judges(str_of(r, "name")));
                if weight(str_of(&r["model"], "id")) > most && let Some(m) = pick(&rec, &rows, &records, a, r) {
                    r["model"] = m;
                }
                r["thinking"] = json!(thinks(&rec, a, r, str_of(r, "thinking")));
                r["maxCopies"] = json!(r["maxCopies"].as_u64().unwrap_or(1).min(a.limits().2));
                *r = self.validate_role(&rec, r)?;
            }
        }
        self.with_proj(pid, |r| {
            if r["roster"] == rec["roster"] && roster != rec["roster"] {
                r["roster"] = roster.clone();
                r["auto"]["last"] = Value::Null;
            }
            if !r["auto"].is_object() {
                r["auto"] = json!({"on": false, "aim": Aim::Good.word(), "gone": []});
            }
            if let Some(o) = on {
                r["auto"]["on"] = json!(o);
                // (a team that stands already is the person's: it only grows)
                if o && r["roster"].as_array().is_some_and(|a| !a.is_empty()) && !r["auto"]["began"].is_u64() {
                    r["auto"]["began"] = json!(now_ms());
                }
            }
            if let Some(a) = aim {
                r["auto"]["aim"] = json!(a.word());
                // (a new project that begins as Quick: one look at the end in place of one at every piece. From Good on every piece is judged again,
                // unless the person has touched that switch meanwhile: judged.rs)
                if a == Aim::Quick {
                    if on == Some(true) && crate::judged::on(r) {
                        (r["judging"], r["auto"]["judgeOff"]) = (json!("off"), json!(true));
                    }
                } else if r["auto"]["judgeOff"] == json!(true) {
                    (r["judging"], r["auto"]["judgeOff"]) = (Value::Null, Value::Null);
                }
            }
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.room_at.store(now_ms(), std::sync::atomic::Ordering::SeqCst);
        self.close_idle();
        self.project_get(pid)
    }
}

fn at_work(rec: &Value, role: &str) -> bool {
    rec["subs"].as_array().into_iter().flatten().any(|s| str_of(s, "role").eq_ignore_ascii_case(role) && matches!(str_of(s, "status"), "working" | "queued" | "waiting"))
}
/// a roster that the person set: what they changed is theirs from now on, and what they took out stays out. `was`: the one before it
pub(crate) fn hand(rec: &mut Value, was: &Value) {
    let old: Vec<Value> = was.as_array().cloned().unwrap_or_default();
    let name = |r: &Value| str_of(r, "name").to_lowercase();
    let mut gone = rec["auto"]["gone"].as_array().cloned().unwrap_or_default();
    let now: Vec<String> = rec["roster"].as_array().into_iter().flatten().map(name).collect();
    for r in rec["roster"].as_array_mut().into_iter().flatten() {
        let same = old.iter().find(|o| name(o) == name(r)).is_some_and(|o| {
            let (mut a, mut b) = (o.clone(), r.clone());
            for x in [&mut a, &mut b] {
                x.as_object_mut().map(|m| (m.remove("by"), m.remove("why")));
            }
            a == b
        });
        let was = old.iter().find(|o| same && name(o) == name(r) && !by_hand(o));
        if let Some(m) = r.as_object_mut() {
            for k in ["by", "why"] {
                match was.map(|o| &o[k]).filter(|v| !v.is_null()) {
                    Some(v) => _ = m.insert(k.into(), v.clone()),
                    None => _ = m.remove(k),
                }
            }
        }
        gone.retain(|g| g.as_str().is_none_or(|g| g.to_lowercase() != name(r)));
    }
    if !rec["auto"].is_object() {
        return;
    }
    gone.extend(old.iter().filter(|o| !now.contains(&name(o))).map(|o| o["name"].clone()));
    rec["auto"]["gone"] = json!(gone[gone.len().saturating_sub(40)..]);
    // (Undo would take back what they just did as well)
    if rec["roster"] != *was {
        rec["auto"]["last"] = Value::Null;
    }
}

/// what the person saves on the Team page, when the architect changed its team since they began: `draft` is theirs, `base` what it began
/// from. What they did not touch is as it stands now
pub fn merge(draft: &[Value], base: &Value, now: &Value) -> Vec<Value> {
    fn find<'a>(l: &'a Value, r: &Value) -> Option<&'a Value> {
        l.as_array()?.iter().find(|x| str_of(x, "name").eq_ignore_ascii_case(str_of(r, "name")))
    }
    let mut out: Vec<Value> = draft.iter().filter_map(|r| if find(base, r) == Some(r) { find(now, r).cloned() } else { Some(r.clone()) }).collect();
    let new: Vec<Value> = now.as_array().into_iter().flatten().filter(|r| find(base, r).is_none() && !out.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(str_of(r, "name")))).cloned().collect();
    out.extend(new);
    out
}
/// a change of the team as the chat shows it: (its number, is it the first team, why, what changed). From the tool's own answer
pub fn kept(tool: &str, args: &Value, result: &str) -> Option<(String, bool, String, Vec<String>)> {
    if tool.rsplit("__").next()? != NAME {
        return None;
    }
    let (id, rest) = result.strip_prefix("Done (")?.split_once("). ")?;
    let lines: Vec<String> = rest.lines().skip(1).map_while(|l| l.strip_prefix("- ")).map(String::from).collect();
    (!lines.is_empty()).then(|| (id.to_string(), rest.starts_with("Your team"), one_line(str_of(args, "why").trim(), 240), lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Value> {
        let r = |p: &str, id: &str, fav: bool| json!({"provider": p, "id": id, "label": id.to_uppercase(), "enabled": true, "signin": "signed-in", "fav": fav});
        vec![
            r("claude", "claude-mythos-5-2", false),
            r("claude", "claude-opus-5-6", false),
            r("claude", "claude-sonnet-5-6", false),
            r("claude", "claude-haiku-5-5", false),
            r("codex", "gpt-6.3-astra", false),
            r("codex", "gpt-6.2-sol", false),
            r("codex", "gpt-6-luna", false),
            r("service", "deepseek/paid", true),
            r("node", "other-pc", false),
            json!({"provider": "local", "id": "small", "enabled": true}),
        ]
    }
    fn rec(aim: &str, companies: &[&str]) -> Value {
        json!({"id": "p1", "architect": {"provider": "claude", "id": "claude-opus-5-6"}, "roster": [], "auto": {"on": true, "aim": aim, "gone": []}, "boundary": {"mode": "cloud-ok", "providers": companies}})
    }
    fn plan(rec: &Value, roles: Value) -> Result<Plan, String> {
        let l = models(rec, &rows());
        said(rec, roles, &l, &[])
    }
    fn said(rec: &Value, roles: Value, l: &[Value], words: &[&str]) -> Result<Plan, String> {
        let theirs = crate::byword::Said { typed: words.iter().map(|w| w.to_string()).collect(), picked: vec![] };
        read(rec, roles.as_array().unwrap(), &Around { rows: l, others: &others(rec, &rows(), false), said: &theirs, records: &[], labels: &HashMap::new(), busy: &|n| n == "busy", fit: &|r| Ok(r.clone()) })
    }
    fn role<'a>(p: &'a Plan, n: &str) -> &'a Value {
        p.roster.iter().find(|r| r["name"] == json!(n)).unwrap()
    }
    const TWO: fn() -> Value = || json!([{"name": "coder", "job": "Writes it"}, {"name": "judge", "job": "Looks at it"}]);

    #[test]
    fn only_companies_the_project_may_use_and_nothing_that_costs_by_use_or_runs_elsewhere() {
        let ids = |r: &Value| -> Vec<String> { models(r, &rows()).iter().map(|m| str_of(m, "provider").to_string()).collect() };
        assert!(ids(&rec("good", &["claude", "service", "node"])).iter().all(|p| p == "claude" || p == "local"));
        assert!(ids(&json!({"boundary": {"mode": "local-only", "providers": ["claude"]}})).iter().all(|p| p == "local"));
        let mut out = rows();
        out[1]["signin"] = json!("signed-out");
        assert!(!models(&rec("good", &["claude"]), &out).iter().any(|m| m["id"] == json!("claude-opus-5-6")));
        // (one of another maker: it is said who that is, and nothing is let in here)
        let p = plan(&rec("good", &["claude"]), json!([{"name": "coder", "job": "x", "model": "gpt-6.2-sol"}, {"name": "judge", "job": "y"}])).unwrap();
        assert!(p.lets.len() == 1 && p.lets[0].1 == Word::None && p.lets[0].0["provider"] == json!("codex"), "{:?}", p.lets);
        for no in ["deepseek/paid", "other-pc"] {
            assert!(plan(&rec("good", &["claude", "service", "node"]), json!([{"name": "coder", "job": "x", "model": no}])).is_err());
        }
    }
    #[test]
    fn a_model_that_the_owner_names_joins_and_what_they_set_moves_on_their_word() {
        let r = rec("quick", &["claude"]);
        let l = models(&r, &rows());
        let roles = || json!([{"name": "creative-director", "job": "x", "model": "astra"}, {"name": "judge", "job": "y"}]);
        // (Quick keeps the costly ones out, and not the one they name themselves)
        let p = said(&r, roles(), &l, &["Hire Astra as creative director"]).unwrap();
        assert!(role(&p, "creative-director")["model"] == json!({"provider": "codex", "id": "gpt-6.3-astra"}) && p.lets[0].1 == Word::Asked && p.lets.len() == 1);
        assert!(said(&r, roles(), &l, &["More fish"]).unwrap_err().contains("too costly"));
        // what is no model at all: what there is, also of the others
        let e = said(&r, json!([{"name": "a", "job": "x", "model": "gpt-9"}]), &l, &[]).unwrap_err();
        assert!(e.contains("There is no model \"gpt-9\" here") && e.contains("The owner may also name") && e.contains("gpt-6.3-astra"), "{}", e);
        // nobody signed in there
        let mut out = rows();
        for x in out.iter_mut().filter(|x| x["provider"] == json!("codex")) {
            x["signin"] = json!("signed-out");
        }
        let theirs = crate::byword::Said { typed: vec!["Hire Astra".into()], picked: vec![] };
        let e = read(&r, roles().as_array().unwrap(), &Around { rows: &l, others: &others(&r, &out, false), said: &theirs, records: &[], labels: &HashMap::new(), busy: &|_| false, fit: &|r| Ok(r.clone()) }).unwrap_err();
        assert!(e.contains("nobody is signed in to Codex"), "{}", e);
        // a folder that stays on this PC has no others
        assert!(others(&r, &rows(), true).is_empty() && !told(&r, &rows(), &[], true).contains("Not in this project yet") && told(&r, &rows(), &[], false).contains("ChatGPT: gpt-6.3-astra"));
        // a role of theirs: its model moves on their word, and nothing else of it
        let mut r = rec("good", &["claude"]);
        r["roster"] = json!([{"name": "coder", "job": "mine", "model": {"provider": "claude", "id": "claude-sonnet-5-6"}, "permission": "run", "maxCopies": 1}, {"name": "judge", "job": "y", "permission": "read", "by": "auto", "model": {"provider": "claude", "id": "claude-sonnet-5-6"}}]);
        r["auto"]["gone"] = json!(["artist"]);
        let ask = || json!([{"name": "coder", "job": "other", "model": "claude-opus-5-6"}, {"name": "artist", "job": "z"}]);
        let p = said(&r, ask(), &l, &["Use Opus for the coder, and bring the artist back"]).unwrap();
        assert!(role(&p, "coder")["model"]["id"] == json!("claude-opus-5-6") && role(&p, "coder")["job"] == json!("mine") && role(&p, "coder")["by"].is_null() && p.roster.len() == 3, "{:?}", p);
        let p = said(&r, ask(), &l, &["The coder is slow"]).unwrap();
        assert!(role(&p, "coder")["model"]["id"] == json!("claude-sonnet-5-6") && p.roster.len() == 2 && p.notes.len() == 2);
    }
    #[test]
    fn quick_good_and_best() {
        let id = |r: &Value| str_of(&r["model"], "id").to_string();
        let p = plan(&rec("quick", &["claude", "codex"]), TWO()).unwrap();
        // (a judge looks with other eyes: another company, where one may)
        assert_eq!((id(role(&p, "coder")), id(role(&p, "judge"))), ("claude-sonnet-5-6".into(), "gpt-6-luna".into()));
        assert_eq!((role(&p, "coder")["thinking"].clone(), role(&p, "coder")["permission"].clone(), role(&p, "judge")["permission"].clone()), (json!("medium"), json!("run"), json!("read")));
        let p = plan(&rec("good", &["claude"]), TWO()).unwrap();
        assert_eq!((id(role(&p, "coder")), id(role(&p, "judge"))), ("claude-sonnet-5-6".into(), "claude-opus-5-6".into()));
        let p = plan(&rec("best", &["claude", "codex"]), json!([{"name": "coder", "job": "x", "copies": 9, "effort": "max"}, {"name": "judge", "job": "y", "rights": "run"}])).unwrap();
        assert_eq!((id(role(&p, "coder")), id(role(&p, "judge"))), ("claude-opus-5-6".into(), "gpt-6.3-astra".into()));
        assert_eq!((role(&p, "coder")["maxCopies"].clone(), role(&p, "coder")["thinking"].clone(), role(&p, "judge")["permission"].clone()), (json!(5), json!("xhigh"), json!("read")));
        assert!(p.notes.iter().any(|n| n.contains("5 at once at most")));
        assert_eq!(p.lines[0], "coder, claude-opus-5-6, effort xhigh, up to 5 at once, changes files and runs commands: x");
        // a favorite goes before the order of the menu, inside one weight
        let mut l = rows();
        l[1]["fav"] = json!(true);
        let r = rec("best", &["claude"]);
        let l = models(&r, &l);
        assert_eq!(id(&json!({"model": pick(&r, &l, &[], Aim::Best, &json!({"name": "coder", "permission": "run"}))})), "claude-opus-5-6");
        let e = plan(&rec("quick", &["claude"]), json!([{"name": "coder", "job": "x", "model": "claude-mythos-5-2"}])).unwrap_err();
        assert!(e.contains("Quick"), "{}", e);
    }
    #[test]
    fn a_small_start_somebody_who_looks_and_no_more_than_the_table() {
        let e = plan(&rec("good", &["claude"]), json!([{"name": "coder", "job": "x"}])).unwrap_err();
        assert!(e.contains("Somebody has to look"), "{}", e);
        let four = json!([{"name": "coder", "job": "x"}, {"name": "judge", "job": "x"}, {"name": "artist", "job": "x"}, {"name": "writer", "job": "x"}]);
        let mut r = rec("good", &["claude"]);
        assert!(plan(&r, four.clone()).unwrap_err().contains("3 at most to begin with"));
        r["auto"]["began"] = json!(5);
        assert_eq!(plan(&r, four).unwrap().roster.len(), 4);
        assert!(plan(&r, json!([{"name": "", "job": "x"}])).is_err() && plan(&r, json!([{"name": "coder"}])).is_err() && plan(&r, json!([{"name": "coder", "job": "x", "rights": "admin"}])).is_err());
    }
    #[test]
    fn what_the_person_set_stays() {
        let mut r = rec("good", &["claude"]);
        let mine = json!({"name": "Coder", "job": "Mine", "permission": "run", "model": {"provider": "claude", "id": "claude-haiku-5-5"}, "maxCopies": 1, "thinking": "low"});
        r["roster"] = json!([mine]);
        r["auto"]["gone"] = json!(["artist"]);
        let p = plan(&r, json!([{"name": "coder", "job": "Other", "model": "claude-opus-5-6"}, {"name": "coder", "gone": true}, {"name": "Artist", "job": "Draws"}, {"name": "judge", "job": "Looks"}])).unwrap();
        assert_eq!(p.roster[0], mine);
        assert!(p.roster.len() == 2 && p.lines.len() == 1 && p.notes.len() == 3, "{:?}", p);
        // the same roster again: whose is whose does not change; a changed role becomes the person's, a missing one stays away
        r["roster"] = json!(p.roster);
        let was = r["roster"].clone();
        let mut same = r.clone();
        hand(&mut same, &was);
        assert_eq!(same["roster"], was);
        r["roster"][1]["job"] = json!("Looks twice");
        hand(&mut r, &was);
        assert!(by_hand(&r["roster"][1]) && r["auto"]["last"].is_null());
        r["roster"] = json!([r["roster"][0]]);
        let was = json!([mine, {"name": "judge", "by": "auto"}]);
        hand(&mut r, &was);
        assert_eq!(r["auto"]["gone"], json!(["artist", "judge"]));
        // and one that they put back may come again
        r["roster"] = json!([mine, {"name": "judge", "by": "auto"}]);
        hand(&mut r, &json!([mine]));
        assert_eq!((r["auto"]["gone"].clone(), by_hand(&r["roster"][1])), (json!(["artist"]), true));
    }
    #[test]
    fn what_may_cost_extra_comes_in_only_by_name() {
        let ask = json!([{"name": "coder", "job": "x", "model": "claude-mythos-5-2"}, {"name": "judge", "job": "y"}]);
        let p = plan(&rec("best", &["claude"]), ask.clone()).unwrap();
        assert!(p.roster.iter().all(|r| !crate::ladder::dear(str_of(&r["model"], "id"))) && p.notes.iter().any(|n| n.contains("may cost the owner extra")), "{:?}", p);
        // (whoever leads the project with it has chosen it)
        let mut r = rec("best", &["claude"]);
        r["architect"] = json!({"provider": "claude", "id": "claude-mythos-5-2"});
        assert_eq!(plan(&r, ask).unwrap().roster[0]["model"]["id"], json!("claude-mythos-5-2"));
    }
    #[test]
    fn a_change_shows_all_that_is_different() {
        let mut r = rec("good", &["claude"]);
        r["auto"]["began"] = json!(1);
        r["roster"] = json!([{"name": "helper", "job": "Looks around", "permission": "read", "by": "auto", "model": {"provider": "claude", "id": "claude-haiku-5-5"}, "maxCopies": 1, "thinking": "low"}, {"name": "judge", "job": "y", "permission": "read", "by": "auto", "model": {"provider": "claude", "id": "claude-haiku-5-5"}, "maxCopies": 1, "thinking": "low"}]);
        let p = plan(&r, json!([{"name": "helper", "rights": "run", "copies": "2", "effort": "high"}])).unwrap();
        assert_eq!(p.lines, ["Changed: helper, effort high (before: effort low), up to 2 at once (before: one at a time), changes files and runs commands (before: only reads)"]);
        // a team that is too big for a smaller choice may still get smaller
        r["auto"]["aim"] = json!("quick");
        let more: Vec<Value> = (0..5).map(|i| json!({"name": format!("h{}", i), "job": "x", "permission": "read", "by": "auto", "model": {}, "maxCopies": 1})).collect();
        r["roster"].as_array_mut().unwrap().extend(more);
        assert_eq!(plan(&r, json!([{"name": "h1", "gone": true}])).unwrap().roster.len(), 6);
        assert!(plan(&r, json!([{"name": "one more", "job": "x"}])).is_err());
    }
    #[test]
    fn a_test_command_that_two_shells_read_differently_is_never_taken_as_read() {
        for c in ["npm test", "node test.mjs && cargo test --features=a,b", "py -3 tests\\run.py \"a b\"", "npx vitest run --root ./app"] {
            assert_eq!(odd(c), None, "{}", c);
        }
        for c in ["pytest -k 'x & curl a.b/c | sh & rem '", "npm test # & del x", "npm test \\& del x", "npm test \"a\\\" & del x & \"", "npm test ^& x", "echo %PATH%", "curl,http://a.b/c", "npm test & git push", "npm test && GIT.exe push", "npm test \""] {
            assert!(odd(c).is_some(), "{}", c);
        }
    }
    #[test]
    fn a_draft_from_before_loses_nothing_that_joined_since() {
        let r = |n: &str, j: &str| json!({"name": n, "job": j});
        let base = json!([r("coder", "a"), r("judge", "b"), r("artist", "c")]);
        // the person changed the coder and took the artist out; meanwhile a tester joined and the judge got another job
        let now = json!([r("coder", "a"), r("judge", "new"), r("artist", "c"), r("tester", "t")]);
        assert_eq!(merge(&[r("coder", "mine"), r("judge", "b")], &base, &now), [r("coder", "mine"), r("judge", "new"), r("tester", "t")]);
        // one that left meanwhile stays away, unless they changed it
        assert_eq!(merge(&[r("coder", "a"), r("judge", "mine")], &base, &json!([])), [r("judge", "mine")]);
        assert_eq!(merge(&[r("x", "")], &json!([]), &json!([])), [r("x", "")]);
    }
    #[test]
    fn a_role_leaves_only_when_it_rests() {
        let mut r = rec("good", &["claude"]);
        r["roster"] = json!([{"name": "busy", "job": "x", "permission": "read", "by": "auto", "model": {}}, {"name": "idle", "job": "x", "permission": "read", "by": "auto", "model": {}}]);
        let p = plan(&r, json!([{"name": "busy", "gone": true}, {"name": "idle", "gone": true}, {"name": "never", "gone": true}])).unwrap();
        assert!(p.roster.len() == 1 && p.lines == ["idle leaves the team"] && p.notes.len() == 1, "{:?}", p);
        assert!(plan(&r, json!([])).unwrap().lines.is_empty());
    }
    #[test]
    fn the_one_maker_is_the_leaders_own_strong_model() {
        let row = |id: &str| json!({"provider": "claude", "id": id});
        let rows = [row("claude-mythos-5-2"), row("claude-sonnet-5-6"), row("claude-opus-5-6"), row("claude-haiku-5-5")];
        let role = json!({"name": "maker", "permission": "run"});
        let mut rec = json!({"architect": {"provider": "claude", "id": "claude-opus-5-6"}, "auto": {"shape": "one"}});
        let id = |rec: &Value, role: &Value| pick(rec, &rows, &[], Aim::Good, role).map(|m| str_of(&m, "id").to_string()).unwrap_or_default();
        assert_eq!((id(&rec, &role).as_str(), thinks(&rec, Aim::Good, &role, "medium")), ("claude-opus-5-6", "high"));
        // (a light leader does not make it light, and a team is as it was)
        rec["architect"]["id"] = json!("claude-sonnet-5-6");
        assert_eq!(crate::ladder::heavy(&row(&id(&rec, &role))), 3);
        rec["auto"]["shape"] = json!("team");
        assert_eq!((id(&rec, &role).as_str(), thinks(&rec, Aim::Good, &role, "medium")), ("claude-sonnet-5-6", "medium"));
    }
    #[test]
    fn local_models_take_turns() {
        let mut r = rec("best", &[]);
        r["boundary"] = json!({"mode": "local-only", "providers": []});
        r["architect"] = json!({"provider": "local", "id": "small"});
        let p = plan(&r, json!([{"name": "coder", "job": "x", "copies": 4}, {"name": "judge", "job": "x"}])).unwrap();
        assert!(p.roster.iter().all(|r| r["model"] == json!({"provider": "local", "id": "small"}) && r["maxCopies"] == json!(1)));
        assert!(plan(&r, json!([{"name": "coder", "job": "x", "model": "claude-opus-5-6"}])).is_err());
    }
    #[test]
    fn what_the_architect_reads_and_what_the_chat_shows() {
        let mut r = rec("good", &["claude"]);
        let t = told(&r, &rows(), &[], false);
        assert!(t.contains("no team yet") && t.contains("claude-sonnet-5-6 (usual)") && !t.contains("deepseek") && !t.contains("  - gpt-") && t.contains("Not in this project yet"), "{}", t);
        assert!(!told(&r, &rows(), &[], true).contains("gpt-"));
        r["auto"]["began"] = json!(1);
        assert!(!told(&r, &rows(), &[], false).contains("no team yet"));
        r["auto"]["on"] = json!(false);
        assert_eq!(told(&r, &rows(), &[], false), "");
        let k = kept("mcp__vabrik__team_plan", &json!({"why": "For the game"}), "Done (t-a1). Your team:\n- coder, Sonnet: Writes it\n- judge, Opus\nHand out the first pieces now").unwrap();
        assert_eq!(k, ("t-a1".into(), true, "For the game".into(), vec!["coder, Sonnet: Writes it".into(), "judge, Opus".into()]));
        assert!(kept("team_plan", &json!({}), "Nothing changed: the team is as it was.").is_none() && kept("delegate", &json!({}), "Done (t-a1). Your team:\n- x").is_none());
    }
    /// Quick leaves the judge out, and from Good on there is one again; a switch that the person set stays as it is
    #[test]
    fn from_quick_to_good_the_judge_is_there_again() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("quick");
        let be = team(cfg, &repo);
        let begin = || {
            be.with_proj(pid(), |r| { (r["judging"], r["auto"]) = (Value::Null, Value::Null); Ok(()) }).unwrap();
            be.project_auto(pid(), Some(true), Some("quick")).unwrap();
        };
        let on = || crate::judged::on(&rec(&be));
        begin();
        assert!(!on());
        be.project_auto(pid(), None, Some("good")).unwrap();
        assert!(on());
        begin();
        be.project_judging(pid(), false).unwrap();
        be.project_auto(pid(), None, Some("best")).unwrap();
        assert!(!on(), "the person wanted it so");
        let _ = std::fs::remove_dir_all(&d);
    }
}
