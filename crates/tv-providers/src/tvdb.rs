use std::sync::Mutex;
use std::time::Duration;

use tv_core::media::ImageKind;
use tv_core::metadata::{
    Candidate, EpisodeMeta, Metadata, MetadataError, MetadataResult, MetadataService, SearchKind,
    TVDB, TVDB_NOTICE,
};

use crate::metadata_http::{Http, encode, json, text, year_of};

pub const API: &str = "https://api4.thetvdb.com/v4";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeasonType {
    #[default]
    Default,
    Dvd,
    Absolute,
}

impl SeasonType {
    pub fn path(self) -> &'static str {
        match self {
            SeasonType::Default => "default",
            SeasonType::Dvd => "dvd",
            SeasonType::Absolute => "absolute",
        }
    }
}

pub struct Tvdb {
    base: String,
    key: String,
    pin: String,
    http: Http,
    token: Mutex<Option<String>>,
    pub season_type: SeasonType,
}

impl Tvdb {
    pub fn new(key: &str, pin: &str) -> Tvdb {
        Tvdb::with_base(API, key, pin, Duration::from_secs(10))
    }

    pub fn with_base(base: &str, key: &str, pin: &str, deadline: Duration) -> Tvdb {
        Tvdb {
            base: base.trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
            pin: pin.trim().to_string(),
            http: {
                let h = Http::new(deadline, 10, 10.0);
                h.hide(key.trim());
                h
            },
            token: Mutex::new(None),
            season_type: SeasonType::Default,
        }
    }

    pub fn with_season_type(mut self, t: SeasonType) -> Tvdb {
        self.season_type = t;
        self
    }

    fn login(&self) -> MetadataResult<String> {
        if self.key.is_empty() {
            return Err(MetadataError::NoKey);
        }
        let mut body = serde_json::json!({ "apikey": self.key });
        if !self.pin.is_empty() {
            body["pin"] = serde_json::Value::String(self.pin.clone());
        }
        let reply = self
            .http
            .post_json(&format!("{}/login", self.base), &body.to_string())?;
        let v = json(&reply.body)?;
        let token = text(&v["data"], "token").ok_or(MetadataError::Malformed)?;
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = Some(token.clone());
        Ok(token)
    }

    fn token(&self) -> MetadataResult<String> {
        if let Some(t) = self.token.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Ok(t);
        }
        self.login()
    }

    fn get(&self, path: &str, params: &[(&str, String)]) -> MetadataResult<serde_json::Value> {
        let mut url = format!("{}{}", self.base, path);
        for (i, (k, v)) in params.iter().enumerate() {
            url.push(if i == 0 { '?' } else { '&' });
            url.push_str(k);
            url.push('=');
            url.push_str(&encode(v));
        }
        let token = self.token()?;
        match self.http.get(&url, Some(&token)) {
            Err(MetadataError::Unauthorised) => {
                *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let fresh = self.login()?;
                json(&self.http.get(&url, Some(&fresh))?.body)
            }
            Err(e) => Err(e),
            Ok(r) => json(&r.body),
        }
    }
}

fn type_name(kind: SearchKind) -> &'static str {
    match kind {
        SearchKind::Movie => "movie",
        SearchKind::Tv => "series",
    }
}

fn path_name(kind: SearchKind) -> &'static str {
    match kind {
        SearchKind::Movie => "movies",
        SearchKind::Tv => "series",
    }
}

fn artwork_of(v: &serde_json::Value, kinds: &[u64]) -> Option<String> {
    let list = v["artworks"].as_array()?;
    let mut best: Option<(&serde_json::Value, i64)> = None;
    for a in list {
        let t = a["type"].as_u64()?;
        if !kinds.contains(&t) {
            continue;
        }
        let score = a["score"].as_i64().unwrap_or(0);
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((a, score));
        }
    }
    best.and_then(|(a, _)| text(a, "image"))
}

impl MetadataService for Tvdb {
    fn id(&self) -> &'static str {
        TVDB
    }

    fn name(&self) -> &'static str {
        "TheTVDB"
    }

    fn attribution(&self) -> &'static str {
        TVDB_NOTICE
    }

    fn search(
        &self,
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        let mut params = vec![
            ("query", title.to_string()),
            ("type", type_name(kind).to_string()),
        ];
        if let Some(y) = year {
            params.push(("year", y.to_string()));
        }
        let v = self.get("/search", &params)?;
        let rows = v["data"].as_array().ok_or(MetadataError::Malformed)?;
        let mut out = Vec::new();
        for r in rows {
            let id = text(r, "tvdb_id").or_else(|| {
                r.get("tvdb_id")
                    .and_then(|x| x.as_i64())
                    .map(|n| n.to_string())
            });
            let (Some(id), Some(name)) = (id, text(r, "name")) else {
                continue;
            };
            out.push(Candidate {
                service: TVDB.into(),
                id,
                kind,
                title: name,
                year: text(r, "year").and_then(|y| y.parse().ok()),
                overview: text(r, "overview"),
                poster_url: text(r, "image_url").or_else(|| text(r, "thumbnail")),
            });
        }
        out.truncate(10);
        Ok(out)
    }

    fn fetch(&self, kind: SearchKind, id: &str) -> MetadataResult<Metadata> {
        let v = self.get(
            &format!("/{}/{}/extended", path_name(kind), encode(id)),
            &[("meta", "translations".to_string()), ("short", "false".to_string())],
        )?;
        let d = &v["data"];
        let title = text(d, "name").ok_or(MetadataError::Malformed)?;
        let year = match kind {
            SearchKind::Movie => text(d, "year").and_then(|y| y.parse().ok()),
            SearchKind::Tv => year_of(text(d, "firstAired").as_deref()),
        };
        let genres = d["genres"]
            .as_array()
            .map(|a| a.iter().filter_map(|g| text(g, "name")).collect())
            .unwrap_or_default();
        let cast = d["characters"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|c| c["peopleType"] == "Actor")
                    .filter_map(|c| text(c, "personName"))
                    .take(12)
                    .collect()
            })
            .unwrap_or_default();
        let (poster_kinds, backdrop_kinds): (&[u64], &[u64]) = match kind {
            SearchKind::Movie => (&[14], &[15]),
            SearchKind::Tv => (&[2], &[3]),
        };
        let runtime = d["runtime"]
            .as_u64()
            .or_else(|| d["averageRuntime"].as_u64())
            .map(|m| m as u32 * 60)
            .filter(|r| *r > 0);
        Ok(Metadata {
            service: TVDB.into(),
            id: id.to_string(),
            title,
            year,
            overview: text(d, "overview"),
            runtime_secs: runtime,
            rating: None,
            content_rating: d["contentRatings"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|c| text(c, "name")),
            language: text(d, "originalLanguage"),
            genres,
            cast,
            poster_url: artwork_of(d, poster_kinds).or_else(|| text(d, "image")),
            backdrop_url: artwork_of(d, backdrop_kinds),
        })
    }

    fn episode(&self, show: &str, season: u32, episode: u32) -> MetadataResult<EpisodeMeta> {
        let (season_arg, episode_arg) = match self.season_type {
            SeasonType::Absolute => (None, episode),
            _ => (Some(season), episode),
        };
        let mut params = Vec::new();
        if let Some(s) = season_arg {
            params.push(("season", s.to_string()));
        }
        params.push(("episodeNumber", episode_arg.to_string()));
        let v = self.get(
            &format!("/series/{}/episodes/{}", encode(show), self.season_type.path()),
            &params,
        )?;
        let e = v["data"]["episodes"]
            .as_array()
            .and_then(|a| {
                a.iter().find(|e| match self.season_type {
                    SeasonType::Absolute => e["number"].as_u64() == Some(episode as u64),
                    _ => {
                        e["seasonNumber"].as_u64() == Some(season as u64)
                            && e["number"].as_u64() == Some(episode as u64)
                    }
                })
            })
            .ok_or(MetadataError::NotFound)?;
        Ok(EpisodeMeta {
            title: text(e, "name"),
            overview: text(e, "overview"),
            runtime_secs: e["runtime"].as_u64().map(|m| m as u32 * 60).filter(|r| *r > 0),
            rating: None,
            still_url: text(e, "image"),
        })
    }

    fn image(&self, url: &str, _kind: ImageKind) -> MetadataResult<Vec<u8>> {
        self.http.get_bytes(url)
    }

    fn find_imdb(&self, kind: SearchKind, imdb: &str) -> MetadataResult<Option<Candidate>> {
        let v = self.get(&format!("/search/remoteid/{}", encode(imdb)), &[])?;
        let want = match kind {
            SearchKind::Movie => "movie",
            SearchKind::Tv => "series",
        };
        Ok(v["data"].as_array().and_then(|a| {
            a.iter().find_map(|r| {
                let node = &r[want];
                let id = node["id"].as_i64()?.to_string();
                Some(Candidate {
                    service: TVDB.into(),
                    id,
                    kind,
                    title: text(node, "name")?,
                    year: text(node, "year").and_then(|y| y.parse().ok()),
                    overview: text(node, "overview"),
                    poster_url: text(node, "image"),
                })
            })
        }))
    }

    fn test(&self) -> MetadataResult<String> {
        self.login()?;
        let sample = self.search(SearchKind::Tv, "Lamp Keepers", Some(2005))?;
        Ok(format!(
            "Key accepted, sample lookup found {} result{}",
            sample.len(),
            if sample.len() == 1 { "" } else { "s" }
        ))
    }
}
