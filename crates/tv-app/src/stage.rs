use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use tv_core::geom::Color;
use tv_core::media::{ImageKind, MediaItem};
use tv_render::{Gpu, Renderer, TextureId};

use crate::art::{self, Style};

pub struct Stage {
    pub r: Renderer,
    posters: HashMap<u64, (TextureId, Color)>,
    backs: HashMap<u64, (TextureId, Color)>,
}

impl Stage {
    pub fn new() -> Result<Stage> {
        let gpu = Arc::new(Gpu::headless()?);
        Ok(Stage::with_gpu(gpu)?)
    }

    pub fn with_gpu(gpu: Arc<Gpu>) -> Result<Stage> {
        Ok(Stage {
            r: Renderer::new(gpu)?,
            posters: HashMap::new(),
            backs: HashMap::new(),
        })
    }

    pub fn poster_for(&mut self, item: &MediaItem) -> (TextureId, Color) {
        let seed = poster_seed(item);
        if let Some(v) = self.posters.get(&seed) {
            return *v;
        }
        let style = art::style_for(&item.kind);
        let (w, h) = if matches!(style, Style::Still) {
            (384, 216)
        } else {
            (240, 360)
        };
        let a = art::generate(seed, w, h, style);
        let id = self.r.create_texture(a.w, a.h, &a.rgba);
        self.posters.insert(seed, (id, a.accent));
        (id, a.accent)
    }

    pub fn backdrop_for(&mut self, item: &MediaItem) -> (TextureId, Color) {
        let seed = backdrop_seed(item);
        if let Some(v) = self.backs.get(&seed) {
            return *v;
        }
        let style = match art::style_for(&item.kind) {
            Style::Album => Style::Album,
            Style::Anime => Style::Anime,
            _ => Style::Still,
        };
        let a = art::generate(seed, 512, 288, style);
        let id = self.r.create_texture(a.w, a.h, &a.rgba);
        self.backs.insert(seed, (id, a.accent));
        (id, a.accent)
    }

    pub fn backdrop_by_seed(&mut self, seed: u64) -> Option<(TextureId, Color)> {
        self.backs.get(&seed).copied()
    }
}

pub fn has_poster(item: &MediaItem) -> bool {
    item.image(ImageKind::Poster).is_some() || item.image(ImageKind::Thumb).is_some()
}

pub fn poster_seed(item: &MediaItem) -> u64 {
    item.image(ImageKind::Poster)
        .or_else(|| item.image(ImageKind::Thumb))
        .map(|i| i.seed)
        .unwrap_or_else(|| item.art_seed())
}

pub fn backdrop_seed(item: &MediaItem) -> u64 {
    item.image(ImageKind::Backdrop)
        .map(|i| i.seed)
        .unwrap_or_else(|| poster_seed(item) ^ 0x51ed)
}
