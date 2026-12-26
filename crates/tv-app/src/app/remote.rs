use std::sync::Arc;

use glass_bench_core::focus::Key;
use tv_remote::{Command, RemoteKey, Service, Status};

use super::App;
use crate::playback::Phase;

#[derive(Clone)]
pub struct RemoteLink {
    pub service: Arc<Service>,
    pub url: String,
}

impl App {
    pub fn attach_remote(&mut self, link: RemoteLink) {
        link.service.on_command(crate::wake::notify);
        self.env.remote = Some(link);
    }

    pub fn pump_remote(&mut self) {
        let Some(link) = self.env.remote.clone() else {
            return;
        };
        for cmd in link.service.drain() {
            self.remote_command(cmd);
        }
        link.service.set_status(self.remote_status());
    }

    pub fn remote_status(&self) -> Status {
        Status {
            text_entry: self.text_entry_active(),
            playing: self
                .playback
                .session
                .as_ref()
                .is_some_and(|s| s.phase == Phase::Playing),
            volume: self.controls.volume,
            muted: self.controls.muted,
            stats: self.debug_osd.shown,
        }
    }

    pub fn remote_command(&mut self, cmd: Command) {
        self.env.from_phone = true;
        self.run_remote_command(cmd);
        self.env.from_phone = false;
    }

    fn run_remote_command(&mut self, cmd: Command) {
        match cmd {
            Command::Key { key } => match key {
                RemoteKey::Up => self.press(Key::Up),
                RemoteKey::Down => self.press(Key::Down),
                RemoteKey::Left => self.press(Key::Left),
                RemoteKey::Right => self.press(Key::Right),
                RemoteKey::Select => self.press(Key::Select),
                RemoteKey::Back => self.back_pressed(),
                RemoteKey::Home => self.remote_home(),
            },
            Command::Text { text } => {
                if self.setup_active() || self.playback.is_active() {
                    if self.setup_active() {
                        self.type_text(&text);
                    }
                    return;
                }
                if !self.in_search() {
                    self.open_tab(0);
                }
                self.type_text(&text);
            }
            Command::Backspace => self.backspace(),
            Command::PlayPause => {
                self.idle_activity();
                if self.playback.is_active() {
                    self.playback.player.toggle_pause();
                }
            }
            Command::Volume { delta } => {
                self.idle_activity();
                self.controls.volume = (self.controls.volume as i32 + delta).clamp(0, 100) as u32;
                self.playback.player.set_volume(self.controls.volume);
                self.adopt_player_volume_now();
            }
            Command::Mute => {
                self.idle_activity();
                self.controls.muted = !self.controls.muted;
                self.playback.player.set_muted(self.controls.muted);
                self.adopt_player_volume_now();
            }
            Command::Power => {
                #[cfg(feature = "os")]
                self.open_power_menu();
            }
            Command::Info => {
                self.idle_activity();
                self.toggle_info();
            }
            Command::Stats => {
                self.idle_activity();
                self.toggle_debug_osd();
            }
        }
    }

    pub fn media_command(&mut self, cmd: glass_bench_core::input::Command) {
        use glass_bench_core::input::Command as C;
        self.idle_activity();
        let phase = self.playback_phase();
        let playing = phase == Some(Phase::Playing);
        let paused = phase == Some(Phase::Paused);
        let seekable = (playing || paused) && !self.playback_is_live();
        match cmd {
            C::Play if paused => self.playback.player.toggle_pause(),
            C::Pause if playing => self.playback.player.toggle_pause(),
            C::PlayPause if playing || paused => self.playback.player.toggle_pause(),
            C::Stop if self.playback.is_active() => {
                self.playback.stop(&self.env.data);
                self.playing = None;
                self.controls.reset();
                self.refresh_home();
            }
            C::Rewind if seekable => self.playback.player.seek(-crate::overlay::SKIP_BACK_SECS),
            C::FastForward if seekable => {
                self.playback.player.seek(crate::overlay::SKIP_FORWARD_SECS)
            }
            C::ChannelUp => self.zap(1),
            C::ChannelDown => self.zap(-1),
            _ => {}
        }
    }

    pub fn use_remote_key_names(&mut self, names: crate::webos_input::Hints) {
        self.remote_names = Some(names);
    }

    pub fn save_state(&mut self) {
        self.env.audio.save();
    }

    fn remote_home(&mut self) {
        if self.setup_active() {
            return;
        }
        if self.playback.is_active() {
            self.back_pressed();
            return;
        }
        self.open_tab(1);
    }
}
