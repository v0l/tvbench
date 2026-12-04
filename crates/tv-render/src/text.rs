use std::collections::HashMap;

use glyphon::{
    Attrs, Buffer, Color as GColor, Family, FontSystem, Metrics, Shaping, SwashCache, TextArea,
    TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
    cosmic_text::{Align, Ellipsize, EllipsizeHeightLimit, fontdb},
};

use crate::scene::{TextAlign, TextItem, TextStyle};

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

pub const FONT_FAMILY: &str = "Inter";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub lines: usize,
    pub truncated: bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text: String,
    size: u32,
    weight: u16,
    leading: u32,
    width: u32,
    lines: usize,
    align: u8,
}

fn key_for(text: &str, s: &TextStyle) -> Key {
    Key {
        text: text.to_string(),
        size: (s.size * 64.0) as u32,
        weight: s.weight,
        leading: (s.line_height * 1000.0) as u32,
        width: s.max_width.map(|w| (w * 64.0) as u32 + 1).unwrap_or(0),
        lines: s.max_lines,
        align: match s.align {
            TextAlign::Left => 0,
            TextAlign::Center => 1,
            TextAlign::Right => 2,
        },
    }
}

struct Entry {
    buffer: Buffer,
    metrics: TextMetrics,
    used: u64,
}

pub struct TextEngine {
    pub(crate) font_system: FontSystem,
    cache: HashMap<Key, Entry>,
    generation: u64,
}

impl TextEngine {
    pub fn new(system_fonts: bool) -> Self {
        let mut db = fontdb::Database::new();
        if system_fonts {
            db.load_system_fonts();
        }
        db.load_font_data(INTER_REGULAR.to_vec());
        db.load_font_data(INTER_MEDIUM.to_vec());
        db.load_font_data(INTER_BOLD.to_vec());
        db.set_sans_serif_family(FONT_FAMILY);
        db.set_serif_family(FONT_FAMILY);
        db.set_monospace_family(FONT_FAMILY);
        let font_system = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        Self {
            font_system,
            cache: HashMap::new(),
            generation: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.generation += 1;
        if self.cache.len() > 2048 {
            let g = self.generation;
            self.cache.retain(|_, e| g - e.used < 120);
        }
    }

    fn ensure(&mut self, text: &str, style: &TextStyle) -> Key {
        let key = key_for(text, style);
        if let Some(e) = self.cache.get_mut(&key) {
            e.used = self.generation;
            return key;
        }
        let leading = style.size * style.line_height;
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(style.size, leading));
        let wrap_on = style.max_width.is_some();
        buffer.set_wrap(if wrap_on { Wrap::Word } else { Wrap::None });
        buffer.set_size(style.max_width, None);
        if style.max_lines > 0 && wrap_on {
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(style.max_lines)));
        } else if wrap_on {
            buffer.set_ellipsize(Ellipsize::None);
        }
        let attrs = Attrs::new()
            .family(Family::Name(FONT_FAMILY))
            .weight(Weight(style.weight));
        let align = match style.align {
            TextAlign::Left => None,
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
        };
        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut self.font_system, false);
        let mut width: f32 = 0.0;
        let mut lines = 0usize;
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            lines += 1;
        }
        let shown_height = lines as f32 * leading;
        let truncated = style.max_lines > 0 && lines >= style.max_lines && {
            let natural = natural_width(&mut self.font_system, text, style);
            natural > style.max_width.unwrap_or(f32::MAX) * style.max_lines as f32 * 0.98
        };
        self.cache.insert(
            key.clone(),
            Entry {
                buffer,
                metrics: TextMetrics {
                    width,
                    height: shown_height,
                    lines,
                    truncated,
                },
                used: self.generation,
            },
        );
        key
    }

    pub fn measure(&mut self, text: &str, style: &TextStyle) -> TextMetrics {
        let key = self.ensure(text, style);
        self.cache[&key].metrics
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare(
        &mut self,
        renderer: &mut TextRenderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut TextAtlas,
        viewport: &Viewport,
        swash: &mut SwashCache,
        items: &[TextItem],
    ) -> Result<(), glyphon::PrepareError> {
        let keys: Vec<Key> = items
            .iter()
            .map(|it| self.ensure(&it.text, &it.style))
            .collect();
        let areas: Vec<TextArea> = keys
            .iter()
            .zip(items)
            .map(|(k, it)| {
                let c = it.clip;
                let big = 1.0e6;
                TextArea {
                    buffer: &self.cache[k].buffer,
                    left: it.x,
                    top: it.y,
                    scale: it.scale,
                    bounds: TextBounds {
                        left: c.x.clamp(-big, big) as i32,
                        top: c.y.clamp(-big, big) as i32,
                        right: c.right().clamp(-big, big) as i32,
                        bottom: c.bottom().clamp(-big, big) as i32,
                    },
                    default_color: GColor::rgba(
                        (it.style.color.r * 255.0).round() as u8,
                        (it.style.color.g * 255.0).round() as u8,
                        (it.style.color.b * 255.0).round() as u8,
                        (it.style.color.a * 255.0).round() as u8,
                    ),
                    custom_glyphs: &[],
                }
            })
            .collect();
        renderer.prepare(
            device,
            queue,
            &mut self.font_system,
            atlas,
            viewport,
            areas,
            swash,
        )
    }
}

fn natural_width(fs: &mut FontSystem, text: &str, style: &TextStyle) -> f32 {
    let mut b = Buffer::new(fs, Metrics::new(style.size, style.size * style.line_height));
    b.set_wrap(Wrap::None);
    b.set_size(None, None);
    let attrs = Attrs::new()
        .family(Family::Name(FONT_FAMILY))
        .weight(Weight(style.weight));
    b.set_text(text, &attrs, Shaping::Advanced, None);
    b.shape_until_scroll(fs, false);
    b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}
