use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const BUILTIN: &str = include_str!("../data/apps.toml");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Works,
    Partial,
    No,
}

impl Verdict {
    pub fn launchable(self) -> bool {
        !matches!(self, Verdict::No)
    }

    pub fn label(self) -> &'static str {
        match self {
            Verdict::Works => "Works",
            Verdict::Partial => "Partial",
            Verdict::No => "Does not work",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppKind {
    Source { provider: String },
    Web { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub kind: AppKind,
    pub verdict: Verdict,
    pub needs_widevine: bool,
    pub note: String,
}

impl AppEntry {
    pub fn launchable(&self) -> bool {
        self.verdict.launchable()
    }

    pub fn kind_label(&self) -> &'static str {
        match (&self.kind, self.verdict) {
            (AppKind::Source { .. }, _) => "Built in",
            (AppKind::Web { .. }, Verdict::Partial) => "Web app, limited",
            (AppKind::Web { .. }, _) => "Web app",
        }
    }

    pub fn url(&self) -> Option<&str> {
        match &self.kind {
            AppKind::Web { url } => Some(url),
            AppKind::Source { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalogue {
    entries: Vec<AppEntry>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CatalogueError {
    #[error("catalogue is not valid toml: {0}")]
    Parse(String),
    #[error("app id {0:?} must be lowercase letters, digits and dashes")]
    BadId(String),
    #[error("app id {0} is used twice")]
    DuplicateId(String),
    #[error("app {0} has no name")]
    NoName(String),
    #[error("app {0} needs kind source or web")]
    BadKind(String),
    #[error("app {0} is a web app and needs an https url")]
    BadUrl(String),
    #[error("app {0} is a source and needs a provider type")]
    NoProvider(String),
    #[error("app {0} does not work and must say why in its note")]
    NoReason(String),
    #[error("app {0} needs Widevine, so its verdict must be no")]
    WidevineMustFail(String),
    #[error("app {0} is not allowed: torrent, debrid and pirated sources are never listed")]
    Prohibited(String),
}

#[derive(Deserialize)]
struct RawFile {
    #[serde(default)]
    app: Vec<RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    id: String,
    name: Option<String>,
    kind: Option<String>,
    url: Option<String>,
    provider: Option<String>,
    verdict: Verdict,
    #[serde(default)]
    widevine: bool,
    #[serde(default)]
    note: String,
}

const PROHIBITED_WORDS: [&str; 14] = [
    "fen",
    "seren",
    "magnet",
    "yts",
    "rarbg",
    "eztv",
    "1337x",
    "popcorn",
    "stremio",
    "premiumize",
    "torbox",
    "alldebrid",
    "realdebrid",
    "real-debrid",
];

const PROHIBITED_PARTS: [&str; 3] = ["torrent", "debrid", "piratebay"];

fn prohibited(text: &str) -> bool {
    let lower = text.to_lowercase();
    PROHIBITED_PARTS.iter().any(|p| lower.contains(p))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .any(|word| PROHIBITED_WORDS.contains(&word))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn https_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains(char::is_whitespace) {
        None
    } else {
        Some(host)
    }
}

impl Catalogue {
    pub fn parse(text: &str) -> Result<Catalogue, CatalogueError> {
        let raw: RawFile =
            toml::from_str(text).map_err(|e| CatalogueError::Parse(e.to_string()))?;
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for r in raw.app {
            if !valid_id(&r.id) {
                return Err(CatalogueError::BadId(r.id));
            }
            if !seen.insert(r.id.clone()) {
                return Err(CatalogueError::DuplicateId(r.id));
            }
            let name = r
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .ok_or_else(|| CatalogueError::NoName(r.id.clone()))?
                .to_string();
            let kind = match r.kind.as_deref() {
                Some("web") => {
                    let url = r.url.clone().unwrap_or_default();
                    if https_host(&url).is_none() {
                        return Err(CatalogueError::BadUrl(r.id));
                    }
                    AppKind::Web { url }
                }
                Some("source") => {
                    let provider = r.provider.clone().unwrap_or_default();
                    if provider.trim().is_empty() {
                        return Err(CatalogueError::NoProvider(r.id));
                    }
                    AppKind::Source { provider }
                }
                _ => return Err(CatalogueError::BadKind(r.id)),
            };
            let target = match &kind {
                AppKind::Web { url } => url.as_str(),
                AppKind::Source { provider } => provider.as_str(),
            };
            if prohibited(&r.id) || prohibited(&name) || prohibited(target) {
                return Err(CatalogueError::Prohibited(r.id));
            }
            if r.verdict == Verdict::No && r.note.trim().is_empty() {
                return Err(CatalogueError::NoReason(r.id));
            }
            if r.widevine && r.verdict != Verdict::No {
                return Err(CatalogueError::WidevineMustFail(r.id));
            }
            entries.push(AppEntry {
                id: r.id,
                name,
                kind,
                verdict: r.verdict,
                needs_widevine: r.widevine,
                note: r.note.trim().to_string(),
            });
        }
        Ok(Catalogue { entries })
    }

    pub fn builtin() -> Catalogue {
        Catalogue::parse(BUILTIN).unwrap_or_default()
    }

    pub fn with_overrides(mut self, extra: Catalogue) -> Catalogue {
        for e in extra.entries {
            match self.entries.iter_mut().find(|x| x.id == e.id) {
                Some(slot) if slot.needs_widevine => {}
                Some(slot) => *slot = e,
                None => self.entries.push(e),
            }
        }
        self
    }

    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&AppEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn launchable(&self) -> Vec<&AppEntry> {
        self.entries.iter().filter(|e| e.launchable()).collect()
    }

    pub fn blocked(&self) -> Vec<&AppEntry> {
        self.entries.iter().filter(|e| !e.launchable()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(extra: &str) -> String {
        format!(
            "[[app]]\nid='a'\nname='A'\nkind='web'\nurl='https://a.example/'\nverdict='works'\n{extra}"
        )
    }

    #[test]
    fn builtin_catalogue_parses_and_has_all_three_groups() {
        Catalogue::parse(BUILTIN).unwrap();
        let c = Catalogue::builtin();
        assert!(c.get("jellyfin").is_some_and(AppEntry::launchable));
        assert!(c.launchable().iter().any(|e| e.url().is_some()));
        assert!(c.blocked().len() >= 5);
    }

    #[test]
    fn every_widevine_app_in_the_builtin_list_is_blocked_with_a_reason() {
        for e in Catalogue::builtin().entries() {
            if e.needs_widevine {
                assert_eq!(e.verdict, Verdict::No, "{}", e.id);
                assert!(!e.note.is_empty(), "{}", e.id);
            }
        }
    }

    #[test]
    fn builtin_has_no_prohibited_entries() {
        for e in Catalogue::builtin().entries() {
            assert!(!prohibited(&e.id) && !prohibited(&e.name), "{}", e.id);
        }
    }

    #[test]
    fn parses_a_web_app_and_a_source() {
        let c = Catalogue::parse(&format!(
            "{}\n[[app]]\nid='s'\nname='S'\nkind='source'\nprovider='jellyfin'\nverdict='works'\n",
            web("")
        ))
        .unwrap();
        assert_eq!(c.entries().len(), 2);
        assert_eq!(c.get("a").unwrap().url(), Some("https://a.example/"));
        assert_eq!(c.get("s").unwrap().kind_label(), "Built in");
        assert_eq!(c.get("a").unwrap().kind_label(), "Web app");
    }

    #[test]
    fn empty_file_is_an_empty_catalogue() {
        assert!(Catalogue::parse("").unwrap().entries().is_empty());
    }

    #[test]
    fn rejects_bad_toml() {
        assert!(matches!(
            Catalogue::parse("[[app"),
            Err(CatalogueError::Parse(_))
        ));
    }

    #[test]
    fn rejects_duplicate_and_bad_ids() {
        let two = format!("{}\n{}", web(""), web(""));
        assert_eq!(
            Catalogue::parse(&two),
            Err(CatalogueError::DuplicateId("a".into()))
        );
        let bad = web("").replace("id='a'", "id='A b'");
        assert!(matches!(
            Catalogue::parse(&bad),
            Err(CatalogueError::BadId(_))
        ));
    }

    #[test]
    fn rejects_missing_name_kind_url_and_provider() {
        assert_eq!(
            Catalogue::parse(&web("").replace("name='A'\n", "")),
            Err(CatalogueError::NoName("a".into()))
        );
        assert_eq!(
            Catalogue::parse(&web("").replace("kind='web'", "kind='app'")),
            Err(CatalogueError::BadKind("a".into()))
        );
        assert_eq!(
            Catalogue::parse(&web("").replace("https://", "http://")),
            Err(CatalogueError::BadUrl("a".into()))
        );
        assert_eq!(
            Catalogue::parse(&web("").replace("https://a.example/", "https://")),
            Err(CatalogueError::BadUrl("a".into()))
        );
        let source = "[[app]]\nid='s'\nname='S'\nkind='source'\nverdict='works'\n";
        assert_eq!(
            Catalogue::parse(source),
            Err(CatalogueError::NoProvider("s".into()))
        );
    }

    #[test]
    fn a_failing_app_must_say_why() {
        let t = web("").replace("'works'", "'no'");
        assert_eq!(
            Catalogue::parse(&t),
            Err(CatalogueError::NoReason("a".into()))
        );
        assert!(Catalogue::parse(&format!("{t}note='No DRM module.'\n")).is_ok());
    }

    #[test]
    fn widevine_apps_cannot_claim_to_work() {
        assert_eq!(
            Catalogue::parse(&web("widevine=true\n")),
            Err(CatalogueError::WidevineMustFail("a".into()))
        );
        let ok = web("widevine=true\nnote='Needs Widevine.'\n").replace("'works'", "'no'");
        let c = Catalogue::parse(&ok).unwrap();
        assert!(c.get("a").unwrap().needs_widevine);
        assert!(c.launchable().is_empty());
        assert_eq!(c.blocked().len(), 1);
    }

    #[test]
    fn torrent_debrid_and_piracy_entries_are_refused() {
        for (field, value) in [
            ("name='A'", "name='Real-Debrid Player'"),
            ("name='A'", "name='Fen'"),
            ("name='A'", "name='Torrent Time'"),
            ("https://a.example/", "https://thepiratebay.example/"),
            ("https://a.example/", "https://x.example/torrents"),
            ("name='A'", "name='Stremio'"),
        ] {
            let t = web("").replace(field, value);
            assert_eq!(
                Catalogue::parse(&t),
                Err(CatalogueError::Prohibited("a".into())),
                "{value}"
            );
        }
        let source =
            "[[app]]\nid='s'\nname='S'\nkind='source'\nprovider='debrid'\nverdict='works'\n";
        assert!(matches!(
            Catalogue::parse(source),
            Err(CatalogueError::Prohibited(_))
        ));
    }

    #[test]
    fn a_word_that_only_contains_fen_is_fine() {
        let t = web("").replace("name='A'", "name='Fender Music'");
        assert!(Catalogue::parse(&t).is_ok());
    }

    #[test]
    fn overrides_replace_by_id_and_append_new_ones() {
        let base = Catalogue::builtin();
        let n = base.entries().len();
        let extra = Catalogue::parse(&web("").replace("id='a'", "id='peertube'")).unwrap();
        let merged = base.with_overrides(extra);
        assert_eq!(merged.entries().len(), n);
        assert_eq!(merged.get("peertube").unwrap().name, "A");
        let more = Catalogue::parse(&web("")).unwrap();
        assert_eq!(merged.with_overrides(more).entries().len(), n + 1);
    }

    #[test]
    fn a_user_file_cannot_make_a_widevine_app_work() {
        let base = Catalogue::builtin();
        let before = base.get("netflix").unwrap().clone();
        assert!(before.needs_widevine);
        let extra = Catalogue::parse(&web("").replace("id='a'", "id='netflix'")).unwrap();
        let merged = base.with_overrides(extra);
        assert_eq!(merged.get("netflix").unwrap(), &before);
        assert!(!merged.get("netflix").unwrap().launchable());
    }

    #[test]
    fn a_user_file_cannot_add_a_prohibited_entry() {
        let t = web("").replace("name='A'", "name='Torrent Time'");
        assert!(Catalogue::parse(&t).is_err());
        let t = web("")
            .replace("id='a'", "id='netflix'")
            .replace("name='A'", "name='Real-Debrid'");
        assert!(Catalogue::parse(&t).is_err());
    }
}
