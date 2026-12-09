use std::sync::Mutex;
use std::time::Duration;

use tv_core::media::ImageKind;
use tv_core::metadata::{
    Candidate, EpisodeMeta, Metadata, MetadataError, MetadataResult, MetadataService, SearchKind,
    TMDB, TMDB_NOTICE,
};

use crate::metadata_http::{Http, encode, json, text, year_of};

pub const API: &str = "https://api.themoviedb.org/3";
const DEFAULT_IMAGES: &str = "https://image.tmdb.org/t/p/";

pub struct Tmdb {
    base: String,
    key: String,
    language: String,
    http: Http,
    images: Mutex<Option<String>>,
}

impl Tmdb {
    pub fn new(key: &str, language: &str) -> Tmdb {
        Tmdb::with_base(API, key, language, Duration::from_secs(10))
    }

    pub fn with_base(base: &str, key: &str, language: &str, deadline: Duration) -> Tmdb {
        Tmdb {
            base: base.trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
            language: language.to_string(),
            http: {
                let h = Http::new(deadline, 20, 20.0);
                h.hide(key.trim());
                h
            },
            images: Mutex::new(None),
        }
    }

    fn bearer(&self) -> bool {
        self.key.len() > 40 || self.key.starts_with("eyJ")
    }

    fn url(&self, path: &str, params: &[(&str, String)]) -> String {
        let mut u = format!("{}{}?language={}", self.base, path, encode(&self.language));
        for (k, v) in params {
            u.push('&');
            u.push_str(k);
            u.push('=');
            u.push_str(&encode(v));
        }
        if !self.bearer() {
            u.push_str("&api_key=");
            u.push_str(&encode(&self.key));
        }
        u
    }

    fn get(&self, path: &str, params: &[(&str, String)]) -> MetadataResult<serde_json::Value> {
        if self.key.is_empty() {
            return Err(MetadataError::NoKey);
        }
        let url = self.url(path, params);
        let bearer = self.bearer().then_some(self.key.as_str());
        let reply = self.http.get(&url, bearer)?;
        json(&reply.body)
    }

    fn image_base(&self) -> String {
        if let Some(b) = self.images.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return b;
        }
        let found = self
            .get("/configuration", &[])
            .ok()
            .and_then(|v| text(&v["images"], "secure_base_url"));
        let base = found.clone().unwrap_or_else(|| DEFAULT_IMAGES.to_string());
        if found.is_some() {
            *self.images.lock().unwrap_or_else(|e| e.into_inner()) = Some(base.clone());
        }
        base
    }

    fn picture(&self, path: Option<String>, size: &str) -> Option<String> {
        let p = path?;
        Some(format!("{}{}{}", self.image_base(), size, p))
    }

    fn candidate(&self, kind: SearchKind, r: &serde_json::Value) -> Option<Candidate> {
        let id = r.get("id")?.as_i64()?.to_string();
        let (title, date) = match kind {
            SearchKind::Movie => (text(r, "title")?, text(r, "release_date")),
            SearchKind::Tv => (text(r, "name")?, text(r, "first_air_date")),
        };
        Some(Candidate {
            service: TMDB.into(),
            id,
            kind,
            title,
            year: year_of(date.as_deref()),
            overview: text(r, "overview"),
            poster_url: text(r, "poster_path"),
        })
    }
}

fn kind_path(kind: SearchKind) -> &'static str {
    match kind {
        SearchKind::Movie => "movie",
        SearchKind::Tv => "tv",
    }
}

fn certification(v: &serde_json::Value, kind: SearchKind) -> Option<String> {
    match kind {
        SearchKind::Movie => v["release_dates"]["results"]
            .as_array()?
            .iter()
            .find(|c| c["iso_3166_1"] == "US")
            .and_then(|c| c["release_dates"].as_array())
            .and_then(|a| a.iter().find_map(|d| text(d, "certification"))),
        SearchKind::Tv => v["content_ratings"]["results"]
            .as_array()?
            .iter()
            .find(|c| c["iso_3166_1"] == "US")
            .and_then(|c| text(c, "rating")),
    }
}

impl MetadataService for Tmdb {
    fn id(&self) -> &'static str {
        TMDB
    }

    fn name(&self) -> &'static str {
        "TMDB"
    }

    fn attribution(&self) -> &'static str {
        TMDB_NOTICE
    }

    fn search(
        &self,
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        let mut params = vec![("query", title.to_string())];
        if let Some(y) = year {
            let name = match kind {
                SearchKind::Movie => "year",
                SearchKind::Tv => "first_air_date_year",
            };
            params.push((name, y.to_string()));
        }
        let v = self.get(&format!("/search/{}", kind_path(kind)), &params)?;
        let rows = v["results"].as_array().ok_or(MetadataError::Malformed)?;
        let mut out: Vec<Candidate> = rows.iter().filter_map(|r| self.candidate(kind, r)).collect();
        out.truncate(10);
        for c in &mut out {
            c.poster_url = self.picture(c.poster_url.take(), "w185");
        }
        Ok(out)
    }

    fn fetch(&self, kind: SearchKind, id: &str) -> MetadataResult<Metadata> {
        let extra = match kind {
            SearchKind::Movie => "credits,release_dates",
            SearchKind::Tv => "credits,content_ratings",
        };
        let v = self.get(
            &format!("/{}/{}", kind_path(kind), encode(id)),
            &[("append_to_response", extra.to_string())],
        )?;
        let (title, date, runtime) = match kind {
            SearchKind::Movie => (
                text(&v, "title"),
                text(&v, "release_date"),
                v["runtime"].as_u64().map(|m| m as u32 * 60),
            ),
            SearchKind::Tv => (
                text(&v, "name"),
                text(&v, "first_air_date"),
                v["episode_run_time"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|m| m.as_u64())
                    .map(|m| m as u32 * 60),
            ),
        };
        let title = title.ok_or(MetadataError::Malformed)?;
        let genres = v["genres"]
            .as_array()
            .map(|a| a.iter().filter_map(|g| text(g, "name")).collect())
            .unwrap_or_default();
        let cast = v["credits"]["cast"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| text(c, "name")).take(12).collect())
            .unwrap_or_default();
        Ok(Metadata {
            service: TMDB.into(),
            id: id.to_string(),
            title,
            year: year_of(date.as_deref()),
            overview: text(&v, "overview"),
            runtime_secs: runtime.filter(|r| *r > 0),
            rating: v["vote_average"].as_f64().filter(|r| *r > 0.0).map(|r| r as f32),
            content_rating: certification(&v, kind),
            language: text(&v, "original_language"),
            genres,
            cast,
            poster_url: self.picture(text(&v, "poster_path"), "w500"),
            backdrop_url: self.picture(text(&v, "backdrop_path"), "w1280"),
        })
    }

    fn episode(&self, show: &str, season: u32, episode: u32) -> MetadataResult<EpisodeMeta> {
        let v = self.get(
            &format!("/tv/{}/season/{season}/episode/{episode}", encode(show)),
            &[],
        )?;
        Ok(EpisodeMeta {
            title: text(&v, "name"),
            overview: text(&v, "overview"),
            runtime_secs: v["runtime"].as_u64().map(|m| m as u32 * 60),
            rating: v["vote_average"].as_f64().filter(|r| *r > 0.0).map(|r| r as f32),
            still_url: self.picture(text(&v, "still_path"), "w780"),
        })
    }

    fn image(&self, url: &str, _kind: ImageKind) -> MetadataResult<Vec<u8>> {
        self.http.get_bytes(url)
    }

    fn find_imdb(&self, kind: SearchKind, imdb: &str) -> MetadataResult<Option<Candidate>> {
        let v = self.get(
            &format!("/find/{}", encode(imdb)),
            &[("external_source", "imdb_id".to_string())],
        )?;
        let list = match kind {
            SearchKind::Movie => "movie_results",
            SearchKind::Tv => "tv_results",
        };
        Ok(v[list]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|r| self.candidate(kind, r)))
    }

    fn test(&self) -> MetadataResult<String> {
        let v = self.get("/configuration", &[])?;
        if v["images"].is_null() {
            return Err(MetadataError::Malformed);
        }
        let sample = self.search(SearchKind::Movie, "Copper Tide", Some(1982))?;
        Ok(format!(
            "Key accepted, sample lookup found {} result{}",
            sample.len(),
            if sample.len() == 1 { "" } else { "s" }
        ))
    }
}
