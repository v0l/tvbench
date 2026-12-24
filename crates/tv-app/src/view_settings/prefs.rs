use glass_bench_render::Quality;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pref {
    Quality,
    RenderScale,
    ReducedMotion,
    HighContrast,
    Style,
    Screensaver,
    Overscan,
    Subtitle(crate::subtitle_prefs::Row),
    Audio(crate::audio_control::Row),
    KeyHints,
    DebugOverlay,
    Remote,
    Updates,
    #[cfg(feature = "os")]
    Network,
    Metadata,
    LiveTv,
    TunerStatus,
    TunerScan,
    GuideBackground,
    GuideQuiet,
    GuideIdle,
    #[cfg(feature = "os")]
    OsCheck,
    #[cfg(feature = "os")]
    OsInstall,
    #[cfg(feature = "os")]
    OsRestart,
    #[cfg(feature = "os")]
    OsSecurity,
    #[cfg(feature = "os")]
    OsResult,
    System,
    Version,
    Donate,
    SourceCode,
    Licences,
    Benchmark,
    Logs,
    #[cfg(feature = "share")]
    ShareSources,
    ClearCache,
    #[cfg(feature = "os")]
    CecWake,
    #[cfg(feature = "os")]
    CecActive,
    #[cfg(feature = "os")]
    Display,
    #[cfg(feature = "os")]
    RefreshMatch,
    #[cfg(feature = "os")]
    Power,
    #[cfg(feature = "os")]
    PowerMenu,
    #[cfg(feature = "os")]
    StandbyFollowsTv,
    #[cfg(feature = "os")]
    Ssh,
    #[cfg(feature = "os")]
    SshDetails,
    Deinterlace,
    DeinterlaceQuality,
}

impl Pref {
    pub fn label(self) -> &'static str {
        match self {
            Pref::Quality => "Quality",
            Pref::RenderScale => "Render scale",
            Pref::ReducedMotion => "Reduced motion",
            Pref::HighContrast => "High contrast",
            Pref::Style => "Style",
            Pref::Screensaver => "Screensaver",
            Pref::Overscan => "Safe area margin",
            Pref::Subtitle(r) => r.label(),
            Pref::Audio(r) => r.label(),
            Pref::KeyHints => "Key hints",
            Pref::DebugOverlay => "Debug overlay at start",
            Pref::Remote => "Phone remote",
            Pref::Updates => "App update",
            #[cfg(feature = "os")]
            Pref::Network => "Wi-Fi and address",
            Pref::Metadata => "Metadata services",
            Pref::LiveTv => "Channels",
            Pref::TunerStatus => "Tuner status",
            Pref::TunerScan => "Scan for channels",
            Pref::GuideBackground => "Guide in the background",
            Pref::GuideQuiet => "Guide quiet hours",
            Pref::GuideIdle => "Guide only when idle",
            #[cfg(feature = "os")]
            Pref::OsCheck => "Check for updates",
            #[cfg(feature = "os")]
            Pref::OsInstall => "Install updates",
            #[cfg(feature = "os")]
            Pref::OsRestart => "Restart to finish",
            #[cfg(feature = "os")]
            Pref::OsSecurity => "Install security updates automatically",
            #[cfg(feature = "os")]
            Pref::OsResult => "Last update result",
            Pref::System => "About this box",
            Pref::Version => "Version",
            Pref::Donate => "Donate with Bitcoin",
            Pref::SourceCode => "Source code",
            Pref::Licences => "Licences",
            Pref::Benchmark => "Benchmark",
            Pref::Logs => "Logs",
            #[cfg(feature = "share")]
            Pref::ShareSources => "Share sources",
            Pref::ClearCache => "Clear cache",
            #[cfg(feature = "os")]
            Pref::CecWake => "HDMI control (CEC)",
            #[cfg(feature = "os")]
            Pref::CecActive => "HDMI input",
            #[cfg(feature = "os")]
            Pref::Display => "Display link",
            #[cfg(feature = "os")]
            Pref::RefreshMatch => "Match refresh rate",
            #[cfg(feature = "os")]
            Pref::Power => "Power supply",
            #[cfg(feature = "os")]
            Pref::PowerMenu => "Power",
            #[cfg(feature = "os")]
            Pref::StandbyFollowsTv => "Turn off with the TV",
            #[cfg(feature = "os")]
            Pref::Ssh => "SSH",
            #[cfg(feature = "os")]
            Pref::SshDetails => "SSH connection",
            Pref::Deinterlace => "Deinterlacing",
            Pref::DeinterlaceQuality => "Deinterlacing quality",
        }
    }

    pub fn all() -> Vec<Pref> {
        let mut v = vec![
            Pref::Quality,
            Pref::RenderScale,
            Pref::ReducedMotion,
            Pref::HighContrast,
            Pref::Style,
            Pref::Screensaver,
            Pref::Overscan,
            Pref::KeyHints,
            Pref::DebugOverlay,
            Pref::Remote,
            Pref::Updates,
            Pref::Metadata,
            Pref::LiveTv,
            Pref::TunerStatus,
            Pref::TunerScan,
            Pref::GuideBackground,
            Pref::GuideQuiet,
            Pref::GuideIdle,
            Pref::System,
            Pref::Version,
            Pref::Donate,
            Pref::SourceCode,
            Pref::Licences,
            Pref::Benchmark,
            Pref::Logs,
            #[cfg(feature = "share")]
            Pref::ShareSources,
            Pref::ClearCache,
            Pref::Deinterlace,
            Pref::DeinterlaceQuality,
        ];
        #[cfg(feature = "os")]
        v.extend([
            Pref::Network,
            Pref::OsCheck,
            Pref::OsInstall,
            Pref::OsRestart,
            Pref::OsSecurity,
            Pref::OsResult,
            Pref::CecWake,
            Pref::CecActive,
            Pref::Display,
            Pref::RefreshMatch,
            Pref::Power,
            Pref::PowerMenu,
            Pref::StandbyFollowsTv,
            Pref::Ssh,
            Pref::SshDetails,
        ]);
        v.extend(
            crate::subtitle_prefs::ROWS
                .iter()
                .map(|r| Pref::Subtitle(*r)),
        );
        v.extend(crate::audio_control::ROWS.iter().map(|r| Pref::Audio(*r)));
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Column,
    Rows,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub reduced: bool,
    pub high_contrast: bool,
    pub quality: Option<Quality>,
    pub render_scale: Option<f32>,
    pub overscan: u32,
    pub screensaver: usize,
    pub style: String,
    pub subtitles: crate::subtitle_prefs::SubtitlePrefs,
    pub key_hints: bool,
    pub debug_overlay: bool,
    pub hdr_output: bool,
    pub refresh_match: tv_core::refresh::Match,
    pub deinterlace: lumina_video_core::deinterlace::policy::Settings,
    pub scroll_anchor: f32,
    pub live: crate::live_prefs::LivePrefs,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            reduced: false,
            high_contrast: false,
            quality: None,
            render_scale: None,
            overscan: 0,
            screensaver: 0,
            style: crate::theme::STYLES[0].to_string(),
            subtitles: crate::subtitle_prefs::SubtitlePrefs::default(),
            key_hints: true,
            debug_overlay: false,
            hdr_output: std::env::var("TVBENCH_HDR").map_or(true, |v| v != "off"),
            refresh_match: tv_core::refresh::Match::Auto,
            deinterlace: lumina_video_core::deinterlace::policy::Settings::default(),
            scroll_anchor: tv_core::scroll::ANCHOR,
            live: crate::live_prefs::LivePrefs::default(),
        }
    }
}

pub fn cycle_mode(
    m: lumina_video_core::deinterlace::policy::Mode,
) -> lumina_video_core::deinterlace::policy::Mode {
    use lumina_video_core::deinterlace::policy::Mode;
    match m {
        Mode::Off => Mode::Auto,
        Mode::Auto => Mode::Always,
        Mode::Always => Mode::Off,
    }
}

pub fn cycle_quality(
    q: lumina_video_core::deinterlace::policy::Quality,
) -> lumina_video_core::deinterlace::policy::Quality {
    use lumina_video_core::deinterlace::policy::Quality;
    match q {
        Quality::Automatic => Quality::MotionAdaptive,
        Quality::MotionAdaptive => Quality::Bob,
        Quality::Bob => Quality::Automatic,
    }
}

pub fn idle_choices() -> [u32; 5] {
    [0, 60, 300, 900, 1800]
}

pub fn idle_seconds(choice: usize) -> f32 {
    idle_choices()[choice.min(4)] as f32
}

pub fn idle_label(choice: usize) -> String {
    match idle_choices()[choice.min(4)] {
        0 => "Never".to_string(),
        s if s < 3600 => format!("After {} min", s / 60),
        s => format!("After {} h", s / 3600),
    }
}

pub fn style_label(style: &str) -> String {
    let mut c = style.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

pub fn style_index(style: &str) -> usize {
    crate::theme::STYLES
        .iter()
        .position(|s| *s == style)
        .unwrap_or(0)
}

pub fn quality_label(q: Option<Quality>) -> &'static str {
    match q {
        None => "Auto",
        Some(Quality::Low) => "Low",
        Some(Quality::Medium) => "Medium",
        Some(Quality::High) => "High",
    }
}

pub fn quality_key(q: Option<Quality>) -> &'static str {
    match q {
        None => "auto",
        Some(Quality::Low) => "low",
        Some(Quality::Medium) => "medium",
        Some(Quality::High) => "high",
    }
}

pub fn quality_from_key(key: &str) -> Option<Quality> {
    match key {
        "low" => Some(Quality::Low),
        "medium" => Some(Quality::Medium),
        "high" => Some(Quality::High),
        _ => None,
    }
}

pub fn render_scale_label(s: Option<f32>) -> &'static str {
    match s {
        None => "Auto",
        Some(v) if v >= 1.0 => "100 percent",
        Some(v) if v >= 0.75 => "75 percent",
        Some(_) => "50 percent",
    }
}

pub fn next_render_scale(s: Option<f32>) -> Option<f32> {
    match s {
        None => Some(1.0),
        Some(v) if v >= 1.0 => Some(0.75),
        Some(v) if v >= 0.75 => Some(0.5),
        Some(_) => None,
    }
}

pub fn next_quality(q: Option<Quality>) -> Option<Quality> {
    match q {
        None => Some(Quality::Low),
        Some(Quality::Low) => Some(Quality::Medium),
        Some(Quality::Medium) => Some(Quality::High),
        Some(Quality::High) => None,
    }
}
