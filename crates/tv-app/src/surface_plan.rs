use tv_core::hdr::HdrDecision;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfacePlan {
    pub format: wgpu::TextureFormat,
    pub color_space: wgpu::SurfaceColorSpace,
}

impl SurfacePlan {
    pub const PQ: SurfacePlan = SurfacePlan {
        format: HDR_FORMAT,
        color_space: wgpu::SurfaceColorSpace::Bt2100Pq,
    };

    pub fn sdr(format: wgpu::TextureFormat) -> SurfacePlan {
        SurfacePlan {
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
        }
    }

    pub fn is_pq(&self) -> bool {
        *self == SurfacePlan::PQ
    }

    pub fn apply_to(&self, config: &mut wgpu::SurfaceConfiguration) {
        config.format = self.format;
        config.color_space = self.color_space;
    }
}

pub const HDR_FORMAT: wgpu::TextureFormat = glass_bench_render::tonemap::HDR_OUTPUT_FORMAT;

pub const WINDOW_FORMATS: [wgpu::TextureFormat; 3] = [
    wgpu::TextureFormat::Rgba8Unorm,
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgb10a2Unorm,
];

pub fn plan_surface(
    decision: HdrDecision,
    formats: &[wgpu::TextureFormat],
    pq_formats: &[wgpu::TextureFormat],
) -> SurfacePlan {
    if decision.is_hdr() && pq_formats.contains(&HDR_FORMAT) {
        return SurfacePlan::PQ;
    }
    let sdr = formats
        .iter()
        .copied()
        .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
        .or_else(|| formats.iter().copied().find(|f| !f.is_srgb()))
        .or_else(|| formats.first().copied())
        .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
    SurfacePlan::sdr(sdr)
}

pub fn window_format(offered: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    offered
        .iter()
        .map(|f| f.remove_srgb_suffix())
        .find(|f| WINDOW_FORMATS.contains(f))
}

pub fn window_plans() -> Vec<SurfacePlan> {
    let sdr = WINDOW_FORMATS.map(SurfacePlan::sdr);
    sdr.into_iter().chain([SurfacePlan::PQ]).collect()
}

pub fn pq_formats(caps: &wgpu::SurfaceCapabilities) -> Vec<wgpu::TextureFormat> {
    caps.format_capabilities
        .iter()
        .filter(|f| f.color_spaces.contains(wgpu::SurfaceColorSpaces::BT2100_PQ))
        .map(|f| f.format)
        .collect()
}

pub fn log_configure(config: &wgpu::SurfaceConfiguration) {
    log::info!(
        "surface configured {}x{} {:?} {:?}, {:?}, usage {:?}",
        config.width,
        config.height,
        config.format,
        config.color_space,
        config.present_mode,
        config.usage
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::hdr::{HdrLink, SdrReason};
    use wgpu::TextureFormat as F;

    const PQ: HdrDecision = HdrDecision::Pq {
        link: HdrLink::Rgb10,
    };
    const SDR: HdrDecision = HdrDecision::Sdr(SdrReason::ContentIsSdr);

    #[test]
    fn hdr_picks_ten_bit_with_pq_when_the_surface_offers_it() {
        let plan = plan_surface(PQ, &[F::Bgra8Unorm, F::Rgb10a2Unorm], &[HDR_FORMAT]);
        assert_eq!(plan, SurfacePlan::PQ);
    }

    #[test]
    fn hdr_without_pq_support_stays_sdr() {
        let plan = plan_surface(PQ, &[F::Bgra8Unorm], &[]);
        assert_eq!(plan, SurfacePlan::sdr(F::Bgra8Unorm));
    }

    #[test]
    fn sdr_prefers_a_non_srgb_format() {
        let plan = plan_surface(SDR, &[F::Bgra8UnormSrgb, F::Rgba8Unorm], &[HDR_FORMAT]);
        assert_eq!(plan.format, F::Rgba8Unorm);
    }

    #[test]
    fn a_ten_bit_sdr_surface_is_not_taken_for_pq() {
        assert!(!plan_surface(SDR, &[HDR_FORMAT], &[HDR_FORMAT]).is_pq());
        assert!(plan_surface(PQ, &[HDR_FORMAT], &[HDR_FORMAT]).is_pq());
    }

    #[test]
    fn the_window_takes_the_first_offered_format_it_can_draw_without_srgb() {
        let first = |offered: &[F]| window_format(offered);
        assert_eq!(
            first(&[F::Rgba8UnormSrgb, F::Bgra8UnormSrgb, F::Rgba8Unorm]),
            Some(F::Rgba8Unorm)
        );
        assert_eq!(
            first(&[F::Rgba16Float, F::Bgra8UnormSrgb]),
            Some(F::Bgra8Unorm)
        );
        assert_eq!(first(&[F::Rgb10a2Unorm]), Some(F::Rgb10a2Unorm));
        assert_eq!(first(&[F::Rgba16Float]), None);
    }
}
