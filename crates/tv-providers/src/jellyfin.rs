use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tv_core::media::*;
use tv_core::provider::*;

use crate::http::{agent, map_err};

pub const CLIENT: &str = "tvbench";
const TICKS: u64 = 10_000_000;

#[derive(Clone)]
pub struct Session {
    pub token: String,
    pub user_id: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("user_id", &self.user_id)
            .field("token", &"redacted")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flavor {
    Jellyfin,
    Emby,
}

pub struct Jellyfin {
    id: String,
    name: String,
    base: String,
    flavor: Flavor,
    device_id: String,
    agent: ureq::Agent,
    session: Mutex<Option<Session>>,
}

#[derive(Deserialize)]
struct AuthResult {
    #[serde(rename = "AccessToken")]
    access_token: String,
    #[serde(rename = "User")]
    user: AuthUser,
}

#[derive(Deserialize)]
struct AuthUser {
    #[serde(rename = "Id")]
    id: String,
}

impl Jellyfin {
    pub fn new(id: &str, name: &str, base: &str, device_id: &str) -> Jellyfin {
        Jellyfin::with_flavor(Flavor::Jellyfin, id, name, base, device_id)
    }

    pub fn with_flavor(
        flavor: Flavor,
        id: &str,
        name: &str,
        base: &str,
        device_id: &str,
    ) -> Jellyfin {
        let agent = agent();
        let mut base = base.trim_end_matches('/').to_string();
        if flavor == Flavor::Emby && !base.ends_with("/emby") {
            base.push_str("/emby");
        }
        Jellyfin {
            id: id.to_string(),
            name: name.to_string(),
            base,
            flavor,
            device_id: device_id.to_string(),
            agent,
            session: Mutex::new(None),
        }
    }

    pub fn with_token(self, token: &str, user_id: &str) -> Jellyfin {
        *self.session.lock().unwrap() = Some(Session {
            token: token.to_string(),
            user_id: user_id.to_string(),
        });
        self
    }

    fn auth_name(&self) -> &'static str {
        match self.flavor {
            Flavor::Jellyfin => "Authorization",
            Flavor::Emby => "X-Emby-Authorization",
        }
    }

    fn resume_path(&self, user_id: &str) -> String {
        match self.flavor {
            Flavor::Jellyfin => "/UserItems/Resume".to_string(),
            Flavor::Emby => format!("/Users/{user_id}/Items/Resume"),
        }
    }

    fn user_data_path(&self, user_id: &str, item: &str) -> String {
        match self.flavor {
            Flavor::Jellyfin => format!("/UserItems/{item}/UserData?userId={user_id}"),
            Flavor::Emby => format!("/Users/{user_id}/Items/{item}/UserData"),
        }
    }

    fn auth_header(&self, token: Option<&str>) -> String {
        let mut h = format!(
            "MediaBrowser Client=\"{CLIENT}\", Device=\"tvbench\", DeviceId=\"{}\", Version=\"0.1\"",
            self.device_id
        );
        if let Some(t) = token {
            h.push_str(&format!(", Token=\"{t}\""));
        }
        h
    }

    pub fn login(&self, user: &str, password: &str) -> ProviderResult<Session> {
        let body = json!({ "Username": user, "Pw": password });
        let mut resp = self
            .agent
            .post(&format!("{}/Users/AuthenticateByName", self.base))
            .header(self.auth_name(), &self.auth_header(None))
            .send_json(&body)
            .map_err(map_err)?;
        let r: AuthResult = resp
            .body_mut()
            .read_json()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let s = Session {
            token: r.access_token,
            user_id: r.user.id,
        };
        *self.session.lock().unwrap() = Some(s.clone());
        Ok(s)
    }

    fn session(&self) -> ProviderResult<Session> {
        self.session
            .lock()
            .unwrap()
            .clone()
            .ok_or(ProviderError::Unauthorised)
    }

    fn get(&self, ctx: &Ctx, path: &str, query: &[(&str, String)]) -> ProviderResult<Value> {
        ctx.cancel.check()?;
        let s = self.session()?;
        let mut req = self
            .agent
            .get(&format!("{}{}", self.base, path))
            .header(self.auth_name(), &self.auth_header(Some(&s.token)));
        for (k, v) in query {
            req = req.query(k, v);
        }
        let mut resp = req.call().map_err(map_err)?;
        ctx.cancel.check()?;
        resp.body_mut()
            .read_json()
            .map_err(|e| ProviderError::Other(e.to_string()))
    }

    fn post(&self, ctx: &Ctx, path: &str, body: &Value) -> ProviderResult<()> {
        ctx.cancel.check()?;
        let s = self.session()?;
        self.agent
            .post(&format!("{}{}", self.base, path))
            .header(self.auth_name(), &self.auth_header(Some(&s.token)))
            .send_json(body)
            .map_err(map_err)?;
        Ok(())
    }

    fn delete(&self, ctx: &Ctx, path: &str) -> ProviderResult<()> {
        ctx.cancel.check()?;
        let s = self.session()?;
        self.agent
            .delete(&format!("{}{}", self.base, path))
            .header(self.auth_name(), &self.auth_header(Some(&s.token)))
            .call()
            .map_err(map_err)?;
        Ok(())
    }

    pub fn image_url(&self, item_id: &str, kind: &str, tag: &str) -> String {
        format!(
            "{}/Items/{}/Images/{}?tag={}&maxWidth=640",
            self.base, item_id, kind, tag
        )
    }

    fn kind_of(&self, v: &Value) -> MediaKind {
        match v["Type"].as_str().unwrap_or("") {
            "Movie" => MediaKind::Movie,
            "Series" => {
                let tags = v["Tags"].as_array();
                let anime = tags
                    .map(|t| {
                        t.iter().any(|x| {
                            x.as_str()
                                .map(|s| s.eq_ignore_ascii_case("anime"))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false)
                    || v["Genres"]
                        .as_array()
                        .map(|g| {
                            g.iter().any(|x| {
                                x.as_str()
                                    .map(|s| s.eq_ignore_ascii_case("anime"))
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                if anime {
                    MediaKind::Anime
                } else {
                    MediaKind::Show
                }
            }
            "Season" => MediaKind::Season,
            "Episode" => MediaKind::Episode,
            "MusicAlbum" => MediaKind::Album,
            "Audio" => MediaKind::Track,
            "Photo" => MediaKind::Photo,
            "TvChannel" | "LiveTvChannel" => MediaKind::Channel,
            "BoxSet" => MediaKind::Collection,
            other => MediaKind::Other(other.to_string()),
        }
    }

    pub fn to_item(&self, v: &Value) -> Option<MediaItem> {
        let raw_id = v["Id"].as_str()?;
        let kind = self.kind_of(v);
        let mut m = MediaItem::new(
            MediaId::new(&self.id, raw_id),
            kind.clone(),
            v["Name"].as_str().unwrap_or("Untitled"),
        );
        m.overview = v["Overview"].as_str().map(str::to_string);
        m.year = v["ProductionYear"].as_u64().map(|y| y as u16);
        m.runtime_secs = v["RunTimeTicks"].as_u64().map(|t| (t / TICKS) as u32);
        m.rating = v["CommunityRating"].as_f64().map(|r| r as f32);
        m.content_rating = v["OfficialRating"].as_str().map(str::to_string);
        m.genres = v["Genres"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|g| g.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        m.cast = v["People"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|p| p["Type"].as_str() == Some("Actor"))
                    .filter_map(|p| p["Name"].as_str().map(str::to_string))
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();
        m.season_number = v["ParentIndexNumber"]
            .as_u64()
            .map(|n| n as u32)
            .filter(|_| kind == MediaKind::Episode);
        m.episode_number = v["IndexNumber"].as_u64().map(|n| n as u32);
        if kind == MediaKind::Season {
            m.season_number = v["IndexNumber"].as_u64().map(|n| n as u32);
        }
        m.child_count = v["ChildCount"]
            .as_u64()
            .or(v["RecursiveItemCount"].as_u64())
            .map(|n| n as u32);
        m.parent = v["SeasonId"]
            .as_str()
            .or(v["SeriesId"].as_str())
            .or(v["ParentId"].as_str())
            .filter(|_| {
                matches!(
                    kind,
                    MediaKind::Episode | MediaKind::Season | MediaKind::Track
                )
            })
            .map(|p| MediaId::new(&self.id, p));
        let ud = &v["UserData"];
        m.watched = ud["Played"].as_bool().unwrap_or(false);
        m.favourite = ud["IsFavorite"].as_bool().unwrap_or(false);
        let pos = ud["PlaybackPositionTicks"].as_u64().unwrap_or(0) / TICKS;
        m.resume_secs = if pos > 0 { Some(pos as u32) } else { None };
        if kind == MediaKind::Show {
            m.next_up = None;
        }
        if let Some(tags) = v["ImageTags"].as_object() {
            for (jf, kind) in [
                ("Primary", ImageKind::Poster),
                ("Thumb", ImageKind::Thumb),
                ("Logo", ImageKind::Logo),
            ] {
                if let Some(tag) = tags.get(jf).and_then(|t| t.as_str()) {
                    let hash = v["ImageBlurHashes"][jf][tag].as_str().map(str::to_string);
                    let kind = if kind == ImageKind::Poster && m.kind == MediaKind::Episode {
                        ImageKind::Thumb
                    } else {
                        kind
                    };
                    m.artwork.push(Image {
                        kind,
                        url: Some(self.image_url(raw_id, jf, tag)),
                        blurhash: hash,
                        accent: None,
                        seed: tv_core::media::fnv(raw_id),
                    });
                }
            }
        }
        if let Some(tags) = v["BackdropImageTags"].as_array()
            && let Some(tag) = tags.first().and_then(|t| t.as_str())
        {
            m.artwork.push(Image {
                kind: ImageKind::Backdrop,
                url: Some(format!(
                    "{}/Items/{}/Images/Backdrop/0?tag={}&maxWidth=1280",
                    self.base, raw_id, tag
                )),
                blurhash: None,
                accent: None,
                seed: tv_core::media::fnv(raw_id) ^ 0xb4,
            });
        }
        Some(m)
    }

    fn items(
        &self,
        ctx: &Ctx,
        path: &str,
        mut q: Vec<(&str, String)>,
        page: &PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let s = self.session()?;
        let start: usize = page
            .cursor
            .as_deref()
            .map(|c| c.parse().unwrap_or(0))
            .unwrap_or(0);
        q.push(("StartIndex", start.to_string()));
        q.push(("Limit", page.limit.max(1).to_string()));
        q.push((
            "Fields",
            "Overview,Genres,People,ChildCount,RecursiveItemCount,ProductionYear,OfficialRating,CommunityRating,Tags".into(),
        ));
        q.push(("EnableImageTypes", "Primary,Backdrop,Thumb,Logo".into()));
        q.push(("userId", s.user_id.clone()));
        let v = self.get(ctx, path, &q)?;
        let (arr, total) = if v.is_array() {
            (v.as_array().cloned().unwrap_or_default(), None)
        } else {
            (
                v["Items"].as_array().cloned().unwrap_or_default(),
                v["TotalRecordCount"].as_u64().map(|n| n as usize),
            )
        };
        let items: Vec<MediaItem> = arr.iter().filter_map(|x| self.to_item(x)).collect();
        let end = start + items.len();
        let more = match total {
            Some(t) => end < t,
            None => items.len() >= page.limit.max(1),
        };
        Ok(Page {
            items,
            total,
            next: if more { Some(end.to_string()) } else { None },
        })
    }

    fn view_query(&self, section: &str) -> Option<Vec<(&'static str, String)>> {
        let rec = ("Recursive", "true".to_string());
        Some(match section {
            "movies" => vec![
                rec,
                ("IncludeItemTypes", "Movie".into()),
                ("SortBy", "SortName".into()),
            ],
            "shows" => vec![
                rec,
                ("IncludeItemTypes", "Series".into()),
                ("SortBy", "SortName".into()),
            ],
            "music" => vec![
                rec,
                ("IncludeItemTypes", "MusicAlbum".into()),
                ("SortBy", "SortName".into()),
            ],
            "latest" => vec![
                rec,
                ("IncludeItemTypes", "Movie,Series".into()),
                ("SortBy", "DateCreated".into()),
                ("SortOrder", "Descending".into()),
            ],
            _ => return None,
        })
    }
}

#[async_trait]
impl Provider for Jellyfin {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        match self.flavor {
            Flavor::Jellyfin => "jellyfin",
            Flavor::Emby => "emby",
        }
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
            Capability::Progress,
        ]
    }

    fn auth_state(&self) -> AuthState {
        if self.session.lock().unwrap().is_some() {
            AuthState::SignedIn
        } else {
            AuthState::SignedOut
        }
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        ctx.cancel.check()?;
        match self
            .agent
            .get(&format!("{}/System/Info/Public", self.base))
            .call()
        {
            Ok(_) => Ok(Health::Ok),
            Err(e) => Err(map_err(e)),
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
    fn progress(&self) -> Option<&dyn Progress> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Jellyfin {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        let s = self.session()?;
        let v = self.get(ctx, &format!("/Users/{}/Views", s.user_id), &[])?;
        let mut out = Vec::new();
        for it in v["Items"].as_array().cloned().unwrap_or_default() {
            let (id, kind) = match it["CollectionType"].as_str() {
                Some("movies") => ("movies", MediaKind::Movie),
                Some("tvshows") => ("shows", MediaKind::Show),
                Some("music") => ("music", MediaKind::Album),
                _ => continue,
            };
            out.push(Section {
                id: id.into(),
                title: it["Name"].as_str().unwrap_or(id).to_string(),
                kind,
            });
        }
        Ok(out)
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let q = self.view_query(section).ok_or(ProviderError::NotFound)?;
        self.items(ctx, "/Items", q, &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        let mut rows = vec![
            HomeRow {
                id: "continue".into(),
                title: "Continue watching".into(),
                role: RowRole::ContinueWatching,
                kind: MediaKind::Movie,
            },
            HomeRow {
                id: "next_up".into(),
                title: "Next up".into(),
                role: RowRole::NextUp,
                kind: MediaKind::Episode,
            },
            HomeRow {
                id: "latest".into(),
                title: "Recently added".into(),
                role: RowRole::Latest,
                kind: MediaKind::Movie,
            },
        ];
        for s in self.sections(ctx).await? {
            rows.push(HomeRow {
                title: s.title.clone(),
                id: s.id,
                role: RowRole::Collection,
                kind: s.kind,
            });
        }
        Ok(rows)
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let s = self.session()?;
        match row {
            "continue" => self.items(
                ctx,
                &self.resume_path(&s.user_id),
                vec![("MediaTypes", "Video".into()), ("Recursive", "true".into())],
                &page,
            ),
            "next_up" => self.items(
                ctx,
                "/Shows/NextUp",
                vec![("userId", s.user_id.clone())],
                &page,
            ),
            other => self.section_items(ctx, other, page).await,
        }
    }
}

#[async_trait]
impl Search for Jellyfin {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        if query.trim().is_empty() {
            return Ok(Page {
                items: vec![],
                total: Some(0),
                next: None,
            });
        }
        self.items(
            ctx,
            "/Items",
            vec![
                ("searchTerm", query.to_string()),
                ("Recursive", "true".into()),
                ("IncludeItemTypes", "Movie,Series,MusicAlbum".into()),
            ],
            &page,
        )
    }
}

#[async_trait]
impl DetailsCap for Jellyfin {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        let s = self.session()?;
        let v = self.get(ctx, &format!("/Users/{}/Items/{}", s.user_id, id.id), &[])?;
        let item = self.to_item(&v).ok_or(ProviderError::NotFound)?;
        if matches!(item.kind, MediaKind::Other(_)) {
            return Err(ProviderError::NotFound);
        }
        let mut children = Vec::new();
        let child_path = match item.kind {
            MediaKind::Show | MediaKind::Anime => Some(format!("/Shows/{}/Seasons", id.id)),
            MediaKind::Season => Some(format!(
                "/Shows/{}/Episodes",
                v["SeriesId"].as_str().unwrap_or("")
            )),
            MediaKind::Album => Some("/Items".to_string()),
            _ => None,
        };
        if let Some(p) = child_path {
            let mut q: Vec<(&str, String)> = vec![
                ("userId", s.user_id.clone()),
                ("Fields", "Overview,ChildCount".into()),
            ];
            if item.kind == MediaKind::Season {
                q.push(("seasonId", id.id.clone()));
            }
            if item.kind == MediaKind::Album {
                q.push(("ParentId", id.id.clone()));
            }
            let r = self.get(ctx, &p, &q)?;
            children = r["Items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|x| self.to_item(x))
                .collect();
        }
        let similar = Vec::new();
        Ok(Details {
            item,
            children,
            similar,
        })
    }
}

#[async_trait]
impl Playable for Jellyfin {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        let s = self.session()?;
        let v = self.get(ctx, &format!("/Users/{}/Items/{}", s.user_id, id.id), &[])?;
        let item = self.to_item(&v).ok_or(ProviderError::NotFound)?;
        if matches!(item.kind, MediaKind::Other(_)) {
            return Err(ProviderError::NotFound);
        }
        if !item.kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        let mut out = Vec::new();
        for src in v["MediaSources"].as_array().cloned().unwrap_or_default() {
            let sid = src["Id"].as_str().unwrap_or(&id.id);
            let mut audio = Vec::new();
            let mut subs = Vec::new();
            for st in src["MediaStreams"].as_array().cloned().unwrap_or_default() {
                let idx = st["Index"].as_u64().unwrap_or(0).to_string();
                match st["Type"].as_str() {
                    Some("Audio") => audio.push(AudioTrack {
                        id: idx,
                        language: st["Language"].as_str().map(str::to_string),
                        title: st["DisplayTitle"].as_str().map(str::to_string),
                        default: st["IsDefault"].as_bool().unwrap_or(false),
                    }),
                    Some("Subtitle") => subs.push(SubtitleTrack {
                        id: idx,
                        language: st["Language"].as_str().map(str::to_string),
                        title: st["DisplayTitle"].as_str().map(str::to_string),
                        default: st["IsDefault"].as_bool().unwrap_or(false),
                        forced: st["IsForced"].as_bool().unwrap_or(false),
                    }),
                    _ => {}
                }
            }
            let chapters = v["Chapters"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|c| Chapter {
                            title: c["Name"].as_str().unwrap_or("").to_string(),
                            start_secs: (c["StartPositionTicks"].as_u64().unwrap_or(0) / TICKS)
                                as u32,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let url = format!(
                "{}/Videos/{}/stream?static=true&MediaSourceId={}&api_key={}",
                self.base, id.id, sid, s.token
            );
            out.push(Stream {
                url,
                headers: Vec::new(),
                container: src["Container"].as_str().map(str::to_string),
                audio,
                subtitles: subs,
                chapters,
                resume_secs: item.resume_secs.unwrap_or(0),
            });
        }
        if out.is_empty() {
            return Err(ProviderError::NotFound);
        }
        Ok(out)
    }
}

#[async_trait]
impl Progress for Jellyfin {
    async fn report(&self, ctx: &Ctx, id: &MediaId, report: ProgressReport) -> ProviderResult<()> {
        let s = self.session()?;
        let ticks = report.position_secs as u64 * TICKS;
        if report.finished {
            self.post(
                ctx,
                &self.user_data_path(&s.user_id, &id.id),
                &json!({ "PlaybackPositionTicks": 0, "Played": true }),
            )
        } else {
            self.post(
                ctx,
                &self.user_data_path(&s.user_id, &id.id),
                &json!({ "PlaybackPositionTicks": ticks, "Played": false }),
            )
        }
    }

    async fn set_watched(&self, ctx: &Ctx, id: &MediaId, watched: bool) -> ProviderResult<()> {
        let s = self.session()?;
        let path = format!("/Users/{}/PlayedItems/{}", s.user_id, id.id);
        if watched {
            self.post(ctx, &path, &json!({}))
        } else {
            self.delete(ctx, &path)
        }
    }

    async fn set_favourite(&self, ctx: &Ctx, id: &MediaId, favourite: bool) -> ProviderResult<()> {
        let s = self.session()?;
        let path = format!("/Users/{}/FavoriteItems/{}", s.user_id, id.id);
        if favourite {
            self.post(ctx, &path, &json!({}))
        } else {
            self.delete(ctx, &path)
        }
    }
}

pub fn shared(j: Jellyfin) -> Arc<dyn Provider> {
    Arc::new(j)
}
