use tv_core::focus::Key;

use crate::app::Env;
use crate::settings_registry::CategoryId;
use crate::view_home::Outcome;

use super::{
    Pref, SettingsView, cycle_mode, cycle_quality, idle_choices, next_quality, next_render_scale,
};

impl SettingsView {
    pub(super) fn nudge(&mut self, key: Key, env: &mut Env) -> Outcome {
        let dir = if key == Key::Left { -1 } else { 1 };
        match self.current_pref() {
            Some(Pref::Subtitle(row)) => {
                env.settings.subtitles.adjust(row, dir);
                Outcome::SubtitlesChanged
            }
            Some(Pref::Audio(row)) => {
                if env.audio.adjust(row, dir) {
                    Outcome::AudioChanged
                } else {
                    Outcome::None
                }
            }
            _ => Outcome::None,
        }
    }

    pub(super) fn select(&mut self, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        if self.category() == CategoryId::Sources {
            return self.select_source(f);
        }
        let Some(pref) = self.rows.get(f.row).copied() else {
            return Outcome::None;
        };
        match pref {
            Pref::Quality => env.settings.quality = next_quality(env.settings.quality),
            Pref::RenderScale => {
                env.settings.render_scale = next_render_scale(env.settings.render_scale)
            }
            Pref::ReducedMotion => env.settings.reduced = !env.settings.reduced,
            Pref::HighContrast => env.settings.high_contrast = !env.settings.high_contrast,
            Pref::Screensaver => {
                env.settings.screensaver = (env.settings.screensaver + 1) % idle_choices().len()
            }
            Pref::Overscan => env.settings.overscan = (env.settings.overscan + 1) % 6,
            Pref::Subtitle(row) => {
                env.settings.subtitles.adjust(row, 1);
                return Outcome::SubtitlesChanged;
            }
            Pref::Audio(row) => {
                return match row {
                    crate::audio_control::Row::TestSound => {
                        env.audio.test_sound();
                        Outcome::Toast("Playing a tone".into())
                    }
                    crate::audio_control::Row::Receiver => {
                        env.audio.refresh_server();
                        env.audio.refresh();
                        Outcome::Toast("Audio outputs refreshed".into())
                    }
                    crate::audio_control::Row::Passthrough => Outcome::Toast(
                        "Passthrough needs a later update, audio plays as PCM".into(),
                    ),
                    _ => {
                        env.audio.cycle(row);
                        Outcome::AudioChanged
                    }
                };
            }
            Pref::KeyHints => env.settings.key_hints = !env.settings.key_hints,
            Pref::HdrOutput => env.settings.hdr_output = !env.settings.hdr_output,
            Pref::Deinterlace => {
                env.settings.deinterlace.mode = cycle_mode(env.settings.deinterlace.mode);
                return Outcome::DeinterlaceChanged;
            }
            Pref::DeinterlaceQuality => {
                env.settings.deinterlace.quality = cycle_quality(env.settings.deinterlace.quality);
                return Outcome::DeinterlaceChanged;
            }
            Pref::Benchmark => {
                self.bench = crate::bench::last::LastRun::load();
                return Outcome::Toast("Benchmark details refreshed".into());
            }
            Pref::ClearCache => {
                return match tv_core::store::clear_cache(&crate::config::config_dir()) {
                    Ok(()) => Outcome::Toast("Cache cleared, settings and sources kept".into()),
                    Err(e) => Outcome::Toast(format!("Cannot clear the cache: {e}")),
                };
            }
            #[cfg(feature = "os")]
            Pref::Display => {
                self.hdmi = crate::hdmi_link::HdmiLink::load();
                return Outcome::Toast("Display link refreshed".into());
            }
            #[cfg(feature = "os")]
            Pref::Network => return Outcome::OpenNetwork,
            Pref::Metadata => return Outcome::OpenMetadata,
            Pref::Logs => return Outcome::OpenLogs,
            Pref::LiveTv => return Outcome::OpenChannels,
            Pref::TunerStatus => return Outcome::OpenTuner,
            Pref::TunerScan => return Outcome::OpenScan,
            Pref::GuideBackground => {
                env.settings.live.guide_background = !env.settings.live.guide_background;
                return Outcome::LiveChanged;
            }
            Pref::GuideQuiet => {
                env.settings.live.cycle_quiet();
                return Outcome::LiveChanged;
            }
            Pref::GuideIdle => {
                env.settings.live.only_idle = !env.settings.live.only_idle;
                return Outcome::LiveChanged;
            }
            Pref::Updates => {
                if env.updates.is_webos() {
                    return match env.updates.press() {
                        Ok(m) | Err(m) => Outcome::Toast(m),
                    };
                }
                if env.updates.start() {
                    return Outcome::Toast("Checking for updates".into());
                }
                return Outcome::Toast("No update address is set".into());
            }
            #[cfg(feature = "os")]
            Pref::OsCheck => {
                env.os_updates.cancel_confirm();
                return match env.os_updates.check() {
                    Ok(()) => Outcome::Toast("Checking for updates".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            #[cfg(feature = "os")]
            Pref::OsInstall => {
                return match env.os_updates.press_install() {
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
                };
            }
            #[cfg(feature = "os")]
            Pref::OsRestart => {
                return match env.os_updates.restart() {
                    Ok(()) => Outcome::Toast("Restarting".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            #[cfg(feature = "os")]
            Pref::OsSecurity => {
                return match env.os_updates.toggle_security() {
                    Ok(true) => Outcome::Toast("Turning on automatic security updates".into()),
                    Ok(false) => Outcome::Toast("Turning off automatic security updates".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            #[cfg(feature = "os")]
            Pref::OsResult => {
                env.os_updates.refresh();
                return Outcome::Toast("Update result refreshed".into());
            }
            Pref::System => {
                self.system = crate::diag::SystemInfo::load();
                return Outcome::Toast("System details refreshed".into());
            }
            #[cfg(feature = "os")]
            Pref::CecWake => {
                return if env.cec.wake() {
                    Outcome::Toast("Wake sent to the TV".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                };
            }
            #[cfg(feature = "os")]
            Pref::CecActive => {
                return if env.cec.make_active() {
                    env.cec.dump();
                    Outcome::Toast("Claimed the HDMI input".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                };
            }
            Pref::Remote => {
                if let Some(r) = &env.remote {
                    r.service.forget_all();
                    return Outcome::Toast("Paired phones forgotten".into());
                }
            }
        }
        Outcome::None
    }

}
