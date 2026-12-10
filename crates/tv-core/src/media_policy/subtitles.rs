
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum SubtitleError {
    InvalidTimestamp(String),
    ParseError(String),
    EmptyFile,
}

impl std::fmt::Display for SubtitleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubtitleError::InvalidTimestamp(s) => write!(f, "Invalid timestamp: {s}"),
            SubtitleError::ParseError(s) => write!(f, "Parse error: {s}"),
            SubtitleError::EmptyFile => write!(f, "Empty subtitle file"),
        }
    }
}

impl std::error::Error for SubtitleError {}

#[derive(Debug, Clone)]
pub struct SubtitleCue {
    pub start: Duration,
    pub end: Duration,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SubtitleStyle {
    pub font_size: f32,
    pub text_color: [u8; 4],
    pub background_color: [u8; 4],
    pub bottom_margin: f32,
    pub show_background: bool,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font_size: 18.0,
            text_color: [255, 255, 255, 255],
            background_color: [0, 0, 0, 180],
            bottom_margin: 60.0,
            show_background: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SubtitleTrack {
    pub cues: Vec<SubtitleCue>,
    pub language: Option<String>,
    pub title: Option<String>,
}

impl SubtitleTrack {
    pub fn new() -> Self {
        Self {
            cues: Vec::new(),
            language: None,
            title: None,
        }
    }

    pub fn from_srt(content: &str) -> Result<Self, SubtitleError> {
        let mut cues = Vec::new();

        let content = content.replace("\r\n", "\n");

        for block in content.split("\n\n") {
            let block = block.trim();
            if block.is_empty() {
                continue;
            }

            let lines: Vec<&str> = block.lines().collect();
            if lines.len() < 2 {
                continue;
            }

            let timing_idx = lines.iter().position(|line| line.contains("-->"));
            let Some(timing_idx) = timing_idx else {
                continue;
            };

            let (start, end) = parse_srt_timing(lines[timing_idx])?;

            let text = lines[timing_idx + 1..].join("\n");
            if !text.is_empty() {
                cues.push(SubtitleCue { start, end, text });
            }
        }

        if cues.is_empty() {
            return Err(SubtitleError::EmptyFile);
        }

        cues.sort_by_key(|c| c.start);

        Ok(Self {
            cues,
            language: None,
            title: None,
        })
    }

    pub fn from_vtt(content: &str) -> Result<Self, SubtitleError> {
        let mut cues = Vec::new();

        let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);

        let lines: Vec<&str> = content.lines().collect();

        if lines.is_empty() || !lines[0].trim().starts_with("WEBVTT") {
            return Err(SubtitleError::ParseError(
                "Missing WEBVTT header".to_string(),
            ));
        }

        let mut i = 1;
        while i < lines.len() {
            let line = lines[i].trim();

            if line.is_empty() {
                i += 1;
                continue;
            }

            if line.starts_with("NOTE") {
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    i += 1;
                }
                continue;
            }

            if line.starts_with("STYLE") {
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    i += 1;
                }
                continue;
            }

            if line.contains("-->") {
                let (start, end) = parse_vtt_timing(line)?;

                let mut text_lines = Vec::new();
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    text_lines.push(lines[i].trim());
                    i += 1;
                }

                let text = text_lines.join("\n");
                if !text.is_empty() {
                    cues.push(SubtitleCue { start, end, text });
                }
            } else {
                i += 1;
            }
        }

        if cues.is_empty() {
            return Err(SubtitleError::EmptyFile);
        }

        cues.sort_by_key(|c| c.start);

        Ok(Self {
            cues,
            language: None,
            title: None,
        })
    }

    pub fn get_cue_at(&self, position: Duration) -> Option<&SubtitleCue> {
        self.cues
            .iter()
            .find(|cue| position >= cue.start && position < cue.end)
    }

    pub fn get_cues_in_range(&self, start: Duration, end: Duration) -> Vec<&SubtitleCue> {
        self.cues
            .iter()
            .filter(|cue| cue.start < end && cue.end > start)
            .collect()
    }

    pub fn len(&self) -> usize {
        self.cues.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }
}

impl Default for SubtitleTrack {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_srt_timing(line: &str) -> Result<(Duration, Duration), SubtitleError> {
    let (start_str, end_str) = line
        .split_once("-->")
        .ok_or_else(|| SubtitleError::InvalidTimestamp(line.to_string()))?;

    let start = parse_srt_timestamp(start_str.trim())?;
    let end = parse_srt_timestamp(end_str.trim())?;
    Ok((start, end))
}

fn parse_srt_timestamp(s: &str) -> Result<Duration, SubtitleError> {
    let s = s.replace(',', ".");
    parse_timestamp_common(&s)
}

fn parse_vtt_timing(line: &str) -> Result<(Duration, Duration), SubtitleError> {
    let (start_str, rest) = line
        .split_once("-->")
        .ok_or_else(|| SubtitleError::InvalidTimestamp(line.to_string()))?;

    let end_str = rest.split_whitespace().next().unwrap_or(rest.trim());

    let start = parse_vtt_timestamp(start_str.trim())?;
    let end = parse_vtt_timestamp(end_str)?;
    Ok((start, end))
}

fn parse_vtt_timestamp(s: &str) -> Result<Duration, SubtitleError> {
    parse_timestamp_common(s)
}

fn parse_timestamp_common(s: &str) -> Result<Duration, SubtitleError> {
    let parts: Vec<&str> = s.split(':').collect();

    let (hours, minutes, seconds_str) = match parts.len() {
        2 => (0u64, parts[0], parts[1]),
        3 => {
            let h: u64 = parts[0]
                .parse()
                .map_err(|_| SubtitleError::InvalidTimestamp(s.to_string()))?;
            (h, parts[1], parts[2])
        }
        _ => return Err(SubtitleError::InvalidTimestamp(s.to_string())),
    };

    let minutes: u64 = minutes
        .parse()
        .map_err(|_| SubtitleError::InvalidTimestamp(s.to_string()))?;

    let sec_parts: Vec<&str> = seconds_str.split('.').collect();
    let seconds: u64 = sec_parts[0]
        .parse()
        .map_err(|_| SubtitleError::InvalidTimestamp(s.to_string()))?;

    let millis: u64 = if sec_parts.len() > 1 {
        let ms_str = format!("{:0<3}", sec_parts[1]);
        ms_str[..3]
            .parse()
            .map_err(|_| SubtitleError::InvalidTimestamp(s.to_string()))?
    } else {
        0
    };

    let total_millis = hours * 3600 * 1000 + minutes * 60 * 1000 + seconds * 1000 + millis;
    Ok(Duration::from_millis(total_millis))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_srt_timestamp() {
        let ts = parse_srt_timestamp("00:01:23,456").unwrap();
        assert_eq!(ts, Duration::from_millis(83456));
    }

    #[test]
    fn test_parse_vtt_timestamp() {
        let ts = parse_vtt_timestamp("00:01:23.456").unwrap();
        assert_eq!(ts, Duration::from_millis(83456));

        let ts = parse_vtt_timestamp("01:23.456").unwrap();
        assert_eq!(ts, Duration::from_millis(83456));
    }

    #[test]
    fn test_parse_srt() {
        let srt = r#"1
00:00:01,000 --> 00:00:04,000
First subtitle

2
00:00:05,000 --> 00:00:08,000
Second subtitle
with two lines
"#;

        let track = SubtitleTrack::from_srt(srt).unwrap();
        assert_eq!(track.len(), 2);
        assert_eq!(track.cues[0].text, "First subtitle");
        assert_eq!(track.cues[1].text, "Second subtitle\nwith two lines");
    }

    #[test]
    fn test_parse_vtt() {
        let vtt = r#"WEBVTT

00:00:01.000 --> 00:00:04.000
First subtitle

00:00:05.000 --> 00:00:08.000
Second subtitle
"#;

        let track = SubtitleTrack::from_vtt(vtt).unwrap();
        assert_eq!(track.len(), 2);
        assert_eq!(track.cues[0].text, "First subtitle");
    }

    #[test]
    fn test_get_cue_at() {
        let track = SubtitleTrack {
            cues: vec![
                SubtitleCue {
                    start: Duration::from_secs(1),
                    end: Duration::from_secs(4),
                    text: "First".to_string(),
                },
                SubtitleCue {
                    start: Duration::from_secs(5),
                    end: Duration::from_secs(8),
                    text: "Second".to_string(),
                },
            ],
            language: None,
            title: None,
        };

        assert!(track.get_cue_at(Duration::from_millis(500)).is_none());

        let cue = track.get_cue_at(Duration::from_secs(2)).unwrap();
        assert_eq!(cue.text, "First");

        assert!(track.get_cue_at(Duration::from_millis(4500)).is_none());

        let cue = track.get_cue_at(Duration::from_secs(6)).unwrap();
        assert_eq!(cue.text, "Second");

        assert!(track.get_cue_at(Duration::from_secs(10)).is_none());
    }
}
