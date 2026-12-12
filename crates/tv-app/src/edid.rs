#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrCapability {
    pub sdr: bool,
    pub hdr_gamma: bool,
    pub pq: bool,
    pub hlg: bool,
    pub type1_metadata: bool,
    pub max_nits: Option<f32>,
    pub max_frame_average_nits: Option<f32>,
    pub min_nits: Option<f32>,
    pub ycbcr422: bool,
    pub ycbcr420: bool,
    pub bt2020_rgb: bool,
}

pub fn parse_hex(text: &str) -> Vec<u8> {
    text.split_whitespace()
        .filter_map(|t| u8::from_str_radix(t, 16).ok())
        .collect()
}

fn luminance(code: u8) -> f32 {
    50.0 * 2f32.powf(code as f32 / 32.0)
}

fn min_luminance(code: u8, max: f32) -> f32 {
    max * (code as f32 / 255.0).powi(2) / 100.0
}

pub fn parse_hdr_capability(edid: &[u8]) -> Option<HdrCapability> {
    if edid.len() < 256 || edid[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let blocks = (edid.len() / 128).min(1 + edid[126] as usize);
    let mut found: Option<HdrCapability> = None;
    let mut ycbcr422 = false;
    let mut ycbcr420 = false;
    let mut bt2020_rgb = false;
    for b in 1..blocks {
        let block = &edid[b * 128..(b + 1) * 128];
        if block[0] != 0x02 {
            continue;
        }
        ycbcr422 |= block[3] & 0x10 != 0;
        let end = (block[2] as usize).clamp(4, 127);
        let mut i = 4;
        while i < end {
            let tag = block[i] >> 5;
            let len = (block[i] & 0x1f) as usize;
            if i + 1 + len > 128 {
                break;
            }
            let data = &block[i + 1..i + 1 + len];
            if tag == 7 && len >= 1 && (data[0] == 0x0e || data[0] == 0x0f) {
                ycbcr420 = true;
            }
            if tag == 7 && len >= 2 && data[0] == 0x05 {
                bt2020_rgb |= data[1] & 0x80 != 0;
            }
            if tag == 7 && len >= 3 && data[0] == 0x06 && found.is_none() {
                let eotf = data[1];
                let max = data.get(3).map(|v| luminance(*v));
                found = Some(HdrCapability {
                    sdr: eotf & 1 != 0,
                    hdr_gamma: eotf & 2 != 0,
                    pq: eotf & 4 != 0,
                    hlg: eotf & 8 != 0,
                    type1_metadata: data[2] & 1 != 0,
                    max_nits: max,
                    max_frame_average_nits: data.get(4).map(|v| luminance(*v)),
                    min_nits: match (data.get(5), max) {
                        (Some(m), Some(max)) => Some(min_luminance(*m, max)),
                        _ => None,
                    },
                    ycbcr422: false,
                    ycbcr420: false,
                    bt2020_rgb: false,
                });
            }
            i += 1 + len;
        }
    }
    found.map(|mut c| {
        c.ycbcr422 = ycbcr422;
        c.ycbcr420 = ycbcr420;
        c.bt2020_rgb = bt2020_rgb;
        c
    })
}

pub fn display_hdr_from_capability(c: &HdrCapability) -> tv_core::hdr::DisplayHdr {
    tv_core::hdr::DisplayHdr {
        pq: c.pq,
        hlg: c.hlg,
        static_metadata_type1: c.type1_metadata,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayRead {
    pub connector: String,
    pub capability: Option<HdrCapability>,
}

impl DisplayRead {
    pub fn display_hdr(&self) -> tv_core::hdr::DisplayHdr {
        self.capability
            .as_ref()
            .map(display_hdr_from_capability)
            .unwrap_or(tv_core::hdr::DisplayHdr {
                pq: false,
                hlg: false,
                static_metadata_type1: false,
            })
    }

    pub fn peak_nits(&self) -> Option<f32> {
        self.capability.as_ref().and_then(|c| c.max_nits)
    }
}

fn connector_output_name(connector: &str) -> &str {
    match connector.split_once('-') {
        Some((card, rest)) if card.starts_with("card") => rest,
        _ => connector,
    }
}

pub fn connected_edids(drm_dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(drm_dir) else {
        return out;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let status = std::fs::read_to_string(e.path().join("status")).unwrap_or_default();
        if status.trim() != "connected" {
            continue;
        }
        if let Ok(bytes) = std::fs::read(e.path().join("edid"))
            && !bytes.is_empty()
        {
            out.push((name, bytes));
        }
    }
    out.sort();
    out
}

pub fn read_window_display(drm_dir: &std::path::Path, monitor: Option<&str>) -> Option<DisplayRead> {
    let edids = connected_edids(drm_dir);
    let pick = monitor.and_then(|m| edids.iter().find(|(c, _)| connector_output_name(c) == m));
    let (connector, edid) = match (pick, edids.as_slice()) {
        (Some(p), _) => p,
        (None, [only]) => only,
        _ => return None,
    };
    Some(DisplayRead {
        connector: connector.clone(),
        capability: parse_hdr_capability(edid),
    })
}

pub fn read_connector_edids(drm_dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(drm_dir) else {
        return out;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.contains("HDMI") {
            continue;
        }
        if let Ok(bytes) = std::fs::read(e.path().join("edid"))
            && !bytes.is_empty()
        {
            out.push((name, bytes));
        }
    }
    out.sort();
    out
}

pub fn display_capability(drm_dir: &std::path::Path) -> Option<HdrCapability> {
    read_connector_edids(drm_dir)
        .iter()
        .find_map(|(_, e)| parse_hdr_capability(e))
}

pub fn display_supports_pq(drm_dir: &std::path::Path) -> bool {
    display_capability(drm_dir).is_some_and(|c| c.pq && c.type1_metadata)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: &str = include_str!("../tests/data/edid_hdr_monitor.hex");
    const ODYSSEY: &str = include_str!("../tests/data/edid_odyssey_g95sd.hex");

    fn connector(dir: &std::path::Path, name: &str, status: &str, edid: &[u8]) {
        let c = dir.join(name);
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(c.join("status"), format!("{status}\n")).unwrap();
        std::fs::write(c.join("edid"), edid).unwrap();
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tvb-edid-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_odyssey_g95sd_reports_pq_at_400_nits_bt2020_and_no_hlg() {
        let edid = parse_hex(ODYSSEY);
        assert_eq!(edid.len(), 384);
        assert_eq!(&edid[12..16], &[0, 0, 0, 0]);
        let c = parse_hdr_capability(&edid).unwrap();
        assert!(c.sdr && c.pq && !c.hlg);
        assert!(c.type1_metadata);
        assert!(c.bt2020_rgb);
        assert!((c.max_nits.unwrap() - 400.0).abs() < 1.0);
        assert!((c.max_frame_average_nits.unwrap() - 248.0).abs() < 1.0);
    }

    #[test]
    fn a_displayport_monitor_on_the_window_output_is_read() {
        let dir = scratch("dp");
        connector(&dir, "card0-DP-1", "connected", &parse_hex(ODYSSEY));
        connector(&dir, "card0-DP-2", "disconnected", &[]);
        connector(&dir, "card1-HDMI-A-1", "connected", &parse_hex(MONITOR));
        let read = read_window_display(&dir, Some("DP-1")).unwrap();
        assert_eq!(read.connector, "card0-DP-1");
        assert!(read.display_hdr().pq);
        assert!((read.peak_nits().unwrap() - 400.0).abs() < 1.0);
        let other = read_window_display(&dir, Some("HDMI-A-1")).unwrap();
        assert!((other.peak_nits().unwrap() - 800.0).abs() < 1.0);
        assert_eq!(read_window_display(&dir, None), None);
        assert_eq!(read_window_display(&dir, Some("DP-9")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_connected_display_is_read_without_a_monitor_name_and_sdr_is_a_read() {
        let dir = scratch("one");
        let mut sdr = parse_hex(ODYSSEY);
        sdr.truncate(128);
        sdr.extend([0u8; 128]);
        connector(&dir, "card0-DP-1", "connected", &sdr);
        let read = read_window_display(&dir, None).unwrap();
        assert_eq!(read.capability, None);
        assert!(!read.display_hdr().pq);
        assert_eq!(read_window_display(&dir.join("absent"), None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_real_hdr_display_edid_reports_pq_and_its_luminance() {
        let edid = parse_hex(MONITOR);
        assert_eq!(edid.len(), 256);
        let c = parse_hdr_capability(&edid).unwrap();
        assert!(c.sdr && c.pq && !c.hlg && !c.hdr_gamma);
        assert!(c.type1_metadata);
        assert!((c.max_nits.unwrap() - 800.0).abs() < 0.01);
        assert!((c.max_frame_average_nits.unwrap() - 800.0).abs() < 0.01);
        assert!((c.min_nits.unwrap() - 0.04).abs() < 0.001);
        assert!(c.ycbcr422);
        assert!(c.ycbcr420);
    }

    #[test]
    fn an_edid_without_the_block_is_not_hdr() {
        let mut edid = parse_hex(MONITOR);
        for b in edid.iter_mut().skip(128 + 4) {
            *b = 0;
        }
        assert_eq!(parse_hdr_capability(&edid), None);
    }

    #[test]
    fn garbage_and_short_input_are_rejected() {
        assert_eq!(parse_hdr_capability(&[]), None);
        assert_eq!(parse_hdr_capability(&[1; 256]), None);
        assert_eq!(parse_hdr_capability(&[0; 128]), None);
    }

    #[test]
    fn the_connector_directory_is_read_for_hdmi_only() {
        let dir = std::env::temp_dir().join(format!("tvb-edid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hdmi = dir.join("card0-HDMI-A-1");
        let dp = dir.join("card0-DP-1");
        std::fs::create_dir_all(&hdmi).unwrap();
        std::fs::create_dir_all(&dp).unwrap();
        std::fs::write(hdmi.join("edid"), parse_hex(MONITOR)).unwrap();
        std::fs::write(dp.join("edid"), parse_hex(MONITOR)).unwrap();
        assert_eq!(read_connector_edids(&dir).len(), 1);
        assert!(display_supports_pq(&dir));
        std::fs::write(hdmi.join("edid"), []).unwrap();
        assert!(!display_supports_pq(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
