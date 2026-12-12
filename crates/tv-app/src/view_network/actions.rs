use super::*;

impl NetworkView {
    pub fn press(&mut self, key: Key, env: &Env) {
        self.hits.follow_focus();
        if let Some(e) = &mut self.entry {
            match e.kb.press(key) {
                KeyOutcome::Done => self.entry_done(),
                KeyOutcome::None | KeyOutcome::Back => {}
            }
            return;
        }
        match key {
            Key::Up => self.move_sel(false),
            Key::Down => self.move_sel(true),
            Key::Select => self.select(env),
            _ => {}
        }
    }

    pub fn nav(&mut self, n: Nav) {
        if let Some(e) = &mut self.entry {
            e.kb.navigate(n);
        }
    }

    pub fn focus_at(&mut self, row: usize, col: usize) -> bool {
        self.hits.hold_scroll();
        if let Some(e) = &mut self.entry {
            return e.kb.focus_cell(row, col);
        }
        let rows = self.rows();
        if rows.get(row).is_some_and(|r| r.act.is_some()) {
            self.sel = row;
            return true;
        }
        false
    }

    pub fn type_char(&mut self, c: char) {
        if let Some(e) = &mut self.entry {
            e.kb.type_char(c);
        }
    }

    pub fn backspace(&mut self) {
        if let Some(e) = &mut self.entry {
            e.kb.backspace();
        }
    }

    pub fn edit(&mut self, ed: Edit) {
        if let Some(e) = &mut self.entry {
            e.kb.edit(ed);
        }
    }

    pub fn submit(&mut self) {
        if self.entry.is_some() {
            self.entry_done();
        }
    }

    pub fn close_keyboard(&mut self) -> bool {
        self.entry.take().is_some()
    }

    pub fn back(&mut self) {
        if self.waiting.is_some() {
            return;
        }
        self.message = None;
        match self.page {
            Page::Main => self.closed = true,
            Page::Net(_) => {
                self.page = Page::Wifi;
                self.sel = 0;
            }
            Page::Keep => self.send(Request::Revert, None, "Going back"),
            _ => {
                self.page = Page::Main;
                self.sel = self.first_actionable();
                self.hits.reset_rows();
            }
        }
    }

    pub(super) fn go(&mut self, page: Page) {
        self.page = page;
        self.message = None;
        self.hits.reset_rows();
        self.sel = self.first_actionable();
    }

    pub(super) fn open_entry(&mut self, kind: EntryKind) {
        let (kb, notice) = match &kind {
            EntryKind::Password { .. } => (Keyboard::new(true, "Join"), None),
            EntryKind::HiddenName => (Keyboard::new(false, "Next"), None),
            EntryKind::Field(i) => (
                Keyboard::new(false, "Done").with_text(&self.fields[*i]),
                None,
            ),
            EntryKind::Hostname => {
                let host = self
                    .snap
                    .as_ref()
                    .map(|s| s.hostname.clone())
                    .unwrap_or_default();
                (Keyboard::new(false, "Save").with_text(&host), None)
            }
        };
        self.entry = Some(Entry { kind, kb, notice });
    }

    pub(super) fn entry_done(&mut self) {
        let Some(e) = self.entry.take() else { return };
        let text = e.kb.text().to_string();
        match e.kind.clone() {
            EntryKind::Password { ssid, hidden } => {
                let secret = (!text.is_empty()).then_some(text.clone());
                if let Some(s) = &secret
                    && let Err(why) = netctl::valid_secret(s)
                {
                    self.entry = Some(Entry {
                        notice: Some(why.to_string()),
                        ..e
                    });
                    return;
                }
                self.send(
                    Request::WifiConnect { ssid, hidden },
                    secret.as_deref(),
                    "Joining the network",
                );
            }
            EntryKind::HiddenName => match netctl::valid_ssid(&text) {
                Ok(()) => self.open_entry(EntryKind::Password {
                    ssid: text,
                    hidden: true,
                }),
                Err(_) => {
                    self.entry = Some(Entry {
                        notice: Some("That name cannot be used".into()),
                        ..e
                    });
                }
            },
            EntryKind::Field(i) => self.fields[i] = text.trim().to_string(),
            EntryKind::Hostname => match netctl::valid_hostname(&text) {
                Ok(()) => self.send(Request::SetHostname(text), None, "Changing the name"),
                Err(why) => {
                    self.entry = Some(Entry {
                        notice: Some(why.to_string()),
                        ..e
                    });
                }
            },
        }
    }

    pub(super) fn apply_addressing(&mut self) {
        if !self.mode_static {
            self.send(Request::SetIpDhcp, None, "Changing the address");
            return;
        }
        let f = self.fields.clone();
        match StaticIp::from_fields(&f[0], &f[1], &f[2], &f[3], &f[4]) {
            Ok(s) => self.send(Request::SetIpStatic(s), None, "Changing the address"),
            Err(why) => self.message = Some((why, true)),
        }
    }

    pub(super) fn select(&mut self, env: &Env) {
        if self.waiting.is_some() {
            return;
        }
        let rows = self.rows();
        let Some(act) = rows.get(self.sel).and_then(|r| r.act.clone()) else {
            return;
        };
        match act {
            Act::OpenWifi => {
                self.go(Page::Wifi);
                self.send_quiet_rescan();
                self.reload_scan();
            }
            Act::OpenAddr => {
                self.mode_static = self
                    .snap
                    .as_ref()
                    .and_then(|s| s.active())
                    .is_some_and(|_| false);
                self.go(Page::Addressing);
            }
            Act::OpenHost => self.open_entry(EntryKind::Hostname),
            Act::OpenTest => {
                self.go(Page::Test);
                self.start_test(env);
            }
            Act::Close => self.closed = true,
            Act::Back => self.back(),
            Act::Rescan => {
                self.send_quiet_rescan();
                self.reload_scan();
            }
            Act::Pick(i) => self.pick(i),
            Act::Hidden => self.open_entry(EntryKind::HiddenName),
            Act::Connect => {
                if let Page::Net(ap) = self.page.clone() {
                    self.send(
                        Request::WifiConnect {
                            ssid: ap.ssid,
                            hidden: false,
                        },
                        None,
                        "Joining the network",
                    );
                }
            }
            Act::Disconnect => self.send(Request::WifiDisconnect, None, "Disconnecting"),
            Act::Forget => {
                if let Page::Net(ap) = self.page.clone() {
                    self.send(Request::WifiForget(ap.ssid), None, "Forgetting the network");
                }
            }
            Act::ToggleMode => self.mode_static = !self.mode_static,
            Act::Field(i) => self.open_entry(EntryKind::Field(i)),
            Act::Apply => self.apply_addressing(),
            Act::Keep => self.send(Request::Confirm, None, "Keeping the settings"),
            Act::RevertNow => self.send(Request::Revert, None, "Going back"),
        }
    }

    pub(super) fn send_quiet_rescan(&mut self) {
        let _ = self.backend.send(&Request::WifiRescan, None);
        self.rescan_in = Some(RESCAN_DELAY);
    }

    pub(super) fn pick(&mut self, i: usize) {
        let Some(ap) = self.aps.get(i).cloned() else {
            return;
        };
        if ap.saved || ap.in_use {
            self.go(Page::Net(ap));
        } else if ap.secured {
            self.open_entry(EntryKind::Password {
                ssid: ap.ssid,
                hidden: false,
            });
        } else {
            self.send(
                Request::WifiConnect {
                    ssid: ap.ssid,
                    hidden: false,
                },
                None,
                "Joining the network",
            );
        }
    }

}
