use tv_core::channel_logo::LogoIndex;
use tv_core::metadata::Mode;
use tv_core::metadata::enricher::mode_of;
use tv_store::{ConfigStore, LibraryStore};

pub const REPO: &str = "tv-logo/tv-logos";
pub const BRANCH: &str = "main";
pub const COUNTRIES: [&str; 2] = ["united-kingdom", "ireland"];
pub const INDEX_TTL_SECS: i64 = 7 * 86400;
const SERVICE: &str = "logos";
const KIND: &str = "index";

pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<String, String>;

pub fn enabled(config: &ConfigStore, provider: &str) -> bool {
    mode_of(config, provider) != Mode::Off
}

pub fn listing_url(country: &str) -> String {
    format!("https://api.github.com/repos/{REPO}/contents/countries/{country}?ref={BRANCH}")
}

pub fn logo_url(path: &str) -> String {
    format!("https://raw.githubusercontent.com/{REPO}/{BRANCH}/{path}")
}

pub fn parse_listing(json: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|i| i["type"].as_str().is_none_or(|t| t == "file"))
        .filter_map(|i| i["path"].as_str())
        .filter(|p| p.ends_with(".png"))
        .map(str::to_string)
        .collect()
}

pub fn load_index(library: &LibraryStore, now: i64, fetch: Fetch) -> LogoIndex {
    let mut paths: Vec<String> = Vec::new();
    for country in COUNTRIES {
        let cached = library.get_entry(SERVICE, KIND, country);
        let body = match cached.as_ref().filter(|e| e.fresh(now)) {
            Some(e) => Some(e.body.clone()),
            None => match fetch(&listing_url(country)) {
                Ok(text) if !parse_listing(&text).is_empty() => {
                    let _ = library.put_entry(SERVICE, KIND, country, &text, INDEX_TTL_SECS, now);
                    Some(text)
                }
                _ => cached.map(|e| e.body),
            },
        };
        if let Some(b) = body {
            paths.extend(parse_listing(&b));
        }
    }
    LogoIndex::from_paths(paths.iter().map(String::as_str))
}

pub fn resolve(index: &LogoIndex, names: &[String]) -> Vec<Option<String>> {
    names
        .iter()
        .map(|n| index.find(n).map(logo_url))
        .collect()
}

pub fn fetch_logo_text(url: &str) -> Result<String, String> {
    let mut resp = crate::http::agent()
        .get(url)
        .header("User-Agent", concat!("tvbench/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| tv_core::redact::hide_urls(&e.to_string()))?;
    resp.body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_string()
        .map_err(|e| e.to_string())
}

pub fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = crate::http::agent()
        .get(url)
        .header("User-Agent", concat!("tvbench/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| tv_core::redact::hide_urls(&e.to_string()))?;
    resp.body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

pub fn logo_urls(
    config: &ConfigStore,
    library: &LibraryStore,
    provider: &str,
    names: &[String],
    now: i64,
    fetch: Fetch,
) -> Vec<Option<String>> {
    if !enabled(config, provider) {
        return vec![None; names.len()];
    }
    resolve(&load_index(library, now, fetch), names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn stores() -> (ConfigStore, LibraryStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (
            ConfigStore::open(dir.path()).unwrap(),
            LibraryStore::open(dir.path()).unwrap(),
            dir,
        )
    }

    fn listing(files: &[&str]) -> String {
        let items: Vec<String> = files
            .iter()
            .map(|f| format!("{{\"name\":\"{f}\",\"path\":\"countries/x/{f}\",\"type\":\"file\"}}"))
            .collect();
        format!("[{}]", items.join(","))
    }

    #[test]
    fn nothing_is_fetched_while_the_provider_has_online_metadata_off() {
        let (config, library, _d) = stores();
        let calls = RefCell::new(0);
        let fetch = |_: &str| {
            *calls.borrow_mut() += 1;
            Ok(listing(&["bbc-one-uk.png"]))
        };
        let got = logo_urls(&config, &library, "sat", &["BBC One HD".to_string()], 1000, &fetch);
        assert_eq!(got, vec![None]);
        assert_eq!(*calls.borrow(), 0);
    }

    #[test]
    fn a_provider_with_it_on_resolves_names_to_raw_urls_and_caches_the_index_for_a_week() {
        let (config, library, _d) = stores();
        tv_core::metadata::enricher::set_mode(&config, "sat", Mode::Tmdb).unwrap();
        let calls = RefCell::new(Vec::new());
        let fetch = |u: &str| {
            calls.borrow_mut().push(u.to_string());
            Ok(listing(&["bbc-one-uk.png", "channel-4-uk.png", "notes.md"]))
        };
        let names = vec!["BBC One Yks HD".to_string(), "Channel 4+1".to_string(), "Zed".to_string()];
        let got = logo_urls(&config, &library, "sat", &names, 1000, &fetch);
        assert_eq!(
            got,
            vec![
                Some("https://raw.githubusercontent.com/tv-logo/tv-logos/main/countries/x/bbc-one-uk.png".to_string()),
                Some("https://raw.githubusercontent.com/tv-logo/tv-logos/main/countries/x/channel-4-uk.png".to_string()),
                None,
            ]
        );
        assert_eq!(calls.borrow().len(), COUNTRIES.len());
        let again = logo_urls(&config, &library, "sat", &names, 1000 + 86400, &fetch);
        assert_eq!(again, got);
        assert_eq!(calls.borrow().len(), COUNTRIES.len(), "fresh index is not fetched again");
        logo_urls(&config, &library, "sat", &names, 1000 + INDEX_TTL_SECS + 5, &fetch);
        assert_eq!(calls.borrow().len(), COUNTRIES.len() * 2);
    }

    #[test]
    fn an_offline_box_keeps_using_the_stale_index() {
        let (config, library, _d) = stores();
        tv_core::metadata::enricher::set_mode(&config, "sat", Mode::Tmdb).unwrap();
        let ok = |_: &str| Ok(listing(&["itv1-uk.png"]));
        let names = vec!["ITV1 Meridian".to_string()];
        let first = logo_urls(&config, &library, "sat", &names, 1000, &ok);
        let down = |_: &str| Err("offline".to_string());
        let later = logo_urls(&config, &library, "sat", &names, 1000 + 30 * 86400, &down);
        assert_eq!(first, later);
        assert!(first[0].is_some());
    }

    #[test]
    fn junk_listings_give_no_paths() {
        assert!(parse_listing("not json").is_empty());
        assert!(parse_listing("{\"message\":\"rate limit\"}").is_empty());
    }
}
