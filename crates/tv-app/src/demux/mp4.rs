use hwmedia::{Chunk, SideData};

use super::es;
use super::source::Source;
use super::{AudioInfo, Demuxer, MediaInfo, Packet, PacketKind, VideoInfo};

const HEAD_READ: usize = 64 * 1024;
const MOOV_LIMIT: u64 = 24 << 20;
const MAX_SAMPLES: usize = 3_000_000;
const READ_AHEAD: usize = 512 * 1024;

pub fn looks_like_mp4(head: &[u8]) -> bool {
    head.len() >= 12 && matches!(&head[4..8], b"ftyp" | b"moov" | b"mdat" | b"free" | b"styp")
}

struct BoxHead {
    kind: [u8; 4],
    start: u64,
    body: u64,
    end: u64,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn boxes(data: &[u8], base: u64) -> Vec<BoxHead> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= data.len() {
        let size = be32(data, at).unwrap_or(0) as u64;
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (header, total) = match size {
            0 => (8, (data.len() - at) as u64),
            1 => match be64(data, at + 8) {
                Some(s) => (16, s),
                None => break,
            },
            n => (8, n),
        };
        if total < header {
            break;
        }
        let end = (at as u64 + total).min(data.len() as u64);
        out.push(BoxHead {
            kind,
            start: base + at as u64,
            body: base + at as u64 + header,
            end: base + end,
        });
        at = end as usize;
    }
    out
}

fn children<'a>(data: &'a [u8], base: u64, parent: &BoxHead) -> (&'a [u8], u64) {
    let from = (parent.body - base) as usize;
    let to = (parent.end - base) as usize;
    (&data[from..to.min(data.len())], parent.body)
}

fn find<'a>(data: &'a [u8], base: u64, kind: &[u8; 4]) -> Option<(&'a [u8], u64)> {
    boxes(data, base)
        .into_iter()
        .find(|b| &b.kind == kind)
        .map(|b| children(data, base, &b))
}

#[derive(Default)]
struct Track {
    kind: [u8; 4],
    timescale: u32,
    duration: u64,
    codec: String,
    width: u32,
    height: u32,
    channels: u16,
    rate: u32,
    lang: Option<String>,
    config: Vec<u8>,
    sizes: Vec<u32>,
    fixed_size: u32,
    sample_count: u32,
    stts: Vec<(u32, u32)>,
    ctts: Vec<(u32, i32)>,
    stsc: Vec<(u32, u32)>,
    offsets: Vec<u64>,
    sync: Option<Vec<u32>>,
    id: u32,
    edit_shift: i64,
}

struct Sample {
    offset: u64,
    size: u32,
    pts_us: i64,
    key: bool,
}

fn parse_stsd(t: &mut Track, data: &[u8], base: u64) {
    let Some(entry) = boxes(&data[8.min(data.len())..], base + 8).into_iter().next() else {
        return;
    };
    let body = &data[(entry.body - base) as usize..(entry.end - base) as usize];
    t.codec = String::from_utf8_lossy(&entry.kind).to_string();
    if &t.kind == b"vide" {
        if body.len() >= 78 {
            t.width = u16::from_be_bytes([body[24], body[25]]) as u32;
            t.height = u16::from_be_bytes([body[26], body[27]]) as u32;
        }
        let inner = body.get(78..).unwrap_or(&[]);
        for b in boxes(inner, 0) {
            let payload = &inner[(b.body as usize).min(inner.len())..(b.end as usize).min(inner.len())];
            match &b.kind {
                b"avcC" | b"hvcC" => t.config = payload.to_vec(),
                _ => {}
            }
        }
    } else if body.len() >= 28 {
        t.channels = u16::from_be_bytes([body[16], body[17]]);
        t.rate = u16::from_be_bytes([body[24], body[25]]) as u32;
        let version = u16::from_be_bytes([body[8], body[9]]);
        let skip = match version {
            1 => 16,
            2 => 36,
            _ => 0,
        };
        let inner = body.get(28 + skip..).unwrap_or(&[]);
        for b in boxes(inner, 0) {
            let payload = &inner[(b.body as usize).min(inner.len())..(b.end as usize).min(inner.len())];
            match &b.kind {
                b"esds" => {
                    if let Some(asc) = esds_config(payload) {
                        t.config = asc;
                    }
                }
                b"dac3" | b"dec3" => {}
                _ => {}
            }
        }
    }
}

fn esds_config(payload: &[u8]) -> Option<Vec<u8>> {
    let mut at = 4;
    let mut in_decoder_specific = false;
    while at + 2 <= payload.len() {
        let tag = payload[at];
        at += 1;
        let mut len = 0usize;
        for _ in 0..4 {
            let b = *payload.get(at)?;
            at += 1;
            len = (len << 7) | (b & 0x7F) as usize;
            if b & 0x80 == 0 {
                break;
            }
        }
        match tag {
            0x03 => at += 3,
            0x04 => {
                at += 13;
                in_decoder_specific = true;
            }
            0x05 if in_decoder_specific => return payload.get(at..at + len).map(|s| s.to_vec()),
            _ => at += len,
        }
    }
    None
}

fn parse_trak(data: &[u8], base: u64) -> Option<Track> {
    let mut t = Track::default();
    let (mdia, mdia_base) = find(data, base, b"mdia")?;
    if let Some((tkhd, _)) = find(data, base, b"tkhd") {
        let v = *tkhd.first()?;
        t.id = be32(tkhd, if v == 1 { 20 } else { 12 })?;
    }
    if let Some((edts, edts_base)) = find(data, base, b"edts")
        && let Some((elst, _)) = find(edts, edts_base, b"elst")
    {
        let version = elst[0];
        let count = be32(elst, 4)?;
        if count >= 1 {
            let media_time = if version == 1 {
                be64(elst, 8 + 8)? as i64
            } else {
                be32(elst, 8 + 4)? as i32 as i64
            };
            if media_time > 0 {
                t.edit_shift = media_time;
            }
        }
    }
    let (mdhd, _) = find(mdia, mdia_base, b"mdhd")?;
    if mdhd[0] == 1 {
        t.timescale = be32(mdhd, 20)?;
        t.duration = be64(mdhd, 24)?;
        let l = u16::from_be_bytes([*mdhd.get(32)?, *mdhd.get(33)?]);
        t.lang = lang_of(l);
    } else {
        t.timescale = be32(mdhd, 12)?;
        t.duration = be32(mdhd, 16)? as u64;
        let l = u16::from_be_bytes([*mdhd.get(20)?, *mdhd.get(21)?]);
        t.lang = lang_of(l);
    }
    let (hdlr, _) = find(mdia, mdia_base, b"hdlr")?;
    t.kind = hdlr.get(8..12)?.try_into().ok()?;
    let (minf, minf_base) = find(mdia, mdia_base, b"minf")?;
    let (stbl, stbl_base) = find(minf, minf_base, b"stbl")?;
    for b in boxes(stbl, stbl_base) {
        let (body, body_base) = children(stbl, stbl_base, &b);
        match &b.kind {
            b"stsd" => parse_stsd(&mut t, body, body_base),
            b"stts" => {
                for i in 0..be32(body, 4)? as usize {
                    t.stts.push((be32(body, 8 + i * 8)?, be32(body, 12 + i * 8)?));
                }
            }
            b"ctts" => {
                for i in 0..be32(body, 4)? as usize {
                    t.ctts.push((be32(body, 8 + i * 8)?, be32(body, 12 + i * 8)? as i32));
                }
            }
            b"stsc" => {
                for i in 0..be32(body, 4)? as usize {
                    t.stsc.push((be32(body, 8 + i * 12)?, be32(body, 12 + i * 12)?));
                }
            }
            b"stsz" => {
                t.fixed_size = be32(body, 4)?;
                t.sample_count = be32(body, 8)?;
                if t.fixed_size == 0 {
                    if t.sample_count as usize > MAX_SAMPLES {
                        return None;
                    }
                    for i in 0..t.sample_count as usize {
                        t.sizes.push(be32(body, 12 + i * 4)?);
                    }
                }
            }
            b"stco" => {
                for i in 0..be32(body, 4)? as usize {
                    t.offsets.push(be32(body, 8 + i * 4)? as u64);
                }
            }
            b"co64" => {
                for i in 0..be32(body, 4)? as usize {
                    t.offsets.push(be64(body, 8 + i * 8)?);
                }
            }
            b"stss" => {
                let mut v = Vec::new();
                for i in 0..be32(body, 4)? as usize {
                    v.push(be32(body, 8 + i * 4)?);
                }
                t.sync = Some(v);
            }
            _ => {}
        }
    }
    Some(t)
}

fn lang_of(code: u16) -> Option<String> {
    if code == 0 || code == 0x7FFF {
        return None;
    }
    let c = |s: u16| ((s & 0x1F) as u8 + 0x60) as char;
    let s: String = [c(code >> 10), c(code >> 5), c(code)].iter().collect();
    (s != "und").then_some(s)
}

fn samples_of(t: &Track) -> Vec<Sample> {
    let count = t.sample_count as usize;
    let mut out = Vec::with_capacity(count);
    let mut dts = Vec::with_capacity(count);
    let mut acc = 0i64;
    for &(n, delta) in &t.stts {
        for _ in 0..n {
            dts.push(acc);
            acc += delta as i64;
        }
    }
    let mut cts = vec![0i64; count];
    let mut i = 0;
    for &(n, off) in &t.ctts {
        for _ in 0..n {
            if i < count {
                cts[i] = off as i64;
                i += 1;
            }
        }
    }
    let mut sample = 0usize;
    for (chunk, &offset) in t.offsets.iter().enumerate() {
        let per = t
            .stsc
            .iter()
            .rev()
            .find(|e| e.0 as usize <= chunk + 1)
            .map(|e| e.1 as usize)
            .unwrap_or(1);
        let mut at = offset;
        for _ in 0..per {
            if sample >= count || sample >= dts.len() {
                return out;
            }
            let size = if t.fixed_size != 0 { t.fixed_size } else { t.sizes[sample] };
            let ticks = dts[sample] + cts[sample] - t.edit_shift;
            let key = match &t.sync {
                Some(v) => v.binary_search(&(sample as u32 + 1)).is_ok(),
                None => true,
            };
            out.push(Sample {
                offset: at,
                size,
                pts_us: (ticks * 1_000_000) / t.timescale.max(1) as i64,
                key,
            });
            at += size as u64;
            sample += 1;
        }
    }
    out
}

struct Lane {
    id: i64,
    samples: Vec<Sample>,
    next: usize,
}

pub struct Mp4Demuxer {
    source: Box<dyn Source>,
    info: MediaInfo,
    video: Option<Lane>,
    audios: Vec<(Lane, Option<es::AscInfo>, String)>,
    selected: usize,
    prefix: Vec<Vec<u8>>,
    len_size: usize,
    hevc: bool,
    cache: Vec<u8>,
    cache_start: u64,
}

impl Mp4Demuxer {
    pub fn open(mut source: Box<dyn Source>, start_secs: f64) -> Result<Mp4Demuxer, String> {
        let moov = locate_moov(&mut *source)?;
        let (inner, inner_base) = (&moov[8..], 8u64);
        let mut tracks = Vec::new();
        for b in boxes(inner, inner_base) {
            if &b.kind == b"trak" {
                let (body, base) = children(inner, inner_base, &b);
                if let Some(t) = parse_trak(body, base) {
                    tracks.push(t);
                }
            }
        }
        let video_track = tracks.iter().position(|t| &t.kind == b"vide");
        let mut info = MediaInfo::default();
        let mut prefix = Vec::new();
        let mut len_size = 4;
        let mut hevc = false;
        let mut video = None;
        if let Some(i) = video_track {
            let t = &tracks[i];
            hevc = matches!(t.codec.as_str(), "hvc1" | "hev1");
            let h264 = matches!(t.codec.as_str(), "avc1" | "avc3");
            if !hevc && !h264 {
                return Err(format!("This file has {} video, which is not supported here", t.codec));
            }
            let parsed = if hevc { es::parse_hvcc(&t.config) } else { es::parse_avcc(&t.config) };
            let (ls, sets) = parsed.ok_or("the video configuration box is unreadable")?;
            len_size = ls;
            let sps = sets.iter().find_map(|n| {
                if hevc && es::hevc_nal_type(n) == 33 {
                    es::hevc_sps(n)
                } else if !hevc && es::h264_nal_type(n) == 7 {
                    es::h264_sps(n)
                } else {
                    None
                }
            });
            let (w, h, depth) = sps
                .map(|s| (s.width, s.height, s.bit_depth))
                .unwrap_or((t.width, t.height, 8));
            let samples = samples_of(t);
            let secs = t.duration as f64 / t.timescale.max(1) as f64;
            info.duration_secs = secs;
            info.video = Some(VideoInfo {
                codec: if hevc { "hevc" } else { "h264" }.into(),
                width: w,
                height: h,
                frame_rate: (secs > 0.0).then(|| (samples.len() as f64 / secs) as f32),
                bit_depth: depth,
                side_data: Vec::new(),
            });
            prefix = sets;
            video = Some(Lane { id: t.id as i64, samples, next: 0 });
        }
        let mut audios = Vec::new();
        for t in tracks.iter().filter(|t| &t.kind == b"soun") {
            let (codec, asc) = match t.codec.as_str() {
                "mp4a" => match es::parse_asc(&t.config) {
                    Some(a) if (1..=4).contains(&a.object_type) => ("aac", Some(a)),
                    _ => continue,
                },
                "ac-3" => ("ac3", None),
                "ec-3" => ("eac3", None),
                _ => continue,
            };
            let (rate, channels) = match &asc {
                Some(a) => (a.sample_rate, a.channels),
                None => (t.rate, t.channels),
            };
            info.audio.push(AudioInfo {
                id: t.id as i64,
                codec: codec.into(),
                channels,
                sample_rate: rate,
                lang: t.lang.clone(),
                title: None,
                side_data: asc
                    .as_ref()
                    .map(|_| vec![SideData::AudioSpecificConfig(t.config.clone())])
                    .unwrap_or_default(),
            });
            audios.push((Lane { id: t.id as i64, samples: samples_of(t), next: 0 }, asc, codec.to_string()));
        }
        if video.is_none() {
            return Err("This file has no video track".into());
        }
        info.selected_audio = audios.first().map(|a| a.0.id);
        let mut d = Mp4Demuxer {
            source,
            info,
            video,
            audios,
            selected: 0,
            prefix,
            len_size,
            hevc,
            cache: Vec::new(),
            cache_start: 0,
        };
        if start_secs > 0.0 {
            d.seek(start_secs)?;
        }
        Ok(d)
    }

    fn read(&mut self, offset: u64, size: u32) -> Result<Vec<u8>, String> {
        let end = offset + size as u64;
        let have_end = self.cache_start + self.cache.len() as u64;
        if offset < self.cache_start || end > have_end {
            self.cache = self.source.read_at(offset, (size as usize).max(READ_AHEAD))?;
            self.cache_start = offset;
        }
        let from = (offset - self.cache_start) as usize;
        let to = from + size as usize;
        self.cache
            .get(from..to)
            .map(|s| s.to_vec())
            .ok_or_else(|| "the file ends inside a sample".into())
    }

    fn video_packet(&mut self, s: &Sample, first: bool) -> Result<Packet, String> {
        let raw = self.read(s.offset, s.size)?;
        let sets: &[Vec<u8>] = if s.key || first { &self.prefix } else { &[] };
        let data = es::length_prefixed_to_annexb(&raw, self.len_size, sets)?;
        let _ = self.hevc;
        Ok(Packet {
            kind: PacketKind::Video,
            chunk: Chunk::new(data, s.pts_us, s.key),
        })
    }
}

fn locate_moov(source: &mut dyn Source) -> Result<Vec<u8>, String> {
    let size = source.size().ok_or("an MP4 needs a source with a known size")?;
    let mut at = 0u64;
    while at + 8 <= size {
        let head = source.read_at(at, 16)?;
        if head.len() < 8 {
            break;
        }
        let mut len = be32(&head, 0).unwrap_or(0) as u64;
        let kind: [u8; 4] = head[4..8].try_into().unwrap();
        if len == 1 {
            len = be64(&head, 8).ok_or("a box has a truncated size")?;
        } else if len == 0 {
            len = size - at;
        }
        if len < 8 {
            break;
        }
        if &kind == b"moov" {
            if len > MOOV_LIMIT {
                return Err("The movie index is too large for this TV".into());
            }
            let mut out = Vec::with_capacity(len as usize);
            let mut got = 0u64;
            while got < len {
                let part = source.read_at(at + got, ((len - got) as usize).min(1 << 20))?;
                if part.is_empty() {
                    return Err("the movie index is cut short".into());
                }
                got += part.len() as u64;
                out.extend_from_slice(&part);
            }
            if be32(&out, 0) == Some(1) {
                out.drain(8..16);
            }
            return Ok(out);
        }
        at += len;
    }
    let _ = HEAD_READ;
    Err("This file has no movie index".into())
}

impl Demuxer for Mp4Demuxer {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn next(&mut self) -> Result<Option<Packet>, String> {
        let video_next = self
            .video
            .as_ref()
            .and_then(|l| l.samples.get(l.next))
            .map(|s| s.pts_us);
        let audio_next = self
            .audios
            .get(self.selected)
            .and_then(|a| a.0.samples.get(a.0.next))
            .map(|s| s.pts_us);
        let take_video = match (video_next, audio_next) {
            (None, None) => return Ok(None),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(v), Some(a)) => v <= a,
        };
        if take_video {
            let lane = self.video.as_mut().unwrap();
            let first = lane.next == 0;
            let s = Sample { ..*&lane.samples[lane.next] };
            lane.next += 1;
            return self.video_packet(&s, first).map(Some);
        }
        let (lane, asc, _) = &mut self.audios[self.selected];
        let s = Sample { ..*&lane.samples[lane.next] };
        lane.next += 1;
        let asc_ref = asc.as_ref().map(|a| (a.object_type, a.sample_rate));
        let _ = asc_ref;
        let raw = self.read(s.offset, s.size)?;
        Ok(Some(Packet {
            kind: PacketKind::Audio,
            chunk: Chunk::new(raw, s.pts_us, true),
        }))
    }

    fn seek(&mut self, secs: f64) -> Result<(), String> {
        let target = (secs.max(0.0) * 1_000_000.0) as i64;
        if let Some(lane) = self.video.as_mut() {
            let mut at = 0;
            for (i, s) in lane.samples.iter().enumerate() {
                if s.key && s.pts_us <= target {
                    at = i;
                }
                if s.pts_us > target + 10_000_000 {
                    break;
                }
            }
            lane.next = at;
        }
        for (lane, _, _) in &mut self.audios {
            lane.next = lane.samples.partition_point(|s| s.pts_us < target);
        }
        Ok(())
    }

    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        let i = self
            .audios
            .iter()
            .position(|a| a.0.id == id)
            .ok_or("unknown audio track")?;
        self.selected = i;
        self.info.selected_audio = Some(id);
        Ok(())
    }
}
