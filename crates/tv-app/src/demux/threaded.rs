use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};

use super::{Demuxer, MediaInfo, Packet};

pub const READ_AHEAD_PACKETS: usize = 96;

enum Cmd {
    Seek(u64, f64),
    Audio(u64, i64),
}

type Item = (u64, Result<Option<Packet>, String>);

pub struct ThreadedDemuxer {
    info: MediaInfo,
    epoch: u64,
    cmds: Sender<Cmd>,
    out: Receiver<Item>,
    peeked: Option<Result<Option<Packet>, String>>,
    gone: bool,
}

fn run(mut d: Box<dyn Demuxer>, cmds: Receiver<Cmd>, out: SyncSender<Item>) {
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
        let item = d.next();
        done = !matches!(item, Ok(Some(_)));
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
        let spawned = std::thread::Builder::new()
            .name("demux-read".into())
            .spawn(move || run(inner, cmd_rx, out_tx));
        ThreadedDemuxer {
            info,
            epoch: 0,
            cmds: cmd_tx,
            out: out_rx,
            peeked: None,
            gone: spawned.is_err(),
        }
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
                Ok((g, item)) if g == self.epoch => return Some(item),
                Ok(_) => continue,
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
        while self.out.try_recv().is_ok() {}
        if self.cmds.send(cmd(self.epoch)).is_err() {
            self.gone = true;
        }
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
        if self.peeked.is_some() || self.gone {
            return true;
        }
        self.peeked = self.take_current(false);
        self.peeked.is_some()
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
