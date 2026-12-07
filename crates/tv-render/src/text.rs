use std::collections::HashMap;

use glyphon::{
    Attrs, Buffer, Color as GColor, Family, FontSystem, Metrics, Shaping, SwashCache, TextArea,
    TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
    cosmic_text::{Align, fontdb},
};

use crate::scene::{TextAlign, TextItem, TextStyle};

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

const FALLBACK_FONTS: [&[u8]; 9] = [
    include_bytes!("../../../assets/fonts/NotoSansCJK-Subset-Regular.otf"),
    include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansArabic-Bold.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansHebrew-Bold.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansThai-Regular.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansThai-Bold.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../../../assets/fonts/NotoSansDevanagari-Bold.ttf"),
];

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
        for f in FALLBACK_FONTS {
            db.load_font_data(f.to_vec());
        }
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
        buffer.set_wrap(Wrap::None);
        buffer.set_size(style.max_width, None);
        let attrs = Attrs::new()
            .family(Family::Name(FONT_FAMILY))
            .weight(Weight(style.weight))
            .cache_key_flags(glyphon::cosmic_text::CacheKeyFlags::DISABLE_HINTING);
        let align = match style.align {
            TextAlign::Left => None,
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
        };
        let lines_vec = if wrap_on {
            break_lines(&mut self.font_system, text, style)
        } else {
            vec![text.to_string()]
        };
        let shown = lines_vec.join("\n");
        buffer.set_text(&shown, &attrs, Shaping::Advanced, align);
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

    pub fn wrap_lines(&mut self, text: &str, style: &TextStyle) -> Vec<String> {
        if style.max_width.is_none() {
            return vec![text.to_string()];
        }
        break_lines(&mut self.font_system, text, style)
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

fn break_lines(fs: &mut FontSystem, text: &str, style: &TextStyle) -> Vec<String> {
    let max_w = style.max_width.unwrap_or(f32::MAX);
    let limit = if style.max_lines == 0 {
        usize::MAX
    } else {
        style.max_lines
    };
    let mut out: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let words: Vec<&str> = para.split(' ').collect();
        let mut i = 0;
        while i < words.len() {
            let w = words[i];
            if w.is_empty() && line.is_empty() {
                i += 1;
                continue;
            }
            let candidate = if line.is_empty() {
                w.to_string()
            } else {
                format!("{line} {w}")
            };
            if line.is_empty() || natural_width(fs, &candidate, style) <= max_w {
                if line.is_empty() && natural_width(fs, w, style) > max_w {
                    let mut rest = w.to_string();
                    loop {
                        if natural_width(fs, &rest, style) <= max_w || out.len() + 1 >= limit {
                            break;
                        }
                        let (head, tail) = split_word(fs, &rest, style, max_w);
                        out.push(head);
                        rest = tail;
                    }
                    line = rest;
                } else {
                    line = candidate;
                }
                i += 1;
            } else {
                out.push(std::mem::take(&mut line));
            }
            if out.len() >= limit {
                break;
            }
        }
        if out.len() < limit && (!line.is_empty() || words.is_empty()) {
            out.push(line);
        }
        if out.len() >= limit {
            break;
        }
    }
    let consumed_all = {
        let joined: Vec<&str> = text.split_whitespace().collect();
        let shown: Vec<String> = out
            .iter()
            .flat_map(|l| l.split_whitespace().map(str::to_string))
            .collect();
        shown.len() >= joined.len()
    };
    if out.len() > limit {
        out.truncate(limit);
    }
    let last_too_wide = match out.last() {
        Some(l) => natural_width(fs, l, style) > max_w,
        None => false,
    };
    if (!consumed_all || last_too_wide)
        && let Some(last) = out.last_mut()
    {
        *last = ellipsize(fs, last, style, max_w);
    }
    for l in &mut out {
        *l = l.trim().to_string();
    }
    out
}

fn split_word(fs: &mut FontSystem, word: &str, style: &TextStyle, max_w: f32) -> (String, String) {
    let chars: Vec<char> = word.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        let head: String = chars[..n].iter().collect();
        if natural_width(fs, &head, style) <= max_w {
            break;
        }
        n -= 1;
    }
    (chars[..n].iter().collect(), chars[n..].iter().collect())
}

fn ellipsize(fs: &mut FontSystem, line: &str, style: &TextStyle, max_w: f32) -> String {
    let mut chars: Vec<char> = line.trim_end().chars().collect();
    loop {
        let s: String = chars.iter().collect::<String>().trim_end().to_string();
        let with = format!("{s}\u{2026}");
        if chars.is_empty() || natural_width(fs, &with, style) <= max_w {
            return with;
        }
        chars.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::geom::Color;

    fn style(width: f32, lines: usize) -> TextStyle {
        TextStyle::new(40.0, 700, Color::WHITE)
            .width(width)
            .lines(lines)
    }

    #[test]
    fn no_wrapped_line_starts_or_ends_with_whitespace() {
        let mut t = TextEngine::new(false);
        let title = "Episode 3: A Light Goes Out";
        for w in [200.0, 260.0, 320.0, 480.0] {
            let lines = t.wrap_lines(title, &style(w, 0));
            assert!(!lines.is_empty());
            for l in &lines {
                assert_eq!(l, l.trim(), "width {w}: {lines:?}");
            }
        }
        let wrapped = t.wrap_lines(title, &style(300.0, 0));
        assert!(wrapped.len() >= 2, "{wrapped:?}");
        assert_eq!(wrapped.join(" "), title);
    }

    #[test]
    fn description_wraps_without_leading_space() {
        let mut t = TextEngine::new(false);
        let s = TextStyle::new(30.0, 400, Color::WHITE).width(560.0);
        let lines = t.wrap_lines(
            "A conductor returns to her home town to save the failing orchestra that raised her.",
            &s,
        );
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|l| !l.starts_with(' ')), "{lines:?}");
    }

    #[test]
    fn lines_never_exceed_width() {
        let mut t = TextEngine::new(false);
        let s = style(300.0, 0);
        for l in t.wrap_lines("Episode 3: A Light Goes Out and then some more words", &s) {
            assert!(natural_width(&mut t.font_system, &l, &s) <= 300.5, "{l}");
        }
    }

    #[test]
    fn max_lines_ends_with_ellipsis_inside_width() {
        let mut t = TextEngine::new(false);
        let s = style(300.0, 2);
        let lines = t.wrap_lines(
            "The Long Way Round Through the Northern Provinces and Back Again",
            &s,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('\u{2026}'), "{lines:?}");
        assert!(natural_width(&mut t.font_system, &lines[1], &s) <= 300.5);
    }

    #[test]
    fn every_supported_script_shapes_to_real_glyphs() {
        let mut t = TextEngine::new(false);
        let s = TextStyle::new(40.0, 700, Color::WHITE);
        let samples = [
            ("japanese", "千と千尋の神隠し ひらがな カタカナ"),
            ("chinese", "让子弹飞 臥虎藏龍"),
            ("korean", "기생충 올드보이"),
            ("arabic", "الرجل الذي باع العالم"),
            ("hebrew", "ואלס עם באשיר"),
            ("thai", "ต้มยำกุ้ง"),
            ("devanagari", "दंगल और लगान"),
        ];
        for (name, text) in samples {
            let mut buffer = Buffer::new(&mut t.font_system, Metrics::new(40.0, 50.0));
            let attrs = Attrs::new()
                .family(Family::Name(FONT_FAMILY))
                .weight(Weight(s.weight));
            buffer.set_text(text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut t.font_system, false);
            let mut glyphs = 0;
            for run in buffer.layout_runs() {
                for g in run.glyphs {
                    glyphs += 1;
                    assert_ne!(
                        g.glyph_id,
                        0,
                        "{name}: .notdef glyph for {:?}",
                        &text[g.start..g.end]
                    );
                }
            }
            assert!(glyphs > 0, "{name}");
        }
    }

    #[test]
    fn latin_still_uses_inter() {
        let mut t = TextEngine::new(false);
        let mut buffer = Buffer::new(&mut t.font_system, Metrics::new(40.0, 50.0));
        let attrs = Attrs::new().family(Family::Name(FONT_FAMILY));
        buffer.set_text("Hello Привет Γειά", &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut t.font_system, false);
        let ids: std::collections::HashSet<_> = buffer
            .layout_runs()
            .flat_map(|r| r.glyphs.iter().map(|g| g.font_id))
            .collect();
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn short_text_is_one_line_without_ellipsis() {
        let mut t = TextEngine::new(false);
        let lines = t.wrap_lines("Salt and Signal", &style(600.0, 2));
        assert_eq!(lines, vec!["Salt and Signal".to_string()]);
    }

    #[test]
    fn inner_runs_of_spaces_are_kept_and_edges_trimmed() {
        let mut t = TextEngine::new(false);
        let lines = t.wrap_lines("2023   1 h 58 min   PG", &style(900.0, 0));
        assert_eq!(lines, vec!["2023   1 h 58 min   PG".to_string()]);
        let narrow = t.wrap_lines(
            "2023   1 h 58 min   PG   Drama   Thriller",
            &style(330.0, 0),
        );
        for l in &narrow {
            assert_eq!(l, l.trim(), "{narrow:?}");
        }
    }

    #[test]
    fn one_huge_word_is_broken_not_overflowed() {
        let mut t = TextEngine::new(false);
        let s = style(200.0, 0);
        let lines = t.wrap_lines("Supercalifragilisticexpialidocious", &s);
        assert!(lines.len() >= 2);
        for l in &lines {
            assert!(natural_width(&mut t.font_system, l, &s) <= 200.5, "{l}");
        }
    }
}
