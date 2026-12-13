use glass_bench_core::settings::{Category, Hit, Row, SettingsModel};

use crate::settings_registry::{self as registry, CategoryId, Context, Kind};
use crate::view_settings::Pref;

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
        assert!(picture.iter().any(|(p, _)| *p == Pref::HdrOutput));
        assert!(picture.iter().all(|(p, _)| matches!(p, Pref::HdrOutput | Pref::HdrTurnOn)));
        assert!(search(&ctx, &label, "zzzz").is_empty());
    }
}
