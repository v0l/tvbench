use super::release::*;

struct Case {
    input: &'static str,
    title: &'static str,
    year: Option<u16>,
    season: Option<u32>,
    episode: Option<u32>,
    absolute: Option<u32>,
    kind: KindHint,
}

const fn case(
    input: &'static str,
    title: &'static str,
    year: Option<u16>,
    season: Option<u32>,
    episode: Option<u32>,
    absolute: Option<u32>,
    kind: KindHint,
) -> Case {
    Case {
        input,
        title,
        year,
        season,
        episode,
        absolute,
        kind,
    }
}

const TABLE: &[Case] = &[
    case(
        "Movie.Name.2019.1080p.BluRay.x264-GRP.mkv",
        "Movie Name",
        Some(2019),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "Show.Name.S02E05.720p.HDTV.x264-GRP",
        "Show Name",
        None,
        Some(2),
        Some(5),
        None,
        KindHint::Episode,
    ),
    case(
        "Show Name - 05 [1080p].mkv",
        "Show Name",
        None,
        None,
        None,
        Some(5),
        KindHint::Episode,
    ),
    case(
        "[SubGroup] Show Name - 12 [720p].mkv",
        "Show Name",
        None,
        None,
        None,
        Some(12),
        KindHint::Episode,
    ),
    case(
        "Show Name (2019)/Season 2/Show Name - S02E05 - Title.mkv",
        "Show Name",
        Some(2019),
        Some(2),
        Some(5),
        None,
        KindHint::Episode,
    ),
    case(
        "Evening Orchestra (2023).mp4",
        "Evening Orchestra",
        Some(2023),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "Movie (2019) {tmdb-12345}.mkv",
        "Movie",
        Some(2019),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "Movie (2019) [imdbid-tt1234567].mkv",
        "Movie",
        Some(2019),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "Some Show (2010) {tvdb-123}/Season 01/Some Show S01E02.mkv",
        "Some Show",
        Some(2010),
        Some(1),
        Some(2),
        None,
        KindHint::Episode,
    ),
    case(
        "The.Nightly.Hour.2024.03.15.720p.WEB.h264-GRP.mkv",
        "The Nightly Hour",
        None,
        None,
        None,
        None,
        KindHint::Episode,
    ),
    case(
        "Lighthouse Row S01E01.mp4",
        "Lighthouse Row",
        None,
        Some(1),
        Some(1),
        None,
        KindHint::Episode,
    ),
    case(
        "Copper.Tide.2.2017.2160p.UHD.BluRay.x265-GRP.mkv",
        "Copper Tide 2",
        Some(2017),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "2001.A.Harbour.Voyage.1968.1080p.BluRay.mkv",
        "2001 A Harbour Voyage",
        Some(1968),
        None,
        None,
        None,
        KindHint::Movie,
    ),
    case(
        "show.s10e113.mkv",
        "show",
        None,
        Some(10),
        Some(113),
        None,
        KindHint::Episode,
    ),
    case(
        "Show Name 1x05 Title.avi",
        "Show Name",
        None,
        Some(1),
        Some(5),
        None,
        KindHint::Episode,
    ),
    case(
        "Untitled Home Video.mp4",
        "Untitled Home Video",
        None,
        None,
        None,
        None,
        KindHint::Unknown,
    ),
];

#[test]
fn the_table_of_real_names_parses() {
    for c in TABLE {
        let p = parse_release_name(c.input);
        assert_eq!(p.title, c.title, "title of {}", c.input);
        assert_eq!(p.year, c.year, "year of {}", c.input);
        assert_eq!(p.season, c.season, "season of {}", c.input);
        assert_eq!(p.episode, c.episode, "episode of {}", c.input);
        assert_eq!(p.absolute, c.absolute, "absolute of {}", c.input);
        assert_eq!(p.kind_hint, c.kind, "kind of {}", c.input);
    }
}

#[test]
fn release_tags_are_read() {
    let p = parse_release_name("Movie.Name.2019.1080p.BluRay.x264-GRP.mkv");
    assert_eq!(p.resolution.as_deref(), Some("1080p"));
    assert_eq!(p.source.as_deref(), Some("BluRay"));
    assert_eq!(p.group.as_deref(), Some("GRP"));
    let a = parse_release_name("[SubGroup] Show Name - 12 [720p].mkv");
    assert_eq!(a.group.as_deref(), Some("SubGroup"));
    assert_eq!(a.resolution.as_deref(), Some("720p"));
}

#[test]
fn id_hints_are_read() {
    let p = parse_release_name("Movie (2019) {tmdb-12345}.mkv");
    assert_eq!(
        p.id_hint,
        Some(IdHint {
            service: HintService::Tmdb,
            id: "12345".into()
        })
    );
    let p = parse_release_name("Movie (2019) [imdbid-tt1234567].mkv");
    assert_eq!(
        p.id_hint,
        Some(IdHint {
            service: HintService::Imdb,
            id: "tt1234567".into()
        })
    );
    let p = parse_release_name("Some Show (2010) {tvdb-123}/Season 01/Some Show S01E02.mkv");
    assert_eq!(
        p.id_hint,
        Some(IdHint {
            service: HintService::Tvdb,
            id: "123".into()
        })
    );
    let p = parse_release_name("Movie (2019) [imdbid-ttabc].mkv");
    assert_eq!(p.id_hint, None);
}

#[test]
fn daily_shows_carry_a_date() {
    let p = parse_release_name("The.Nightly.Hour.2024.03.15.720p.WEB.h264-GRP.mkv");
    assert_eq!(p.date, Some((2024, 3, 15)));
    let p = parse_release_name("Midnight Desk 2024-03-15.mkv");
    assert_eq!(p.date, Some((2024, 3, 15)));
    assert_eq!(p.title, "Midnight Desk");
}

#[test]
fn episode_title_is_kept() {
    let p = parse_release_name("Show Name (2019)/Season 2/Show Name - S02E05 - Pilot Part.mkv");
    assert_eq!(p.episode_title.as_deref(), Some("Pilot Part"));
}

#[test]
fn a_year_in_the_title_is_not_the_release_year() {
    let p = parse_release_name("1984.2009.1080p.BluRay.mkv");
    assert_eq!(p.title, "1984");
    assert_eq!(p.year, Some(2009));
}

#[test]
fn odd_inputs_never_panic_or_return_an_empty_title() {
    let inputs = [
        "",
        " ",
        ".",
        "...",
        "()",
        "[]",
        "{tmdb-1}",
        "-",
        "S01E01",
        "2019",
        "(2019)",
        "[1080p]",
        "/",
        "a/b/c/d/e/f.mkv",
        "é",
        "日本語 - 03.mkv",
        "Season 1/",
        "x264",
        ".mkv",
        "-.mkv",
    ];
    for i in inputs {
        let p = parse_release_name(i);
        assert!(!p.title.is_empty(), "empty title for {i:?}");
    }
}

#[test]
fn random_bytes_of_names_never_panic() {
    let alphabet: Vec<char> = "ab Z.-_[](){}/\\0123456789sSeExXpP\u{e9}\u{65e5}"
        .chars()
        .collect();
    let mut state: u64 = 0x9e3779b97f4a7c15;
    for _ in 0..20000 {
        let mut s = String::new();
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let len = (state % 40) as usize;
        let mut x = state;
        for _ in 0..len {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            s.push(alphabet[(x >> 33) as usize % alphabet.len()]);
        }
        let p = parse_release_name(&s);
        if !s.is_empty() {
            assert!(!p.title.is_empty(), "empty title for {s:?}");
        }
    }
}
