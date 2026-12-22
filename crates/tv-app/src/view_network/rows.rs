use super::*;

impl NetworkView {
    pub(super) fn rows(&self) -> Vec<Row> {
        match &self.page {
            Page::Main => self.main_rows(),
            Page::Wifi => self.wifi_rows(),
            Page::Net(ap) => self.net_rows(ap),
            Page::Addressing => self.addr_rows(),
            Page::Keep => vec![
                row(
                    "Keep these settings",
                    "",
                    "Press this to keep the new address",
                    Act::Keep,
                ),
                row(
                    "Go back to the old settings",
                    "",
                    "Restores the previous address now",
                    Act::RevertNow,
                ),
            ],
            Page::Test => self.test_rows(),
        }
    }

    pub(super) fn main_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        if let Some(s) = &self.snap {
            for i in &s.ifaces {
                let mut detail = i.address_text();
                if let Some(g) = i.gateway {
                    detail.push_str(&format!(" via {g}"));
                }
                if !i.dns.is_empty() {
                    let d: Vec<String> = i.dns.iter().map(|d| d.to_string()).collect();
                    detail.push_str(&format!(", DNS {}", d.join(" ")));
                }
                if !i.mac.is_empty() {
                    detail.push_str(&format!(", {}", i.mac));
                }
                out.push(info(
                    &format!("{} {}", i.kind.label(), i.name),
                    &i.link_text(),
                    &detail,
                    false,
                ));
            }
        } else if self.load.is_some() {
            out.push(info("Reading the network", "", "", false));
        }
        let reach = internet_line(&self.checks);
        out.push(match (&reach, self.checks.is_empty()) {
            (Some(l), _) => info(
                "Internet reachable",
                "Yes",
                &format!("{l}, checked on port 53"),
                false,
            ),
            (None, true) => info(
                "Internet reachable",
                "Not checked",
                "Checks the router and its name server on port 53",
                false,
            ),
            (None, false) => info(
                "Internet reachable",
                "No",
                "The router or its name server did not answer on port 53",
                true,
            ),
        });
        out.push(row(
            "Wi-Fi",
            "",
            "Join, forget or disconnect a network",
            Act::OpenWifi,
        ));
        out.push(row(
            "Addressing",
            "",
            "Automatic or a fixed address",
            Act::OpenAddr,
        ));
        let host = self
            .snap
            .as_ref()
            .map(|s| s.hostname.clone())
            .unwrap_or_default();
        out.push(row(
            "Device name",
            &host,
            "The name of this box on the network",
            Act::OpenHost,
        ));
        out.push(row(
            "Test connection",
            "",
            "Link, address, router, name server and sources",
            Act::OpenTest,
        ));
        out.push(row("Back", "", "", Act::Close));
        out
    }

    pub(super) fn wifi_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for (i, a) in self.aps.iter().enumerate() {
            let value = if a.in_use {
                "Connected".to_string()
            } else if a.saved {
                "Saved".to_string()
            } else {
                format!("{}%", a.signal)
            };
            let lock = if a.secured { "Secured" } else { "Open" };
            out.push(row(
                &a.ssid,
                &value,
                &format!("{lock}, signal {}%", a.signal),
                Act::Pick(i),
            ));
        }
        if self.aps.is_empty() {
            let text = if self.scan.is_some() {
                "Looking for networks"
            } else {
                "No networks found"
            };
            out.push(info(text, "", "", false));
        }
        out.push(row("Scan again", "", "", Act::Rescan));
        out.push(row(
            "Hidden network",
            "",
            "Type the name of a network that is not listed",
            Act::Hidden,
        ));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    pub(super) fn net_rows(&self, ap: &WifiAp) -> Vec<Row> {
        let mut out = Vec::new();
        if ap.in_use {
            out.push(row("Disconnect", "", "Leave this network", Act::Disconnect));
        } else {
            out.push(row("Connect", "", "Use the saved password", Act::Connect));
        }
        if ap.saved {
            out.push(row("Forget", "", "Remove the saved password", Act::Forget));
        }
        out.push(row("Back", "", "", Act::Back));
        out
    }

    pub(super) fn addr_rows(&self) -> Vec<Row> {
        let mut out = vec![row(
            "Mode",
            if self.mode_static {
                "Manual"
            } else {
                "Automatic"
            },
            "Press to switch between automatic (DHCP) and manual",
            Act::ToggleMode,
        )];
        if self.mode_static {
            for (i, label) in FIELD_LABELS.iter().enumerate() {
                out.push(row(label, &self.fields[i], "", Act::Field(i)));
            }
        }
        out.push(row(
            "Apply",
            "",
            "You get 20 seconds to keep the change",
            Act::Apply,
        ));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    pub(super) fn test_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for c in &self.checks {
            out.push(Row {
                title: c.label.clone(),
                value: if c.ok { "OK" } else { "Failed" }.into(),
                detail: c.detail.clone(),
                error: !c.ok,
                act: None,
            });
        }
        if self.load.is_some() {
            out.push(info("Checking the link", "", "", false));
        }
        for (name, res) in &self.source_rows {
            out.push(match res {
                None => info(name, "Checking", "", false),
                Some((SourceState::Connected, _)) => info(name, "OK", "Source answered", false),
                Some((SourceState::Disabled, _)) => {
                    info(name, "Off", "Source is switched off", false)
                }
                Some((SourceState::SignedOut, _)) => info(name, "Failed", "Signed out", true),
                Some((SourceState::Unreachable, e)) => {
                    let err = e.clone().unwrap_or(ProviderError::Offline);
                    info(
                        name,
                        "Failed",
                        &network_failure_text(self.state.status(), &err, None),
                        true,
                    )
                }
                Some((SourceState::Checking, _)) => info(name, "Checking", "", false),
            });
        }
        out.push(row("Test again", "", "", Act::OpenTest));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    pub(super) fn first_actionable(&self) -> usize {
        self.rows()
            .iter()
            .position(|r| r.act.is_some())
            .unwrap_or(0)
    }

    pub(super) fn clamp_sel(&mut self) {
        let rows = self.rows();
        if rows.is_empty() {
            self.sel = 0;
            return;
        }
        self.sel = self.sel.min(rows.len() - 1);
        if rows[self.sel].act.is_none()
            && let Some(i) = rows.iter().position(|r| r.act.is_some())
        {
            self.sel = i;
        }
    }

    pub(super) fn move_sel(&mut self, down: bool) {
        let rows = self.rows();
        let mut i = self.sel as i32;
        loop {
            i += if down { 1 } else { -1 };
            if i < 0 || i as usize >= rows.len() {
                return;
            }
            if rows[i as usize].act.is_some() {
                self.sel = i as usize;
                return;
            }
        }
    }
}
