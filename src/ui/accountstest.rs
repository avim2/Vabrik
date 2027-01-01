// UI test: several accounts of Claude's (accountsui.rs). Two steps inside parts that are there: the setup page (signintest.rs), where one is
// added, signed in by the stand-in and removed again, and the menu of the models (picktest.rs), where a chat gets it.
use super::*;

impl App {
    fn accs_id(&self) -> String {
        self.be.accounts().all.iter().find(|a| !a.0.is_empty()).map(|a| a.0.clone()).unwrap_or_default()
    }
    /// what waits, and since when: told once when it took too long
    fn accs_step(&mut self, ctx: &egui::Context, el: f64, ok: bool, name: &str) -> bool {
        if !ok && el > 20.0 {
            self.ut_check(name, false, format!("timed out at step {}: {:?} {:?} {:?}", self.ut.as_ref().unwrap().look, self.alert, self.signed, cleantest::words(ctx)));
            self.ut_shoot("fail-accounts.png");
            self.ut.as_mut().unwrap().look = 99;
        } else if ok {
            self.ut.as_mut().unwrap().look += 1;
        }
        ok
    }
    /// the setup page. Some: through
    pub(super) fn ut_accs_setup(&mut self, ctx: &egui::Context, el: f64) -> Option<()> {
        let id = self.accs_id();
        let words = cleantest::words(ctx);
        let says = |w: &str| words.iter().any(|x| x.contains(w));
        match self.ut.as_ref().unwrap().look {
            0 => {
                let still = ut_still("account:add");
                if self.accs_step(ctx, el, still, "UI: accounts: with one account the page has \"Add an account\"") {
                    self.ut_check("UI: accounts: with one account nothing else is said about any", !says("Main") && !says(crate::accounts::SWITCH) && probe_rect("sub:claude").is_some(), String::new());
                    self.ut_click("account:add", PointerButton::Primary);
                }
            }
            1 => {
                let still = ut_still("account:add:name");
                if self.accs_step(ctx, el, still, "UI: accounts: a press asks for its name") {
                    self.ut_click("account:add:name", PointerButton::Primary);
                    self.ut_text("Work");
                }
            }
            2 => {
                let still = ut_still("account:add:ok") && self.accs.name_now() == Some("Work");
                if self.accs_step(ctx, el, still, "UI: accounts: the name is written there") {
                    self.ut_click("account:add:ok", PointerButton::Primary);
                }
            }
            3 => {
                let ok = !id.is_empty() && ut_still(&format!("claude:{}:enter", id)) && says("Claude, Work");
                if self.accs_step(ctx, el, ok, "UI: accounts: it stands on the page, with a \"Sign in\" of its own") {
                    self.ut_check("UI: accounts: the first one is \"Main\" now, and signed in as before", says("Claude, Main") && probe_rect("account:main:chat").is_some(), format!("{:?}", words));
                    self.signed.clear();
                    self.ut_click(&format!("claude:{}:enter", id), PointerButton::Primary);
                }
            }
            4 => {
                let opened = !self.signed.is_empty();
                if self.accs_step(ctx, el, opened, "UI: accounts: \"Sign in\" opens the maker's program") {
                    let s = std::mem::take(&mut self.signed);
                    self.ut_check("UI: accounts: \"Sign in\" opens the maker's program for this account's folder and nothing else", s == format!("{} claude-{}", self.be.cfg.llm_root.join(crate::os::says("claude-signin.cmd", "claude-signin.sh")).display(), id), s);
                    self.signing.clear();
                    let _ = std::fs::write(self.be.cfg.claude_home(&id).join("fake-signed-in"), "ui test");
                    self.be.account_again(&id);
                }
            }
            5 => {
                let ok = ut_still(&format!("account:{}:chat", id)) && probe_rect("accounts:auto").is_some();
                if self.accs_step(ctx, el, ok, "UI: accounts: signed in, it has \"Start a chat\" too") {
                    self.ut_check("UI: accounts: the switch for a plan that is used up is off, and says that Anthropic's rules do not name it", !self.be.accounts().auto && says("Anthropic's rules do not name this") && !says("It may step in"), String::new());
                    let cut = cleantest::faults(ctx);
                    self.ut_check("UI: accounts: the list is whole", cut.is_empty(), format!("{:?}", cut));
                    self.ut_shoot("accounts-two.png");
                    self.ut_click("accounts:auto", PointerButton::Primary);
                }
            }
            6 => {
                let ok = self.be.accounts().auto && ut_still(&format!("accounts:spare:{}", id));
                if self.accs_step(ctx, el, ok, "UI: accounts: switched on, it can be ticked who may step in") {
                    self.ut_check("UI: accounts: nobody is ticked at first", self.be.accounts().spare.is_empty(), String::new());
                    self.ut_click(&format!("accounts:spare:{}", id), PointerButton::Primary);
                }
            }
            7 => {
                let ok = self.be.accounts().spare == [id.clone()] && ut_still(&format!("account:{}:remove", id));
                if self.accs_step(ctx, el, ok, "UI: accounts: a tick is kept") {
                    self.ut_shoot("accounts-auto.png");
                    self.ut_click(&format!("account:{}:remove", id), PointerButton::Primary);
                }
            }
            8 => {
                let ok = ut_still(&format!("account:{}:gone", id));
                if self.accs_step(ctx, el, ok, "UI: accounts: \"Remove\" asks first") {
                    self.ut_check("UI: accounts: \"Remove\" says what goes and what stays", self.be.accounts().several() && says("Its sign-in and what Claude's program kept") && says("Your chats stay"), String::new());
                    self.ut_click(&format!("account:{}:gone", id), PointerButton::Primary);
                }
            }
            9 => {
                let ok = !self.be.accounts().several() && ut_still("claude:chat");
                if self.accs_step(ctx, el, ok, "UI: accounts: removed, the page is as it was with one") {
                    self.ut_check("UI: accounts: ... and nothing is said about accounts any more", self.alert.is_none(), format!("{:?}", self.alert));
                }
            }
            _ => {
                self.accs_away();
                return Some(());
            }
        }
        ctx.request_repaint();
        None
    }
    /// the menu of the models. Some: through
    pub(super) fn ut_accs_menu(&mut self, ctx: &egui::Context, el: f64) -> Option<()> {
        let id = self.accs_id();
        let words = cleantest::words(ctx);
        let says = |w: &str| words.iter().any(|x| x.contains(w));
        match self.ut.as_ref().unwrap().look {
            0 => {
                self.pj.dlg = None;
                self.pick.open = None;
                let id = self.be.account_add("Work").map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let _ = std::fs::write(self.be.cfg.claude_home(&id).join("fake-signed-in"), "ui test");
                self.be.account_again(&id);
                self.start_page();
                self.set_place(None);
                self.choose("claude", "claude-sonnet-5-6");
                self.ut.as_mut().unwrap().look = 1;
            }
            1 => {
                let ok = self.pick.cat["list"].as_array().into_iter().flatten().any(|m| m["accounts"].is_object()) && ut_still("pill");
                if self.accs_step(ctx, el, ok, "UI: accounts: (setup) the menu knows of both") {
                    self.ut_click("pill", PointerButton::Primary);
                }
            }
            2 => {
                let ok = ut_still("pick:account:now");
                if self.accs_step(ctx, el, ok, "UI: accounts: the menu says whose account it is") {
                    let l = ["pick:account:now", "maker:claude:Claude"].map(|k| probe_rect(k).map(|r| r.top()));
                    self.ut_check("UI: accounts: it stands right above Claude's models, and the model has no name beside it", says("Account: Main") && l[0].is_some() && l[0] < l[1] && !self.chosen().label.contains("Main"), format!("{:?} {}", l, self.chosen().label));
                    self.ut_click("pick:account:now", PointerButton::Primary);
                }
            }
            3 => {
                let ok = ut_still(&format!("pick:account:{}", id));
                if self.accs_step(ctx, el, ok, "UI: accounts: a press shows all of them") {
                    let cut = cleantest::faults(ctx);
                    self.ut_check("UI: accounts: the menu is whole with them", cut.is_empty() && probe_rect("pick:account:main").is_some(), format!("{:?}", cut));
                    self.ut_shoot("accounts-menu.png");
                    self.ut_click(&format!("pick:account:{}", id), PointerButton::Primary);
                }
            }
            4 => {
                let ok = self.chosen().label.ends_with(", Work") && says("Account: Work");
                if self.accs_step(ctx, el, ok, "UI: accounts: a press chooses it for this chat, and the message box says so") {
                    self.ut_check("UI: accounts: ... for this chat only", self.be.accounts().first.is_empty() && self.chosen().id == "claude-sonnet-5-6", self.chosen().label);
                    self.ut_shoot("accounts-chosen.png");
                }
            }
            _ => {
                self.accs_away();
                return Some(());
            }
        }
        ctx.request_repaint();
        None
    }
    fn accs_away(&mut self) {
        for (id, _) in self.be.accounts().all.into_iter().filter(|a| !a.0.is_empty()) {
            let _ = self.be.account_remove(&id);
        }
        self.pick.next = Default::default();
        self.ut.as_mut().unwrap().look = 0;
    }
}
