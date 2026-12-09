pub const AUDIO_TYPE_VISUAL_IMPAIRED_COMMENTARY: u8 = 3;

const DESCRIPTION_CODES: [&str; 4] = ["nar", "ad", "qad", "vis"];

pub fn is_audio_description(
    language: Option<&str>,
    title: Option<&str>,
    audio_type: Option<u8>,
) -> bool {
    if audio_type == Some(AUDIO_TYPE_VISUAL_IMPAIRED_COMMENTARY) {
        return true;
    }
    let code = language.map(|l| l.trim().to_lowercase());
    if code
        .as_deref()
        .is_some_and(|c| DESCRIPTION_CODES.contains(&c))
    {
        return true;
    }
    title.is_some_and(|t| {
        let t = t.to_lowercase();
        t.contains("audio description")
            || t.contains("audio described")
            || t.contains("visually impaired")
            || t.split(|c: char| !c.is_alphanumeric()).any(|w| w == "ad")
    })
}

pub fn main_track<T>(
    tracks: &[T],
    is_description: impl Fn(&T) -> bool,
    preferred: impl Fn(&T) -> bool,
    playable: impl Fn(&T) -> bool,
) -> Option<usize> {
    let main = |t: &&T| !is_description(t) && playable(t);
    let mut candidates = tracks.iter().enumerate().filter(|(_, t)| main(t));
    let first = candidates.next()?;
    if preferred(first.1) {
        return Some(first.0);
    }
    tracks
        .iter()
        .enumerate()
        .find(|(_, t)| main(t) && preferred(t))
        .map(|(i, _)| i)
        .or(Some(first.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nar_is_the_description_track_and_eng_is_not() {
        assert!(is_audio_description(Some("NAR"), None, None));
        assert!(is_audio_description(Some("nar"), None, None));
        assert!(!is_audio_description(Some("eng"), None, None));
        assert!(!is_audio_description(Some("en"), None, None));
    }

    #[test]
    fn the_pmt_audio_type_wins_over_the_language() {
        assert!(is_audio_description(Some("eng"), None, Some(3)));
        assert!(!is_audio_description(Some("eng"), None, Some(0)));
    }

    #[test]
    fn titles_naming_a_description_count_and_plain_words_do_not() {
        assert!(is_audio_description(None, Some("English (Audio Description)"), None));
        assert!(is_audio_description(None, Some("English AD"), None));
        assert!(!is_audio_description(None, Some("Commentary"), None));
        assert!(!is_audio_description(None, Some("Dad's cut"), None));
    }

    #[test]
    fn the_main_track_skips_descriptions_and_prefers_the_language() {
        let tracks = [("NAR", true), ("fra", false), ("eng", false)];
        let pick = main_track(&tracks, |t| t.1, |t| t.0 == "eng", |_| true);
        assert_eq!(pick, Some(2));
        let pick = main_track(&tracks, |t| t.1, |t| t.0 == "deu", |_| true);
        assert_eq!(pick, Some(1));
        let only = [("NAR", true)];
        assert_eq!(main_track(&only, |t| t.1, |_| true, |_| true), None);
    }
}
