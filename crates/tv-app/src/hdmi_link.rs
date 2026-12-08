#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdmiLink {
    pub connector: String,
    pub mode: Option<(u32, u32, u32)>,
    pub pixel_clock_khz: Option<u64>,
    pub bpc: Option<u32>,
    pub format: Option<String>,
    pub tmds_char_rate_hz: Option<u64>,
    pub max_requested_bpc: Option<u32>,
    pub active: bool,
}

pub const DEFAULT_STATE_FILE: &str = "/run/tvbench/hdmi-state";

impl HdmiLink {
    pub fn load() -> Option<HdmiLink> {
        let path = std::env::var_os("TVBENCH_HDMI_STATE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| DEFAULT_STATE_FILE.into());
        let text = std::fs::read_to_string(path).ok()?;
        parse_state(&text).into_iter().next()
    }

    pub fn load_from(path: &std::path::Path) -> Option<HdmiLink> {
        let text = std::fs::read_to_string(path).ok()?;
        parse_state(&text).into_iter().next()
    }

    pub fn hint(&self) -> String {
        let rate = self
            .tmds_char_rate_hz
            .map(|r| format!(", TMDS {} MHz", r / 1_000_000))
            .unwrap_or_default();
        if self.subsampled() {
            format!(
                "Colour is subsampled{rate}. Pick 1080p or 4K at 30 Hz on the TV for sharp text"
            )
        } else {
            format!("Full colour{rate}")
        }
    }

    pub fn value_label(&self) -> String {
        let mode = self
            .mode
            .map(|(w, h, r)| format!("{w}x{h} {r} Hz"))
            .unwrap_or_else(|| "unknown".into());
        let bpc = self.bpc.map(|b| format!("{b} bit")).unwrap_or_default();
        let fmt = self.format.clone().unwrap_or_default();
        format!("{mode} {bpc} {fmt}").trim().to_string()
    }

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
    let mut clock_khz: Option<u64> = None;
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
                pixel_clock_khz: None,
                bpc: None,
                format: None,
                tmds_char_rate_hz: None,
                max_requested_bpc: None,
                active: false,
            });
            continue;
        }
        if let Some(rest) = line.strip_prefix("mode: ")
            && let Some((_, geometry)) = rest.split_once("\": ")
        {
            let mut it = geometry.split_whitespace();
            let refresh = it.next().and_then(|v| v.parse().ok());
            let clock = it.next().and_then(|v| v.parse::<u64>().ok());
            let width = it.next().and_then(|v| v.parse().ok());
            let _hss = it.next();
            let _hse = it.next();
            let _ht = it.next();
            let height = it.next().and_then(|v| v.parse().ok());
            if let (Some(r), Some(w), Some(h)) = (refresh, width, height) {
                mode = Some((w, h, r));
                clock_khz = clock;
            }
        }
        let Some(c) = current.as_mut() else { continue };
        if let Some(v) = value(line, "output_bpc") {
            c.bpc = v.parse().ok();
        } else if let Some(v) = value(line, "max_requested_bpc") {
            c.max_requested_bpc = v.parse().ok();
        } else if let Some(v) = value(line, "crtc") {
            c.active = v != "(null)";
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
        c.pixel_clock_khz = clock_khz;
    }
    out.retain(|c| c.connector.contains("HDMI") && c.format.is_some());
    if out.iter().any(|c| c.active) {
        out.retain(|c| c.active);
    }
    out
}

pub const HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ: u64 = 600_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrLink {
    Rgb10,
    Ycbcr422,
    Ycbcr420,
    Unreachable,
}

pub fn tmds_char_rate_hz(pixel_clock_khz: u64, format: HdrLink, bpc: u32) -> u64 {
    let pixel = pixel_clock_khz * 1000;
    match format {
        HdrLink::Rgb10 => pixel * bpc as u64 / 8,
        HdrLink::Ycbcr422 => pixel,
        HdrLink::Ycbcr420 => pixel / 2 * bpc as u64 / 8,
        HdrLink::Unreachable => 0,
    }
}

pub fn choose_hdr_link(
    pixel_clock_khz: u64,
    max_tmds_hz: u64,
    sink_422: bool,
    sink_420: bool,
) -> HdrLink {
    if tmds_char_rate_hz(pixel_clock_khz, HdrLink::Rgb10, 10) <= max_tmds_hz {
        HdrLink::Rgb10
    } else if sink_422 && tmds_char_rate_hz(pixel_clock_khz, HdrLink::Ycbcr422, 10) <= max_tmds_hz
    {
        HdrLink::Ycbcr422
    } else if sink_420 && tmds_char_rate_hz(pixel_clock_khz, HdrLink::Ycbcr420, 10) <= max_tmds_hz
    {
        HdrLink::Ycbcr420
    } else {
        HdrLink::Unreachable
    }
}

impl HdmiLink {
    pub fn hdr_link(&self, sink_422: bool, sink_420: bool) -> Option<HdrLink> {
        Some(choose_hdr_link(
            self.pixel_clock_khz?,
            HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ,
            sink_422,
            sink_420,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = include_str!("../tests/data/drm_state_sample.txt");

    #[test]
    fn the_clock_of_the_4k60_mode_is_read() {
        let l = &parse_state(STATE)[0];
        assert_eq!(l.pixel_clock_khz, Some(594_000));
    }

    #[test]
    fn hdr_at_4k60_cannot_be_rgb_on_hdmi_2_0_and_takes_the_subsampled_format() {
        assert_eq!(tmds_char_rate_hz(594_000, HdrLink::Rgb10, 10), 742_500_000);
        assert_eq!(
            choose_hdr_link(594_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, true, true),
            HdrLink::Ycbcr422
        );
        assert_eq!(
            choose_hdr_link(594_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, false, true),
            HdrLink::Ycbcr420
        );
        assert_eq!(
            choose_hdr_link(594_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, false, false),
            HdrLink::Unreachable
        );
    }

    #[test]
    fn hdr_at_4k30_and_1080p60_stays_rgb() {
        assert_eq!(
            choose_hdr_link(297_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, true, true),
            HdrLink::Rgb10
        );
        assert_eq!(
            choose_hdr_link(148_500, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, true, true),
            HdrLink::Rgb10
        );
    }

    #[test]
    fn the_plan_follows_the_negotiated_mode_clock() {
        let l = &parse_state(STATE)[0];
        assert_eq!(l.hdr_link(true, true), Some(HdrLink::Ycbcr422));
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    const STATE: &str = include_str!("../tests/data/drm_state_sample.txt");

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
    fn the_settings_label_names_mode_depth_and_format() {
        let l = &parse_state(STATE)[0];
        assert_eq!(l.value_label(), "3840x2160 60 Hz 8 bit YUV 4:2:2");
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
