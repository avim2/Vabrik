// Steps carried out one after the other, each one looked after: the window it means, the thing it means, whether it may, and what came of
// it. The first one that does not work ends the row, and the model sees the window as it is then.
use super::desk::{self, Open};
use super::hand::{self, Front};
use super::see::{Eye, Look, Thing};
use super::shut::{self, Last, Win};
use super::steps::{At, How, Step};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

/// what the assistant asks of the one who holds it: the person at the PC, their cards and their settings
pub trait Owner {
    /// waits while the person uses mouse or keyboard. Err: they stopped it
    fn rest(&self) -> Result<(), String>;
    /// may it work in this program?
    fn program(&self, w: &Win) -> Result<(), String>;
    /// a step that sends, buys or deletes, or one nobody can tell
    fn last(&self, why: Last, step: &str, w: &Win) -> Result<(), String>;
    /// may the model read what stands in this window? (a folder that stays on this PC)
    fn sees(&self, w: &Win, words: &str) -> Result<(), String>;
    /// a program, file or page by the words of a step
    fn open(&self, what: &str) -> Result<(), String>;
    /// name and password that the person saved for this program
    fn sign_in(&self, w: &Win) -> Result<(String, String), String>;
    /// for the bar at the top
    fn now(&self, step: &str, w: &Win);
}

pub struct Hands {
    pub eye: Eye,
    pub admin: bool,
    /// tests: the windows belong to this very program
    pub own: bool,
    /// the window it works in
    pub at: Option<isize>,
    /// what the model was told last: its numbers are the ones a step may use
    told: Option<Look>,
    /// the box it pressed or wrote in last, and its window: "type" goes on there
    cur: Option<(isize, Thing)>,
}
/// so many lines of a window at once; the rest is found by `find`
const LINES: usize = 110;
const LONGEST: Duration = Duration::from_secs(180);

/// the same words on the card and at the step itself, so that a yes to the one is a yes to the other
fn pressed(s: &Step, t: &Thing) -> String {
    if t.name.trim().is_empty() { format!("{} (the program gives it no name)", s.said()) } else { format!("Press \"{}\"", t.name) }
}
/// what a thing's own name says; a word off a picture may have a wrong letter in it
fn last(t: &Thing) -> Option<Last> {
    shut::last(&t.name).or_else(|| if t.spot { shut::last(&super::words::plain(&t.name)) } else { None })
}
impl Hands {
    pub fn new(admin: bool) -> Result<Hands, String> {
        Ok(Hands { eye: Eye::new()?, admin, own: false, at: None, told: None, cur: None })
    }
    fn closed(&self, w: &Win) -> Option<&'static str> {
        shut::closed(&Win { own: w.own && !self.own, ..w.clone() }, self.admin)
    }
    /// a step in words for the person: a number says nothing to them, so the thing's own name stands there
    pub fn said(&self, s: &Step) -> String {
        let of = |at: &At| self.told.as_ref().filter(|_| at.n.is_some()).and_then(|l| l.which(at).ok()).map(|t| At { n: None, name: t.name.clone(), kind: t.kind.into() });
        let mut s = s.clone();
        match &mut s {
            Step::Press { at, .. } | Step::Tick { at, .. } | Step::Write { at: Some(at), .. } | Step::Pick { at: Some(at), .. } | Step::Scroll { at: Some(at), .. } => *at = self.meant(at),
            _ => {}
        }
        match &mut s {
            Step::Press { at, how } => {
                let named = self.told.as_ref().and_then(|l| l.which(at).ok());
                if let (Some(t), How::Once) = (named, *how) {
                    return pressed(&Step::Press { at: at.clone(), how: *how }, t);
                }
                if let Some(x) = of(at) {
                    *at = x;
                }
            }
            Step::Tick { at, .. } => *at = of(at).unwrap_or(at.clone()),
            Step::Write { at: Some(at), .. } | Step::Pick { at: Some(at), .. } | Step::Scroll { at: Some(at), .. } => *at = of(at).unwrap_or(at.clone()),
            _ => {}
        }
        s.said()
    }
    /// the window as it is now, if the assistant may work in it
    fn window(&mut self, o: &dyn Owner) -> Result<Open, String> {
        let w = match self.at.and_then(desk::of) {
            Some(w) => w,
            // (never in whatever happens to be in front: a step or the model names the window first)
            None => {
                self.at = None;
                let l: Vec<String> = desk::all().iter().filter(|w| self.closed(&w.win).is_none()).take(12).map(|w| format!("\"{}\"", w.win.title)).collect();
                return Err(if l.is_empty() { "No window is open. Use open with a program or a file.".into() } else { format!("Say the window first: go \"...\", or open a program or a file. Open now: {}", l.join(", ")) });
            }
        };
        self.may(o, &w)?;
        self.at = Some(w.hwnd);
        Ok(w)
    }
    fn may(&self, o: &dyn Owner, w: &Open) -> Result<(), String> {
        if let Some(why) = self.closed(&w.win) {
            return Err(format!("\"{}\": {}", w.win.title, why));
        }
        o.program(&w.win)
    }
    /// all steps, in words: what each did, and the window at the end
    pub fn run(&mut self, o: &dyn Owner, steps: &[Step]) -> (String, bool) {
        let t = Instant::now();
        let (mut said, mut well) = (vec![], true);
        for (i, s) in steps.iter().enumerate() {
            let r = if t.elapsed() > LONGEST { Err("This took more than three minutes. Look at the window and go on from there.".into()) } else { o.rest().and_then(|_| self.one(o, s)) };
            match r {
                Ok(what) => said.push(format!("{}. {}: {}", i + 1, s.said(), what)),
                Err(e) => {
                    said.push(format!("{}. {}: NOT DONE. {}", i + 1, s.said(), e));
                    if i + 1 < steps.len() {
                        said.push(if steps.len() - i == 2 { "The step after it was not tried.".into() } else { format!("The {} steps after it were not tried.", steps.len() - i - 1) });
                    }
                    well = false;
                    break;
                }
            }
        }
        let now = self.look(o, "").unwrap_or_else(|e| e);
        (format!("{}\n\n{}", said.join("\n"), now), well)
    }
    /// the window in words, with numbers that hold until the next look
    pub fn look(&mut self, o: &dyn Owner, find: &str) -> Result<String, String> {
        let w = self.window(o)?;
        let mut l = self.eye.whole(w.hwnd)?;
        // (nothing with such a name: it may stand there as a picture)
        if !find.trim().is_empty() && l.none(find) {
            let _ = self.eye.words(&mut l);
        }
        let all = l.said(find, usize::MAX);
        o.sees(&w.win, &all)?;
        let text = l.said(find, LINES);
        self.told = Some(l);
        Ok(text)
    }
    pub fn go(&mut self, o: &dyn Owner, name: &str) -> Result<(), String> {
        let l = desk::all();
        let w = desk::named(&l, name)?;
        self.may(o, w)?;
        self.at = Some(w.hwnd);
        Ok(())
    }
    /// the thing a step means, as it is now
    /// `in "3"`: the number 3, unless something here is really called that
    fn meant(&self, at: &At) -> At {
        let n = at.name.parse::<u32>().ok().filter(|_| at.n.is_none() && !self.told.as_ref().is_some_and(|l| l.things.iter().any(|t| t.name == at.name)));
        if n.is_some() { At { n, ..Default::default() } } else { at.clone() }
    }
    fn thing(&mut self, w: &Open, at: &At) -> Result<Thing, String> {
        let at = &self.meant(at);
        if at.n.is_some() {
            let told = self.told.as_ref().ok_or("Look at the window first: numbers come from the last look.")?;
            if told.hwnd != w.hwnd {
                return Err(format!("The number {} belongs to \"{}\", and now \"{}\" is open.", at.said(), told.title, w.win.title));
            }
            let was = told.which(at)?;
            let is = self.eye.again(was).ok_or_else(|| format!("{} is not there any more.", was.said()))?;
            if is.name != was.name || is.kind != was.kind {
                return Err(format!("{} is something else by now: {}.", was.said(), is.said()));
            }
            return Ok(is);
        }
        // (a window that is still being drawn gets a moment)
        let t = Instant::now();
        loop {
            match self.eye.look(w.hwnd)?.which(at) {
                Ok(x) => return Ok(x.clone()),
                Err(e) if e.contains("things fit") => return Err(e),
                Err(e) if t.elapsed() > Duration::from_millis(1500) => {
                    let mut l = self.eye.look(w.hwnd)?;
                    let _ = self.eye.words(&mut l);
                    return l.which(at).cloned().map_err(|_| e);
                }
                Err(_) => std::thread::sleep(Duration::from_millis(150)),
            }
        }
    }
    fn one(&mut self, o: &dyn Owner, s: &Step) -> Result<String, String> {
        if let Step::Wait(n) = s {
            if let Some(w) = self.at.and_then(desk::of) {
                o.now(&s.said(), &w.win);
            }
            for _ in 0..n * 10 {
                std::thread::sleep(Duration::from_millis(100));
                o.rest()?;
            }
            return Ok("done".into());
        }
        let before = desk::all();
        if let Step::Open(what) = s {
            if let Err(e) = o.open(what) {
                // (a window that is there already, by its name)
                if what.contains(['\\', '/']) || desk::named(&before, what).is_err() {
                    return Err(e);
                }
                self.go(o, what)?;
                return Ok(format!("it is open already: \"{}\"", self.window(o)?.win.title));
            }
            return self.opened(o, &before);
        }
        if let Step::Go(name) = s {
            self.go(o, name)?;
            let w = self.window(o)?.win;
            o.now(&s.said(), &w);
            return Ok(format!("in \"{}\"", w.title));
        }
        let w = self.window(o)?;
        if unsafe { windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow(windows::Win32::Foundation::HWND(w.hwnd as *mut _)).as_bool() } {
            return Err(format!("\"{}\" does not answer at the moment.", w.win.title));
        }
        o.now(&s.said(), &w.win);
        let rest = || o.rest();
        let f = Front { hwnd: w.hwnd, rest: &rest };
        // (the same box still, whatever stands in it by now)
        let cur = self.cur.clone().filter(|c| c.0 == w.hwnd).and_then(|c| self.eye.again(&c.1)).filter(|t| t.kind == "box");
        if !matches!(s, Step::WaitFor(_) | Step::Scroll { .. }) {
            self.cur = None;
        }
        let done: String = match s {
            Step::Press { at, how } => {
                let t = self.thing(&w, at)?;
                if !t.enabled {
                    return Err(hand::grey(&t));
                }
                // (a press into a box puts the cursor there: no mouse is needed for that)
                if *how == How::Once && t.kind == "box" && !t.password {
                    hand::into(&t, false, &f);
                    self.cur = Some((w.hwnd, t));
                    return Ok("the cursor is in it".into());
                }
                if *how != How::Right {
                    self.asked(o, &w, &t, s)?;
                }
                hand::press(&t, *how, &f)?.into()
            }
            Step::Tick { at, on } => {
                let t = self.thing(&w, at)?;
                hand::tick(&t, *on)?;
                if *on { "it is ticked".into() } else { "it is not ticked".into() }
            }
            Step::Write { text, at: Some(at), add } => {
                let t = self.thing(&w, at)?;
                hand::write(&t, text, *add, self.sends(&w)?, &f)?;
                self.cur = Some((w.hwnd, t));
                "it stands there".into()
            }
            Step::Write { text, at: None, add } if cur.is_some() || !*add => {
                let t = cur.ok_or("Say where: write \"text\" in 13. To write where the cursor is, use type.")?;
                hand::write(&t, text, *add, self.sends(&w)?, &f)?;
                self.cur = Some((w.hwnd, t));
                "it stands there".into()
            }
            Step::Write { text, at: None, .. } => {
                if self.eye.focus().is_some_and(|t| t.password) {
                    return Err("The cursor is in a box for a password. Use the step `sign in`.".into());
                }
                hand::write_keys(text, self.sends(&w)?, &f)?;
                "typed".into()
            }
            Step::Pick { what, at } => {
                let t = match at {
                    Some(a) => self.thing(&w, a)?,
                    // (the only list there is)
                    None => {
                        let l = self.eye.look(w.hwnd)?;
                        let mut m = l.things.iter().filter(|t| t.kind == "list");
                        match (m.next(), m.next()) {
                            (Some(t), None) => t.clone(),
                            (None, _) => return Err("There is no list here.".into()),
                            _ => return Err("There is more than one list here. Say in which.".into()),
                        }
                    }
                };
                hand::pick(&self.eye, &t, what)?;
                "chosen".into()
            }
            Step::Keys(l) => {
                // (a text can be written without the cursor going there: the keys belong to that box)
                if let Some(t) = &cur {
                    hand::into(t, true, &f);
                }
                for c in l {
                    self.asked_keys(o, &w, c, s)?;
                }
                hand::keys(l, &f)?;
                "pressed".into()
            }
            Step::Scroll { down, n, at } => {
                let t = match at {
                    Some(a) => self.thing(&w, a)?.el,
                    None => self.eye.scrolls(w.hwnd)?,
                };
                hand::scroll(&t, *down, *n)?;
                "done".into()
            }
            Step::WaitFor(text) => return self.wait_for(o, &before, text),
            Step::Close => {
                self.eye.close(w.hwnd)?;
                "asked to close".into()
            }
            Step::SignIn => {
                let (name, pass) = o.sign_in(&w.win)?;
                self.sign_in(&w, &name, &pass, &f)?;
                "the name and the password stand there".into()
            }
            Step::Open(_) | Step::Go(_) | Step::Wait(_) => unreachable!(),
        };
        let more = self.settle(o, &before, &w)?;
        Ok(format!("{}{}", done, more))
    }
    /// what sends, buys or deletes goes to the person first
    fn asked(&self, o: &dyn Owner, w: &Open, t: &Thing, s: &Step) -> Result<(), String> {
        let why = last(t).or_else(|| {
            if t.name.trim().is_empty() && matches!(t.kind, "button" | "picture" | "menu" | "link") {
                return Some(Last::Unknown);
            }
            // ("Yes" says nothing by itself: what it answers does)
            let l = self.eye.whole(w.hwnd).ok()?;
            shut::answer(&t.name, l.things.iter().filter(|x| matches!(x.kind, "text" | "word")).map(|x| x.name.as_str()).chain([l.title.as_str()]))
        });
        match why {
            Some(l) => o.last(l, &pressed(s, t), &w.win),
            None => Ok(()),
        }
    }
    fn asked_keys(&self, o: &dyn Owner, w: &Open, c: &super::steps::Chord, s: &Step) -> Result<(), String> {
        let mut why = shut::last_keys(&c.key, c.ctrl, c.shift);
        if why.is_none() && matches!(c.key.as_str(), "enter" | "space") {
            // (the key presses what the cursor is on, or the button a window is there for)
            let on = self.eye.focus();
            let l = self.eye.whole(w.hwnd)?;
            let send = || l.things.iter().filter(|t| t.enabled && matches!(t.kind, "button" | "word")).find_map(|t| last(t).or(shut::agrees(&t.name).then_some(Last::Agrees)));
            why = match &on {
                Some(t) if t.n == 0 && matches!(t.kind, "button" | "link" | "menu") => last(t).or(shut::answer(&t.name, l.things.iter().filter(|x| matches!(x.kind, "text" | "word")).map(|x| x.name.as_str()))),
                _ if c.key == "enter" => send(),
                _ => None,
            };
        }
        match why {
            Some(l) => o.last(l, &s.said(), &w.win),
            None => Ok(()),
        }
    }
    /// a window with a button that sends: a new line there must not send what stands there so far
    fn sends(&self, w: &Open) -> Result<bool, String> {
        Ok(self.eye.whole(w.hwnd)?.things.iter().any(|t| matches!(t.kind, "button" | "word") && last(t) == Some(Last::Sends)))
    }
    fn sign_in(&self, w: &Open, name: &str, pass: &str, f: &Front) -> Result<(), String> {
        let l = self.eye.look(w.hwnd)?;
        let p = l.things.iter().position(|t| t.password && t.enabled);
        // (the box for the name is the last one before that of the password; some ask for the name alone at first)
        let b = l.things[..p.unwrap_or(l.things.len())].iter().rev().find(|t| t.kind == "box" && t.enabled && !t.password);
        if p.is_none() && b.is_none() {
            return Err("There is no box for a name or a password here.".into());
        }
        if let Some(b) = b.filter(|b| b.value != name && !name.is_empty()) {
            hand::write(b, name, false, true, f)?;
        }
        match p {
            Some(p) => hand::write_secret(&l.things[p], pass, f),
            None => Err("The name stands there. This window has no box for the password yet: press what leads on, then use `sign in` again.".into()),
        }
    }
    /// a window that comes up after `open`
    fn opened(&mut self, o: &dyn Owner, before: &[Open]) -> Result<String, String> {
        let front = |l: &[Open]| l.first().map(|w| (w.hwnd, w.win.title.clone()));
        let was = front(before);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(25) {
            std::thread::sleep(Duration::from_millis(150));
            o.rest()?;
            let l = desk::all();
            let new = l.iter().find(|w| !before.iter().any(|b| b.hwnd == w.hwnd) && !w.small);
            // (a program with one window only shows the file in it, or comes to the front)
            let new = new.or_else(|| l.first().filter(|w| t.elapsed() > Duration::from_millis(1200) && Some((w.hwnd, w.win.title.clone())) != was));
            if let Some(w) = new.cloned() {
                self.may(o, &w)?;
                self.at = Some(w.hwnd);
                self.still(o, Duration::from_secs(8))?;
                // (a picture at the start of a program goes by itself: then the window behind it counts)
                if desk::of(w.hwnd).is_none() {
                    self.at = None;
                    continue;
                }
                return Ok(format!("\"{}\" is open", desk::of(w.hwnd).map(|w| w.win.title).unwrap_or_default()));
            }
        }
        // (it may be open and in front already)
        match desk::all().first() {
            Some(w) if self.may(o, w).is_ok() => {
                self.at = Some(w.hwnd);
                Ok(format!("no new window came up; in front is \"{}\"", w.win.title))
            }
            _ => Err("No window came up in 25 seconds.".into()),
        }
    }
    /// after a step: did a window open, did this one go, and does it stand still again?
    fn settle(&mut self, o: &dyn Owner, before: &[Open], w: &Open) -> Result<String, String> {
        std::thread::sleep(Duration::from_millis(60));
        let mut said = String::new();
        let t = Instant::now();
        loop {
            let l = desk::all();
            let new = l.iter().find(|x| !before.iter().any(|b| b.hwnd == x.hwnd) && !x.small && (x.pid == w.pid || l.first().is_some_and(|f| f.hwnd == x.hwnd)));
            if let Some(n) = new {
                said = format!("; the window \"{}\" opened", n.win.title);
                self.at = Some(n.hwnd);
                break;
            }
            match desk::of(w.hwnd) {
                Some(now) if now.win.title != w.win.title => {
                    said = format!("; the window is called \"{}\" now", now.win.title);
                    break;
                }
                Some(_) => {}
                None => {
                    // back to the one it belonged to
                    let back = l.iter().find(|x| x.pid == w.pid).or(l.first());
                    self.at = back.map(|x| x.hwnd);
                    said = "; the window is closed".into();
                    if let Some(b) = back {
                        said += &format!(", now in \"{}\"", b.win.title);
                    }
                    break;
                }
            }
            if t.elapsed() > Duration::from_millis(350) {
                break;
            }
            std::thread::sleep(Duration::from_millis(70));
        }
        self.still(o, Duration::from_secs(3))?;
        Ok(said)
    }
    /// until nothing in it changes any more
    fn still(&self, o: &dyn Owner, most: Duration) -> Result<(), String> {
        let Some(h) = self.at else { return Ok(()) };
        let mark = || {
            let mut s = std::collections::hash_map::DefaultHasher::new();
            if let Ok(l) = self.eye.look(h) {
                l.title.hash(&mut s);
                for t in l.things.iter().filter(|t| t.n > 0) {
                    (t.kind, &t.name, &t.value, t.on, t.open, t.enabled).hash(&mut s);
                }
            }
            s.finish()
        };
        let (t, mut was) = (Instant::now(), mark());
        if self.eye.look(h).is_ok_and(|l| l.blind()) {
            // (it does not tell when it is done)
            std::thread::sleep(Duration::from_millis(350));
        }
        while t.elapsed() < most {
            std::thread::sleep(Duration::from_millis(90));
            o.rest()?;
            let is = mark();
            if is == was {
                break;
            }
            was = is;
        }
        Ok(())
    }
    fn wait_for(&mut self, o: &dyn Owner, before: &[Open], text: &str) -> Result<String, String> {
        let low = text.to_lowercase();
        let t = Instant::now();
        let mut read = Instant::now();
        loop {
            o.rest()?;
            let w = self.window(o)?;
            // (it may come in a window of its own)
            for x in desk::all().iter().filter(|x| x.hwnd == w.hwnd || x.pid == w.pid || !before.iter().any(|b| b.hwnd == x.hwnd)) {
                if self.closed(&x.win).is_some() {
                    continue;
                }
                let there = x.win.title.to_lowercase().contains(&low) || self.eye.look(x.hwnd).is_ok_and(|l| l.things.iter().any(|t| t.name.to_lowercase().contains(&low) || t.value.to_lowercase().contains(&low)));
                // (off the picture only now and then: that is work)
                let there = there || x.hwnd == w.hwnd && read.elapsed() > Duration::from_millis(900) && {
                    let l = self.eye.whole(x.hwnd);
                    read = Instant::now();
                    l.is_ok_and(|l| !l.none(&low))
                };
                if there {
                    self.may(o, x)?;
                    self.at = Some(x.hwnd);
                    return Ok(format!("it is there, in \"{}\"", x.win.title));
                }
            }
            if t.elapsed() > Duration::from_secs(30) {
                return Err(format!("\"{}\" did not come up in 30 seconds.", text));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}
