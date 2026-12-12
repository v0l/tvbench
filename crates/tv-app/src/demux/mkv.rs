use std::collections::VecDeque;

use hwmedia::{Chunk, SideData};

use super::es;
use super::source::Source;
use super::{AudioInfo, Demuxer, MediaInfo, Packet, PacketKind, VideoInfo};

const ID_EBML: u32 = 0x1A45DFA3;
const ID_SEGMENT: u32 = 0x18538067;
const ID_SEEKHEAD: u32 = 0x114D9B74;
const ID_SEEK: u32 = 0x4DBB;
const ID_SEEK_ID: u32 = 0x53AB;
const ID_SEEK_POS: u32 = 0x53AC;
const ID_INFO: u32 = 0x1549A966;
const ID_SCALE: u32 = 0x2AD7B1;
const ID_DURATION: u32 = 0x4489;
const ID_TRACKS: u32 = 0x1654AE6B;
const ID_ENTRY: u32 = 0xAE;
const ID_NUMBER: u32 = 0xD7;
const ID_TYPE: u32 = 0x83;
const ID_CODEC: u32 = 0x86;
const ID_PRIVATE: u32 = 0x63A2;
const ID_LANG: u32 = 0x22B59C;
const ID_NAME: u32 = 0x536E;
const ID_VIDEO: u32 = 0xE0;
const ID_WIDTH: u32 = 0xB0;
const ID_HEIGHT: u32 = 0xBA;
const ID_AUDIO: u32 = 0xE1;
const ID_RATE: u32 = 0xB5;
const ID_CHANNELS: u32 = 0x9F;
const ID_CLUSTER: u32 = 0x1F43B675;
const ID_TIMECODE: u32 = 0xE7;
const ID_SIMPLE: u32 = 0xA3;
const ID_GROUP: u32 = 0xA0;
const ID_BLOCK: u32 = 0xA1;
const ID_REFERENCE: u32 = 0xFB;
const ID_CUES: u32 = 0x1C53BB6B;
const ID_CUE_POINT: u32 = 0xBB;
const ID_CUE_TIME: u32 = 0xB3;
const ID_CUE_POSITIONS: u32 = 0xB7;
const ID_CUE_CLUSTER: u32 = 0xF1;
const BLOCK_LIMIT: u64 = 16 << 20;
const MASTER_LIMIT: u64 = 8 << 20;
const MAX_HEADER_ELEMENTS: usize = 4096;
const MAX_TRACKS: usize = 64;
const MAX_CUES: usize = 200_000;
pub const MEMORY_BUDGET: usize =
    2 * MASTER_LIMIT as usize + 3 * BLOCK_LIMIT as usize + MAX_CUES * 16;
const SCAN_LIMIT: u64 = 48 << 20;

pub fn looks_like_matroska(head: &[u8]) -> bool {
    head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
}

#[derive(Clone, Copy, Debug)]
struct Head {
    id: u32,
    size: Option<u64>,
    header: u64,
}

fn read_head(data: &[u8]) -> Option<Head> {
    let first = *data.first()?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 || data.len() < id_len + 1 {
        return None;
    }
    let id = data[..id_len].iter().fold(0u32, |a, b| (a << 8) | *b as u32);
    let s0 = data[id_len];
    let s_len = s0.leading_zeros() as usize + 1;
    if s_len > 8 || data.len() < id_len + s_len {
        return None;
    }
    let mut v = (s0 as u64) & (0xFF >> s_len);
    let mut all_ones = v == (0xFF >> s_len) as u64;
    for b in &data[id_len + 1..id_len + s_len] {
        v = (v << 8) | *b as u64;
        all_ones &= *b == 0xFF;
    }
    Some(Head {
        id,
        size: (!all_ones).then_some(v),
        header: (id_len + s_len) as u64,
    })
}

struct Children<'a> {
    data: &'a [u8],
    at: usize,
}

fn children(data: &[u8]) -> Children<'_> {
    Children { data, at: 0 }
}

impl<'a> Iterator for Children<'a> {
    type Item = (u32, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let rest = self.data.get(self.at..)?;
        let h = read_head(rest)?;
        let start = (h.header as usize).min(rest.len());
        let end = match h.size {
            Some(s) => start.saturating_add(s.min((rest.len() - start) as u64) as usize),
            None => rest.len(),
        };
        self.at += end.max(1);
        Some((h.id, &rest[start..end]))
    }
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0u64, |a, x| (a << 8) | *x as u64)
}

fn float(b: &[u8]) -> f64 {
    match *b {
        [a, b, c, d] => f32::from_be_bytes([a, b, c, d]) as f64,
        [a, b, c, d, e, f, g, h] => f64::from_be_bytes([a, b, c, d, e, f, g, h]),
        _ => 0.0,
    }
}

#[derive(Default, Clone)]
struct Track {
    number: u64,
    kind: u64,
    codec: String,
    private: Vec<u8>,
    lang: Option<String>,
    name: Option<String>,
    width: u32,
    height: u32,
    rate: f64,
    channels: u16,
}

fn parse_track(body: &[u8]) -> Track {
    let mut t = Track::default();
    for (id, b) in children(body) {
        match id {
            ID_NUMBER => t.number = uint(b),
            ID_TYPE => t.kind = uint(b),
            ID_CODEC => t.codec = String::from_utf8_lossy(b).trim_end_matches('\0').to_string(),
            ID_PRIVATE => t.private = b.to_vec(),
            ID_LANG => {
                let s = String::from_utf8_lossy(b).trim_end_matches('\0').to_string();
                t.lang = (s != "und" && !s.is_empty()).then_some(s);
            }
            ID_NAME => t.name = Some(String::from_utf8_lossy(b).to_string()),
            ID_VIDEO => {
                for (id, v) in children(b) {
                    match id {
                        ID_WIDTH => t.width = uint(v) as u32,
                        ID_HEIGHT => t.height = uint(v) as u32,
                        _ => {}
                    }
                }
            }
            ID_AUDIO => {
                for (id, v) in children(b) {
                    match id {
                        ID_RATE => t.rate = float(v),
                        ID_CHANNELS => t.channels = uint(v) as u16,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    t
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VideoKind {
    H264,
    Hevc,
}

pub struct MkvDemuxer {
    source: Box<dyn Source>,
    info: MediaInfo,
    scale_ns: u64,
    segment_start: u64,
    first_cluster: u64,
    cues_at: Option<u64>,
    cues: Vec<(i64, u64)>,
    video_track: u64,
    video_kind: VideoKind,
    prefix: Vec<Vec<u8>>,
    len_size: usize,
    selected: u64,
    audio_codecs: Vec<(u64, String)>,
    pos: u64,
    cluster_end: Option<u64>,
    cluster_tc: i64,
    in_cluster: bool,
    queue: VecDeque<Packet>,
    skip_until_us: Option<i64>,
    waiting_key: bool,
    eof: bool,
}

impl MkvDemuxer {
    pub fn open(mut source: Box<dyn Source>, start_secs: f64) -> Result<MkvDemuxer, String> {
        let head = source.read_at(0, 32)?;
        let eh = read_head(&head).ok_or("not a Matroska file")?;
        if eh.id != ID_EBML {
            return Err("not a Matroska file".into());
        }
        let mut pos = eh.header + eh.size.ok_or("bad EBML header")?;
        let seg = read_head(&source.read_at(pos, 16)?).ok_or("no segment")?;
        if seg.id != ID_SEGMENT {
            return Err("this file has no segment".into());
        }
        let segment_start = pos + seg.header;
        pos = segment_start;
        let mut scale_ns = 1_000_000u64;
        let mut duration = 0.0;
        let mut tracks = Vec::new();
        let mut cues_at = None;
        let mut seek_cues = None;
        let first_cluster;
        let mut elements = 0;
        loop {
            elements += 1;
            if elements > MAX_HEADER_ELEMENTS {
                return Err("This file has too many header elements".into());
            }
            let raw = source.read_at(pos, 16)?;
            let Some(h) = read_head(&raw) else {
                return Err("This file has no video clusters".into());
            };
            if h.id == ID_CLUSTER {
                first_cluster = pos;
                break;
            }
            let size = h.size.ok_or("unsized header element")?;
            let body_at = pos.saturating_add(h.header);
            if matches!(h.id, ID_SEEKHEAD | ID_INFO | ID_TRACKS) {
                if size > MASTER_LIMIT {
                    return Err("a header section is too large for this TV".into());
                }
                let body = source.read_at(body_at, size as usize)?;
                match h.id {
                    ID_SEEKHEAD => {
                        for (id, b) in children(&body) {
                            if id != ID_SEEK {
                                continue;
                            }
                            let (mut sid, mut spos) = (0, 0);
                            for (id, v) in children(b) {
                                match id {
                                    ID_SEEK_ID => sid = uint(v) as u32,
                                    ID_SEEK_POS => spos = uint(v),
                                    _ => {}
                                }
                            }
                            if sid == ID_CUES {
                                seek_cues = Some(segment_start.saturating_add(spos));
                            }
                        }
                    }
                    ID_INFO => {
                        for (id, v) in children(&body) {
                            match id {
                                ID_SCALE => scale_ns = uint(v).clamp(1, 1_000_000_000),
                                ID_DURATION => duration = float(v),
                                _ => {}
                            }
                        }
                    }
                    _ => {
                        for (id, b) in children(&body) {
                            if id == ID_ENTRY {
                                if tracks.len() >= MAX_TRACKS {
                                    return Err("This file has more tracks than this TV can index".into());
                                }
                                tracks.push(parse_track(b));
                            }
                        }
                    }
                }
            } else if h.id == ID_CUES {
                cues_at = Some(pos);
            }
            pos = body_at.saturating_add(size);
        }
        let cues_at = cues_at.or(seek_cues);
        let vt = tracks
            .iter()
            .find(|t| t.kind == 1)
            .ok_or("This file has no video track")?
            .clone();
        let kind = match vt.codec.as_str() {
            "V_MPEG4/ISO/AVC" => VideoKind::H264,
            "V_MPEGH/ISO/HEVC" => VideoKind::Hevc,
            other => return Err(format!("This file has {other} video, which is not supported here")),
        };
        let parsed = if kind == VideoKind::Hevc {
            es::parse_hvcc(&vt.private)
        } else {
            es::parse_avcc(&vt.private)
        };
        let (len_size, prefix) = parsed.ok_or("the video configuration is unreadable")?;
        let sps = prefix.iter().find_map(|n| match kind {
            VideoKind::Hevc if es::hevc_nal_type(n) == 33 => es::hevc_sps(n),
            VideoKind::H264 if es::h264_nal_type(n) == 7 => es::h264_sps(n),
            _ => None,
        });
        let (w, h, depth) = sps
            .map(|s| (s.width, s.height, s.bit_depth))
            .unwrap_or((vt.width, vt.height, 8));
        let mut info = MediaInfo {
            duration_secs: Some(duration * scale_ns as f64 / 1e9)
                .filter(|d| d.is_finite() && *d >= 0.0)
                .unwrap_or(0.0),
            ..MediaInfo::default()
        };
        info.video = Some(VideoInfo {
            codec: if kind == VideoKind::Hevc { "hevc" } else { "h264" }.into(),
            width: w,
            height: h,
            frame_rate: None,
            bit_depth: depth,
            side_data: Vec::new(),
            sps,
        });
        let mut audio_codecs = Vec::new();
        for t in tracks.iter().filter(|t| t.kind == 2) {
            let (codec, rate, channels, side) = match t.codec.as_str() {
                "A_AAC" => match es::parse_asc(&t.private) {
                    Some(a) => (
                        "aac",
                        a.sample_rate,
                        a.channels,
                        vec![SideData::AudioSpecificConfig(t.private.clone())],
                    ),
                    None => continue,
                },
                "A_AC3" => ("ac3", t.rate as u32, t.channels, Vec::new()),
                "A_EAC3" => ("eac3", t.rate as u32, t.channels, Vec::new()),
                "A_MPEG/L2" => ("mp2", t.rate as u32, t.channels, Vec::new()),
                "A_MPEG/L3" => ("mp3", t.rate as u32, t.channels, Vec::new()),
                _ => continue,
            };
            info.audio.push(AudioInfo {
                id: t.number as i64,
                codec: codec.into(),
                channels,
                sample_rate: rate,
                lang: t.lang.clone(),
                title: t.name.clone(),
                side_data: side,
            });
            audio_codecs.push((t.number, codec.to_string()));
        }
        info.selected_audio = info.audio.first().map(|a| a.id);
        let mut d = MkvDemuxer {
            source,
            info,
            scale_ns,
            segment_start,
            first_cluster,
            cues_at,
            cues: Vec::new(),
            video_track: vt.number,
            video_kind: kind,
            prefix,
            len_size,
            selected: audio_codecs.first().map(|a| a.0).unwrap_or(0),
            audio_codecs,
            pos: first_cluster,
            cluster_end: None,
            cluster_tc: 0,
            in_cluster: false,
            queue: VecDeque::new(),
            skip_until_us: None,
            waiting_key: false,
            eof: false,
        };
        if start_secs > 0.0 {
            d.seek(start_secs)?;
        }
        Ok(d)
    }

    fn load_cues(&mut self) {
        if !self.cues.is_empty() {
            return;
        }
        let Some(at) = self.cues_at else { return };
        let Ok(raw) = self.source.read_at(at, 16) else { return };
        let Some(h) = read_head(&raw) else { return };
        let Some(size) = h.size else { return };
        if h.id != ID_CUES || size > MASTER_LIMIT {
            return;
        }
        let Ok(body) = self.source.read_at(at.saturating_add(h.header), size as usize) else {
            return;
        };
        for (id, point) in children(&body) {
            if id != ID_CUE_POINT {
                continue;
            }
            if self.cues.len() >= MAX_CUES {
                break;
            }
            let (mut time, mut cluster) = (0u64, None);
            for (id, b) in children(point) {
                match id {
                    ID_CUE_TIME => time = uint(b),
                    ID_CUE_POSITIONS => {
                        for (id, v) in children(b) {
                            if id == ID_CUE_CLUSTER && cluster.is_none() {
                                cluster = Some(uint(v));
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(c) = cluster {
                let at = self.segment_start.saturating_add(c);
                self.cues.push((self.ticks_us(time as i64), at));
            }
        }
    }

    fn ticks_us(&self, ticks: i64) -> i64 {
        ticks.saturating_mul(self.scale_ns as i64) / 1000
    }

    fn step(&mut self) -> Result<bool, String> {
        if self.eof {
            return Ok(false);
        }
        if self.in_cluster && self.cluster_end.is_some_and(|e| self.pos >= e) {
            self.in_cluster = false;
        }
        let raw = self.source.read_at(self.pos, 16)?;
        let Some(h) = read_head(&raw) else {
            self.eof = true;
            return Ok(false);
        };
        let body = self.pos.saturating_add(h.header);
        if h.id == ID_CLUSTER {
            self.in_cluster = true;
            self.cluster_end = h.size.map(|s| body.saturating_add(s));
            self.pos = body;
            return Ok(true);
        }
        if !self.in_cluster {
            self.pos = body.saturating_add(h.size.ok_or("unsized element outside a cluster")?);
            return Ok(true);
        }
        let size = h.size.ok_or("unsized element in a cluster")?;
        match h.id {
            ID_TIMECODE if size <= 8 => {
                let b = self.source.read_at(body, size as usize)?;
                self.cluster_tc = uint(&b) as i64;
            }
            ID_SIMPLE | ID_GROUP => {
                if size > BLOCK_LIMIT {
                    return Err("a block is too large for this TV".into());
                }
                let b = self.source.read_at(body, size as usize)?;
                if h.id == ID_SIMPLE {
                    let key = b.get(3).is_some_and(|f| f & 0x80 != 0);
                    self.block(&b, key);
                } else {
                    let mut key = true;
                    let mut block = None;
                    for (id, v) in children(&b) {
                        match id {
                            ID_BLOCK => block = Some(v),
                            ID_REFERENCE => key = false,
                            _ => {}
                        }
                    }
                    if let Some(v) = block {
                        self.block(v, key);
                    }
                }
            }
            ID_SEEKHEAD | ID_INFO | ID_TRACKS | ID_CUES => {
                self.in_cluster = false;
            }
            _ => {}
        }
        self.pos = body.saturating_add(size);
        Ok(true)
    }

    fn block(&mut self, b: &[u8], key: bool) {
        let Some(vint) = b.first() else { return };
        let n = vint.leading_zeros() as usize + 1;
        if n > 8 || b.len() < n + 3 {
            return;
        }
        let mut track = (*vint as u64) & (0xFF >> n);
        for x in &b[1..n] {
            track = (track << 8) | *x as u64;
        }
        let rel = i16::from_be_bytes([b[n], b[n + 1]]) as i64;
        let flags = b[n + 2];
        let lacing = (flags >> 1) & 3;
        if lacing != 0 && track != self.selected {
            return;
        }
        let data = &b[n + 3..];
        let us = self.ticks_us(self.cluster_tc.saturating_add(rel));
        if self.skip_until_us.is_some_and(|t| us < t) && track != self.video_track {
            return;
        }
        if track == self.video_track {
            if self.waiting_key {
                if !key {
                    return;
                }
                self.waiting_key = false;
            }
            let sets: &[Vec<u8>] = if key { &self.prefix } else { &[] };
            let Ok(annexb) = es::length_prefixed_to_annexb(data, self.len_size, sets) else {
                return;
            };
            let _ = self.video_kind;
            self.queue.push_back(Packet {
                kind: PacketKind::Video,
                chunk: Chunk::new(annexb, us, key),
            });
        } else if track == self.selected && !self.waiting_key {
            if lacing == 0 {
                self.queue.push_back(Packet {
                    kind: PacketKind::Audio,
                    chunk: Chunk::new(data.to_vec(), us, true),
                });
                return;
            }
            let Some(frames) = unlace(lacing, data) else { return };
            let mut at = us;
            for f in frames {
                let step = self.audio_frame_us(f);
                if !f.is_empty() {
                    self.queue.push_back(Packet {
                        kind: PacketKind::Audio,
                        chunk: Chunk::new(f.to_vec(), at, true),
                    });
                }
                at = at.saturating_add(step);
            }
        }
    }

    fn audio_frame_us(&self, frame: &[u8]) -> i64 {
        let Some(a) = self.info.selected() else { return 0 };
        let samples: i64 = match a.codec.as_str() {
            "ac3" => 1536,
            "eac3" => match frame.get(4) {
                Some(h) if h >> 6 != 3 => [256, 512, 768, 1536][((h >> 4) & 3) as usize],
                _ => 1536,
            },
            "aac" => 1024,
            _ => 1152,
        };
        samples * 1_000_000 / a.sample_rate.max(1) as i64
    }
}

const MAX_LACED_FRAMES: usize = 256;

fn ebml_lace_vint(data: &[u8], at: &mut usize) -> Option<(u64, usize)> {
    let first = *data.get(*at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let bytes = data.get(*at..*at + len)?;
    let mut v = (first as u64) & (0xFF >> len);
    for x in &bytes[1..] {
        v = (v << 8) | *x as u64;
    }
    *at += len;
    Some((v, len))
}

fn unlace(lacing: u8, data: &[u8]) -> Option<Vec<&[u8]>> {
    let count = *data.first()? as usize + 1;
    if count > MAX_LACED_FRAMES {
        return None;
    }
    let mut at = 1;
    let mut sizes = Vec::with_capacity(count);
    match lacing {
        1 => {
            for _ in 1..count {
                let mut size = 0usize;
                loop {
                    let x = *data.get(at)?;
                    at += 1;
                    size = size.checked_add(x as usize)?;
                    if x != 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        2 => {
            let rest = data.len().checked_sub(at)?;
            if rest % count != 0 {
                return None;
            }
            sizes.resize(count - 1, rest / count);
        }
        _ => {
            if count > 1 {
                let (first, _) = ebml_lace_vint(data, &mut at)?;
                let mut size = i64::try_from(first).ok()?;
                sizes.push(usize::try_from(size).ok()?);
                for _ in 2..count {
                    let (raw, len) = ebml_lace_vint(data, &mut at)?;
                    let bias = (1i64 << (7 * len - 1)) - 1;
                    size = size.checked_add(raw as i64 - bias)?;
                    sizes.push(usize::try_from(size).ok()?);
                }
            }
        }
    }
    let used: usize = sizes.iter().try_fold(0usize, |a, s| a.checked_add(*s))?;
    let last = data.len().checked_sub(at)?.checked_sub(used)?;
    sizes.push(last);
    let mut out = Vec::with_capacity(count);
    for s in sizes {
        out.push(data.get(at..at + s)?);
        at += s;
    }
    Some(out)
}

impl Demuxer for MkvDemuxer {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn next(&mut self) -> Result<Option<Packet>, String> {
        let started = self.pos;
        loop {
            if let Some(p) = self.queue.pop_front() {
                return Ok(Some(p));
            }
            if self.pos.saturating_sub(started) > SCAN_LIMIT {
                return Err("This file has no playable pictures or sound".into());
            }
            if !self.step()? {
                return Ok(self.queue.pop_front());
            }
        }
    }

    fn seek(&mut self, secs: f64) -> Result<(), String> {
        self.load_cues();
        let target = (secs.max(0.0) * 1_000_000.0) as i64;
        let at = self
            .cues
            .iter()
            .rev()
            .find(|c| c.0 <= target)
            .map(|c| c.1)
            .unwrap_or(self.first_cluster);
        self.pos = at;
        self.in_cluster = false;
        self.cluster_end = None;
        self.queue.clear();
        self.eof = false;
        self.waiting_key = true;
        self.skip_until_us = Some(target.saturating_sub(2_000_000).max(0));
        Ok(())
    }

    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        let n = id as u64;
        if !self.audio_codecs.iter().any(|a| a.0 == n) {
            return Err("unknown audio track".into());
        }
        self.selected = n;
        self.info.selected_audio = Some(id);
        self.queue.retain(|p| p.kind != PacketKind::Audio);
        Ok(())
    }
}
