#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KindHint {
    #[default]
    Unknown,
    Movie,
    Episode,
    Show,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HintService {
    Tmdb,
    Tvdb,
    Imdb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdHint {
    pub service: HintService,
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub absolute: Option<u32>,
    pub date: Option<(u16, u8, u8)>,
    pub episode_title: Option<String>,
    pub kind_hint: KindHint,
    pub resolution: Option<String>,
    pub source: Option<String>,
    pub group: Option<String>,
    pub id_hint: Option<IdHint>,
}

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "avi", "m4v", "mov", "ts", "m2ts", "wmv", "webm", "mpg", "mpeg", "flv", "iso",
    "nfo", "json", "srt",
];

const GENERIC_TITLES: &[&str] = &["movie", "video", "film", "main", "title", "episode"];

#[derive(Debug, PartialEq, Eq)]
enum Marker {
    Year(u16),
    SeasonEpisode(u32, Option<u32>),
    Episode(u32),
    Date(u16, u8, u8),
    Resolution(String),
    Source(String),
    Noise,
}

fn alnum_lower(t: &str) -> String {
    t.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn digits(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn year_of(t: &str) -> Option<u16> {
    if t.len() == 4 {
        let y: u16 = t.parse().ok()?;
        if (1900..=2099).contains(&y) {
            return Some(y);
        }
    }
    None
}

fn parse_season_episode(t: &str) -> Option<(u32, Option<u32>)> {
    let lower = t.to_lowercase();
    if let Some(rest) = lower.strip_prefix('s') {
        let split = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let season = digits(&rest[..split]).filter(|_| split <= 4)?;
        let tail = &rest[split..];
        if tail.is_empty() {
            return (t.len() >= 3).then_some((season, None));
        }
        let ep = tail.strip_prefix('e')?;
        let end = ep.find(|c: char| !c.is_ascii_digit()).unwrap_or(ep.len());
        let episode = digits(&ep[..end])?;
        let remainder = &ep[end..];
        let clean = remainder.is_empty()
            || remainder
                .split(['e', '-'])
                .all(|p| p.is_empty() || digits(p).is_some());
        return clean.then_some((season, Some(episode)));
    }
    let (a, b) = lower.split_once('x')?;
    let season = digits(a).filter(|_| a.len() <= 2)?;
    let episode = digits(b).filter(|_| b.len() >= 2 && b.len() <= 3)?;
    Some((season, Some(episode)))
}

fn parse_date(t: &str) -> Option<(u16, u8, u8)> {
    let parts: Vec<&str> = t.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y = year_of(parts[0])?;
    let m = digits(parts[1])?;
    let d = digits(parts[2])?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m as u8, d as u8))
}

fn resolution_of(t: &str) -> Option<String> {
    let l = t.to_lowercase();
    match l.as_str() {
        "4k" | "uhd" => return Some("2160p".into()),
        _ => {}
    }
    let body = l.strip_suffix('p').or_else(|| l.strip_suffix('i'))?;
    let n = digits(body)?;
    matches!(n, 360 | 480 | 540 | 576 | 720 | 1080 | 1440 | 2160 | 4320).then(|| l.clone())
}

fn source_of(t: &str) -> Option<String> {
    let a = alnum_lower(t);
    let s = match a.as_str() {
        "bluray" | "bdrip" | "brrip" | "bd" | "bdmv" => "BluRay",
        "remux" => "Remux",
        "webdl" | "web" | "amzn" | "nf" | "dsnp" | "atvp" | "hmax" => "WEB-DL",
        "webrip" => "WEBRip",
        "hdtv" | "pdtv" | "tvrip" => "HDTV",
        "dvdrip" | "dvd" | "dvdr" => "DVD",
        "hdrip" => "HDRip",
        _ => return None,
    };
    Some(s.to_string())
}

fn is_noise(t: &str) -> bool {
    let a = alnum_lower(t);
    matches!(
        a.as_str(),
        "x264"
            | "x265"
            | "h264"
            | "h265"
            | "h"
            | "hevc"
            | "avc"
            | "xvid"
            | "divx"
            | "aac"
            | "aac2"
            | "ac3"
            | "eac3"
            | "dts"
            | "dtshd"
            | "truehd"
            | "atmos"
            | "flac"
            | "ddp5"
            | "dd5"
            | "10bit"
            | "8bit"
            | "hdr"
            | "hdr10"
            | "hdr10plus"
            | "dv"
            | "proper"
            | "repack"
            | "internal"
            | "multi"
            | "dual"
            | "unrated"
            | "extended"
            | "remastered"
            | "limited"
            | "readnfo"
            | "subbed"
            | "dubbed"
            | "complete"
    )
}

fn marker(t: &str, idx: usize) -> Option<Marker> {
    if let Some(d) = parse_date(t) {
        return Some(Marker::Date(d.0, d.1, d.2));
    }
    if let Some((s, e)) = parse_season_episode(t) {
        return Some(Marker::SeasonEpisode(s, e));
    }
    if idx > 0
        && let Some(y) = year_of(t)
    {
        return Some(Marker::Year(y));
    }
    if let Some(r) = resolution_of(t) {
        return Some(Marker::Resolution(r));
    }
    if let Some(s) = source_of(t) {
        return Some(Marker::Source(s));
    }
    if is_noise(t) {
        return Some(Marker::Noise);
    }
    if idx > 0 {
        let l = t.to_lowercase();
        let rest = l.strip_prefix("ep").or_else(|| l.strip_prefix('e'));
        if let Some(n) = rest.and_then(digits) {
            return Some(Marker::Episode(n));
        }
    }
    if idx > 0
        && let Some((head, _)) = t.split_once('-')
        && !head.is_empty()
    {
        return marker(head, idx);
    }
    None
}

fn id_hint_of(inner: &str) -> Option<IdHint> {
    let l = inner.trim().to_lowercase();
    let (name, value) = l.split_once(['-', '=', ':'])?;
    let value = value.trim();
    let service = match name.trim() {
        "tmdb" | "tmdbid" => HintService::Tmdb,
        "tvdb" | "tvdbid" => HintService::Tvdb,
        "imdb" | "imdbid" => HintService::Imdb,
        _ => return None,
    };
    let ok = match service {
        HintService::Imdb => {
            value.starts_with("tt")
                && value.len() > 2
                && value[2..].bytes().all(|b| b.is_ascii_digit())
        }
        _ => !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()),
    };
    ok.then(|| IdHint {
        service,
        id: value.to_string(),
    })
}

struct Prepared {
    text: String,
    id_hint: Option<IdHint>,
    resolution: Option<String>,
    source: Option<String>,
    group: Option<String>,
}

fn prepare(stem: &str) -> Prepared {
    let mut text = String::new();
    let mut out = Prepared {
        text: String::new(),
        id_hint: None,
        resolution: None,
        source: None,
        group: None,
    };
    let chars: Vec<char> = stem.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let close = match c {
            '[' => Some(']'),
            '{' => Some('}'),
            '(' => Some(')'),
            _ => None,
        };
        let Some(close) = close else {
            text.push(c);
            i += 1;
            continue;
        };
        let Some(len) = chars[i + 1..].iter().position(|x| *x == close) else {
            text.push(' ');
            i += 1;
            continue;
        };
        let inner: String = chars[i + 1..i + 1 + len].iter().collect();
        if let Some(h) = id_hint_of(&inner) {
            out.id_hint.get_or_insert(h);
        } else if c == '(' {
            text.push(' ');
            text.push_str(&inner);
            text.push(' ');
        } else if let Some(r) = resolution_of(inner.trim()) {
            out.resolution.get_or_insert(r);
        } else if let Some(s) = source_of(inner.trim()) {
            out.source.get_or_insert(s);
        } else if c == '[' && text.trim().is_empty() && out.group.is_none() {
            let g = inner.trim();
            if !g.is_empty() && marker(g, 0).is_none() && digits(g).is_none() {
                out.group = Some(g.to_string());
            }
        } else if marker(inner.trim(), 1).is_some() {
            text.push(' ');
            text.push_str(&inner);
            text.push(' ');
        }
        text.push(' ');
        i += len + 2;
    }
    out.text = text;
    out
}

fn tokens(text: &str) -> Vec<String> {
    let spaced = !text.trim().contains(' ');
    let cleaned: String = text
        .chars()
        .map(|c| match c {
            '_' => ' ',
            '.' if spaced || text.matches('.').count() > 1 => ' ',
            c => c,
        })
        .collect();
    cleaned.split_whitespace().map(str::to_string).collect()
}

fn numeric_after_dash(tok: &str) -> Option<u32> {
    let l = tok.to_lowercase();
    let end = l.find('v').filter(|i| *i > 0).unwrap_or(l.len());
    let n = digits(&l[..end])?;
    if end < l.len() && digits(&l[end + 1..]).is_none() {
        return None;
    }
    (1..=9999).contains(&n).then_some(n)
}

fn join(tokens: &[String]) -> String {
    let mut v: Vec<&str> = tokens.iter().map(String::as_str).collect();
    while v.first() == Some(&"-") {
        v.remove(0);
    }
    while v.last() == Some(&"-") {
        v.pop();
    }
    v.join(" ")
}

fn parse_stem(stem: &str) -> Parsed {
    let prep = prepare(stem);
    let toks = tokens(&prep.text);
    let mut p = Parsed {
        id_hint: prep.id_hint,
        resolution: prep.resolution,
        source: prep.source,
        group: prep.group,
        ..Parsed::default()
    };

    let mut first_other: Option<usize> = None;
    let mut markers: Vec<(usize, Marker)> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if toks[i].eq_ignore_ascii_case("season")
            && let Some(n) = toks.get(i + 1).and_then(|t| digits(t))
            && i > 0
        {
            markers.push((i, Marker::SeasonEpisode(n, None)));
            first_other.get_or_insert(i);
            i += 2;
            continue;
        }
        if i + 2 < toks.len()
            && year_of(&toks[i]).is_some()
            && let (Some(m), Some(d)) = (digits(&toks[i + 1]), digits(&toks[i + 2]))
            && toks[i + 1].len() == 2
            && toks[i + 2].len() == 2
            && (1..=12).contains(&m)
            && (1..=31).contains(&d)
            && i > 0
        {
            let y = year_of(&toks[i]).unwrap_or(0);
            markers.push((i, Marker::Date(y, m as u8, d as u8)));
            first_other.get_or_insert(i);
            i += 3;
            continue;
        }
        if let Some(m) = marker(&toks[i], i) {
            if !matches!(m, Marker::Year(_)) {
                first_other.get_or_insert(i);
            }
            markers.push((i, m));
        }
        i += 1;
    }

    let limit = first_other.unwrap_or(toks.len());
    let year_at = markers
        .iter()
        .filter(|(i, m)| matches!(m, Marker::Year(_)) && *i < limit)
        .map(|(i, _)| *i)
        .next_back();
    let title_end = year_at.unwrap_or(limit);

    for (_, m) in &markers {
        match m {
            Marker::Year(y) if p.year.is_none() => p.year = Some(*y),
            Marker::SeasonEpisode(s, e) if p.season.is_none() => {
                p.season = Some(*s);
                p.episode = *e;
            }
            Marker::Episode(n) if p.absolute.is_none() => p.absolute = Some(*n),
            Marker::Date(y, mo, d) if p.date.is_none() => p.date = Some((*y, *mo, *d)),
            Marker::Resolution(r) if p.resolution.is_none() => p.resolution = Some(r.clone()),
            Marker::Source(s) if p.source.is_none() => p.source = Some(s.clone()),
            _ => {}
        }
    }
    if let Some(y) = year_at {
        p.year = markers
            .iter()
            .find(|(i, _)| *i == y)
            .and_then(|(_, m)| match m {
                Marker::Year(y) => Some(*y),
                _ => None,
            });
    }

    let mut title_tokens: Vec<String> = toks[..title_end].to_vec();
    if p.season.is_none() && p.date.is_none() && p.absolute.is_none() {
        let dash = (1..title_tokens.len().saturating_sub(0)).find(|i| {
            title_tokens[*i] == "-"
                && title_tokens
                    .get(i + 1)
                    .and_then(|t| numeric_after_dash(t))
                    .is_some()
        });
        if let Some(i) = dash {
            p.absolute = numeric_after_dash(&title_tokens[i + 1]);
            let tail = join(&title_tokens[i + 2..]);
            if !tail.is_empty() {
                p.episode_title = Some(tail);
            }
            title_tokens.truncate(i);
        }
    }
    if p.episode_title.is_none() && (p.season.is_some() || p.date.is_some()) {
        let start = markers
            .iter()
            .find(|(_, m)| matches!(m, Marker::SeasonEpisode(..) | Marker::Date(..)))
            .map(|(i, m)| {
                i + if matches!(m, Marker::Date(..)) && toks[*i].len() == 4 {
                    3
                } else {
                    1
                }
            })
            .unwrap_or(toks.len());
        let end = toks
            .iter()
            .enumerate()
            .skip(start)
            .find(|(i, t)| marker(t, *i).is_some() && t.as_str() != "-")
            .map(|(i, _)| i)
            .unwrap_or(toks.len());
        if start < end {
            let t = join(&toks[start..end]);
            if !t.is_empty() {
                p.episode_title = Some(t);
            }
        }
    }
    if p.season.is_some() && p.episode.is_some() && p.season == Some(0) && p.absolute.is_some() {
        p.absolute = None;
    }

    if p.group.is_none()
        && let Some(last) = toks.last()
        && toks.len() > title_end
        && marker(last, usize::MAX).is_some()
        && source_of(last).is_none()
        && let Some((_, g)) = last.rsplit_once('-')
        && !g.is_empty()
        && g.chars().all(|c| c.is_alphanumeric())
    {
        p.group = Some(g.to_string());
    }

    p.title = join(&title_tokens);
    p.kind_hint = if p.episode.is_some() || p.absolute.is_some() || p.date.is_some() {
        KindHint::Episode
    } else if p.season.is_some() {
        KindHint::Show
    } else if p.year.is_some() && !p.title.is_empty() {
        KindHint::Movie
    } else {
        KindHint::Unknown
    };
    p
}

fn season_folder(name: &str) -> Option<u32> {
    let l = name.trim().to_lowercase();
    if l == "specials" {
        return Some(0);
    }
    for prefix in ["season", "series"] {
        if let Some(rest) = l.strip_prefix(prefix) {
            return digits(rest.trim().trim_start_matches(['.', '_', '-', ' ']));
        }
    }
    if let Some((s, None)) = parse_season_episode(&l) {
        return Some(s);
    }
    None
}

fn strip_extension(name: &str) -> &str {
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && VIDEO_EXTENSIONS.contains(&ext.to_lowercase().as_str())
    {
        return stem;
    }
    name
}

pub fn parse_release_name(input: &str) -> Parsed {
    let parts: Vec<&str> = input
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let Some((file, dirs)) = parts.split_last() else {
        return Parsed {
            title: fallback_title(input),
            ..Parsed::default()
        };
    };
    let mut p = parse_stem(strip_extension(file));
    let mut show_dir_seen = false;
    for dir in dirs.iter().rev().take(3) {
        if let Some(s) = season_folder(dir) {
            if p.season.is_none() {
                p.season = Some(s);
            }
            continue;
        }
        let d = parse_stem(dir);
        if p.id_hint.is_none() {
            p.id_hint = d.id_hint.clone();
        }
        if show_dir_seen {
            continue;
        }
        show_dir_seen = true;
        let generic = GENERIC_TITLES.contains(&p.title.to_lowercase().as_str());
        if (p.title.is_empty() || generic) && !d.title.is_empty() {
            p.title = d.title.clone();
        }
        if p.year.is_none() && d.title.eq_ignore_ascii_case(&p.title) {
            p.year = d.year;
        }
        if p.year.is_none() && d.year.is_some() && p.season.is_some() {
            p.year = d.year;
        }
    }
    if p.kind_hint == KindHint::Unknown || p.kind_hint == KindHint::Show {
        if p.episode.is_some() || p.absolute.is_some() || p.date.is_some() {
            p.kind_hint = KindHint::Episode;
        } else if p.season.is_some() {
            p.kind_hint = KindHint::Show;
        } else if p.year.is_some() {
            p.kind_hint = KindHint::Movie;
        }
    }
    if p.title.is_empty() {
        p.title = fallback_title(strip_extension(file));
    }
    p
}

fn fallback_title(raw: &str) -> String {
    let t = tokens(raw).join(" ");
    let t = t.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let t = raw.trim();
    if t.is_empty() {
        "Untitled".to_string()
    } else {
        t.to_string()
    }
}
