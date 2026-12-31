// A chat that is followed to its end: the page stands still while a line fills, and moves up by that line, at once, when the next one
// begins. It is never moved softly: words that glide away under the eyes are hard to read (the owner, 31 Dec 2026).
// It does not go back for a little either: the line that says what the model does right now comes and goes, and with it everything above
// it went down and up again. Its room is kept, and what is written next fills it.
// Used by the phone app and by the window on the PC (src\\ui).
use eframe::egui::{self, Rect, Ui, UiBuilder, vec2};

/// what goes again and is no higher than this does not move the page back
const HOLD: f32 = 48.0;

/// where the end stands, when it stood at `was` and the text is `high` now
fn stands(was: f32, high: f32) -> f32 {
    if high > was || was - high > HOLD { high } else { was }
}

/// what `add` draws, in a list that sticks to its end
pub fn end<R>(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = egui::Id::NULL.with(("follow", key));
    let mut child = ui.new_child(UiBuilder::new().id_salt("follow").max_rect(ui.available_rect_before_wrap()).layout(*ui.layout()));
    let r = add(&mut child);
    let used = child.min_rect();
    let high = stands(ui.data(|d| d.get_temp(id)).unwrap_or(0.0), used.height());
    ui.data_mut(|d| d.insert_temp(id, high));
    ui.advance_cursor_after_rect(Rect::from_min_size(used.min, vec2(used.width(), high)));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_end_moves_by_whole_lines_and_not_back_for_a_little() {
        // it opens at its end
        let mut at = stands(0.0, 9000.0);
        assert_eq!(at, 9000.0);
        // a line fills: nothing moves. The next one begins: that one, and at once
        for (high, is) in [(9000.0, 9000.0), (9000.0, 9000.0), (9024.0, 9024.0), (9024.0, 9024.0), (9048.0, 9048.0)] {
            at = stands(at, high);
            assert_eq!(at, is);
        }
        // the line that says what goes on comes, goes, and the answer fills its room
        for (high, is) in [(9090.0, 9090.0), (9048.0, 9090.0), (9072.0, 9090.0), (9096.0, 9096.0), (9090.0, 9096.0)] {
            at = stands(at, high);
            assert_eq!(at, is);
        }
        // something larger was closed: back to the end
        assert_eq!(stands(at, 8940.0), 8940.0);
    }
}
