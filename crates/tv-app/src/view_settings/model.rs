use glass_bench_core::settings::{Category, Row, RowKind, Section, SettingsModel};
use glass_bench_render::Quality;
use glass_bench_widgets::settings::SettingsScreen;

use crate::app::Env;
use crate::audio_control::Row as AudioRow;
use crate::settings_registry::{self as registry, CategoryId, Kind};
use crate::settings_rows::{category_slug, pref_slug};
use crate::subtitle_prefs::{self, Row as SubRow};
use lumina_video_core::deinterlace::policy::{Mode, Quality as DeintQuality};
use tv_core::audio::settings::CHANNEL_CHOICES;

#[cfg(feature = "os")]
use super::standby_follows_tv;
use super::{
    Card, Pref, SettingsView, SourceState, idle_choices, idle_label, style_index, style_label,
};

pub const OPEN_WORD: &str = "Open";
pub const ADD_SOURCE: &str = "add-source";
pub const SOURCES_SECTION_TITLE: &str = "Your sources";

pub struct Built {
    pub model: SettingsModel,
    pub prefs: Vec<(String, Pref)>,
}

pub(super) fn empty_screen() -> SettingsScreen {
    let mut screen = SettingsScreen::new(SettingsModel::new(Vec::new()));
    screen.set_glyphs(|key| Some(crate::glyphs::glyph_for(key)));
    screen
}

pub fn quality_index(q: Option<Quality>) -> usize {
    match q {
        None => 0,
        Some(Quality::Low) => 1,
        Some(Quality::Medium) => 2,
        Some(Quality::High) => 3,
    }
}

pub fn quality_from_index(i: usize) -> Option<Quality> {
    match i {
        1 => Some(Quality::Low),
        2 => Some(Quality::Medium),
        3 => Some(Quality::High),
        _ => None,
    }
}

pub fn scale_index(s: Option<f32>) -> usize {
    match s {
        None => 0,
        Some(v) if v >= 1.0 => 1,
        Some(v) if v >= 0.75 => 2,
        Some(_) => 3,
    }
}

pub fn scale_from_index(i: usize) -> Option<f32> {
    match i {
        1 => Some(1.0),
        2 => Some(0.75),
        3 => Some(0.5),
        _ => None,
    }
}

pub fn mode_index(m: Mode) -> usize {
    match m {
        Mode::Off => 0,
        Mode::Auto => 1,
        Mode::Always => 2,
    }
}

pub fn mode_from_index(i: usize) -> Mode {
    match i {
        0 => Mode::Off,
        2 => Mode::Always,
        _ => Mode::Auto,
    }
}

pub fn deint_quality_index(q: DeintQuality) -> usize {
    match q {
        DeintQuality::Automatic => 0,
        DeintQuality::MotionAdaptive => 1,
        DeintQuality::Bob => 2,
    }
}

pub fn deint_quality_from_index(i: usize) -> DeintQuality {
    match i {
        1 => DeintQuality::MotionAdaptive,
        2 => DeintQuality::Bob,
        _ => DeintQuality::Automatic,
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn choice(slug: &str, label: &str, options: Vec<String>, selected: usize) -> Row {
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let chars: usize = options.iter().map(|o| o.chars().count()).sum();
    if chars > 22 {
        Row::picker(slug, label, &refs, selected)
    } else {
        Row::choice(slug, label, &refs, selected)
    }
}

fn picker(slug: &str, label: &str, options: Vec<String>, selected: usize) -> Row {
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    Row::picker(slug, label, &refs, selected)
}

pub fn quiet_options() -> Vec<String> {
    crate::live_prefs::QUIET_CHOICES
        .iter()
        .map(|c| match c {
            None => "Off".to_string(),
            Some((a, b)) => format!("{a:02}:00 to {b:02}:00"),
        })
        .collect()
}

pub fn source_row_id(id: &str) -> String {
    let clean: String = id.chars().map(|c| if c == '/' { '_' } else { c }).collect();
    format!("source-{clean}")
}

impl SettingsView {
    pub(super) fn build_model(&self, env: &Env) -> Built {
        let mut prefs = Vec::new();
        let mut cats = Vec::new();
        for id in registry::visible_categories(&self.ctx) {
            let c = registry::category(id);
            let cat_slug = category_slug(id);
            let mut sections = Vec::new();
            if id == CategoryId::Sources {
                sections.push(self.sources_section(env));
            }
            for (title, rows) in registry::visible_sections(id, &self.ctx) {
                let mut built = Vec::new();
                for pref in rows {
                    let kind = registry::kind_of(pref).unwrap_or(Kind::Action);
                    built.push(self.pref_row(pref, kind, env));
                    prefs.push((format!("{cat_slug}/{}", pref_slug(pref)), pref));
                }
                sections.push(Section::new(title, built));
            }
            let mut cat = if sections.iter().all(|s| s.title.is_empty()) {
                let rows = sections.into_iter().flat_map(|s| s.rows).collect();
                Category::new(&cat_slug, c.title, rows)
            } else {
                Category::sections(&cat_slug, c.title, sections)
            };
            let tint = crate::page_head::rgb(crate::glyphs::icon_color(c.icon));
            cat = cat
                .icon(c.icon)
                .tint(tint)
                .summary(&self.summary_of(id, env));
            cats.push(cat);
        }
        Built {
            model: SettingsModel::new(cats),
            prefs,
        }
    }

    fn sources_section(&self, env: &Env) -> Section {
        let mut rows = Vec::new();
        for card in self.build_cards(env) {
            rows.push(
                Row::info(&format!("{}-head", card.row), &card.name, &card.state)
                    .detail(&card.detail),
            );
            rows.push(Row::custom(&card.row, &card.name));
        }
        rows.push(
            Row::action(ADD_SOURCE, "Add source").detail("Add a server, a folder or a tuner"),
        );
        Section::new(SOURCES_SECTION_TITLE, rows)
    }

    pub(super) fn build_cards(&self, env: &Env) -> Vec<Card> {
        self.provider_ids
            .iter()
            .map(|id| self.card_of(id, env))
            .collect()
    }

    fn card_of(&self, id: &str, env: &Env) -> Card {
        let entry = env
            .data
            .registry
            .configured()
            .iter()
            .find(|e| e.id == id)
            .cloned();
        let name = entry
            .as_ref()
            .and_then(|e| e.name.clone())
            .unwrap_or_else(|| id.to_string());
        let kind = entry.as_ref().map(|e| e.kind.clone()).unwrap_or_default();
        let spec = env.data.registry.config_spec(&kind);
        let type_title = spec.map(|s| s.title).unwrap_or(kind.as_str());
        let state = self
            .states
            .get(id)
            .copied()
            .unwrap_or(SourceState::Checking);
        let reason = self.reason_of(id, env);
        let mut detail = format!(
            "{type_title}, {}",
            reason.as_deref().unwrap_or(state.label())
        );
        if let Some(u) = entry.as_ref().and_then(|e| e.options.get("user").cloned()) {
            detail.push_str(&format!(", signed in as {u}"));
        }
        Card {
            row: source_row_id(id),
            id: id.to_string(),
            name,
            state: state.label().to_string(),
            detail,
            enabled: entry.as_ref().map(|e| e.enabled).unwrap_or(true),
            confirming: self.confirm_remove.as_deref() == Some(id),
        }
    }

    fn pref_row(&self, pref: Pref, kind: Kind, env: &Env) -> Row {
        let slug = pref_slug(pref);
        let (label, value, hint) = self.data(pref, env);
        let row = match pref {
            Pref::ReducedMotion => Row::toggle(&slug, &label, env.settings.reduced),
            Pref::HighContrast => Row::toggle(&slug, &label, env.settings.high_contrast),
            Pref::KeyHints => Row::toggle(&slug, &label, env.settings.key_hints),
            Pref::DebugOverlay => Row::toggle(&slug, &label, env.settings.debug_overlay),
            Pref::GuideBackground => Row::toggle(&slug, &label, env.settings.live.guide_background),
            Pref::GuideIdle => Row::toggle(&slug, &label, env.settings.live.only_idle),
            Pref::Audio(AudioRow::Mute) => Row::toggle(&slug, &label, env.audio.settings.mute),
            Pref::Subtitle(SubRow::Plate) => {
                Row::toggle(&slug, &label, env.settings.subtitles.plate)
            }
            #[cfg(feature = "os")]
            Pref::StandbyFollowsTv => Row::toggle(&slug, &label, standby_follows_tv()),
            #[cfg(feature = "os")]
            Pref::Ssh => Row::toggle(&slug, &label, self.ssh.as_ref().is_some_and(|s| s.state.on)),
            #[cfg(feature = "os")]
            Pref::OsSecurity => Row::toggle(&slug, &label, env.os_updates.security_auto()),
            Pref::Quality => choice(
                &slug,
                &label,
                strings(&["Auto", "Low", "Medium", "High"]),
                quality_index(env.settings.quality),
            ),
            Pref::RenderScale => choice(
                &slug,
                &label,
                strings(&["Auto", "100%", "75%", "50%"]),
                scale_index(env.settings.render_scale),
            ),
            Pref::Style => choice(
                &slug,
                &label,
                crate::theme::STYLES
                    .iter()
                    .map(|s| style_label(s))
                    .collect(),
                style_index(&env.settings.style),
            ),
            Pref::Screensaver => choice(
                &slug,
                &label,
                (0..idle_choices().len())
                    .map(|i| match i {
                        0 => "Never".to_string(),
                        _ => idle_label(i).replace("After ", ""),
                    })
                    .collect(),
                env.settings.screensaver.min(idle_choices().len() - 1),
            ),
            #[cfg(feature = "os")]
            Pref::RefreshMatch => choice(
                &slug,
                &label,
                tv_core::refresh::Match::ALL
                    .iter()
                    .map(|m| m.label().to_string())
                    .collect(),
                env.settings.refresh_match.index(),
            ),
            Pref::Deinterlace => choice(
                &slug,
                &label,
                strings(&["Off", "Auto", "Always"]),
                mode_index(env.settings.deinterlace.mode),
            ),
            Pref::DeinterlaceQuality => choice(
                &slug,
                &label,
                strings(&["Automatic", "Motion adaptive", "Bob"]),
                deint_quality_index(env.settings.deinterlace.quality),
            ),
            Pref::GuideQuiet => choice(
                &slug,
                &label,
                quiet_options(),
                env.settings
                    .live
                    .quiet
                    .min(crate::live_prefs::QUIET_CHOICES.len() - 1),
            ),
            Pref::Audio(AudioRow::Output) => picker(
                &slug,
                &label,
                env.audio.output_choice_labels(),
                env.audio.output_choice_index(),
            ),
            Pref::Audio(AudioRow::Preference) => choice(
                &slug,
                &label,
                lumina_video_core::audio_policy::OutputPreference::ALL
                    .iter()
                    .map(|p| p.label().to_string())
                    .collect(),
                env.audio.preference.index(),
            ),
            Pref::Audio(AudioRow::Language) => picker(
                &slug,
                &label,
                crate::audio_control::language_choices()
                    .iter()
                    .map(|(_, name)| name.to_string())
                    .collect(),
                env.audio.language_index(),
            ),
            Pref::Audio(AudioRow::Channels) => choice(
                &slug,
                &label,
                CHANNEL_CHOICES
                    .iter()
                    .map(|c| c.label().to_string())
                    .collect(),
                CHANNEL_CHOICES
                    .iter()
                    .position(|c| *c == env.audio.settings.channels)
                    .unwrap_or(0),
            ),
            Pref::Subtitle(SubRow::Size) => choice(
                &slug,
                &label,
                subtitle_prefs::SIZES
                    .iter()
                    .map(|s| format!("{}", *s as u32))
                    .collect(),
                env.settings
                    .subtitles
                    .size_index
                    .min(subtitle_prefs::SIZES.len() - 1),
            ),
            Pref::Subtitle(SubRow::Opacity) => choice(
                &slug,
                &label,
                (0..subtitle_prefs::OPACITIES.len())
                    .map(subtitle_prefs::opacity_label)
                    .collect(),
                env.settings
                    .subtitles
                    .opacity_index
                    .min(subtitle_prefs::OPACITIES.len() - 1),
            ),
            Pref::Subtitle(SubRow::Position) => choice(
                &slug,
                &label,
                (0..subtitle_prefs::POSITIONS.len())
                    .map(|i| subtitle_prefs::position_label(i).to_string())
                    .collect(),
                env.settings
                    .subtitles
                    .position_index
                    .min(subtitle_prefs::POSITIONS.len() - 1),
            ),
            Pref::Overscan => {
                Row::number(&slug, &label, env.settings.overscan as f32, 0.0, 5.0, 1.0).unit("%")
            }
            Pref::Audio(AudioRow::Volume) => Row::number(
                &slug,
                &label,
                env.audio.settings.volume as f32,
                0.0,
                100.0,
                tv_core::audio::settings::VOLUME_STEP as f32,
            )
            .unit("%"),
            Pref::Audio(AudioRow::Delay) => {
                let limit = tv_core::audio::settings::DELAY_LIMIT_MS as f32;
                Row::number(
                    &slug,
                    &label,
                    env.audio.settings.delay_ms as f32,
                    -limit,
                    limit,
                    tv_core::audio::settings::DELAY_STEP_MS as f32,
                )
                .unit("ms")
            }
            Pref::Subtitle(SubRow::Delay) => Row::number(
                &slug,
                &label,
                env.settings.subtitles.delay_tenths as f32 / 10.0,
                -10.0,
                10.0,
                0.1,
            )
            .unit("s"),
            _ => match kind {
                Kind::Open => {
                    let r = Row::link(&slug, &label, Vec::new());
                    if value == OPEN_WORD {
                        r
                    } else {
                        r.value(&value)
                    }
                }
                Kind::Info => Row::info(&slug, &label, &value),
                _ => Row::action(&slug, &label).value(&value),
            },
        };
        let row = row.detail(&hint);
        match &row.kind {
            RowKind::Choice { options, selected }
                if options.get(*selected).map(String::as_str) != Some(value.as_str()) =>
            {
                let detail = format!("{value}. {hint}");
                row.detail(&detail)
            }
            _ => row,
        }
    }

    pub(super) fn pref_for(&self, path: &str) -> Option<Pref> {
        self.prefs.iter().find(|(p, _)| p == path).map(|(_, p)| *p)
    }

    pub(super) fn path_for(&self, pref: Pref) -> Option<&str> {
        self.prefs
            .iter()
            .find(|(_, p)| *p == pref)
            .map(|(path, _)| path.as_str())
    }

    pub(super) fn sync_values(&mut self, env: &Env) {
        let fresh = self.build_model(env);
        let paths: Vec<String> = fresh.prefs.iter().map(|(p, _)| p.clone()).collect();
        for path in paths {
            let Some(new) = fresh.model.row(&path) else {
                continue;
            };
            let Some(old) = self.screen.model.row(&path) else {
                continue;
            };
            if new.kind != old.kind || new.value != old.value || new.detail != old.detail {
                self.replace_row(&path, new.clone());
            }
        }
        for cat in fresh.model.categories() {
            let current = self
                .screen
                .model
                .category(&cat.id)
                .and_then(|c| c.summary.clone());
            if current != cat.summary
                && let Some(s) = &cat.summary
            {
                self.screen
                    .model
                    .set(&cat.id, glass_bench_core::settings::Value::Text(s.clone()));
            }
        }
    }

    fn replace_row(&mut self, path: &str, new: Row) {
        let mut cats = self.screen.model.categories().to_vec();
        let mut parts = path.split('/');
        let (Some(cat), Some(row)) = (parts.next(), parts.next()) else {
            return;
        };
        if let Some(c) = cats.iter_mut().find(|c| c.id == cat)
            && let Some(slot) = c.rows.iter_mut().find(|r| r.id == row)
        {
            *slot = new;
        }
        self.screen.model = SettingsModel::new(cats);
    }
}
