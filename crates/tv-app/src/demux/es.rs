pub struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0 }
    }

    pub fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.pos / 8)?;
        let bit = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Some(bit as u32)
    }

    pub fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }

    pub fn skip(&mut self, n: usize) -> Option<()> {
        if self.pos + n > self.data.len() * 8 {
            return None;
        }
        self.pos += n;
        Some(())
    }

    pub fn ue(&mut self) -> Option<u64> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        if zeros == 0 {
            return Some(0);
        }
        Some((1u64 << zeros) - 1 + self.bits(zeros)? as u64)
    }

    pub fn se(&mut self) -> Option<i64> {
        let v = self.ue()?;
        Some(if v & 1 == 1 { v.div_ceil(2) as i64 } else { -((v / 2) as i64) })
    }
}

pub fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

pub fn split_annexb(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (n, &s) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).map(|e| e - 3).unwrap_or(data.len());
        while end > s && data[end - 1] == 0 {
            end -= 1;
        }
        if end > s {
            out.push(&data[s..end]);
        }
    }
    out
}

pub fn h264_nal_type(nal: &[u8]) -> u8 {
    nal.first().map(|b| b & 0x1F).unwrap_or(0)
}

pub fn hevc_nal_type(nal: &[u8]) -> u8 {
    nal.first().map(|b| (b >> 1) & 0x3F).unwrap_or(0)
}

pub fn h264_is_key(annexb: &[u8]) -> bool {
    let nals = split_annexb(annexb);
    nals.iter().any(|n| h264_nal_type(n) == 5)
        || nals.iter().any(|n| h264_nal_type(n) == 7) && nals.iter().any(|n| h264_intra_slice(n))
}

fn h264_intra_slice(nal: &[u8]) -> bool {
    if h264_nal_type(nal) != 1 {
        return false;
    }
    let head = unescape(&nal[1..nal.len().min(16)]);
    let mut r = BitReader::new(&head);
    r.ue().is_some_and(|first_mb| first_mb == 0)
        && r.ue().is_some_and(|slice_type| matches!(slice_type % 5, 2 | 4))
}

pub fn hevc_is_key(annexb: &[u8]) -> bool {
    split_annexb(annexb)
        .iter()
        .any(|n| (16..=23).contains(&hevc_nal_type(n)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpsInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub profile_idc: u8,
    pub level_idc: u8,
    pub chroma_format: u8,
    pub frame_mbs_only: bool,
    pub frame_num_bits: u8,
    pub separate_planes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldInfo {
    pub bottom: bool,
    pub frame_num: u32,
    pub idr: bool,
}

pub fn h264_field_info(annexb: &[u8], sps: &SpsInfo) -> Option<FieldInfo> {
    if sps.frame_mbs_only {
        return None;
    }
    let nals = split_annexb(annexb);
    let nal = nals.iter().find(|n| matches!(h264_nal_type(n), 1 | 5))?;
    let head = unescape(nal.get(1..nal.len().min(24))?);
    let mut r = BitReader::new(&head);
    r.ue()?;
    r.ue()?;
    r.ue()?;
    if sps.separate_planes {
        r.skip(2)?;
    }
    let frame_num = r.bits(sps.frame_num_bits as u32)?;
    if r.bit()? == 0 {
        return None;
    }
    let bottom = r.bit()? == 1;
    Some(FieldInfo { bottom, frame_num, idr: h264_nal_type(nal) == 5 })
}

pub fn strip_access_unit_delimiters(annexb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(annexb.len());
    for nal in split_annexb(annexb) {
        if h264_nal_type(nal) != 9 {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(nal);
        }
    }
    out
}

const MAX_PICTURE_SIDE: u64 = 16384;
const MAX_REF_FRAMES_IN_CYCLE: u64 = 255;

fn picture_info(width: u64, height: u64, depth: u64) -> Option<SpsInfo> {
    let sane = (1..=MAX_PICTURE_SIDE).contains(&width)
        && (1..=MAX_PICTURE_SIDE).contains(&height)
        && (8..=16).contains(&depth);
    sane.then_some(SpsInfo {
        width: width as u32,
        height: height as u32,
        bit_depth: depth as u8,
        profile_idc: 0,
        level_idc: 0,
        chroma_format: 1,
        frame_mbs_only: true,
        frame_num_bits: 4,
        separate_planes: false,
    })
}

fn skip_h264_scaling_list(r: &mut BitReader, size: usize) -> Option<()> {
    let mut last = 8i64;
    let mut next = 8i64;
    for _ in 0..size {
        if next != 0 {
            let delta = r.se()?;
            next = (last + delta + 256) % 256;
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

pub fn h264_sps(nal: &[u8]) -> Option<SpsInfo> {
    let raw = unescape(nal.get(1..)?);
    let mut r = BitReader::new(&raw);
    let profile = r.bits(8)?;
    r.skip(8)?;
    let level = r.bits(8)?;
    r.ue()?;
    let mut chroma = 1u64;
    let mut depth = 8u64;
    let mut separate_planes = false;
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        chroma = r.ue()?;
        if chroma == 3 {
            separate_planes = r.bit()? == 1;
        }
        depth = r.ue()? + 8;
        r.ue()?;
        r.skip(1)?;
        if r.bit()? == 1 {
            let lists = if chroma != 3 { 8 } else { 12 };
            for i in 0..lists {
                if r.bit()? == 1 {
                    skip_h264_scaling_list(&mut r, if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    let frame_num_bits = r.ue()? + 4;
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.skip(1)?;
            r.se()?;
            r.se()?;
            let cycle = r.ue()?;
            if cycle > MAX_REF_FRAMES_IN_CYCLE {
                return None;
            }
            for _ in 0..cycle {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?;
    r.skip(1)?;
    let width_mbs = r.ue()? + 1;
    let height_units = r.ue()? + 1;
    let frame_mbs_only = r.bit()? as u64;
    if frame_mbs_only == 0 {
        r.skip(1)?;
    }
    r.skip(1)?;
    let (mut cl, mut cr, mut ct, mut cb) = (0u64, 0u64, 0u64, 0u64);
    if r.bit()? == 1 {
        cl = r.ue()?;
        cr = r.ue()?;
        ct = r.ue()?;
        cb = r.ue()?;
    }
    let (unit_x, unit_y) = match chroma {
        0 => (1, 2 - frame_mbs_only),
        1 => (2, 2 * (2 - frame_mbs_only)),
        2 => (2, 2 - frame_mbs_only),
        _ => (1, 2 - frame_mbs_only),
    };
    let width = (width_mbs * 16).checked_sub(unit_x * (cl + cr))?;
    let height = (height_units * 16 * (2 - frame_mbs_only)).checked_sub(unit_y * (ct + cb))?;
    picture_info(width, height, depth).map(|s| SpsInfo {
        profile_idc: profile as u8,
        level_idc: level as u8,
        chroma_format: chroma as u8,
        frame_mbs_only: frame_mbs_only == 1,
        frame_num_bits: frame_num_bits.min(16) as u8,
        separate_planes,
        ..s
    })
}

pub fn hevc_sps(nal: &[u8]) -> Option<SpsInfo> {
    let raw = unescape(nal.get(2..)?);
    let mut r = BitReader::new(&raw);
    r.skip(4)?;
    let sub_layers = r.bits(3)?;
    r.skip(1)?;
    r.skip(3)?;
    let profile = r.bits(5)?;
    r.skip(80)?;
    let level = r.bits(8)?;
    let mut profile_present = Vec::new();
    let mut level_present = Vec::new();
    for _ in 0..sub_layers {
        profile_present.push(r.bit()? == 1);
        level_present.push(r.bit()? == 1);
    }
    if sub_layers > 0 {
        for _ in sub_layers..8 {
            r.skip(2)?;
        }
    }
    for i in 0..sub_layers as usize {
        if profile_present[i] {
            r.skip(88)?;
        }
        if level_present[i] {
            r.skip(8)?;
        }
    }
    r.ue()?;
    let chroma = r.ue()?;
    if chroma == 3 {
        r.skip(1)?;
    }
    let width = r.ue()?;
    let height = r.ue()?;
    let (mut cl, mut cr, mut ct, mut cb) = (0u64, 0u64, 0u64, 0u64);
    if r.bit()? == 1 {
        cl = r.ue()?;
        cr = r.ue()?;
        ct = r.ue()?;
        cb = r.ue()?;
    }
    let depth = r.ue()? + 8;
    let sub_w = if chroma == 1 || chroma == 2 { 2 } else { 1 };
    let sub_h = if chroma == 1 { 2 } else { 1 };
    picture_info(
        width.checked_sub(sub_w * (cl + cr))?,
        height.checked_sub(sub_h * (ct + cb))?,
        depth,
    )
    .map(|s| SpsInfo {
        profile_idc: profile as u8,
        level_idc: level as u8,
        chroma_format: chroma as u8,
        ..s
    })
}

pub fn parse_avcc(data: &[u8]) -> Option<(usize, Vec<Vec<u8>>)> {
    if data.len() < 7 || data[0] != 1 {
        return None;
    }
    let len_size = (data[4] & 3) as usize + 1;
    let mut sets = Vec::new();
    let mut at = 6;
    let sps = (data[5] & 0x1F) as usize;
    for _ in 0..sps {
        let n = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
        sets.push(data.get(at + 2..at + 2 + n)?.to_vec());
        at += 2 + n;
    }
    let pps = *data.get(at)? as usize;
    at += 1;
    for _ in 0..pps {
        let n = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
        sets.push(data.get(at + 2..at + 2 + n)?.to_vec());
        at += 2 + n;
    }
    Some((len_size, sets))
}

pub fn parse_hvcc(data: &[u8]) -> Option<(usize, Vec<Vec<u8>>)> {
    if data.len() < 23 {
        return None;
    }
    let len_size = (data[21] & 3) as usize + 1;
    let arrays = data[22] as usize;
    let mut at = 23;
    let mut sets = Vec::new();
    for _ in 0..arrays {
        let count = u16::from_be_bytes([*data.get(at + 1)?, *data.get(at + 2)?]) as usize;
        at += 3;
        for _ in 0..count {
            let n = u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
            sets.push(data.get(at + 2..at + 2 + n)?.to_vec());
            at += 2 + n;
        }
    }
    Some((len_size, sets))
}

pub fn length_prefixed_to_annexb(
    sample: &[u8],
    len_size: usize,
    prefix_sets: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(sample.len() + 64);
    for set in prefix_sets {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(set);
    }
    let mut at = 0;
    while at < sample.len() {
        let head = sample
            .get(at..at + len_size)
            .ok_or("a video sample ends inside a length field")?;
        let n = head.iter().fold(0u64, |a, b| (a << 8) | *b as u64);
        at += len_size;
        let end = (at as u64)
            .checked_add(n)
            .filter(|e| *e <= sample.len() as u64)
            .ok_or("a video sample has a NAL unit longer than the sample")?;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&sample[at..end as usize]);
        at = end as usize;
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub codec: &'static str,
    pub channels: u16,
    pub sample_rate: u32,
}

const AAC_RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

pub fn adts_format(h: &[u8]) -> Option<AudioFormat> {
    if h.len() < 7 || h[0] != 0xFF || h[1] & 0xF6 != 0xF0 {
        return None;
    }
    let rate = *AAC_RATES.get(((h[2] >> 2) & 0xF) as usize)?;
    let channels = (((h[2] & 1) << 2) | (h[3] >> 6)) as u16;
    Some(AudioFormat {
        codec: "aac",
        channels: if channels == 7 { 8 } else { channels.max(1) },
        sample_rate: rate,
    })
}

pub fn split_adts(data: &[u8]) -> Vec<&[u8]> {
    let mut frames = Vec::new();
    let mut i = 0;
    while i + 7 <= data.len() {
        if data[i] != 0xFF || data[i + 1] & 0xF6 != 0xF0 {
            i += 1;
            continue;
        }
        let len = (usize::from(data[i + 3] & 3) << 11)
            | (usize::from(data[i + 4]) << 3)
            | usize::from(data[i + 5] >> 5);
        if len < 7 || i + len > data.len() {
            break;
        }
        frames.push(&data[i..i + len]);
        i += len;
    }
    frames
}

pub struct AscInfo {
    pub object_type: u8,
    pub sample_rate: u32,
    pub channels: u16,
    rate_index: u8,
    channel_config: u8,
}

pub fn parse_asc(asc: &[u8]) -> Option<AscInfo> {
    let mut r = BitReader::new(asc);
    let mut object_type = r.bits(5)?;
    if object_type == 31 {
        object_type = 32 + r.bits(6)?;
    }
    let index = r.bits(4)?;
    let rate = if index == 15 {
        r.bits(24)?
    } else {
        *AAC_RATES.get(index as usize)?
    };
    let channel_config = r.bits(4)?;
    Some(AscInfo {
        object_type: object_type as u8,
        sample_rate: rate,
        channels: if channel_config == 7 { 8 } else { channel_config.max(1) as u16 },
        rate_index: if index == 15 { 0xFF } else { index as u8 },
        channel_config: channel_config as u8,
    })
}

pub fn adts_wrap(asc: &AscInfo, frame: &[u8]) -> Option<Vec<u8>> {
    if asc.rate_index > 12 || asc.object_type == 0 || asc.object_type > 4 {
        return None;
    }
    let len = frame.len() + 7;
    if len >= 1 << 13 {
        return None;
    }
    let ch = asc.channel_config;
    let mut out = Vec::with_capacity(len);
    out.push(0xFF);
    out.push(0xF1);
    out.push(((asc.object_type - 1) << 6) | (asc.rate_index << 2) | ((ch >> 2) & 1));
    out.push(((ch & 3) << 6) | ((len >> 11) as u8 & 3));
    out.push((len >> 3) as u8);
    out.push((((len & 7) as u8) << 5) | 0x1F);
    out.push(0xFC);
    out.extend_from_slice(frame);
    Some(out)
}

pub fn mpeg_audio_format(h: &[u8]) -> Option<AudioFormat> {
    if h.len() < 4 || h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
        return None;
    }
    let version = (h[1] >> 3) & 3;
    let layer = (h[1] >> 1) & 3;
    let rate_index = ((h[2] >> 2) & 3) as usize;
    if version == 1 || layer == 0 || rate_index == 3 {
        return None;
    }
    let base = [44100, 48000, 32000][rate_index];
    let rate = match version {
        3 => base,
        2 => base / 2,
        _ => base / 4,
    };
    Some(AudioFormat {
        codec: if layer == 2 { "mp2" } else { "mp3" },
        channels: if (h[3] >> 6) == 3 { 1 } else { 2 },
        sample_rate: rate,
    })
}

const AC3_CHANNELS: [u16; 8] = [2, 1, 2, 3, 3, 4, 4, 5];
const AC3_KBPS: [u32; 19] = [
    32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
];

pub fn ac3_frame_len(h: &[u8]) -> Option<usize> {
    if h.len() < 6 || h[0] != 0x0B || h[1] != 0x77 {
        return None;
    }
    if h[5] >> 3 > 10 {
        let words = (((h[2] & 7) as usize) << 8 | h[3] as usize) + 1;
        return Some(words * 2);
    }
    let fscod = h[4] >> 6;
    let code = (h[4] & 0x3F) as usize;
    let kbps = *AC3_KBPS.get(code / 2)?;
    let bytes = match fscod {
        0 => kbps * 4,
        1 => ((kbps * 1536 * 125 / 44100) / 2 + (code as u32 & 1)) * 2,
        2 => kbps * 6,
        _ => return None,
    };
    Some(bytes as usize)
}

pub fn split_ac3(data: &[u8]) -> Vec<&[u8]> {
    let mut frames = Vec::new();
    let mut at = 0;
    while let Some(rest) = data.get(at..) {
        let Some(len) = ac3_frame_len(rest).filter(|l| *l >= 8 && *l <= rest.len()) else {
            break;
        };
        frames.push(&rest[..len]);
        at += len;
    }
    frames
}

pub fn ac3_format(h: &[u8]) -> Option<AudioFormat> {
    if h.len() < 8 || h[0] != 0x0B || h[1] != 0x77 {
        return None;
    }
    let bsid = h[5] >> 3;
    let mut r = BitReader::new(&h[2..]);
    if bsid > 10 {
        r.skip(16)?;
        let fscod = r.bits(2)?;
        let rate_code = if fscod == 3 { r.bits(2)? } else { fscod };
        if fscod != 3 {
            r.skip(2)?;
        }
        let acmod = r.bits(3)? as usize;
        let lfe = r.bit()? as u16;
        let base = if fscod == 3 {
            [24000, 22050, 16000][rate_code.min(2) as usize]
        } else {
            [48000, 44100, 32000][rate_code.min(2) as usize]
        };
        return Some(AudioFormat {
            codec: "eac3",
            channels: AC3_CHANNELS[acmod] + lfe,
            sample_rate: base,
        });
    }
    r.skip(16)?;
    let fscod = r.bits(2)? as usize;
    r.skip(6)?;
    r.skip(8)?;
    let acmod = r.bits(3)? as usize;
    if acmod & 1 == 1 && acmod != 1 {
        r.skip(2)?;
    }
    if acmod & 4 != 0 {
        r.skip(2)?;
    }
    if acmod == 2 {
        r.skip(2)?;
    }
    let lfe = r.bit()? as u16;
    Some(AudioFormat {
        codec: "ac3",
        channels: AC3_CHANNELS[acmod] + lfe,
        sample_rate: *[48000, 44100, 32000].get(fscod)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_golomb_reads_the_standard_values() {
        let mut r = BitReader::new(&[0b1010_0110, 0b0100_0000]);
        assert_eq!(r.ue(), Some(0));
        assert_eq!(r.ue(), Some(1));
        assert_eq!(r.ue(), Some(2));
        assert_eq!(r.ue(), Some(3));
    }

    #[test]
    fn annexb_splits_on_three_and_four_byte_start_codes() {
        let data = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9];
        let nals = split_annexb(&data);
        assert_eq!(nals, vec![&[0x67, 1, 2][..], &[0x68, 3][..], &[0x65, 9][..]]);
        assert!(h264_is_key(&data));
    }

    #[test]
    fn adts_header_round_trips_through_the_audio_specific_config() {
        let asc = parse_asc(&[0x11, 0x90]).unwrap();
        assert_eq!((asc.object_type, asc.sample_rate, asc.channels), (2, 48000, 2));
        let framed = adts_wrap(&asc, &[1, 2, 3]).unwrap();
        let f = adts_format(&framed).unwrap();
        assert_eq!((f.sample_rate, f.channels), (48000, 2));
        assert_eq!(split_adts(&framed).len(), 1);
    }

    #[test]
    fn ac3_header_gives_rate_and_channels() {
        let h = [0x0B, 0x77, 0, 0, 0x1E, 0x40, 0xE1, 0, 0, 0];
        let f = ac3_format(&h).unwrap();
        assert_eq!((f.codec, f.sample_rate), ("ac3", 48000));
        assert_eq!(f.channels, 6);
    }

    #[test]
    fn mpeg_audio_layer_two_header() {
        let f = mpeg_audio_format(&[0xFF, 0xFD, 0xA4, 0x00]).unwrap();
        assert_eq!((f.codec, f.sample_rate, f.channels), ("mp2", 48000, 2));
    }
}
