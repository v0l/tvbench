use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use tv_core::media::*;
use tv_core::outlook::TranscodeTarget;
use tv_core::playback::*;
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
    play_sessions: Mutex<std::collections::HashMap<String, String>>,
    play_methods: Mutex<std::collections::HashMap<String, PlayMethod>>,
    image_infos: Mutex<std::collections::HashMap<String, Value>>,
    options: Options,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub hidden_libraries: Vec<String>,
    pub quality_cap: Option<String>,
    pub audio_language: Option<String>,
    pub subtitle_language: Option<String>,
    pub direct_play: bool,
    pub allow_transcode: bool,
}

impl Options {
    pub fn from_map(m: &std::collections::BTreeMap<String, String>) -> Options {
        let get = |k: &str| m.get(k).filter(|v| !v.is_empty()).cloned();
        Options {
            hidden_libraries: get("hidden_libraries")
                .map(|v| v.split(',').map(str::to_string).collect())
                .unwrap_or_default(),
            quality_cap: get("quality_cap").filter(|v| v != "auto"),
            audio_language: get("audio_language"),
            subtitle_language: get("subtitle_language"),
            direct_play: m.get("direct_play").map(String::as_str) != Some("false"),
            allow_transcode: m.get("allow_transcode").map(String::as_str) == Some("true"),
        }
    }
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
            play_sessions: Mutex::default(),
            play_methods: Mutex::default(),
            image_infos: Mutex::default(),
            options: Options {
                direct_play: true,
                ..Options::default()
            },
        }
    }

    pub fn with_options(mut self, options: Options) -> Jellyfin {
        self.options = options;
        self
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
            .map_err(map_err)
            .inspect_err(|e| {
                log::warn!(
                    "sign in to {} failed: {e}",
                    tv_core::redact::host_only(&self.base)
                )
            })?;
        let r: AuthResult = resp
            .body_mut()
            .read_json()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let s = Session {
            token: r.access_token,
            user_id: r.user.id,
        };
        *self.session.lock().unwrap() = Some(s.clone());
        log::info!("signed in to {}", tv_core::redact::host_only(&self.base));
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
        let mut resp = req.call().map_err(map_err).inspect_err(|e| {
            log::warn!(
                "GET {}{path} failed: {e}",
                tv_core::redact::host_only(&self.base)
            )
        })?;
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
        let mut item = self.to_item_plain(v)?;
        let source = v["MediaSources"].as_array().and_then(|a| a.first());
        item.colour = source.and_then(Self::colour_of_source);
        if let Some(src) = source {
            item.media = Self::media_info_of_source(src);
        }
        Some(item)
    }

    pub fn media_info_of_source(src: &Value) -> tv_core::badges::MediaInfo {
        let text = |v: &Value| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let streams = src["MediaStreams"].as_array().cloned().unwrap_or_default();
        let mut info = tv_core::badges::MediaInfo::default();
        for s in &streams {
            match s["Type"].as_str() {
                Some("Video") if info.video.is_none() => {
                    info.video = Some(tv_core::badges::VideoInfo {
                        width: s["Width"].as_u64().map(|n| n as u32),
                        height: s["Height"].as_u64().map(|n| n as u32),
                        codec: text(&s["Codec"]),
                    });
                }
                Some("Audio") => info.audio.push(tv_core::badges::AudioInfo {
                    codec: text(&s["Codec"]),
                    profile: text(&s["Profile"]),
                    title: text(&s["DisplayTitle"]).or_else(|| text(&s["Title"])),
                    channels: s["Channels"].as_u64().map(|n| n as u32),
                    layout: text(&s["ChannelLayout"]),
                    spatial: text(&s["AudioSpatialFormat"]).filter(|f| f != "None"),
                    language: text(&s["Language"]),
                    default: s["IsDefault"].as_bool().unwrap_or(false),
                }),
                Some("Subtitle") => info.subtitles.push(tv_core::badges::SubtitleInfo {
                    codec: text(&s["Codec"]),
                    title: text(&s["DisplayTitle"]).or_else(|| text(&s["Title"])),
                    hearing_impaired: s["IsHearingImpaired"].as_bool().unwrap_or(false),
                }),
                _ => {}
            }
        }
        info
    }

    pub fn colour_of_source(src: &Value) -> Option<tv_core::colour::ColourInfo> {
        let video = src["MediaStreams"]
            .as_array()?
            .iter()
            .find(|x| x["Type"].as_str() == Some("Video"))?;
        let range = tv_core::colour::VideoRange::from_jellyfin(video["VideoRangeType"].as_str()?)?;
        let dovi = tv_core::dovi::DoviInfo::from_jellyfin(
            video["DvProfile"].as_u64(),
            video["DvLevel"].as_u64(),
            video["DvBlCompatibilityId"].as_u64(),
        );
        Some(match dovi {
            Some(d) if range.is_dolby_vision() => tv_core::colour::ColourInfo::with_dovi(d, range),
            _ => tv_core::colour::ColourInfo::new(range),
        })
    }

    fn to_item_plain(&self, v: &Value) -> Option<MediaItem> {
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
                    let size = (jf == "Primary")
                        .then(|| v["PrimaryImageAspectRatio"].as_f64())
                        .flatten()
                        .filter(|a| *a > 0.05)
                        .map(|a| ((a * 1000.0) as u32, 1000));
                    m.artwork.push(Image {
                        kind,
                        url: Some(self.image_url(raw_id, jf, tag)),
                        blurhash: hash,
                        accent: None,
                        size,
                        seed: tv_core::media::fnv(raw_id),
                    });
                }
            }
        }
        if let Some(tags) = v["BackdropImageTags"].as_array() {
            for (index, tag) in tags.iter().filter_map(|t| t.as_str()).enumerate().take(4) {
                m.artwork.push(Image {
                    kind: ImageKind::Backdrop,
                    url: Some(format!(
                        "{}/Items/{}/Images/Backdrop/{}?tag={}&maxWidth=1280",
                        self.base, raw_id, index, tag
                    )),
                    blurhash: None,
                    accent: None,
                    size: None,
                    seed: tv_core::media::fnv(raw_id) ^ 0xb4 ^ index as u64,
                });
            }
        }
        Some(m)
    }

    pub fn apply_image_info(item: &mut MediaItem, info: &Value) {
        let Some(list) = info.as_array() else {
            return;
        };
        for img in item.artwork.iter_mut() {
            let Some(url) = img.url.as_deref() else {
                continue;
            };
            let hit = list.iter().find(|e| {
                let ty = e["ImageType"].as_str().unwrap_or("");
                let index = e["ImageIndex"].as_u64().unwrap_or(0);
                let tag = e["ImageTag"].as_str().unwrap_or("");
                !tag.is_empty()
                    && url.contains(&format!("/Images/{ty}"))
                    && url.contains(&format!("tag={tag}"))
                    && (ty != "Backdrop" || url.contains(&format!("/Backdrop/{index}?")))
            });
            if let Some(e) = hit
                && let (Some(w), Some(h)) = (e["Width"].as_u64(), e["Height"].as_u64())
                && w > 0
                && h > 0
            {
                img.size = Some((w as u32, h as u32));
            }
        }
    }

    fn image_info(&self, ctx: &Ctx, raw_id: &str) -> Option<Value> {
        if let Some(v) = self.image_infos.lock().unwrap().get(raw_id) {
            return Some(v.clone());
        }
        let v = self
            .get(ctx, &format!("/Items/{raw_id}/Images"), &[])
            .ok()?;
        self.image_infos
            .lock()
            .unwrap()
            .insert(raw_id.to_string(), v.clone());
        Some(v)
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
            "Overview,Genres,People,ChildCount,RecursiveItemCount,ProductionYear,OfficialRating,CommunityRating,Tags,MediaSources".into(),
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
        let mut caps = vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
            Capability::Progress,
            Capability::Live,
            Capability::Tracks,
            Capability::Chapters,
            Capability::Quality,
            Capability::PlaySession,
        ];
        if self.flavor == Flavor::Jellyfin {
            caps.push(Capability::Segments);
            caps.push(Capability::Trickplay);
        }
        caps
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
    fn live(&self) -> Option<&dyn Live> {
        Some(self)
    }
    fn tracks(&self) -> Option<&dyn tv_core::playback::Tracks> {
        Some(self)
    }
    fn chapters(&self) -> Option<&dyn tv_core::playback::Chapters> {
        Some(self)
    }
    fn quality(&self) -> Option<&dyn tv_core::playback::Quality> {
        Some(self)
    }
    fn segments(&self) -> Option<&dyn tv_core::playback::Segments> {
        (self.flavor == Flavor::Jellyfin).then_some(self as &dyn tv_core::playback::Segments)
    }
    fn trickplay(&self) -> Option<&dyn tv_core::playback::TrickplayCap> {
        (self.flavor == Flavor::Jellyfin).then_some(self as &dyn tv_core::playback::TrickplayCap)
    }
    fn play_session(&self) -> Option<&dyn tv_core::playback::PlaySession> {
        Some(self)
    }

    async fn play_report(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<PlayReport> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        let sessions = self.get(ctx, "/Sessions", &[])?;
        let mut report = Jellyfin::report_from_sessions(&sessions, &self.device_id, &id.id);
        if report.method.is_none() {
            report.method = self.play_methods.lock().unwrap().get(&id.id).copied();
        }
        Ok(report)
    }
}

fn v_codec_is_hevc(video: Option<&Value>) -> bool {
    video
        .and_then(|v| v["Codec"].as_str())
        .is_some_and(|c| c.eq_ignore_ascii_case("hevc") || c.eq_ignore_ascii_case("h265"))
}

fn dashed(id: &str) -> String {
    if id.len() == 32 && !id.contains('-') {
        format!(
            "{}-{}-{}-{}-{}",
            &id[..8],
            &id[8..12],
            &id[12..16],
            &id[16..20],
            &id[20..]
        )
    } else {
        id.to_string()
    }
}

fn query_pairs(url: &str) -> Vec<(String, String)> {
    url.split_once('?')
        .map(|(_, q)| {
            q.split('&')
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

const QUALITY_STEPS: [(&str, &str, u64, u32); 5] = [
    ("120", "1080p 120 Mbps", 120_000_000, 1080),
    ("60", "1080p 60 Mbps", 60_000_000, 1080),
    ("20", "1080p 20 Mbps", 20_000_000, 1080),
    ("8", "720p 8 Mbps", 8_000_000, 720),
    ("4", "480p 4 Mbps", 4_000_000, 480),
];

fn device_profile(max_bitrate: u64, target: Option<&TranscodeTarget>) -> Value {
    let mut profile = base_profile(max_bitrate);
    if let Some(t) = target {
        profile["TranscodingProfiles"][0]["VideoCodec"] = json!(t.codec);
        profile["CodecProfiles"] = json!([{
            "Type": "Video",
            "Codec": t.codec,
            "Conditions": [
                { "Condition": "LessThanEqual", "Property": "Width", "Value": t.width.to_string(), "IsRequired": false },
                { "Condition": "LessThanEqual", "Property": "Height", "Value": t.height.to_string(), "IsRequired": false },
                { "Condition": "LessThanEqual", "Property": "VideoBitDepth", "Value": "8", "IsRequired": false }
            ]
        }]);
    }
    profile
}

fn base_profile(max_bitrate: u64) -> Value {
    json!({
        "MaxStreamingBitrate": max_bitrate,
        "MaxStaticBitrate": max_bitrate,
        "DirectPlayProfiles": [{
            "Container": "mkv,mp4,webm,mov,avi",
            "Type": "Video",
            "VideoCodec": "h264,hevc,vp9,av1,mpeg2video",
            "AudioCodec": "aac,mp3,ac3,eac3,opus,flac,vorbis,dts"
        }],
        "TranscodingProfiles": [{
            "Container": "ts",
            "Type": "Video",
            "VideoCodec": "h264",
            "AudioCodec": "aac",
            "Protocol": "hls",
            "Context": "Streaming",
            "MaxAudioChannels": "2"
        }],
        "CodecProfiles": [],
        "SubtitleProfiles": [
            { "Format": "srt", "Method": "External" },
            { "Format": "srt", "Method": "Embed" }
        ]
    })
}

impl Jellyfin {
    fn post_json(
        &self,
        ctx: &Ctx,
        path: &str,
        query: &[(&str, String)],
        body: &Value,
    ) -> ProviderResult<Value> {
        ctx.cancel.check()?;
        let s = self.session()?;
        let mut req = self
            .agent
            .post(&format!("{}{}", self.base, path))
            .header(self.auth_name(), &self.auth_header(Some(&s.token)));
        for (k, v) in query {
            req = req.query(k, v);
        }
        let mut resp = req.send_json(body).map_err(map_err)?;
        resp.body_mut()
            .read_json()
            .map_err(|e| ProviderError::Other(e.to_string()))
    }

    fn item_json(&self, ctx: &Ctx, id: &MediaId, fields: &str) -> ProviderResult<Value> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        let s = self.session()?;
        let v = self.get(
            ctx,
            &format!("/Users/{}/Items/{}", s.user_id, id.id),
            &[("Fields", fields.to_string())],
        )?;
        let kind = self.kind_of(&v);
        if matches!(kind, MediaKind::Other(_)) {
            return Err(ProviderError::NotFound);
        }
        if !kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        Ok(v)
    }

    fn user_may_transcode(&self, ctx: &Ctx) -> bool {
        let Ok(s) = self.session() else {
            return false;
        };
        match self.get(ctx, &format!("/Users/{}", s.user_id), &[]) {
            Ok(u) => u["Policy"]["EnableVideoPlaybackTranscoding"]
                .as_bool()
                .unwrap_or(true),
            Err(_) => true,
        }
    }

    fn chapter_image(&self, item: &str, index: usize, tag: &str) -> String {
        format!(
            "{}/Items/{}/Images/Chapter/{}?tag={}&maxWidth=480",
            self.base, item, index, tag
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn playback_info(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        max_bitrate: u64,
        start_secs: u32,
        audio_index: Option<u32>,
        source_id: &str,
        target: Option<&TranscodeTarget>,
    ) -> ProviderResult<Value> {
        let s = self.session()?;
        let mut query = vec![
            ("UserId", s.user_id.clone()),
            ("MaxStreamingBitrate", max_bitrate.to_string()),
            ("StartTimeTicks", (start_secs as u64 * TICKS).to_string()),
            ("AutoOpenLiveStream", "false".into()),
            ("EnableDirectPlay", (!target.is_some()).to_string()),
            ("EnableDirectStream", (!target.is_some()).to_string()),
            ("EnableTranscoding", "true".into()),
        ];
        if let Some(i) = audio_index {
            query.push(("MediaSourceId", source_id.to_string()));
            query.push(("AudioStreamIndex", i.to_string()));
        }
        self.post_json(
            ctx,
            &format!("/Items/{}/PlaybackInfo", id.id),
            &query,
            &json!({ "DeviceProfile": device_profile(max_bitrate, target) }),
        )
    }

    fn info_from_source(src: &Value, transcode: bool, reason: Option<String>) -> StreamInfo {
        let video = src["MediaStreams"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["Type"].as_str() == Some("Video")));
        let audio = src["MediaStreams"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["Type"].as_str() == Some("Audio")));
        let direct_stream = src["SupportsDirectStream"].as_bool().unwrap_or(false)
            && !src["SupportsDirectPlay"].as_bool().unwrap_or(false);
        StreamInfo {
            container: src["Container"].as_str().map(str::to_string),
            video_codec: video.and_then(|v| v["Codec"].as_str()).map(str::to_string),
            audio_codec: audio.and_then(|v| v["Codec"].as_str()).map(str::to_string),
            width: video.and_then(|v| v["Width"].as_u64()).map(|w| w as u32),
            height: video.and_then(|v| v["Height"].as_u64()).map(|w| w as u32),
            bitrate: src["Bitrate"].as_u64(),
            method: if transcode {
                PlayMethod::Transcode
            } else if direct_stream {
                PlayMethod::DirectStream
            } else {
                PlayMethod::DirectPlay
            },
            reason,
            video_profile: video
                .and_then(|v| v["Profile"].as_str())
                .map(str::to_string),
            video_level: video.and_then(|v| v["Level"].as_f64()).map(|l| {
                let hevc = v_codec_is_hevc(video);
                (if hevc { l / 30.0 } else { l / 10.0 }) as f32
            }),
            frame_rate: video
                .and_then(|v| {
                    v["RealFrameRate"]
                        .as_f64()
                        .or(v["AverageFrameRate"].as_f64())
                })
                .map(|f| f as f32),
            bit_depth: video.and_then(|v| v["BitDepth"].as_u64()).map(|d| d as u8),
            colour: if transcode {
                None
            } else {
                Self::colour_of_source(src)
            },
        }
    }

    pub fn report_from_sessions(sessions: &Value, device_id: &str, item: &str) -> PlayReport {
        let Some(session) = sessions.as_array().and_then(|a| {
            a.iter().find(|s| {
                s["DeviceId"].as_str() == Some(device_id)
                    && s["NowPlayingItem"]["Id"]
                        .as_str()
                        .is_some_and(|i| i.replace('-', "") == item.replace('-', ""))
            })
        }) else {
            return PlayReport::unknown();
        };
        let method = match session["PlayState"]["PlayMethod"].as_str() {
            Some("DirectPlay") => Some(PlayMethod::DirectPlay),
            Some("DirectStream") => Some(PlayMethod::DirectStream),
            Some("Transcode") => Some(PlayMethod::Transcode),
            _ => None,
        };
        let t = &session["TranscodingInfo"];
        let reasons = t["TranscodeReasons"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        PlayReport {
            method,
            video_direct: t["IsVideoDirect"].as_bool(),
            audio_direct: t["IsAudioDirect"].as_bool(),
            container: t["Container"].as_str().map(str::to_string),
            video_codec: t["VideoCodec"].as_str().map(str::to_string),
            audio_codec: t["AudioCodec"].as_str().map(str::to_string),
            bitrate: t["Bitrate"].as_u64(),
            width: t["Width"].as_u64().map(|w| w as u32),
            height: t["Height"].as_u64().map(|h| h as u32),
            audio_channels: t["AudioChannels"].as_u64().map(|c| c as u32),
            hardware: t["HardwareAccelerationType"]
                .as_str()
                .filter(|h| *h != "none")
                .map(str::to_string),
            reasons,
        }
    }

    fn remember_method(&self, id: &MediaId, method: PlayMethod) {
        self.play_methods
            .lock()
            .unwrap()
            .insert(id.id.clone(), method);
    }

    fn play_method_name(&self, id: &MediaId) -> &'static str {
        match self.play_methods.lock().unwrap().get(&id.id) {
            Some(PlayMethod::Transcode) => "Transcode",
            Some(PlayMethod::DirectStream) => "DirectStream",
            _ => "DirectPlay",
        }
    }

    fn session_body(&self, id: &MediaId, state: SessionState, play_id: &str) -> Value {
        json!({
            "ItemId": id.id,
            "MediaSourceId": id.id,
            "PlaySessionId": play_id,
            "PositionTicks": (state.position_secs.max(0.0) * TICKS as f64) as u64,
            "IsPaused": state.paused,
            "CanSeek": true,
            "PlayMethod": self.play_method_name(id),
        })
    }
}

#[async_trait]
impl Tracks for Jellyfin {
    async fn tracks(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<TrackList> {
        let v = self.item_json(ctx, id, "MediaSources")?;
        let s = self.session()?;
        let src = v["MediaSources"]
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .ok_or(ProviderError::NotFound)?;
        let sid = src["Id"].as_str().unwrap_or(&id.id).to_string();
        let mut list = TrackList::default();
        for st in src["MediaStreams"].as_array().cloned().unwrap_or_default() {
            let idx = st["Index"].as_u64().unwrap_or(0);
            let language = st["Language"].as_str().map(str::to_string);
            let title = st["DisplayTitle"].as_str().map(str::to_string);
            let codec = st["Codec"].as_str().map(str::to_string);
            let default = st["IsDefault"].as_bool().unwrap_or(false);
            match st["Type"].as_str() {
                Some("Audio") => list.audio.push(AudioTrackInfo {
                    id: idx.to_string(),
                    language,
                    title,
                    codec,
                    channels: st["Channels"].as_u64().map(|c| c as u32),
                    default,
                }),
                Some("Subtitle") => {
                    let external = st["IsExternal"].as_bool().unwrap_or(false);
                    let format = codec.clone().unwrap_or_default();
                    list.subtitles.push(SubtitleTrackInfo {
                        id: idx.to_string(),
                        language,
                        title,
                        codec,
                        default,
                        forced: st["IsForced"].as_bool().unwrap_or(false),
                        sdh: st["IsHearingImpaired"].as_bool().unwrap_or(false),
                        external,
                        text_based: st["IsTextSubtitleStream"].as_bool().unwrap_or(false),
                        url: external.then(|| {
                            format!(
                                "{}/Videos/{}/{}/Subtitles/{}/0/Stream.{}?api_key={}",
                                self.base,
                                id.id,
                                sid,
                                idx,
                                if format == "subrip" { "srt" } else { &format },
                                s.token
                            )
                        }),
                    });
                }
                _ => {}
            }
        }
        Ok(list)
    }
}

#[async_trait]
impl Chapters for Jellyfin {
    async fn chapters(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<ChapterInfo>> {
        let v = self.item_json(ctx, id, "Chapters")?;
        let mut out: Vec<ChapterInfo> = v["Chapters"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(i, c)| ChapterInfo {
                title: c["Name"].as_str().unwrap_or("").to_string(),
                start_secs: (c["StartPositionTicks"].as_u64().unwrap_or(0) / TICKS) as u32,
                image_url: c["ImageTag"]
                    .as_str()
                    .map(|tag| self.chapter_image(&id.id, i, tag)),
            })
            .collect();
        out.sort_by_key(|c| c.start_secs);
        Ok(out)
    }
}

#[async_trait]
impl Quality for Jellyfin {
    async fn quality(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<QualityOptions> {
        let v = self.item_json(ctx, id, "MediaSources")?;
        let src = v["MediaSources"]
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .ok_or(ProviderError::NotFound)?;
        let source_height = src["MediaStreams"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["Type"].as_str() == Some("Video")))
            .and_then(|x| x["Height"].as_u64())
            .map(|h| h as u32);
        let mut options = vec![QualityOption {
            id: "direct".into(),
            label: "Direct play".into(),
            max_bitrate: None,
            width: None,
            height: source_height,
            direct: true,
        }];
        for (key, label, rate, height) in QUALITY_STEPS {
            options.push(QualityOption {
                id: key.into(),
                label: label.into(),
                max_bitrate: Some(rate),
                width: Some(height * 16 / 9),
                height: Some(height),
                direct: false,
            });
        }
        Ok(QualityOptions {
            options,
            current: Jellyfin::info_from_source(&src, false, None),
            can_transcode: self.user_may_transcode(ctx),
            selected: self
                .options
                .quality_cap
                .clone()
                .filter(|c| QUALITY_STEPS.iter().any(|(k, ..)| k == c))
                .unwrap_or_else(|| "direct".into()),
        })
    }

    async fn stream_with(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        option: &str,
        start_secs: u32,
    ) -> ProviderResult<(Stream, StreamInfo)> {
        let target = TranscodeTarget::parse(option);
        if target.is_some() && !self.options.allow_transcode {
            return Err(ProviderError::Other(
                "transcoded playback is not allowed for this source".into(),
            ));
        }
        let step = QUALITY_STEPS.iter().find(|(k, ..)| *k == option);
        let max = if option == "direct" || target.is_some() {
            1_000_000_000
        } else {
            step.map(|(_, _, r, _)| *r)
                .ok_or_else(|| ProviderError::Other(format!("unknown quality {option}")))?
        };
        let mut base = Playable::streams(self, ctx, id)
            .await?
            .into_iter()
            .next()
            .ok_or(ProviderError::NotFound)?;
        let probe = self.item_json(ctx, id, "MediaSources")?;
        let first_source = probe["MediaSources"].as_array().and_then(|a| a.first());
        let audio_index = first_source.and_then(|src| playable_audio_index(&src["MediaStreams"]));
        let source_id = first_source
            .and_then(|src| src["Id"].as_str())
            .unwrap_or(&id.id)
            .to_string();
        let target = target.or_else(|| {
            let (_, _, rate, height) = *step?;
            let width = height * 16 / 9;
            (!first_source.is_some_and(|src| source_fits(src, width, height, rate))).then(|| {
                TranscodeTarget {
                    codec: "h264".into(),
                    width,
                    height,
                }
            })
        });
        let info = self.playback_info(
            ctx,
            id,
            max,
            start_secs,
            audio_index,
            &source_id,
            target.as_ref(),
        )?;
        let src = info["MediaSources"]
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .ok_or(ProviderError::NotFound)?;
        let s = self.session()?;
        base.resume_secs = start_secs;
        if let Some(t) = src["TranscodingUrl"].as_str() {
            let reason = query_pairs(t)
                .into_iter()
                .find(|(k, _)| k == "TranscodeReasons")
                .map(|(_, v)| v);
            base.url = format!("{}{}", self.base.trim_end_matches("/emby"), t);
            if self.flavor == Flavor::Emby {
                base.url = format!("{}{}", self.base, t);
            }
            base.container = Some("ts".into());
            let mut info = Jellyfin::info_from_source(&src, true, reason);
            info.container = Some("ts".into());
            info.bitrate = Some(max);
            if let Some(t) = &target {
                info.describe_target(t);
            }
            self.remember_method(id, PlayMethod::Transcode);
            return Ok((base, info));
        }
        if target.is_some() {
            let why = info["ErrorCode"].as_str().unwrap_or("it gave no reason");
            return Err(ProviderError::Other(format!(
                "the server did not offer a transcode: {why}"
            )));
        }
        let direct = src["SupportsDirectPlay"].as_bool().unwrap_or(false);
        let audio_codec = audio_index.and_then(|i| {
            src["MediaStreams"]
                .as_array()
                .and_then(|a| a.iter().find(|x| x["Index"].as_u64() == Some(i as u64)))
                .and_then(|x| x["Codec"].as_str())
                .map(str::to_string)
        });
        let mut audio_param = audio_index
            .map(|i| format!("&AudioStreamIndex={i}"))
            .unwrap_or_default();
        if let Some(codec) = &audio_codec {
            audio_param.push_str(&format!("&AudioCodec={codec}"));
        }
        base.url = format!(
            "{}/Videos/{}/stream?static={}&MediaSourceId={}&api_key={}{}",
            self.base,
            id.id,
            direct && audio_index.is_none(),
            src["Id"].as_str().unwrap_or(&id.id),
            s.token,
            audio_param
        );
        let mut info = Jellyfin::info_from_source(&src, false, None);
        if audio_index.is_some() {
            info.audio_codec = audio_codec;
            info.method = PlayMethod::DirectStream;
            info.reason =
                Some("The server was asked for another track than the default one".into());
        }
        self.remember_method(id, info.method);
        Ok((base, info))
    }
}

#[async_trait]
impl Segments for Jellyfin {
    async fn segments(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Segment>> {
        self.item_json(ctx, id, "")?;
        let v = match self.get(ctx, &format!("/MediaSegments/{}", dashed(&id.id)), &[]) {
            Ok(v) => v,
            Err(ProviderError::NotFound) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut out: Vec<Segment> = v["Items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|x| {
                let kind = match x["Type"].as_str()? {
                    "Intro" => SegmentKind::Intro,
                    "Outro" => SegmentKind::Credits,
                    "Recap" => SegmentKind::Recap,
                    "Preview" => SegmentKind::Preview,
                    _ => return None,
                };
                let start = x["StartTicks"].as_u64()? as f64 / TICKS as f64;
                let end = x["EndTicks"].as_u64()? as f64 / TICKS as f64;
                (end > start).then_some(Segment {
                    kind,
                    start_secs: start,
                    end_secs: end,
                })
            })
            .collect();
        out.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
        Ok(out)
    }
}

#[async_trait]
impl TrickplayCap for Jellyfin {
    async fn trickplay(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Option<Trickplay>> {
        let v = self.item_json(ctx, id, "Trickplay")?;
        let s = self.session()?;
        let Some(by_source) = v["Trickplay"].as_object() else {
            return Ok(None);
        };
        let Some(widths) = by_source.values().next().and_then(|w| w.as_object()) else {
            return Ok(None);
        };
        let Some((width, info)) = widths
            .iter()
            .max_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0))
        else {
            return Ok(None);
        };
        let cols = info["TileWidth"].as_u64().unwrap_or(0) as u32;
        let rows = info["TileHeight"].as_u64().unwrap_or(0) as u32;
        let count = info["ThumbnailCount"].as_u64().unwrap_or(0) as u32;
        let interval = info["Interval"].as_u64().unwrap_or(0) as u32;
        if cols == 0 || rows == 0 || count == 0 || interval == 0 {
            return Ok(None);
        }
        let sheets = (count as usize).div_ceil((cols * rows) as usize);
        Ok(Some(Trickplay {
            sheet_urls: (0..sheets)
                .map(|i| {
                    format!(
                        "{}/Videos/{}/Trickplay/{}/{}.jpg?ApiKey={}",
                        self.base, id.id, width, i, s.token
                    )
                })
                .collect(),
            interval_ms: interval,
            tile_columns: cols,
            tile_rows: rows,
            thumb_width: info["Width"].as_u64().unwrap_or(0) as u32,
            thumb_height: info["Height"].as_u64().unwrap_or(0) as u32,
            thumbnail_count: count,
        }))
    }
}

#[async_trait]
impl PlaySession for Jellyfin {
    async fn started(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()> {
        self.post(
            ctx,
            "/Sessions/Playing",
            &self.session_body(id, state, &self.play_session_id(id)),
        )
    }

    async fn progressed(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()> {
        self.post(
            ctx,
            "/Sessions/Playing/Progress",
            &self.session_body(id, state, &self.play_session_id(id)),
        )
    }

    async fn stopped(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()> {
        let r = self.post(
            ctx,
            "/Sessions/Playing/Stopped",
            &self.session_body(id, state, &self.play_session_id(id)),
        );
        self.play_sessions.lock().unwrap().remove(&id.id);
        r
    }
}

impl Jellyfin {
    fn play_session_id(&self, id: &MediaId) -> String {
        let mut map = self.play_sessions.lock().unwrap();
        map.entry(id.id.clone())
            .or_insert_with(|| {
                format!(
                    "tvb{:016x}",
                    tv_core::media::fnv(&format!("{}{}", id.id, self.device_id)) ^ map_seed()
                )
            })
            .clone()
    }
}

fn map_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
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
            let name = it["Name"].as_str().unwrap_or(id);
            if self.options.hidden_libraries.iter().any(|h| h == name) {
                continue;
            }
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
        let mut item = self.to_item(&v).ok_or(ProviderError::NotFound)?;
        if let Some(info) = self.image_info(ctx, &id.id) {
            Self::apply_image_info(&mut item, &info);
        }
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
            let prefer = |lang: &Option<String>, l: &Option<String>| {
                lang.as_ref()
                    .is_some_and(|w| l.as_ref().is_some_and(|x| x.eq_ignore_ascii_case(w)))
            };
            if self.options.audio_language.is_some()
                && audio
                    .iter()
                    .any(|a| prefer(&self.options.audio_language, &a.language))
            {
                for a in audio.iter_mut() {
                    a.default = prefer(&self.options.audio_language, &a.language);
                }
            }
            if self.options.subtitle_language.is_some()
                && subs
                    .iter()
                    .any(|a| prefer(&self.options.subtitle_language, &a.language))
            {
                for a in subs.iter_mut() {
                    a.default = prefer(&self.options.subtitle_language, &a.language);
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
                "{}/Videos/{}/stream?static={}&MediaSourceId={}&api_key={}",
                self.base, id.id, self.options.direct_play, sid, s.token
            );
            self.remember_method(
                id,
                if self.options.direct_play {
                    PlayMethod::DirectPlay
                } else {
                    PlayMethod::DirectStream
                },
            );
            out.push(Stream {
                url,
                headers: Vec::new(),
                container: src["Container"].as_str().map(str::to_string),
                audio,
                subtitles: subs,
                chapters,
                resume_secs: item.resume_secs.unwrap_or(0),
                colour: Self::colour_of_source(&src),
                live: item.is_live(),
                audio_only: false,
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

fn epoch_utc(v: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(v)
        .map(|t| t.with_timezone(&Utc).timestamp())
        .ok()
}

fn channel_number(v: &Value) -> Option<String> {
    let n = &v["Number"];
    if let Some(s) = n.as_str().filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    n.as_u64().map(|n| n.to_string())
}

#[async_trait]
impl Live for Jellyfin {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>> {
        let v = self
            .get(
                ctx,
                "/LiveTv/Channels",
                &[("userId", self.session()?.user_id.clone())],
            )
            .map_err(|e| match e {
                ProviderError::NotFound => ProviderError::Unsupported,
                other => other,
            })?;
        Ok(v["Items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|c| {
                let item = self.to_item(c)?;
                if item.kind != MediaKind::Channel {
                    return None;
                }
                Some(Channel {
                    number: channel_number(c),
                    item,
                    tuned_to: None,
                    radio: false,
                    lcn: None,
                    bouquets: Vec::new(),
                    hd: false,
                })
            })
            .collect())
    }

    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>> {
        if channel.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        let user_id = self.session()?.user_id;
        let now = Utc::now();
        let end = now + chrono::Duration::hours(12);
        let fmt = chrono::SecondsFormat::Secs;
        let v = self
            .get(
                ctx,
                "/LiveTv/Programs",
                &[
                    ("userId", user_id),
                    ("ChannelIds", channel.id.clone()),
                    (
                        "StartUtc",
                        now.with_timezone(&Utc).to_rfc3339_opts(fmt, true),
                    ),
                    ("EndUtc", end.to_rfc3339_opts(fmt, true)),
                ],
            )
            .map_err(|e| match e {
                ProviderError::NotFound => ProviderError::Unsupported,
                other => other,
            })?;
        let mut out = Vec::new();
        for p in v["Items"].as_array().cloned().unwrap_or_default() {
            let (Some(start), Some(stop)) = (
                p["StartDate"].as_str().and_then(epoch_utc),
                p["EndDate"].as_str().and_then(epoch_utc),
            ) else {
                continue;
            };
            let mut prog = Programme::new(
                channel.clone(),
                p["Name"].as_str().unwrap_or("Untitled"),
                start,
                stop,
            );
            prog.description = p["Overview"].as_str().unwrap_or("").to_string();
            prog.genre = p["Genres"]
                .as_array()
                .and_then(|g| g.first())
                .and_then(|g| g.as_str())
                .unwrap_or("")
                .to_string();
            out.push(prog);
        }
        out.sort_by_key(|p| p.start_secs);
        Ok(out)
    }
}

pub fn shared(j: Jellyfin) -> Arc<dyn Provider> {
    Arc::new(j)
}

fn jellyfin_audio_rows(media_streams: &Value) -> Vec<(u32, String, bool, u32)> {
    media_streams
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|x| x["Type"].as_str() == Some("Audio"))
                .map(|x| {
                    let codec = format!(
                        "{} {}",
                        x["Codec"].as_str().unwrap_or_default(),
                        x["Profile"].as_str().unwrap_or_default()
                    );
                    (
                        x["Index"].as_u64().unwrap_or(0) as u32,
                        codec,
                        x["IsDefault"].as_bool().unwrap_or(false),
                        x["Channels"].as_u64().unwrap_or(2) as u32,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn bitstream_only(codec: &str) -> bool {
    let c = codec.to_lowercase();
    c.contains("truehd")
        || c.contains("mlp")
        || c.contains("dts-hd")
        || c.contains("dts:x")
        || c.contains("dtshd")
}

fn source_fits(source: &Value, width: u32, height: u32, bitrate: u64) -> bool {
    let video = source["MediaStreams"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["Type"].as_str() == Some("Video")));
    let within = |value: Option<u64>, limit: u64| value.is_some_and(|v| v <= limit);
    video.is_some_and(|v| {
        within(v["Width"].as_u64(), width.into()) && within(v["Height"].as_u64(), height.into())
    }) && within(source["Bitrate"].as_u64(), bitrate)
}

pub fn playable_audio_index(media_streams: &Value) -> Option<u32> {
    let tracks = jellyfin_audio_rows(media_streams);
    let default = tracks.iter().find(|t| t.2).or_else(|| tracks.first())?;
    if !bitstream_only(&default.1) {
        return None;
    }
    tracks
        .iter()
        .filter(|t| !bitstream_only(&t.1))
        .max_by_key(|t| (t.3.min(6), std::cmp::Reverse(t.0)))
        .map(|t| t.0)
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    fn source(range: &str) -> Value {
        json!({"MediaStreams": [
            {"Type": "Video", "Index": 0, "Codec": "hevc", "VideoRangeType": range},
            {"Type": "Audio", "Index": 1, "Codec": "eac3"}
        ]})
    }

    #[test]
    fn each_range_type_is_read_per_stream() {
        let want = [
            ("SDR", Some(tv_core::colour::VideoRange::Sdr)),
            ("HDR10", Some(tv_core::colour::VideoRange::Hdr10)),
            ("HDR10Plus", Some(tv_core::colour::VideoRange::Hdr10Plus)),
            ("HLG", Some(tv_core::colour::VideoRange::Hlg)),
            ("DOVI", Some(tv_core::colour::VideoRange::DolbyVision)),
            (
                "DOVIWithHDR10",
                Some(tv_core::colour::VideoRange::DolbyVisionHdr10),
            ),
            ("Unknown", None),
        ];
        for (name, range) in want {
            let got = Jellyfin::colour_of_source(&source(name)).map(|c| c.range);
            assert_eq!(got, range, "{name}");
        }
    }

    #[test]
    fn dolby_vision_fields_pick_the_badge() {
        let src = |range: &str, p: u64, c: u64| {
            json!({"MediaStreams": [{"Type": "Video", "VideoRangeType": range,
                "DvProfile": p, "DvLevel": 6, "DvBlCompatibilityId": c}]})
        };
        let cases = [
            ("DOVIWithHDR10", 8, 1, "Dolby Vision (plays as HDR10)"),
            ("DOVIWithHLG", 8, 4, "Dolby Vision (plays as HLG)"),
            ("DOVIWithSDR", 8, 2, "Dolby Vision (mapped by tvbench)"),
            ("DOVI", 5, 0, "Dolby Vision (mapped by tvbench)"),
            ("DOVIWithEL", 7, 6, "Dolby Vision (plays as HDR10)"),
        ];
        for (range, p, c, badge) in cases {
            let got = Jellyfin::colour_of_source(&src(range, p, c)).unwrap();
            assert_eq!(got.badge(), Some(badge), "{range} {p}.{c}");
            assert_eq!(got.dovi.unwrap().profile as u64, p);
        }
    }

    #[test]
    fn a_source_without_the_field_has_no_colour_claim() {
        let src = json!({"MediaStreams": [{"Type": "Video", "Codec": "h264"}]});
        assert_eq!(Jellyfin::colour_of_source(&src), None);
    }

    #[test]
    fn a_transcode_does_not_claim_the_source_range() {
        let src = source("HDR10");
        let direct = Jellyfin::info_from_source(&src, false, None);
        assert_eq!(
            direct.colour.map(|c| c.range),
            Some(tv_core::colour::VideoRange::Hdr10)
        );
        let tc = Jellyfin::info_from_source(&src, true, Some("bitrate cap".into()));
        assert_eq!(tc.colour, None);
    }
}

#[cfg(test)]
mod audio_pick_tests {
    use super::*;

    fn streams() -> Value {
        json!([
            {"Type": "Video", "Index": 0, "Codec": "hevc"},
            {"Type": "Audio", "Index": 1, "Codec": "truehd", "Profile": "", "IsDefault": true, "Channels": 8},
            {"Type": "Audio", "Index": 2, "Codec": "ac3", "IsDefault": false, "Channels": 6},
            {"Type": "Audio", "Index": 3, "Codec": "aac", "IsDefault": false, "Channels": 2}
        ])
    }

    #[test]
    fn a_truehd_default_asks_for_the_five_one_track() {
        assert_eq!(playable_audio_index(&streams()), Some(2));
    }

    #[test]
    fn a_playable_default_keeps_the_servers_choice() {
        let v = json!([
            {"Type": "Audio", "Index": 1, "Codec": "aac", "IsDefault": true, "Channels": 2},
            {"Type": "Audio", "Index": 2, "Codec": "truehd", "IsDefault": false, "Channels": 8}
        ]);
        assert_eq!(playable_audio_index(&v), None);
    }

    #[test]
    fn only_truehd_leaves_it_to_the_player_to_downmix() {
        let v = json!([{"Type": "Audio", "Index": 1, "Codec": "truehd", "IsDefault": true, "Channels": 8}]);
        assert_eq!(playable_audio_index(&v), None);
    }

    #[test]
    fn dts_hd_master_audio_counts_as_bitstream_only() {
        let v = json!([
            {"Type": "Audio", "Index": 1, "Codec": "dts", "Profile": "DTS-HD MA", "IsDefault": true, "Channels": 8},
            {"Type": "Audio", "Index": 2, "Codec": "aac", "IsDefault": false, "Channels": 2}
        ]);
        assert_eq!(playable_audio_index(&v), Some(2));
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use serde_json::json;

    fn jf() -> Jellyfin {
        Jellyfin::new("jf", "Jf", "http://h", "dev")
    }

    #[test]
    fn every_backdrop_index_is_kept_and_primary_ratio_gives_a_size() {
        let v = json!({
            "Id": "m1", "Type": "Movie", "Name": "Croods",
            "ImageTags": {"Primary": "p1", "Thumb": "t1"},
            "PrimaryImageAspectRatio": 0.6667,
            "BackdropImageTags": ["b0", "b1"]
        });
        let m = jf().to_item(&v).unwrap();
        let backs: Vec<_> = m
            .artwork
            .iter()
            .filter(|i| i.kind == ImageKind::Backdrop)
            .collect();
        assert_eq!(backs.len(), 2);
        assert!(
            backs[1]
                .url
                .as_ref()
                .unwrap()
                .contains("/Backdrop/1?tag=b1")
        );
        let poster = m.image(ImageKind::Poster).unwrap();
        assert!((poster.aspect() - 0.6667).abs() < 0.01);
        assert_eq!(m.image(ImageKind::Thumb).unwrap().size, None);
    }

    #[test]
    fn image_info_fills_sizes_by_type_tag_and_index() {
        let v = json!({
            "Id": "m1", "Type": "Movie", "Name": "Croods",
            "ImageTags": {"Primary": "p1", "Thumb": "t1"},
            "BackdropImageTags": ["b0", "b1"]
        });
        let mut m = jf().to_item(&v).unwrap();
        let info = json!([
            {"ImageType": "Primary", "ImageIndex": null, "ImageTag": "p1", "Width": 1000, "Height": 1500},
            {"ImageType": "Thumb", "ImageTag": "t1", "Width": 1280, "Height": 720},
            {"ImageType": "Backdrop", "ImageIndex": 0, "ImageTag": "b0", "Width": 1920, "Height": 1080},
            {"ImageType": "Backdrop", "ImageIndex": 1, "ImageTag": "b1", "Width": 1500, "Height": 1500}
        ]);
        Jellyfin::apply_image_info(&mut m, &info);
        let sizes: Vec<_> = m.artwork.iter().map(|i| (i.kind, i.size)).collect();
        assert_eq!(
            sizes,
            vec![
                (ImageKind::Poster, Some((1000, 1500))),
                (ImageKind::Thumb, Some((1280, 720))),
                (ImageKind::Backdrop, Some((1920, 1080))),
                (ImageKind::Backdrop, Some((1500, 1500))),
            ]
        );
    }
}
