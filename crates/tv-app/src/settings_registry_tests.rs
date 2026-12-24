use super::*;

#[test]
fn every_pref_is_in_exactly_one_category_and_one_section() {
    for p in Pref::all() {
        let homes: Vec<(&str, &str)> = REGISTRY
            .iter()
            .flat_map(|c| c.sections.iter().map(move |s| (c.title, s)))
            .filter(|(_, s)| s.rows.iter().any(|r| r.id == p))
            .map(|(c, s)| (c, s.title))
            .collect();
        assert_eq!(homes.len(), 1, "{p:?} is in {homes:?}");
    }
}

#[test]
fn every_registry_row_is_a_known_pref_and_none_repeats() {
    let all = Pref::all();
    let mut seen = Vec::new();
    for c in &REGISTRY {
        for r in c.rows() {
            assert!(all.contains(&r.id), "{:?} is not in Pref::all", r.id);
            assert!(!seen.contains(&r.id), "{:?} repeats", r.id);
            seen.push(r.id);
        }
    }
    assert_eq!(seen.len(), all.len());
}

#[test]
fn labels_are_unique_across_the_whole_registry() {
    let mut seen = std::collections::HashMap::new();
    for c in &REGISTRY {
        for r in c.rows() {
            if let Some(other) = seen.insert(r.id.label(), r.id) {
                panic!("{:?} and {other:?} share the label {}", r.id, r.id.label());
            }
        }
    }
}

#[test]
fn slugs_are_unique_and_legacy_slugs_never_shadow_a_category() {
    let mut seen = std::collections::HashSet::new();
    for c in &REGISTRY {
        assert!(seen.insert(c.slug), "{} twice", c.slug);
    }
    for (old, id) in LEGACY_SLUGS {
        assert!(!seen.contains(old), "{old} is a current slug");
        assert_eq!(by_slug(old), Some(id));
    }
}

fn os_rows_removed(c: &Category) -> bool {
    cfg!(not(feature = "os")) && c.id == CategoryId::RemoteNetwork
}

#[test]
fn no_category_has_fewer_than_three_rows_except_a_hub_or_one_the_build_trims() {
    let all = everything_on();
    for c in &REGISTRY {
        let n = visible_rows(c.id, &all).len();
        if c.hub || os_rows_removed(c) {
            continue;
        }
        assert!(n >= 3, "{} has {n} rows", c.title);
    }
}

#[test]
fn a_heading_is_given_to_every_section_of_a_category_with_more_than_one() {
    for c in &REGISTRY {
        if c.sections.len() > 1 {
            for s in c.sections {
                assert!(!s.title.is_empty(), "{} has an untitled section", c.title);
            }
        }
    }
}

fn expected(p: Pref) -> (CategoryId, &'static str) {
    use CategoryId::*;
    match p {
        Pref::LiveTv | Pref::TunerStatus | Pref::TunerScan => (Sources, "Live TV"),
        Pref::GuideBackground | Pref::GuideQuiet | Pref::GuideIdle => (Sources, "Programme guide"),
        Pref::Metadata => (Sources, "Posters and details"),
        #[cfg(feature = "share")]
        Pref::ShareSources => (Sources, "Other devices"),
        Pref::Quality | Pref::RenderScale => (Picture, "Rendering"),
        Pref::Deinterlace | Pref::DeinterlaceQuality => (Picture, "Video"),
        #[cfg(feature = "os")]
        Pref::Display | Pref::RefreshMatch => (Picture, "Video"),
        Pref::Overscan | Pref::Screensaver | Pref::Style => (Picture, "Screen"),
        Pref::Audio(r) => match r {
            AudioRow::Output | AudioRow::Channels | AudioRow::TestSound => (Sound, "Output"),
            AudioRow::Volume
            | AudioRow::Mute
            | AudioRow::Delay
            | AudioRow::Preference
            | AudioRow::Language => (Sound, "Level"),
            AudioRow::Receiver | AudioRow::Passthrough => (Sound, "Receiver"),
        },
        Pref::Subtitle(r) => match r {
            SubtitleRow::Size | SubtitleRow::Plate | SubtitleRow::Opacity => (Subtitles, "Text"),
            SubtitleRow::Position | SubtitleRow::Delay => (Subtitles, "Placement and timing"),
        },
        Pref::ReducedMotion | Pref::HighContrast | Pref::KeyHints => (Accessibility, ""),
        Pref::Remote => (RemoteNetwork, "Remote"),
        #[cfg(feature = "os")]
        Pref::CecWake | Pref::CecActive => (RemoteNetwork, "TV control"),
        #[cfg(feature = "os")]
        Pref::Network => (RemoteNetwork, "Network"),
        Pref::Updates => (SystemUpdates, "Updates"),
        #[cfg(feature = "os")]
        Pref::OsCheck | Pref::OsInstall | Pref::OsRestart | Pref::OsSecurity | Pref::OsResult => {
            (SystemUpdates, "Updates")
        }
        Pref::System
        | Pref::Benchmark
        | Pref::Version
        | Pref::Donate
        | Pref::SourceCode
        | Pref::Licences => (SystemUpdates, "About"),
        #[cfg(feature = "os")]
        Pref::Power => (SystemUpdates, "About"),
        #[cfg(feature = "os")]
        Pref::PowerMenu | Pref::StandbyFollowsTv => (SystemUpdates, "Power"),
        #[cfg(feature = "os")]
        Pref::Ssh | Pref::SshDetails => (SystemUpdates, "Remote access"),
        Pref::Logs | Pref::ClearCache => (SystemUpdates, "Diagnostics"),
        Pref::DebugOverlay => (SystemUpdates, "Developer"),
    }
}

#[test]
fn every_pref_sits_in_the_category_and_section_a_person_would_look_in() {
    for p in Pref::all() {
        let (cat, sec) = expected(p);
        assert_eq!(category_of(p), Some(cat), "{p:?}");
        assert_eq!(section_of(p), Some(sec), "{p:?}");
    }
}

#[test]
fn rows_appear_only_when_their_condition_holds() {
    let none = Context::default();
    let sources = visible_rows(CategoryId::Sources, &none);
    let shared = cfg!(feature = "share") as usize;
    let mut always_there = vec![Pref::Metadata];
    #[cfg(feature = "share")]
    always_there.push(Pref::ShareSources);
    assert_eq!(sources, always_there);
    assert!(visible_categories(&none).contains(&CategoryId::Sources));
    assert!(!visible_rows(CategoryId::RemoteNetwork, &none).contains(&Pref::Remote));
    let all = everything_on();
    assert_eq!(visible_rows(CategoryId::Sources, &all).len(), 7 + shared);
    assert_eq!(visible_categories(&all).len(), REGISTRY.len());
    let titles: Vec<_> = visible_sections(CategoryId::Sources, &none)
        .iter()
        .map(|(t, _)| *t)
        .collect();
    let mut sections = vec!["Posters and details"];
    if shared == 1 {
        sections.push("Other devices");
    }
    assert_eq!(titles, sections);
}

#[test]
fn remote_and_network_is_listed_whenever_it_has_a_row() {
    let phone = Context {
        remote: true,
        ..Context::default()
    };
    assert!(visible_categories(&phone).contains(&CategoryId::RemoteNetwork));
    let listed = visible_categories(&Context::default()).contains(&CategoryId::RemoteNetwork);
    assert_eq!(listed, cfg!(feature = "os"));
}

#[cfg(feature = "os")]
#[test]
fn os_rows_follow_the_update_state() {
    let none = Context::default();
    assert!(!visible_rows(CategoryId::SystemUpdates, &none).contains(&Pref::OsCheck));
    assert!(!visible_rows(CategoryId::Picture, &none).contains(&Pref::Display));
    let all = everything_on();
    assert!(visible_rows(CategoryId::SystemUpdates, &all).contains(&Pref::OsRestart));
    let no_reboot = Context {
        reboot_required: false,
        ..all
    };
    assert!(!visible_rows(CategoryId::SystemUpdates, &no_reboot).contains(&Pref::OsRestart));
}

#[cfg(not(feature = "os"))]
#[test]
fn without_the_os_feature_remote_and_network_holds_only_the_phone_remote() {
    let all = everything_on();
    assert_eq!(
        visible_rows(CategoryId::RemoteNetwork, &all),
        vec![Pref::Remote]
    );
    assert_eq!(
        visible_sections(CategoryId::RemoteNetwork, &all),
        vec![("Remote", vec![Pref::Remote])]
    );
}

#[test]
fn info_rows_are_not_focusable_and_every_other_kind_is() {
    for c in &REGISTRY {
        for r in c.rows() {
            assert_eq!(r.kind.focusable(), r.kind != Kind::Info, "{:?}", r.id);
        }
    }
}

#[test]
fn every_category_has_a_title_icon_and_help() {
    for c in &REGISTRY {
        assert!(!c.title.is_empty() && !c.icon.is_empty() && !c.help.is_empty());
    }
}

fn doc() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/settings-structure.md"
    ))
    .unwrap()
}

fn table_rows<'a>(doc: &'a str, header: &str) -> Vec<Vec<&'a str>> {
    let mut lines = doc.lines().skip_while(|l| !l.starts_with(header)).skip(2);
    let mut out = Vec::new();
    for l in lines.by_ref() {
        if !l.starts_with('|') {
            break;
        }
        out.push(l.trim_matches('|').split(" | ").map(str::trim).collect());
    }
    out
}

#[test]
fn the_structure_doc_lists_the_same_categories_and_sections_as_the_registry() {
    let d = doc();
    let cats = table_rows(&d, "| Category | Sections |");
    let titles: Vec<&str> = cats.iter().map(|r| r[0]).collect();
    let want: Vec<&str> = REGISTRY.iter().map(|c| c.title).collect();
    assert_eq!(titles, want);
    for (row, c) in cats.iter().zip(&REGISTRY) {
        let named: Vec<&str> = c
            .sections
            .iter()
            .map(|s| s.title)
            .filter(|t| !t.is_empty())
            .collect();
        if named.is_empty() {
            continue;
        }
        let listed: Vec<&str> = row[1].split(", ").collect();
        let from_registry: Vec<&str> = listed
            .iter()
            .copied()
            .filter(|t| named.contains(t))
            .collect();
        assert_eq!(from_registry, named, "{}", c.title);
    }
}

#[test]
fn the_structure_doc_places_every_row_where_the_registry_does() {
    let d = doc();
    let rows = table_rows(&d, "| Row | Pref |");
    for c in &REGISTRY {
        for s in c.sections {
            for r in s.rows {
                let line = rows
                    .iter()
                    .find(|l| l[0] == r.id.label())
                    .unwrap_or_else(|| panic!("{} is not in the doc", r.id.label()));
                assert_eq!(line[3], c.title, "{}", r.id.label());
                let sec = if s.title.is_empty() { "none" } else { s.title };
                assert_eq!(line[4], sec, "{}", r.id.label());
                assert!(
                    line[5].starts_with(r.kind.name()),
                    "{}: {}",
                    r.id.label(),
                    line[5]
                );
            }
        }
    }
}
