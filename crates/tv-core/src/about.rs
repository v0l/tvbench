pub const APP_NAME: &str = "tvbench";
pub const DONATE_ADDRESS: &str = "bc1qyvvskf9ym8hdtt7944rkwjy6czw92fcyq8qlg3";
pub const REPO_URL: &str = "https://github.com/v0l/tvbench";
pub const LICENCE_ID: &str = env!("CARGO_PKG_LICENSE");
pub const LICENCE_TEXT: &str = include_str!("../../../LICENSE");
pub const THIRD_PARTY: &str = include_str!("../data/third_party_licenses.txt");
pub const FFMPEG_NOTICE: &str = "FFmpeg is used as shared libraries under the GNU LGPL version 2.1 or later. The source and the licence are at https://ffmpeg.org/legal.html";

pub fn donate_uri() -> String {
    format!("bitcoin:{DONATE_ADDRESS}")
}

pub fn third_party_groups() -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for line in THIRD_PARTY.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.splitn(3, ' ');
        let (Some(name), Some(version), Some(licence)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let entry = format!("{name} {version}");
        match groups.iter_mut().find(|(l, _)| l == licence) {
            Some((_, names)) => names.push(entry),
            None => groups.push((licence.to_string(), vec![entry])),
        }
    }
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    groups
}

pub fn licence_document() -> String {
    let groups: Vec<String> = third_party_groups()
        .into_iter()
        .map(|(licence, names)| format!("{licence} ({})\n{}", names.len(), names.join(", ")))
        .collect();
    format!(
        "{}\n\n{FFMPEG_NOTICE}\n\nThird party licences\n\n{}",
        LICENCE_TEXT.trim_end(),
        groups.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_licence_document_holds_the_licence_the_ffmpeg_notice_and_every_dependency() {
        let doc = licence_document();
        assert!(doc.starts_with("MIT License"));
        assert!(doc.contains(FFMPEG_NOTICE));
        for line in THIRD_PARTY.lines().filter(|l| !l.trim().is_empty()) {
            let mut parts = line.splitn(3, ' ');
            let entry = format!("{} {}", parts.next().unwrap(), parts.next().unwrap());
            assert!(doc.contains(&entry), "{entry}");
        }
    }

    #[test]
    fn every_listed_dependency_lands_in_exactly_one_licence_group() {
        let listed = THIRD_PARTY.lines().filter(|l| !l.trim().is_empty()).count();
        let grouped: usize = third_party_groups().iter().map(|(_, n)| n.len()).sum();
        assert!(listed > 100);
        assert_eq!(listed, grouped);
        for (licence, names) in third_party_groups() {
            assert!(!licence.is_empty() && !names.is_empty());
        }
    }

    #[test]
    fn the_ffmpeg_lgpl_notice_names_the_licence_and_where_to_read_it() {
        assert!(FFMPEG_NOTICE.contains("LGPL"));
        assert!(FFMPEG_NOTICE.contains("https://ffmpeg.org/legal.html"));
    }

    #[test]
    fn the_donation_address_is_a_valid_mainnet_bech32_address() {
        let (hrp, version, program) = bech32::segwit::decode(DONATE_ADDRESS).expect("checksum");
        assert_eq!(hrp, bech32::hrp::BC);
        assert_eq!(version, bech32::segwit::VERSION_0);
        assert_eq!(program.len(), 20);
    }

    #[test]
    fn a_mistyped_address_fails_the_checksum() {
        let mut typo = DONATE_ADDRESS.to_string();
        typo.replace_range(10..11, if &typo[10..11] == "q" { "p" } else { "q" });
        assert!(bech32::segwit::decode(&typo).is_err());
    }

    #[test]
    fn the_donate_uri_is_the_address_with_the_bitcoin_scheme() {
        assert_eq!(donate_uri(), format!("bitcoin:{DONATE_ADDRESS}"));
    }

    #[test]
    fn the_licence_comes_from_the_workspace_manifest_and_the_licence_file() {
        let manifest =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
                .unwrap();
        assert!(manifest.contains(&format!("license = \"{LICENCE_ID}\"")));
        assert!(LICENCE_TEXT.starts_with(&format!("{LICENCE_ID} License")));
    }
}
