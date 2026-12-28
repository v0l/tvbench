use std::sync::RwLock;

use glass_bench_core::geom::Color;
use glass_bench_render::Quality;
use glass_bench_ui::{
    FrameStyleOverride, Framed, Look, PRESETS, Paint, Swatch, Tone, palette_color, set_default_look,
};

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

const LIST_ROW_RADIUS: f32 = 24.0;

fn hex(rgb: u32) -> Swatch {
    Swatch::solid(Paint::Color(Color::hex(rgb)))
}

fn rgb(r: f32, g: f32, b: f32) -> Swatch {
    rgba(r, g, b, 1.0)
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Swatch {
    Swatch::solid(Paint::Color(Color::new(r, g, b, a)))
}

fn tone(t: Tone) -> Swatch {
    Swatch::solid(Paint::Tone(t))
}

fn faded(s: Swatch, alpha: f32) -> Swatch {
    Swatch {
        alpha: Some(alpha),
        ..s
    }
}

fn mix(from: Tone, to: Tone, t: f32) -> Swatch {
    Swatch {
        from: Paint::Tone(from),
        to: Paint::Tone(to),
        t,
        alpha: None,
    }
}

fn palette() -> Vec<(&'static str, Swatch)> {
    vec![
        ("blocked", rgba(0.55, 0.12, 0.10, 0.82)),
        ("error", hex(0xff9a8a)),
        ("error_on_focus", hex(0xb02a1a)),
        ("favourite", hex(0xf2c14e)),
        ("focus_ring", tone(Tone::White)),
        ("glow_blue", faded(hex(0x3b4f8a), 0.26)),
        ("glow_blue_soft", faded(hex(0x3b4f8a), 0.2)),
        ("glow_green", faded(hex(0x2f7a5f), 0.26)),
        ("glow_green_soft", faded(hex(0x2f7a5f), 0.18)),
        ("glow_teal", faded(hex(0x2f6b7a), 0.26)),
        ("glow_teal_faint", faded(hex(0x2f6b7a), 0.12)),
        ("glow_teal_settings", faded(hex(0x2f6b7a), 0.25)),
        ("glow_violet", faded(hex(0x5a3a8a), 0.28)),
        ("hd_badge", hex(0x6fb4e8)),
        ("icon_accessibility", hex(0x3f7fb0)),
        ("icon_audio", hex(0x8a5bd0)),
        ("icon_band", rgb(0.25, 0.61, 1.0)),
        ("icon_default", hex(0x4f6f8f)),
        ("icon_dlna", hex(0x2f8aa0)),
        ("icon_emby", hex(0x3f9b5a)),
        ("icon_folder", hex(0xc98a2b)),
        ("icon_jellyfin", hex(0x6b5bd6)),
        ("icon_live", hex(0xb5469a)),
        ("icon_network", hex(0x2f9a8a)),
        ("icon_plugin", hex(0x6f7a8a)),
        ("icon_radio", hex(0xc4503f)),
        ("icon_remote", hex(0xc4603f)),
        ("icon_subtitles", hex(0xb58a2f)),
        ("icon_system", hex(0x6f7a8a)),
        ("icon_updates", hex(0x4f9a4f)),
        ("icon_video", hex(0x3d7bb5)),
        ("icon_wash", rgb(0.09, 0.14, 0.24)),
        ("image", tone(Tone::White)),
        ("letterbox", tone(Tone::Black)),
        ("live_now", hex(0xff6a5a)),
        ("locked", hex(0x3fae6a)),
        ("logo_plate", rgb(0.96, 0.96, 0.97)),
        ("no_signal", hex(0xd0584a)),
        ("notice", rgb(1.0, 0.74, 0.38)),
        ("on_badge", tone(Tone::White)),
        ("osd_plate", tone(Tone::Black)),
        ("osd_text", tone(Tone::White)),
        ("player_accent", rgb(0.55, 0.78, 1.0)),
        ("remux", rgb(0.80, 0.90, 1.0)),
        ("shadow", tone(Tone::Black)),
        ("smooth", rgb(0.4, 0.9, 0.5)),
        ("stall", rgb(1.0, 0.35, 0.3)),
        ("subtitle", tone(Tone::White)),
        ("success", hex(0x6fd3a5)),
        ("warning", hex(0xd9a441)),
        ("wash_blue", hex(0x161f33)),
        ("wash_green", hex(0x12261f)),
        ("wash_teal", hex(0x15202f)),
        ("wash_violet", hex(0x1b1530)),
    ]
}

fn flat_palette() -> [(&'static str, Swatch); 14] {
    let accent = tone(Tone::Accent);
    let wash = mix(Tone::Ink, Tone::Accent, 0.06);
    [
        ("error_on_focus", hex(0xb02a1a)),
        ("focus_ring", accent),
        ("glow_blue", faded(accent, 0.12)),
        ("glow_blue_soft", faded(accent, 0.08)),
        ("glow_green", faded(accent, 0.12)),
        ("glow_green_soft", faded(accent, 0.08)),
        ("glow_teal", faded(accent, 0.12)),
        ("glow_teal_faint", faded(accent, 0.06)),
        ("glow_teal_settings", faded(accent, 0.12)),
        ("glow_violet", faded(accent, 0.12)),
        ("wash_blue", wash),
        ("wash_green", wash),
        ("wash_teal", wash),
        ("wash_violet", wash),
    ]
}

pub fn load(style: &str, high_contrast: bool) -> Option<Look> {
    let theme = Look::cinema().theme.with_high_contrast(high_contrast);
    let mut base = Look::from_theme(theme).with_glass_rows();
    base.theme.palette.set_all(&palette());
    base.theme = base.theme.with_frame_override(
        Framed::ListRow,
        FrameStyleOverride {
            radius: Some(LIST_ROW_RADIUS),
            ..FrameStyleOverride::NONE
        },
    );
    let mut look = base.restyle(style)?;
    if style == "flat" {
        look.theme.palette.set_all(&flat_palette());
    }
    Some(look)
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
        load(style, hc).unwrap_or_else(|| {
            log::error!("theme: unknown style {style}");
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
    fn every_hue_and_icon_is_in_the_theme_for_every_style() {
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
