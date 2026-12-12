use hwmedia::{Chunk, SideData};

use super::es;
use super::source::Source;
use super::{AudioInfo, Demuxer, MediaInfo, Packet, PacketKind, VideoInfo};

pub const MOOV_LIMIT: u64 = 24 << 20;
pub const SAMPLE_BUDGET: usize = MOOV_LIMIT as usize / std::mem::size_of::<Sample>();
pub const TOTAL_SAMPLE_BUDGET: usize = 2 * SAMPLE_BUDGET;
pub const MEMORY_BUDGET: usize = 6 * MOOV_LIMIT as usize;
const MAX_SAMPLE_BYTES: u32 = 16 << 20;
const MAX_TRACKS: usize = 32;
const MAX_TOP_LEVEL_BOXES: usize = 1024;
const READ_AHEAD: usize = 512 * 1024;

pub fn looks_like_mp4(head: &[u8]) -> bool {
    head.len() >= 12 && matches!(&head[4..8], b"ftyp" | b"moov" | b"mdat" | b"free" | b"styp")
}

struct BoxHead {
    kind: [u8; 4],
    body: u64,
    end: u64,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    match b.get(at..at.checked_add(4)?)? {
        &[a, b, c, d] => Some(u32::from_be_bytes([a, b, c, d])),
        _ => None,
    }
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    match b.get(at..at.checked_add(8)?)? {
        &[a, b, c, d, e, f, g, h] => Some(u64::from_be_bytes([a, b, c, d, e, f, g, h])),
        _ => None,
    }
}

struct Boxes<'a> {
    data: &'a [u8],
    base: u64,
    at: usize,
}

fn boxes(data: &[u8], base: u64) -> Boxes<'_> {
    Boxes { data, base, at: 0 }
}

impl Iterator for Boxes<'_> {
    type Item = BoxHead;

    fn next(&mut self) -> Option<BoxHead> {
        let at = self.at;
        let kind = match self.data.get(at.checked_add(4)?..at.checked_add(8)?)? {
            &[a, b, c, d] => [a, b, c, d],
            _ => return None,
        };
        let size = be32(self.data, at)? as u64;
        let remaining = (self.data.len() - at) as u64;
        let (header, total) = match size {
            0 => (8, remaining),
            1 => (16, be64(self.data, at + 8)?),
            n => (8, n),
        };
        if total < header || header > remaining {
            return None;
        }
        let total = total.min(remaining);
        self.at = at + total as usize;
        Some(BoxHead {
            kind,
            body: self.base + at as u64 + header,
            end: self.base + at as u64 + total,
        })
    }
}

fn children<'a>(data: &'a [u8], base: u64, parent: &BoxHead) -> (&'a [u8], u64) {
    let to = ((parent.end - base) as usize).min(data.len());
    let from = ((parent.body - base) as usize).min(to);
    (&data[from..to], parent.body)
}

fn find<'a>(data: &'a [u8], base: u64, kind: &[u8; 4]) -> Option<(&'a [u8], u64)> {
    boxes(data, base)
        .find(|b| &b.kind == kind)
        .map(|b| children(data, base, &b))
}

fn rows<const N: usize>(body: &[u8], count_at: usize, first: usize) -> Result<&[[u8; N]], String> {
    let short = || "The movie index has a table shorter than it says".to_string();
    let count = be32(body, count_at).ok_or_else(short)? as usize;
    let bytes = count.checked_mul(N).ok_or_else(short)?;
    let end = first.checked_add(bytes).ok_or_else(short)?;
    let raw = body.get(first..end).ok_or_else(short)?;
    Ok(raw.as_chunks::<N>().0)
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

#[derive(Clone, Copy)]
struct Sample {
    offset: u64,
    size: u32,
    pts_us: i64,
    key: bool,
}

fn parse_stsd(t: &mut Track, data: &[u8], base: u64) {
    let Some(entry) = boxes(data.get(8..).unwrap_or(&[]), base + 8).next() else {
        return;
    };
    let (body, _) = children(data, base, &entry);
    t.codec = String::from_utf8_lossy(&entry.kind).to_string();
    if &t.kind == b"vide" {
        if let Some(&[w0, w1, h0, h1]) = body.get(24..28) {
            t.width = u16::from_be_bytes([w0, w1]) as u32;
            t.height = u16::from_be_bytes([h0, h1]) as u32;
        }
        let inner = body.get(78..).unwrap_or(&[]);
        for b in boxes(inner, 0) {
            let (payload, _) = children(inner, 0, &b);
            if matches!(&b.kind, b"avcC" | b"hvcC") {
                t.config = payload.to_vec();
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
            let (payload, _) = children(inner, 0, &b);
            if &b.kind == b"esds"
                && let Some(asc) = esds_config(payload)
            {
                t.config = asc;
            }
        }
    }
}

fn esds_config(payload: &[u8]) -> Option<Vec<u8>> {
    let mut at = 4usize;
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
            0x05 if in_decoder_specific => {
                return payload.get(at..at.checked_add(len)?).map(|s| s.to_vec());
            }
            _ => at = at.checked_add(len)?,
        }
    }
    None
}

fn parse_stbl(t: &mut Track, stbl: &[u8], stbl_base: u64) -> Result<(), String> {
    for b in boxes(stbl, stbl_base) {
        let (body, body_base) = children(stbl, stbl_base, &b);
        match &b.kind {
            b"stsd" => parse_stsd(t, body, body_base),
            b"stts" => {
                t.stts = rows::<8>(body, 4, 8)?
                    .iter()
                    .map(|r| (u32::from_be_bytes([r[0], r[1], r[2], r[3]]), u32::from_be_bytes([r[4], r[5], r[6], r[7]])))
                    .collect();
            }
            b"ctts" => {
                t.ctts = rows::<8>(body, 4, 8)?
                    .iter()
                    .map(|r| (u32::from_be_bytes([r[0], r[1], r[2], r[3]]), i32::from_be_bytes([r[4], r[5], r[6], r[7]])))
                    .collect();
            }
            b"stsc" => {
                t.stsc = rows::<12>(body, 4, 8)?
                    .iter()
                    .map(|r| (u32::from_be_bytes([r[0], r[1], r[2], r[3]]), u32::from_be_bytes([r[4], r[5], r[6], r[7]])))
                    .collect();
            }
            b"stsz" => {
                t.fixed_size = be32(body, 4).ok_or("The sample size table is cut short")?;
                t.sample_count = be32(body, 8).ok_or("The sample size table is cut short")?;
                if t.fixed_size == 0 {
                    t.sizes = rows::<4>(body, 8, 12)?.iter().map(|r| u32::from_be_bytes(*r)).collect();
                }
            }
            b"stco" => {
                t.offsets = rows::<4>(body, 4, 8)?.iter().map(|r| u32::from_be_bytes(*r) as u64).collect();
            }
            b"co64" => {
                t.offsets = rows::<8>(body, 4, 8)?.iter().map(|r| u64::from_be_bytes(*r)).collect();
            }
            b"stss" => {
                t.sync = Some(rows::<4>(body, 4, 8)?.iter().map(|r| u32::from_be_bytes(*r)).collect());
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_trak(data: &[u8], base: u64) -> Result<Option<Track>, String> {
    let mut t = Track::default();
    let Some((mdia, mdia_base)) = find(data, base, b"mdia") else {
        return Ok(None);
    };
    if let Some((tkhd, _)) = find(data, base, b"tkhd") {
        let at = if tkhd.first() == Some(&1) { 20 } else { 12 };
        t.id = be32(tkhd, at).unwrap_or(0);
    }
    if let Some((edts, edts_base)) = find(data, base, b"edts")
        && let Some((elst, _)) = find(edts, edts_base, b"elst")
        && be32(elst, 4).is_some_and(|n| n >= 1)
    {
        let media_time = if elst.first() == Some(&1) {
            be64(elst, 16).map(|v| v as i64)
        } else {
            be32(elst, 12).map(|v| v as i32 as i64)
        };
        if let Some(m) = media_time.filter(|m| *m > 0) {
            t.edit_shift = m;
        }
    }
    let Some((mdhd, _)) = find(mdia, mdia_base, b"mdhd") else {
        return Ok(None);
    };
    let version_one = mdhd.first() == Some(&1);
    let fields = if version_one {
        (be32(mdhd, 20), be64(mdhd, 24), mdhd.get(32..34))
    } else {
        (be32(mdhd, 12), be32(mdhd, 16).map(u64::from), mdhd.get(20..22))
    };
    let (Some(timescale), Some(duration), Some(&[l0, l1])) = fields else {
        return Ok(None);
    };
    t.timescale = timescale;
    t.duration = duration;
    t.lang = lang_of(u16::from_be_bytes([l0, l1]));
    let Some((hdlr, _)) = find(mdia, mdia_base, b"hdlr") else {
        return Ok(None);
    };
    let Some(&[k0, k1, k2, k3]) = hdlr.get(8..12) else {
        return Ok(None);
    };
    t.kind = [k0, k1, k2, k3];
    if &t.kind != b"vide" && &t.kind != b"soun" {
        return Ok(None);
    }
    let Some((minf, minf_base)) = find(mdia, mdia_base, b"minf") else {
        return Ok(None);
    };
    let Some((stbl, stbl_base)) = find(minf, minf_base, b"stbl") else {
        return Ok(None);
    };
    parse_stbl(&mut t, stbl, stbl_base)?;
    Ok(Some(t))
}

fn lang_of(code: u16) -> Option<String> {
    if code == 0 || code == 0x7FFF {
        return None;
    }
    let c = |s: u16| ((s & 0x1F) as u8 + 0x60) as char;
    let s: String = [c(code >> 10), c(code >> 5), c(code)].iter().collect();
    (s != "und").then_some(s)
}

struct Runs<'a, T> {
    runs: &'a [(u32, T)],
    next_run: usize,
    left: u32,
    value: T,
}

impl<'a, T: Copy + Default> Runs<'a, T> {
    fn new(runs: &'a [(u32, T)]) -> Self {
        Runs {
            runs,
            next_run: 0,
            left: 0,
            value: T::default(),
        }
    }

    fn next(&mut self) -> Option<T> {
        loop {
            if self.left > 0 {
                self.left -= 1;
                return Some(self.value);
            }
            let (n, v) = *self.runs.get(self.next_run)?;
            self.next_run += 1;
            self.left = n;
            self.value = v;
        }
    }
}

fn samples_covered_by_chunks(t: &Track) -> u64 {
    let mut total = 0u64;
    let mut run = 0usize;
    for chunk in 0..t.offsets.len() {
        while run + 1 < t.stsc.len() && t.stsc[run + 1].0 as usize <= chunk + 1 {
            run += 1;
        }
        total += match t.stsc.get(run) {
            Some(e) if e.0 as usize <= chunk + 1 => e.1 as u64,
            _ => 1,
        };
    }
    total
}

fn samples_of(t: &Track, budget: &mut usize) -> Result<Vec<Sample>, String> {
    let count = t.sample_count as usize;
    if count > SAMPLE_BUDGET || count > *budget {
        return Err(format!(
            "This file has more samples than this TV can index ({count}), the limit is {SAMPLE_BUDGET} for a track and {TOTAL_SAMPLE_BUDGET} for the file"
        ));
    }
    if t.fixed_size == 0 && t.sizes.len() != count {
        return Err("The sample size table does not match the sample count".into());
    }
    let stts_total: u64 = t.stts.iter().map(|e| e.0 as u64).sum();
    if stts_total != count as u64 {
        return Err("The sample time table does not match the sample count".into());
    }
    let ctts_total: u64 = t.ctts.iter().map(|e| e.0 as u64).sum();
    if !t.ctts.is_empty() && ctts_total != count as u64 {
        return Err("The sample offset table does not match the sample count".into());
    }
    if samples_covered_by_chunks(t) < count as u64 {
        return Err("The chunk tables do not cover every sample".into());
    }
    let timescale = t.timescale.max(1) as i64;
    let mut deltas = Runs::new(&t.stts);
    let mut offsets = Runs::new(&t.ctts);
    let mut out = Vec::with_capacity(count);
    let mut dts = 0i64;
    let mut run = 0usize;
    'chunks: for (chunk, &offset) in t.offsets.iter().enumerate() {
        while run + 1 < t.stsc.len() && t.stsc[run + 1].0 as usize <= chunk + 1 {
            run += 1;
        }
        let per = match t.stsc.get(run) {
            Some(e) if e.0 as usize <= chunk + 1 => e.1,
            _ => 1,
        };
        let mut at = offset;
        for _ in 0..per {
            if out.len() == count {
                break 'chunks;
            }
            let size = if t.fixed_size != 0 {
                t.fixed_size
            } else {
                *t.sizes
                    .get(out.len())
                    .ok_or("The sample size table does not match the sample count")?
            };
            let delta = deltas.next().ok_or("The sample time table does not match the sample count")?;
            let cts = offsets.next().unwrap_or(0);
            let ticks = dts.saturating_add(cts as i64).saturating_sub(t.edit_shift);
            dts = dts.saturating_add(delta as i64);
            out.push(Sample {
                offset: at,
                size,
                pts_us: ticks.saturating_mul(1_000_000) / timescale,
                key: match &t.sync {
                    Some(v) => v.binary_search(&(out.len() as u32 + 1)).is_ok(),
                    None => true,
                },
            });
            at = at.saturating_add(size as u64);
        }
    }
    if out.len() != count {
        return Err("The chunk tables do not cover every sample".into());
    }
    *budget -= count;
    Ok(out)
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
    audios: Vec<Lane>,
    selected: usize,
    prefix: Vec<Vec<u8>>,
    len_size: usize,
    cache: Vec<u8>,
    cache_start: u64,
}

impl Mp4Demuxer {
    pub fn open(mut source: Box<dyn Source>, start_secs: f64) -> Result<Mp4Demuxer, String> {
        let moov = locate_moov(&mut *source)?;
        let (inner, inner_base) = (moov.get(8..).unwrap_or(&[]), 8u64);
        let mut tracks = Vec::new();
        for b in boxes(inner, inner_base) {
            if &b.kind == b"trak" {
                let (body, base) = children(inner, inner_base, &b);
                if let Some(t) = parse_trak(body, base)? {
                    if tracks.len() >= MAX_TRACKS {
                        return Err("This file has more tracks than this TV can index".into());
                    }
                    tracks.push(t);
                }
            }
        }
        let mut budget = TOTAL_SAMPLE_BUDGET;
        let mut info = MediaInfo::default();
        let mut prefix = Vec::new();
        let mut len_size = 4;
        let mut video = None;
        if let Some(t) = tracks.iter().find(|t| &t.kind == b"vide") {
            let hevc = matches!(t.codec.as_str(), "hvc1" | "hev1");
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
            let samples = samples_of(t, &mut budget)?;
            let secs = t.duration as f64 / t.timescale.max(1) as f64;
            info.duration_secs = secs;
            info.video = Some(VideoInfo {
                codec: if hevc { "hevc" } else { "h264" }.into(),
                width: w,
                height: h,
                frame_rate: (secs > 0.0).then(|| (samples.len() as f64 / secs) as f32),
                bit_depth: depth,
                side_data: Vec::new(),
                sps,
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
            audios.push(Lane {
                id: t.id as i64,
                samples: samples_of(t, &mut budget)?,
                next: 0,
            });
        }
        if video.is_none() {
            return Err("This file has no video track".into());
        }
        info.selected_audio = audios.first().map(|a| a.id);
        let mut d = Mp4Demuxer {
            source,
            info,
            video,
            audios,
            selected: 0,
            prefix,
            len_size,
            cache: Vec::new(),
            cache_start: 0,
        };
        if start_secs > 0.0 {
            d.seek(start_secs)?;
        }
        Ok(d)
    }

    fn read(&mut self, offset: u64, size: u32) -> Result<Vec<u8>, String> {
        if size > MAX_SAMPLE_BYTES {
            return Err("A sample is larger than this TV can hold".into());
        }
        let end = offset
            .checked_add(size as u64)
            .ok_or("A sample points past the end of the file")?;
        let have_end = self.cache_start + self.cache.len() as u64;
        if offset < self.cache_start || end > have_end {
            self.cache = self.source.read_at(offset, (size as usize).max(READ_AHEAD))?;
            self.cache_start = offset;
        }
        let from = (offset - self.cache_start) as usize;
        self.cache
            .get(from..from + size as usize)
            .map(|s| s.to_vec())
            .ok_or_else(|| "the file ends inside a sample".into())
    }

    fn video_packet(&mut self, s: &Sample, first: bool) -> Result<Packet, String> {
        let raw = self.read(s.offset, s.size)?;
        let sets: &[Vec<u8>] = if s.key || first { &self.prefix } else { &[] };
        let data = es::length_prefixed_to_annexb(&raw, self.len_size, sets)?;
        Ok(Packet {
            kind: PacketKind::Video,
            chunk: Chunk::new(data, s.pts_us, s.key),
        })
    }
}

fn locate_moov(source: &mut dyn Source) -> Result<Vec<u8>, String> {
    let size = source.size().ok_or("an MP4 needs a source with a known size")?;
    let mut at = 0u64;
    for _ in 0..MAX_TOP_LEVEL_BOXES {
        if at.checked_add(8).is_none_or(|e| e > size) {
            break;
        }
        let head = source.read_at(at, 16)?;
        let (Some(short), kind) = (be32(&head, 0), head.get(4..8)) else {
            break;
        };
        let Some(kind) = kind else { break };
        let (header, mut len) = match short {
            1 => match be64(&head, 8) {
                Some(l) => (16u64, l),
                None => return Err("a box has a truncated size".into()),
            },
            0 => (8, size - at),
            n => (8, n as u64),
        };
        if len < header {
            break;
        }
        if kind == b"moov" {
            if len > MOOV_LIMIT {
                return Err("The movie index is too large for this TV".into());
            }
            if at + len > size {
                return Err("the movie index is cut short".into());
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
            if header == 16 {
                out.drain(8..16);
                len -= 8;
            }
            out.truncate(len as usize);
            return Ok(out);
        }
        at = match at.checked_add(len) {
            Some(n) => n,
            None => break,
        };
    }
    Err("This file has no movie index".into())
}

impl Demuxer for Mp4Demuxer {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn next(&mut self) -> Result<Option<Packet>, String> {
        let video = self
            .video
            .as_ref()
            .and_then(|l| l.samples.get(l.next).copied());
        let audio = self
            .audios
            .get(self.selected)
            .and_then(|a| a.samples.get(a.next).copied());
        let take_video = match (video, audio) {
            (None, None) => return Ok(None),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(v), Some(a)) => v.pts_us <= a.pts_us,
        };
        if let Some(s) = video.filter(|_| take_video) {
            let first = self.video.as_ref().is_some_and(|l| l.next == 0);
            if let Some(l) = self.video.as_mut() {
                l.next += 1;
            }
            return self.video_packet(&s, first).map(Some);
        }
        let Some(s) = audio else {
            return Ok(None);
        };
        if let Some(l) = self.audios.get_mut(self.selected) {
            l.next += 1;
        }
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
                if s.pts_us > target.saturating_add(10_000_000) {
                    break;
                }
            }
            lane.next = at;
        }
        for lane in &mut self.audios {
            lane.next = lane.samples.partition_point(|s| s.pts_us < target);
        }
        Ok(())
    }

    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        let i = self
            .audios
            .iter()
            .position(|a| a.id == id)
            .ok_or("unknown audio track")?;
        self.selected = i;
        self.info.selected_audio = Some(id);
        Ok(())
    }
}
