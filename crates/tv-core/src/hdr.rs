use crate::colour::ColourInfo;
use glass_bench_core::Transfer;

pub const HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ: u64 = 600_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrLink {
    Rgb10,
    Ycbcr422,
    Ycbcr420,
    Unreachable,
}

impl HdrLink {
    pub fn label(self) -> &'static str {
        match self {
            HdrLink::Rgb10 => "RGB, 10 bit fits",
            HdrLink::Ycbcr422 => "YUV 4:2:2, 10 bit fits",
            HdrLink::Ycbcr420 => "YUV 4:2:0, 10 bit fits",
            HdrLink::Unreachable => "10 bit does not fit",
        }
    }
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
    } else if sink_422 && tmds_char_rate_hz(pixel_clock_khz, HdrLink::Ycbcr422, 10) <= max_tmds_hz {
        HdrLink::Ycbcr422
    } else if sink_420 && tmds_char_rate_hz(pixel_clock_khz, HdrLink::Ycbcr420, 10) <= max_tmds_hz {
        HdrLink::Ycbcr420
    } else {
        HdrLink::Unreachable
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayHdr {
    pub pq: bool,
    pub hlg: bool,
    pub static_metadata_type1: bool,
}

impl DisplayHdr {
    pub fn from_edid(edid: Option<&lumina_video_core::display_probe::EdidHdr>) -> DisplayHdr {
        DisplayHdr {
            pq: edid.is_some_and(|e| e.eotf_pq),
            hlg: edid.is_some_and(|e| e.eotf_hlg),
            static_metadata_type1: edid.is_some_and(|e| e.type1_metadata),
        }
    }
}

pub fn edid_monitor_name(edid: &[u8]) -> Option<String> {
    let base = edid.get(..128)?;
    base[54..126].chunks(18).find_map(|d| {
        if d[..3] != [0, 0, 0] || d[3] != 0xFC {
            return None;
        }
        let name: String = d[5..18]
            .iter()
            .take_while(|b| **b != b'\n' && **b != 0)
            .map(|b| *b as char)
            .collect();
        let name = name.trim().to_string();
        (!name.is_empty()).then_some(name)
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayKind {
    #[default]
    Tv,
    Monitor,
}

impl DisplayKind {
    pub fn noun(self) -> &'static str {
        match self {
            DisplayKind::Tv => "TV",
            DisplayKind::Monitor => "display",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdrReason {
    SettingOff,
    ContentIsSdr,
    ContentRangeUnknown,
    DisplayNotRead,
    DisplayHasNoPq,
    SurfaceHasNoPq,
    LinkCannotCarryHdr,
    DecoderDropsColour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrDecision {
    Sdr(SdrReason),
    Pq { link: HdrLink },
}

impl HdrDecision {
    pub fn is_hdr(self) -> bool {
        matches!(self, HdrDecision::Pq { .. })
    }
}

pub fn decide_hdr_output(
    setting_auto: bool,
    display: Option<DisplayHdr>,
    content: Option<&ColourInfo>,
    link: HdrLink,
) -> HdrDecision {
    if !setting_auto {
        return HdrDecision::Sdr(SdrReason::SettingOff);
    }
    let Some(content) = content else {
        return HdrDecision::Sdr(SdrReason::ContentRangeUnknown);
    };
    match content.output_transfer() {
        Some(Transfer::Pq) | Some(Transfer::Hlg) => {}
        Some(Transfer::Sdr) => return HdrDecision::Sdr(SdrReason::ContentIsSdr),
        None => return HdrDecision::Sdr(SdrReason::ContentRangeUnknown),
    }
    match display {
        Some(d) if d.pq && d.static_metadata_type1 => {}
        Some(_) => return HdrDecision::Sdr(SdrReason::DisplayHasNoPq),
        None => return HdrDecision::Sdr(SdrReason::DisplayNotRead),
    }
    if link == HdrLink::Unreachable {
        return HdrDecision::Sdr(SdrReason::LinkCannotCarryHdr);
    }
    HdrDecision::Pq { link }
}

pub fn surface_block(
    surface: Option<&lumina_video_core::playback_plan::SurfaceOffer>,
    gpu: Option<&lumina_video_core::playback_plan::GpuCaps>,
) -> Option<String> {
    let (offer, gpu) = (surface?, gpu?);
    let mut rejected = Vec::new();
    let out = lumina_video_core::playback_plan::output_for_surface(
        lumina_video_core::colour::DisplayCaps::hdr10(1.0),
        offer,
        gpu,
        &mut rejected,
    );
    (out.kind == lumina_video_core::colour::DisplayKind::Sdr).then(|| {
        rejected
            .first()
            .map(|r| r.reason.clone())
            .unwrap_or_default()
    })
}

pub fn limit_to_surface(
    decision: HdrDecision,
    surface: Option<&lumina_video_core::playback_plan::SurfaceOffer>,
    gpu: Option<&lumina_video_core::playback_plan::GpuCaps>,
) -> HdrDecision {
    match (decision, surface_block(surface, gpu)) {
        (HdrDecision::Pq { .. }, Some(_)) => HdrDecision::Sdr(SdrReason::SurfaceHasNoPq),
        _ => decision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::VideoRange;

    const PQ_TV: DisplayHdr = DisplayHdr {
        pq: true,
        hlg: true,
        static_metadata_type1: true,
    };
    const HLG_ONLY_TV: DisplayHdr = DisplayHdr {
        pq: false,
        hlg: true,
        static_metadata_type1: true,
    };
    const SDR_TV: DisplayHdr = DisplayHdr {
        pq: false,
        hlg: false,
        static_metadata_type1: false,
    };

    fn content(range: VideoRange) -> ColourInfo {
        ColourInfo::new(range)
    }

    #[test]
    fn hdr10_on_a_pq_tv_with_rgb_link_goes_out_as_pq() {
        let d = decide_hdr_output(
            true,
            Some(PQ_TV),
            Some(&content(VideoRange::Hdr10)),
            HdrLink::Rgb10,
        );
        assert_eq!(
            d,
            HdrDecision::Pq {
                link: HdrLink::Rgb10
            }
        );
    }

    #[test]
    fn hlg_content_on_a_pq_tv_goes_out_as_pq() {
        let d = decide_hdr_output(
            true,
            Some(PQ_TV),
            Some(&content(VideoRange::Hlg)),
            HdrLink::Rgb10,
        );
        assert!(d.is_hdr());
    }

    #[test]
    fn a_tv_without_pq_keeps_the_sdr_tone_map() {
        let d = decide_hdr_output(
            true,
            Some(SDR_TV),
            Some(&content(VideoRange::Hdr10)),
            HdrLink::Rgb10,
        );
        assert_eq!(d, HdrDecision::Sdr(SdrReason::DisplayHasNoPq));
    }

    #[test]
    fn a_display_that_was_never_read_is_not_called_sdr_only() {
        let d = decide_hdr_output(
            true,
            None,
            Some(&content(VideoRange::Hdr10)),
            HdrLink::Rgb10,
        );
        assert_eq!(d, HdrDecision::Sdr(SdrReason::DisplayNotRead));
    }

    #[test]
    fn a_pq_display_behind_a_surface_offering_only_bgra8_srgb_stays_sdr_with_the_plans_reason() {
        use lumina_video_core::display_probe::SurfaceHdr;
        use lumina_video_core::playback_plan::{GpuCaps, SurfaceOffer};
        let gpu = GpuCaps {
            name: "test gpu".into(),
            texture_format_16bit_norm: true,
            rgb10a2_surface: true,
            max_texture_dimension: 8192,
            dmabuf_import: Err("no dmabuf import in the test".into()),
            detile_ms_per_megapixel: None,
            pci_bus_id: None,
        };
        let sdr_only = SurfaceOffer {
            hdr: SurfaceHdr::default(),
            formats: vec!["Bgra8Unorm SRGB".into()],
            output_now: None,
            fullscreen: false,
        };
        let hdr_ok = SurfaceOffer {
            hdr: SurfaceHdr {
                pq: true,
                hlg: true,
                scrgb: false,
            },
            formats: vec!["Rgb10a2Unorm BT2100_PQ".into()],
            output_now: None,
            fullscreen: false,
        };
        let d = decide_hdr_output(
            true,
            Some(PQ_TV),
            Some(&content(VideoRange::Hdr10)),
            HdrLink::Rgb10,
        );
        assert_eq!(
            limit_to_surface(d, Some(&sdr_only), Some(&gpu)),
            HdrDecision::Sdr(SdrReason::SurfaceHasNoPq)
        );
        let why = surface_block(Some(&sdr_only), Some(&gpu)).unwrap();
        assert!(why.contains("Bgra8Unorm SRGB"), "{why}");
        assert_eq!(limit_to_surface(d, Some(&hdr_ok), Some(&gpu)), d);
        assert_eq!(limit_to_surface(d, None, Some(&gpu)), d);
        assert_eq!(limit_to_surface(d, Some(&sdr_only), None), d);
        let no_ten_bit = GpuCaps {
            rgb10a2_surface: false,
            ..gpu.clone()
        };
        assert_eq!(
            limit_to_surface(d, Some(&hdr_ok), Some(&no_ten_bit)),
            HdrDecision::Sdr(SdrReason::SurfaceHasNoPq)
        );
        let sdr = HdrDecision::Sdr(SdrReason::ContentIsSdr);
        assert_eq!(limit_to_surface(sdr, Some(&sdr_only), Some(&gpu)), sdr);
    }

    #[test]
    fn a_hlg_only_tv_is_not_sent_pq() {
        let d = decide_hdr_output(
            true,
            Some(HLG_ONLY_TV),
            Some(&content(VideoRange::Hlg)),
            HdrLink::Rgb10,
        );
        assert_eq!(d, HdrDecision::Sdr(SdrReason::DisplayHasNoPq));
    }

    #[test]
    fn four_k_sixty_falls_to_422_and_stays_hdr() {
        let link = choose_hdr_link(594_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, true, true);
        assert_eq!(link, HdrLink::Ycbcr422);
        let d = decide_hdr_output(true, Some(PQ_TV), Some(&content(VideoRange::Hdr10)), link);
        assert_eq!(
            d,
            HdrDecision::Pq {
                link: HdrLink::Ycbcr422
            }
        );
    }

    #[test]
    fn four_k_thirty_is_rgb() {
        let link = choose_hdr_link(297_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, true, true);
        let d = decide_hdr_output(true, Some(PQ_TV), Some(&content(VideoRange::Hdr10)), link);
        assert_eq!(
            d,
            HdrDecision::Pq {
                link: HdrLink::Rgb10
            }
        );
    }

    #[test]
    fn a_link_that_cannot_carry_ten_bit_falls_back_to_sdr() {
        let link = choose_hdr_link(594_000, HDMI_2_0_MAX_TMDS_CHAR_RATE_HZ, false, false);
        let d = decide_hdr_output(true, Some(PQ_TV), Some(&content(VideoRange::Hdr10)), link);
        assert_eq!(d, HdrDecision::Sdr(SdrReason::LinkCannotCarryHdr));
    }

    #[test]
    fn off_wins_over_everything() {
        let d = decide_hdr_output(
            false,
            Some(PQ_TV),
            Some(&content(VideoRange::Hdr10)),
            HdrLink::Rgb10,
        );
        assert_eq!(d, HdrDecision::Sdr(SdrReason::SettingOff));
    }

    #[test]
    fn sdr_and_unknown_content_stay_sdr() {
        let sdr = decide_hdr_output(
            true,
            Some(PQ_TV),
            Some(&content(VideoRange::Sdr)),
            HdrLink::Rgb10,
        );
        assert_eq!(sdr, HdrDecision::Sdr(SdrReason::ContentIsSdr));
        let unknown = decide_hdr_output(true, Some(PQ_TV), None, HdrLink::Rgb10);
        assert_eq!(unknown, HdrDecision::Sdr(SdrReason::ContentRangeUnknown));
        let dovi = decide_hdr_output(
            true,
            Some(PQ_TV),
            Some(&content(VideoRange::DolbyVision)),
            HdrLink::Rgb10,
        );
        assert_eq!(dovi, HdrDecision::Sdr(SdrReason::ContentRangeUnknown));
    }

    #[test]
    fn rpu_mapped_dolby_vision_goes_out_as_pq_and_base_layer_hdr10_too() {
        use crate::dovi::DoviInfo;
        let p5 = ColourInfo::with_dovi(
            DoviInfo::from_jellyfin(Some(5), Some(6), Some(0)).unwrap(),
            VideoRange::DolbyVision,
        );
        let d = decide_hdr_output(true, Some(PQ_TV), Some(&p5), HdrLink::Rgb10);
        assert!(d.is_hdr());
        let p81 = ColourInfo::with_dovi(
            DoviInfo::from_jellyfin(Some(8), Some(6), Some(1)).unwrap(),
            VideoRange::DolbyVisionHdr10,
        );
        assert!(decide_hdr_output(true, Some(PQ_TV), Some(&p81), HdrLink::Rgb10).is_hdr());
        let off = decide_hdr_output(false, Some(PQ_TV), Some(&p5), HdrLink::Rgb10);
        assert_eq!(off, HdrDecision::Sdr(SdrReason::SettingOff));
        let no_tv = decide_hdr_output(true, Some(SDR_TV), Some(&p5), HdrLink::Rgb10);
        assert_eq!(no_tv, HdrDecision::Sdr(SdrReason::DisplayHasNoPq));
    }
}
