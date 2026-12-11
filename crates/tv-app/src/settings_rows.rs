use glass_bench_core::settings::{Category, Hit, Row, SettingsModel};
use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::geom::Rect;

use crate::settings_registry::{self as registry, CategoryId, Context, Kind};
use crate::stage::Stage;
use crate::ui::{self, INK, paper};
use crate::view_settings::Pref;

pub const ROW_PITCH: f32 = 98.0;
pub const ROW_H: f32 = 86.0;

pub struct RowLook<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub focus: f32,
}

pub fn paint_row(st: &mut Stage, p: &mut Painter, panel: Rect, visible: Rect, look: &RowLook) -> Rect {
    let pill_w = (panel.w * 0.5).clamp(260.0, 480.0);
    ui::glass(p, panel, 30.0, 0.25);
    let value_x = panel.right() - 30.0 - pill_w;
    let label_w = (value_x - panel.x - 60.0).max(120.0);
    let label_style = TextStyle::new(28.0, 700, ui::txt(1.0)).width(label_w).lines(2);
    let lines = st.r.measure_text(look.label, &label_style).height;
    let text_top = panel.y + (ROW_H - lines) * 0.5;
    if text_top + lines > visible.y && text_top + lines <= visible.bottom() {
        p.text(panel.x + 36.0, text_top, look.label, label_style);
    }
    let (f, ring) = ui::hover_split(look.focus);
    let rect = Rect::new(value_x, panel.y + 7.0, pill_w, 72.0);
    p.push_scale_about(rect.x + pill_w * 0.5, rect.y + 36.0, 1.0 + 0.06 * f);
    if f > 0.02 {
        p.glow(rect, 40.0, 40.0, paper(0.3 * f));
    }
    p.fill(rect, 40.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
    let value_style = TextStyle::new(26.0, 700, ui::txt(0.92).mix(INK, f))
        .width(pill_w - 24.0)
        .align(TextAlign::Center)
        .lines(2);
    let vh = st.r.measure_text(look.value, &value_style).height;
    if rect.y + (rect.h + vh) * 0.5 > visible.y && rect.y + (rect.h + vh) * 0.5 <= visible.bottom() {
        p.text(rect.x + 12.0, rect.y + (rect.h - vh) * 0.5, look.value, value_style);
    }
    p.pop_transform();
    rect
}

pub fn row_top(row: usize) -> f32 {
    row as f32 * ROW_PITCH
}

pub fn category_slug(id: CategoryId) -> String {
    registry::category(id).slug.to_string()
}

pub fn pref_slug(pref: Pref) -> String {
    match pref {
        Pref::Audio(r) => format!("audio-{}", slug(&format!("{r:?}"))),
        Pref::Subtitle(r) => format!("subtitle-{}", slug(&format!("{r:?}"))),
        p => slug(&format!("{p:?}")),
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

pub fn path_of(pref: Pref) -> Option<String> {
    let cat = registry::category_of(pref)?;
    Some(format!("{}/{}", category_slug(cat), pref_slug(pref)))
}

pub fn pref_at(path: &str, ctx: &Context) -> Option<Pref> {
    let (cat, row) = path.split_once('/')?;
    registry::by_slug(cat)?;
    registry::visible_categories(ctx)
        .into_iter()
        .flat_map(|c| registry::visible_rows(c, ctx))
        .find(|p| pref_slug(*p) == row)
}

pub fn category_at(path: &str, ctx: &Context) -> Option<CategoryId> {
    if path.contains('/') {
        return None;
    }
    registry::by_slug(path).filter(|c| registry::visible_categories(ctx).contains(c))
}

pub fn model(ctx: &Context, label: &dyn Fn(Pref) -> (String, String)) -> SettingsModel {
    let cats = registry::visible_categories(ctx)
        .into_iter()
        .map(|id| {
            let c = registry::category(id);
            let rows = registry::visible_rows(id, ctx)
                .into_iter()
                .map(|pref| {
                    let (text, hint) = label(pref);
                    let kind = registry::kind_of(pref);
                    let slug = pref_slug(pref);
                    let row = match kind {
                        Some(Kind::Toggle) => Row::toggle(&slug, &text, false),
                        Some(Kind::Open) => Row::link(&slug, &text, Vec::new()),
                        _ => Row::action(&slug, &text),
                    };
                    row.detail(&format!("{} {}", c.title, hint))
                })
                .collect();
            Category::new(&category_slug(id), c.title, rows)
        })
        .collect();
    SettingsModel::new(cats)
}

pub fn search(ctx: &Context, label: &dyn Fn(Pref) -> (String, String), query: &str) -> Vec<(Pref, Hit)> {
    model(ctx, label)
        .search(query)
        .into_iter()
        .filter_map(|h| pref_at(&h.path, ctx).map(|p| (p, h)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(p: Pref) -> (String, String) {
        (format!("{p:?}"), String::new())
    }

    #[test]
    fn every_pref_has_a_path_that_leads_back_to_it() {
        let ctx = registry::everything_on();
        for p in Pref::all() {
            let path = path_of(p).unwrap();
            assert_eq!(pref_at(&path, &ctx), Some(p), "{path}");
        }
    }

    #[test]
    fn paths_are_unique_and_lower_case() {
        let mut seen = std::collections::HashSet::new();
        for p in Pref::all() {
            let path = path_of(p).unwrap();
            assert_eq!(path, path.to_lowercase());
            assert!(seen.insert(path.clone()), "{path} twice");
        }
    }

    #[test]
    fn a_hidden_row_has_no_target() {
        let ctx = Context::default();
        assert_eq!(pref_at("sources/tuner-scan", &ctx), None);
        assert_eq!(pref_at("picture/quality", &ctx), Some(Pref::Quality));
    }

    #[test]
    fn a_path_written_for_the_old_categories_still_lands_on_its_row() {
        let ctx = registry::everything_on();
        for (old, pref) in [
            ("video/hdr-output", Pref::HdrOutput),
            ("video/reduced-motion", Pref::ReducedMotion),
            ("playback/deinterlace", Pref::Deinterlace),
            ("audio/audio-output", Pref::Audio(crate::audio_control::Row::Output)),
            ("live-tv/tuner-scan", Pref::TunerScan),
            ("metadata/metadata", Pref::Metadata),
            ("remote/key-hints", Pref::KeyHints),
            ("remote/remote", Pref::Remote),
            ("updates/updates", Pref::Updates),
            ("system/logs", Pref::Logs),
        ] {
            assert_eq!(pref_at(old, &ctx), Some(pref), "{old}");
        }
        assert_eq!(category_at("video", &ctx), Some(CategoryId::Picture));
        assert_eq!(category_at("system", &ctx), Some(CategoryId::SystemUpdates));
        assert_eq!(pref_at("nowhere/quality", &ctx), None);
    }

    #[test]
    fn search_finds_rows_by_label_and_category() {
        let ctx = registry::everything_on();
        let label = |p: Pref| match p {
            Pref::HdrOutput => ("HDR output".to_string(), "Send HDR".to_string()),
            p => names(p),
        };
        let hits = search(&ctx, &label, "hdr");
        assert!(hits.iter().any(|(p, _)| *p == Pref::HdrOutput));
        let picture = search(&ctx, &label, "picture hdr");
        assert_eq!(picture.len(), 1);
        assert!(search(&ctx, &label, "zzzz").is_empty());
    }
}
