use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::DateTime;
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use crate::http::{agent_with_deadline, map_err};
use crate::paging::paged;

const GUIDE_TTL: Duration = Duration::from_secs(600);
const GUIDE_DEADLINE: Duration = Duration::from_secs(60);

pub const PLAYLIST_CAP: u64 = 8 * 1024 * 1024;
pub const GUIDE_CAP: u64 = 128 * 1024 * 1024;

fn mib(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveChannel {
    pub key: String,
    pub name: String,
    pub url: String,
    pub epg_id: Option<String>,
    pub number: Option<String>,
    pub group: Option<String>,
    pub logo: Option<String>,
}

fn attr(header: &str, name: &str) -> Option<String> {
    let open = format!("{name}=\"");
    let a = header.find(&open)? + open.len();
    let b = header[a..].find('"')? + a;
    let v = header[a..b].trim();
    (!v.is_empty()).then(|| v.to_string())
}

pub fn parse_playlist(text: &str) -> Vec<LiveChannel> {
    let mut out = Vec::new();
    let mut pending: Option<LiveChannel> = None;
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
            pending = Some(LiveChannel {
                key: String::new(),
                name,
                url: String::new(),
                epg_id: attr(rest, "tvg-id"),
                number: attr(rest, "tvg-chno"),
                group: attr(rest, "group-title"),
                logo: attr(rest, "tvg-logo"),
            });
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") {
            let mut c = pending.take().unwrap_or_else(|| LiveChannel {
                key: String::new(),
                name: line.to_string(),
                url: String::new(),
                epg_id: None,
                number: None,
                group: None,
                logo: None,
            });
            if c.name.is_empty() {
                c.name = line.to_string();
            }
            c.url = line.to_string();
            c.key = format!("{:016x}", fnv(line));
            out.push(c);
        }
    }
    out
}

fn xmltv_time(s: &str) -> Option<i64> {
    DateTime::parse_from_str(s.trim(), "%Y%m%d%H%M%S %z")
        .or_else(|_| DateTime::parse_from_str(&format!("{} +0000", s.trim()), "%Y%m%d%H%M%S %z"))
        .ok()
        .map(|t| t.timestamp())
}

pub fn parse_xmltv(text: &str) -> HashMap<String, Vec<(i64, i64, String)>> {
    let mut out: HashMap<String, Vec<(i64, i64, String)>> = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    ) else {
        return out;
    };
    for p in doc.descendants().filter(|n| n.has_tag_name("programme")) {
        let (Some(channel), Some(start), Some(stop)) = (
            p.attribute("channel"),
            p.attribute("start").and_then(xmltv_time),
            p.attribute("stop").and_then(xmltv_time),
        ) else {
            continue;
        };
        let title = clean_text(
            p.children()
                .find(|n| n.has_tag_name("title"))
                .and_then(|n| n.text())
                .unwrap_or(""),
        );
        if title.is_empty() || stop <= start {
            continue;
        }
        out.entry(channel.to_string())
            .or_default()
            .push((start, stop, title));
    }
    for v in out.values_mut() {
        v.sort_by_key(|p| p.0);
    }
    out
}

fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

type GuideData = HashMap<String, Vec<(i64, i64, String)>>;

pub struct Iptv {
    id: String,
    name: String,
    playlist: String,
    guide: Option<String>,
    agent: ureq::Agent,
    channels: Mutex<Option<Vec<LiveChannel>>>,
    guide_cache: Mutex<Option<(Instant, GuideData)>>,
}

impl Iptv {
    pub fn new(id: &str, name: &str, playlist: &str, guide: Option<&str>) -> Iptv {
        Iptv {
            id: id.to_string(),
            name: name.to_string(),
            playlist: playlist.to_string(),
            guide: guide.map(str::to_string),
            agent: agent_with_deadline(GUIDE_DEADLINE),
            channels: Mutex::new(None),
            guide_cache: Mutex::new(None),
        }
    }

    pub fn with_deadline(mut self, deadline: Duration) -> Iptv {
        self.agent = agent_with_deadline(deadline);
        self
    }

    fn read(&self, source: &str, what: &str, cap: u64) -> ProviderResult<String> {
        let too_big = || {
            ProviderError::Other(format!(
                "the {what} is larger than {} MiB, so it was not loaded",
                mib(cap)
            ))
        };
        if source.starts_with("http://") || source.starts_with("https://") {
            let mut resp = self.agent.get(source).call().map_err(map_err)?;
            return resp
                .body_mut()
                .with_config()
                .limit(cap)
                .read_to_string()
                .map_err(|e| match e {
                    ureq::Error::BodyExceedsLimit(_) => too_big(),
                    other => map_err(other),
                });
        }
        let file = std::fs::File::open(source).map_err(|_| ProviderError::Offline)?;
        let mut text = String::new();
        file.take(cap + 1)
            .read_to_string(&mut text)
            .map_err(|_| ProviderError::Offline)?;
        if text.len() as u64 > cap {
            return Err(too_big());
        }
        Ok(text)
    }

    fn all(&self, ctx: &Ctx) -> ProviderResult<Vec<LiveChannel>> {
        ctx.cancel.check()?;
        if let Some(c) = self.channels.lock().unwrap().clone() {
            return Ok(c);
        }
        let list = parse_playlist(&self.read(&self.playlist, "playlist", PLAYLIST_CAP)?);
        *self.channels.lock().unwrap() = Some(list.clone());
        Ok(list)
    }

    fn guide_data(&self, ctx: &Ctx) -> ProviderResult<GuideData> {
        ctx.cancel.check()?;
        if let Some((at, g)) = self.guide_cache.lock().unwrap().as_ref()
            && at.elapsed() < GUIDE_TTL
        {
            return Ok(g.clone());
        }
        let Some(source) = &self.guide else {
            return Ok(HashMap::new());
        };
        let data = parse_xmltv(&self.read(source, "guide", GUIDE_CAP)?);
        *self.guide_cache.lock().unwrap() = Some((Instant::now(), data.clone()));
        Ok(data)
    }

    fn item(&self, c: &LiveChannel) -> MediaItem {
        let mut m = MediaItem::new(MediaId::new(&self.id, &c.key), MediaKind::Channel, &c.name);
        m.subtitle = c
            .number
            .as_ref()
            .map(|n| format!("Channel {n}"))
            .or_else(|| c.group.clone());
        m.live = true;
        m.artwork = vec![Image {
            kind: ImageKind::Poster,
            url: c.logo.clone(),
            blurhash: None,
            accent: None,
            seed: fnv(&c.key),
            size: None,
        }];
        m
    }

    fn find(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<LiveChannel> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        self.all(ctx)?
            .into_iter()
            .find(|c| c.key == id.id)
            .ok_or(ProviderError::NotFound)
    }
}

#[async_trait]
impl Provider for Iptv {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        "live"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
            Capability::Live,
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
    fn live(&self) -> Option<&dyn Live> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Iptv {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        Ok(vec![Section {
            id: "live".into(),
            title: "Live TV".into(),
            kind: MediaKind::Channel,
        }])
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        if section != "live" {
            return Err(ProviderError::NotFound);
        }
        paged(self.all(ctx)?.iter().map(|c| self.item(c)).collect(), &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        Ok(vec![HomeRow {
            id: "live".into(),
            title: "Live TV".into(),
            role: RowRole::Collection,
            kind: MediaKind::Channel,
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
impl Search for Iptv {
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
        let hits = tv_core::text_match::rank(q, self.all(ctx)?, |c| c.name.as_str(), |_| &[])
            .iter()
            .map(|c| self.item(c))
            .collect();
        paged(hits, &page)
    }

    async fn names(&self, ctx: &Ctx) -> Vec<String> {
        self.all(ctx)
            .map(|v| v.into_iter().map(|c| c.name).collect())
            .unwrap_or_default()
    }
}

#[async_trait]
impl DetailsCap for Iptv {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let c = self.find(ctx, id)?;
        Ok(Details {
            item: self.item(&c),
            children: Vec::new(),
            similar: Vec::new(),
        })
    }
}

#[async_trait]
impl Playable for Iptv {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        let c = self.find(ctx, id)?;
        Ok(vec![Stream {
            url: c.url,
            headers: Vec::new(),
            container: Some("mpegts".into()),
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs: 0,
            live: true,
            audio_only: false,
            colour: None,
        }])
    }
}

#[async_trait]
impl Live for Iptv {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>> {
        Ok(self
            .all(ctx)?
            .iter()
            .map(|c| Channel {
                item: self.item(c),
                number: c.number.clone(),
                tuned_to: None,
                    radio: false,
                    lcn: None,
                    bouquets: Vec::new(),
                    hd: false,
            })
            .collect())
    }

    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>> {
        let c = self.find(ctx, channel)?;
        let Some(epg_id) = c.epg_id else {
            return Ok(Vec::new());
        };
        Ok(self
            .guide_data(ctx)?
            .get(&epg_id)
            .map(|v| {
                v.iter()
                    .map(|(start, stop, title)| {
                        Programme::new(channel.clone(), title.clone(), *start, *stop)
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

fn stored_or(c: &BuildContext<'_>, slot: &str, shown: String) -> String {
    c.credentials
        .get(&format!("{}.{slot}", c.entry.id))
        .filter(|full| tv_core::redact::host_only(full) == shown)
        .unwrap_or(shown)
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::iptv_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let playlist = e.url.clone().ok_or(ProviderError::Other(
                "iptv needs url set to an M3U playlist address or file path".into(),
            ))?;
            let guide = e.path.clone().map(|g| stored_or(c, "path", g));
            let playlist = stored_or(c, "url", playlist);
            let name = e.name.clone().unwrap_or_else(|| "Live TV".into());
            Ok(Arc::new(Iptv::new(&e.id, &name, &playlist, guide.as_deref())) as Arc<dyn Provider>)
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_carries_epg_id_number_group_and_logo() {
        let text = "#EXTM3U\n#EXTINF:-1 tvg-id=\"a.1\" tvg-chno=\"7\" group-title=\"tv\" tvg-logo=\"http://x/l.png\",One\nhttp://h/1\n#EXTINF:-1,Two\nhttp://h/2\nnot a url\n";
        let v = parse_playlist(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].epg_id.as_deref(), Some("a.1"));
        assert_eq!(v[0].number.as_deref(), Some("7"));
        assert_eq!(v[0].group.as_deref(), Some("tv"));
        assert_eq!(v[0].logo.as_deref(), Some("http://x/l.png"));
        assert_eq!(v[1].epg_id, None);
        assert_ne!(v[0].key, v[1].key);
    }

    #[test]
    fn dvb_control_codes_in_xmltv_titles_are_dropped() {
        let xml = "<tv><programme start=\"20261208100000 +0000\" stop=\"20261208103000 +0000\" channel=\"a.1\"><title>\u{86}BBC News\u{87}</title></programme></tv>";
        let g = parse_xmltv(xml);
        assert_eq!(g["a.1"][0].2, "BBC News");
    }

    #[test]
    fn xmltv_times_honour_the_offset_and_are_sorted() {
        let xml = r#"<tv><programme start="20261208113000 +0100" stop="20261208120000 +0100" channel="a.1"><title>Late</title></programme>
<programme start="20261208100000 +0000" stop="20261208103000 +0000" channel="a.1"><title>Early</title></programme>
<programme start="20261208100000 +0000" stop="20261208090000 +0000" channel="a.1"><title>Backwards</title></programme></tv>"#;
        let g = parse_xmltv(xml);
        let a = &g["a.1"];
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].2, "Early");
        assert_eq!(a[1].2, "Late");
        assert_eq!(a[1].0 - a[0].0, 1800);
    }
}
