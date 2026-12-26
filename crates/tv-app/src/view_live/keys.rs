use super::*;

impl LiveView {
    pub fn press_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(env);
        self.idle = 0.0;
        self.entry.clear();
        if std::mem::take(&mut self.read_focus) && key == Key::Select {
            return self.read_this_channel(env);
        }
        if key == Key::Select && self.on_empty_strip() {
            return self.read_this_channel(env);
        }
        let out = if self.loading {
            match key {
                Key::Up => Outcome::FocusMenu,
                _ => Outcome::None,
            }
        } else if self.panel.is_some() {
            self.press_panel(key)
        } else if self.programmes_row.is_some() {
            self.press_programmes(key, env)
        } else if self.chips_focus {
            self.press_chips(key, env)
        } else if !self.on_grid() {
            self.press_list(key)
        } else {
            self.press_grid(key)
        };
        self.sync_grid();
        out
    }

    fn on_empty_strip(&self) -> bool {
        self.phone.is_some()
            && !self.chips_focus
            && !self.name_focus
            && self.panel.is_none()
            && self
                .model
                .focused_channel()
                .is_some_and(|c| !c.events.iter().any(|e| e.end > self.now))
    }

    pub fn back(&mut self, env: &Env) -> Outcome {
        self.fit(env);
        self.idle = 0.0;
        self.entry.clear();
        let out = self.leave();
        self.sync_grid();
        out
    }

    fn leave(&mut self) -> Outcome {
        if self.loading {
            return Outcome::Back;
        }
        if self.panel.take().is_some() {
            return Outcome::None;
        }
        if self.programmes_row.take().is_some() {
            self.follow = true;
            self.scroll.restore(ScrollSnapshot { offset: 0.0 });
            return Outcome::None;
        }
        Outcome::Back
    }

    pub(super) fn press_chips(&mut self, key: Key, env: &Env) -> Outcome {
        let n = self.chip_count();
        match key {
            Key::Left => {
                self.chip = self.chip.saturating_sub(1);
                Outcome::None
            }
            Key::Right => {
                self.chip = (self.chip + 1).min(n - 1);
                Outcome::None
            }
            Key::Down => {
                if self.model.count() > 0 {
                    self.chips_focus = false;
                }
                Outcome::None
            }
            Key::Up => Outcome::FocusMenu,
            Key::Select => self.activate_chip(self.chip, env),
            _ => Outcome::None,
        }
    }

    pub(super) fn press_grid(&mut self, key: Key) -> Outcome {
        let from_name = self.name_focus;
        if key != Key::Select {
            self.name_focus = false;
        }
        if from_name && key == Key::Right {
            return Outcome::None;
        }
        match key {
            Key::Up => {
                if !self.model.up() {
                    self.chips_focus = true;
                }
                Outcome::None
            }
            Key::Down => {
                self.model.down();
                Outcome::None
            }
            Key::Left => {
                if !self.model.left() {
                    self.name_focus = true;
                }
                Outcome::None
            }
            Key::Right => {
                self.model.right();
                Outcome::None
            }
            Key::Select => self.select_in_grid(),
            _ => Outcome::None,
        }
    }

    pub(super) fn select_in_grid(&mut self) -> Outcome {
        if self.name_focus {
            return self.tune();
        }
        let Some(block) = self.model.focused_block() else {
            return self.tune();
        };
        let BlockKind::Event(i) = block.kind else {
            return self.tune();
        };
        let Some(e) = self.model.focused_channel().and_then(|c| c.events.get(i)) else {
            return self.tune();
        };
        if e.end <= self.now {
            let id = self.model.focused_channel().map(|c| c.id.clone());
            if id.is_some() && id == self.last_played {
                self.model.follow_now();
            }
            return Outcome::Toast(PAST_REASON.to_string());
        }
        if e.start > self.now {
            self.panel = Some(Panel {
                row: self.model.focus_row(),
                event: i,
            });
            return Outcome::None;
        }
        self.tune()
    }

    pub(super) fn press_panel(&mut self, key: Key) -> Outcome {
        match key {
            Key::Select => {
                self.panel = None;
                self.tune()
            }
            _ => Outcome::None,
        }
    }

    pub(super) fn press_list(&mut self, key: Key) -> Outcome {
        match key {
            Key::Up => {
                if !self.model.up() {
                    self.chips_focus = true;
                }
                Outcome::None
            }
            Key::Down => {
                self.model.down();
                Outcome::None
            }
            Key::Left | Key::Right => Outcome::None,
            Key::Select => {
                if self.stacked {
                    self.open_programmes();
                    Outcome::None
                } else {
                    self.tune()
                }
            }
            _ => Outcome::None,
        }
    }

    pub(super) fn open_programmes(&mut self) {
        if self.model.count() == 0 {
            return;
        }
        self.programmes_row = Some(self.model.focus_row());
        self.prog_sel = 0;
        self.follow = true;
        self.scroll.restore(ScrollSnapshot { offset: 0.0 });
    }

    pub(super) fn press_programmes(&mut self, key: Key, env: &Env) -> Outcome {
        let n = self.programme_events().len();
        if n == 0 && key == Key::Select {
            return self.read_this_channel(env);
        }
        match key {
            Key::Up => {
                if self.prog_sel == 0 {
                    return Outcome::FocusMenu;
                }
                self.prog_sel -= 1;
                Outcome::None
            }
            Key::Down => {
                if self.prog_sel + 1 < n {
                    self.prog_sel += 1;
                }
                Outcome::None
            }
            Key::Select => self.tune(),
            _ => Outcome::None,
        }
    }

    pub fn type_digit(&mut self, c: char) -> bool {
        if !c.is_ascii_digit() || self.loading || self.programmes_row.is_some() {
            return false;
        }
        if self.entry.len() >= 4 {
            self.entry.clear();
        }
        self.entry.push(c);
        self.entry_age = 0.0;
        self.idle = 0.0;
        self.chips_focus = false;
        if let Ok(n) = self.entry.parse::<u32>() {
            self.model.jump_to_number(n);
        }
        self.sync_grid();
        true
    }

    pub fn page(&mut self, forward: bool) {
        let rows = self.geo.visible.saturating_sub(1).max(1);
        if self.programmes_row.is_some() {
            let n = self.programme_events().len();
            self.prog_sel = if forward {
                (self.prog_sel + rows).min(n.saturating_sub(1))
            } else {
                self.prog_sel.saturating_sub(rows)
            };
            return;
        }
        if self.chips_focus && forward && self.model.count() > 0 {
            self.chips_focus = false;
        }
        self.model.page(forward, rows);
        self.sync_grid();
    }
}
