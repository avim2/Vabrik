// "What's new": one window after an update, before the tutorial says anything about it, and any time from the Updates page or /news
use super::App;
use super::theme::*;
use super::uitest::probe;
use crate::whatsnew::{Version, all};
use eframe::egui::{self, RichText, vec2};

#[derive(Default)]
pub struct NewsUi {
    asked: bool,
    /// how many versions stand there, the newest first
    pub(super) open: Option<usize>,
    /// "Show this window after every update"
    show: bool,
}

fn version(ui: &mut egui::Ui, x: &Version) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&x.v).font(display(16.0)).color(TEXT()));
        muted(ui, &x.date, 12.5);
    });
    for (name, lines) in &x.parts {
        ui.add_space(GAP);
        ui.label(RichText::new(name).font(bold(13.0)).color(match name.as_str() { "New" => ACCENT(), "Fixed" => OK(), _ => TEXT() }));
        ui.add_space(HAIR);
        for l in lines {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let (r, _) = ui.allocate_exact_size(vec2(6.0, 20.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 2.0, MUTED());
                ui.add(egui::Label::new(RichText::new(l).font(sans(13.5)).color(TEXT())).wrap());
            });
        }
    }
}

impl App {
    /// after an update it comes by itself, once. Not in a test, unless it is about this
    fn news_question(&mut self) {
        if self.news.asked || !self.hello {
            return;
        }
        self.news.asked = true;
        if self.be.cfg.test_mode {
            return;
        }
        // (a PC on which nothing was ever done has nothing to compare with)
        let used = !self.sessions.is_empty() || self.be.cfg.state_dir.join("tour.json").is_file();
        let n = self.be.news_due(used);
        (self.news.open, self.news.show) = ((n > 0).then_some(n), true);
    }
    pub(super) fn news_open(&mut self) {
        self.pick.open = None;
        (self.news.open, self.news.show) = (Some(1), !self.be.news_is_off());
    }
    /// (tests) as after an update from the version before the last
    pub(super) fn news_test(&mut self, n: usize) {
        (self.news.open, self.news.show) = (Some(n), true);
    }
    /// true: it stands there, and the tutorial waits with its own question
    pub(super) fn news_tick(&mut self, ctx: &egui::Context) -> bool {
        self.news_question();
        let Some(n) = self.news.open else { return false };
        let (l, mut close, mut more) = (all(), false, false);
        let r = super::tour::dialog(ctx, "news", 460.0, |ui| {
            ui.label(RichText::new("What's new in Vabrik").font(display(22.0)).color(TEXT()));
            ui.add_space(TIGHT);
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 220.0).auto_shrink([false, true]).show(ui, |ui| {
                // (the bar at the right has its own room)
                ui.set_max_width(ui.available_width() - PAD);
                ui.spacing_mut().item_spacing.y = TIGHT;
                for (i, x) in l.iter().take(n.max(1)).enumerate() {
                    if i > 0 {
                        ui.add_space(WIDE);
                    }
                    version(ui, x);
                }
            });
            ui.add_space(GAP);
            let b = tick(ui, true, &mut self.news.show, "Show this window after every update");
            probe("news:show", &b);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let b = primary(ui, true, "Close");
                probe("news:close", &b);
                close = b.clicked();
                if n < l.len() {
                    let b = button(ui, true, "Show older versions");
                    probe("news:older", &b);
                    more = b.clicked();
                }
            });
        });
        if more {
            self.news.open = Some(l.len());
        }
        if close || r {
            self.news.open = None;
            if self.news.show == self.be.news_is_off() {
                self.be.news_off(!self.news.show);
            }
        }
        true
    }
}
