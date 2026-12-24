use crate::audio_control::Row as AudioRow;
use crate::subtitle_prefs::Row as SubtitleRow;
use crate::view_settings::Pref;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CategoryId {
    Sources,
    Picture,
    Sound,
    Subtitles,
    Accessibility,
    RemoteNetwork,
    SystemUpdates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toggle,
    Choice,
    Picker,
    Number,
    Open,
    Action,
    Info,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Toggle => "Toggle",
            Kind::Choice => "Choice",
            Kind::Picker => "Picker",
            Kind::Number => "Number",
            Kind::Open => "Open",
            Kind::Action => "Action",
            Kind::Info => "Info",
        }
    }

    pub fn focusable(self) -> bool {
        self != Kind::Info
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    pub remote: bool,
    pub tuner: bool,
    pub os_updates: bool,
    pub reboot_required: bool,
    pub display_link: bool,
    pub ssh: bool,
}

pub struct Row {
    pub id: Pref,
    pub kind: Kind,
    pub visible_if: fn(&Context) -> bool,
}

pub struct Section {
    pub title: &'static str,
    pub rows: &'static [Row],
}

pub struct Category {
    pub id: CategoryId,
    pub slug: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub help: &'static str,
    pub hub: bool,
    pub sections: &'static [Section],
}

impl Category {
    pub fn rows(&self) -> impl Iterator<Item = &'static Row> + use<> {
        let sections: &'static [Section] = self.sections;
        sections.iter().flat_map(|s| s.rows.iter())
    }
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

#[cfg(feature = "os")]
fn ssh(c: &Context) -> bool {
    c.ssh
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

const fn section(title: &'static str, rows: &'static [Row]) -> Section {
    Section { title, rows }
}

pub static REGISTRY: [Category; 7] = [
    Category {
        id: CategoryId::Sources,
        slug: "sources",
        title: "Sources",
        icon: "folder",
        help: "Servers, folders and tuners, live TV, the programme guide and posters",
        hub: true,
        sections: &[
            section(
                "Live TV",
                &[
                    row_if(Pref::LiveTv, Kind::Open, tuner),
                    row_if(Pref::TunerStatus, Kind::Open, tuner),
                    row_if(Pref::TunerScan, Kind::Open, tuner),
                ],
            ),
            section(
                "Programme guide",
                &[
                    row_if(Pref::GuideBackground, Kind::Toggle, tuner),
                    row_if(Pref::GuideQuiet, Kind::Choice, tuner),
                    row_if(Pref::GuideIdle, Kind::Toggle, tuner),
                ],
            ),
            section("Posters and details", &[row(Pref::Metadata, Kind::Open)]),
            #[cfg(feature = "share")]
            section("Other devices", &[row(Pref::ShareSources, Kind::Open)]),
        ],
    },
    Category {
        id: CategoryId::Picture,
        slug: "picture",
        title: "Picture",
        icon: "video",
        help: "Rendering quality, how video is prepared, HDR and how the picture fits the TV",
        hub: false,
        sections: &[
            section(
                "Rendering",
                &[
                    row(Pref::Quality, Kind::Choice),
                    row(Pref::RenderScale, Kind::Choice),
                ],
            ),
            section(
                "Video",
                &[
                    row(Pref::Deinterlace, Kind::Choice),
                    row(Pref::DeinterlaceQuality, Kind::Choice),
                    #[cfg(feature = "os")]
                    row(Pref::RefreshMatch, Kind::Choice),
                    #[cfg(feature = "os")]
                    row_if(Pref::Display, Kind::Info, display_link),
                ],
            ),
            section(
                "Screen",
                &[
                    row(Pref::Overscan, Kind::Number),
                    row(Pref::Screensaver, Kind::Choice),
                    row(Pref::Style, Kind::Choice),
                ],
            ),
        ],
    },
    Category {
        id: CategoryId::Sound,
        slug: "sound",
        title: "Sound",
        icon: "audio",
        help: "Where the sound goes, speakers, volume and delay",
        hub: false,
        sections: &[
            section(
                "Output",
                &[
                    row(Pref::Audio(AudioRow::Output), Kind::Picker),
                    row(Pref::Audio(AudioRow::Channels), Kind::Choice),
                    row(Pref::Audio(AudioRow::TestSound), Kind::Action),
                ],
            ),
            section(
                "Level",
                &[
                    row(Pref::Audio(AudioRow::Volume), Kind::Number),
                    row(Pref::Audio(AudioRow::Mute), Kind::Toggle),
                    row(Pref::Audio(AudioRow::Delay), Kind::Number),
                    row(Pref::Audio(AudioRow::Preference), Kind::Picker),
                    row(Pref::Audio(AudioRow::Language), Kind::Picker),
                ],
            ),
            section(
                "Receiver",
                &[
                    row(Pref::Audio(AudioRow::Receiver), Kind::Info),
                    row(Pref::Audio(AudioRow::Passthrough), Kind::Info),
                ],
            ),
        ],
    },
    Category {
        id: CategoryId::Subtitles,
        slug: "subtitles",
        title: "Subtitles",
        icon: "subtitles",
        help: "How subtitles look and when they show",
        hub: false,
        sections: &[
            section(
                "Text",
                &[
                    row(Pref::Subtitle(SubtitleRow::Size), Kind::Choice),
                    row(Pref::Subtitle(SubtitleRow::Plate), Kind::Toggle),
                    row(Pref::Subtitle(SubtitleRow::Opacity), Kind::Choice),
                ],
            ),
            section(
                "Placement and timing",
                &[
                    row(Pref::Subtitle(SubtitleRow::Position), Kind::Choice),
                    row(Pref::Subtitle(SubtitleRow::Delay), Kind::Number),
                ],
            ),
        ],
    },
    Category {
        id: CategoryId::Accessibility,
        slug: "accessibility",
        title: "Accessibility",
        icon: "accessibility",
        help: "Motion, contrast and the key hints at the bottom of the screen",
        hub: false,
        sections: &[section(
            "",
            &[
                row(Pref::ReducedMotion, Kind::Toggle),
                row(Pref::HighContrast, Kind::Toggle),
                row(Pref::KeyHints, Kind::Toggle),
            ],
        )],
    },
    Category {
        id: CategoryId::RemoteNetwork,
        slug: "remote-and-network",
        title: "Remote and network",
        icon: "remote",
        help: "Phone remote, TV control over HDMI, Wi-Fi and address",
        hub: false,
        sections: &[
            section("Remote", &[row_if(Pref::Remote, Kind::Open, remote)]),
            section(
                "TV control",
                &[
                    #[cfg(feature = "os")]
                    row(Pref::CecWake, Kind::Action),
                    #[cfg(feature = "os")]
                    row(Pref::CecActive, Kind::Action),
                ],
            ),
            section(
                "Network",
                &[
                    #[cfg(feature = "os")]
                    row(Pref::Network, Kind::Open),
                ],
            ),
        ],
    },
    Category {
        id: CategoryId::SystemUpdates,
        slug: "system-and-updates",
        title: "System and updates",
        icon: "system",
        help: "App and system updates, version, benchmark, logs and the cache",
        hub: false,
        sections: &[
            section(
                "Updates",
                &[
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
            ),
            section(
                "About",
                &[
                    row(Pref::Version, Kind::Info),
                    row(Pref::Donate, Kind::Open),
                    row(Pref::SourceCode, Kind::Open),
                    row(Pref::Licences, Kind::Open),
                    row(Pref::System, Kind::Info),
                    #[cfg(feature = "os")]
                    row(Pref::Power, Kind::Info),
                    row(Pref::Benchmark, Kind::Info),
                ],
            ),
            #[cfg(feature = "os")]
            section(
                "Power",
                &[
                    row(Pref::PowerMenu, Kind::Open),
                    row(Pref::StandbyFollowsTv, Kind::Toggle),
                ],
            ),
            #[cfg(feature = "os")]
            section(
                "Remote access",
                &[
                    row_if(Pref::Ssh, Kind::Toggle, ssh),
                    row_if(Pref::SshDetails, Kind::Open, ssh),
                ],
            ),
            section(
                "Diagnostics",
                &[
                    row(Pref::Logs, Kind::Open),
                    row(Pref::ClearCache, Kind::Action),
                ],
            ),
            section("Developer", &[row(Pref::DebugOverlay, Kind::Toggle)]),
        ],
    },
];

pub const LEGACY_SLUGS: [(&str, CategoryId); 9] = [
    ("video", CategoryId::Picture),
    ("playback", CategoryId::Picture),
    ("audio", CategoryId::Sound),
    ("live-tv", CategoryId::Sources),
    ("metadata", CategoryId::Sources),
    ("network", CategoryId::RemoteNetwork),
    ("remote", CategoryId::RemoteNetwork),
    ("updates", CategoryId::SystemUpdates),
    ("system", CategoryId::SystemUpdates),
];

pub fn category(id: CategoryId) -> &'static Category {
    REGISTRY
        .iter()
        .find(|c| c.id == id)
        .expect("every id is in the registry")
}

pub fn by_slug(slug: &str) -> Option<CategoryId> {
    REGISTRY
        .iter()
        .find(|c| c.slug == slug)
        .map(|c| c.id)
        .or_else(|| {
            LEGACY_SLUGS
                .iter()
                .find(|(s, _)| *s == slug)
                .map(|(_, id)| *id)
        })
}

fn row_of(pref: Pref) -> Option<(&'static Category, &'static Section, &'static Row)> {
    REGISTRY.iter().find_map(|c| {
        c.sections
            .iter()
            .find_map(|s| s.rows.iter().find(|r| r.id == pref).map(|r| (c, s, r)))
    })
}

pub fn category_of(pref: Pref) -> Option<CategoryId> {
    row_of(pref).map(|(c, _, _)| c.id)
}

pub fn section_of(pref: Pref) -> Option<&'static str> {
    row_of(pref).map(|(_, s, _)| s.title)
}

pub fn kind_of(pref: Pref) -> Option<Kind> {
    row_of(pref).map(|(_, _, r)| r.kind)
}

pub fn visible_rows(id: CategoryId, ctx: &Context) -> Vec<Pref> {
    category(id)
        .rows()
        .filter(|r| (r.visible_if)(ctx))
        .map(|r| r.id)
        .collect()
}

pub fn visible_sections(id: CategoryId, ctx: &Context) -> Vec<(&'static str, Vec<Pref>)> {
    category(id)
        .sections
        .iter()
        .map(|s| {
            let rows = s
                .rows
                .iter()
                .filter(|r| (r.visible_if)(ctx))
                .map(|r| r.id)
                .collect::<Vec<_>>();
            (s.title, rows)
        })
        .filter(|(_, rows)| !rows.is_empty())
        .collect()
}

pub fn visible_categories(ctx: &Context) -> Vec<CategoryId> {
    REGISTRY
        .iter()
        .filter(|c| c.hub || !visible_rows(c.id, ctx).is_empty())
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
        ssh: true,
    }
}

#[cfg(test)]
#[path = "settings_registry_tests.rs"]
mod tests;
