use glass_bench_core::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassTokens {
    pub tint: f32,
    pub ring_alpha: f32,
    pub ring_width: f32,
    pub blur: f32,
    pub high_contrast_fill: f32,
    pub high_contrast_ring_alpha: f32,
    pub high_contrast_ring_width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusTokens {
    pub fill: f32,
    pub glow_alpha: f32,
    pub pointer_rest_cap: f32,
    pub pointer_ring_alpha: f32,
    pub pointer_ring_width: f32,
    pub tab_glow_blur: f32,
    pub tab_scale_gain: f32,
    pub button_glow_blur: f32,
    pub button_glow_alpha: f32,
    pub button_scale_gain: f32,
    pub high_contrast_ring_width: f32,
    pub high_contrast_ring_grow: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub panel: f32,
    pub card: f32,
    pub skeleton: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeScale {
    pub tab: f32,
    pub button: f32,
    pub title: f32,
    pub hint: f32,
    pub bold: u16,
    pub medium: u16,
    pub regular: u16,
    pub line_height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub tab_height: f32,
    pub tab_pad: f32,
    pub tab_gap: f32,
    pub button_height: f32,
    pub button_pad: f32,
    pub pill_gap: f32,
    pub message_gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPreset {
    pub focus_stiffness: f32,
    pub focus_damping: f32,
    pub shine_seconds: f32,
    pub focus_move_seconds: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub paper: Color,
    pub ink: Color,
    pub accent: Color,
    pub glass: GlassTokens,
    pub focus: FocusTokens,
    pub radii: Radii,
    pub type_scale: TypeScale,
    pub spacing: Spacing,
    pub motion: MotionPreset,
    pub high_contrast: bool,
}

impl Theme {
    pub fn cinema() -> Theme {
        Theme {
            name: "cinema",
            paper: Color::new(0.953, 0.933, 0.902, 1.0),
            ink: Color::new(0.043, 0.063, 0.086, 1.0),
            accent: Color::new(0.5, 0.6, 0.9, 1.0),
            glass: GlassTokens {
                tint: 0.055,
                ring_alpha: 0.16,
                ring_width: 1.5,
                blur: 1.0,
                high_contrast_fill: 0.96,
                high_contrast_ring_alpha: 0.7,
                high_contrast_ring_width: 2.5,
            },
            focus: FocusTokens {
                fill: 0.96,
                glow_alpha: 0.3,
                pointer_rest_cap: 0.2,
                pointer_ring_alpha: 0.92,
                pointer_ring_width: 3.0,
                tab_glow_blur: 36.0,
                tab_scale_gain: 0.08,
                button_glow_blur: 50.0,
                button_glow_alpha: 0.55,
                button_scale_gain: 0.07,
                high_contrast_ring_width: 5.0,
                high_contrast_ring_grow: 6.0,
            },
            radii: Radii {
                panel: 44.0,
                card: 20.0,
                skeleton: 20.0,
            },
            type_scale: TypeScale {
                tab: 30.0,
                button: 32.0,
                title: 34.0,
                hint: 28.0,
                bold: 700,
                medium: 500,
                regular: 400,
                line_height: 1.25,
            },
            spacing: Spacing {
                tab_height: 80.0,
                tab_pad: 32.0,
                tab_gap: 12.0,
                button_height: 88.0,
                button_pad: 48.0,
                pill_gap: 12.0,
                message_gap: 14.0,
            },
            motion: MotionPreset {
                focus_stiffness: 380.0,
                focus_damping: 26.0,
                shine_seconds: 0.9,
                focus_move_seconds: 0.22,
            },
            high_contrast: false,
        }
    }

    pub fn daylight() -> Theme {
        let mut t = Theme::cinema();
        t.name = "daylight";
        t.paper = Color::new(0.07, 0.09, 0.13, 1.0);
        t.ink = Color::new(0.96, 0.95, 0.92, 1.0);
        t.accent = Color::new(0.2, 0.4, 0.85, 1.0);
        t.glass.tint = 0.09;
        t.glass.ring_alpha = 0.22;
        t.radii.panel = 24.0;
        t.radii.card = 12.0;
        t.radii.skeleton = 12.0;
        t.type_scale.bold = 600;
        t.focus.glow_alpha = 0.18;
        t.focus.tab_glow_blur = 22.0;
        t.spacing.tab_pad = 28.0;
        t
    }

    pub fn with_high_contrast(mut self, on: bool) -> Theme {
        self.high_contrast = on;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub theme: Theme,
    pub pointer: bool,
}

impl Skin {
    pub fn new(theme: Theme) -> Skin {
        Skin {
            theme,
            pointer: false,
        }
    }

    pub fn with_pointer(mut self, on: bool) -> Skin {
        self.pointer = on;
        self
    }

    pub fn paper(&self, a: f32) -> Color {
        self.theme.paper.alpha(a)
    }

    pub fn ink(&self, a: f32) -> Color {
        self.theme.ink.alpha(a)
    }

    pub fn txt(&self, a: f32) -> Color {
        if self.theme.high_contrast {
            self.paper((0.55 + a * 0.45).min(1.0))
        } else {
            self.paper(a)
        }
    }

    pub fn hover_split(&self, f: f32) -> (f32, f32) {
        if self.pointer {
            (0.0, f.clamp(0.0, 1.0))
        } else {
            (f, 0.0)
        }
    }
}
