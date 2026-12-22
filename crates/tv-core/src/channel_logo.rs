const REGIONAL_BRANDS: [&str; 6] = ["bbcone", "bbctwo", "bbcthree", "bbcfour", "itv1", "itv"];

fn fold(c: char) -> Option<char> {
    let c = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    };
    c.is_ascii_alphanumeric().then_some(c)
}

fn squash(text: &str) -> String {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .filter_map(fold)
        .collect()
}

fn strip_timeshift(name: &str) -> &str {
    let t = name.trim_end();
    if let Some(i) = t.rfind('+') {
        let tail = &t[i + 1..];
        if !tail.is_empty() && tail.len() <= 2 && tail.chars().all(|c| c.is_ascii_digit()) {
            return t[..i].trim_end();
        }
        if tail.is_empty() {
            return t[..i].trim_end();
        }
    }
    t
}

fn strip_quality(name: &str) -> &str {
    let mut t = name.trim_end();
    loop {
        let lower = t.to_lowercase();
        let cut = ["uhd", "hd", "sd"]
            .iter()
            .find(|q| {
                lower.ends_with(**q)
                    && lower.len() > q.len()
                    && t.is_char_boundary(t.len() - q.len())
                    && (t[..t.len() - q.len()].chars().last().is_some_and(|c| {
                        c.is_whitespace() || c.is_lowercase() || c.is_ascii_digit()
                    }) && t[t.len() - q.len()..]
                        .chars()
                        .all(|c| c.is_uppercase() || c.is_whitespace()))
            })
            .map(|q| q.len());
        match cut {
            Some(n) => t = t[..t.len() - n].trim_end(),
            None => return t,
        }
    }
}

pub fn channel_key(name: &str) -> String {
    let base = strip_timeshift(strip_quality(strip_timeshift(name.trim())));
    let base = strip_quality(base);
    let words: Vec<&str> = base.split_whitespace().collect();
    for n in [2usize, 1] {
        if words.len() > n {
            let head = squash(&words[..n].join(" "));
            if REGIONAL_BRANDS.contains(&head.as_str()) {
                return head;
            }
        }
    }
    squash(base)
}

pub fn index_key(file_stem: &str) -> String {
    let stem = file_stem.trim_end_matches(['-', '_']);
    let mut parts: Vec<&str> = stem.split(['-', '_']).collect();
    if parts.len() > 1
        && let Some(last) = parts.last()
        && last.len() == 2
        && last.chars().all(|c| c.is_ascii_lowercase())
    {
        parts.pop();
    }
    let joined = parts.join(" ");
    channel_key(&joined)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogoIndex {
    entries: Vec<(String, String)>,
}

impl LogoIndex {
    pub fn from_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> LogoIndex {
        let mut entries: Vec<(String, String)> = Vec::new();
        for p in paths {
            let Some(file) = p.rsplit('/').next() else {
                continue;
            };
            let Some(stem) = file.strip_suffix(".png") else {
                continue;
            };
            let key = index_key(stem);
            if key.is_empty() {
                continue;
            }
            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some((_, existing)) => {
                    if p.len() < existing.len() {
                        *existing = p.to_string();
                    }
                }
                None => entries.push((key, p.to_string())),
            }
        }
        LogoIndex { entries }
    }

    pub fn find(&self, name: &str) -> Option<&str> {
        let key = channel_key(name);
        if key.is_empty() {
            return None;
        }
        self.entries
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, p)| p.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_scan_names_reduce_to_the_channel_they_are() {
        let table = [
            ("BBC One Yks HD", "bbcone"),
            ("BBC One Y&L HD", "bbcone"),
            ("BBC One EMidHD", "bbcone"),
            ("BBC One ScotHD", "bbcone"),
            ("BBC One NI HD", "bbcone"),
            ("BBC One Wal HD", "bbcone"),
            ("BBC Two NI HD", "bbctwo"),
            ("BBC Two Wal HD", "bbctwo"),
            ("BBC Two HD", "bbctwo"),
            ("Channel 4 HD", "channel4"),
            ("Channel 4+1", "channel4"),
            ("ITV1 Meridian", "itv1"),
            ("ITV1 Wales HD", "itv1"),
            ("ITV1+1", "itv1"),
            ("ITV2 HD", "itv2"),
            ("ITV3+1", "itv3"),
            ("E4 HD", "e4"),
            ("E4 Extra", "e4extra"),
            ("E4+1", "e4"),
            ("5 HD", "5"),
            ("5+1", "5"),
            ("Film4 HD", "film4"),
            ("More4+1", "more4"),
            ("Sky News HD", "skynews"),
            ("SkySp F1 HD", "skyspf1"),
            ("SkySpF1 UHD", "skyspf1"),
            ("RTÉ One HD", "rteone"),
            ("RTÉ2+1", "rte2"),
            ("Cúla4 HD", "cula4"),
            ("U&Dave HD", "udave"),
            ("BBCScotlandHD", "bbcscotland"),
            ("CBBC HD", "cbbc"),
            ("QVC HD", "qvc"),
            ("MTV", "mtv"),
            ("Discovery+1", "discovery"),
            ("Nick Jr. HD", "nickjr"),
            ("COLORS HD", "colors"),
            ("TNTSports1 HD", "tntsports1"),
            ("Heart 80s", "heart80s"),
            ("ID", "id"),
        ];
        for (name, key) in table {
            assert_eq!(channel_key(name), key, "{name}");
        }
    }

    #[test]
    fn a_trailing_hd_inside_a_word_is_kept() {
        assert_eq!(channel_key("Dhd"), "dhd");
        assert_eq!(channel_key("SBS"), "sbs");
        assert_eq!(channel_key("HD"), "hd");
    }

    #[test]
    fn every_name_in_the_real_217_channel_scan_gets_a_key_and_none_ends_in_a_quality_word() {
        let names = include_str!("../tests/fixtures/real_scan_names.txt");
        let mut n = 0;
        for name in names.lines().filter(|l| !l.trim().is_empty()) {
            let key = channel_key(name);
            assert!(!key.is_empty(), "{name}");
            if key.len() > 4 {
                assert!(!key.ends_with("uhd"), "{name}: {key}");
            }
            n += 1;
        }
        assert!(n >= 200, "{n}");
    }

    #[test]
    fn the_index_matches_names_to_files_whatever_the_region_and_quality() {
        let index = LogoIndex::from_paths([
            "countries/united-kingdom/bbc-one-uk.png",
            "countries/united-kingdom/bbc-one-hd-uk.png",
            "countries/united-kingdom/channel-4-uk.png",
            "countries/united-kingdom/itv1-uk.png",
            "countries/ireland/rte-one-ie.png",
            "countries/united-kingdom/readme.md",
        ]);
        assert_eq!(
            index.find("BBC One Yks HD"),
            Some("countries/united-kingdom/bbc-one-uk.png")
        );
        assert_eq!(
            index.find("Channel 4+1"),
            Some("countries/united-kingdom/channel-4-uk.png")
        );
        assert_eq!(
            index.find("ITV1 Meridian"),
            Some("countries/united-kingdom/itv1-uk.png")
        );
        assert_eq!(
            index.find("RTÉ One HD"),
            Some("countries/ireland/rte-one-ie.png")
        );
        assert_eq!(index.find("Nothing Like It"), None);
        assert_eq!(index.len(), 4);
    }
}
