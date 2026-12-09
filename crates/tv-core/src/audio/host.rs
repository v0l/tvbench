use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    PipeWire,
    Pulse,
}

impl Server {
    pub fn name(self) -> &'static str {
        match self {
            Server::PipeWire => "PipeWire",
            Server::Pulse => "PulseAudio",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub os: Os,
    pub server: Option<Server>,
    pub raw_chosen: bool,
}

impl Host {
    pub fn kiosk() -> Host {
        Host {
            os: Os::Linux,
            server: None,
            raw_chosen: false,
        }
    }

    pub fn detect() -> Host {
        let os = Os::current();
        let server = match std::env::var("TVBENCH_AUDIO_SERVER").ok().as_deref() {
            Some("none") => None,
            Some("pipewire") => Some(Server::PipeWire),
            Some("pulse") => Some(Server::Pulse),
            _ if os == Os::Linux => {
                let runtime = std::env::var_os("XDG_RUNTIME_DIR");
                detect_server(runtime.as_deref().map(Path::new))
            }
            _ => None,
        };
        Host {
            os,
            server,
            raw_chosen: false,
        }
    }

    pub fn uses_system_default(&self) -> bool {
        self.os != Os::Linux || self.server.is_some()
    }
}

pub fn detect_server(runtime_dir: Option<&Path>) -> Option<Server> {
    let dir = runtime_dir?;
    let pipewire = dir.join("pipewire-0").exists();
    let pulse = dir.join("pulse").join("native").exists();
    if pipewire {
        Some(Server::PipeWire)
    } else if pulse {
        Some(Server::Pulse)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_pipewire_or_pulse_socket_in_the_runtime_dir_is_a_sound_server() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect_server(Some(dir.path())), None);
        assert_eq!(detect_server(None), None);
        fs::create_dir_all(dir.path().join("pulse")).unwrap();
        fs::write(dir.path().join("pulse/native"), "").unwrap();
        assert_eq!(detect_server(Some(dir.path())), Some(Server::Pulse));
        fs::write(dir.path().join("pipewire-0"), "").unwrap();
        assert_eq!(detect_server(Some(dir.path())), Some(Server::PipeWire));
    }

    #[test]
    fn only_a_bare_linux_box_plays_straight_to_alsa() {
        assert!(!Host::kiosk().uses_system_default());
        let mut h = Host::kiosk();
        h.server = Some(Server::PipeWire);
        assert!(h.uses_system_default());
        for os in [Os::Mac, Os::Windows] {
            let h = Host {
                os,
                server: None,
                raw_chosen: false,
            };
            assert!(h.uses_system_default());
        }
    }
}
