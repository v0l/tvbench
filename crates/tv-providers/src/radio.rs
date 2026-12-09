use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::Value;
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use crate::http::{agent, map_err};
use crate::paging::paged;

const DIRECTORY_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub key: String,
    pub name: String,
    pub url: String,
    pub genres: Vec<String>,
    pub country: Option<String>,
    pub favicon: Option<String>,
    pub codec: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File(PathBuf),
    Directory(String),
}

pub struct Radio {
    id: String,
    name: String,
    source: Source,
    agent: ureq::Agent,
    seen: Mutex<HashMap<String, Station>>,
    listing: Mutex<Option<Vec<Station>>>,
    filters: String,
}

fn attr(header: &str, name: &str) -> Option<String> {
    let open = format!("{name}=\"");
    let a = header.find(&open)? + open.len();
    let b = header[a..].find('"')? + a;
    let v = header[a..b].trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

fn station(name: &str, url: &str, genres: Vec<String>, favicon: Option<String>) -> Station {
    Station {
        key: format!("{:016x}", fnv(url)),
        name: name.trim().to_string(),
        url: url.trim().to_string(),
        genres,
        country: None,
        favicon,
        codec: None,
    }
}

fn is_stream_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

pub fn parse_station_list(text: &str) -> Vec<Station> {
    let mut out = Vec::new();
    let mut pending: Option<(String, Vec<String>, Option<String>)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let name = rest
                .rsplit_once(',')
                .map(|(_, n)| n.trim().to_string())
                .unwrap_or_default();
            let genres = attr(rest, "group-title").into_iter().collect();
            pending = Some((name, genres, attr(rest, "tvg-logo")));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if is_stream_url(line) {
            let (name, genres, logo) = pending.take().unwrap_or_default();
            let name = if name.is_empty() {
                line.to_string()
            } else {
                name
            };
            out.push(station(&name, line, genres, logo));
            continue;
        }
        let mut parts = line.split('|').map(str::trim);
        let (Some(name), Some(url)) = (parts.next(), parts.next()) else {
            continue;
        };
        if name.is_empty() || !is_stream_url(url) {
            continue;
        }
        let genres = parts
            .next()
            .map(|g| {
                g.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        out.push(station(name, url, genres, None));
    }
    out
}

fn from_directory(v: &Value) -> Option<Station> {
    let key = v["stationuuid"].as_str()?;
    let url = v["url_resolved"]
        .as_str()
        .filter(|u| !u.is_empty())
        .or(v["url"].as_str())?;
    if !is_stream_url(url) {
        return None;
    }
    let name = v["name"].as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(Station {
        key: key.to_string(),
        name: name.to_string(),
        url: url.to_string(),
        genres: v["tags"]
            .as_str()
            .map(|t| {
                t.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(4)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        country: v["country"]
            .as_str()
            .filter(|c| !c.is_empty())
            .map(str::to_string),
        favicon: v["favicon"]
            .as_str()
            .filter(|f| is_stream_url(f))
            .map(str::to_string),
        codec: v["codec"]
            .as_str()
            .filter(|c| !c.is_empty())
            .map(|c| c.to_lowercase()),
    })
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Radio {
    pub fn from_file(id: &str, name: &str, path: impl Into<PathBuf>) -> Radio {
        Radio::new(id, name, Source::File(path.into()))
    }

    pub fn from_directory(id: &str, name: &str, base: &str) -> Radio {
        Radio::new(
            id,
            name,
            Source::Directory(base.trim_end_matches('/').to_string()),
        )
    }

    pub fn with_filters(mut self, country: &str, language: &str) -> Radio {
        if !country.is_empty() {
            self.filters
                .push_str(&format!("&countrycode={}", encode(country)));
        }
        if !language.is_empty() {
            self.filters
                .push_str(&format!("&language={}", encode(language)));
        }
        self
    }

    fn new(id: &str, name: &str, source: Source) -> Radio {
        Radio {
            id: id.to_string(),
            name: name.to_string(),
            source,
            agent: agent(),
            seen: Mutex::new(HashMap::new()),
            listing: Mutex::new(None),
            filters: String::new(),
        }
    }

    fn fetch(&self, base: &str, path: &str) -> ProviderResult<Vec<Station>> {
        let mut resp = self
            .agent
            .get(&format!("{base}{path}"))
            .header("User-Agent", "tvbench")
            .call()
            .map_err(map_err)?;
        let v: Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let stations: Vec<Station> = v
            .as_array()
            .map(|a| a.iter().filter_map(from_directory).collect())
            .unwrap_or_default();
        let mut seen = self.seen.lock().unwrap();
        for s in &stations {
            seen.insert(s.key.clone(), s.clone());
        }
        Ok(stations)
    }

    fn all(&self, ctx: &Ctx) -> ProviderResult<Vec<Station>> {
        ctx.cancel.check()?;
        match &self.source {
            Source::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|_| ProviderError::Offline)?;
                let list = parse_station_list(&text);
                let mut seen = self.seen.lock().unwrap();
                for s in &list {
                    seen.insert(s.key.clone(), s.clone());
                }
                Ok(list)
            }
            Source::Directory(base) => {
                if let Some(l) = self.listing.lock().unwrap().clone() {
                    return Ok(l);
                }
                let list = self.fetch(
                    base,
                    &format!(
                        "/json/stations/search?limit={DIRECTORY_LIMIT}&order=votes&reverse=true&hidebroken=true{}",
                        self.filters
                    ),
                )?;
                *self.listing.lock().unwrap() = Some(list.clone());
                Ok(list)
            }
        }
    }

    fn item(&self, s: &Station) -> MediaItem {
        let mut m = MediaItem::new(MediaId::new(&self.id, &s.key), MediaKind::Music, &s.name);
        m.genres = s.genres.clone();
        m.subtitle = s.country.clone().or_else(|| s.genres.first().cloned());
        m.audio = Vec::new();
        m.artwork = vec![Image {
            kind: ImageKind::Poster,
            url: s.favicon.clone(),
            blurhash: None,
            accent: None,
            size: None,
            seed: fnv(&s.key),
        }];
        m
    }

    fn find(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Station> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        if let Some(s) = self.seen.lock().unwrap().get(&id.id) {
            return Ok(s.clone());
        }
        if let Source::Directory(base) = &self.source {
            ctx.cancel.check()?;
            let found = self.fetch(base, &format!("/json/stations/byuuid/{}", encode(&id.id)))?;
            if let Some(s) = found.into_iter().find(|s| s.key == id.id) {
                return Ok(s);
            }
        } else {
            self.all(ctx)?;
            if let Some(s) = self.seen.lock().unwrap().get(&id.id) {
                return Ok(s.clone());
            }
        }
        Err(ProviderError::NotFound)
    }
}

#[async_trait]
impl Provider for Radio {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        "radio"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
        ]
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        self.all(ctx).map(|_| Health::Ok)
    }

    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn search(&self) -> Option<&dyn Search> {
        Some(self)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Some(self)
    }
    fn playable(&self) -> Option<&dyn Playable> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Radio {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        Ok(vec![Section {
            id: "stations".into(),
            title: "Radio stations".into(),
            kind: MediaKind::Music,
        }])
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        if section != "stations" {
            return Err(ProviderError::NotFound);
        }
        let items = self.all(ctx)?.iter().map(|s| self.item(s)).collect();
        paged(items, &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        Ok(vec![HomeRow {
            id: "stations".into(),
            title: "Radio stations".into(),
            role: RowRole::Collection,
            kind: MediaKind::Music,
        }])
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        self.section_items(ctx, row, page).await
    }
}

#[async_trait]
impl Search for Radio {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let q = query.trim();
        if q.is_empty() {
            return paged(Vec::new(), &page);
        }
        let stations = match &self.source {
            Source::File(_) => self.all(ctx)?,
            Source::Directory(base) => {
                ctx.cancel.check()?;
                self.fetch(
                    base,
                    &format!(
                        "/json/stations/search?limit={DIRECTORY_LIMIT}&order=votes&reverse=true&hidebroken=true{}&name={}",
                        self.filters,
                        encode(&q.to_lowercase())
                    ),
                )?
            }
        };
        let hits = tv_core::text_match::rank(
            q,
            stations.iter(),
            |s| s.name.as_str(),
            |s| s.genres.as_slice(),
        )
        .into_iter()
        .map(|s| self.item(s))
        .collect();
        paged(hits, &page)
    }

    async fn names(&self, ctx: &Ctx) -> Vec<String> {
        match &self.source {
            Source::File(_) => self
                .all(ctx)
                .map(|v| v.into_iter().map(|s| s.name).collect())
                .unwrap_or_default(),
            Source::Directory(_) => Vec::new(),
        }
    }
}

#[async_trait]
impl DetailsCap for Radio {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let s = self.find(ctx, id)?;
        Ok(Details {
            item: self.item(&s),
            children: Vec::new(),
            similar: Vec::new(),
        })
    }
}

#[async_trait]
impl Playable for Radio {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        let s = self.find(ctx, id)?;
        Ok(vec![Stream {
            url: s.url,
            headers: Vec::new(),
            container: s.codec,
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs: 0,
            colour: None,
            live: false,
            audio_only: false,
        }])
    }
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::radio_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let name = e.name.clone().unwrap_or_else(|| "Radio".into());
            let opt = |k: &str| e.options.get(k).cloned().unwrap_or_default();
            let radio = match (&e.path, &e.url) {
                (Some(path), _) => Radio::from_file(&e.id, &name, path),
                (None, Some(url)) => Radio::from_directory(&e.id, &name, url)
                    .with_filters(&opt("country"), &opt("language")),
                (None, None) => {
                    return Err(ProviderError::Other(
                        "radio needs a path to a station list or the url of a radio-browser server"
                            .into(),
                    ));
                }
            };
            Ok(Arc::new(radio) as Arc<dyn Provider>)
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_and_plain_lines_parse() {
        let text = "#EXTM3U\n#EXTINF:-1 group-title=\"Jazz\" tvg-logo=\"http://x/l.png\",Night Jazz\nhttp://a/stream\nCalm | https://b/s | Ambient, Chill\nbroken line\nNoUrl | ftp://x\n";
        let v = parse_station_list(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "Night Jazz");
        assert_eq!(v[0].genres, vec!["Jazz".to_string()]);
        assert_eq!(v[0].favicon.as_deref(), Some("http://x/l.png"));
        assert_eq!(
            v[1].genres,
            vec!["Ambient".to_string(), "Chill".to_string()]
        );
    }
}
