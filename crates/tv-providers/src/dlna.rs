use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use roxmltree::{Document, Node};
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use crate::http::map_err;
use crate::lan;
use crate::paging::paged;

pub const SSDP_ADDR: &str = "239.255.255.250:1900";
pub const SSDP_TARGET: &str = "urn:schemas-upnp-org:device:MediaServer:1";
pub const SSDP_TARGET_DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
pub const NO_LIBRARY: &str = "This device has no media library";
pub const BROWSE_UNANSWERED: &str = "The device did not answer the browse request";
pub const UNREACHABLE: &str = "Cannot reach the device";
pub const DESCRIPTION_UNREADABLE: &str = "The device description could not be read";
const CONTENT_DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
const ROOT: &str = "0";

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub location: String,
}

pub fn search_requests() -> Vec<Vec<u8>> {
    [SSDP_TARGET, SSDP_TARGET_DIRECTORY]
        .iter()
        .map(|st| {
            format!(
                "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_ADDR}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n"
            )
            .into_bytes()
        })
        .collect()
}

pub fn location_of(text: &str, notify_only_alive: bool) -> Option<String> {
    let mut location = None;
    let mut alive = !notify_only_alive;
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "location" => location = Some(v.trim().to_string()),
            "nts" => alive = v.trim() == "ssdp:alive",
            _ => {}
        }
    }
    location.filter(|_| alive)
}

pub fn discover(target: &str, wait: Duration) -> Vec<Found> {
    let Some(addr) = target
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .map(|a: SocketAddr| a)
    else {
        return Vec::new();
    };
    discover_on(&lan::routes(addr), wait)
}

pub fn discover_on(routes: &[lan::Route], wait: Duration) -> Vec<Found> {
    let replies = lan::exchange(
        routes,
        &search_requests(),
        wait,
        Duration::from_millis(300),
        3,
    );
    let mut found: Vec<Found> = Vec::new();
    for r in replies {
        let text = String::from_utf8_lossy(&r.bytes);
        if let Some(location) = location_of(&text, false)
            && !found.iter().any(|f| f.location == location)
        {
            found.push(Found { location });
        }
    }
    found
}

#[derive(Clone, Debug)]
struct Control {
    url: String,
}

pub(crate) fn join_url(location: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    let scheme_end = location.find("://").map(|i| i + 3).unwrap_or(0);
    let host_end = location[scheme_end..]
        .find('/')
        .map(|i| i + scheme_end)
        .unwrap_or(location.len());
    if path.starts_with('/') {
        return format!("{}{}", &location[..host_end], path);
    }
    let dir_end = location.rfind('/').map(|i| i + 1).unwrap_or(location.len());
    let dir_end = dir_end.max(host_end);
    format!("{}{}", &location[..dir_end], path)
}

pub(crate) fn text_of<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.descendants()
        .find(|d| d.is_element() && d.tag_name().name() == name)
        .and_then(|d| d.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn parse_description(location: &str, xml: &str) -> ProviderResult<Control> {
    let doc = Document::parse(xml)
        .map_err(|_| ProviderError::Other(DESCRIPTION_UNREADABLE.to_string()))?;
    let root = doc.root_element();
    let base = text_of(root, "URLBase")
        .map(str::to_string)
        .unwrap_or_else(|| location.to_string());
    let device = root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "device")
        .ok_or_else(|| ProviderError::Other(NO_LIBRARY.to_string()))?;
    for svc in device
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "serviceList")
        .flat_map(|l| l.children())
        .filter(|d| d.is_element() && d.tag_name().name() == "service")
    {
        if text_of(svc, "serviceType").is_some_and(|t| t.contains("ContentDirectory")) {
            let control = text_of(svc, "controlURL")
                .ok_or_else(|| ProviderError::Other(NO_LIBRARY.to_string()))?;
            return Ok(Control {
                url: join_url(&base, control),
            });
        }
    }
    Err(ProviderError::Other(NO_LIBRARY.to_string()))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn envelope(action: &str, args: &[(&str, String)]) -> String {
    let mut body = String::new();
    for (k, v) in args {
        body.push_str(&format!("<{k}>{}</{k}>", escape(v)));
    }
    format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{CONTENT_DIRECTORY}\">{body}</u:{action}></s:Body></s:Envelope>"
    )
}

#[derive(Debug)]
struct Entry {
    id: String,
    parent: String,
    class: String,
    title: String,
    child_count: Option<u32>,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    date: Option<String>,
    art: Option<String>,
    res: Vec<Resource>,
}

#[derive(Debug, Clone)]
struct Resource {
    url: String,
    protocol_info: String,
    duration: Option<u32>,
}

struct Listing {
    entries: Vec<Entry>,
    returned: usize,
    total: Option<usize>,
}

fn parse_duration(s: &str) -> Option<u32> {
    let mut secs = 0.0f64;
    for part in s.split(':') {
        secs = secs * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Some(secs as u32)
}

fn child_text(n: Node<'_, '_>, name: &str) -> Option<String> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn parse_didl(didl: &str) -> ProviderResult<Vec<Entry>> {
    let doc = Document::parse(didl).map_err(|e| ProviderError::Other(e.to_string()))?;
    let mut out = Vec::new();
    for n in doc.root_element().children().filter(|c| c.is_element()) {
        let name = n.tag_name().name();
        if name != "container" && name != "item" {
            continue;
        }
        let Some(id) = n.attribute("id") else {
            continue;
        };
        let res = n
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "res")
            .filter_map(|r| {
                Some(Resource {
                    url: r.text()?.trim().to_string(),
                    protocol_info: r.attribute("protocolInfo").unwrap_or("").to_string(),
                    duration: r.attribute("duration").and_then(parse_duration),
                })
            })
            .filter(|r| !r.url.is_empty())
            .collect();
        out.push(Entry {
            id: id.to_string(),
            parent: n.attribute("parentID").unwrap_or(ROOT).to_string(),
            class: child_text(n, "class").unwrap_or_default(),
            title: child_text(n, "title").unwrap_or_else(|| "Untitled".into()),
            child_count: n.attribute("childCount").and_then(|c| c.parse().ok()),
            artist: child_text(n, "artist").or_else(|| child_text(n, "creator")),
            album: child_text(n, "album"),
            genre: child_text(n, "genre"),
            date: child_text(n, "date"),
            art: child_text(n, "albumArtURI"),
            res,
        });
    }
    Ok(out)
}

fn kind_of(class: &str) -> MediaKind {
    if class.starts_with("object.container.album") {
        MediaKind::Album
    } else if class.starts_with("object.container") {
        MediaKind::Collection
    } else if class.starts_with("object.item.audioItem") {
        MediaKind::Track
    } else if class.starts_with("object.item.videoItem") {
        MediaKind::Movie
    } else if class.starts_with("object.item.imageItem") {
        MediaKind::Photo
    } else {
        MediaKind::Other(class.to_string())
    }
}

enum Where {
    Discover { target: String, wait: Duration },
    Location(String),
}

pub struct Dlna {
    id: String,
    name: String,
    start: String,
    origin: Where,
    agent: ureq::Agent,
    control: Mutex<Option<Control>>,
}

impl Dlna {
    pub fn at(id: &str, name: &str, location: &str) -> Dlna {
        Dlna::new(id, name, Where::Location(location.to_string()))
    }

    pub fn discovering(id: &str, name: &str, target: &str, wait: Duration) -> Dlna {
        Dlna::new(
            id,
            name,
            Where::Discover {
                target: target.to_string(),
                wait,
            },
        )
    }

    pub fn starting_at(mut self, container: &str) -> Dlna {
        if !container.is_empty() {
            self.start = container.to_string();
        }
        self
    }

    fn new(id: &str, name: &str, origin: Where) -> Dlna {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build()
            .into();
        Dlna {
            id: id.to_string(),
            name: name.to_string(),
            start: ROOT.to_string(),
            origin,
            agent,
            control: Mutex::new(None),
        }
    }

    fn describe(&self, location: &str) -> ProviderResult<Control> {
        let mut resp = self.agent.get(location).call().map_err(map_err)?;
        if !resp.status().is_success() {
            return Err(ProviderError::Offline);
        }
        let xml = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        parse_description(location, &xml)
    }

    fn control(&self) -> ProviderResult<Control> {
        if let Some(c) = self.control.lock().unwrap().clone() {
            return Ok(c);
        }
        let c = match &self.origin {
            Where::Location(l) => self.describe(l).map_err(plain)?,
            Where::Discover { target, wait } => {
                let mut last = ProviderError::Offline;
                let mut got = None;
                for f in discover(target, *wait) {
                    match self.describe(&f.location) {
                        Ok(c) => {
                            got = Some(c);
                            break;
                        }
                        Err(e) => last = e,
                    }
                }
                got.ok_or(last)?
            }
        };
        *self.control.lock().unwrap() = Some(c.clone());
        Ok(c)
    }

    fn soap(&self, ctx: &Ctx, action: &str, args: &[(&str, String)]) -> ProviderResult<String> {
        ctx.cancel.check()?;
        let c = self.control()?;
        let body = post_soap(&self.agent, &c.url, action, args)?;
        ctx.cancel.check()?;
        Ok(body)
    }

    fn listing(&self, ctx: &Ctx, action: &str, args: &[(&str, String)]) -> ProviderResult<Listing> {
        let body = self.soap(ctx, action, args)?;
        let doc = Document::parse(&body)
            .map_err(|_| ProviderError::Other(BROWSE_UNANSWERED.to_string()))?;
        let root = doc.root_element();
        let didl = text_of(root, "Result").unwrap_or("");
        let entries = if didl.is_empty() {
            Vec::new()
        } else {
            parse_didl(didl)?
        };
        Ok(Listing {
            returned: text_of(root, "NumberReturned")
                .and_then(|n| n.parse().ok())
                .unwrap_or(entries.len()),
            total: text_of(root, "TotalMatches")
                .and_then(|n| n.parse().ok())
                .filter(|n: &usize| *n > 0 || entries.is_empty()),
            entries,
        })
    }

    fn browse(
        &self,
        ctx: &Ctx,
        object: &str,
        flag: &str,
        start: usize,
        count: usize,
    ) -> ProviderResult<Listing> {
        self.listing(
            ctx,
            "Browse",
            &[
                ("ObjectID", object.to_string()),
                ("BrowseFlag", flag.to_string()),
                ("Filter", "*".into()),
                ("StartingIndex", start.to_string()),
                ("RequestedCount", count.to_string()),
                ("SortCriteria", String::new()),
            ],
        )
    }

    fn children(
        &self,
        ctx: &Ctx,
        object: &str,
        page: &PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let start: usize = match &page.cursor {
            None => 0,
            Some(c) => c.parse().map_err(|_| ProviderError::NotFound)?,
        };
        let l = self.browse(
            ctx,
            object,
            "BrowseDirectChildren",
            start,
            page.limit.max(1),
        )?;
        let items: Vec<MediaItem> = l.entries.iter().filter_map(|e| self.item(e)).collect();
        let end = start + l.returned;
        let more = match l.total {
            Some(t) => end < t && l.returned > 0,
            None => l.returned >= page.limit.max(1),
        };
        Ok(Page {
            items,
            total: l.total,
            next: more.then(|| end.to_string()),
        })
    }

    fn metadata(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Entry> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        self.browse(ctx, &id.id, "BrowseMetadata", 0, 1)?
            .entries
            .into_iter()
            .next()
            .ok_or(ProviderError::NotFound)
    }

    fn item(&self, e: &Entry) -> Option<MediaItem> {
        let kind = kind_of(&e.class);
        if matches!(kind, MediaKind::Other(_)) {
            return None;
        }
        let mut m = MediaItem::new(MediaId::new(&self.id, &e.id), kind.clone(), &e.title);
        m.subtitle = e.artist.clone().or_else(|| e.album.clone());
        m.genres = e.genre.iter().cloned().collect();
        m.year = e
            .date
            .as_deref()
            .and_then(|d| d.get(..4))
            .and_then(|y| y.parse().ok());
        m.runtime_secs = e.res.iter().find_map(|r| r.duration);
        m.child_count = e.child_count;
        if e.parent != ROOT && e.parent != "-1" {
            m.parent = Some(MediaId::new(&self.id, &e.parent));
        }
        m.artwork = vec![Image {
            kind: ImageKind::Poster,
            url: e.art.clone(),
            blurhash: None,
            accent: None,
            size: None,
            seed: fnv(&e.id),
        }];
        Some(m)
    }
}

pub const REFUSED: &str = "The server refused to list its content";

pub fn explain(e: &ProviderError) -> String {
    match e {
        ProviderError::Timeout
        | ProviderError::Refused
        | ProviderError::Offline
        | ProviderError::NameNotFound => UNREACHABLE.to_string(),
        ProviderError::Unauthorised => {
            format!("{REFUSED} (it wants a sign in this app cannot give)")
        }
        ProviderError::Other(m) if is_plain(m) => m.clone(),
        ProviderError::Cancelled => "Cancelled".to_string(),
        _ => BROWSE_UNANSWERED.to_string(),
    }
}

fn is_plain(m: &str) -> bool {
    ["The server", "The device", "This device", "Cannot reach"]
        .iter()
        .any(|p| m.starts_with(p))
}

pub fn is_refusal(e: &ProviderError) -> bool {
    matches!(e, ProviderError::Other(m) if m.starts_with(REFUSED))
}

pub(crate) fn plain(e: ProviderError) -> ProviderError {
    match e {
        ProviderError::Cancelled => e,
        other => ProviderError::Other(explain(&other)),
    }
}

pub(crate) fn post_soap(
    agent: &ureq::Agent,
    url: &str,
    action: &str,
    args: &[(&str, String)],
) -> ProviderResult<String> {
    let mut resp = agent
        .post(url)
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", &format!("\"{CONTENT_DIRECTORY}#{action}\""))
        .send(envelope(action, args))
        .map_err(map_err)?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|_| ProviderError::Other(BROWSE_UNANSWERED.to_string()))?;
    match status {
        200..=299 => Ok(body),
        401 | 403 => Err(ProviderError::Unauthorised),
        429 => Err(ProviderError::RateLimited {
            retry_after_secs: None,
        }),
        500 => Err(fault(&body)),
        _ => Err(ProviderError::Other(BROWSE_UNANSWERED.to_string())),
    }
}

pub(crate) fn browse_probe(
    agent: &ureq::Agent,
    control_url: &str,
    container: &str,
) -> ProviderResult<usize> {
    let body = post_soap(
        agent,
        control_url,
        "Browse",
        &[
            ("ObjectID", container.to_string()),
            ("BrowseFlag", "BrowseDirectChildren".into()),
            ("Filter", "*".into()),
            ("StartingIndex", "0".into()),
            ("RequestedCount", "1".into()),
            ("SortCriteria", String::new()),
        ],
    )?;
    let doc = Document::parse(&body)
        .map_err(|_| ProviderError::Other(BROWSE_UNANSWERED.to_string()))?;
    let answered = doc
        .descendants()
        .any(|n| n.is_element() && n.tag_name().name() == "BrowseResponse");
    if answered {
        Ok(text_of(doc.root_element(), "NumberReturned")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0))
    } else {
        Err(ProviderError::Other(BROWSE_UNANSWERED.to_string()))
    }
}

fn upnp_meaning(code: &str) -> &'static str {
    match code {
        "401" => "invalid action",
        "402" => "invalid arguments",
        "602" => "action not implemented",
        _ => "refused",
    }
}

fn fault(body: &str) -> ProviderError {
    let code = Document::parse(body)
        .ok()
        .and_then(|d| text_of(d.root_element(), "errorCode").map(str::to_string));
    match code.as_deref() {
        Some("701") | Some("710") | Some("720") => ProviderError::NotFound,
        Some(c @ ("401" | "402" | "602")) => ProviderError::Other(format!(
            "{REFUSED} (UPnP error {c}: {})",
            upnp_meaning(c)
        )),
        Some(c) => ProviderError::Other(format!("{REFUSED} (UPnP error {c})")),
        None => ProviderError::Other(BROWSE_UNANSWERED.to_string()),
    }
}

#[async_trait]
impl Provider for Dlna {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        "dlna"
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
        ctx.cancel.check()?;
        let c = self.control().map_err(plain)?;
        browse_probe(&self.agent, &c.url, &self.start).map_err(plain)?;
        Ok(Health::Ok)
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
impl Browse for Dlna {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        let l = self.browse(ctx, &self.start, "BrowseDirectChildren", 0, 200)?;
        Ok(l.entries
            .iter()
            .filter(|e| e.class.starts_with("object.container"))
            .map(|e| Section {
                id: e.id.clone(),
                title: e.title.clone(),
                kind: kind_of(&e.class),
            })
            .collect())
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        self.children(ctx, section, &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        Ok(self
            .sections(ctx)
            .await?
            .into_iter()
            .map(|s| HomeRow {
                id: s.id,
                title: s.title,
                role: RowRole::Collection,
                kind: s.kind,
            })
            .collect())
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        self.children(ctx, row, &page)
    }
}

pub fn server_criteria(q: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for w in q.split_whitespace() {
        let w = w.replace('"', "");
        if w.chars().count() >= 2 && !words.contains(&w) {
            words.push(w);
        }
    }
    let folded = tv_core::text_match::normalize(q);
    for w in folded.split(' ') {
        if w.chars().count() >= 2 && !words.iter().any(|x| x == w) {
            words.push(w.to_string());
        }
    }
    if words.is_empty() {
        words.push(q.replace('"', ""));
    }
    words
        .iter()
        .map(|w| format!("dc:title contains \"{w}\""))
        .collect::<Vec<_>>()
        .join(" or ")
}

#[async_trait]
impl Search for Dlna {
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
        let start: usize = match &page.cursor {
            None => 0,
            Some(c) => c.parse().map_err(|_| ProviderError::NotFound)?,
        };
        let l = match self.listing(
            ctx,
            "Search",
            &[
                ("ContainerID", ROOT.to_string()),
                (
                    "SearchCriteria",
                    server_criteria(q),
                ),
                ("Filter", "*".into()),
                ("StartingIndex", start.to_string()),
                ("RequestedCount", page.limit.max(1).to_string()),
                ("SortCriteria", String::new()),
            ],
        ) {
            Ok(l) => l,
            Err(e) if is_refusal(&e) => return paged(Vec::new(), &page),
            Err(e) => return Err(e),
        };
        let mut items: Vec<MediaItem> = l.entries.iter().filter_map(|e| self.item(e)).collect();
        items = tv_core::text_match::rank(q, items, |i| i.title.as_str(), |i| i.genres.as_slice());
        let end = start + l.returned;
        let more = l.total.is_some_and(|t| end < t) && l.returned > 0;
        Ok(Page {
            items,
            total: l.total,
            next: more.then(|| end.to_string()),
        })
    }
}

#[async_trait]
impl DetailsCap for Dlna {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let e = self.metadata(ctx, id)?;
        let item = self.item(&e).ok_or(ProviderError::NotFound)?;
        let children = if item.kind.has_children() {
            self.children(ctx, &id.id, &PageRequest::first(500))?.items
        } else {
            Vec::new()
        };
        Ok(Details {
            item,
            children,
            similar: Vec::new(),
        })
    }
}

#[async_trait]
impl Playable for Dlna {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        let e = self.metadata(ctx, id)?;
        let kind = kind_of(&e.class);
        if matches!(kind, MediaKind::Other(_)) {
            return Err(ProviderError::NotFound);
        }
        if !kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        let streams: Vec<Stream> = e
            .res
            .iter()
            .filter(|r| r.protocol_info.is_empty() || r.protocol_info.starts_with("http-get"))
            .map(|r| Stream {
                url: r.url.clone(),
                headers: Vec::new(),
                container: r
                    .protocol_info
                    .split(':')
                    .nth(2)
                    .and_then(|m| m.split('/').nth(1))
                    .map(str::to_string),
                audio: Vec::new(),
                subtitles: Vec::new(),
                chapters: Vec::new(),
                resume_secs: 0,
                colour: None,
                live: false,
                audio_only: false,
            })
            .collect();
        if streams.is_empty() {
            return Err(ProviderError::NotFound);
        }
        Ok(streams)
    }
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::dlna_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let name = e.name.clone().unwrap_or_else(|| "Media server".into());
            let p = match &e.url {
                Some(url) => Dlna::at(&e.id, &name, url),
                None => Dlna::discovering(&e.id, &name, SSDP_ADDR, Duration::from_secs(3)),
            };
            let start = e.options.get("container").cloned().unwrap_or_default();
            Ok(Arc::new(p.starting_at(&start)) as Arc<dyn Provider>)
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_control_urls_join_to_the_device() {
        assert_eq!(
            join_url("http://10.0.0.2:8200/rootDesc.xml", "/ctl/ContentDir"),
            "http://10.0.0.2:8200/ctl/ContentDir"
        );
        assert_eq!(
            join_url("http://10.0.0.2:8200/dev/desc.xml", "ctl"),
            "http://10.0.0.2:8200/dev/ctl"
        );
        assert_eq!(join_url("http://h", "http://other/x"), "http://other/x");
    }

    #[test]
    fn durations_parse() {
        assert_eq!(parse_duration("0:03:21.500"), Some(201));
        assert_eq!(parse_duration("bad"), None);
    }

    #[test]
    fn classes_map_to_kinds() {
        assert_eq!(
            kind_of("object.container.album.musicAlbum"),
            MediaKind::Album
        );
        assert_eq!(
            kind_of("object.container.storageFolder"),
            MediaKind::Collection
        );
        assert_eq!(
            kind_of("object.item.audioItem.musicTrack"),
            MediaKind::Track
        );
        assert_eq!(kind_of("object.item.videoItem"), MediaKind::Movie);
    }
}
