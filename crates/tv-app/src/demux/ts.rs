use std::collections::{HashMap, VecDeque};

use hwmedia::Chunk;

use super::es;
use super::source::Source;
use super::{AudioInfo, Demuxer, MediaInfo, Packet, PacketKind, VideoInfo};

const TS: usize = 188;
const READ_PACKETS: usize = 128;
const PROBE_LIMIT: u64 = 3 << 20;
const PES_LIMIT: usize = 4 << 20;
const QUEUE_BYTES: usize = 16 << 20;
const MAX_STREAMS: usize = 16;
pub const MEMORY_BUDGET: usize =
    MAX_STREAMS * PES_LIMIT + QUEUE_BYTES + 3 * TAIL as usize;
const SCAN_LIMIT: u64 = 48 << 20;
const TAIL: u64 = 1 << 20;
const WRAP: i64 = 1 << 33;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamKind {
    H264,
    Hevc,
    Mp2,
    Aac,
    Ac3,
    Eac3,
}

impl StreamKind {
    fn is_video(self) -> bool {
        matches!(self, StreamKind::H264 | StreamKind::Hevc)
    }
}

#[derive(Clone, Debug)]
struct EsEntry {
    pid: u16,
    kind: StreamKind,
    lang: Option<String>,
    narration: bool,
}

struct Pes {
    buf: Vec<u8>,
    overflow: bool,
}

pub fn looks_like_ts(head: &[u8]) -> bool {
    head.len() >= TS * 3 && head[0] == 0x47 && head[TS] == 0x47 && head[TS * 2] == 0x47
        || head.len() >= TS * 2 && head[0] == 0x47 && head[TS] == 0x47 && head.len() < TS * 3
}

fn pts_of(b: &[u8]) -> i64 {
    (((b[0] as i64 >> 1) & 7) << 30)
        | ((b[1] as i64) << 22)
        | (((b[2] as i64) >> 1) << 15)
        | ((b[3] as i64) << 7)
        | ((b[4] as i64) >> 1)
}

fn pes_payload(buf: &[u8]) -> Option<(Option<i64>, &[u8])> {
    if buf.len() < 9 || buf[0] != 0 || buf[1] != 0 || buf[2] != 1 {
        return None;
    }
    let head = 9usize.checked_add(buf[8] as usize)?;
    let pts = (buf[7] & 0x80 != 0 && buf.len() >= 14).then(|| pts_of(&buf[9..14]));
    Some((pts, buf.get(head..)?))
}

fn ticks_to_us(ticks: i64) -> i64 {
    ticks * 100 / 9
}

fn section_len(section: &[u8]) -> Option<usize> {
    let (a, b) = (*section.get(1)?, *section.get(2)?);
    Some((((a & 0xF) as usize) << 8) | b as usize)
}

fn parse_pat(section: &[u8]) -> Option<Vec<u16>> {
    if *section.first()? != 0 {
        return None;
    }
    let len = section_len(section)?;
    let body = section.get(8..(3 + len).saturating_sub(4))?;
    let pids: Vec<u16> = body
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|e| u16::from_be_bytes([e[0], e[1]]) != 0)
        .map(|e| u16::from_be_bytes([e[2] & 0x1F, e[3]]))
        .take(MAX_STREAMS)
        .collect();
    (!pids.is_empty()).then_some(pids)
}

fn parse_pmt(section: &[u8]) -> Option<Vec<EsEntry>> {
    if *section.first()? != 2 {
        return None;
    }
    let len = section_len(section)?;
    let end = (3 + len).saturating_sub(4).min(section.len());
    let info_len = (((section.get(10)? & 0xF) as usize) << 8) | *section.get(11)? as usize;
    let mut at = 12 + info_len;
    let mut out = Vec::new();
    while at + 5 <= end && out.len() < MAX_STREAMS {
        let stream_type = section[at];
        let pid = u16::from_be_bytes([section[at + 1] & 0x1F, section[at + 2]]);
        let desc_len = (((section[at + 3] & 0xF) as usize) << 8) | section[at + 4] as usize;
        let desc = section.get(at + 5..at + 5 + desc_len)?;
        at += 5 + desc_len;
        let mut kind = match stream_type {
            0x1B => Some(StreamKind::H264),
            0x24 => Some(StreamKind::Hevc),
            0x03 | 0x04 => Some(StreamKind::Mp2),
            0x0F => Some(StreamKind::Aac),
            0x81 => Some(StreamKind::Ac3),
            0x87 => Some(StreamKind::Eac3),
            _ => None,
        };
        let mut lang = None;
        let mut narration = false;
        let mut d = 0;
        while d + 2 <= desc.len() {
            let tag = desc[d];
            let n = desc[d + 1] as usize;
            let body = desc.get(d + 2..d + 2 + n).unwrap_or(&[]);
            match tag {
                0x6A if stream_type == 6 => kind = Some(StreamKind::Ac3),
                0x7A if stream_type == 6 => kind = Some(StreamKind::Eac3),
                0x0A if body.len() >= 3 => {
                    let code = String::from_utf8_lossy(&body[..3]).to_string();
                    narration |= body.get(3) == Some(&3)
                        || matches!(code.to_ascii_lowercase().as_str(), "nar" | "qad");
                    lang = Some(code);
                }
                _ => {}
            }
            d += 2 + n;
        }
        if let Some(kind) = kind {
            out.push(EsEntry { pid, kind, lang, narration });
        }
    }
    Some(out)
}

pub struct TsDemuxer {
    source: Box<dyn Source>,
    pos: u64,
    eof: bool,
    pmt_pids: Vec<u16>,
    streams: Vec<EsEntry>,
    pes: HashMap<u16, Pes>,
    queue: VecDeque<Packet>,
    queue_bytes: usize,
    info: MediaInfo,
    video_pid: Option<u16>,
    video_kind: Option<StreamKind>,
    audio_formats: HashMap<u16, es::AudioFormat>,
    selected: Option<u16>,
    waiting_key: bool,
    last_video_us: i64,
    first_ticks: Option<i64>,
    seekable: bool,
    field: Option<HeldField>,
}

struct HeldField {
    data: Vec<u8>,
    us: i64,
    key: bool,
    info: es::FieldInfo,
}

impl TsDemuxer {
    pub fn open(source: Box<dyn Source>, start_secs: f64) -> Result<TsDemuxer, String> {
        let mut d = TsDemuxer {
            source,
            pos: 0,
            eof: false,
            pmt_pids: Vec::new(),
            streams: Vec::new(),
            pes: HashMap::new(),
            queue: VecDeque::new(),
            queue_bytes: 0,
            info: MediaInfo::default(),
            video_pid: None,
            video_kind: None,
            audio_formats: HashMap::new(),
            selected: None,
            waiting_key: true,
            last_video_us: 0,
            first_ticks: None,
            seekable: false,
            field: None,
        };
        d.probe()?;
        d.measure_duration();
        if start_secs > 0.0 {
            d.seek(start_secs)?;
        }
        Ok(d)
    }

    fn probe(&mut self) -> Result<(), String> {
        while !self.probe_done() {
            if !self.fill()? {
                break;
            }
        }
        self.flush_all();
        if self.streams.is_empty() {
            return Err("This stream has no program table, so it cannot be played".into());
        }
        Ok(())
    }

    fn probe_done(&self) -> bool {
        if self.pos > PROBE_LIMIT {
            return true;
        }
        if self.streams.is_empty() {
            return false;
        }
        let video_ok = self.video_pid.is_none() || self.info.video.is_some();
        let audio_ok = self
            .streams
            .iter()
            .filter(|s| !s.kind.is_video())
            .all(|s| self.audio_formats.contains_key(&s.pid));
        video_ok && audio_ok
    }

    fn fill(&mut self) -> Result<bool, String> {
        if self.eof {
            return Ok(false);
        }
        let data = self.source.read_at(self.pos, TS * READ_PACKETS)?;
        if data.len() < TS {
            self.eof = true;
            self.flush_all();
            return Ok(false);
        }
        let mut at = 0;
        if data[0] != 0x47 {
            match (0..TS).find(|&i| data.get(i) == Some(&0x47) && data.get(i + TS) == Some(&0x47)) {
                Some(i) => at = i,
                None => {
                    self.pos += (data.len() - TS) as u64 + 1;
                    return Ok(true);
                }
            }
        }
        while at + TS <= data.len() {
            if data[at] != 0x47 {
                break;
            }
            self.packet(&data[at..at + TS]);
            at += TS;
        }
        self.pos += at.max(1) as u64;
        Ok(true)
    }

    fn packet(&mut self, p: &[u8]) {
        if p[1] & 0x80 != 0 {
            return;
        }
        let pusi = p[1] & 0x40 != 0;
        let pid = (((p[1] & 0x1F) as u16) << 8) | p[2] as u16;
        let afc = (p[3] >> 4) & 3;
        if afc & 1 == 0 {
            return;
        }
        let mut start = 4usize;
        if afc & 2 != 0 {
            start += 1 + p[4] as usize;
        }
        let Some(payload) = p.get(start..).filter(|s| !s.is_empty()) else {
            return;
        };
        if pid == 0 {
            if pusi && self.pmt_pids.is_empty() {
                let ptr = payload[0] as usize;
                if let Some(section) = payload.get(1 + ptr..) {
                    self.pmt_pids = parse_pat(section).unwrap_or_default();
                }
            }
            return;
        }
        if self.pmt_pids.contains(&pid) {
            if pusi && self.streams.is_empty() {
                let ptr = payload[0] as usize;
                if let Some(entries) = payload.get(1 + ptr..).and_then(parse_pmt) {
                    self.adopt(entries);
                }
            }
            return;
        }
        if !self.streams.iter().any(|s| s.pid == pid) {
            return;
        }
        if pusi {
            self.flush(pid);
            self.pes.insert(
                pid,
                Pes {
                    buf: payload.to_vec(),
                    overflow: false,
                },
            );
        } else if let Some(pes) = self.pes.get_mut(&pid) {
            if pes.overflow || pes.buf.len() + payload.len() > PES_LIMIT {
                pes.overflow = true;
                pes.buf = Vec::new();
            } else {
                pes.buf.extend_from_slice(payload);
            }
        }
    }

    fn adopt(&mut self, entries: Vec<EsEntry>) {
        if let Some(v) = entries.iter().find(|e| e.kind.is_video()) {
            self.video_pid = Some(v.pid);
            self.video_kind = Some(v.kind);
        }
        let audio = || entries.iter().filter(|e| !e.kind.is_video());
        self.selected = audio().find(|e| !e.narration).or_else(|| audio().next()).map(|e| e.pid);
        self.info.selected_audio = self.selected.map(|p| p as i64);
        self.streams = entries;
    }

    fn flush_all(&mut self) {
        let pids: Vec<u16> = self.pes.keys().copied().collect();
        for pid in pids {
            self.flush(pid);
        }
    }

    fn flush(&mut self, pid: u16) {
        let Some(pes) = self.pes.remove(&pid) else {
            return;
        };
        if pes.overflow {
            return;
        }
        let Some((pts, payload)) = pes_payload(&pes.buf) else {
            return;
        };
        let Some(kind) = self.streams.iter().find(|s| s.pid == pid).map(|s| s.kind) else {
            return;
        };
        if kind.is_video() {
            self.video_unit(pid, kind, pts, payload);
        } else {
            self.audio_unit(pid, kind, pts, payload);
        }
    }

    fn rebased(&mut self, ticks: i64) -> i64 {
        let first = *self.first_ticks.get_or_insert(ticks);
        let mut rel = ticks - first;
        if rel < -(WRAP / 2) {
            rel += WRAP;
        }
        ticks_to_us(rel)
    }

    fn video_unit(&mut self, _pid: u16, kind: StreamKind, pts: Option<i64>, payload: &[u8]) {
        if self.info.video.is_none() {
            let sps = es::split_annexb(payload).into_iter().find_map(|n| match kind {
                StreamKind::H264 if es::h264_nal_type(n) == 7 => es::h264_sps(n),
                StreamKind::Hevc if es::hevc_nal_type(n) == 33 => es::hevc_sps(n),
                _ => None,
            });
            if let Some(s) = sps {
                self.info.video = Some(VideoInfo {
                    codec: if kind == StreamKind::H264 { "h264" } else { "hevc" }.into(),
                    width: s.width,
                    height: s.height,
                    frame_rate: None,
                    bit_depth: s.bit_depth,
                    side_data: Vec::new(),
                    sps: Some(s),
                });
            }
        }
        let key = if kind == StreamKind::H264 {
            es::h264_is_key(payload)
        } else {
            es::hevc_is_key(payload)
        };
        let us = match pts {
            Some(t) => self.rebased(t),
            None => self.last_video_us + 40_000,
        };
        self.last_video_us = us;
        let field = match (kind, self.info.video.as_ref().and_then(|v| v.sps)) {
            (StreamKind::H264, Some(sps)) => es::h264_field_info(payload, &sps),
            _ => None,
        };
        let Some(field) = field else {
            self.release_field();
            self.emit_video(payload.to_vec(), us, key);
            return;
        };
        match self.field.take() {
            Some(first)
                if first.info.bottom != field.bottom
                    && first.info.frame_num == field.frame_num
                    && !field.idr =>
            {
                let mut data = first.data;
                data.extend(es::strip_access_unit_delimiters(payload));
                self.emit_video(data, first.us, first.key);
            }
            other => {
                if let Some(first) = other {
                    self.emit_video(first.data, first.us, first.key);
                }
                self.field = Some(HeldField { data: payload.to_vec(), us, key, info: field });
            }
        }
    }

    fn release_field(&mut self) {
        if let Some(first) = self.field.take() {
            self.emit_video(first.data, first.us, first.key);
        }
    }

    fn emit_video(&mut self, data: Vec<u8>, us: i64, key: bool) {
        if self.waiting_key {
            if !key || self.info.video.is_none() {
                return;
            }
            self.waiting_key = false;
        }
        self.push(Packet {
            kind: PacketKind::Video,
            chunk: Chunk::new(data, us, key),
        });
    }

    fn audio_unit(&mut self, pid: u16, kind: StreamKind, pts: Option<i64>, payload: &[u8]) {
        let format = match kind {
            StreamKind::Aac => es::adts_format(payload),
            StreamKind::Mp2 => es::mpeg_audio_format(payload),
            StreamKind::Ac3 | StreamKind::Eac3 => es::ac3_format(payload),
            _ => None,
        };
        if let Some(f) = format
            && let std::collections::hash_map::Entry::Vacant(v) = self.audio_formats.entry(pid)
        {
            v.insert(f);
            let lang = self.streams.iter().find(|s| s.pid == pid).and_then(|s| s.lang.clone());
            self.info.audio.push(AudioInfo {
                id: pid as i64,
                codec: f.codec.into(),
                channels: f.channels,
                sample_rate: f.sample_rate,
                lang,
                title: None,
                side_data: Vec::new(),
            });
        }
        if Some(pid) != self.selected || self.waiting_key && self.video_pid.is_some() {
            return;
        }
        let Some(t) = pts else {
            return;
        };
        let us = self.rebased(t);
        if kind == StreamKind::Aac {
            let rate = self.audio_formats.get(&pid).map(|f| f.sample_rate).unwrap_or(48000) as i64;
            for (i, frame) in es::split_adts(payload).into_iter().enumerate() {
                let at = us + i as i64 * 1024 * 1_000_000 / rate;
                self.push(Packet {
                    kind: PacketKind::Audio,
                    chunk: Chunk::new(frame.to_vec(), at, true),
                });
            }
        } else if matches!(kind, StreamKind::Ac3 | StreamKind::Eac3) {
            let frames = es::split_ac3(payload);
            let rate = self.audio_formats.get(&pid).map(|f| f.sample_rate).unwrap_or(48000) as i64;
            for (i, frame) in frames.into_iter().enumerate() {
                let at = us + i as i64 * 1536 * 1_000_000 / rate;
                self.push(Packet {
                    kind: PacketKind::Audio,
                    chunk: Chunk::new(frame.to_vec(), at, true),
                });
            }
        } else {
            self.push(Packet {
                kind: PacketKind::Audio,
                chunk: Chunk::new(payload.to_vec(), us, true),
            });
        }
    }

    fn push(&mut self, p: Packet) {
        if self.queue_bytes + p.chunk.data.len() > QUEUE_BYTES {
            return;
        }
        self.queue_bytes += p.chunk.data.len();
        self.queue.push_back(p);
    }

    fn pop(&mut self) -> Option<Packet> {
        let p = self.queue.pop_front()?;
        self.queue_bytes -= p.chunk.data.len();
        Some(p)
    }

    fn measure_duration(&mut self) {
        let Some(size) = self.source.size() else {
            return;
        };
        if size == 0 {
            return;
        }
        let from = size.saturating_sub(TAIL) / TS as u64 * TS as u64;
        let Ok(data) = self.source.read_at(from, TAIL as usize) else {
            return;
        };
        let watch = self.video_pid.or(self.selected);
        let mut last = None;
        let mut at = 0;
        while at + TS <= data.len() {
            let p = &data[at..at + TS];
            at += TS;
            if p[0] != 0x47 || p[1] & 0x40 == 0 {
                continue;
            }
            let pid = (((p[1] & 0x1F) as u16) << 8) | p[2] as u16;
            if Some(pid) != watch || (p[3] >> 4) & 1 == 0 {
                continue;
            }
            let mut start = 4usize;
            if (p[3] >> 4) & 2 != 0 {
                start += 1 + p[4] as usize;
            }
            if let Some(body) = p.get(start..)
                && let Some((Some(t), _)) = pes_payload(body)
            {
                last = Some(t);
            }
        }
        let (Some(last), Some(first)) = (last, self.first_ticks) else {
            return;
        };
        let mut span = last - first;
        if span < 0 {
            span += WRAP;
        }
        if span > 0 {
            self.info.duration_secs = span as f64 / 90_000.0;
            self.seekable = true;
        }
    }

    fn reset_reading(&mut self) {
        self.pes.clear();
        self.field = None;
        self.queue.clear();
        self.queue_bytes = 0;
        self.eof = false;
        self.waiting_key = true;
    }
}

impl Demuxer for TsDemuxer {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn next(&mut self) -> Result<Option<Packet>, String> {
        let started = self.pos;
        loop {
            if let Some(p) = self.pop() {
                return Ok(Some(p));
            }
            if self.pos.saturating_sub(started) > SCAN_LIMIT {
                return Err("This stream has no playable pictures or sound".into());
            }
            if !self.fill()? {
                self.release_field();
                return Ok(self.pop());
            }
        }
    }

    fn seek(&mut self, secs: f64) -> Result<(), String> {
        if !self.seekable {
            return Ok(());
        }
        let size = self.source.size().unwrap_or(0);
        let fraction = (secs / self.info.duration_secs).clamp(0.0, 1.0);
        let target = (size as f64 * fraction) as u64 / TS as u64 * TS as u64;
        self.pos = target.min(size.saturating_sub(TAIL / 4) / TS as u64 * TS as u64);
        self.reset_reading();
        Ok(())
    }

    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        let pid = u16::try_from(id).map_err(|_| "unknown audio track".to_string())?;
        if !self.info.audio.iter().any(|a| a.id == id) {
            return Err("unknown audio track".into());
        }
        self.selected = Some(pid);
        self.info.selected_audio = Some(id);
        self.queue.retain(|p| p.kind != PacketKind::Audio);
        self.queue_bytes = self.queue.iter().map(|p| p.chunk.data.len()).sum();
        Ok(())
    }
}
