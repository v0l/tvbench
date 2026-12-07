use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub selected: bool,
    pub codec: Option<String>,
    pub channels: Option<u32>,
    pub default: bool,
    pub forced: bool,
    pub sdh: bool,
    pub unavailable: Option<String>,
}

pub fn atmos_core_suffix(codec: &str, title: Option<&str>) -> Option<&'static str> {
    lumina_video_core::audio_policy::label_suffix(
        lumina_video_core::audio_policy::AudioCodec::classify(codec),
        title,
    )
}

impl Track {
    pub fn new(id: i64, kind: &str) -> Track {
        Track {
            id,
            kind: kind.to_string(),
            lang: None,
            title: None,
            selected: false,
            codec: None,
            channels: None,
            default: false,
            forced: false,
            sdh: false,
            unavailable: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterMark {
    pub start_secs: f64,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QualityVariant {
    pub index: u32,
    pub bitrate: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Aspect {
    #[default]
    Fit,
    Fill,
    Stretch,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    Position(f64),
    Duration(f64),
    Paused(bool),
    Tracks(Vec<Track>),
    Chapters(Vec<ChapterMark>),
    Variants(Vec<QualityVariant>, Option<u32>),
    Buffering(i32),
    Ended { finished: bool },
    Exited,
    Failed(String),
}

pub trait Player {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String>;
    fn toggle_pause(&mut self);
    fn seek(&mut self, delta_secs: f64);
    fn set_audio(&mut self, id: i64);
    fn set_subtitle(&mut self, id: Option<i64>);
    fn stop(&mut self);
    fn poll(&mut self) -> Vec<PlayerEvent>;
    fn is_running(&self) -> bool;
    fn seek_to(&mut self, _secs: f64) {}
    fn set_volume(&mut self, _percent: u32) {}
    fn set_muted(&mut self, _muted: bool) {}
    fn set_speed(&mut self, _speed: f32) {}
    fn set_aspect(&mut self, _aspect: Aspect) {}
    fn set_variant(&mut self, _index: Option<u32>) {}
    fn embedded_subtitle(&self, _position_secs: f64) -> Option<String> {
        None
    }
}

pub const INPUT_CONF: &str = "LEFT seek -10\nRIGHT seek 10\nUP cycle audio\nDOWN cycle sub\nENTER cycle pause\nSPACE cycle pause\nESC quit\nBS quit\nq quit\n";

pub struct MpvIpc {
    bin: String,
    extra: Vec<String>,
    dir: Option<PathBuf>,
    connecting: Option<(PathBuf, Instant)>,
    child: Option<Child>,
    writer: Option<UnixStream>,
    events: Option<Receiver<PlayerEvent>>,
    request_id: u64,
}

pub fn mpv_available() -> bool {
    Command::new("mpv")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

impl MpvIpc {
    pub fn new() -> MpvIpc {
        let extra = std::env::var("TVBENCH_MPV_ARGS")
            .map(|s| s.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        MpvIpc::with_args(extra)
    }

    pub fn with_args(extra: Vec<String>) -> MpvIpc {
        MpvIpc {
            bin: std::env::var("TVBENCH_MPV").unwrap_or_else(|_| "mpv".into()),
            extra,
            dir: None,
            connecting: None,
            child: None,
            writer: None,
            events: None,
            request_id: 0,
        }
    }

    pub fn set_binary(&mut self, bin: &str) {
        self.bin = bin.to_string();
    }

    fn send(&mut self, command: Value) {
        self.request_id += 1;
        let msg = json!({ "command": command, "request_id": self.request_id });
        if let Some(w) = &mut self.writer {
            let mut line = msg.to_string();
            line.push('\n');
            let _ = w.write_all(line.as_bytes());
        }
    }

    fn attach(&mut self, stream: UnixStream) -> Result<(), String> {
        let reader = stream.try_clone().map_err(|e| e.to_string())?;
        self.writer = Some(stream);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                let Ok(line) = line else { break };
                if let Some(ev) = MpvIpc::parse_line(&line)
                    && tx.send(ev).is_err()
                {
                    return;
                }
            }
            let _ = tx.send(PlayerEvent::Exited);
        });
        self.events = Some(rx);
        for (i, prop) in ["time-pos", "duration", "pause", "track-list"]
            .iter()
            .enumerate()
        {
            self.send(json!(["observe_property", i as i64 + 1, prop]));
        }
        Ok(())
    }

    fn shutdown(&mut self, wait: bool) {
        if self.writer.is_some() {
            self.send(json!(["quit"]));
        }
        self.writer = None;
        self.events = None;
        self.connecting = None;
        let dir = self.dir.take();
        let Some(mut child) = self.child.take() else {
            if let Some(d) = dir {
                let _ = std::fs::remove_dir_all(d);
            }
            return;
        };
        let reap = move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
            if let Some(d) = dir {
                let _ = std::fs::remove_dir_all(d);
            }
        };
        if wait {
            reap();
        } else {
            std::thread::spawn(reap);
        }
    }

    fn parse_tracks(v: &Value) -> Vec<Track> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|t| Track {
                        id: t["id"].as_i64().unwrap_or(0),
                        kind: t["type"].as_str().unwrap_or("").to_string(),
                        lang: t["lang"].as_str().map(str::to_string),
                        title: t["title"].as_str().map(str::to_string),
                        selected: t["selected"].as_bool().unwrap_or(false),
                        codec: t["codec"].as_str().map(str::to_string),
                        channels: t["demux-channel-count"].as_u64().map(|c| c as u32),
                        default: t["default"].as_bool().unwrap_or(false),
                        forced: t["forced"].as_bool().unwrap_or(false),
                        sdh: false,
                        unavailable: None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn parse_line(line: &str) -> Option<PlayerEvent> {
        let v: Value = serde_json::from_str(line).ok()?;
        match v["event"].as_str()? {
            "property-change" => match v["name"].as_str()? {
                "time-pos" => v["data"].as_f64().map(PlayerEvent::Position),
                "duration" => v["data"].as_f64().map(PlayerEvent::Duration),
                "pause" => v["data"].as_bool().map(PlayerEvent::Paused),
                "track-list" => Some(PlayerEvent::Tracks(Self::parse_tracks(&v["data"]))),
                _ => None,
            },
            "end-file" => Some(PlayerEvent::Ended {
                finished: v["reason"].as_str() == Some("eof"),
            }),
            _ => None,
        }
    }
}

impl Default for MpvIpc {
    fn default() -> Self {
        Self::new()
    }
}

impl Player for MpvIpc {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        self.shutdown(false);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("tvbench-mpv-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let sock = dir.join("ipc.sock");
        let conf = dir.join("input.conf");
        std::fs::write(&conf, INPUT_CONF).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.bin);
        cmd.arg(format!("--input-ipc-server={}", sock.display()))
            .arg(format!("--input-conf={}", conf.display()))
            .arg("--no-input-default-bindings")
            .arg("--fullscreen")
            .arg("--no-terminal")
            .arg("--force-window=yes")
            .arg("--keep-open=no")
            .arg("--osd-level=1")
            .arg("--hwdec=auto-safe");
        if start_secs > 0 {
            cmd.arg(format!("--start={start_secs}"));
        }
        for a in &self.extra {
            cmd.arg(a);
        }
        cmd.arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(if e.kind() == std::io::ErrorKind::NotFound {
                    "mpv is not installed".to_string()
                } else {
                    e.to_string()
                });
            }
        };
        self.child = Some(child);
        self.dir = Some(dir);
        self.connecting = Some((sock, Instant::now()));
        Ok(())
    }

    fn toggle_pause(&mut self) {
        self.send(json!(["cycle", "pause"]));
    }

    fn seek(&mut self, delta_secs: f64) {
        self.send(json!(["seek", delta_secs, "relative"]));
    }

    fn set_audio(&mut self, id: i64) {
        self.send(json!(["set_property", "aid", id]));
    }

    fn set_subtitle(&mut self, id: Option<i64>) {
        match id {
            Some(i) => self.send(json!(["set_property", "sid", i])),
            None => self.send(json!(["set_property", "sid", "no"])),
        }
    }

    fn stop(&mut self) {
        self.shutdown(false);
    }

    fn poll(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        if let Some((sock, since)) = self.connecting.clone() {
            if let Ok(s) = UnixStream::connect(&sock) {
                self.connecting = None;
                if let Err(e) = self.attach(s) {
                    self.shutdown(false);
                    out.push(PlayerEvent::Failed(e));
                    return out;
                }
            } else if let Some(c) = &mut self.child
                && let Ok(Some(status)) = c.try_wait()
            {
                self.shutdown(false);
                out.push(PlayerEvent::Failed(format!(
                    "mpv exited early with {status}"
                )));
                return out;
            } else if since.elapsed() > Duration::from_secs(10) {
                self.shutdown(false);
                out.push(PlayerEvent::Failed(
                    "mpv did not open its control socket".into(),
                ));
                return out;
            }
        }
        if let Some(rx) = &self.events {
            while let Ok(e) = rx.try_recv() {
                out.push(e);
            }
        }
        if out.iter().any(|e| matches!(e, PlayerEvent::Exited)) {
            self.shutdown(false);
        }
        out
    }

    fn is_running(&self) -> bool {
        self.child.is_some()
    }
}

impl Drop for MpvIpc {
    fn drop(&mut self) {
        self.shutdown(true);
    }
}

#[derive(Default)]
pub struct FakePlayer {
    pub started: Vec<(String, u32)>,
    pub queue: Vec<PlayerEvent>,
    pub running: bool,
    pub actions: Vec<String>,
    pub subtitle_cues: Vec<(f64, f64, String)>,
}

pub struct SharedFake(pub std::sync::Arc<std::sync::Mutex<FakePlayer>>);

impl Player for SharedFake {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.0.lock().unwrap().start(url, start_secs)
    }
    fn toggle_pause(&mut self) {
        self.0.lock().unwrap().toggle_pause()
    }
    fn seek(&mut self, d: f64) {
        self.0.lock().unwrap().seek(d)
    }
    fn set_audio(&mut self, id: i64) {
        self.0.lock().unwrap().set_audio(id)
    }
    fn set_subtitle(&mut self, id: Option<i64>) {
        self.0.lock().unwrap().set_subtitle(id)
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().stop()
    }
    fn poll(&mut self) -> Vec<PlayerEvent> {
        self.0.lock().unwrap().poll()
    }
    fn is_running(&self) -> bool {
        self.0.lock().unwrap().is_running()
    }
    fn seek_to(&mut self, secs: f64) {
        self.0.lock().unwrap().seek_to(secs)
    }
    fn set_volume(&mut self, percent: u32) {
        self.0.lock().unwrap().set_volume(percent)
    }
    fn set_muted(&mut self, muted: bool) {
        self.0.lock().unwrap().set_muted(muted)
    }
    fn set_speed(&mut self, speed: f32) {
        self.0.lock().unwrap().set_speed(speed)
    }
    fn set_aspect(&mut self, aspect: Aspect) {
        self.0.lock().unwrap().set_aspect(aspect)
    }
    fn set_variant(&mut self, index: Option<u32>) {
        self.0.lock().unwrap().set_variant(index)
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.0.lock().unwrap().embedded_subtitle(position_secs)
    }
}

impl Player for FakePlayer {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.started.push((url.to_string(), start_secs));
        self.running = true;
        Ok(())
    }
    fn toggle_pause(&mut self) {
        self.actions.push("pause".into());
    }
    fn seek(&mut self, d: f64) {
        self.actions.push(format!("seek {d}"));
    }
    fn set_audio(&mut self, id: i64) {
        self.actions.push(format!("audio {id}"));
    }
    fn set_subtitle(&mut self, id: Option<i64>) {
        self.actions.push(format!("sub {id:?}"));
    }
    fn stop(&mut self) {
        self.running = false;
        self.actions.push("stop".into());
    }
    fn poll(&mut self) -> Vec<PlayerEvent> {
        let out = std::mem::take(&mut self.queue);
        if out.iter().any(|e| {
            matches!(
                e,
                PlayerEvent::Ended { .. } | PlayerEvent::Exited | PlayerEvent::Failed(_)
            )
        }) {
            self.running = false;
        }
        out
    }
    fn is_running(&self) -> bool {
        self.running
    }
    fn seek_to(&mut self, secs: f64) {
        self.actions.push(format!("seek_to {secs}"));
    }
    fn set_volume(&mut self, percent: u32) {
        self.actions.push(format!("volume {percent}"));
    }
    fn set_muted(&mut self, muted: bool) {
        self.actions.push(format!("muted {muted}"));
    }
    fn set_speed(&mut self, speed: f32) {
        self.actions.push(format!("speed {speed}"));
    }
    fn set_aspect(&mut self, aspect: Aspect) {
        self.actions.push(format!("aspect {aspect:?}"));
    }
    fn set_variant(&mut self, index: Option<u32>) {
        self.actions.push(format!("variant {index:?}"));
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.subtitle_cues
            .iter()
            .find(|(s, e, _)| position_secs >= *s && position_secs < *e)
            .map(|(_, _, t)| t.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpv_event_lines_parse() {
        assert_eq!(
            MpvIpc::parse_line(
                r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#
            ),
            Some(PlayerEvent::Position(12.5))
        );
        assert_eq!(
            MpvIpc::parse_line(r#"{"event":"property-change","id":3,"name":"pause","data":true}"#),
            Some(PlayerEvent::Paused(true))
        );
        assert_eq!(
            MpvIpc::parse_line(r#"{"event":"end-file","reason":"eof"}"#),
            Some(PlayerEvent::Ended { finished: true })
        );
        assert_eq!(
            MpvIpc::parse_line(r#"{"event":"end-file","reason":"quit"}"#),
            Some(PlayerEvent::Ended { finished: false })
        );
        assert_eq!(MpvIpc::parse_line("not json"), None);
        assert_eq!(MpvIpc::parse_line(r#"{"event":"idle"}"#), None);
        let t = MpvIpc::parse_line(
            r#"{"event":"property-change","name":"track-list","data":[{"id":1,"type":"audio","lang":"eng","selected":true},{"id":2,"type":"audio","lang":"jpn","selected":false}]}"#,
        );
        match t {
            Some(PlayerEvent::Tracks(v)) => {
                assert_eq!(v.len(), 2);
                assert!(v[0].selected && !v[1].selected);
                assert_eq!(v[1].lang.as_deref(), Some("jpn"));
            }
            other => panic!("{other:?}"),
        }
    }
}
