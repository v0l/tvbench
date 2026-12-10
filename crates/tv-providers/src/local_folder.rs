use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use crate::paging::paged;

const VIDEO_EXT: [&str; 6] = ["mp4", "mkv", "webm", "avi", "mov", "m4v"];

#[derive(Default, Serialize, Deserialize, Clone)]
struct State {
    resume: HashMap<String, u32>,
    watched: HashMap<String, bool>,
    favourite: HashMap<String, bool>,
}

pub struct LocalFolder {
    id: String,
    name: String,
    root: PathBuf,
    state_path: PathBuf,
    state: Mutex<State>,
    items: Vec<MediaItem>,
    files: HashMap<String, PathBuf>,
    recurse: bool,
    sidecar: String,
}

#[derive(Default, Deserialize)]
struct Sidecar {
    title: Option<String>,
    overview: Option<String>,
    year: Option<u16>,
    genres: Option<Vec<String>>,
    rating: Option<String>,
    cast: Option<Vec<String>>,
    runtime_minutes: Option<u32>,
    anime: Option<bool>,
}

fn is_video(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXT.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn split_year(name: &str) -> (String, Option<u16>) {
    let n = name.trim();
    if let Some(open) = n.rfind('(')
        && n.ends_with(')')
        && let Ok(y) = n[open + 1..n.len() - 1].parse::<u16>()
    {
        return (n[..open].trim().to_string(), Some(y));
    }
    (n.to_string(), None)
}

pub fn parse_episode(stem: &str) -> Option<(u32, u32)> {
    let lower = stem.to_lowercase();
    let b = lower.as_bytes();
    for i in 0..b.len() {
        if b[i] == b's' {
            let mut j = i + 1;
            let ss = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > ss && j < b.len() && b[j] == b'e' {
                let es = j + 1;
                let mut k = es;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                if k > es {
                    return Some((lower[ss..j].parse().ok()?, lower[es..k].parse().ok()?));
                }
            }
        }
    }
    None
}

fn read_sidecar(kind: &str, base: &Path) -> Sidecar {
    let json = base.with_extension("json");
    if matches!(kind, "both" | "json")
        && let Ok(t) = std::fs::read_to_string(&json)
        && let Ok(s) = serde_json::from_str::<Sidecar>(&t)
    {
        return s;
    }
    if !matches!(kind, "both" | "nfo") {
        return Sidecar::default();
    }
    let nfo = base.with_extension("nfo");
    if let Ok(t) = std::fs::read_to_string(&nfo) {
        let tag = |name: &str| -> Option<String> {
            let open = format!("<{name}>");
            let close = format!("</{name}>");
            let a = t.find(&open)? + open.len();
            let b = t[a..].find(&close)? + a;
            Some(t[a..b].trim().to_string())
        };
        let mut genres = Vec::new();
        let mut rest = t.as_str();
        while let Some(a) = rest.find("<genre>") {
            if let Some(b) = rest[a..].find("</genre>") {
                genres.push(rest[a + 7..a + b].trim().to_string());
                rest = &rest[a + b + 8..];
            } else {
                break;
            }
        }
        return Sidecar {
            title: tag("title"),
            overview: tag("plot"),
            year: tag("year").and_then(|y| y.parse().ok()),
            genres: if genres.is_empty() {
                None
            } else {
                Some(genres)
            },
            ..Default::default()
        };
    }
    Sidecar::default()
}

fn art(seed: u64, backdrop: bool) -> Vec<Image> {
    let mut v = vec![Image {
        kind: ImageKind::Poster,
        url: None,
        blurhash: None,
        accent: None,
        size: None,
        seed,
    }];
    if backdrop {
        v.push(Image {
            kind: ImageKind::Backdrop,
            url: None,
            blurhash: None,
            accent: None,
            size: None,
            seed: seed ^ 0xb4,
        });
    }
    v
}

impl LocalFolder {
    pub fn open(id: &str, name: &str, root: &Path, state_path: PathBuf) -> LocalFolder {
        let state: State = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut lf = LocalFolder {
            id: id.to_string(),
            name: name.to_string(),
            root: root.to_path_buf(),
            state_path,
            state: Mutex::new(state),
            items: Vec::new(),
            files: HashMap::new(),
            recurse: true,
            sidecar: "both".to_string(),
        };
        lf.scan();
        lf
    }

    pub fn configure(&mut self, recurse: bool, sidecar: &str) {
        self.recurse = recurse;
        self.sidecar = sidecar.to_string();
        self.items.clear();
        self.files.clear();
        self.scan();
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    fn mid(&self, s: &str) -> MediaId {
        MediaId::new(&self.id, s)
    }

    fn scan(&mut self) {
        let mut dirs: Vec<PathBuf> = match std::fs::read_dir(&self.root) {
            Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
            Err(_) => return,
        };
        dirs.sort();
        for d in dirs {
            if d.is_dir() {
                if self.recurse {
                    self.scan_entry(&d);
                }
            } else if is_video(&d) {
                self.add_movie(&d);
            }
        }
    }

    fn videos_in(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && is_video(p))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    fn scan_entry(&mut self, dir: &Path) {
        let has_season_dirs = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok()).any(|e| {
                    e.path().is_dir()
                        && e.file_name()
                            .to_string_lossy()
                            .to_lowercase()
                            .starts_with("season")
                })
            })
            .unwrap_or(false);
        if has_season_dirs {
            self.add_series(dir);
        } else if let Some(v) = Self::videos_in(dir).first().cloned() {
            self.add_movie(&v);
        }
    }

    fn add_movie(&mut self, file: &Path) {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled");
        let side = read_sidecar(&self.sidecar, &file.with_extension(""));
        let (title, year) = split_year(stem);
        let key = format!("movie-{:016x}", fnv(stem));
        let mut m = MediaItem::new(
            self.mid(&key),
            MediaKind::Movie,
            side.title.clone().unwrap_or(title),
        );
        m.year = side.year.or(year);
        m.overview = side.overview;
        m.genres = side.genres.unwrap_or_default();
        m.content_rating = side.rating;
        m.cast = side.cast.unwrap_or_default();
        m.runtime_secs = side.runtime_minutes.map(|r| r * 60);
        m.artwork = art(fnv(&key), true);
        self.files.insert(key, file.to_path_buf());
        self.items.push(m);
    }

    fn add_series(&mut self, dir: &Path) {
        let folder = dir.file_name().and_then(|s| s.to_str()).unwrap_or("Series");
        let side = read_sidecar(&self.sidecar, &dir.join("series"));
        let (title, year) = split_year(folder);
        let key = format!("series-{:016x}", fnv(folder));
        let kind = if side.anime.unwrap_or(false) {
            MediaKind::Anime
        } else {
            MediaKind::Show
        };
        let mut show = MediaItem::new(
            self.mid(&key),
            kind.clone(),
            side.title.clone().unwrap_or(title),
        );
        show.year = side.year.or(year);
        show.overview = side.overview;
        show.genres = side.genres.unwrap_or_default();
        show.artwork = art(fnv(&key), true);
        let mut seasons: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        seasons.sort();
        let mut season_items = Vec::new();
        let mut episode_items = Vec::new();
        let mut absolute = 0u32;
        for sd in seasons {
            let sname = sd.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let sn: u32 = sname
                .to_lowercase()
                .trim_start_matches("season")
                .trim()
                .parse()
                .unwrap_or(1);
            let skey = format!("{key}-s{sn}");
            let mut season =
                MediaItem::new(self.mid(&skey), MediaKind::Season, format!("Season {sn}"));
            season.parent = Some(self.mid(&key));
            season.season_number = Some(sn);
            season.artwork = art(fnv(&skey), false);
            let mut count = 0;
            for f in Self::videos_in(&sd) {
                let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let (s, e) = parse_episode(stem).unwrap_or((sn, count + 1));
                absolute += 1;
                let ekey = format!("{key}-s{s}e{e}");
                let eside = read_sidecar(&self.sidecar, &f.with_extension(""));
                let mut ep = MediaItem::new(
                    self.mid(&ekey),
                    MediaKind::Episode,
                    eside.title.unwrap_or_else(|| format!("Episode {e}")),
                );
                ep.parent = Some(self.mid(&skey));
                ep.season_number = Some(s);
                ep.episode_number = Some(e);
                if kind == MediaKind::Anime {
                    ep.absolute_number = Some(absolute);
                }
                ep.overview = eside.overview;
                ep.runtime_secs = eside.runtime_minutes.map(|r| r * 60);
                ep.artwork = vec![Image {
                    kind: ImageKind::Thumb,
                    url: None,
                    blurhash: None,
                    accent: None,
                    size: None,
                    seed: fnv(&ekey),
                }];
                self.files.insert(ekey, f.clone());
                episode_items.push(ep);
                count += 1;
            }
            season.child_count = Some(count);
            season_items.push(season);
        }
        show.child_count = Some(if kind == MediaKind::Anime {
            absolute
        } else {
            season_items.len() as u32
        });
        self.items.push(show);
        self.items.extend(season_items);
        self.items.extend(episode_items);
    }

    fn overlay(&self, it: &MediaItem) -> MediaItem {
        let st = self.state.lock().unwrap();
        let mut m = it.clone();
        if let Some(r) = st.resume.get(&m.id.id) {
            m.resume_secs = if *r == 0 { None } else { Some(*r) };
        }
        if let Some(w) = st.watched.get(&m.id.id) {
            m.watched = *w;
        }
        if let Some(f) = st.favourite.get(&m.id.id) {
            m.favourite = *f;
        }
        m
    }

    fn lookup(&self, id: &MediaId) -> ProviderResult<&MediaItem> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        self.items
            .iter()
            .find(|i| i.id == *id)
            .ok_or(ProviderError::NotFound)
    }

    fn save(&self) {
        let st = self.state.lock().unwrap().clone();
        if let Ok(t) = serde_json::to_string(&st) {
            if let Err(e) = std::fs::write(&self.state_path, t) {
                log::warn!("local folder watch state not saved: {e}");
            }
        }
    }

    fn top(&self, kinds: &[MediaKind]) -> Vec<MediaItem> {
        self.items
            .iter()
            .filter(|i| i.parent.is_none() && kinds.contains(&i.kind))
            .map(|i| self.overlay(i))
            .collect()
    }

    fn row(&self, row: &str) -> ProviderResult<Vec<MediaItem>> {
        match row {
            "continue" => Ok(self
                .items
                .iter()
                .map(|i| self.overlay(i))
                .filter(|i| i.resume_secs.is_some() && !i.watched && i.kind.is_playable())
                .collect()),
            "next_up" => Ok(Vec::new()),
            "latest" => {
                let mut v = self.top(&[MediaKind::Movie, MediaKind::Show, MediaKind::Anime]);
                v.sort_by_key(|i| std::cmp::Reverse(i.year));
                Ok(v)
            }
            "movies" => Ok(self.top(&[MediaKind::Movie])),
            "shows" => Ok(self.top(&[MediaKind::Show, MediaKind::Anime])),
            _ => Err(ProviderError::NotFound),
        }
    }
}

#[async_trait]
impl Provider for LocalFolder {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        "folder"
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

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        ctx.cancel.check()?;
        if self.root.is_dir() {
            Ok(Health::Ok)
        } else {
            Err(ProviderError::Offline)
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

    async fn play_report(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<tv_core::playback::PlayReport> {
        ctx.cancel.check()?;
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        Ok(tv_core::playback::PlayReport::direct_play())
    }
}

#[async_trait]
impl Browse for LocalFolder {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        let mut v = Vec::new();
        if !self.top(&[MediaKind::Movie]).is_empty() {
            v.push(Section {
                id: "movies".into(),
                title: "Movies".into(),
                kind: MediaKind::Movie,
            });
        }
        if !self.top(&[MediaKind::Show, MediaKind::Anime]).is_empty() {
            v.push(Section {
                id: "shows".into(),
                title: "Shows".into(),
                kind: MediaKind::Show,
            });
        }
        Ok(v)
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        paged(self.row(section)?, &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        let row = |id: &str, title: &str, role: RowRole, kind: MediaKind| HomeRow {
            id: id.into(),
            title: title.into(),
            role,
            kind,
        };
        let mut rows = vec![
            row(
                "continue",
                "Continue watching",
                RowRole::ContinueWatching,
                MediaKind::Movie,
            ),
            row(
                "latest",
                "Recently added",
                RowRole::Latest,
                MediaKind::Movie,
            ),
        ];
        for s in self.sections(ctx).await? {
            rows.push(row(&s.id, &s.title, RowRole::Collection, s.kind));
        }
        Ok(rows)
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        paged(self.row(row)?, &page)
    }
}

#[async_trait]
impl Search for LocalFolder {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        let q = query.trim();
        if q.is_empty() {
            return paged(Vec::new(), &page);
        }
        let hits = tv_core::text_match::rank(
            q,
            self.items.iter().filter(|i| i.parent.is_none()),
            |i| i.title.as_str(),
            |i| i.genres.as_slice(),
        )
        .into_iter()
        .map(|i| self.overlay(i))
        .collect();
        paged(hits, &page)
    }

    async fn names(&self, _ctx: &Ctx) -> Vec<String> {
        self.items
            .iter()
            .filter(|i| i.parent.is_none())
            .map(|i| i.title.clone())
            .collect()
    }
}

#[async_trait]
impl DetailsCap for LocalFolder {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        ctx.cancel.check()?;
        let item = self.overlay(self.lookup(id)?);
        let children = self
            .items
            .iter()
            .filter(|i| i.parent.as_ref() == Some(id))
            .map(|i| self.overlay(i))
            .collect();
        Ok(Details {
            item,
            children,
            similar: Vec::new(),
        })
    }
}

#[async_trait]
impl Playable for LocalFolder {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        ctx.cancel.check()?;
        let item = self.overlay(self.lookup(id)?);
        if !item.kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        let file = self.files.get(&id.id).ok_or(ProviderError::NotFound)?;
        Ok(vec![Stream {
            url: format!("file://{}", file.display()),
            headers: Vec::new(),
            container: file
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_string),
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs: item.resume_secs.unwrap_or(0),
            colour: None,
            live: item.is_live(),
            audio_only: false,
        }])
    }
}

#[async_trait]
impl Progress for LocalFolder {
    async fn report(&self, ctx: &Ctx, id: &MediaId, report: ProgressReport) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        {
            let mut st = self.state.lock().unwrap();
            if report.finished {
                st.resume.insert(id.id.clone(), 0);
                st.watched.insert(id.id.clone(), true);
            } else {
                st.resume.insert(id.id.clone(), report.position_secs);
            }
        }
        self.save();
        Ok(())
    }

    async fn set_watched(&self, ctx: &Ctx, id: &MediaId, watched: bool) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.state
            .lock()
            .unwrap()
            .watched
            .insert(id.id.clone(), watched);
        self.save();
        Ok(())
    }

    async fn set_favourite(&self, ctx: &Ctx, id: &MediaId, favourite: bool) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.state
            .lock()
            .unwrap()
            .favourite
            .insert(id.id.clone(), favourite);
        self.save();
        Ok(())
    }
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::local_folder_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let path = e
                .path
                .clone()
                .ok_or(ProviderError::Other("local_folder needs a path".into()))?;
            let name = e.name.clone().unwrap_or_else(|| "Folder".into());
            let state = Path::new(&path).join(".tvbench-state.json");
            let mut lf = LocalFolder::open(&e.id, &name, Path::new(&path), state);
            lf.configure(
                e.options.get("recurse").map(String::as_str) != Some("false"),
                e.options
                    .get("sidecar")
                    .map(String::as_str)
                    .unwrap_or("both"),
            );
            Ok(Arc::new(lf) as Arc<dyn Provider>)
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_numbers_parse_from_names() {
        assert_eq!(parse_episode("Color Bars S01E02"), Some((1, 2)));
        assert_eq!(parse_episode("show.s10e113.mkv"), Some((10, 113)));
        assert_eq!(parse_episode("no numbers here"), None);
    }

    #[test]
    fn year_is_split_from_the_folder_name() {
        assert_eq!(
            split_year("Test Pattern (2020)"),
            ("Test Pattern".into(), Some(2020))
        );
        assert_eq!(split_year("Plain"), ("Plain".into(), None));
        assert_eq!(
            split_year("Odd (not a year)"),
            ("Odd (not a year)".into(), None)
        );
    }
}
