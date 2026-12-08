use tv_core::colour::ColourInfo;
use tv_core::hdr::HdrDecision;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub pixel_clock_khz: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra8,
    Rgb10a2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentOutcome {
    Presented { hdr: bool, format: PixelFormat },
    HdrFallback { reason: String, format: PixelFormat },
    Paused,
    NoDisplay,
}

pub trait DisplayBackend {
    fn name(&self) -> &'static str;
    fn mode(&self) -> Option<OutputMode>;
    fn present(
        &mut self,
        decision: HdrDecision,
        colour: Option<&ColourInfo>,
    ) -> Result<PresentOutcome, String>;
}
