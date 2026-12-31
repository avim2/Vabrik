// Text fields that Android's keyboard can work with. The app draws its own text fields (egui); a keyboard only offers suggestions,
// corrections, swiping and dictation to a text field of Android's. So one such field stands behind the drawn ones, never seen
// (ime.rs), and has the same text as the drawn field that is being written in. This file keeps the two alike:
//
//   - what is typed, corrected, pasted or spoken there comes here as the whole text with its selection (`Heard`), and is put
//     into the drawn field before that is drawn;
//   - what changes here (a tap moves the cursor, Send clears the box, a key of a real keyboard) goes there (`Order`).
//
// Each order has a number, and the field says with everything it tells which order it has carried out last. What it says about an
// older one is not used: it was typed before the field knew. Such typing is not lost: an order names the text it was made from, and
// when the field has gone on since, it puts the two changes together (`merge`). So nothing is lost or doubled, however fast.
use eframe::egui::{self, text::CCursor, text::CCursorRange, text_edit::TextEditState, Id, Response, Sense, Ui};
use std::sync::{Arc, Mutex, MutexGuard};

/// what is written in a field: decides which keyboard comes, and whether it suggests and corrects
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// several lines of ordinary writing: sentences begin with a capital, suggestions, corrections; Enter makes a new line
    Message,
    /// one line of ordinary writing (a name, a title); the keyboard's Done arrives as the Enter key
    Line,
    /// one line that is looked for: suggestions, no capitals; the keyboard has a Search key, which arrives as Enter
    Search,
    /// an address: no suggestions, no corrections, no capitals
    Address,
    /// a code: everything comes in capitals, no suggestions, and the keyboard is asked to learn nothing from it
    Code,
    /// a password or key: as Code, and the keyboard treats it as a password
    Secret,
}
impl Kind {
    /// the keyboard is asked to learn nothing from it
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn private(self) -> bool {
        matches!(self, Kind::Code | Kind::Secret)
    }
    pub fn lines(self) -> bool {
        self == Kind::Message
    }
}

/// a text with its selection, in characters: where it was begun and where the cursor is (the same place: nothing is selected)
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Line {
    pub text: String,
    pub from: usize,
    pub to: usize,
}
impl Line {
    #[cfg(test)]
    pub fn at_end(text: &str) -> Line {
        let n = text.chars().count();
        Line { text: text.to_string(), from: n, to: n }
    }
}

/// an order to the field behind
#[derive(Clone, PartialEq, Debug)]
pub enum Order {
    /// be this field, and get the keyboard
    Open { n: u64, kind: Kind, line: Line },
    /// `line` was made from `base`
    Set { n: u64, base: String, line: Line },
    /// the keyboard again, after the owner sent it away
    Show,
    /// the keyboard away; the field stays the one that is written in
    Hide,
    Close,
    /// the small shake that says a held finger was understood
    Buzz,
}
/// what the field behind says
#[derive(Clone, Default, Debug)]
pub struct Heard {
    /// the last order it has carried out
    pub n: u64,
    pub line: Line,
    /// how often the keyboard's own key (Done, Search) was pressed
    pub enters: u32,
}

/// what changed between two texts: from where to where in the first, and what stands there now
fn change<'a>(a: &[char], b: &'a [char]) -> (usize, usize, &'a [char]) {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    (head, a.len() - tail, &b[head..b.len() - tail])
}
/// both sides changed `base` at the same time: one text with both changes. Where they touch the same letters, the app's stands
pub fn merge(base: &str, app: &Line, field: &Line) -> Line {
    if app.text == base && field.text != base {
        return field.clone();
    }
    if field.text == base || field.text == app.text {
        return app.clone();
    }
    let c = |s: &str| s.chars().collect::<Vec<char>>();
    let (b, a, f) = (c(base), c(&app.text), c(&field.text));
    let (a0, a1, a_new) = change(&b, &a);
    let (f0, f1, f_new) = change(&b, &f);
    // where the field's change stands in the app's text
    let at = if f0 >= a1 {
        f0 - a1 + a0 + a_new.len()
    } else if f1 <= a0 {
        f0
    } else {
        return app.clone();
    };
    let mut out = a.clone();
    out.splice(at..at + (f1 - f0), f_new.iter().copied());
    let end = at + f_new.len();
    Line { text: out.into_iter().collect(), from: end, to: end }
}

/// the drawn field that has the keyboard, and what both sides are known to agree on
struct Open {
    id: Id,
    kind: Kind,
    n: u64,
    known: Line,
}
#[derive(Default)]
struct State {
    open: Option<Open>,
    /// orders are numbered through all fields
    n: u64,
    enters: u32,
    /// when something last came from the field behind (the cursor does not blink while the owner writes)
    wrote: f64,
    bar: Option<Bar>,
}
/// Cut, Copy, Paste and Select all, above a field whose text is held
#[derive(Clone)]
struct Bar {
    id: Id,
    /// what is chosen, in letters
    from: usize,
    to: usize,
    /// the finger is still down, and where it came down and the word there: moved on, it takes the words up to it
    down: bool,
    first: Option<(egui::Pos2, usize, usize)>,
    place: egui::Rect,
}
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Cut,
    Copy,
    Paste,
    All,
}
type Send_ = Box<dyn Fn(Order) + Send + Sync>;
/// the phone's clipboard
pub struct Clip {
    pub copy: Box<dyn Fn(&str) + Send + Sync>,
    pub paste: Box<dyn Fn() -> Option<String> + Send + Sync>,
}

#[derive(Default)]
pub struct Shared {
    pub heard: Mutex<Heard>,
    st: Mutex<State>,
    ctx: Mutex<Option<egui::Context>>,
}
impl Shared {
    /// (from any thread) something changed: draw
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn wake(&self) {
        if let Some(c) = &*lock(&self.ctx) {
            c.request_repaint();
        }
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// the text fields' other half. `send` carries the orders to Android's thread; there is none on a PC, where a drawn field is enough
#[derive(Clone, Default)]
pub struct Typing {
    pub shared: Arc<Shared>,
    send: Option<Arc<Send_>>,
    clip: Option<Arc<Clip>>,
}

impl Typing {
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn new(shared: Arc<Shared>, clip: Clip, send: impl Fn(Order) + Send + Sync + 'static) -> Typing {
        Typing { shared, send: Some(Arc::new(Box::new(send))), clip: Some(Arc::new(clip)) }
    }
    /// once, before the first text field: what stands around every frame
    pub fn attach(&self, ctx: &egui::Context) {
        *lock(&self.shared.ctx) = Some(ctx.clone());
        if self.send.is_some() {
            ctx.add_plugin(Around(self.clone(), false));
        }
    }
    fn send(&self, o: Order) {
        if let Some(s) = &self.send {
            s(o);
        }
    }
    /// show or hide the keyboard of the field that is written in
    pub fn keyboard(&self, show: bool) {
        if lock(&self.shared.st).open.is_some() {
            self.send(if show { Order::Show } else { Order::Hide });
        }
    }

    /// draw a text field (`draw` must give its TextEdit this `id`) and keep it and the keyboard's field alike
    pub fn field(&self, ui: &mut Ui, id: Id, text: &mut String, kind: Kind, draw: impl FnOnce(&mut Ui, &mut String) -> Response) -> Response {
        if self.send.is_none() {
            return draw(ui, text);
        }
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let mut news = false;
        if ctx.memory(|m| m.has_focus(id)) {
            let heard = lock(&self.shared.heard).clone();
            let mut st = lock(&self.shared.st);
            let next = st.n + 1;
            if let Some(o) = st.open.as_mut().filter(|o| o.id == id) {
                let from_app = *text != o.known.text;
                let from_field = heard.n == o.n && heard.line != o.known;
                let mut order = None;
                if from_app {
                    // the app wrote into it (Send cleared it, a chip was put in): the cursor goes behind what is new
                    let (a, b): (Vec<char>, Vec<char>) = (o.known.text.chars().collect(), text.chars().collect());
                    let (at, _, new) = change(&a, &b);
                    let mine = Line { text: text.clone(), from: at + new.len(), to: at + new.len() };
                    let base = if from_field { &heard.line.text } else { &o.known.text };
                    let line = if from_field { merge(&o.known.text, &mine, &heard.line) } else { mine };
                    order = Some((base.clone(), line));
                } else if from_field {
                    news = heard.line.text != o.known.text;
                    let mut line = heard.line.clone();
                    if !kind.lines() && line.text.contains(['\n', '\r']) {
                        // (pasted into a field of one line)
                        line.text = line.text.replace(['\n', '\r'], " ");
                        order = Some((heard.line.text.clone(), line.clone()));
                    }
                    o.known = line;
                }
                if let Some((base, line)) = order {
                    o.known = line.clone();
                    o.n = next;
                    st.n = next;
                    self.send(Order::Set { n: next, base, line });
                }
                if from_app || from_field {
                    let line = st.open.as_ref().map(|o| o.known.clone()).unwrap_or_default();
                    *text = line.text;
                    set_cursor(&ctx, id, line.from, line.to);
                    st.wrote = now;
                }
            }
            // a cursor that blinks while one writes looks as if letters were missing
            let still = 0.6 - (now - st.wrote);
            if still > 0.0 && st.wrote > 0.0 && ui.visuals().text_cursor.blink {
                ui.visuals_mut().text_cursor.blink = false;
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(still));
            }
        }
        let blink = ctx.style_of(ctx.theme()).visuals.text_cursor.blink;
        // (chosen text is drawn in the colour of its own ground: a lighter ground, or it cannot be read)
        let ground = ui.visuals().selection.bg_fill;
        ui.visuals_mut().selection.bg_fill = ground.gamma_multiply(0.5);
        // (a finger on the text belongs to `finger` below; egui would take the focus from a field it did not touch itself)
        let fingers = kind.lines() && ctx.input(|i| i.has_touch_screen());
        let mine = fingers && ctx.data(|d| d.get_temp::<egui::Rect>(id.with("finger"))).is_some_and(|x| ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| x.contains(p)));
        let leave = |to| ctx.options_mut(|o| std::mem::replace(&mut o.input_options.surrender_focus_on, to));
        let before = mine.then(|| leave(egui::SurrenderFocusOn::Never));
        let mut r = draw(ui, text);
        before.map(leave);
        ui.visuals_mut().selection.bg_fill = ground;
        let (mut hold, mut chosen) = (r.long_touched() || r.secondary_clicked(), r.double_clicked() || r.triple_clicked() || r.drag_stopped());
        if fingers {
            (r, hold, chosen) = self.finger(ui, id, text, r);
        }
        if ui.visuals().text_cursor.blink != blink {
            ui.visuals_mut().text_cursor.blink = blink;
        }
        if self.held(ui, id, text, kind, &r, (hold, chosen, news)) {
            r.mark_changed();
        }

        if ctx.memory(|m| m.has_focus(id)) {
            let (from, to) = cursor(&ctx, id, text);
            let mine = Line { text: text.clone(), from, to };
            let mut st = lock(&self.shared.st);
            let next = st.n + 1;
            match st.open.as_mut().filter(|o| o.id == id && o.kind == kind) {
                None => {
                    st.open = Some(Open { id, kind, n: next, known: mine.clone() });
                    st.n = next;
                    st.enters = lock(&self.shared.heard).enters;
                    self.send(Order::Open { n: next, kind, line: mine });
                }
                Some(o) => {
                    if mine != o.known {
                        let base = std::mem::replace(&mut o.known, mine.clone()).text;
                        o.n = next;
                        st.n = next;
                        self.send(Order::Set { n: next, base, line: mine });
                    }
                    // (the owner put the keyboard away and taps the text again)
                    if r.clicked() {
                        self.send(Order::Show);
                    }
                }
            }
        }
        if news {
            // what the drawn field does by itself for what is typed into it
            r.mark_changed();
            if let Some(c) = ctx.output(|o| o.ime.map(|i| i.cursor_rect)) {
                ui.scroll_to_rect(c, None);
            }
        }
        r
    }

    /// A finger on a field of several lines, as every Android field has it: drawn over the text it moves the list around it (a long
    /// message goes up and down), a tap puts the cursor there, two taps choose the word, three the paragraph. egui's own field chooses
    /// letters as soon as a finger moves on it, so a long message could not be gone back in. Gives how the field was touched, whether
    /// the finger was held, and whether something was chosen
    fn finger(&self, ui: &mut Ui, id: Id, text: &str, r: Response) -> (Response, bool, bool) {
        let ctx = ui.ctx().clone();
        let Some((letters, at)) = ctx.data(|d| d.get_temp::<Letters>(letters(id))) else {
            let (hold, chosen) = (r.long_touched() || r.secondary_clicked(), r.double_clicked() || r.triple_clicked() || r.drag_stopped());
            return (r, hold, chosen);
        };
        let over = ui.interact(r.rect, id.with("finger"), Sense::CLICK | Sense::DRAG);
        ctx.data_mut(|d| d.insert_temp(id.with("finger"), over.interact_rect));
        let moving = id.with("moves");
        if over.drag_started() {
            if let Some(list) = crate::flick::around(&ctx) {
                ctx.set_dragged_id(list);
                ctx.data_mut(|d| d.insert_temp(moving, true));
            }
        }
        let hold = over.long_touched() || over.secondary_clicked();
        let mut chosen = false;
        if ctx.input(|i| !i.pointer.any_down()) && ctx.data_mut(|d| d.remove_temp::<bool>(moving)).is_some() {
            // (what was chosen before the list moved can be used again)
            chosen = ctx.memory(|m| m.has_focus(id));
        }
        if let Some(p) = over.interact_pointer_pos().filter(|_| hold || over.clicked()) {
            let n = letters.cursor_from_pos(p - at).index.0;
            let (from, to) = match () {
                _ if over.triple_clicked() => paragraph(text, n),
                _ if over.double_clicked() => word(text, n),
                _ => (n, n),
            };
            // (a finger held on what is chosen already leaves it as it is)
            let (a, b) = cursor(&ctx, id, text);
            if !(hold && ctx.memory(|m| m.has_focus(id)) && (a.min(b)..a.max(b)).contains(&n)) {
                set_cursor(&ctx, id, from, to);
            }
            chosen |= from != to;
            ctx.memory_mut(|m| m.request_focus(id));
            if !hold {
                ui.scroll_to_rect(letters.pos_from_cursor(CCursor::new(n)).translate(at.to_vec2()), None);
            }
        }
        (r.union(over), hold, chosen)
    }

    /// A finger held on the text chooses the word below it and shows what can be done with it, as every Android field does; so do a
    /// double tap and, in a field of one line, a finger drawn over the text. `how`: held, chosen, typed. True: the text was changed
    fn held(&self, ui: &mut Ui, id: Id, text: &mut String, kind: Kind, r: &Response, how: (bool, bool, bool)) -> bool {
        let ctx = &ui.ctx().clone();
        let (hold, chosen, typed) = how;
        let seen = r.rect.intersect(ui.clip_rect());
        let mut bar = lock(&self.shared.st).bar.take_if(|b| b.id == id).filter(|_| !typed);
        let all = text.chars().count();
        let (from, to) = cursor(ctx, id, text);
        let down = ctx.input(|i| i.pointer.any_down());
        if hold {
            let (from, to) = if from == to && kind != Kind::Secret { word(text, to) } else { (from.min(to), from.max(to)) };
            let first = ctx.input(|i| i.pointer.interact_pos()).filter(|_| down).map(|p| (p, from, to));
            bar = Some(Bar { id, from, to, down, first, place: egui::Rect::NOTHING });
            self.send(Order::Buzz);
        } else if from != to && chosen {
            bar = bar.or(Some(Bar { id, from: from.min(to), to: from.max(to), down: false, first: None, place: egui::Rect::NOTHING }));
        }
        let Some(mut b) = bar else { return false };
        b.to = b.to.min(all);
        b.from = b.from.min(b.to);
        b.down &= down;
        let at = ctx.input(|i| i.pointer.interact_pos());
        let on_bar = at.is_some_and(|p| b.place.contains(p));
        // a press anywhere else is meant for something else
        if !b.down && !on_bar && b.place.is_positive() && ctx.input(|i| i.pointer.any_pressed()) {
            return false;
        }
        if !ctx.memory(|m| m.has_focus(id)) {
            // (a press on the bar takes the focus from the field)
            if !on_bar {
                return false;
            }
            ctx.memory_mut(|m| m.request_focus(id));
        }
        // the finger that is still down goes on: whole words, and the list goes with it
        if let (true, Some((p0, w0, w1)), Some(p), Some((letters, l))) = (b.down, b.first, at, ctx.data(|d| d.get_temp::<Letters>(letters(id)))) {
            if p0.distance(p) > 8.0 {
                b.first = Some((egui::Pos2::new(f32::INFINITY, 0.0), w0, w1));
                let n = letters.cursor_from_pos(p - l).index.0.min(all);
                let (a, z) = word(text, n);
                (b.from, b.to) = (w0.min(a), w1.max(z));
                if !seen.contains(p) {
                    ui.scroll_to_rect(letters.pos_from_cursor(CCursor::new(n)).translate(l.to_vec2()), None);
                    ctx.request_repaint();
                }
            }
        }
        // (otherwise it would choose anew from where it stands)
        set_cursor(ctx, id, b.from, b.to);
        let screen = ctx.content_rect();
        let line = ctx.output(|o| o.ime.map(|i| i.cursor_rect)).filter(|c| screen.intersects(*c) && seen.expand(4.0).intersects(*c)).unwrap_or(seen);
        let above = line.top() - screen.top() > 110.0;
        let pos = if above { egui::pos2(line.center().x, line.top() - 10.0) } else { egui::pos2(line.center().x, line.bottom() + 26.0) };
        let mut hit = None;
        let shown = egui::Area::new(id.with("held")).order(egui::Order::Tooltip).pivot(if above { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP }).fixed_pos(pos).constrain_to(screen.shrink(8.0)).fade_in(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(4).corner_radius(22).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding = egui::vec2(13.0, 10.0);
                    for (name, what) in offers(kind, b.to - b.from, all) {
                        if ui.add(egui::Button::new(name).frame_when_inactive(false).corner_radius(18).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                            hit = Some(what);
                        }
                    }
                })
            })
        });
        b.place = shown.response.rect;
        let Some(hit) = hit else {
            lock(&self.shared.st).bar = Some(b);
            return false;
        };
        ctx.request_repaint();
        let mut c: Vec<char> = text.chars().collect();
        let chosen: String = c[b.from..b.to].iter().collect();
        let new = match hit {
            Do::All => {
                set_cursor(ctx, id, 0, all);
                lock(&self.shared.st).bar = Some(Bar { from: 0, to: all, ..b });
                return false;
            }
            Do::Copy | Do::Cut => {
                if let Some(k) = &self.clip {
                    (k.copy)(&chosen);
                }
                if hit == Do::Copy {
                    set_cursor(ctx, id, b.to, b.to);
                    return false;
                }
                String::new()
            }
            Do::Paste => match self.clip.as_ref().and_then(|k| (k.paste)()) {
                Some(t) if kind.lines() => t,
                Some(t) => t.trim().replace(['\n', '\r'], " "),
                None => return false,
            },
        };
        let end = b.from + new.chars().count();
        c.splice(b.from..b.to, new.chars());
        *text = c.into_iter().collect();
        set_cursor(ctx, id, end, end);
        true
    }

    /// before each picture: the keyboard's own key is the Enter key for the drawn field
    fn before(&self, input: &mut egui::RawInput) {
        let enters = lock(&self.shared.heard).enters;
        let mut st = lock(&self.shared.st);
        let n = enters.wrapping_sub(st.enters);
        st.enters = enters;
        if st.open.is_some() && n > 0 {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() });
            }
        }
    }
    /// after each picture: a field that is left lets go of the keyboard. egui's own talk with the keyboard is held back: it
    /// speaks to the window, which has no text, and would hide the keyboard at every tap into the text
    fn after(&self, ctx: &egui::Context, out: &mut egui::PlatformOutput) {
        let mut st = lock(&self.shared.st);
        if let Some(o) = &st.open {
            if ctx.memory(|m| m.focused()) == Some(o.id) {
                out.ime = None;
            } else {
                st.open = None;
                drop(st);
                self.send(Order::Close);
            }
        }
    }
}

/// (and whether the first picture has begun)
struct Around(Typing, bool);
impl egui::Plugin for Around {
    fn debug_name(&self) -> &'static str {
        "typing"
    }
    fn input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if !std::mem::replace(&mut self.1, true) {
            // egui believes in a touch screen only after the first touch, and until then no list feels a finger that draws it along:
            // the first swipe after every start would do nothing
            input.events.insert(0, egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(0), phase: egui::TouchPhase::Cancel, pos: egui::pos2(0.0, 0.0), force: None });
        }
        self.0.before(input);
    }
    fn output_hook(&mut self, ctx: &egui::Context, out: &mut egui::FullOutput) {
        self.0.after(ctx, &mut out.platform_output);
    }
}

/// what the bar offers for so many chosen letters of `all`. A secret never leaves its field
fn offers(kind: Kind, chosen: usize, all: usize) -> Vec<(&'static str, Do)> {
    let some = chosen > 0 && kind != Kind::Secret;
    let l = [(some, "Cut", Do::Cut), (some, "Copy", Do::Copy), (true, "Paste", Do::Paste), (chosen < all, "Select all", Do::All)];
    l.into_iter().filter(|x| x.0).map(|x| (x.1, x.2)).collect()
}
/// the word at a place: from where to where. Between words nothing, but at the end of a word that word
fn word(text: &str, at: usize) -> (usize, usize) {
    let c: Vec<char> = text.chars().collect();
    let of = |i: usize| c.get(i).is_some_and(|x| x.is_alphanumeric() || matches!(x, '_' | '\'' | '\u{2019}'));
    let (mut from, mut to) = (at.min(c.len()), at.min(c.len()));
    while from > 0 && of(from - 1) {
        from -= 1;
    }
    while of(to) {
        to += 1;
    }
    (from, to)
}
/// the lines around a place, up to the next line that was begun by hand
fn paragraph(text: &str, at: usize) -> (usize, usize) {
    let c: Vec<char> = text.chars().collect();
    let at = at.min(c.len());
    let from = c[..at].iter().rposition(|x| *x == '\n').map_or(0, |i| i + 1);
    (from, c[at..].iter().position(|x| *x == '\n').map_or(c.len(), |i| at + i))
}
/// how the text of a field is laid out, and where on the screen: kept by who draws it (rich.rs)
type Letters = (Arc<egui::Galley>, egui::Pos2);
pub fn letters(id: Id) -> Id {
    id.with("letters")
}
fn cursor(ctx: &egui::Context, id: Id, text: &str) -> (usize, usize) {
    let n = text.chars().count();
    let r = TextEditState::load(ctx, id).and_then(|s| s.cursor.char_range());
    r.map(|r| (r.secondary.index.0.min(n), r.primary.index.0.min(n))).unwrap_or((n, n))
}
fn set_cursor(ctx: &egui::Context, id: Id, from: usize, to: usize) {
    let mut s = TextEditState::load(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(to))));
    s.store(ctx, id);
}

/// character places to Java's (UTF-16) and back
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn to_java(text: &str, at: usize) -> usize {
    text.chars().take(at).map(char::len_utf16).sum()
}
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn from_java(text: &str, at: usize) -> usize {
    let (mut n, mut chars) = (0, 0);
    for c in text.chars() {
        if n >= at {
            break;
        }
        n += c.len_utf16();
        chars += 1;
    }
    chars
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Android's side as ime.rs does it, with the orders waiting until the test lets them through
    #[derive(Default)]
    struct Phone {
        waiting: Mutex<VecDeque<Order>>,
        field: Mutex<(u64, Line)>,
        opened: Mutex<Vec<String>>,
        board: Mutex<String>,
        enters: Mutex<u32>,
    }
    impl Phone {
        fn obey(&self, shared: &Shared, most: usize) {
            for _ in 0..most {
                let Some(o) = lock(&self.waiting).pop_front() else { return };
                let mut f = lock(&self.field);
                match o {
                    Order::Open { n, line, kind } => {
                        *f = (n, line);
                        lock(&self.opened).push(format!("open {:?}", kind));
                    }
                    Order::Set { n, base, line } => *f = (n, merge(&base, &line, &f.1)),
                    x => lock(&self.opened).push(format!("{:?}", x).to_lowercase()),
                }
                drop(f);
                self.say(shared);
            }
        }
        fn say(&self, shared: &Shared) {
            let f = lock(&self.field);
            *lock(&shared.heard) = Heard { n: f.0, line: f.1.clone(), enters: *lock(&self.enters) };
        }
        /// the keyboard replaces what is before the cursor
        fn types(&self, shared: &Shared, back: usize, t: &str) {
            let mut f = lock(&self.field);
            let mut c: Vec<char> = f.1.text.chars().collect();
            let (a, b) = (f.1.from.min(f.1.to).saturating_sub(back), f.1.from.max(f.1.to));
            c.splice(a..b, t.chars());
            let end = a + t.chars().count();
            f.1 = Line { text: c.into_iter().collect(), from: end, to: end };
            drop(f);
            self.say(shared);
        }
    }

    /// a long message goes up and down under a finger, and it can be gone back into: the field, its keyboard and the list around it
    #[test]
    fn a_long_message_goes_with_the_finger_and_is_mended_above() {
        let b = Bench::new();
        let id = Id::unique("long");
        let (ctx, t, phone) = (b.ctx.clone(), b.t.clone(), b.phone.clone());
        let mut text: String = (1..=30).map(|n| format!("Line{} has a word{}", n, if n < 30 { "\n" } else { "" })).collect();
        let (mut time, mut at, mut top) = (1.0, 0.0, 0.0);
        let mut frame = |events: Vec<egui::Event>, focus: bool, text: &mut String| {
            time += 0.02;
            let input = egui::RawInput { time: Some(time), events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))), ..Default::default() };
            let mut o = ctx.clone().run_ui(input, |ui| {
                if focus {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                ui.add_space(200.0);
                top = ui.cursor().top();
                let area = egui::ScrollArea::vertical().id_salt("box").min_scrolled_height(150.0).max_height(150.0);
                let out = crate::flick::list(ui, "box", area, |ui| t.field(ui, id, text, Kind::Message, |ui, s| crate::rich::edit(ui, s, egui::FontId::proportional(17.0), true, |e| e.id(id).desired_rows(1))));
                at = out.state.offset().y;
            });
            o.textures_delta.clear();
            phone.obey(&t.shared, 99);
            (at, top)
        };
        let touch = |phase, y: f32| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: egui::pos2(60.0, y), force: None };
        let to = |y: f32| egui::Event::PointerMoved(egui::pos2(60.0, y));
        let press = |y: f32, pressed| egui::Event::PointerButton { pos: egui::pos2(60.0, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let down = |y: f32| vec![touch(egui::TouchPhase::Start, y), to(y), press(y, true)];
        let up = |y: f32| vec![touch(egui::TouchPhase::End, y), press(y, false), egui::Event::PointerGone];
        for n in 0..6 {
            frame(vec![], n == 2, &mut text);
        }
        // a letter at the end: the field shows its end
        b.phone.types(&b.t.shared, 0, "!");
        let mut end = 0.0;
        for _ in 0..40 {
            end = frame(vec![], false, &mut text).0;
        }
        let all = text.chars().count();
        assert!(end > 400.0 && text.ends_with("word!"), "{} {:?}", end, &text[text.len() - 8..]);
        assert_eq!(cursor(&b.ctx, id, &text), (all, all));
        // down goes the finger, and up goes the text; the cursor stays where it was and nothing is chosen
        for _ in 0..4 {
            frame(down(220.0), false, &mut text);
            for y in [235.0, 260.0, 290.0, 320.0, 340.0] {
                frame(vec![touch(egui::TouchPhase::Move, y), to(y)], false, &mut text);
                assert_eq!(cursor(&b.ctx, id, &text), (all, all), "a finger that moves the text moves no cursor");
            }
            frame(up(340.0), false, &mut text);
            for _ in 0..60 {
                at_rest(frame(vec![], false, &mut text));
            }
        }
        let (up_there, top) = frame(vec![], false, &mut text);
        assert!(up_there < end - 300.0 && b.ctx.memory(|m| m.has_focus(id)), "{} of {}", up_there, end);
        // a tap puts the cursor there, and what is typed then stands there
        let y = top + 70.0;
        frame(down(y), false, &mut text);
        frame(up(y), false, &mut text);
        for _ in 0..30 {
            frame(vec![], false, &mut text);
        }
        let (a, z) = cursor(&b.ctx, id, &text);
        assert!(a == z && a < all - 40 && b.ctx.memory(|m| m.has_focus(id)), "{} {}", a, z);
        assert_eq!(lock(&b.phone.field).1.from, a, "the keyboard knows it too");
        b.phone.types(&b.t.shared, 0, "#");
        frame(vec![], false, &mut text);
        assert_eq!(text.chars().position(|c| c == '#'), Some(a));
        // held, the word is chosen, and it takes the words the finger goes to
        for _ in 0..30 {
            frame(vec![], false, &mut text);
        }
        frame(down(y), false, &mut text);
        for _ in 0..60 {
            frame(vec![], false, &mut text);
        }
        let (a, z) = cursor(&b.ctx, id, &text);
        assert!(z > a && z - a < 9, "{} {}", a, z);
        for d in [12.0, 24.0, 36.0, 50.0] {
            frame(vec![touch(egui::TouchPhase::Move, y + d), to(y + d)], false, &mut text);
        }
        frame(up(y + 50.0), false, &mut text);
        for _ in 0..5 {
            frame(vec![], false, &mut text);
        }
        let (a2, z2) = cursor(&b.ctx, id, &text);
        assert!(a2 == a && text.chars().skip(a2).take(z2 - a2).filter(|c| *c == '\n').count() >= 2, "{} {} then {} {}", a, z, a2, z2);
        assert_eq!((paragraph("one\ntwo words\nx", 6), paragraph("one", 3), paragraph("", 0)), ((4, 13), (0, 3), (0, 0)));
    }
    fn at_rest(_: (f32, f32)) {}

    /// the very first swipe after a start moves a list
    #[test]
    fn the_first_swipe_moves_a_list() {
        let b = Bench::new();
        let (mut time, mut moved) = (1.0, 0.0);
        let mut frame = |events: Vec<egui::Event>| {
            time += 0.02;
            let input = egui::RawInput { time: Some(time), events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))), ..Default::default() };
            let _ = b.ctx.run_ui(input, |ui| {
                let top = ui.cursor().top();
                egui::ScrollArea::vertical().id_salt("list").auto_shrink(false).show(ui, |ui| {
                    moved = top - ui.cursor().top();
                    (0..100).for_each(|n| drop(ui.label(format!("line {}", n))));
                });
            });
        };
        // as winit tells of a finger: the touch itself, and the pointer that goes with it
        let touch = |phase, y: f32| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: egui::pos2(200.0, y), force: None };
        let press = |y: f32, pressed| egui::Event::PointerButton { pos: egui::pos2(200.0, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![]);
        frame(vec![]);
        frame(vec![touch(egui::TouchPhase::Start, 500.0), egui::Event::PointerMoved(egui::pos2(200.0, 500.0)), press(500.0, true)]);
        for y in [460.0, 420.0, 380.0, 340.0, 300.0] {
            frame(vec![touch(egui::TouchPhase::Move, y), egui::Event::PointerMoved(egui::pos2(200.0, y))]);
        }
        frame(vec![touch(egui::TouchPhase::End, 300.0), press(300.0, false), egui::Event::PointerGone]);
        assert!(moved > 100.0, "the list went {} points", moved);
    }

    struct Bench {
        ctx: egui::Context,
        t: Typing,
        phone: Arc<Phone>,
        time: f64,
        out: egui::PlatformOutput,
    }
    impl Bench {
        fn new() -> Bench {
            let phone = Arc::new(Phone::default());
            let p = phone.clone();
            let (c1, c2) = (phone.clone(), phone.clone());
            let clip = Clip { copy: Box::new(move |t| *lock(&c1.board) = t.into()), paste: Box::new(move || Some(lock(&c2.board).clone())) };
            let t = Typing::new(Default::default(), clip, move |o| lock(&p.waiting).push_back(o));
            let ctx = egui::Context::default();
            t.attach(&ctx);
            Bench { ctx, t, phone, time: 1.0, out: Default::default() }
        }
        /// one picture with a message field `a` and a one-line field `b`; gives where they stand
        fn frame(&mut self, a: &mut String, b: &mut String, events: Vec<egui::Event>, focus: Option<&str>) -> Vec<Response> {
            self.time += 0.016;
            let input = egui::RawInput { time: Some(self.time), events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))), ..Default::default() };
            let t = self.t.clone();
            let mut got = vec![];
            let mut run = Some((a, b));
            let out = self.ctx.clone().run_ui(input, |ui| {
                let Some((a, b)) = run.take() else { return };
                if let Some(f) = focus {
                    ui.memory_mut(|m| m.request_focus(Id::unique(f)));
                }
                got.push(t.field(ui, Id::unique("a"), a, Kind::Message, |ui, s| ui.add(egui::TextEdit::multiline(s).id(Id::unique("a")))));
                got.push(t.field(ui, Id::unique("b"), b, Kind::Line, |ui, s| ui.add(egui::TextEdit::singleline(s).id(Id::unique("b")))));
            });
            self.out = out.platform_output;
            got
        }
        fn settle(&mut self, a: &mut String, b: &mut String) {
            for _ in 0..4 {
                self.phone.obey(&self.t.shared, 99);
                self.frame(a, b, vec![], None);
            }
        }
    }
    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
    }

    #[test]
    fn two_changes_become_one_text() {
        let l = Line::at_end;
        // Send clears the box while the next letter comes
        assert_eq!(merge("hello", &l(""), &l("hello x")), l(" x"));
        // the owner's correction goes on while the app puts something in front
        assert_eq!(merge("b c", &l("a b c"), &Line { text: "b cd".into(), from: 4, to: 4 }).text, "a b cd");
        assert_eq!(merge("abc", &l("abcX"), &Line { text: "Yabc".into(), from: 1, to: 1 }), Line { text: "YabcX".into(), from: 1, to: 1 });
        // the same letters: the app's stands
        assert_eq!(merge("teh", &l(""), &l("the ")), l(""));
        // only one side changed
        assert_eq!(merge("a", &l("a"), &l("ab")), l("ab"));
        assert_eq!(merge("a", &l("ab"), &l("a")), l("ab"));
        // both made the same
        assert_eq!(merge("a", &l("ab"), &l("ab")), l("ab"));
    }
    #[test]
    fn places_in_java_and_here() {
        let t = "a\u{1F600}b";
        assert_eq!((0..4).map(|i| to_java(t, i)).collect::<Vec<_>>(), [0, 1, 3, 4]);
        assert_eq!([0, 1, 3, 4, 9].map(|i| from_java(t, i)), [0, 1, 2, 3, 3]);
    }
    #[test]
    fn what_the_keyboard_writes_is_drawn_and_what_the_app_writes_goes_to_the_keyboard() {
        let mut b = Bench::new();
        let (mut a, mut x) = (String::new(), "two".to_string());
        b.frame(&mut a, &mut x, vec![], None);
        assert!(lock(&b.phone.waiting).is_empty(), "no keyboard before a field is chosen");
        b.frame(&mut a, &mut x, vec![], Some("a"));
        b.settle(&mut a, &mut x);
        assert_eq!(*lock(&b.phone.opened), ["open Message"]);
        // egui's own talk with the keyboard is held back
        assert!(b.out.ime.is_none());
        let sh = b.t.shared.clone();
        // letters, then the keyboard corrects the word
        for (back, t) in [(0, "h"), (1, "he"), (2, "hel"), (3, "help"), (4, "hello ")] {
            b.phone.types(&sh, back, t);
            let r = b.frame(&mut a, &mut x, vec![], None);
            assert!(r[0].changed());
        }
        assert_eq!(a, "hello ");
        assert!(lock(&b.phone.waiting).is_empty(), "what came from the keyboard's field is not sent back to it");
        // Send
        a.clear();
        b.frame(&mut a, &mut x, vec![], None);
        // (a letter before the field knows)
        b.phone.types(&sh, 0, "n");
        b.frame(&mut a, &mut x, vec![], None);
        assert_eq!(a, "", "what was typed before the order was carried out waits for it");
        b.settle(&mut a, &mut x);
        assert_eq!((a.as_str(), lock(&b.phone.field).1.text.as_str()), ("n", "n"));
        // a press on Send takes the focus away; asked for again in the same picture, the keyboard stays
        a = "n!".into();
        b.ctx.memory_mut(|m| m.surrender_focus(Id::unique("a")));
        b.frame(&mut a, &mut x, vec![], Some("a"));
        b.settle(&mut a, &mut x);
        assert_eq!((lock(&b.phone.opened).len(), lock(&b.phone.field).1.clone()), (1, Line::at_end("n!")));
        a = "n".into();
        b.settle(&mut a, &mut x);
        // a real keyboard, and backspace
        b.frame(&mut a, &mut x, vec![egui::Event::Text("o".into())], None);
        b.frame(&mut a, &mut x, vec![egui::Event::Text("w".into())], None);
        b.frame(&mut a, &mut x, vec![key(egui::Key::Backspace), key(egui::Key::Enter)], None);
        b.settle(&mut a, &mut x);
        assert_eq!((a.as_str(), lock(&b.phone.field).1.clone()), ("no\n", Line::at_end("no\n")));
        // to the other field, and away
        b.frame(&mut a, &mut x, vec![], Some("b"));
        b.settle(&mut a, &mut x);
        assert_eq!(lock(&b.phone.field).1.text, "two");
        b.phone.types(&sh, 0, "\nmore");
        b.settle(&mut a, &mut x);
        assert_eq!((a.as_str(), x.as_str(), lock(&b.phone.field).1.text.as_str()), ("no\n", "two more", "two more"));
        // the keyboard's Done is Enter: a field of one line is left by it
        *lock(&b.phone.enters) += 1;
        b.phone.say(&sh);
        b.settle(&mut a, &mut x);
        assert_eq!(*lock(&b.phone.opened), ["open Message", "open Line", "close"]);
        assert_eq!(x, "two more");
    }
    #[test]
    fn a_tap_moves_the_keyboards_cursor_too() {
        let mut b = Bench::new();
        let (mut a, mut x) = ("one two".to_string(), String::new());
        let r = b.frame(&mut a, &mut x, vec![], Some("a"));
        b.settle(&mut a, &mut x);
        let at = r[0].rect.left_top() + egui::vec2(6.0, 8.0);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        b.frame(&mut a, &mut x, vec![egui::Event::PointerMoved(at)], None);
        b.frame(&mut a, &mut x, vec![press(true)], None);
        b.frame(&mut a, &mut x, vec![press(false)], None);
        b.settle(&mut a, &mut x);
        let f = lock(&b.phone.field).1.clone();
        assert!(f.text == "one two" && f.from == f.to && f.to < 3, "{:?}", f);
        // and the tap asks for the keyboard again
        assert_eq!(lock(&b.phone.opened).last().unwrap(), "show");
        // typed there: at that place
        b.phone.types(&b.t.shared, 0, "X");
        b.settle(&mut a, &mut x);
        assert_eq!(a.chars().position(|c| c == 'X'), Some(f.to));
    }
    #[test]
    fn a_word_is_found() {
        let w = |at| {
            let (a, b) = word("don't stop, now", at);
            "don't stop, now".chars().skip(a).take(b - a).collect::<String>()
        };
        assert_eq!([w(0), w(3), w(5), w(6), w(10), w(11), w(15), w(99)], ["don't", "don't", "don't", "stop", "stop", "", "now", "now"]);
        assert_eq!(word("", 0), (0, 0));
    }
    #[test]
    fn a_secret_is_never_copied() {
        let names = |k, n, all| offers(k, n, all).iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(names(Kind::Secret, 5, 5), ["Paste"]);
        assert_eq!(names(Kind::Secret, 2, 5), ["Paste", "Select all"]);
        assert_eq!(names(Kind::Message, 2, 5), ["Cut", "Copy", "Paste", "Select all"]);
        assert_eq!(names(Kind::Line, 0, 0), ["Paste"]);
    }
    #[test]
    fn a_held_text_offers_what_can_be_done_with_it() {
        let mut b = Bench::new();
        let (mut a, mut x) = ("one two".to_string(), String::new());
        let r = b.frame(&mut a, &mut x, vec![], Some("a"));
        b.settle(&mut a, &mut x);
        let on_text = r[0].rect.left_top() + egui::vec2(6.0, 8.0);
        let press = |pos, button| {
            let e = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
            [vec![egui::Event::PointerMoved(pos)], vec![e(true)], vec![e(false)]]
        };
        let button = |b: &Bench, n: f32| {
            let r = lock(&b.t.shared.st).bar.as_ref().expect("the bar is there").place;
            egui::pos2(r.left() + r.width() * n, r.center().y)
        };
        let go = |b: &mut Bench, a: &mut String, x: &mut String, pos, k| {
            for e in press(pos, k) {
                b.frame(a, x, e, None);
            }
            b.settle(a, x);
        };
        // held (a finger that is held is a press of the second button): the word is chosen, on both sides
        go(&mut b, &mut a, &mut x, on_text, egui::PointerButton::Secondary);
        assert_eq!(lock(&b.phone.field).1, Line { text: "one two".into(), from: 0, to: 3 });
        assert!(lock(&b.phone.opened).contains(&"buzz".to_string()));
        // Cut, the first of the four
        let p = button(&b, 0.1);
        go(&mut b, &mut a, &mut x, p, egui::PointerButton::Primary);
        assert_eq!((a.as_str(), lock(&b.phone.board).as_str(), lock(&b.phone.field).1.clone()), (" two", "one", Line { text: " two".into(), from: 0, to: 0 }));
        assert!(lock(&b.t.shared.st).bar.is_none());
        assert!(!lock(&b.phone.opened).contains(&"close".to_string()), "the keyboard stays");
        // Select all (the last), then Paste over it
        go(&mut b, &mut a, &mut x, on_text, egui::PointerButton::Secondary);
        let p = button(&b, 0.85);
        go(&mut b, &mut a, &mut x, p, egui::PointerButton::Primary);
        assert_eq!(lock(&b.phone.field).1, Line { text: " two".into(), from: 0, to: 4 });
        let p = button(&b, 0.85);
        go(&mut b, &mut a, &mut x, p, egui::PointerButton::Primary);
        assert_eq!((a.as_str(), lock(&b.phone.field).1.clone()), ("one", Line::at_end("one")));
        // what is typed, or a press elsewhere, takes the bar away
        go(&mut b, &mut a, &mut x, on_text, egui::PointerButton::Secondary);
        b.phone.types(&b.t.shared, 0, "Q");
        b.settle(&mut a, &mut x);
        assert!(a == "Q" && lock(&b.t.shared.st).bar.is_none());
        go(&mut b, &mut a, &mut x, on_text, egui::PointerButton::Secondary);
        assert!(lock(&b.t.shared.st).bar.is_some());
        go(&mut b, &mut a, &mut x, egui::pos2(300.0, 500.0), egui::PointerButton::Primary);
        assert!(lock(&b.t.shared.st).bar.is_none());
        assert_eq!(lock(&b.phone.opened).last().unwrap(), "close");
    }
    /// orders and pictures come late and in any order: at the end both sides have the same, and every letter is there once
    #[test]
    fn nothing_is_lost_or_doubled_however_the_two_sides_meet() {
        let mut seed = 7u64;
        let mut rnd = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..400 {
            let mut b = Bench::new();
            let sh = b.t.shared.clone();
            let (mut a, mut x) = (String::new(), String::new());
            b.frame(&mut a, &mut x, vec![], Some("a"));
            b.settle(&mut a, &mut x);
            // letters of the alphabet from the keyboard, digits from the app, each once; Send takes what is there
            let (mut letters, mut digits, mut sent) = (('a'..='z').chain('A'..='Z'), ('0'..='9').chain('\u{430}'..='\u{44f}'), String::new());
            let mut all = String::new();
            for _ in 0..60 {
                match rnd(6) {
                    0 | 1 => {
                        if let Some(c) = letters.next() {
                            all.push(c);
                            b.phone.types(&sh, 0, &c.to_string());
                        }
                    }
                    2 => {
                        if let Some(c) = digits.next() {
                            all.push(c);
                            a.push(c);
                        }
                    }
                    3 if rnd(4) == 0 => sent.push_str(&std::mem::take(&mut a)),
                    4 => b.phone.obey(&sh, 1),
                    _ => {
                        b.frame(&mut a, &mut x, vec![], None);
                    }
                }
            }
            b.settle(&mut a, &mut x);
            assert_eq!(a, lock(&b.phone.field).1.text, "round {}", round);
            let sorted = |s: String| {
                let mut c: Vec<char> = s.chars().collect();
                c.sort();
                c
            };
            assert_eq!(sorted(sent + &a), sorted(all), "round {}", round);
        }
    }
}
