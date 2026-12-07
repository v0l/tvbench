#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdmiLink {
    pub connector: String,
    pub mode: Option<(u32, u32, u32)>,
    pub bpc: Option<u32>,
    pub format: Option<String>,
    pub tmds_char_rate_hz: Option<u64>,
}

impl HdmiLink {
    pub fn subsampled(&self) -> bool {
        self.format.as_deref().is_some_and(|f| {
            f.contains("4:2:2")
                || f.contains("4:2:0")
                || f.contains("YUV422")
                || f.contains("YUV420")
        })
    }

    pub fn summary(&self) -> String {
        let mode = self
            .mode
            .map(|(w, h, r)| format!("{w}x{h}@{r}"))
            .unwrap_or_else(|| "unknown mode".into());
        let bpc = self
            .bpc
            .map(|b| format!("{b} bpc"))
            .unwrap_or_else(|| "? bpc".into());
        let fmt = self
            .format
            .clone()
            .unwrap_or_else(|| "unknown format".into());
        format!("{} {mode} {bpc} {fmt}", self.connector)
    }
}

fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.trim().strip_prefix(key)?.strip_prefix('=')
}

pub fn parse_state(text: &str) -> Vec<HdmiLink> {
    let mut out: Vec<HdmiLink> = Vec::new();
    let mut current: Option<HdmiLink> = None;
    let mut mode: Option<(u32, u32, u32)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("connector[")
            && let Some((_, name)) = rest.split_once("]: ")
        {
            if let Some(c) = current.take() {
                out.push(c);
            }
            current = Some(HdmiLink {
                connector: name.trim().to_string(),
                mode: None,
                bpc: None,
                format: None,
                tmds_char_rate_hz: None,
            });
            continue;
        }
        if let Some(rest) = line.strip_prefix("mode: ")
            && let Some((_, geometry)) = rest.split_once("\": ")
        {
            let mut it = geometry.split_whitespace();
            let refresh = it.next().and_then(|v| v.parse().ok());
            let _clock = it.next();
            let width = it.next().and_then(|v| v.parse().ok());
            let _hss = it.next();
            let _hse = it.next();
            let _ht = it.next();
            let height = it.next().and_then(|v| v.parse().ok());
            if let (Some(r), Some(w), Some(h)) = (refresh, width, height) {
                mode = Some((w, h, r));
            }
        }
        let Some(c) = current.as_mut() else { continue };
        if let Some(v) = value(line, "output_bpc") {
            c.bpc = v.parse().ok();
        } else if let Some(v) = value(line, "output_format") {
            c.format = Some(v.to_string());
        } else if let Some(v) = value(line, "tmds_char_rate") {
            c.tmds_char_rate_hz = v.parse().ok();
        }
    }
    if let Some(c) = current.take() {
        out.push(c);
    }
    for c in &mut out {
        c.mode = mode;
    }
    out.retain(|c| c.connector.contains("HDMI") && c.format.is_some());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = "crtc[84]: crtc-2\n\tenable=1\n\tmode: \"3840x2160\": 60 594000 3840 4016 4104 4400 2160 2168 2178 2250 0x48 0x5\nconnector[32]: HDMI-A-1\n\tcrtc=crtc-2\n\tmax_requested_bpc=8\n\toutput_bpc=8\n\toutput_format=YUV 4:2:2\n\ttmds_char_rate=594000000\nconnector[40]: Writeback-1\n\tcrtc=(null)\n";

    #[test]
    fn reads_the_negotiated_format_from_the_kernel_state_dump() {
        let links = parse_state(STATE);
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(l.connector, "HDMI-A-1");
        assert_eq!(l.mode, Some((3840, 2160, 60)));
        assert_eq!(l.bpc, Some(8));
        assert_eq!(l.tmds_char_rate_hz, Some(594_000_000));
        assert!(l.subsampled());
        assert_eq!(l.summary(), "HDMI-A-1 3840x2160@60 8 bpc YUV 4:2:2");
    }

    #[test]
    fn rgb_is_not_subsampled() {
        let l = parse_state(&STATE.replace("YUV 4:2:2", "RGB"));
        assert!(!l[0].subsampled());
    }

    #[test]
    fn no_hdmi_connector_gives_nothing() {
        assert!(parse_state("connector[40]: Writeback-1\n\toutput_bpc=8\n").is_empty());
    }
}
