// Back and forward through the places the person was (the owner, 29 Dec 2026: from a project's Timeline into the chat of one of its models,
// "and then wanting to just go back to the timeline without having to press the project folder again").
//
// Nothing that opens a place has to know of this. Each half of the window looks once a frame where it is; when that changed, the place
// before goes on its list. A new page is covered as soon as `Over` names it. A place that is gone meanwhile (a deleted chat) is passed by.
use super::projui::Tab;
use super::theme::*;
use super::uitest::probe;
use super::App;
use crate::util::str_of;
use eframe::egui::{self, Ui};

/// what lies over the chats
#[derive(Debug, Clone, PartialEq)]
enum Over {
    Nothing,
    Inbox,
    Updates,
    /// a page of Settings without a flag of its own, and the list of them in a narrow window
    Set(&'static str),
    List,
    Model(String, String),
    Setup,
    Own,
    /// (which one was changed there; empty: a new one)
    Service(String),
    Bring,
    Max,
    Notes(usize),
    Timed,
    Hooks,
    Connect,
    Plugins,
    Weaves,
    Screen,
    Research,
    Nodes,
    /// a weave of a chat without a project: the chat, and which one
    Weave(String, String),
}
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spot {
    over: Over,
    cur: Option<String>,
    tab: Option<Tab>,
}
#[derive(Default, Clone)]
pub(super) struct WayUi {
    at: Option<Spot>,
    back: Vec<Spot>,
    ahead: Vec<Spot>,
}
/// as many places as anybody goes back
const MOST: usize = 60;

impl WayUi {
    /// the place changed: what was there before is where Back leads
    fn moved(&mut self, now: Spot) {
        if self.at.as_ref() == Some(&now) {
            return;
        }
        if let Some(was) = self.at.replace(now) {
            self.back.push(was);
            if self.back.len() > MOST {
                self.back.remove(0);
            }
            self.ahead.clear();
        }
    }
    /// the next place that is still there; those that are gone are dropped on the way
    fn next(&mut self, back: bool, there: impl Fn(&Spot) -> bool) -> Option<Spot> {
        let here = self.at.clone();
        let from = if back { &mut self.back } else { &mut self.ahead };
        while let Some(s) = from.pop() {
            if Some(&s) != here.as_ref() && there(&s) {
                let to = if back { &mut self.ahead } else { &mut self.back };
                to.extend(here);
                return Some(s);
            }
        }
        None
    }
}

impl App {
    fn way_here(&self) -> Spot {
        let over = if self.set_listed() {
            Over::List
        } else if self.desk.inbox {
            Over::Inbox
        } else if self.pj.upd.open {
            // (in the order in which main_area looks)
            if self.screen.open {
                Over::Screen
            } else if self.weaves.open {
                Over::Weaves
            } else if self.plug.open {
                Over::Plugins
            } else if self.connect.open {
                Over::Connect
            } else if self.hooks.open {
                Over::Hooks
            } else if self.timed.open {
                Over::Timed
            } else if self.notes.open {
                Over::Notes(self.notes.tab)
            } else if self.max.open {
                Over::Max
            } else if self.pj.bring.open {
                Over::Bring
            } else if self.pj.own.open {
                Over::Own
            } else if self.pj.svc.open {
                Over::Service(self.pj.svc.id.clone())
            } else if self.pj.setup.open {
                Over::Setup
            } else {
                match (&self.set.model, self.set.page) {
                    (Some((k, n)), _) => Over::Model(k.clone(), n.clone()),
                    (None, Some(p)) => Over::Set(p),
                    (None, None) => Over::Updates,
                }
            }
        } else if self.pj.res.open {
            Over::Research
        } else if self.pj.nodes.open {
            Over::Nodes
        } else if let (Some(s), Some(id)) = (&self.pj.pages.chat, &self.pj.pages.sel) {
            Over::Weave(s.clone(), id.clone())
        } else {
            Over::Nothing
        };
        Spot { over, cur: self.cur.clone(), tab: self.cur_proj().map(|_| self.pj.tab) }
    }
    /// is it still there?
    fn way_there(&self, s: &Spot) -> bool {
        if let Over::Weave(sid, id) = &s.over
            && self.be.chat_page(sid, id, "").is_none()
        {
            return false;
        }
        s.cur.as_deref().is_none_or(|id| self.proj(id).is_some() || self.find_sub(id).is_some() || self.chains.contains_key(id) || self.sessions.iter().any(|r| str_of(r, "id") == id))
    }
    /// what a button says about it
    fn way_name(&self, s: &Spot) -> String {
        let page = match &s.over {
            Over::Nothing => "",
            Over::Inbox => "For you",
            Over::Set(p) => crate::options::page_name(p),
            Over::List => "Settings",
            Over::Model(_, n) => n,
            Over::Updates => "Updates and help",
            Over::Setup => "What suits this PC?",
            Over::Own => "Add a model",
            Over::Service(_) => "Paid service",
            Over::Bring => "Bring chats over",
            Over::Max => "Max mode",
            Over::Notes(1) => "Notes on models",
            Over::Notes(2) => "Skills",
            Over::Notes(_) => "About you",
            Over::Timed => "Schedules",
            Over::Hooks => "Hooks",
            Over::Connect => "Connectors",
            Over::Plugins => "Plugins",
            Over::Weaves => "Weaves",
            Over::Screen => "Websites and programs",
            Over::Research => "Research",
            Over::Nodes => "Phone and PCs",
            Over::Weave(..) => "the weave",
        };
        if !page.is_empty() {
            return page.into();
        }
        let Some(id) = s.cur.as_deref() else { return "the start page".into() };
        if let Some(p) = self.proj(id) {
            let t = s.tab.map(super::homeui::tab_name).unwrap_or_default();
            return if t.is_empty() || s.tab == Some(Tab::Home) { str_of(p, "name").into() } else { format!("{} of {}", t, str_of(p, "name")) };
        }
        if let Some((_, r)) = self.find_sub(id) {
            return format!("the {}'s chat", str_of(&r, "role"));
        }
        let t = self.sessions.iter().find(|r| str_of(r, "id") == id).map(|r| str_of(r, "title")).filter(|t| !t.is_empty()).unwrap_or("the chat before");
        if t.chars().count() > 40 { t.chars().take(39).chain(['…']).collect() } else { t.into() }
    }
    /// once a frame, in each half of the window
    pub(super) fn way_tick(&mut self) {
        let now = self.way_here();
        self.way.moved(now);
    }
    pub(super) fn way_go(&mut self, back: bool) {
        let mut w = std::mem::take(&mut self.way);
        let to = w.next(back, |s| self.way_there(s));
        self.way = w;
        let Some(s) = to else { return };
        match s.cur.clone() {
            Some(id) => {
                self.select(&id);
                if let (Some(t), Some(pid)) = (s.tab, self.cur_proj()) {
                    self.open_tab(&pid, t);
                }
            }
            None => self.start_page(),
        }
        match s.over {
            Over::Nothing => {}
            Over::Inbox => self.desk.inbox = true,
            Over::Set(p) => self.set_open(p),
            Over::List => self.set_gear(),
            Over::Model(k, n) => {
                self.set_open("models");
                self.set.model = Some((k, n));
            }
            Over::Updates => self.updates_open(),
            Over::Setup => self.setup_open(),
            Over::Own => self.own_open(),
            Over::Service(id) => self.svc_open(&id),
            Over::Bring => self.bring_open(),
            Over::Max => self.max_open(),
            Over::Notes(t) => self.notes_open(t),
            Over::Timed => self.timed_open(),
            Over::Hooks => self.hooks_open(),
            Over::Connect => self.connect_open(),
            Over::Plugins => self.plug_open(),
            Over::Weaves => self.weaves_open(),
            Over::Screen => self.screen_open(),
            Over::Research => self.research_open(),
            Over::Nodes => self.nodes_open(),
            Over::Weave(sid, id) => {
                self.page_show(&id);
                self.pj.pages.chat = Some(sid);
            }
        }
        // (where it stands now is no new step)
        self.way.at = Some(self.way_here());
    }
    /// where it leads, in words (None: nowhere)
    pub(super) fn way_tip(&self, back: bool) -> Option<String> {
        let l = if back { &self.way.back } else { &self.way.ahead };
        let s = l.iter().rev().find(|s| Some(*s) != self.way.at.as_ref() && self.way_there(s))?;
        Some(if back { format!("Back to {} (Alt+Left)", self.way_name(s)) } else { format!("Forward to {} (Alt+Right)", self.way_name(s)) })
    }
    /// the two arrows at the left of the bar. Forward is there only after Back
    pub(super) fn way_buttons(&mut self, ui: &mut Ui) {
        let (back, ahead) = (self.way_tip(true), self.way_tip(false));
        let b = icon_button(ui, back.is_some(), ic::LEFT, false, back.as_deref().unwrap_or("Back: there is nothing to go back to yet"));
        probe("way:back", &b);
        let mut go = b.clicked().then_some(true);
        if let Some(t) = ahead {
            let b = icon_button(ui, true, ic::RIGHT, false, &t);
            probe("way:ahead", &b);
            if b.clicked() {
                go = Some(false);
            }
        }
        if let Some(back) = go {
            self.way_go(back);
        }
    }
    /// Alt+Left and Alt+Right, and the two buttons at the side of a mouse
    pub(super) fn way_keys(&mut self, ctx: &egui::Context) {
        let (back, ahead) = ctx.input_mut(|i| {
            let key = |i: &mut egui::InputState, k| i.consume_key(egui::Modifiers::ALT, k);
            (key(i, egui::Key::ArrowLeft) || i.pointer.button_pressed(egui::PointerButton::Extra1), key(i, egui::Key::ArrowRight) || i.pointer.button_pressed(egui::PointerButton::Extra2))
        });
        if back || ahead {
            self.way_go(back);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(cur: &str, tab: Option<Tab>) -> Spot {
        Spot { over: Over::Nothing, cur: Some(cur.into()), tab }
    }
    /// a weave of a chat lies over the chat: Back closes it like any other page, and leads to it again
    #[test]
    fn back_leads_out_of_a_weave_and_into_it_again() {
        let mut t = super::super::boxtest::start();
        t.chats(&["c1"]);
        let cwd = t.base.to_string_lossy().into_owned();
        t.app.be.page_of_chat("c1", &cwd, &json!({"title": "Plan", "content": "# Words"})).unwrap();
        let id = str_of(&t.app.be.chat_page("c1", "", "Plan").unwrap(), "id").to_string();
        t.app.select("c1");
        t.draw(vec![]);
        t.app.page_show(&id);
        t.app.pj.pages.chat = Some("c1".into());
        t.draw(vec![]);
        t.app.set_open("models");
        t.draw(vec![]);
        t.app.way_go(true);
        t.draw(vec![]);
        assert!(!t.app.pj.upd.open && t.app.pj.pages.chat.as_deref() == Some("c1") && t.app.pj.pages.sel.as_deref() == Some(id.as_str()));
        t.app.way_go(true);
        t.draw(vec![]);
        assert!(t.app.pj.pages.chat.is_none() && t.app.cur.as_deref() == Some("c1"));
        t.app.way_go(true);
        assert_eq!(t.app.cur, None);
    }
    #[test]
    fn back_leads_through_the_places_and_forward_again() {
        let mut w = WayUi::default();
        let (home, line, chat) = (at("p1", Some(Tab::Home)), at("p1", Some(Tab::Timeline)), at("sub-1", None));
        for s in [&home, &home, &line, &chat, &chat] {
            w.moved(s.clone());
        }
        assert_eq!(w.back, vec![home.clone(), line.clone()]);
        let go = |w: &mut WayUi, back: bool| {
            let s = w.next(back, |_| true);
            if s.is_some() {
                w.at = s.clone();
            }
            s
        };
        assert_eq!(go(&mut w, true), Some(line.clone()));
        // (the frame after it is no new step)
        w.moved(line.clone());
        assert_eq!((go(&mut w, true), go(&mut w, true)), (Some(home.clone()), None));
        assert_eq!((go(&mut w, false), go(&mut w, false), go(&mut w, false)), (Some(line.clone()), Some(chat.clone()), None));
        // a new way from the middle ends the old one ahead
        assert_eq!(go(&mut w, true), Some(line));
        w.moved(at("c2", None));
        assert!(w.ahead.is_empty() && w.back.len() == 2);
    }
    #[test]
    fn a_place_that_is_gone_is_passed_by() {
        let mut w = WayUi::default();
        for c in ["a", "gone", "b"] {
            w.moved(at(c, None));
        }
        assert_eq!(w.next(true, |s| s.cur.as_deref() != Some("gone")), Some(at("a", None)));
        assert_eq!((w.back.len(), w.ahead.clone()), (0, vec![at("b", None)]));
        let mut w = WayUi::default();
        for i in 0..200 {
            w.moved(at(&i.to_string(), None));
        }
        assert_eq!(w.back.len(), MOST);
        // with nothing left that is there, one stays where one is
        assert!(w.next(true, |_| false).is_none() && w.at == Some(at("199", None)) && w.ahead.is_empty());
    }
}
