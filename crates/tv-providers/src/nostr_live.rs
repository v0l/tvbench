use std::collections::HashMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use nostr::nips::nip01::{Coordinate, Metadata};
use nostr::nips::nip19::{FromBech32, Nip19Coordinate, ToBech32};
use nostr::nips::nip53::{LiveEvent, LiveEventStatus};
use nostr::prelude::{
    ClientMessage, Event, Filter, Kind, PublicKey, RelayMessage, SubscriptionId, Timestamp,
};
use tungstenite::Message;
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use crate::paging::paged;

pub const NIP53_STALE_AFTER: Duration = Duration::from_secs(3600);
const REFRESH_AFTER: Duration = Duration::from_secs(30);
const ROW: &str = "live";
const ROW_TITLE: &str = "Live on Nostr";
const CONTENT_WARNING: &str = "content-warning";
const STREAMING: &str = "streaming";
const HOST_ROLE: &str = "host";

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

fn wall_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveStream {
    pub key: String,
    pub title: String,
    pub summary: Option<String>,
    pub image: Option<String>,
    pub url: String,
    pub host: PublicKey,
    pub viewers: Option<u64>,
    pub tags: Vec<String>,
    pub sensitive: bool,
    pub updated: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    BadSignature,
    NotLive,
    Stale,
    NoAddress,
    NotPlayable(String),
    Unreadable,
}

pub fn coordinate_key(event: &Event) -> Option<String> {
    let d = event.tags.identifier()?;
    Nip19Coordinate {
        coordinate: Coordinate::new(event.kind, event.pubkey).identifier(d),
        relays: Vec::new(),
    }
    .to_bech32()
    .ok()
}

fn host_of(event: &Event) -> PublicKey {
    event
        .tags
        .iter()
        .find_map(|t| match t.as_slice() {
            [name, key, _, role, ..] if name == "p" && role.eq_ignore_ascii_case(HOST_ROLE) => {
                PublicKey::parse(key).ok()
            }
            _ => None,
        })
        .unwrap_or(event.pubkey)
}

pub fn stream_of(event: &Event, now: u64) -> Result<LiveStream, Skip> {
    if event.verify().is_err() {
        return Err(Skip::BadSignature);
    }
    let live = LiveEvent::from_event(event).map_err(|_| Skip::Unreadable)?;
    if live.status != Some(LiveEventStatus::Live) {
        return Err(Skip::NotLive);
    }
    let updated = event.created_at.as_secs();
    if now.saturating_sub(updated) > NIP53_STALE_AFTER.as_secs() {
        return Err(Skip::Stale);
    }
    let addresses: Vec<&str> = event
        .tags
        .iter()
        .filter_map(|t| match t.as_slice() {
            [name, value, ..] if name == STREAMING => Some(value.as_str()),
            _ => None,
        })
        .collect();
    let Some(url) = addresses
        .iter()
        .find(|a| a.starts_with("https://") || a.starts_with("http://"))
    else {
        return Err(match addresses.first() {
            Some(a) => Skip::NotPlayable(a.split(':').next().unwrap_or_default().to_string()),
            None => Skip::NoAddress,
        });
    };
    let key = coordinate_key(event).ok_or(Skip::Unreadable)?;
    Ok(LiveStream {
        key,
        title: live
            .title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Untitled stream".into()),
        summary: live.summary.filter(|s| !s.trim().is_empty()),
        image: live.image.map(|u| u.to_string()),
        url: url.to_string(),
        host: host_of(event),
        viewers: live.current_participants,
        tags: live.hashtags,
        sensitive: event
            .tags
            .iter()
            .any(|t| t.as_slice().first().map(String::as_str) == Some(CONTENT_WARNING)),
        updated,
    })
}

pub fn newest_per_coordinate(events: Vec<Event>) -> Vec<Event> {
    let mut newest: HashMap<(PublicKey, String), Event> = HashMap::new();
    for e in events {
        let Some(d) = e.tags.identifier() else {
            continue;
        };
        match newest.get(&(e.pubkey, d.clone())) {
            Some(have) if have.created_at >= e.created_at => {}
            _ => {
                newest.insert((e.pubkey, d), e);
            }
        }
    }
    newest.into_values().collect()
}

#[derive(Debug)]
pub struct RelayAnswer {
    pub relay: String,
    pub events: Result<Vec<Event>, String>,
    pub took: Duration,
}

fn connect(
    relay: &str,
    deadline: Duration,
) -> Result<tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>, String> {
    use tungstenite::client::IntoClientRequest;
    let request = relay.into_client_request().map_err(|e| e.to_string())?;
    let uri = request.uri().clone();
    let host = uri.host().ok_or("the relay address has no host")?;
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve {host}: {e}"))?
        .next()
        .ok_or(format!("{host} has no address"))?;
    let tcp = TcpStream::connect_timeout(&addr, deadline).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(deadline))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(deadline))
        .map_err(|e| e.to_string())?;
    lumina_video_core::network::ensure_crypto_provider();
    tungstenite::client_tls(request, tcp)
        .map(|(ws, _)| ws)
        .map_err(|e| e.to_string())
}

fn ask(
    relay: &str,
    filter: &Filter,
    deadline: Duration,
    cancel: &CancelToken,
) -> Result<Vec<Event>, String> {
    let until = Instant::now() + deadline;
    let mut ws = connect(relay, deadline)?;
    let sub = SubscriptionId::new("tvbench");
    ws.send(Message::text(
        ClientMessage::req(sub.clone(), vec![filter.clone()]).as_json(),
    ))
    .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        if Instant::now() >= until {
            if out.is_empty() {
                return Err(format!("no answer within {} ms", deadline.as_millis()));
            }
            break;
        }
        let text = match ws.read() {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(e) if out.is_empty() => return Err(e.to_string()),
            Err(_) => break,
        };
        match RelayMessage::from_json(text.as_bytes()) {
            Ok(RelayMessage::Event { event, .. }) => out.push(event.into_owned()),
            Ok(RelayMessage::EndOfStoredEvents(_)) => break,
            Ok(RelayMessage::Closed { message, .. }) => return Err(message.into_owned()),
            _ => {}
        }
    }
    let _ = ws.send(Message::text(ClientMessage::close(sub).as_json()));
    let _ = ws.close(None);
    Ok(out)
}

fn publish(relay: &str, event: &Event, deadline: Duration) -> Result<(), String> {
    let until = Instant::now() + deadline;
    let mut ws = connect(relay, deadline)?;
    ws.send(Message::text(ClientMessage::event(event.clone()).as_json()))
        .map_err(|e| e.to_string())?;
    let answer = loop {
        if Instant::now() >= until {
            break Err(format!("no answer within {} ms", deadline.as_millis()));
        }
        let text = match ws.read() {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) => break Err("the relay closed the connection".into()),
            Ok(_) => continue,
            Err(e) => break Err(e.to_string()),
        };
        match RelayMessage::from_json(text.as_bytes()) {
            Ok(RelayMessage::Ok {
                event_id,
                status,
                message,
            }) if event_id == event.id => {
                break if status {
                    Ok(())
                } else {
                    Err(message.into_owned())
                };
            }
            Ok(RelayMessage::Notice(message)) => break Err(message.into_owned()),
            _ => {}
        }
    };
    let _ = ws.close(None);
    answer
}

pub fn publish_all(
    relays: &[String],
    event: &Event,
    deadline: Duration,
) -> Vec<(String, Result<(), String>)> {
    std::thread::scope(|s| {
        let sent: Vec<_> = relays
            .iter()
            .map(|relay| s.spawn(move || (relay.clone(), publish(relay, event, deadline))))
            .collect();
        sent.into_iter()
            .zip(relays)
            .map(|(thread, relay)| {
                thread
                    .join()
                    .unwrap_or_else(|_| (relay.clone(), Err("the publish stopped".into())))
            })
            .collect()
    })
}

pub fn ask_all(
    relays: &[String],
    filter: &Filter,
    deadline: Duration,
    cancel: &CancelToken,
) -> Vec<RelayAnswer> {
    std::thread::scope(|s| {
        let asked: Vec<_> = relays
            .iter()
            .map(|relay| {
                s.spawn(move || {
                    let start = Instant::now();
                    let events = ask(relay, filter, deadline, cancel);
                    RelayAnswer {
                        relay: relay.clone(),
                        events,
                        took: start.elapsed(),
                    }
                })
            })
            .collect();
        asked.into_iter().filter_map(|h| h.join().ok()).collect()
    })
}

pub fn parse_relays(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in text
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(str::trim)
        .filter(|r| r.starts_with("wss://") || r.starts_with("ws://"))
    {
        if !out.iter().any(|have| have == r) {
            out.push(r.to_string());
        }
    }
    out
}

struct Listing {
    at: Instant,
    streams: Vec<LiveStream>,
    health: Health,
}

pub struct NostrLive {
    id: String,
    name: String,
    relays: Vec<String>,
    show_sensitive: bool,
    clock: Clock,
    listing: Mutex<Option<Listing>>,
    names: Mutex<HashMap<PublicKey, String>>,
}

impl NostrLive {
    pub fn new(id: &str, name: &str, relays: Vec<String>, show_sensitive: bool) -> NostrLive {
        NostrLive {
            id: id.to_string(),
            name: name.to_string(),
            relays,
            show_sensitive,
            clock: Arc::new(wall_clock),
            listing: Mutex::new(None),
            names: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_clock(mut self, clock: Clock) -> NostrLive {
        self.clock = clock;
        self
    }

    fn gather(
        &self,
        what: &str,
        filter: &Filter,
        deadline: Duration,
        cancel: &CancelToken,
    ) -> (Vec<Event>, usize) {
        let mut events = Vec::new();
        let mut answered = 0;
        for a in ask_all(&self.relays, filter, deadline, cancel) {
            match a.events {
                Ok(list) => {
                    answered += 1;
                    log::info!(
                        "nostr {what} from {}: {} events in {} ms",
                        a.relay,
                        list.len(),
                        a.took.as_millis()
                    );
                    events.extend(list);
                }
                Err(e) => log::warn!(
                    "nostr {what} from {} failed after {} ms: {e}",
                    a.relay,
                    a.took.as_millis()
                ),
            }
        }
        (events, answered)
    }

    fn learn_names(&self, hosts: Vec<PublicKey>, deadline: Duration, cancel: &CancelToken) {
        let unknown: Vec<PublicKey> = {
            let names = self.names.lock().unwrap();
            hosts
                .into_iter()
                .filter(|h| !names.contains_key(h))
                .collect()
        };
        if unknown.is_empty() {
            return;
        }
        let filter = Filter::new().kind(Kind::Metadata).authors(unknown);
        let (events, _) = self.gather("profiles", &filter, deadline, cancel);
        let mut newest: HashMap<PublicKey, Event> = HashMap::new();
        for e in events.into_iter().filter(|e| e.verify().is_ok()) {
            if newest
                .get(&e.pubkey)
                .is_none_or(|h| h.created_at < e.created_at)
            {
                newest.insert(e.pubkey, e);
            }
        }
        let mut names = self.names.lock().unwrap();
        for (host, e) in newest {
            let Ok(m) = Metadata::from_json(&e.content) else {
                continue;
            };
            if let Some(n) = m
                .display_name
                .into_iter()
                .chain(m.name)
                .map(|n| n.trim().to_string())
                .find(|n| !n.is_empty())
            {
                names.insert(host, n);
            }
        }
    }

    fn all(&self, ctx: &Ctx) -> ProviderResult<Vec<LiveStream>> {
        ctx.cancel.check()?;
        if let Some(l) = self.listing.lock().unwrap().as_ref()
            && l.at.elapsed() < REFRESH_AFTER
        {
            return Ok(l.streams.clone());
        }
        if self.relays.is_empty() {
            return Err(ProviderError::Other(
                "no relay address is set. A relay address starts with wss://".into(),
            ));
        }
        let now = (self.clock)();
        let phase = ctx.timeout / 2;
        let filter = Filter::new()
            .kind(Kind::LiveEvent)
            .since(Timestamp::from_secs(
                now.saturating_sub(NIP53_STALE_AFTER.as_secs()),
            ));
        let (events, answered) = self.gather("live events", &filter, phase, &ctx.cancel);
        ctx.cancel.check()?;
        if answered == 0 {
            *self.listing.lock().unwrap() = None;
            return Err(ProviderError::Offline);
        }
        let mut skipped: HashMap<String, usize> = HashMap::new();
        let mut streams = Vec::new();
        for e in newest_per_coordinate(events.into_iter().filter(|e| e.verify().is_ok()).collect())
        {
            match stream_of(&e, now) {
                Ok(s) if s.sensitive && !self.show_sensitive => {
                    *skipped.entry("marked sensitive".into()).or_default() += 1;
                }
                Ok(s) => streams.push(s),
                Err(why) => *skipped.entry(format!("{why:?}")).or_default() += 1,
            }
        }
        streams.sort_by(|a, b| {
            b.viewers
                .unwrap_or(0)
                .cmp(&a.viewers.unwrap_or(0))
                .then(b.updated.cmp(&a.updated))
                .then(a.key.cmp(&b.key))
        });
        log::info!(
            "nostr live: {} streams from {answered} of {} relays, skipped {skipped:?}",
            streams.len(),
            self.relays.len()
        );
        self.learn_names(streams.iter().map(|s| s.host).collect(), phase, &ctx.cancel);
        *self.listing.lock().unwrap() = Some(Listing {
            at: Instant::now(),
            streams: streams.clone(),
            health: if answered == self.relays.len() {
                Health::Ok
            } else {
                Health::Degraded
            },
        });
        Ok(streams)
    }

    fn host_name(&self, s: &LiveStream) -> String {
        self.names
            .lock()
            .unwrap()
            .get(&s.host)
            .cloned()
            .unwrap_or_else(|| {
                let npub = s.host.to_bech32().unwrap_or_else(|_| s.host.to_hex());
                npub.chars().take("npub1".len() + 8).collect()
            })
    }

    fn item(&self, s: &LiveStream) -> MediaItem {
        let mut m = MediaItem::new(MediaId::new(&self.id, &s.key), MediaKind::Channel, &s.title);
        let host = self.host_name(s);
        m.subtitle = Some(match s.viewers {
            Some(n) if n > 0 => format!("{host}. {n} watching"),
            _ => host,
        });
        m.overview = s.summary.clone();
        m.genres = s.tags.clone();
        m.live = true;
        m.artwork = [ImageKind::Thumb, ImageKind::Backdrop, ImageKind::Poster]
            .into_iter()
            .map(|kind| Image {
                kind,
                url: s.image.clone(),
                blurhash: None,
                accent: None,
                seed: fnv(&s.key),
                size: None,
            })
            .collect();
        m
    }

    fn find(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<LiveStream> {
        if id.provider != self.id || Nip19Coordinate::from_bech32(&id.id).is_err() {
            return Err(ProviderError::NotFound);
        }
        self.all(ctx)?
            .into_iter()
            .find(|s| s.key == id.id)
            .ok_or(ProviderError::NotFound)
    }
}

#[async_trait]
impl Provider for NostrLive {
    named_source!("live");

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
        ]
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        match self.all(ctx) {
            Ok(_) => Ok(self
                .listing
                .lock()
                .unwrap()
                .as_ref()
                .map(|l| l.health)
                .unwrap_or(Health::Ok)),
            Err(ProviderError::Offline) => Ok(Health::Down),
            Err(e) => Err(e),
        }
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
impl Browse for NostrLive {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        Ok(vec![Section {
            id: ROW.into(),
            title: ROW_TITLE.into(),
            kind: MediaKind::Channel,
        }])
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        if section != ROW {
            return Err(ProviderError::NotFound);
        }
        paged(self.all(ctx)?.iter().map(|s| self.item(s)).collect(), &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        Ok(vec![HomeRow {
            id: ROW.into(),
            title: ROW_TITLE.into(),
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
impl Search for NostrLive {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let q = query.to_lowercase();
        paged(
            self.all(ctx)?
                .iter()
                .filter(|s| {
                    s.title.to_lowercase().contains(&q)
                        || self.host_name(s).to_lowercase().contains(&q)
                        || s.tags.iter().any(|t| t.to_lowercase().contains(&q))
                })
                .map(|s| self.item(s))
                .collect(),
            &page,
        )
    }

    async fn names(&self, ctx: &Ctx) -> Vec<String> {
        self.all(ctx)
            .map(|v| v.into_iter().map(|s| s.title).collect())
            .unwrap_or_default()
    }
}

#[async_trait]
impl DetailsCap for NostrLive {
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
impl Playable for NostrLive {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        Ok(vec![Stream::direct(self.find(ctx, id)?.url).live()])
    }
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::nostr_live_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let relays = parse_relays(
                e.options
                    .get("relays")
                    .map(String::as_str)
                    .unwrap_or(crate::specs::NOSTR_DEFAULT_RELAYS),
            );
            if relays.is_empty() {
                return Err(ProviderError::Other(
                    "nostr_live needs at least one relay address starting with wss://".into(),
                ));
            }
            let name = e.name.clone().unwrap_or_else(|| "Nostr live".into());
            let sensitive = e.options.get("show_sensitive").map(String::as_str) == Some("true");
            Ok(Arc::new(NostrLive::new(&e.id, &name, relays, sensitive)) as Arc<dyn Provider>)
        }),
    );
}

#[cfg(test)]
mod tls_tests {
    #[test]
    fn a_wss_relay_with_two_tls_providers_built_in_fails_without_a_panic() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = format!("wss://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || drop(listener.accept()));
        assert!(super::connect(&relay, std::time::Duration::from_secs(5)).is_err());
        server.join().unwrap();
    }
}
