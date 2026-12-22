use crate::text_match;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProgrammeQuery {
    pub title: String,
    pub description: String,
    pub genre: String,
    pub crid_series: String,
    pub crid_episode: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgrammeInfo {
    pub service: String,
    pub title: String,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub cast: Vec<String>,
    pub genres: Vec<String>,
    pub year: Option<u16>,
    pub episode_title: Option<String>,
    pub still_url: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgrammeKind {
    Movie,
    Series,
}

pub fn episode_marker(text: &str) -> Option<(u32, u32)> {
    let b: Vec<char> = text.chars().collect();
    let digits = |from: usize| -> Option<(u32, usize)> {
        let mut i = from;
        let mut v = 0u32;
        while i < b.len() && b[i].is_ascii_digit() && i - from < 3 {
            v = v * 10 + b[i].to_digit(10)?;
            i += 1;
        }
        (i > from).then_some((v, i))
    };
    for i in 0..b.len() {
        if !matches!(b[i], 'S' | 's') || (i > 0 && b[i - 1].is_alphanumeric()) {
            continue;
        }
        let Some((season, j)) = digits(i + 1) else {
            continue;
        };
        if j < b.len()
            && matches!(b[j], 'E' | 'e')
            && let Some((episode, _)) = digits(j + 1)
            && season > 0
            && episode > 0
        {
            return Some((season, episode));
        }
    }
    None
}

pub fn year_in(text: &str) -> Option<u16> {
    let b: Vec<char> = text.chars().collect();
    for i in 0..b.len().saturating_sub(5) {
        if b[i] == '(' && b[i + 5] == ')' {
            let s: String = b[i + 1..i + 5].iter().collect();
            if let Ok(y) = s.parse::<u16>()
                && (1900..=2100).contains(&y)
            {
                return Some(y);
            }
        }
    }
    None
}

pub fn clean_title(title: &str) -> String {
    let mut t = title.trim().to_string();
    for prefix in ["New: ", "NEW: ", "New ", "Premiere: "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.to_string();
        }
    }
    if let Some(i) = t.find(" (")
        && year_in(&t).is_some()
    {
        t.truncate(i);
    }
    if let Some(i) = t.find(':')
        && episode_marker(&t[i..]).is_some()
    {
        t.truncate(i);
    }
    t.trim().to_string()
}

pub fn kind_of(q: &ProgrammeQuery) -> Option<ProgrammeKind> {
    let text = format!("{} {}", q.title, q.description);
    if !q.crid_series.is_empty() || episode_marker(&text).is_some() {
        return Some(ProgrammeKind::Series);
    }
    if q.genre.eq_ignore_ascii_case("movie") {
        return Some(ProgrammeKind::Movie);
    }
    None
}

pub fn cache_key(q: &ProgrammeQuery) -> String {
    if q.crid_series.is_empty() {
        format!(
            "programme:{}",
            text_match::normalize(&clean_title(&q.title))
        )
    } else {
        format!("programme:crid:{}", q.crid_series)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_markers_are_found_in_titles_and_text() {
        assert_eq!(episode_marker("Harbour Lights S02E05"), Some((2, 5)));
        assert_eq!(
            episode_marker("The keeper returns. s1e12. Repeat."),
            Some((1, 12))
        );
        assert_eq!(episode_marker("S10E100 finale"), Some((10, 100)));
        assert_eq!(episode_marker("Sensational Episode 5"), None);
        assert_eq!(episode_marker("S0E0"), None);
        assert_eq!(episode_marker("AS2E5"), None);
    }

    #[test]
    fn titles_lose_the_year_and_new_prefixes() {
        assert_eq!(clean_title("Evening Orchestra (2023)"), "Evening Orchestra");
        assert_eq!(clean_title("New: Harbour Lights"), "Harbour Lights");
        assert_eq!(year_in("Film (1999) with text"), Some(1999));
        assert_eq!(year_in("Film (12345)"), None);
    }

    #[test]
    fn only_films_and_series_are_looked_up() {
        let q = |title: &str, desc: &str, genre: &str, crid: &str| ProgrammeQuery {
            title: title.into(),
            description: desc.into(),
            genre: genre.into(),
            crid_series: crid.into(),
            ..ProgrammeQuery::default()
        };
        assert_eq!(
            kind_of(&q("A Film", "", "Movie", "")),
            Some(ProgrammeKind::Movie)
        );
        assert_eq!(
            kind_of(&q("Show", "", "", "/SER1")),
            Some(ProgrammeKind::Series)
        );
        assert_eq!(
            kind_of(&q("Show", "S1E2 the start", "Entertainment", "")),
            Some(ProgrammeKind::Series)
        );
        assert_eq!(kind_of(&q("Evening News", "Headlines", "News", "")), None);
    }
}
