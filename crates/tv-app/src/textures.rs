use std::collections::HashMap;
use std::sync::Arc;

use glass_bench_core::geom::Color;
use glass_bench_core::motion::{Ease, Tween};
use glass_bench_render::{Renderer, TextureId};
use tv_core::media::{ImageKind, MediaItem};

use crate::art::{self, Style};
use crate::art_size::{self, Limits, Role};
use crate::images::{DiskCache, Fetcher, ImagePipeline, ImageSource};

pub const POSTER_SIZE: (u32, u32) = (240, 360);
pub const STILL_SIZE: (u32, u32) = (384, 216);
pub const BACKDROP_SIZE: (u32, u32) = (512, 288);
pub const UPLOADS_PER_FRAME: usize = 3;

pub fn sized_url(url: &str, size: (u32, u32), crop: bool) -> String {
    if !url.contains("/Images/") {
        return url.to_string();
    }
    if size.1 == 0 {
        return width_url(url, size.0);
    }
    let base = strip_size_params(url);
    let sep = if base.contains('?') { '&' } else { '?' };
    let mut out = format!("{base}{sep}maxWidth={}&maxHeight={}", size.0, size.1);
    if crop {
        out.push_str(&format!("&fillWidth={}&fillHeight={}", size.0, size.1));
    }
    out
}

fn strip_size_params(url: &str) -> String {
    url.split('&')
        .filter(|p| {
            !(p.starts_with("maxWidth=")
                || p.starts_with("maxHeight=")
                || p.starts_with("fillWidth=")
                || p.starts_with("fillHeight="))
        })
        .collect::<Vec<_>>()
        .join("&")
}

pub fn width_url(url: &str, width: u32) -> String {
    if !url.contains("/Images/") {
        return url.to_string();
    }
    let base = strip_size_params(url);
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}maxWidth={width}")
}

struct GeneratedFetcher;

impl Fetcher for GeneratedFetcher {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        match s {
            ImageSource::Generated { seed, kind } => {
                let (style, (w, h)) = decode_kind(*kind);
                let a = art::generate(*seed, w, h, style);
                let img = image::RgbaImage::from_raw(w, h, a.rgba).ok_or("bad size")?;
                let mut out = Vec::new();
                img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                Ok(out)
            }
            ImageSource::Sheet(u) if u.starts_with("demo://") => demo_sheet(u),
            ImageSource::Url(u) if u.starts_with(ICON_PREFIX) => {
                http_get_bounded(&u[ICON_PREFIX.len()..], ICON_TIMEOUT, ICON_MAX_BYTES)
            }
            ImageSource::Url(u) | ImageSource::Sheet(u) => http_get(u),
        }
    }
}

pub const ICON_PREFIX: &str = "icon+";
const ICON_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
const ICON_MAX_BYTES: u64 = 1 << 20;

pub fn http_get_bounded(
    url: &str,
    timeout: std::time::Duration,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

pub const DEMO_SHEET_CELLS: (u32, u32, u32, u32) = (10, 10, 32, 18);

pub fn demo_cell_colour(col: u32, row: u32) -> [u8; 4] {
    let n = row * DEMO_SHEET_CELLS.0 + col;
    [
        ((n * 53) % 200 + 40) as u8,
        ((n * 97) % 200 + 40) as u8,
        ((n * 31) % 200 + 40) as u8,
        255,
    ]
}

fn demo_sheet(_url: &str) -> Result<Vec<u8>, String> {
    let (cols, rows, cw, ch) = DEMO_SHEET_CELLS;
    let img = image::RgbaImage::from_fn(cols * cw, rows * ch, |x, y| {
        let c = demo_cell_colour(x / cw, y / ch);
        let edge = (x % cw) / 4 + (y % ch) / 4;
        let shade = 255 - (edge.min(8) * 6) as u8;
        image::Rgba([
            (c[0] as u16 * shade as u16 / 255) as u8,
            (c[1] as u16 * shade as u16 / 255) as u8,
            (c[2] as u16 * shade as u16 / 255) as u8,
            255,
        ])
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn http_get(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .user_agent(concat!("tvbench/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(16 << 20)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

pub fn encode_kind(style: Style, backdrop: bool) -> u8 {
    let s = match style {
        Style::Film => 0,
        Style::Series => 1,
        Style::Anime => 2,
        Style::Album => 3,
        Style::Still => 4,
    };
    s | if backdrop { 8 } else { 0 }
}

fn decode_kind(k: u8) -> (Style, (u32, u32)) {
    let style = match k & 7 {
        0 => Style::Film,
        1 => Style::Series,
        2 => Style::Anime,
        3 => Style::Album,
        _ => Style::Still,
    };
    if k & 8 != 0 {
        (style, BACKDROP_SIZE)
    } else if style == Style::Still {
        (style, STILL_SIZE)
    } else {
        (style, POSTER_SIZE)
    }
}

#[derive(Clone, Copy)]
pub struct Ready {
    pub tex: TextureId,
    pub accent: Color,
    pub fade: f32,
    pub size: (u32, u32),
}

type SlotKey = (ImageSource, u32, u32);

struct Group {
    id: u64,
    placeholder: SlotKey,
    full: SlotKey,
    stale: Option<SlotKey>,
}

pub struct BackdropPlan {
    pub group: u64,
    pub placeholder: (ImageSource, (u32, u32)),
    pub full: (ImageSource, (u32, u32)),
}

struct Slot {
    id: u64,
    tex: Option<(TextureId, Color, (u32, u32))>,
    fade: Tween,
    failed: bool,
}

pub struct Textures {
    pipeline: ImagePipeline,
    slots: HashMap<(ImageSource, u32, u32), Slot>,
    by_request: HashMap<u64, (ImageSource, u32, u32)>,
    groups: Vec<Group>,
    dead: Vec<TextureId>,
    pub limits: Limits,
    pub view: (u32, u32),
    pub ui_scale: f32,
    pub uploads_total: u64,
    pub max_uploads_in_a_frame: usize,
}

fn average_accent(rgba: &[u8]) -> Color {
    let mut acc = [0.0f32; 3];
    let mut wsum = 0.0f32;
    for px in rgba.as_chunks::<4>().0.iter().step_by(7) {
        let c = [
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        ];
        let sat = c.iter().cloned().fold(0.0, f32::max) - c.iter().cloned().fold(1.0, f32::min);
        let w = sat * sat + 0.001;
        for i in 0..3 {
            acc[i] += c[i] * w;
        }
        wsum += w;
    }
    let mut a = [acc[0] / wsum, acc[1] / wsum, acc[2] / wsum];
    let mx = a.iter().cloned().fold(0.0, f32::max).max(0.01);
    for v in &mut a {
        *v = (*v / mx * 0.95).clamp(0.0, 1.0);
    }
    Color::new(a[0], a[1], a[2], 1.0)
}

impl Textures {
    pub fn new(fetcher: Arc<dyn Fetcher>, cache: DiskCache) -> Textures {
        Textures {
            pipeline: ImagePipeline::new(fetcher, cache, 3),
            slots: HashMap::new(),
            by_request: HashMap::new(),
            groups: Vec::new(),
            dead: Vec::new(),
            limits: Limits::detect(8192),
            view: (1920, 1080),
            ui_scale: 1.0,
            uploads_total: 0,
            max_uploads_in_a_frame: 0,
        }
    }

    pub fn for_demo() -> Textures {
        let dir = std::env::var("TVBENCH_CACHE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| crate::images::default_cache_dir());
        Textures::new(Arc::new(GeneratedFetcher), DiskCache::new(dir, 256 << 20))
    }

    pub fn tile_source(
        item: &MediaItem,
        tile_aspect: f32,
        drawn_px: u32,
        limits: &Limits,
    ) -> (ImageSource, (u32, u32)) {
        let wide = tile_aspect > 1.0;
        let fallback = if wide {
            ImageKind::Thumb
        } else {
            ImageKind::Poster
        };
        let img = item.pick_image(tile_aspect);
        let kind = img.map(|i| i.kind).unwrap_or(fallback);
        let (src, _) = Self::source_of(item, img, kind);
        let role = if wide { Role::Still } else { Role::Poster };
        let size = art_size::tile_size(role, drawn_px, limits);
        let src = match (src, img) {
            (ImageSource::Url(u), Some(i)) => {
                ImageSource::Url(sized_url(&u, size, i.needs_crop(tile_aspect)))
            }
            (s, _) => s,
        };
        (src, size)
    }

    pub fn source_for(item: &MediaItem, kind: ImageKind) -> (ImageSource, (u32, u32)) {
        Self::source_of(item, item.image(kind), kind)
    }

    fn source_of(
        item: &MediaItem,
        img: Option<&tv_core::media::Image>,
        kind: ImageKind,
    ) -> (ImageSource, (u32, u32)) {
        let style = art::style_for(&item.kind);
        let backdrop = kind == ImageKind::Backdrop;
        let size = if backdrop {
            BACKDROP_SIZE
        } else if matches!(kind, ImageKind::Thumb) {
            STILL_SIZE
        } else {
            POSTER_SIZE
        };
        let src = match img.and_then(|i| i.url.clone()) {
            Some(u) => ImageSource::Url(u),
            None => {
                let seed = img
                    .map(|i| i.seed)
                    .unwrap_or_else(|| item.art_seed() ^ 0x51ed);
                let st = if (backdrop && !matches!(style, Style::Anime | Style::Album))
                    || matches!(kind, ImageKind::Thumb)
                {
                    Style::Still
                } else {
                    style
                };
                ImageSource::Generated {
                    seed,
                    kind: encode_kind(st, backdrop),
                }
            }
        };
        (src, size)
    }

    pub fn backdrop_plan(&self, item: &MediaItem, group: u64) -> BackdropPlan {
        let (src, _) = Self::source_for(item, ImageKind::Backdrop);
        let source_w = item
            .image(ImageKind::Backdrop)
            .and_then(|i| i.size)
            .map(|s| s.0);
        let ImageSource::Url(url) = src else {
            let one = (src, (art_size::PLACEHOLDER_WIDTH, 0));
            return BackdropPlan {
                group,
                placeholder: one.clone(),
                full: one,
            };
        };
        let w = art_size::backdrop_width(self.view.0, source_w, &self.limits);
        let small = w.min(art_size::PLACEHOLDER_WIDTH);
        let full = (ImageSource::Url(width_url(&url, w)), (w, 0));
        let placeholder = (ImageSource::Url(width_url(&url, small)), (small, 0));
        BackdropPlan {
            group,
            placeholder,
            full,
        }
    }

    pub fn want_backdrop(&mut self, plan: &BackdropPlan) {
        self.want(plan.placeholder.0.clone(), plan.placeholder.1);
        self.want(plan.full.0.clone(), plan.full.1);
        let placeholder = (
            plan.placeholder.0.clone(),
            plan.placeholder.1.0,
            plan.placeholder.1.1,
        );
        let full = (plan.full.0.clone(), plan.full.1.0, plan.full.1.1);
        let at = self.groups.iter().position(|g| g.id == plan.group);
        let mut group = match at {
            Some(i) => self.groups.remove(i),
            None => Group {
                id: plan.group,
                placeholder: placeholder.clone(),
                full: full.clone(),
                stale: None,
            },
        };
        if group.full != full {
            if let Some(old) = group.stale.take() {
                self.drop_slot(&old, &group);
            }
            if group.full != group.placeholder {
                group.stale = Some(group.full.clone());
            }
            group.full = full.clone();
        }
        if group.placeholder != placeholder {
            let old = std::mem::replace(&mut group.placeholder, placeholder);
            self.drop_slot(&old, &group);
        }
        if group.stale.as_ref() == Some(&group.full) {
            group.stale = None;
        }
        self.groups.push(group);
        while self.groups.len() > art_size::BACKDROP_LIVE_GROUPS {
            let g = self.groups.remove(0);
            for k in [
                Some(g.placeholder.clone()),
                Some(g.full.clone()),
                g.stale.clone(),
            ]
            .into_iter()
            .flatten()
            {
                self.remove_slot(&k);
            }
        }
    }

    fn remove_slot(&mut self, key: &SlotKey) {
        if let Some(slot) = self.slots.remove(key) {
            self.by_request.remove(&slot.id);
            if let Some((tex, _, _)) = slot.tex {
                self.dead.push(tex);
            }
        }
    }

    fn drop_slot(&mut self, key: &SlotKey, keep_for: &Group) {
        if *key == keep_for.full
            || *key == keep_for.placeholder
            || keep_for.stale.as_ref() == Some(key)
        {
            return;
        }
        self.remove_slot(key);
    }

    pub fn backdrop_layers(&self, group: u64) -> (Option<Ready>, Option<Ready>) {
        let Some(g) = self.groups.iter().find(|g| g.id == group) else {
            return (None, None);
        };
        let get = |k: &SlotKey| self.get(&k.0, (k.1, k.2));
        let over = get(&g.full);
        if over.map(|o| o.fade >= 1.0).unwrap_or(false) {
            return (None, over);
        }
        let under = g.stale.as_ref().and_then(get).or_else(|| {
            (g.placeholder != g.full)
                .then(|| get(&g.placeholder))
                .flatten()
        });
        (under, over)
    }

    pub fn live_backdrop_textures(&self) -> usize {
        self.groups
            .iter()
            .flat_map(|g| {
                [Some(&g.placeholder), Some(&g.full), g.stale.as_ref()]
                    .into_iter()
                    .flatten()
            })
            .filter(|k| self.slots.get(*k).map(|s| s.tex.is_some()).unwrap_or(false))
            .count()
    }

    pub fn want(&mut self, source: ImageSource, size: (u32, u32)) {
        let key = (source.clone(), size.0, size.1);
        if self.slots.contains_key(&key) {
            return;
        }
        let id = self.pipeline.request(source, size.0, size.1);
        self.by_request.insert(id, key.clone());
        self.slots.insert(
            key,
            Slot {
                id,
                tex: None,
                fade: Tween::new(0.0),
                failed: false,
            },
        );
    }

    pub fn get(&self, source: &ImageSource, size: (u32, u32)) -> Option<Ready> {
        let s = self.slots.get(&(source.clone(), size.0, size.1))?;
        let (tex, accent, size) = s.tex?;
        Some(Ready {
            tex,
            accent,
            fade: s.fade.value(),
            size,
        })
    }

    pub fn failed(&self, source: &ImageSource, size: (u32, u32)) -> bool {
        self.slots
            .get(&(source.clone(), size.0, size.1))
            .map(|s| s.failed)
            .unwrap_or(false)
    }

    pub fn pump(&mut self, r: &mut Renderer, reduced: bool) -> usize {
        for tex in self.dead.drain(..) {
            r.remove_texture(tex);
        }
        let mut loaded = Vec::new();
        let mut bytes = 0usize;
        while loaded.len() < UPLOADS_PER_FRAME && bytes < art_size::UPLOAD_BYTES_PER_FRAME {
            let Some(l) = self.pipeline.poll(1).pop() else {
                break;
            };
            if let Ok(d) = &l.result {
                bytes += d.rgba.len();
            }
            loaded.push(l);
        }
        let n = loaded.len();
        for l in loaded {
            let Some(key) = self.by_request.remove(&l.id) else {
                continue;
            };
            let Some(slot) = self.slots.get_mut(&key) else {
                continue;
            };
            let _ = slot.id;
            match l.result {
                Ok(d) => {
                    let accent = average_accent(&d.rgba);
                    let tex = r.create_texture(d.w, d.h, &d.rgba);
                    slot.tex = Some((tex, accent, (d.w, d.h)));
                    slot.fade
                        .retarget(1.0, if reduced { 0.0 } else { 0.28 }, Ease::OutQuad);
                    self.uploads_total += 1;
                }
                Err(_) => slot.failed = true,
            }
        }
        self.max_uploads_in_a_frame = self.max_uploads_in_a_frame.max(n);
        n
    }

    pub fn step(&mut self, dt: f32) {
        for s in self.slots.values_mut() {
            s.fade.step(dt);
        }
    }

    pub fn in_flight(&self) -> usize {
        self.pipeline.in_flight()
    }
}
