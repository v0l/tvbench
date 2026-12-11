use crate::audio_control::Row as AudioRow;
use crate::subtitle_prefs::Row as SubtitleRow;
use crate::view_settings::Pref;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CategoryId {
    Sources,
    Video,
    Audio,
    Subtitles,
    Playback,
    LiveTv,
    Network,
    Metadata,
    Remote,
    Updates,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toggle,
    Choice,
    Action,
    Open,
    Info,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    pub remote: bool,
    pub tuner: bool,
    pub os_updates: bool,
    pub reboot_required: bool,
    pub display_link: bool,
}

pub struct Row {
    pub id: Pref,
    pub kind: Kind,
    pub visible_if: fn(&Context) -> bool,
}

pub struct Category {
    pub id: CategoryId,
    pub title: &'static str,
    pub icon: &'static str,
    pub help: &'static str,
    pub rows: &'static [Row],
}

fn always(_: &Context) -> bool {
    true
}
fn remote(c: &Context) -> bool {
    c.remote
}
fn tuner(c: &Context) -> bool {
    c.tuner
}
#[cfg(feature = "os")]
fn os_updates(c: &Context) -> bool {
    c.os_updates
}
#[cfg(feature = "os")]
fn reboot(c: &Context) -> bool {
    c.os_updates && c.reboot_required
}
#[cfg(feature = "os")]
fn display_link(c: &Context) -> bool {
    c.display_link
}

const fn row(id: Pref, kind: Kind) -> Row {
    Row {
        id,
        kind,
        visible_if: always,
    }
}

const fn row_if(id: Pref, kind: Kind, visible_if: fn(&Context) -> bool) -> Row {
    Row {
        id,
        kind,
        visible_if,
    }
}

pub static REGISTRY: [Category; 11] = [
    Category {
        id: CategoryId::Sources,
        title: "Sources",
        icon: "folder",
        help: "Servers, folders and tuners this box plays from",
        rows: &[],
    },
    Category {
        id: CategoryId::Video,
        title: "Video and display",
        icon: "video",
        help: "Picture quality, motion, contrast, safe area and HDR",
        rows: &[
            row(Pref::Quality, Kind::Choice),
            row(Pref::RenderScale, Kind::Choice),
            row(Pref::ReducedMotion, Kind::Toggle),
            row(Pref::HighContrast, Kind::Toggle),
            row(Pref::Overscan, Kind::Choice),
            row(Pref::HdrOutput, Kind::Toggle),
            #[cfg(feature = "os")]
            row_if(Pref::Display, Kind::Info, display_link),
            row(Pref::Screensaver, Kind::Choice),
        ],
    },
    Category {
        id: CategoryId::Audio,
        title: "Audio",
        icon: "audio",
        help: "Where the sound goes, speakers, volume and delay",
        rows: &[
            row(Pref::Audio(AudioRow::Output), Kind::Choice),
            row(Pref::Audio(AudioRow::TestSound), Kind::Action),
            row(Pref::Audio(AudioRow::Channels), Kind::Choice),
            row(Pref::Audio(AudioRow::Volume), Kind::Choice),
            row(Pref::Audio(AudioRow::Mute), Kind::Toggle),
            row(Pref::Audio(AudioRow::Delay), Kind::Choice),
            row(Pref::Audio(AudioRow::Receiver), Kind::Info),
            row(Pref::Audio(AudioRow::Passthrough), Kind::Info),
        ],
    },
    Category {
        id: CategoryId::Subtitles,
        title: "Subtitles",
        icon: "subtitles",
        help: "How subtitles look and when they show",
        rows: &[
            row(Pref::Subtitle(SubtitleRow::Size), Kind::Choice),
            row(Pref::Subtitle(SubtitleRow::Plate), Kind::Choice),
            row(Pref::Subtitle(SubtitleRow::Opacity), Kind::Choice),
            row(Pref::Subtitle(SubtitleRow::Position), Kind::Choice),
            row(Pref::Subtitle(SubtitleRow::Delay), Kind::Choice),
        ],
    },
    Category {
        id: CategoryId::Playback,
        title: "Playback",
        icon: "video",
        help: "How video is prepared before it is shown",
        rows: &[
            row(Pref::Deinterlace, Kind::Choice),
            row(Pref::DeinterlaceQuality, Kind::Choice),
        ],
    },
    Category {
        id: CategoryId::LiveTv,
        title: "Live TV",
        icon: "live",
        help: "Channels, tuner status and scanning for channels",
        rows: &[
            row_if(Pref::LiveTv, Kind::Open, tuner),
            row_if(Pref::TunerStatus, Kind::Open, tuner),
            row_if(Pref::TunerScan, Kind::Open, tuner),
            row_if(Pref::GuideBackground, Kind::Toggle, tuner),
            row_if(Pref::GuideQuiet, Kind::Choice, tuner),
            row_if(Pref::GuideIdle, Kind::Toggle, tuner),
        ],
    },
    Category {
        id: CategoryId::Network,
        title: "Network",
        icon: "network",
        help: "Connection status, Wi-Fi and address",
        rows: &[
            #[cfg(feature = "os")]
            row(Pref::Network, Kind::Open),
        ],
    },
    Category {
        id: CategoryId::Metadata,
        title: "Metadata",
        icon: "folder",
        help: "Posters, plots and cast from TMDB or TheTVDB for sources that have none",
        rows: &[row(Pref::Metadata, Kind::Open)],
    },
    Category {
        id: CategoryId::Remote,
        title: "Remote and CEC",
        icon: "remote",
        help: "Phone remote, TV remote control and on screen key hints",
        rows: &[
            row_if(Pref::Remote, Kind::Action, remote),
            #[cfg(feature = "os")]
            row(Pref::CecWake, Kind::Action),
            #[cfg(feature = "os")]
            row(Pref::CecActive, Kind::Action),
            row(Pref::KeyHints, Kind::Toggle),
        ],
    },
    Category {
        id: CategoryId::Updates,
        title: "Updates",
        icon: "updates",
        help: "Check for and install app and system updates",
        rows: &[
            row(Pref::Updates, Kind::Action),
            #[cfg(feature = "os")]
            row_if(Pref::OsCheck, Kind::Action, os_updates),
            #[cfg(feature = "os")]
            row_if(Pref::OsInstall, Kind::Action, os_updates),
            #[cfg(feature = "os")]
            row_if(Pref::OsRestart, Kind::Action, reboot),
            #[cfg(feature = "os")]
            row_if(Pref::OsSecurity, Kind::Toggle, os_updates),
            #[cfg(feature = "os")]
            row_if(Pref::OsResult, Kind::Info, os_updates),
        ],
    },
    Category {
        id: CategoryId::System,
        title: "System",
        icon: "system",
        help: "Version, uptime, diagnostics, logs and the benchmark",
        rows: &[
            row(Pref::System, Kind::Info),
            row(Pref::Benchmark, Kind::Info),
            row(Pref::Logs, Kind::Action),
            row(Pref::ClearCache, Kind::Action),
        ],
    },
];

pub fn category(id: CategoryId) -> &'static Category {
    REGISTRY
        .iter()
        .find(|c| c.id == id)
        .expect("every id is in the registry")
}

pub fn category_of(pref: Pref) -> Option<CategoryId> {
    REGISTRY
        .iter()
        .find(|c| c.rows.iter().any(|r| r.id == pref))
        .map(|c| c.id)
}

pub fn visible_rows(id: CategoryId, ctx: &Context) -> Vec<Pref> {
    category(id)
        .rows
        .iter()
        .filter(|r| (r.visible_if)(ctx))
        .map(|r| r.id)
        .collect()
}

pub fn visible_categories(ctx: &Context) -> Vec<CategoryId> {
    REGISTRY
        .iter()
        .filter(|c| c.id == CategoryId::Sources || !visible_rows(c.id, ctx).is_empty())
        .map(|c| c.id)
        .collect()
}

pub fn everything_on() -> Context {
    Context {
        remote: true,
        tuner: true,
        os_updates: true,
        reboot_required: true,
        display_link: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pref_is_in_exactly_one_category() {
        for p in Pref::all() {
            let homes: Vec<_> = REGISTRY
                .iter()
                .filter(|c| c.rows.iter().any(|r| r.id == p))
                .collect();
            assert_eq!(homes.len(), 1, "{p:?} is in {} categories", homes.len());
        }
    }

    #[test]
    fn every_registry_row_is_a_known_pref_and_none_repeats() {
        let all = Pref::all();
        let mut seen = Vec::new();
        for c in &REGISTRY {
            for r in c.rows {
                assert!(all.contains(&r.id), "{:?} is not in Pref::all", r.id);
                assert!(!seen.contains(&r.id), "{:?} repeats", r.id);
                seen.push(r.id);
            }
        }
        assert_eq!(seen.len(), all.len());
    }

    fn expected(p: Pref) -> CategoryId {
        match p {
            Pref::Quality
            | Pref::RenderScale
            | Pref::ReducedMotion
            | Pref::HighContrast
            | Pref::Screensaver
            | Pref::Overscan
            | Pref::HdrOutput => CategoryId::Video,
            #[cfg(feature = "os")]
            Pref::Display => CategoryId::Video,
            Pref::Subtitle(_) => CategoryId::Subtitles,
            Pref::Deinterlace | Pref::DeinterlaceQuality => CategoryId::Playback,
            Pref::Audio(_) => CategoryId::Audio,
            Pref::KeyHints | Pref::Remote => CategoryId::Remote,
            #[cfg(feature = "os")]
            Pref::CecWake | Pref::CecActive => CategoryId::Remote,
            Pref::Updates => CategoryId::Updates,
            #[cfg(feature = "os")]
            Pref::OsCheck
            | Pref::OsInstall
            | Pref::OsRestart
            | Pref::OsSecurity
            | Pref::OsResult => CategoryId::Updates,
            #[cfg(feature = "os")]
            Pref::Network => CategoryId::Network,
            Pref::Metadata => CategoryId::Metadata,
            Pref::LiveTv
            | Pref::TunerStatus
            | Pref::TunerScan
            | Pref::GuideBackground
            | Pref::GuideQuiet
            | Pref::GuideIdle => CategoryId::LiveTv,
            Pref::System | Pref::Benchmark | Pref::Logs | Pref::ClearCache => CategoryId::System,
        }
    }

    #[test]
    fn every_pref_sits_in_the_category_a_person_would_look_in() {
        for p in Pref::all() {
            assert_eq!(category_of(p), Some(expected(p)), "{p:?}");
        }
    }

    #[test]
    fn rows_appear_only_when_their_condition_holds() {
        let none = Context::default();
        assert!(visible_rows(CategoryId::LiveTv, &none).is_empty());
        assert!(!visible_categories(&none).contains(&CategoryId::LiveTv));
        assert!(!visible_rows(CategoryId::Remote, &none).contains(&Pref::Remote));
        let all = everything_on();
        assert_eq!(visible_rows(CategoryId::LiveTv, &all).len(), 6);
        assert_eq!(
            visible_categories(&all).len(),
            REGISTRY.len() - usize::from(cfg!(not(feature = "os")))
        );
    }

    #[cfg(feature = "os")]
    #[test]
    fn os_rows_follow_the_update_state() {
        let none = Context::default();
        assert!(!visible_rows(CategoryId::Updates, &none).contains(&Pref::OsCheck));
        assert!(!visible_rows(CategoryId::Video, &none).contains(&Pref::Display));
        let all = everything_on();
        assert!(visible_rows(CategoryId::Updates, &all).contains(&Pref::OsRestart));
        let no_reboot = Context {
            reboot_required: false,
            ..all
        };
        assert!(!visible_rows(CategoryId::Updates, &no_reboot).contains(&Pref::OsRestart));
    }

    #[cfg(not(feature = "os"))]
    #[test]
    fn without_the_os_feature_no_os_row_or_empty_category_is_listed() {
        let all = everything_on();
        let cats = visible_categories(&all);
        assert!(!cats.contains(&CategoryId::Network));
        assert_eq!(visible_rows(CategoryId::Updates, &all), vec![Pref::Updates]);
        assert_eq!(
            visible_rows(CategoryId::Remote, &all),
            vec![Pref::Remote, Pref::KeyHints]
        );
        for c in cats {
            assert!(c == CategoryId::Sources || !visible_rows(c, &all).is_empty());
        }
    }

    #[test]
    fn every_category_has_a_title_icon_and_help() {
        for c in &REGISTRY {
            assert!(!c.title.is_empty() && !c.icon.is_empty() && !c.help.is_empty());
        }
    }
}
