use std::path::Path;

use lumina_video_core::display_probe::{
    EdidHdr, OutputNow, connected_displays, connector_output_name, output_of_window,
    read_window_display_for,
};
use lumina_video_core::report::Report;
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::hdr::{DisplayHdr, HdrLink};

use crate::controls::HdrEnv;

pub const DRM_DIR: &str = "/sys/class/drm";
pub const DRI_DIR: &str = "/dev/dri";

pub fn colour_ramp(dri_dir: &Path, connector: &str) -> Option<String> {
    let outputs = match lumina_video_core::colour_pipeline::output_pipelines(dri_dir) {
        Ok(o) => o,
        Err(why) => {
            log::debug!("output colour pipeline unread: {why}");
            return None;
        }
    };
    lumina_video_core::colour_pipeline::pq_warning(&outputs, connector)
}

#[derive(Debug, Clone, Default)]
pub struct Read {
    pub connector: Option<String>,
    pub edid: Option<EdidHdr>,
    pub output_now: Option<OutputNow>,
    pub ramp: Option<String>,
}

impl Read {
    pub fn display(&self) -> Option<DisplayHdr> {
        self.connector
            .as_ref()
            .map(|_| DisplayHdr::from_edid(self.edid.as_ref()))
    }

    pub fn peak_nits(&self) -> Option<f32> {
        self.edid.as_ref().and_then(|e| e.max_nits)
    }

    pub fn link(&self) -> HdrLink {
        #[cfg(feature = "os")]
        if let Some(link) = self
            .edid
            .as_ref()
            .and_then(|e| crate::hdmi_link::HdmiLink::load()?.hdr_link(e.ycbcr422, e.ycbcr420))
        {
            return link;
        }
        HdrLink::Rgb10
    }

    pub fn screen_name(&self) -> Option<String> {
        self.connector.as_deref().map(connector_output_name)
    }
}

pub fn resolve(drm_dir: &Path, monitor: Option<&str>, outputs: &[OutputNow]) -> Read {
    let picked = read_window_display_for(drm_dir, monitor, outputs);
    Read {
        connector: picked.as_ref().map(|p| p.0.clone()),
        edid: picked.and_then(|p| p.1),
        output_now: output_of_window(outputs, monitor).cloned(),
        ramp: None,
    }
}

pub fn read_now(drm_dir: &Path, monitor: Option<&str>) -> Read {
    let outputs = lumina_video_core::compositor_output::read_outputs().unwrap_or_else(|why| {
        log::debug!("compositor output not read: {why}");
        Vec::new()
    });
    let mut read = resolve(drm_dir, monitor, &outputs);
    read.ramp = read
        .connector
        .as_deref()
        .and_then(|c| colour_ramp(Path::new(DRI_DIR), &connector_output_name(c)));
    if let Some(why) = &read.ramp {
        log::warn!("{why}");
    }
    read
}

pub fn report(drm_dir: &Path, outputs: Result<Vec<OutputNow>, String>) -> Report {
    report_with(drm_dir, outputs, |c| colour_ramp(Path::new(DRI_DIR), c))
}

pub fn report_with(
    drm_dir: &Path,
    outputs: Result<Vec<OutputNow>, String>,
    ramp_of: impl Fn(&str) -> Option<String>,
) -> Report {
    let unread = outputs.as_ref().err().cloned();
    let outputs = outputs.unwrap_or_default();
    let hdr10 = ColourInfo::new(VideoRange::Hdr10);
    let screens: Vec<_> = connected_displays(drm_dir)
        .iter()
        .map(|d| {
            let name = connector_output_name(&d.connector);
            let read = resolve(drm_dir, Some(&name), &outputs);
            let env = HdrEnv {
                display: read.display(),
                link: Some(read.link()),
                peak_nits: read.peak_nits(),
                display_name: read.screen_name(),
                output_ramp: ramp_of(&name),
                ..HdrEnv::default()
            };
            serde_json::json!({
                "screen": name,
                "connector": d.connector,
                "display": env.display_text(),
                "compositor_transfer": read.output_now.as_ref()
                    .filter(|o| o.name.as_deref() == Some(name.as_str()))
                    .map(|o| o.transfer.clone()),
                "hdr10_film_fullscreen": format!("{:?}", env.decide(true, Some(&hdr10))),
                "output_ramp": env.output_ramp,
            })
        })
        .collect();
    let none = screens.is_empty().then(|| {
        format!(
            "no connected screen with an EDID under {}",
            drm_dir.display()
        )
    });
    Report {
        json: serde_json::json!({
            "screens": screens,
            "screens_unread": none,
            "compositor_outputs_unread": unread,
        }),
    }
}

pub fn report_now() -> Report {
    report(
        Path::new(DRM_DIR),
        lumina_video_core::compositor_output::read_outputs(),
    )
}
