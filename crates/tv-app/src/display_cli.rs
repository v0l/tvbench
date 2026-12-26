use lumina_video_core::display_probe::{EdidHdr, OutputNow};
use lumina_video_core::report::Report;
use tv_core::hdr::{DisplayHdr, DisplayKind, HdrDecision, HdrLink};

use crate::controls::HdrEnv;

#[derive(Debug, Clone, Default)]
pub struct Read {
    pub monitor: Option<String>,
    pub connector: Option<String>,
    pub edid: Option<EdidHdr>,
    pub outputs: Vec<OutputNow>,
    pub output_now: Option<OutputNow>,
}

pub fn env_of(read: &Read, fullscreen: bool) -> HdrEnv {
    HdrEnv {
        display: read
            .connector
            .as_ref()
            .map(|_| DisplayHdr::from_edid(read.edid.as_ref())),
        link: Some(HdrLink::Rgb10),
        kind: DisplayKind::Monitor,
        peak_nits: read.edid.as_ref().and_then(|e| e.max_nits),
        display_name: None,
        link_text: None,
        surface: Some(lumina_video_core::playback_plan::SurfaceOffer {
            hdr: lumina_video_core::display_probe::SurfaceHdr {
                pq: true,
                hlg: true,
                scrgb: false,
            },
            formats: vec![],
            output_now: read.output_now.clone(),
            fullscreen,
        }),
        gpu: None,
    }
}

pub fn hdr10_decision(read: &Read, fullscreen: bool, hdr_output: bool) -> (HdrEnv, HdrDecision) {
    let env = env_of(read, fullscreen);
    let colour = tv_core::colour::ColourInfo::new(tv_core::colour::VideoRange::Hdr10);
    let decision = env.decide(hdr_output, Some(&colour));
    (env, decision)
}

pub fn report(read: &Read, fullscreen: bool, hdr_output: bool) -> Report {
    let (env, decision) = hdr10_decision(read, fullscreen, hdr_output);
    Report {
        json: serde_json::json!({
            "monitor": read.monitor,
            "connector": read.connector,
            "display": env.display_text(),
            "peak_nits": env.peak_nits,
            "edid_hdr": read.edid.as_ref().map(|e| serde_json::json!({
                "pq": e.eotf_pq,
                "hlg": e.eotf_hlg,
                "static_metadata_type1": e.type1_metadata,
            })),
            "compositor_output_now": read.output_now.as_ref().map(|o| serde_json::json!({
                "name": o.name,
                "transfer": o.transfer,
                "mode": format!("{:?}", o.mode),
                "max_nits": o.max_nits,
                "reference_nits": o.reference_nits,
            })),
            "compositor_outputs": read.outputs.iter().filter_map(|o| o.name.clone()).collect::<Vec<_>>(),
            "fullscreen": fullscreen,
            "hdr_setting": if hdr_output { "auto" } else { "off" },
            "hdr10_decision": format!("{decision:?}"),
        }),
    }
}

#[cfg(target_os = "linux")]
pub fn resolve(
    drm_dir: &std::path::Path,
    monitor: Option<&str>,
    outputs: &[OutputNow],
) -> Read {
    use lumina_video_core::display_probe::{
        output_of_window, read_window_display_for, window_output_name,
    };
    let resolved = window_output_name(outputs, monitor);
    let picked = read_window_display_for(drm_dir, monitor, outputs);
    let connector = picked.as_ref().map(|p| p.0.clone());
    let edid = picked.and_then(|p| p.1);
    let output_now = output_of_window(outputs, resolved.as_deref()).cloned();
    Read {
        monitor: resolved,
        connector,
        edid,
        outputs: outputs.to_vec(),
        output_now,
    }
}

#[cfg(target_os = "linux")]
pub fn read_now(drm_dir: &std::path::Path, monitor: Option<&str>) -> Read {
    let outputs = match lumina_video_core::compositor_output::read_outputs() {
        Ok(o) => o,
        Err(why) => {
            log::debug!("compositor output not read: {why}");
            Vec::new()
        }
    };
    resolve(drm_dir, monitor, &outputs)
}

#[cfg(not(target_os = "linux"))]
pub fn read_now(_drm_dir: &std::path::Path, monitor: Option<&str>) -> Read {
    Read {
        monitor: monitor.map(str::to_string),
        ..Read::default()
    }
}

pub fn report_now(monitor: Option<&str>) -> Report {
    let read = read_now(std::path::Path::new("/sys/class/drm"), monitor);
    report(&read, false, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::hdr::SdrReason;

    fn pq_edid() -> EdidHdr {
        EdidHdr {
            eotf_sdr: true,
            eotf_pq: true,
            eotf_hlg: true,
            eotf_hdr_gamma: false,
            type1_metadata: true,
            ycbcr422: false,
            ycbcr420: false,
            bt2020_rgb: false,
            max_nits: Some(400.0),
            max_frame_average_nits: None,
            min_nits: None,
        }
    }

    #[test]
    fn an_hdr10_tv_on_the_hdmi_output_decides_pq() {
        let read = Read {
            monitor: Some("HDMI-A-1".into()),
            connector: Some("card1-HDMI-A-1".into()),
            edid: Some(pq_edid()),
            ..Read::default()
        };
        let (_, decision) = hdr10_decision(&read, true, true);
        assert_eq!(decision, HdrDecision::Pq { link: HdrLink::Rgb10 });
        assert_eq!(
            report(&read, true, true).json["hdr10_decision"],
            "Pq { link: Rgb10 }"
        );
    }

    #[test]
    fn an_unread_display_says_so() {
        let read = Read::default();
        let (_, decision) = hdr10_decision(&read, true, true);
        assert_eq!(decision, HdrDecision::Sdr(SdrReason::DisplayNotRead));
    }
}
