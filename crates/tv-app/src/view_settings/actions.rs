use glass_bench_core::settings::Value;
use glass_bench_widgets::settings::SettingsChange;
use tv_core::audio::settings::CHANNEL_CHOICES;

use crate::app::Env;
use crate::audio_control::Row as AudioRow;
use crate::subtitle_prefs::Row as SubRow;
use crate::view_home::{Outcome, SourceCmd};
use lumina_video_core::audio_policy::OutputPreference;

use super::model::ADD_SOURCE;
use super::{
    Change, Pref, SettingsView, deint_quality_from_index, mode_from_index, quality_from_index,
    scale_from_index,
};

fn truth(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

fn index(v: &Value) -> Option<usize> {
    match v {
        Value::Index(i) => Some(*i),
        _ => None,
    }
}

fn number(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

impl SettingsView {
    pub(super) fn apply_changes(&mut self, env: &mut Env) -> Outcome {
        let mut out = Outcome::None;
        for change in std::mem::take(&mut self.changes) {
            let next = match change {
                Change::Open(pref) => self.activate(pref, env),
                Change::Card { id, col } => self.card_press(&id, col),
                Change::Setting(SettingsChange::Changed { path, value }) => {
                    match self.pref_for(&path) {
                        Some(pref) => self.set_pref(pref, &value, env),
                        None => Outcome::None,
                    }
                }
                Change::Setting(SettingsChange::Run(path)) => self.run(&path, env),
                Change::Setting(_) => Outcome::None,
            };
            if matches!(out, Outcome::None) {
                out = next;
            }
        }
        out
    }

    fn card_press(&mut self, id: &str, col: usize) -> Outcome {
        let Some(row) = self.provider_ids.iter().position(|p| p == id) else {
            return Outcome::None;
        };
        self.select_source(glass_bench_core::focus::Focus { row, col })
    }

    fn run(&mut self, path: &str, env: &mut Env) -> Outcome {
        if path.ends_with(&format!("/{ADD_SOURCE}")) {
            return Outcome::Sources(SourceCmd::Add);
        }
        match self.pref_for(path) {
            Some(pref) => self.activate(pref, env),
            None => Outcome::None,
        }
    }

    fn set_pref(&mut self, pref: Pref, value: &Value, env: &mut Env) -> Outcome {
        match pref {
            Pref::Quality => {
                env.settings.quality = index(value).and_then(quality_from_index);
                if index(value) == Some(0) {
                    env.settings.quality = None;
                }
            }
            Pref::RenderScale => {
                env.settings.render_scale = index(value).and_then(scale_from_index);
            }
            Pref::ReducedMotion => env.settings.reduced = truth(value).unwrap_or(false),
            Pref::HighContrast => env.settings.high_contrast = truth(value).unwrap_or(false),
            Pref::Style => {
                let i = index(value)
                    .unwrap_or(0)
                    .min(crate::theme::STYLES.len() - 1);
                env.settings.style = crate::theme::STYLES[i].to_string();
            }
            Pref::DebugOverlay => env.settings.debug_overlay = truth(value).unwrap_or(false),
            Pref::KeyHints => env.settings.key_hints = truth(value).unwrap_or(true),
            Pref::Screensaver => {
                let n = super::idle_choices().len();
                env.settings.screensaver = index(value).unwrap_or(0).min(n - 1);
            }
            Pref::Overscan => env.settings.overscan = number(value).unwrap_or(0.0) as u32,
            #[cfg(feature = "os")]
            Pref::RefreshMatch => {
                env.settings.refresh_match =
                    tv_core::refresh::Match::from_index(index(value).unwrap_or(1))
            }
            Pref::Deinterlace => {
                env.settings.deinterlace.mode = mode_from_index(index(value).unwrap_or(1));
                return Outcome::DeinterlaceChanged;
            }
            Pref::DeinterlaceQuality => {
                env.settings.deinterlace.quality =
                    deint_quality_from_index(index(value).unwrap_or(0));
                return Outcome::DeinterlaceChanged;
            }
            Pref::GuideBackground => {
                env.settings.live.guide_background = truth(value).unwrap_or(true);
                return Outcome::LiveChanged;
            }
            Pref::GuideIdle => {
                env.settings.live.only_idle = truth(value).unwrap_or(true);
                return Outcome::LiveChanged;
            }
            Pref::GuideQuiet => {
                let n = crate::live_prefs::QUIET_CHOICES.len();
                env.settings.live.quiet = index(value).unwrap_or(0).min(n - 1);
                return Outcome::LiveChanged;
            }
            Pref::Subtitle(row) => return self.set_subtitle(row, value, env),
            Pref::Audio(row) => return self.set_audio(row, value, env),
            #[cfg(feature = "os")]
            Pref::StandbyFollowsTv => {
                let on = truth(value).unwrap_or(false);
                return match tv_core::cec::write_standby_follows_tv(
                    &crate::config::config_dir(),
                    on,
                ) {
                    Ok(()) => Outcome::None,
                    Err(e) => Outcome::Toast(format!("Cannot save that: {e}")),
                };
            }
            #[cfg(feature = "os")]
            Pref::Ssh => return self.set_ssh(truth(value), env),
            #[cfg(feature = "os")]
            Pref::OsSecurity if truth(value) != Some(env.os_updates.security_auto()) => {
                return self.activate(pref, env);
            }
            _ => {}
        }
        Outcome::None
    }

    #[cfg(feature = "os")]
    fn set_ssh(&mut self, wanted: Option<bool>, env: &mut Env) -> Outcome {
        let Some(switch) = env.ssh.as_ref() else {
            return Outcome::None;
        };
        let now = switch.read();
        let Some(on) = wanted.filter(|on| *on != now.on) else {
            return Outcome::None;
        };
        if env.from_phone {
            return Outcome::Toast("Use the TV remote to change SSH".into());
        }
        if now.from == tv_core::ssh_switch::From::Boot {
            return Outcome::Toast(now.reason().into());
        }
        let saved = switch.set(on);
        self.ssh = Some(crate::ssh_info::SshInfo::load(switch));
        match saved {
            Ok(()) => {
                log::info!("ssh switched {}", if on { "on" } else { "off" });
                Outcome::None
            }
            Err(e) => {
                log::error!("ssh switch not saved: {e}");
                Outcome::Toast(format!("Cannot save that: {e}"))
            }
        }
    }

    fn set_subtitle(&mut self, row: SubRow, value: &Value, env: &mut Env) -> Outcome {
        let s = &mut env.settings.subtitles;
        match row {
            SubRow::Size => s.size_index = index(value).unwrap_or(s.size_index),
            SubRow::Plate => s.plate = truth(value).unwrap_or(s.plate),
            SubRow::Opacity => s.opacity_index = index(value).unwrap_or(s.opacity_index),
            SubRow::Position => s.position_index = index(value).unwrap_or(s.position_index),
            SubRow::Delay => {
                if let Some(v) = number(value) {
                    s.delay_tenths = ((v * 10.0).round() as i32).clamp(-100, 100);
                }
            }
        }
        Outcome::SubtitlesChanged
    }

    fn set_audio(&mut self, row: AudioRow, value: &Value, env: &mut Env) -> Outcome {
        match row {
            AudioRow::Output => {
                if let Some(i) = index(value) {
                    env.audio.choose_output(i);
                }
            }
            AudioRow::Channels => {
                if let Some(c) = index(value).and_then(|i| CHANNEL_CHOICES.get(i)) {
                    env.audio.settings.channels = *c;
                    env.audio.refresh();
                }
            }
            AudioRow::Volume => {
                env.audio.settings.volume = number(value).unwrap_or(0.0).clamp(0.0, 100.0) as u32;
            }
            AudioRow::Mute => env.audio.settings.mute = truth(value).unwrap_or(false),
            AudioRow::Preference => {
                env.audio.preference = OutputPreference::from_index(index(value).unwrap_or(0));
            }
            AudioRow::Delay => {
                let limit = tv_core::audio::settings::DELAY_LIMIT_MS;
                env.audio.settings.delay_ms =
                    (number(value).unwrap_or(0.0) as i32).clamp(-limit, limit);
            }
            _ => return Outcome::None,
        }
        Outcome::AudioChanged
    }

    pub(super) fn activate(&mut self, pref: Pref, env: &mut Env) -> Outcome {
        match pref {
            Pref::Audio(row) => match row {
                AudioRow::TestSound => {
                    env.audio.test_sound();
                    Outcome::Toast("Playing a tone".into())
                }
                AudioRow::Receiver => {
                    env.audio.refresh_server();
                    env.audio.refresh();
                    Outcome::Toast("Audio outputs refreshed".into())
                }
                AudioRow::Passthrough => {
                    Outcome::Toast("Passthrough needs a later update, audio plays as PCM".into())
                }
                _ => Outcome::None,
            },
            Pref::Benchmark => {
                self.bench = crate::bench::last::LastRun::load();
                Outcome::Toast("Benchmark details refreshed".into())
            }
            Pref::ClearCache => match tv_core::store::clear_cache(&crate::config::config_dir()) {
                Ok(()) => Outcome::Toast("Cache cleared, settings and sources kept".into()),
                Err(e) => Outcome::Toast(format!("Cannot clear the cache: {e}")),
            },
            #[cfg(feature = "os")]
            Pref::Display => {
                self.hdmi = crate::hdmi_link::HdmiLink::load();
                Outcome::Toast("Display link refreshed".into())
            }
            #[cfg(feature = "os")]
            Pref::Network => Outcome::OpenNetwork,
            Pref::Metadata => Outcome::OpenMetadata,
            #[cfg(feature = "os")]
            Pref::PowerMenu => Outcome::OpenPower,
            Pref::Logs => Outcome::OpenLogs,
            Pref::Donate => Outcome::OpenAbout(crate::view_about::Page::Donate),
            Pref::SourceCode => Outcome::OpenAbout(crate::view_about::Page::Source),
            Pref::Licences => Outcome::OpenAbout(crate::view_about::Page::Licences),
            #[cfg(feature = "os")]
            Pref::SshDetails => Outcome::OpenAbout(crate::view_about::Page::Ssh),
            Pref::LiveTv => Outcome::OpenChannels,
            Pref::TunerStatus => Outcome::OpenTuner,
            Pref::TunerScan => Outcome::OpenScan,
            Pref::Updates => {
                if env.updates.is_webos() {
                    return match env.updates.press() {
                        Ok(m) | Err(m) => Outcome::Toast(m),
                    };
                }
                if env.updates.start() {
                    return Outcome::Toast("Checking for updates".into());
                }
                Outcome::Toast("No update address is set".into())
            }
            #[cfg(feature = "os")]
            Pref::OsCheck => {
                env.os_updates.cancel_confirm();
                match env.os_updates.check() {
                    Ok(()) => Outcome::Toast("Checking for updates".into()),
                    Err(e) => Outcome::Toast(e),
                }
            }
            #[cfg(feature = "os")]
            Pref::OsInstall => match env.os_updates.press_install() {
                Ok(crate::os_updates::InstallStep::NothingToInstall) => {
                    Outcome::Toast("Nothing to install, check for updates first".into())
                }
                Ok(crate::os_updates::InstallStep::Confirm) => {
                    Outcome::Toast("Press OK again to install the listed updates".into())
                }
                Ok(crate::os_updates::InstallStep::Started) => {
                    Outcome::Toast("Installing updates".into())
                }
                Err(e) => Outcome::Toast(e),
            },
            #[cfg(feature = "os")]
            Pref::OsRestart => match env.os_updates.restart() {
                Ok(()) => Outcome::Toast("Restarting".into()),
                Err(e) => Outcome::Toast(e),
            },
            #[cfg(feature = "os")]
            Pref::OsSecurity => match env.os_updates.toggle_security() {
                Ok(true) => Outcome::Toast("Turning on automatic security updates".into()),
                Ok(false) => Outcome::Toast("Turning off automatic security updates".into()),
                Err(e) => Outcome::Toast(e),
            },
            #[cfg(feature = "os")]
            Pref::OsResult => {
                env.os_updates.refresh();
                Outcome::Toast("Update result refreshed".into())
            }
            Pref::System => {
                self.system = crate::diag::SystemInfo::load();
                Outcome::Toast("System details refreshed".into())
            }
            #[cfg(feature = "os")]
            Pref::CecWake => {
                if env.cec.wake() {
                    Outcome::Toast("Wake sent to the TV".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                }
            }
            #[cfg(feature = "os")]
            Pref::CecActive => {
                if env.cec.make_active() {
                    env.cec.dump();
                    Outcome::Toast("Claimed the HDMI input".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                }
            }
            Pref::Remote => {
                if let Some(r) = &env.remote {
                    r.service.forget_all();
                    return Outcome::Toast("Paired phones forgotten".into());
                }
                Outcome::None
            }
            _ => Outcome::None,
        }
    }
}
