#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lpcm,
    Ac3,
    Mpeg1,
    Mp3,
    Mpeg2,
    Aac,
    Dts,
    Atrac,
    Dsd,
    Eac3,
    DtsHd,
    TrueHd,
    Dst,
    WmaPro,
    Other(u8),
}

impl Format {
    pub fn from_code(code: u8) -> Format {
        match code {
            1 => Format::Lpcm,
            2 => Format::Ac3,
            3 => Format::Mpeg1,
            4 => Format::Mp3,
            5 => Format::Mpeg2,
            6 => Format::Aac,
            7 => Format::Dts,
            8 => Format::Atrac,
            9 => Format::Dsd,
            10 => Format::Eac3,
            11 => Format::DtsHd,
            12 => Format::TrueHd,
            13 => Format::Dst,
            14 => Format::WmaPro,
            c => Format::Other(c),
        }
    }

    pub fn label(self) -> String {
        match self {
            Format::Lpcm => "PCM".into(),
            Format::Ac3 => "Dolby Digital".into(),
            Format::Mpeg1 => "MPEG-1".into(),
            Format::Mp3 => "MP3".into(),
            Format::Mpeg2 => "MPEG-2".into(),
            Format::Aac => "AAC".into(),
            Format::Dts => "DTS".into(),
            Format::Atrac => "ATRAC".into(),
            Format::Dsd => "DSD".into(),
            Format::Eac3 => "Dolby Digital Plus".into(),
            Format::DtsHd => "DTS-HD".into(),
            Format::TrueHd => "Dolby TrueHD".into(),
            Format::Dst => "DST".into(),
            Format::WmaPro => "WMA Pro".into(),
            Format::Other(c) => format!("format {c}"),
        }
    }

    pub fn short_label(self) -> String {
        match self {
            Format::Ac3 => "DD".into(),
            Format::Eac3 => "DD+".into(),
            Format::TrueHd => "TrueHD".into(),
            f => f.label(),
        }
    }

    pub fn is_bitstream(self) -> bool {
        matches!(
            self,
            Format::Ac3 | Format::Eac3 | Format::Dts | Format::DtsHd | Format::TrueHd
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sad {
    pub format: Format,
    pub max_channels: u8,
    pub rates_hz: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Stereo,
    Surround51,
    Surround71,
}

impl Layout {
    pub fn channels(self) -> u32 {
        match self {
            Layout::Stereo => 2,
            Layout::Surround51 => 6,
            Layout::Surround71 => 8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Layout::Stereo => "2.0",
            Layout::Surround51 => "5.1",
            Layout::Surround71 => "7.1",
        }
    }

    pub fn from_channels(n: u32) -> Layout {
        if n >= 8 {
            Layout::Surround71
        } else if n >= 6 {
            Layout::Surround51
        } else {
            Layout::Stereo
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eld {
    pub monitor_present: bool,
    pub monitor_name: String,
    pub speakers: u8,
    pub audio_sync_delay_ms: u32,
    pub sads: Vec<Sad>,
}

const SPEAKER_CHANNELS: [(u8, u32); 7] = [
    (0x01, 2),
    (0x02, 1),
    (0x04, 1),
    (0x08, 2),
    (0x10, 1),
    (0x20, 2),
    (0x40, 2),
];

const RATES_HZ: [u32; 7] = [32000, 44100, 48000, 88200, 96000, 176400, 192000];

impl Eld {
    pub fn speaker_channels(&self) -> u32 {
        SPEAKER_CHANNELS
            .iter()
            .filter(|(bit, _)| self.speakers & bit != 0)
            .map(|(_, n)| n)
            .sum()
    }

    pub fn max_pcm_channels(&self) -> Option<u32> {
        self.sads
            .iter()
            .filter(|s| s.format == Format::Lpcm)
            .map(|s| s.max_channels as u32)
            .max()
    }

    pub fn layout(&self) -> Layout {
        let mut n = self.speaker_channels();
        if let Some(pcm) = self.max_pcm_channels() {
            n = n.min(pcm);
        }
        Layout::from_channels(n)
    }

    pub fn accepts(&self, format: Format) -> bool {
        self.sads.iter().any(|s| s.format == format)
    }

    pub fn bitstreams(&self) -> Vec<Format> {
        let mut out = Vec::new();
        for s in &self.sads {
            if s.format.is_bitstream() && !out.contains(&s.format) {
                out.push(s.format);
            }
        }
        out
    }

    pub fn accepts_compact(&self) -> String {
        if self.sads.is_empty() {
            return "nothing reported".into();
        }
        let mut parts: Vec<String> = Vec::new();
        for s in &self.sads {
            let label = match s.format {
                Format::Lpcm => format!(
                    "PCM {}",
                    Layout::from_channels(s.max_channels as u32).label()
                ),
                Format::Ac3 => "DD".to_string(),
                Format::Eac3 => "DD+".to_string(),
                Format::TrueHd => "TrueHD".to_string(),
                Format::DtsHd => "DTS-HD".to_string(),
                f => f.label(),
            };
            if !parts.contains(&label) {
                parts.push(label);
            }
        }
        parts.join(", ")
    }

    pub fn accepts_summary(&self) -> String {
        if self.sads.is_empty() {
            return "nothing reported".into();
        }
        let mut parts = Vec::new();
        for s in &self.sads {
            let label = match s.format {
                Format::Lpcm => format!(
                    "PCM {}",
                    Layout::from_channels(s.max_channels as u32).label()
                ),
                f => f.short_label(),
            };
            if !parts.contains(&label) {
                parts.push(label);
            }
        }
        parts.join(", ")
    }

    pub fn parse_bytes(bytes: &[u8]) -> Option<Eld> {
        if bytes.len() < 20 {
            return None;
        }
        let version = bytes[0] >> 3;
        if version == 0 {
            return None;
        }
        let name_len = (bytes[4] & 0x1f) as usize;
        let sad_count = (bytes[5] >> 4) as usize;
        let name_end = 20 + name_len;
        let sads_end = name_end + sad_count * 3;
        if bytes.len() < sads_end {
            return None;
        }
        let monitor_name = String::from_utf8_lossy(&bytes[20..name_end])
            .trim_end_matches([' ', '\0'])
            .to_string();
        let mut sads = Vec::new();
        for chunk in bytes[name_end..sads_end].chunks(3) {
            let rate_bits = chunk[1];
            sads.push(Sad {
                format: Format::from_code((chunk[0] >> 3) & 0x0f),
                max_channels: (chunk[0] & 0x07) + 1,
                rates_hz: RATES_HZ
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| rate_bits & (1 << i) != 0)
                    .map(|(_, r)| *r)
                    .collect(),
            });
        }
        Some(Eld {
            monitor_present: true,
            monitor_name,
            speakers: bytes[7] & 0x7f,
            audio_sync_delay_ms: bytes[6] as u32 * 2,
            sads,
        })
    }

    pub fn parse_proc(text: &str) -> Option<Eld> {
        let mut present = false;
        let mut valid = false;
        let mut name = String::new();
        let mut speakers = 0u8;
        let mut delay = 0u32;
        let mut count = 0usize;
        let mut coding: Vec<Option<u8>> = Vec::new();
        let mut channels: Vec<u8> = Vec::new();
        let mut rates: Vec<Vec<u32>> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            let Some((key, value)) = line.split_once(|c: char| c.is_whitespace()) else {
                continue;
            };
            let value = value.trim();
            match key {
                "monitor_present" => present = value == "1",
                "eld_valid" => valid = value == "1",
                "monitor_name" => name = value.to_string(),
                "speakers" => speakers = bracket_hex(value).unwrap_or(0) as u8,
                "audio_sync_delay" => delay = value.parse().unwrap_or(0),
                "sad_count" => {
                    count = value.parse().unwrap_or(0);
                    coding = vec![None; count];
                    channels = vec![0; count];
                    rates = vec![Vec::new(); count];
                }
                _ => {
                    let Some(rest) = key.strip_prefix("sad") else {
                        continue;
                    };
                    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                    let Ok(i) = digits.parse::<usize>() else {
                        continue;
                    };
                    if i >= count {
                        continue;
                    }
                    match &rest[digits.len()..] {
                        "_coding_type" => coding[i] = bracket_hex(value).map(|c| c as u8),
                        "_channels" => channels[i] = value.parse().unwrap_or(0),
                        "_rates" => {
                            rates[i] = value
                                .split_whitespace()
                                .filter_map(|t| t.parse().ok())
                                .collect()
                        }
                        _ => {}
                    }
                }
            }
        }
        if !valid {
            return None;
        }
        let sads = (0..count)
            .filter_map(|i| {
                coding[i].map(|c| Sad {
                    format: Format::from_code(c),
                    max_channels: channels[i],
                    rates_hz: rates[i].clone(),
                })
            })
            .collect();
        Some(Eld {
            monitor_present: present,
            monitor_name: name,
            speakers,
            audio_sync_delay_ms: delay,
            sads,
        })
    }
}

fn bracket_hex(value: &str) -> Option<u32> {
    let inner = value.strip_prefix('[')?.split_once(']')?.0;
    u32::from_str_radix(inner.trim_start_matches("0x"), 16).ok()
}

pub fn proc_monitor_present(text: &str) -> Option<bool> {
    text.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        (it.next() == Some("monitor_present")).then(|| it.next() == Some("1"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bytes(name: &str, speakers: u8, sads: &[[u8; 3]]) -> Vec<u8> {
        let mut b = vec![0u8; 20];
        b[0] = 2 << 3;
        b[4] = name.len() as u8;
        b[5] = (sads.len() as u8) << 4;
        b[6] = 10;
        b[7] = speakers;
        b.extend_from_slice(name.as_bytes());
        for s in sads {
            b.extend_from_slice(s);
        }
        b
    }

    #[test]
    fn bytes_decode_name_speakers_and_formats() {
        let bytes = sample_bytes(
            "LG TV",
            0x0f,
            &[[0x0d, 0x07, 0x07], [0x15, 0x07, 0x00], [0x3d, 0x07, 0x00]],
        );
        let eld = Eld::parse_bytes(&bytes).unwrap();
        assert_eq!(eld.monitor_name, "LG TV");
        assert_eq!(eld.audio_sync_delay_ms, 20);
        assert_eq!(eld.speaker_channels(), 6);
        assert_eq!(eld.layout(), Layout::Surround51);
        assert_eq!(eld.sads[0].format, Format::Lpcm);
        assert_eq!(eld.sads[0].max_channels, 6);
        assert_eq!(eld.sads[0].rates_hz, vec![32000, 44100, 48000]);
        assert_eq!(eld.sads[1].format, Format::Ac3);
        assert_eq!(eld.sads[1].max_channels, 6);
        assert_eq!(eld.sads[2].format, Format::Dts);
        assert_eq!(eld.bitstreams(), vec![Format::Ac3, Format::Dts]);
    }

    #[test]
    fn pcm_channel_limit_caps_the_layout() {
        let bytes = sample_bytes("TV", 0x4f, &[[0x09, 0x07, 0x07]]);
        let eld = Eld::parse_bytes(&bytes).unwrap();
        assert_eq!(eld.speaker_channels(), 8);
        assert_eq!(eld.max_pcm_channels(), Some(2));
        assert_eq!(eld.layout(), Layout::Stereo);
    }

    #[test]
    fn eight_channel_receiver_is_seven_one() {
        let bytes = sample_bytes("AVR", 0x4f, &[[0x0f, 0x7f, 0x07]]);
        let eld = Eld::parse_bytes(&bytes).unwrap();
        assert_eq!(eld.layout(), Layout::Surround71);
        assert_eq!(eld.sads[0].rates_hz.len(), 7);
    }

    #[test]
    fn short_or_versionless_bytes_are_rejected() {
        assert_eq!(Eld::parse_bytes(&[0u8; 10]), None);
        assert_eq!(Eld::parse_bytes(&[0u8; 30]), None);
        let mut b = sample_bytes("TV", 1, &[[0x09, 7, 7]]);
        b.truncate(b.len() - 2);
        assert_eq!(Eld::parse_bytes(&b), None);
    }

    const PROC: &str = "monitor_present\t\t1
eld_valid\t\t1
monitor_name\t\tDenon AVR
connection_type\t\tHDMI
eld_version\t\t[0x2] CEA-861D or below
support_hdcp\t\t0
audio_sync_delay\t40
speakers\t\t[0x4f] FL/FR LFE FC RL/RR RLC/RRC
sad_count\t\t3
sad0_coding_type\t[0x1] LPCM
sad0_channels\t\t8
sad0_rates\t\t[0xe0] 32000 44100 48000
sad1_coding_type\t[0xa] E-AC-3/DD+ (Dolby Digital Plus)
sad1_channels\t\t8
sad1_rates\t\t[0x60] 44100 48000
sad2_coding_type\t[0xc] MLP (Dolby TrueHD)
sad2_channels\t\t8
sad2_rates\t\t[0x40] 48000
";

    #[test]
    fn proc_text_decodes_like_the_bytes() {
        let eld = Eld::parse_proc(PROC).unwrap();
        assert!(eld.monitor_present);
        assert_eq!(eld.monitor_name, "Denon AVR");
        assert_eq!(eld.audio_sync_delay_ms, 40);
        assert_eq!(eld.layout(), Layout::Surround71);
        assert_eq!(eld.sads.len(), 3);
        assert!(eld.accepts(Format::TrueHd));
        assert!(eld.accepts(Format::Eac3));
        assert!(!eld.accepts(Format::Dts));
        assert_eq!(eld.accepts_summary(), "PCM 7.1, DD+, TrueHD");
        assert_eq!(eld.accepts_compact(), "PCM 7.1, DD+, TrueHD");
    }

    #[test]
    fn proc_text_without_a_valid_eld_is_none() {
        let text = "monitor_present\t\t0\neld_valid\t\t0\n";
        assert_eq!(Eld::parse_proc(text), None);
        assert_eq!(proc_monitor_present(text), Some(false));
        assert_eq!(proc_monitor_present(PROC), Some(true));
        assert_eq!(Eld::parse_proc(""), None);
    }
}
