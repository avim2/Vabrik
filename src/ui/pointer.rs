// The mouse pointer: a hand over everything that a click does something with. It is decided here, once, at the end of a frame, and not by
// each button: whatever takes a click shows the hand by itself. What has a pointer of its own (text, an edge that is dragged) keeps it.
use eframe::egui::{Context, CursorIcon, Id, Response, WidgetRect};
use std::cell::RefCell;

thread_local! {
    /// the ground of a panel that lies over the page: it takes clicks so that they do not fall through, and does nothing with them
    static GROUNDS: RefCell<Vec<Id>> = const { RefCell::new(vec![]) };
}

/// a click here does nothing, or only closes what lies over the page: it keeps the arrow
pub(super) fn ground(r: Response) -> Response {
    GROUNDS.with(|g| g.borrow_mut().push(r.id));
    r
}
/// a press on it does something (a scroll bar and a surface that is dragged take a click and a drag, and look after their pointer themselves)
fn pressable(w: &WidgetRect, grounds: &[Id]) -> bool {
    w.enabled && w.sense.senses_click() && !w.sense.senses_drag() && w.id != w.layer_id.id.with("move") && !grounds.contains(&w.id)
}
/// at the end of a frame, when everything is drawn. Gives back the pointer that is shown now
pub(super) fn hand(ctx: &Context) -> CursorIcon {
    let grounds = GROUNDS.with(|g| std::mem::take(&mut *g.borrow_mut()));
    if ctx.output(|o| o.cursor_icon) == CursorIcon::Default {
        let on: Vec<Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
        if ctx.viewport(|v| on.iter().any(|id| v.this_pass.widgets.get(*id).is_some_and(|w| pressable(w, &grounds)))) {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
    }
    ctx.output(|o| o.cursor_icon)
}
/// a slider is dragged, and its handle takes a hand as well (its number beside it has a pointer of its own)
pub(super) fn slide(r: Response) {
    if r.hovered() && r.ctx.output(|o| o.cursor_icon) == CursorIcon::Default {
        r.ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
}
/// tests: the middle of everything in sight that can be pressed, whatever the pointer over it looks like
pub(super) fn all(ctx: &Context) -> Vec<eframe::egui::Rect> {
    let scr = ctx.content_rect();
    let l: Vec<WidgetRect> = ctx.viewport(|v| {
        v.prev_pass.widgets.layers().flat_map(|(_, l)| l.iter()).filter(|w| w.enabled && w.sense.senses_click() && !w.sense.senses_drag() && w.id != w.layer_id.id.with("move")).copied().collect()
    });
    l.into_iter()
        .filter(|w| w.interact_rect.width() > 4.0 && w.interact_rect.height() > 4.0 && scr.contains(w.interact_rect.center()))
        .filter(|w| ctx.layer_id_at(w.interact_rect.center()).is_none_or(|l| l == w.layer_id))
        .map(|w| w.interact_rect)
        .collect()
}

/// may a short note at the top of a page go now? Its time is over, and nobody aims at what would move up (at most 5 seconds more)
pub(super) fn may_go(now: f64, till: f64, aims: bool) -> bool {
    now >= till && (!aims || now >= till + 5.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_note_does_not_go_while_somebody_presses() {
        assert!(!may_go(7.9, 8.0, false) && may_go(8.0, 8.0, false));
        assert!(!may_go(8.1, 8.0, true) && !may_go(12.9, 8.0, true) && may_go(13.0, 8.0, true));
    }
    use eframe::egui::{self, Event, RawInput, Rect, Sense, pos2, vec2};

    /// what the pointer looks like in the middle of what `f` draws
    fn over(f: impl Fn(&mut egui::Ui) -> Response) -> CursorIcon {
        let ctx = Context::default();
        let mut at = pos2(0.0, 0.0);
        let mut icon = CursorIcon::Default;
        for _ in 0..4 {
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))), events: vec![Event::PointerMoved(at)], ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                at = f(ui).rect.center();
                icon = hand(ui.ctx());
            });
            out.textures_delta.clear();
        }
        icon
    }
    #[test]
    fn whatever_takes_a_click_shows_the_hand() {
        assert_eq!(over(|ui| ui.button("Save")), CursorIcon::PointingHand);
        assert_eq!(over(|ui| ui.checkbox(&mut false, "Again")), CursorIcon::PointingHand);
        assert_eq!(over(|ui| ui.radio(false, "One")), CursorIcon::PointingHand);
        assert_eq!(over(|ui| ui.allocate_exact_size(vec2(90.0, 30.0), Sense::click()).1), CursorIcon::PointingHand);
        assert_eq!(over(|ui| ui.add_enabled(false, egui::Button::new("Save"))), CursorIcon::Default);
        assert_eq!(over(|ui| ui.allocate_exact_size(vec2(90.0, 30.0), Sense::hover()).1), CursorIcon::Default);
        assert_eq!(over(|ui| ground(ui.allocate_exact_size(vec2(90.0, 30.0), Sense::click()).1)), CursorIcon::Default);
        assert_eq!(over(|ui| ui.text_edit_singleline(&mut String::new())), CursorIcon::Text);
    }
}
