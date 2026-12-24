use crate::app::Env;
use crate::settings_registry::CategoryId;

use super::{Pref, SettingsView, idle_label, quality_label, render_scale_label};

impl SettingsView {
    pub fn summary_of(&self, id: CategoryId, env: &Env) -> String {
        match id {
            CategoryId::Sources => match self.provider_ids.len() {
                0 => "None added yet".to_string(),
                n => tv_core::count::counted(n, "source"),
            },
            CategoryId::Picture => format!(
                "Quality {}, HDR {}",
                quality_label(env.settings.quality).to_lowercase(),
                if env.settings.hdr_output {
                    "auto"
                } else {
                    "off"
                }
            ),
            CategoryId::Sound => env.audio.summary(),
            CategoryId::Subtitles => format!(
                "{} px, plate {}",
                env.settings.subtitles.size() as u32,
                if env.settings.subtitles.plate {
                    "on"
                } else {
                    "off"
                }
            ),
            CategoryId::Accessibility => {
                let on: Vec<&str> = [
                    (env.settings.reduced, "reduced motion"),
                    (env.settings.high_contrast, "high contrast"),
                    (env.settings.key_hints, "key hints"),
                ]
                .iter()
                .filter(|(v, _)| *v)
                .map(|(_, n)| *n)
                .collect();
                match on.as_slice() {
                    [] => "All off".to_string(),
                    [one] => format!("{}{} on", one[..1].to_uppercase(), &one[1..]),
                    _ => format!("{} on", on.len()),
                }
            }
            CategoryId::RemoteNetwork => {
                let net = if env.network.is_up() {
                    "Connected"
                } else {
                    "No network"
                };
                match &env.remote {
                    Some(r) => format!("{net}, phone code {}", r.service.code()),
                    None => net.to_string(),
                }
            }
            CategoryId::SystemUpdates => format!(
                "{}, up {}",
                env.updates.value_label(),
                self.system.uptime_label()
            ),
        }
    }

    pub(super) fn metadata_summary(env: &Env) -> String {
        match crate::data::metadata_enricher(&crate::config::config_dir()) {
            Some(m) => {
                let on = env
                    .data
                    .registry
                    .entries()
                    .iter()
                    .filter(|e| m.mode(&e.id) != tv_core::metadata::Mode::Off)
                    .count();
                if on == 0 {
                    "Off".to_string()
                } else {
                    format!("On for {on}")
                }
            }
            None => "Off".to_string(),
        }
    }

    pub fn value_of(&self, pref: Pref, env: &Env) -> String {
        self.data_of(pref, env).1
    }

    pub fn hint_of(&self, pref: Pref, env: &Env) -> String {
        self.data_of(pref, env).2
    }

    pub(super) fn data(&self, pref: Pref, env: &Env) -> (String, String, String) {
        let (_, value, hint) = self.data_of(pref, env);
        (pref.label().to_string(), value, hint)
    }

    fn data_of(&self, pref: Pref, env: &Env) -> (String, String, String) {
        let s = String::from;
        match pref {
            Pref::Version => (
                s("Version"),
                s(env!("CARGO_PKG_VERSION")),
                format!("Build {}", crate::logging::git_sha()),
            ),
            Pref::Donate => (
                s("Donate with Bitcoin"),
                s("Open"),
                tv_core::about::DONATE_ADDRESS.to_string(),
            ),
            Pref::SourceCode => (
                s("Source code"),
                s("Open"),
                tv_core::about::REPO_URL.to_string(),
            ),
            Pref::Licences => (
                s("Licences"),
                s("Open"),
                format!("{} and the parts tvbench uses", tv_core::about::LICENCE_ID),
            ),
            Pref::Benchmark => {
                let (v, h) = match &self.bench {
                    Some(b) => (b.headline.clone(), b.path.clone()),
                    None => (
                        "No run yet".to_string(),
                        "Run tvbench --bench over ssh, see docs/benchmark.md".to_string(),
                    ),
                };
                (s("Benchmark"), v, h)
            }
            Pref::Logs => (
                s("Logs"),
                s("Open"),
                s("Where the log file is, how much it records, and its last lines"),
            ),
            #[cfg(feature = "share")]
            Pref::ShareSources => (
                s("Share sources"),
                s("Open"),
                s("Send this device's sources to another of your devices, or take theirs"),
            ),
            Pref::ClearCache => (
                s("Clear cache"),
                s("Select to clear"),
                s(
                    "Empties the channel books, guide and artwork index. Sources, settings and passwords are kept",
                ),
            ),
            Pref::System => {
                let base = format!("{}. {}", self.system.hint(), env.ladder.diag());
                #[cfg(feature = "os")]
                let hint = match &self.hdmi {
                    Some(l) => format!("{base}. link {}", l.summary()),
                    None => base,
                };
                #[cfg(not(feature = "os"))]
                let hint = base;
                (s("System"), self.system.uptime_label(), hint)
            }
            #[cfg(feature = "os")]
            Pref::CecWake => (
                s("HDMI control (CEC)"),
                s("Send wake now"),
                env.cec.summary(),
            ),
            #[cfg(feature = "os")]
            Pref::CecActive => (
                s("HDMI input"),
                s("Make active source"),
                s("Tell the TV to switch to this box"),
            ),
            #[cfg(feature = "os")]
            Pref::Display => {
                let link = self.hdmi.as_ref();
                (
                    s("Display link"),
                    link.map(|l| l.value_label()).unwrap_or_default(),
                    link.map(|l| l.hint()).unwrap_or_default(),
                )
            }
            Pref::LiveTv => (
                s("Live TV"),
                s("Open"),
                s("Channels with now and next, signal while you pick"),
            ),
            Pref::TunerScan => (
                s("Scan for channels"),
                s("Open"),
                s("Tune through the chosen network, see progress, stop and carry on later"),
            ),
            Pref::TunerStatus => (
                s("Tuner"),
                s("Open"),
                s("Each frontend: type, lock, level, quality and who is using it"),
            ),
            Pref::Metadata => (
                s("Metadata services"),
                Self::metadata_summary(env),
                s(
                    "Posters, plots and cast for sources with none. Off until you add a key and switch a source on",
                ),
            ),
            Pref::GuideBackground => (
                s("Guide in the background"),
                if env.settings.live.guide_background {
                    s("On")
                } else {
                    s("Off")
                },
                s("Read the programme guide from the air while nobody is watching"),
            ),
            Pref::GuideQuiet => (
                s("Guide quiet hours"),
                env.settings.live.quiet_label(),
                s("No background tuning during these hours"),
            ),
            Pref::GuideIdle => (
                s("Guide only when idle"),
                if env.settings.live.only_idle {
                    s("On")
                } else {
                    s("Off")
                },
                s("Wait until nobody has pressed a key for a while"),
            ),
            #[cfg(feature = "os")]
            Pref::Network => (
                s("Network"),
                s("Open"),
                tv_core::netstatus::summary(&env.network_state, None),
            ),
            Pref::Updates => (s("Updates"), env.updates.value_label(), env.updates.hint()),
            #[cfg(feature = "os")]
            Pref::OsCheck => (
                s("Check for updates"),
                env.os_updates.check_value(),
                env.os_updates.check_hint(),
            ),
            #[cfg(feature = "os")]
            Pref::OsInstall => (
                s("Install updates"),
                env.os_updates.install_value(),
                env.os_updates.install_hint(),
            ),
            #[cfg(feature = "os")]
            Pref::OsRestart => (
                s("Restart to finish"),
                env.os_updates.restart_value(),
                env.os_updates.restart_hint(),
            ),
            #[cfg(feature = "os")]
            Pref::OsSecurity => (
                s("Install security updates automatically"),
                env.os_updates.security_value(),
                env.os_updates.security_hint(),
            ),
            #[cfg(feature = "os")]
            Pref::OsResult => (
                s("Last update result"),
                env.os_updates.result_value(),
                env.os_updates.result_hint(),
            ),
            Pref::Quality => (
                s("Quality"),
                match env.settings.quality {
                    Some(_) => quality_label(env.settings.quality).to_string(),
                    None => env.ladder.row_value(),
                },
                s("Auto steps down when frames are late. Edges stay smooth at every level"),
            ),
            Pref::RenderScale => (
                s("Render scale"),
                match env.settings.render_scale {
                    Some(_) => render_scale_label(env.settings.render_scale).to_string(),
                    None if env.ladder.render_scale < 1.0 => format!(
                        "Auto: {} percent",
                        (env.ladder.render_scale * 100.0).round() as u32
                    ),
                    None => s("Auto: 100 percent"),
                },
                s(
                    "Auto lowers the scale only after every quality level is spent. A lower scale is softer",
                ),
            ),
            Pref::ReducedMotion => (
                s("Reduced motion"),
                if env.settings.reduced {
                    s("On")
                } else {
                    s("Off")
                },
                s("Fades only, no scale or drift"),
            ),
            Pref::HighContrast => (
                s("High contrast"),
                if env.settings.high_contrast {
                    s("On")
                } else {
                    s("Off")
                },
                s("Stronger text, solid panels and a bold focus ring"),
            ),
            Pref::Screensaver => (
                s("Screensaver"),
                idle_label(env.settings.screensaver),
                s("Slow backdrops after the box sits idle"),
            ),
            Pref::Style => (
                s("Style"),
                super::style_label(&env.settings.style),
                s("Colours, corners and surfaces of every screen"),
            ),
            Pref::Deinterlace => (
                s("Deinterlacing"),
                env.settings.deinterlace.mode.label().to_string(),
                s(
                    "Auto removes combing from interlaced channels and files and plays them at the field rate",
                ),
            ),
            Pref::DeinterlaceQuality => (
                s("Deinterlacing quality"),
                env.settings.deinterlace.quality.label().to_string(),
                s(
                    "Automatic uses the motion adaptive filter and drops to bob when the GPU is too slow",
                ),
            ),
            #[cfg(feature = "os")]
            Pref::PowerMenu => (
                s("Power"),
                s("Open"),
                s("Turn off, restart, TV standby, TV on, restart the app"),
            ),
            #[cfg(feature = "os")]
            Pref::StandbyFollowsTv => (
                s("Turn off with the TV"),
                s(if super::standby_follows_tv() {
                    "On"
                } else {
                    "Off"
                }),
                s("Shut the box down when the TV goes to standby"),
            ),
            #[cfg(feature = "os")]
            Pref::Ssh => {
                let (value, hint) = self
                    .ssh
                    .as_ref()
                    .map(|i| (i.state.word(), i.note()))
                    .unwrap_or(("Unknown", ""));
                (s("SSH"), s(value), s(hint))
            }
            #[cfg(feature = "os")]
            Pref::SshDetails => (
                s("SSH connection"),
                s(super::model::OPEN_WORD),
                self.ssh.as_ref().map(|i| i.summary()).unwrap_or_default(),
            ),
            #[cfg(feature = "os")]
            Pref::Power => {
                let (value, hint) = env
                    .power
                    .as_ref()
                    .map(|p| p.status())
                    .unwrap_or_else(|| (s("Unknown"), String::new()));
                (s("Power supply"), value, hint)
            }
            #[cfg(feature = "os")]
            Pref::RefreshMatch => (
                s("Match refresh rate"),
                env.settings.refresh_match.label().to_string(),
                s(
                    "Auto switches the TV to a refresh rate that fits the video, such as 50 Hz for 25 fps channels, when the TV offers one at the same size or larger",
                ),
            ),
            Pref::KeyHints => (
                s("Key hints"),
                if env.settings.key_hints {
                    s("On")
                } else {
                    s("Off")
                },
                s("Show the keys you can press at the bottom of the screen"),
            ),
            Pref::DebugOverlay => (
                s("Debug overlay at start"),
                s(if env.settings.debug_overlay {
                    "On"
                } else {
                    "Off"
                }),
                s(
                    "Frame times, buffers and network rate. F3 or the Red button shows it at any time",
                ),
            ),
            Pref::Overscan => (
                s("Safe area margin"),
                format!("{} percent", env.settings.overscan),
                s("Pulls content in from the screen edge"),
            ),
            Pref::Remote => {
                let pairing = env
                    .remote
                    .as_ref()
                    .map(crate::view_about::RemotePairing::read);
                (
                    s("Phone remote"),
                    pairing
                        .as_ref()
                        .map(|r| r.paired_text())
                        .unwrap_or_default(),
                    s("Shows a code to scan with your phone"),
                )
            }
            Pref::Audio(row) => (s(row.label()), env.audio.value(row), env.audio.hint(row)),
            Pref::Subtitle(row) => (
                s(row.label()),
                env.settings.subtitles.value(row),
                s(row.hint()),
            ),
        }
    }
}
