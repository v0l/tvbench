use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{Demuxer, MediaInfo, Packet};

pub const READ_AHEAD_PACKETS: usize = 8192;
pub const READ_AHEAD_BYTES: usize = 32 << 20;
const REPORT_EVERY: Duration = Duration::from_secs(5);

enum Cmd {
    Seek(u64, f64),
    Audio(u64, i64),
}

type Item = (u64, Result<Option<Packet>, String>);

#[derive(Default)]
struct Fill {
    bytes: usize,
    read: u64,
    closed: bool,
}

type Gauge = Arc<(Mutex<Fill>, Condvar)>;

fn size_of(item: &Result<Option<Packet>, String>) -> usize {
    match item {
        Ok(Some(p)) => p.chunk.data.len(),
        _ => 0,
    }
}

pub struct ThreadedDemuxer {
    info: MediaInfo,
    epoch: u64,
    cmds: Sender<Cmd>,
    out: Receiver<Item>,
    gauge: Gauge,
    peeked: Option<Result<Option<Packet>, String>>,
    gone: bool,
    starved: u64,
    reported: Instant,
}

fn wait_for_room(gauge: &Gauge) -> bool {
    let (lock, cv) = &**gauge;
    let mut fill = lock.lock().unwrap_or_else(|e| e.into_inner());
    while fill.bytes >= READ_AHEAD_BYTES && !fill.closed {
        fill = cv
            .wait_timeout(fill, Duration::from_millis(20))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    !fill.closed
}

fn run(mut d: Box<dyn Demuxer>, cmds: Receiver<Cmd>, out: SyncSender<Item>, gauge: Gauge) {
    let mut epoch = 0;
    let mut done = false;
    loop {
        let cmd = if done {
            match cmds.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            match cmds.try_recv() {
                Ok(c) => Some(c),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        if let Some(cmd) = cmd {
            let (g, r) = match cmd {
                Cmd::Seek(g, secs) => (g, d.seek(secs)),
                Cmd::Audio(g, id) => (g, d.select_audio(id)),
            };
            epoch = g;
            done = false;
            if let Err(e) = r {
                done = true;
                if out.send((epoch, Err(e))).is_err() {
                    return;
                }
            }
            continue;
        }
        if !wait_for_room(&gauge) {
            return;
        }
        let item = d.next();
        done = !matches!(item, Ok(Some(_)));
        {
            let mut fill = gauge.0.lock().unwrap_or_else(|e| e.into_inner());
            fill.bytes += size_of(&item);
            fill.read += size_of(&item) as u64;
        }
        if out.send((epoch, item)).is_err() {
            return;
        }
    }
}

impl ThreadedDemuxer {
    pub fn spawn(inner: Box<dyn Demuxer>) -> ThreadedDemuxer {
        let info = inner.info().clone();
        let (cmd_tx, cmd_rx) = channel();
        let (out_tx, out_rx) = sync_channel(READ_AHEAD_PACKETS);
        let gauge: Gauge = Arc::new((Mutex::new(Fill::default()), Condvar::new()));
        let g = gauge.clone();
        let spawned = std::thread::Builder::new()
            .name("demux-read".into())
            .spawn(move || run(inner, cmd_rx, out_tx, g));
        ThreadedDemuxer {
            info,
            epoch: 0,
            cmds: cmd_tx,
            out: out_rx,
            gauge,
            peeked: None,
            gone: spawned.is_err(),
            starved: 0,
            reported: Instant::now(),
        }
    }

    pub fn buffered_bytes(&self) -> usize {
        self.gauge.0.lock().unwrap_or_else(|e| e.into_inner()).bytes
    }

    fn release(&self, bytes: usize) {
        let (lock, cv) = &*self.gauge;
        let mut fill = lock.lock().unwrap_or_else(|e| e.into_inner());
        fill.bytes = fill.bytes.saturating_sub(bytes);
        cv.notify_one();
    }

    fn take_current(&mut self, block: bool) -> Option<Result<Option<Packet>, String>> {
        if let Some(p) = self.peeked.take() {
            return Some(p);
        }
        loop {
            let got = if block {
                self.out.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                self.out.try_recv()
            };
            match got {
                Ok((g, item)) => {
                    self.release(size_of(&item));
                    if g == self.epoch {
                        return Some(item);
                    }
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.gone = true;
                    return Some(Err("the stream reader stopped".into()));
                }
            }
        }
    }

    fn restart(&mut self, cmd: impl FnOnce(u64) -> Cmd) {
        self.epoch += 1;
        self.peeked = None;
        while let Ok((_, item)) = self.out.try_recv() {
            self.release(size_of(&item));
        }
        if self.cmds.send(cmd(self.epoch)).is_err() {
            self.gone = true;
        }
    }

    fn report(&mut self) {
        if self.reported.elapsed() < REPORT_EVERY {
            return;
        }
        self.reported = Instant::now();
        log::info!(
            "demux read ahead {} KB, ran dry {} times",
            self.buffered_bytes() / 1024,
            self.starved
        );
    }
}

impl Drop for ThreadedDemuxer {
    fn drop(&mut self) {
        let (lock, cv) = &*self.gauge;
        lock.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        cv.notify_all();
    }
}

impl Demuxer for ThreadedDemuxer {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn next(&mut self) -> Result<Option<Packet>, String> {
        if self.gone && self.peeked.is_none() {
            return Err("the stream reader stopped".into());
        }
        self.take_current(true).unwrap_or(Ok(None))
    }

    fn ready(&mut self) -> bool {
        self.report();
        if self.peeked.is_some() || self.gone {
            return true;
        }
        self.peeked = self.take_current(false);
        if self.peeked.is_none() {
            self.starved += 1;
        }
        self.peeked.is_some()
    }

    fn fill(&self) -> Option<super::DemuxFill> {
        let fill = self.gauge.0.lock().unwrap_or_else(|e| e.into_inner());
        Some(super::DemuxFill {
            buffered_bytes: fill.bytes as u64,
            dry: self.starved,
            read_bytes: fill.read,
        })
    }

    fn seek(&mut self, secs: f64) -> Result<(), String> {
        self.restart(|g| Cmd::Seek(g, secs));
        Ok(())
    }

    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        if !self.info.audio.iter().any(|a| a.id == id) {
            return Err("unknown audio track".into());
        }
        self.info.selected_audio = Some(id);
        self.restart(|g| Cmd::Audio(g, id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwmedia::Chunk;

    struct Endless {
        info: MediaInfo,
    }

    impl Demuxer for Endless {
        fn info(&self) -> &MediaInfo {
            &self.info
        }
        fn next(&mut self) -> Result<Option<Packet>, String> {
            Ok(Some(Packet {
                kind: super::super::PacketKind::Video,
                chunk: Chunk::new(vec![0; 256 << 10], 0, true),
            }))
        }
        fn seek(&mut self, _secs: f64) -> Result<(), String> {
            Ok(())
        }
        fn select_audio(&mut self, _id: i64) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn read_ahead_stops_at_the_byte_budget_and_resumes_as_packets_are_taken() {
        let mut d = ThreadedDemuxer::spawn(Box::new(Endless { info: MediaInfo::default() }));
        let limit = READ_AHEAD_BYTES + (256 << 10);
        let start = Instant::now();
        while d.buffered_bytes() < READ_AHEAD_BYTES && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(d.buffered_bytes() <= limit, "{} buffered", d.buffered_bytes());
        for _ in 0..40 {
            assert!(d.next().unwrap().is_some());
        }
        let start = Instant::now();
        while d.buffered_bytes() < READ_AHEAD_BYTES && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(d.buffered_bytes() >= READ_AHEAD_BYTES && d.buffered_bytes() <= limit);
    }
}
