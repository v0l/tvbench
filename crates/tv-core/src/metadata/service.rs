use serde::{Deserialize, Serialize};

use crate::media::ImageKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    Movie,
    Tv,
}

impl SearchKind {
    pub fn key(self) -> &'static str {
        match self {
            SearchKind::Movie => "movie",
            SearchKind::Tv => "tv",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub service: String,
    pub id: String,
    pub kind: SearchKind,
    pub title: String,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub service: String,
    pub id: String,
    pub title: String,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub runtime_secs: Option<u32>,
    pub rating: Option<f32>,
    pub content_rating: Option<String>,
    pub language: Option<String>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EpisodeMeta {
    pub title: Option<String>,
    pub overview: Option<String>,
    pub runtime_secs: Option<u32>,
    pub rating: Option<f32>,
    pub still_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MetadataError {
    #[error("the key was refused")]
    Unauthorised,
    #[error("not found")]
    NotFound,
    #[error("too many requests")]
    RateLimited { retry_after_secs: Option<u32> },
    #[error("service unreachable")]
    Offline,
    #[error("timed out")]
    Timeout,
    #[error("service error {0}")]
    ServerError(u16),
    #[error("daily request budget used")]
    BudgetSpent,
    #[error("the reply could not be read")]
    Malformed,
    #[error("no key set")]
    NoKey,
    #[error("{0}")]
    Other(String),
}

pub type MetadataResult<T> = Result<T, MetadataError>;

pub trait MetadataService: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn attribution(&self) -> &'static str;
    fn search(
        &self,
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>>;
    fn fetch(&self, kind: SearchKind, id: &str) -> MetadataResult<Metadata>;
    fn episode(&self, show: &str, season: u32, episode: u32) -> MetadataResult<EpisodeMeta>;
    fn image(&self, url: &str, kind: ImageKind) -> MetadataResult<Vec<u8>>;
    fn find_imdb(&self, _kind: SearchKind, _imdb: &str) -> MetadataResult<Option<Candidate>> {
        Ok(None)
    }
    fn test(&self) -> MetadataResult<String>;
}

pub const TMDB: &str = "tmdb";
pub const TVDB: &str = "tvdb";

pub fn service_name(id: &str) -> &'static str {
    match id {
        TMDB => "TMDB",
        TVDB => "TheTVDB",
        _ => "metadata service",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Tmdb,
    Tvdb,
    TmdbThenTvdb,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Off, Mode::Tmdb, Mode::Tvdb, Mode::TmdbThenTvdb];

    pub fn parse(s: &str) -> Mode {
        match s {
            "tmdb" => Mode::Tmdb,
            "tvdb" => Mode::Tvdb,
            "tmdb_then_tvdb" => Mode::TmdbThenTvdb,
            _ => Mode::Off,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Tmdb => "tmdb",
            Mode::Tvdb => "tvdb",
            Mode::TmdbThenTvdb => "tmdb_then_tvdb",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Off => "Off",
            Mode::Tmdb => "TMDB",
            Mode::Tvdb => "TheTVDB",
            Mode::TmdbThenTvdb => "TMDB, then TheTVDB",
        }
    }

    pub fn services(self) -> &'static [&'static str] {
        match self {
            Mode::Off => &[],
            Mode::Tmdb => &[TMDB],
            Mode::Tvdb => &[TVDB],
            Mode::TmdbThenTvdb => &[TMDB, TVDB],
        }
    }

    pub fn next(self) -> Mode {
        let i = Mode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Mode::ALL[(i + 1) % Mode::ALL.len()]
    }
}

pub const TMDB_NOTICE: &str =
    "This product uses the TMDB API but is not endorsed or certified by TMDB.";
pub const TVDB_NOTICE: &str = "Metadata provided by TheTVDB, thetvdb.com. Consider subscribing.";

pub fn notice_of(id: &str) -> &'static str {
    match id {
        TMDB => TMDB_NOTICE,
        TVDB => TVDB_NOTICE,
        _ => "",
    }
}

pub fn secret_ref(service: &str) -> String {
    format!("metadata.{service}")
}

pub fn pin_ref(service: &str) -> String {
    format!("metadata.{service}.pin")
}

#[derive(Debug)]
pub struct TokenBucket {
    capacity: f64,
    tokens: f64,
    per_sec: f64,
    last: f64,
    blocked_until: f64,
}

impl TokenBucket {
    pub fn new(capacity: u32, per_sec: f64) -> TokenBucket {
        TokenBucket {
            capacity: capacity as f64,
            tokens: capacity as f64,
            per_sec,
            last: 0.0,
            blocked_until: 0.0,
        }
    }

    pub fn penalise(&mut self, now: f64, secs: f64) {
        self.blocked_until = self.blocked_until.max(now + secs);
    }

    pub fn wait_needed(&mut self, now: f64) -> f64 {
        if now > self.last {
            self.tokens = (self.tokens + (now - self.last) * self.per_sec).min(self.capacity);
            self.last = now;
        }
        if now < self.blocked_until {
            return self.blocked_until - now;
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return 0.0;
        }
        (1.0 - self.tokens) / self.per_sec
    }
}
