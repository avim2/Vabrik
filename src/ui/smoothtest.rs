// UI test: a project with a long history is as quick to scroll as a new one. Each page is drawn while the wheel turns, once for a project
// with next to nothing in it and once for one with as much as weeks of work leave behind; the time per picture may not differ by much
use super::*;
use crate::util::*;
use super::super::projui::Tab;
pub(super) const SMOOTH_STAGE: u32 = 2170;
/// what a picture of the big one may take longer, in ms (a program built for tests alone is some six times slower)
const MORE: f32 = if cfg!(debug_assertions) { 14.0 } else { 4.0 };
const TABS: [Tab; 13] = [Tab::Home, Tab::Team, Tab::Board, Tab::Files, Tab::Git, Tab::Sessions, Tab::Escalations, Tab::Egress, Tab::Score, Tab::Memory, Tab::Rules, Tab::Queue, Tab::Policies];
const IDS: [&str; 2] = ["p0000000000aa", "p0000000000bb"];
const PIECE: &str = "sub-0000000b03";
#[derive(Default)]
struct Run {
    at: usize,
    took: Vec<f32>,
    all: Vec<(String, [f32; 2])>,
}
static RUN: std::sync::Mutex<Option<Run>> = std::sync::Mutex::new(None);

/// a project as the window holds it, with `n` times as much of everything
fn made(id: &str, n: usize) -> Value {
    let now = now_ms();
    let words = |k: usize| "The gate opens when both bells ring, and closes behind the last one. ".repeat(k);
    let model = json!({"provider": "claude", "id": "claude-sonnet-5-5"});
    let role = |i: usize| ["coder", "reader", "painter"][i % 3];
    let subs: Vec<Value> = (0..2 * n).map(|i| json!({"id": format!("sub-0000000{}{:02}", if id == IDS[1] { "b" } else { "a" }, i), "role": role(i), "model": model, "modelLabel": "Sonnet 5.5",
        "status": if i == 3 { "refused" } else { "done" }, "kind": "task", "task": words(28), "report": words(40), "started": now - 9_000_000, "created": now - 9_000_000, "ended": now - 8_000_000,
        "changed": (0..12).map(|f| json!({"change": "changed", "path": format!("src/part{}/file{}.rs", i, f)})).collect::<Vec<_>>()})).collect();
    json!({"id": id, "name": if n > 1 { "Long history" } else { "New one" }, "folder": "C:\\made up\\garden", "architect": model, "updated": now, "created": now, "boundary": {"mode": "cloud-ok", "providers": ["claude"]},
        "roster": (0..7).map(|i| json!({"name": format!("role {}", i), "model": model, "perm": "write", "note": "One part of the work"})).collect::<Vec<_>>(), "sessions": [], "subs": subs,
        "board": (0..2 * n).map(|i| json!({"id": format!("t{}", i), "title": format!("Piece {} of the garden", i), "status": if i == 3 { "refused" } else { "done" }, "brief": words(20), "notes": [{"by": "coder", "text": words(60), "at": now}],
            "subs": [format!("sub-0000000b{:02}", i)], "updated": now})).collect::<Vec<_>>(),
        "refused": [{"sub": PIECE, "taskId": "t3", "task": words(20), "role": "painter", "model": model, "modelLabel": "Sonnet 5.5", "reason": words(5), "at": now}],
        "files": (0..60 * n).map(|i| json!({"path": format!("src/part{}/file{}.rs", i % 40, i), "abs": format!("C:\\made up\\garden\\src\\part{}\\file{}.rs", i % 40, i), "role": "coder", "model": model, "modelLabel": "Sonnet 5.5",
            "change": "changed", "kind": "code", "where": "folder", "sub": PIECE, "at": now})).collect::<Vec<_>>(),
        "egress": (0..10 * n).map(|i| json!({"provider": "claude", "role": "coder", "modelLabel": "Sonnet 5.5", "bytes": 4000 + i, "files": 3, "kind": "prompt", "at": now, "sub": PIECE})).collect::<Vec<_>>(),
        "ruleLog": (0..12 * n).map(|_| json!({"at": now, "role": "coder", "command": words(4), "decision": "allow", "rule": "r1", "why": words(1)})).collect::<Vec<_>>()})
}

impl App {
    pub(super) fn ut_smooth(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == SMOOTH_STAGE.to_string());
        let end = if only { END_STAGE } else { choosetest::CHOOSE_STAGE };
        ctx.request_repaint();
        match stage - SMOOTH_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                self.pages_away();
                *RUN.lock().unwrap() = Some(Run::default());
                Some(stage + 1)
            }
            1 => {
                // (an event with all projects may have taken them away)
                for (id, n) in IDS.iter().zip([1, 33]) {
                    if self.proj(id).is_none() {
                        self.pj.projects.push(Arc::new(made(id, n)));
                    }
                }
                let mut g = RUN.lock().unwrap();
                let run = g.as_mut().unwrap();
                let (page, big) = (run.at / 2, run.at % 2);
                if page > TABS.len() {
                    drop(g);
                    return Some(stage + 1);
                }
                let id = IDS[big];
                // the page of a piece of work comes last (the small one has it from the same list)
                let cur = if page < TABS.len() { id.to_string() } else { format!("sub-0000000{}", ["a01", "b03"][big]) };
                if self.cur.as_deref() != Some(cur.as_str()) {
                    self.select(&cur);
                }
                if page < TABS.len() && self.pj.tab != TABS[page] {
                    self.pj.tab = TABS[page];
                }
                // (the first pictures lay everything out)
                if el > 0.25 || !run.took.is_empty() {
                    run.took.push(super::super::LAST_US.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0);
                }
                // (what is out of sight is not laid out: what is in sight must be there all the same, down to the lower edge)
                if run.took.len() == 7 && big == 1 && page < TABS.len() {
                    let (sign, least) = match TABS[page] {
                        Tab::Files => ("src/part", 9),
                        Tab::Egress => ("prompt", 18),
                        _ => ("", 0),
                    };
                    let n = cleantest::words(ctx).iter().filter(|w| w.contains(sign)).count();
                    if least > 0 {
                        self.ut_shoot(&format!("smooth-{:?}.png", TABS[page]));
                        self.ut_check(&format!("UI: smooth: scrolled far down, {:?} shows its rows without a hole", TABS[page]), n >= least, format!("{} rows in sight", n));
                    }
                }
                let down = (run.took.len() / 7) % 2 == 0;
                if self.inject.is_empty() {
                    self.ut_wheel(egui::pos2(760.0, 420.0), if down { -15.0 } else { 15.0 });
                }
                if run.took.len() < 20 {
                    return None;
                }
                let mut l = std::mem::take(&mut run.took);
                l.drain(..4);
                l.sort_by(f32::total_cmp);
                let mid = l[l.len() / 2];
                let name = if page < TABS.len() { format!("{:?}", TABS[page]) } else { "a piece".into() };
                match run.all.last_mut().filter(|x| x.0 == name) {
                    Some(x) => x.1[1] = mid,
                    None => run.all.push((name, [mid, 0.0])),
                }
                run.at += 1;
                Some(stage)
            }
            _ => {
                let all = std::mem::take(&mut RUN.lock().unwrap().as_mut().unwrap().all);
                let say = all.iter().map(|(n, t)| format!("{} {:.1}/{:.1}", n, t[0], t[1])).collect::<Vec<_>>().join(", ");
                println!("     smooth: ms per picture, new project/long history: {}", say);
                let slow: Vec<&str> = all.iter().filter(|(_, t)| t[1] - t[0] > MORE).map(|x| x.0.as_str()).collect();
                self.ut_check("UI: smooth: the pages of a project with a long history scroll as those of a new one", all.len() == TABS.len() + 1 && slow.is_empty(), format!("too slow: {:?}; {}", slow, say));
                self.pj.projects.retain(|p| !IDS.contains(&str_of(p, "id")));
                self.start_page();
                Some(end)
            }
        }
    }
}
