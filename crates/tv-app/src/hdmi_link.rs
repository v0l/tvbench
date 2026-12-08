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
    pub unreadable: bool,
}

pub const DEFAULT_STATE_FILE: &str = "/run/tvbench/hdmi-state";
const UNREADABLE_MARKER: &str = "no HDMI state readable";

static STATE_PATH: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

pub fn set_state_path(path: Option<std::path::PathBuf>) {
    if let Ok(mut p) = STATE_PATH.lock() {
        *p = path;
    }
}

fn parse_file(text: &str) -> Option<HdmiLink> {
    if text.trim_start().starts_with(UNREADABLE_MARKER) {
        return Some(HdmiLink::unreadable());
    }
    parse_state(text).into_iter().next()
}

impl HdmiLink {
    pub fn load() -> Option<HdmiLink> {
        let path = STATE_PATH
            .lock()
            .ok()
            .and_then(|p| p.clone())
            .or_else(|| std::env::var_os("TVBENCH_HDMI_STATE").map(std::path::PathBuf::from))
            .unwrap_or_else(|| DEFAULT_STATE_FILE.into());
        let text = std::fs::read_to_string(path).ok()?;
        parse_file(&text)
    }

    pub fn load_from(path: &std::path::Path) -> Option<HdmiLink> {
        let text = std::fs::read_to_string(path).ok()?;
        parse_file(&text)
    }

    fn unreadable() -> HdmiLink {
        HdmiLink {
            connector: String::new(),
            mode: None,
            pixel_clock_khz: None,
            bpc: None,
            format: None,
            tmds_char_rate_hz: None,
            max_requested_bpc: None,
            active: false,
            unreadable: true,
        }
    }

    pub fn hint(&self) -> String {
        if self.unreadable {
            return "The display state needs root to read".into();
        }
        if !self.active {
            return "No HDMI display is active".into();
        }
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
        if self.unreadable {
            return "unknown (debugfs not readable)".into();
        }
        if !self.active {
            return "no signal".into();
        }
        let mode = self
            .mode
            .map(|(w, h, r)| format!("{w}x{h} {r} Hz"))
            .unwrap_or_else(|| "unknown mode".into());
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
        if self.unreadable {
            return "display state unreadable".into();
        }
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

#[derive(Default)]
struct CrtcBlock {
    enable: Option<bool>,
    active: Option<bool>,
    mode: Option<Mode>,
}

type Mode = ((u32, u32, u32), u64);

fn parse_mode(line: &str) -> Option<Option<Mode>> {
    let rest = line.strip_prefix("mode: ")?;
    let (_, geometry) = rest.split_once("\": ")?;
    let mut it = geometry.split_whitespace();
    let refresh: u32 = it.next()?.parse().ok()?;
    let clock: u64 = it.next()?.parse().ok()?;
    let width: u32 = it.next()?.parse().ok()?;
    let height: u32 = it.nth(3)?.parse().ok()?;
    if width == 0 || height == 0 || refresh == 0 {
        return Some(None);
    }
    Some(Some(((width, height, refresh), clock)))
}

pub fn parse_state(text: &str) -> Vec<HdmiLink> {
    let mut out: Vec<HdmiLink> = Vec::new();
    let mut current: Option<HdmiLink> = None;
    let mut crtc_of: Vec<Option<String>> = Vec::new();
    let mut crtcs: std::collections::HashMap<String, CrtcBlock> = Default::default();
    let mut in_crtc: Option<String> = None;
    let mut bare_mode: Option<Mode> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("crtc[")
            && let Some((_, name)) = rest.split_once("]: ")
        {
            let name = name.trim().to_string();
            crtcs.entry(name.clone()).or_default();
            in_crtc = Some(name);
            continue;
        }
        if let Some(rest) = line.strip_prefix("connector[")
            && let Some((_, name)) = rest.split_once("]: ")
        {
            in_crtc = None;
            if let Some(c) = current.take() {
                out.push(c);
            }
            crtc_of.push(None);
            current = Some(HdmiLink {
                connector: name.trim().to_string(),
                mode: None,
                pixel_clock_khz: None,
                bpc: None,
                format: None,
                tmds_char_rate_hz: None,
                max_requested_bpc: None,
                active: false,
                unreadable: false,
            });
            continue;
        }
        if let Some(parsed) = parse_mode(line) {
            match &in_crtc {
                Some(name) => crtcs.entry(name.clone()).or_default().mode = parsed,
                None => bare_mode = parsed.or(bare_mode),
            }
            continue;
        }
        if let Some(name) = &in_crtc {
            let block = crtcs.entry(name.clone()).or_default();
            if let Some(v) = value(line, "active") {
                block.active = Some(v == "1");
            } else if let Some(v) = value(line, "enable") {
                block.enable = Some(v == "1");
            }
            continue;
        }
        let Some(c) = current.as_mut() else { continue };
        if let Some(v) = value(line, "output_bpc") {
            c.bpc = v.parse().ok();
        } else if let Some(v) = value(line, "max_requested_bpc") {
            c.max_requested_bpc = v.parse().ok();
        } else if let Some(v) = value(line, "crtc") {
            if v != "(null)" {
                *crtc_of.last_mut().expect("connector open") = Some(v.to_string());
            }
        } else if let Some(v) = value(line, "output_format") {
            c.format = Some(v.to_string());
        } else if let Some(v) = value(line, "tmds_char_rate") {
            c.tmds_char_rate_hz = v.parse().ok();
        }
    }
    if let Some(c) = current.take() {
        out.push(c);
    }
    for (c, crtc) in out.iter_mut().zip(&crtc_of) {
        let Some(name) = crtc else { continue };
        let (live, mode) = match crtcs.get(name) {
            Some(b) => (b.active.or(b.enable).unwrap_or(true), b.mode),
            None => (true, bare_mode),
        };
        c.active = live;
        if live {
            c.mode = mode.map(|m| m.0);
            c.pixel_clock_khz = mode.map(|m| m.1);
        }
    }
    out.retain(|c| c.connector.contains("HDMI") && c.format.is_some());
    if out.iter().any(|c| c.active) {
        out.retain(|c| c.active);
    }
    out
}

pub use tv_core::hdr::{
    HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, HdrLink, choose_hdr_link, tmds_char_rate_hz,
};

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

    const PI5: &str = include_str!("../tests/data/pi5_hdmi_state_2560x1440.txt");

    const CRTC_BLOCKS: &str = "crtc[84]: crtc-2
\tenable=1
\tactive=1
\tmode: \"3840x2160\": 60 594000 3840 4016 4104 4400 2160 2168 2178 2250 0x48 0x5
crtc[90]: crtc-0
\tenable=0
\tactive=0
\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0
crtc[96]: crtc-1
\tenable=0
\tactive=0
\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0
connector[32]: HDMI-A-1
\tcrtc=crtc-2
\toutput_bpc=10
\toutput_format=RGB
\ttmds_char_rate=594000000
connector[40]: HDMI-A-2
\tcrtc=(null)
\toutput_bpc=0
\toutput_format=RGB
\ttmds_char_rate=0
";

    #[test]
    fn the_real_pi5_dump_reads_the_mode_not_the_idle_zero_modes() {
        let l = &parse_state(PI5)[0];
        assert_eq!(l.connector, "HDMI-A-1");
        assert_eq!(l.mode, Some((2560, 1440, 60)));
        assert_eq!(l.pixel_clock_khz, Some(241_500));
        assert_eq!(l.value_label(), "2560x1440 60 Hz 8 bit RGB");
        assert!(l.hint().contains("TMDS 241 MHz"));
    }

    #[test]
    fn the_mode_comes_from_the_crtc_the_connector_names() {
        let links = parse_state(CRTC_BLOCKS);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].mode, Some((3840, 2160, 60)));
        assert_eq!(links[0].value_label(), "3840x2160 60 Hz 10 bit RGB");
    }

    #[test]
    fn a_connector_on_a_disabled_crtc_says_no_signal() {
        let text = CRTC_BLOCKS.replace("crtc=crtc-2", "crtc=crtc-0");
        let l = &parse_state(&text)[0];
        assert_eq!(l.mode, None);
        assert_eq!(l.value_label(), "no signal");
    }

    #[test]
    fn an_active_crtc_with_a_zero_mode_is_unknown_mode_not_zero_by_zero() {
        let text = CRTC_BLOCKS
            .replace("crtc=crtc-2", "crtc=crtc-0")
            .replace("enable=0\n\tactive=0", "enable=1\n\tactive=1");
        let l = &parse_state(&text)[0];
        assert_eq!(l.mode, None);
        assert!(l.value_label().starts_with("unknown mode"));
        assert!(!l.value_label().contains("0x0"));
    }

    #[test]
    fn both_connectors_active_each_get_their_own_mode() {
        let text = CRTC_BLOCKS
            .replace("\tcrtc=(null)", "\tcrtc=crtc-1")
            .replace(
                "crtc[96]: crtc-1\n\tenable=0\n\tactive=0\n\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0",
                "crtc[96]: crtc-1\n\tenable=1\n\tactive=1\n\tmode: \"1920x1080\": 60 148500 1920 2008 2052 2200 1080 1084 1089 1125 0x48 0x5",
            )
            .replace("output_bpc=0", "output_bpc=8");
        let links = parse_state(&text);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].mode, Some((3840, 2160, 60)));
        assert_eq!(links[1].mode, Some((1920, 1080, 60)));
    }

    #[test]
    fn bare_zero_modes_are_ignored_and_the_one_real_mode_is_taken() {
        let text = "\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0\n\tmode: \"1920x1080\": 60 148500 1920 2008 2052 2200 1080 1084 1089 1125 0x48 0x5\n\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0\nconnector[32]: HDMI-A-1\n\tcrtc=crtc-2\n\toutput_bpc=8\n\toutput_format=RGB\n";
        assert_eq!(parse_state(text)[0].mode, Some((1920, 1080, 60)));
    }

    #[test]
    fn only_zero_modes_give_unknown_mode() {
        let text = "\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0\nconnector[32]: HDMI-A-1\n\tcrtc=crtc-2\n\toutput_bpc=8\n\toutput_format=RGB\n";
        let l = &parse_state(text)[0];
        assert_eq!(l.mode, None);
        assert!(!l.value_label().contains("0x0"));
    }

    #[test]
    fn no_active_connector_says_no_signal() {
        let text = STATE.replace("crtc=crtc-2", "crtc=(null)");
        let l = &parse_state(&text)[0];
        assert_eq!(l.value_label(), "no signal");
        assert_eq!(l.hint(), "No HDMI display is active");
    }

    #[test]
    fn an_empty_file_gives_nothing() {
        assert!(parse_state("").is_empty());
    }

    #[test]
    fn the_unreadable_marker_gives_an_unknown_row() {
        let dir = std::env::temp_dir().join(format!("tvb-hdmi-marker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hdmi-state");
        std::fs::write(&path, "no HDMI state readable\n").unwrap();
        let l = HdmiLink::load_from(&path).unwrap();
        assert_eq!(l.value_label(), "unknown (debugfs not readable)");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_hdmi_connector_gives_nothing() {
        assert!(parse_state("connector[40]: Writeback-1\n\toutput_bpc=8\n").is_empty());
    }
}
