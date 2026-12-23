use tv_core::ssh_switch::{From, SshFacts, SshState, SshSwitch};

pub const WARNING: &str = "Anyone with your key can log in; turn off when done";
const KEPT: &str = "Turning SSH off keeps the keys on the box";
const UNKNOWN: &str = "Not known yet";

#[derive(Clone, Debug)]
pub struct SshInfo {
    pub state: SshState,
    pub facts: SshFacts,
    pub address: Option<String>,
}

impl SshInfo {
    pub fn load(switch: &SshSwitch) -> SshInfo {
        SshInfo {
            state: switch.read(),
            facts: switch.facts(),
            address: tv_remote::server::lan_ip().map(|ip| ip.to_string()),
        }
    }

    pub fn note(&self) -> &'static str {
        match (self.state.on, self.state.from) {
            (true, _) => WARNING,
            (false, From::Boot) => self.state.reason(),
            (false, _) => KEPT,
        }
    }

    pub fn keys_text(&self) -> String {
        match self.facts.keys {
            None => UNKNOWN.to_string(),
            Some(1) => "1 key".to_string(),
            Some(n) => format!("{n} keys"),
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{}, {}",
            self.address.as_deref().unwrap_or("No address"),
            self.keys_text()
        )
    }

    pub fn document(&self) -> String {
        let command = match &self.address {
            Some(a) => format!("ssh root@{a}"),
            None => "No address".to_string(),
        };
        format!(
            "SSH is {}\n{}\n\n{WARNING}\n{KEPT}\n\nConnect with\n{command}\n\nHost key fingerprint, check it on the first connection\n{}\n\nAuthorized keys\n{}",
            self.state.word(),
            self.state.reason(),
            self.facts.fingerprint.as_deref().unwrap_or(UNKNOWN),
            self.keys_text(),
        )
    }
}

pub fn run(switch: &SshSwitch, words: &[&str]) -> Result<String, String> {
    match words {
        [] | ["status"] | ["status", "--json"] => {}
        [word @ ("on" | "off")] => {
            switch
                .set(*word == "on")
                .map_err(|e| format!("cannot save the SSH switch: {e}"))?;
            log::info!("ssh switched {word} from the command line");
        }
        _ => return Err("usage: tvbench ssh [status [--json] | on | off]".to_string()),
    }
    let info = SshInfo::load(switch);
    if words.last() == Some(&"--json") {
        let json = serde_json::json!({
            "on": info.state.on,
            "reason": info.state.reason(),
            "address": info.address,
            "fingerprint": info.facts.fingerprint,
            "authorized_keys": info.facts.keys,
        });
        return Ok(format!("{json}\n"));
    }
    Ok(format!("{}\n", info.document()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_reports_and_switches_without_a_window() {
        let d = tempfile::tempdir().unwrap();
        let s = SshSwitch::new(d.path().join("ssh"), d.path().join("tvbench.env"));
        let text = run(&s, &["off"]).unwrap();
        assert!(text.starts_with("SSH is Off\nSet in Settings\n"), "{text}");
        let json = run(&s, &["status", "--json"]).unwrap();
        assert!(json.contains("\"on\":false"), "{json}");
        std::fs::write(d.path().join("tvbench.env"), "TVBENCH_SSH=off\n").unwrap();
        let forced = run(&s, &["on"]).unwrap();
        assert!(forced.starts_with("SSH is Off\nForced off"), "{forced}");
        assert!(run(&s, &["banana"]).is_err());
    }
}
