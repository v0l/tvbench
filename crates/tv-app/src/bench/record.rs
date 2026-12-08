use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::model::{CSV_HEADER, FORMAT_VERSION, FrameRec, Marker, Meta, RunFile, csv_row};
use super::summary;
use super::sysinfo::{Sample, sources_note};

pub const CHECKPOINT_SECS: f64 = 10.0;
pub const RING_FRAMES: usize = 400_000;
pub const DEFAULT_DIR: &str = "/data/tvbench/bench";

pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("TVBENCH_BENCH_DIR") {
        return PathBuf::from(d);
    }
    let data = Path::new("/data/tvbench");
    if data.is_dir() {
        return PathBuf::from(DEFAULT_DIR);
    }
    crate::config::config_dir().join("bench")
}

pub struct Recorder {
    json: PathBuf,
    csv: PathBuf,
    meta: Meta,
    frames: VecDeque<FrameRec>,
    unwritten: usize,
    dropped_from_ring: u64,
    total_frames: u64,
    markers: Vec<Marker>,
    samples: Vec<Sample>,
    next_checkpoint: f64,
    csv_started: bool,
    ring: usize,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

impl Recorder {
    pub fn new(dir: &Path, mut meta: Meta, unix: u64) -> std::io::Result<Recorder> {
        std::fs::create_dir_all(dir)?;
        meta.version = FORMAT_VERSION;
        meta.started_unix = unix;
        let json = dir.join(format!("bench-{unix}.json"));
        let csv = dir.join(format!("bench-{unix}.csv"));
        Ok(Recorder {
            json,
            csv,
            meta,
            frames: VecDeque::new(),
            unwritten: 0,
            dropped_from_ring: 0,
            total_frames: 0,
            markers: Vec::new(),
            samples: Vec::new(),
            next_checkpoint: CHECKPOINT_SECS,
            csv_started: false,
            ring: RING_FRAMES,
        })
    }

    pub fn with_ring(mut self, frames: usize) -> Recorder {
        self.ring = frames.max(1);
        self
    }

    pub fn json_path(&self) -> &Path {
        &self.json
    }

    pub fn csv_path(&self) -> &Path {
        &self.csv
    }

    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    pub fn meta_mut(&mut self) -> &mut Meta {
        &mut self.meta
    }

    pub fn step_count(&self) -> usize {
        self.markers.len()
    }

    pub fn begin_step(&mut self, name: &str, t: f64) {
        self.markers.push(Marker {
            name: name.to_string(),
            t,
            frame: self.total_frames,
        });
    }

    pub fn frame(&mut self, mut f: FrameRec) {
        f.i = self.total_frames;
        f.step = self.markers.len().saturating_sub(1) as u32;
        self.total_frames += 1;
        if self.frames.len() >= self.ring {
            let _ = self.write_csv();
            self.frames.pop_front();
            self.dropped_from_ring += 1;
        }
        self.frames.push_back(f);
        self.unwritten += 1;
    }

    pub fn sample(&mut self, s: Sample) {
        self.samples.push(s);
    }

    pub fn checkpoint_due(&self, t: f64) -> bool {
        t >= self.next_checkpoint
    }

    pub fn checkpoint_if_due(&mut self, t: f64) -> bool {
        if !self.checkpoint_due(t) {
            return false;
        }
        self.next_checkpoint = t + CHECKPOINT_SECS;
        let _ = self.write(false);
        true
    }

    fn write_csv(&mut self) -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.csv)?;
        let mut buf = String::new();
        if !self.csv_started {
            buf.push_str(CSV_HEADER);
            buf.push('\n');
            self.csv_started = true;
        }
        let start = self.frames.len() - self.unwritten.min(self.frames.len());
        for fr in self.frames.iter().skip(start) {
            buf.push_str(&csv_row(fr));
            buf.push('\n');
        }
        f.write_all(buf.as_bytes())?;
        self.unwritten = 0;
        Ok(())
    }

    fn snapshot(&self, complete: bool) -> RunFile {
        let frames: Vec<FrameRec> = self.frames.iter().cloned().collect();
        let mut meta = self.meta.clone();
        if self.dropped_from_ring > 0 {
            meta.notes.push(format!(
                "the ring kept the last {} frames, {} older frames are only in the csv",
                self.ring, self.dropped_from_ring
            ));
        }
        let summary = if frames.is_empty() {
            None
        } else {
            Some(summary::summarise(
                &meta,
                &frames,
                &self.markers,
                &self.samples,
            ))
        };
        RunFile {
            sources: sources_note(&self.samples),
            meta,
            complete,
            frames_recorded: self.total_frames,
            markers: self.markers.clone(),
            samples: self.samples.clone(),
            summary,
        }
    }

    pub fn write(&mut self, complete: bool) -> std::io::Result<()> {
        self.write_csv()?;
        let run = self.snapshot(complete);
        let text = serde_json::to_string(&run).map_err(std::io::Error::other)?;
        write_atomic(&self.json, text.as_bytes())
    }

    pub fn finish(mut self) -> std::io::Result<RunFile> {
        self.write(true)?;
        Ok(self.snapshot(true))
    }
}

pub fn last_run(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stamp) = name
            .strip_prefix("bench-")
            .and_then(|n| n.strip_suffix(".json"))
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| stamp > *b) {
            best = Some((stamp, e.path()));
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model;

    fn meta() -> Meta {
        Meta {
            scenario: "menus".into(),
            interval_ms: 8.33,
            refresh_hz: 120.0,
            ..Meta::default()
        }
    }

    fn fr(total: f32) -> FrameRec {
        FrameRec {
            total_ms: total,
            quality: "high".into(),
            ..FrameRec::default()
        }
    }

    #[test]
    fn a_killed_run_leaves_the_checkpointed_frames_readable() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::new(dir.path(), meta(), 1000).unwrap();
        r.begin_step("home_idle", 0.0);
        for i in 0..50 {
            r.frame(fr(4.0 + i as f32 * 0.1));
        }
        assert!(!r.checkpoint_if_due(9.9));
        assert!(!r.json_path().exists());
        assert!(r.checkpoint_if_due(10.0));
        for _ in 0..30 {
            r.frame(fr(5.0));
        }
        let json = r.json_path().to_path_buf();
        drop(r);
        let (run, frames) = model::load(&json).unwrap();
        assert!(!run.complete);
        assert_eq!(run.frames_recorded, 50);
        assert_eq!(frames.len(), 50);
        assert_eq!(run.markers[0].name, "home_idle");
        assert!(run.summary.is_some());
    }

    #[test]
    fn finishing_writes_both_files_with_every_frame_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::new(dir.path(), meta(), 2000).unwrap();
        r.begin_step("a", 0.0);
        for _ in 0..10 {
            r.frame(fr(3.0));
        }
        r.checkpoint_if_due(11.0);
        for _ in 0..10 {
            r.frame(fr(3.0));
        }
        r.sample(Sample {
            t: 1.0,
            ..Sample::default()
        });
        let json = r.json_path().to_path_buf();
        let run = r.finish().unwrap();
        assert!(run.complete);
        let (back, frames) = model::load(&json).unwrap();
        assert!(back.complete);
        assert_eq!(frames.len(), 20);
        assert_eq!(
            frames.iter().map(|f| f.i).collect::<Vec<_>>(),
            (0..20).collect::<Vec<_>>()
        );
        assert_eq!(back.samples.len(), 1);
        assert_eq!(back.meta.version, FORMAT_VERSION);
        assert!(
            json.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bench-2000")
        );
    }

    #[test]
    fn the_ring_bounds_memory_but_the_csv_keeps_every_frame() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::new(dir.path(), meta(), 3000)
            .unwrap()
            .with_ring(5);
        r.begin_step("a", 0.0);
        for _ in 0..4 {
            r.frame(fr(1.0));
        }
        r.checkpoint_if_due(10.0);
        for _ in 0..8 {
            r.frame(fr(2.0));
        }
        let json = r.json_path().to_path_buf();
        let run = r.finish().unwrap();
        assert_eq!(run.frames_recorded, 12);
        assert!(run.meta.notes.iter().any(|n| n.contains("ring")));
        let (_, frames) = model::load(&json).unwrap();
        assert!(frames.len() >= 9 && frames.len() <= 12, "{}", frames.len());
        assert_eq!(frames.last().unwrap().i, 11);
    }

    #[test]
    fn the_newest_run_in_a_dir_is_found() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(last_run(dir.path()), None);
        for stamp in [5u64, 300, 20] {
            std::fs::write(dir.path().join(format!("bench-{stamp}.json")), "{}").unwrap();
        }
        std::fs::write(dir.path().join("bench-9999.csv"), "").unwrap();
        assert!(last_run(dir.path()).unwrap().ends_with("bench-300.json"));
    }
}
