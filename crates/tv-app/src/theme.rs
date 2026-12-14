use std::sync::RwLock;

use glass_bench_core::geom::Color;
use glass_bench_render::Quality;
use glass_bench_ui::{Look, PRESETS, palette_color, set_default_look};

pub const TOML: &str = include_str!("../theme/tvbench.toml");
pub const STYLES: [&str; 3] = PRESETS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    Error,
    ErrorOnFocus,
    Blocked,
    LiveNow,
    Favourite,
    Locked,
    Warning,
    NoSignal,
    HdBadge,
    Notice,
    Remux,
    PlayerAccent,
    LogoPlate,
    Stall,
    Smooth,
    Success,
    Shadow,
    Letterbox,
    OsdPlate,
    Image,
    OnBadge,
    FocusRing,
    Subtitle,
    OsdText,
    WashBlue,
    WashTeal,
    WashGreen,
    WashViolet,
    GlowBlue,
    GlowBlueSoft,
    GlowGreen,
    GlowGreenSoft,
    GlowTeal,
    GlowTealSettings,
    GlowTealFaint,
    GlowViolet,
    IconWash,
    IconBand,
}

impl Hue {
    pub const ALL: [Hue; 38] = [
        Hue::Error,
        Hue::ErrorOnFocus,
        Hue::Blocked,
        Hue::LiveNow,
        Hue::Favourite,
        Hue::Locked,
        Hue::Warning,
        Hue::NoSignal,
        Hue::HdBadge,
        Hue::Notice,
        Hue::Remux,
        Hue::PlayerAccent,
        Hue::LogoPlate,
        Hue::Stall,
        Hue::Smooth,
        Hue::Success,
        Hue::Shadow,
        Hue::Letterbox,
        Hue::OsdPlate,
        Hue::Image,
        Hue::OnBadge,
        Hue::FocusRing,
        Hue::Subtitle,
        Hue::OsdText,
        Hue::WashBlue,
        Hue::WashTeal,
        Hue::WashGreen,
        Hue::WashViolet,
        Hue::GlowBlue,
        Hue::GlowBlueSoft,
        Hue::GlowGreen,
        Hue::GlowGreenSoft,
        Hue::GlowTeal,
        Hue::GlowTealSettings,
        Hue::GlowTealFaint,
        Hue::GlowViolet,
        Hue::IconWash,
        Hue::IconBand,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Hue::Error => "error",
            Hue::ErrorOnFocus => "error_on_focus",
            Hue::Blocked => "blocked",
            Hue::LiveNow => "live_now",
            Hue::Favourite => "favourite",
            Hue::Locked => "locked",
            Hue::Warning => "warning",
            Hue::NoSignal => "no_signal",
            Hue::HdBadge => "hd_badge",
            Hue::Notice => "notice",
            Hue::Remux => "remux",
            Hue::PlayerAccent => "player_accent",
            Hue::LogoPlate => "logo_plate",
            Hue::Stall => "stall",
            Hue::Smooth => "smooth",
            Hue::Success => "success",
            Hue::Shadow => "shadow",
            Hue::Letterbox => "letterbox",
            Hue::OsdPlate => "osd_plate",
            Hue::Image => "image",
            Hue::OnBadge => "on_badge",
            Hue::FocusRing => "focus_ring",
            Hue::Subtitle => "subtitle",
            Hue::OsdText => "osd_text",
            Hue::WashBlue => "wash_blue",
            Hue::WashTeal => "wash_teal",
            Hue::WashGreen => "wash_green",
            Hue::WashViolet => "wash_violet",
            Hue::GlowBlue => "glow_blue",
            Hue::GlowBlueSoft => "glow_blue_soft",
            Hue::GlowGreen => "glow_green",
            Hue::GlowGreenSoft => "glow_green_soft",
            Hue::GlowTeal => "glow_teal",
            Hue::GlowTealSettings => "glow_teal_settings",
            Hue::GlowTealFaint => "glow_teal_faint",
            Hue::GlowViolet => "glow_violet",
            Hue::IconWash => "icon_wash",
            Hue::IconBand => "icon_band",
        }
    }

    pub fn color(self) -> Color {
        palette_color(self.name()).unwrap_or_default()
    }
}

pub const ICON_KEYS: [&str; 15] = [
    "jellyfin",
    "emby",
    "folder",
    "radio",
    "dlna",
    "live",
    "plugin",
    "video",
    "audio",
    "subtitles",
    "network",
    "remote",
    "updates",
    "system",
    "accessibility",
];

pub fn icon_color(key: &str) -> Color {
    let name = if ICON_KEYS.contains(&key) {
        key
    } else {
        "default"
    };
    palette_color(&format!("icon_{name}")).unwrap_or_default()
}

pub fn load(style: &str, high_contrast: bool) -> Result<Look, String> {
    let base = Look::cinema();
    let base = Look::from_theme(base.theme.with_high_contrast(high_contrast)).with_glass_rows();
    Look::load_styled(base, TOML, style)
}

struct Installed {
    style: String,
    looks: [Look; 2],
}

static INSTALLED: RwLock<Option<Installed>> = RwLock::new(None);

pub fn style_or_default(style: &str) -> &str {
    if STYLES.contains(&style) {
        style
    } else {
        STYLES[0]
    }
}

pub fn install(style: &str) {
    let style = style_or_default(style);
    if INSTALLED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|i| i.style == style)
    {
        return;
    }
    let pick = |hc| {
        load(style, hc).unwrap_or_else(|e| {
            log::error!("theme {style}: {e}");
            Look::cinema().with_glass_rows()
        })
    };
    let looks = [pick(false), pick(true)];
    set_default_look(looks[0]);
    *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = Some(Installed {
        style: style.to_string(),
        looks,
    });
}

pub fn installed_style() -> String {
    INSTALLED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or_else(|| STYLES[0].to_string(), |i| i.style.clone())
}

pub fn look(high_contrast: bool, quality: Quality) -> Look {
    let looks = INSTALLED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|i| i.looks);
    let looks = match looks {
        Some(l) => l,
        None => {
            install(STYLES[0]);
            return look(high_contrast, quality);
        }
    };
    looks[usize::from(high_contrast)].with_quality(quality)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hue_and_icon_is_in_the_theme_file_for_every_style() {
        for style in STYLES {
            let look = load(style, false).unwrap();
            for h in Hue::ALL {
                assert!(
                    look.theme.color(h.name()).is_some(),
                    "{style}: {}",
                    h.name()
                );
            }
            for k in ICON_KEYS.iter().chain(["default"].iter()) {
                assert!(
                    look.theme.color(&format!("icon_{k}")).is_some(),
                    "{style}: icon_{k}"
                );
            }
        }
    }

    #[test]
    fn every_palette_entry_has_a_hue_or_an_icon() {
        let look = load(STYLES[0], false).unwrap();
        for name in look.theme.palette.names() {
            let used = Hue::ALL.iter().any(|h| h.name() == name)
                || name
                    .strip_prefix("icon_")
                    .is_some_and(|k| k == "default" || ICON_KEYS.contains(&k));
            assert!(used, "palette entry {name} is read by nothing");
        }
    }

    #[test]
    fn the_cinema_style_draws_the_glass_rows_at_the_tvbench_radius() {
        let look = load("cinema", false).unwrap();
        let mut want = Look::cinema().theme;
        want.list.row_radius = 24.0;
        assert_eq!(look.theme.list, want.list);
        assert_eq!(look.theme.paper, want.paper);
        assert_eq!(look.theme.ink, want.ink);
        assert_eq!(
            look.style(glass_bench_ui::Surface::Row),
            Look::cinema()
                .with_glass_rows()
                .style(glass_bench_ui::Surface::Row)
        );
    }

    #[test]
    fn the_flat_style_changes_colours_frames_and_surfaces() {
        let cinema = load("cinema", false).unwrap();
        let flat = load("flat", false).unwrap();
        assert_ne!(flat.theme.paper, cinema.theme.paper);
        assert_ne!(flat.theme.list.row_radius, cinema.theme.list.row_radius);
        assert_ne!(
            flat.theme.color("wash_blue"),
            cinema.theme.color("wash_blue")
        );
        for s in glass_bench_ui::SURFACES {
            if matches!(
                s,
                glass_bench_ui::Surface::Track | glass_bench_ui::Surface::Thumb
            ) {
                continue;
            }
            assert_ne!(flat.style(s), cinema.style(s), "{s:?}");
        }
    }
}
