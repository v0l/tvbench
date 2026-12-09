use std::sync::Arc;

use anyhow::Result;
use tv_core::geom::Color;
use tv_core::media::{ImageKind, MediaItem};
use glass_bench_render::{Gpu, Renderer};

use crate::images::{DiskCache, Fetcher};
use crate::textures::{Ready, Textures};

fn renderer(gpu: Arc<Gpu>) -> Result<Renderer> {
    let mut r = Renderer::new(gpu)?;
    if let Some(q) = glass_bench_render::Quality::from_env_var("TVBENCH_QUALITY") {
        r.quality = q;
    }
    Ok(r)
}

pub const ICON_SIZE: (u32, u32) = (96, 96);

pub struct Stage {
    pub r: Renderer,
    pub tex: Textures,
    pub reduced: bool,
    pub clock: f32,
    pub wall: String,
    pub audio_output: crate::ui::AudioOut,
}

impl Stage {
    pub fn new() -> Result<Stage> {
        let gpu = Arc::new(Gpu::headless()?);
        Stage::with_gpu(gpu)
    }

    pub fn with_gpu(gpu: Arc<Gpu>) -> Result<Stage> {
        Ok(Stage {
            r: renderer(gpu)?,
            tex: Textures::for_demo(),
            reduced: false,
            clock: 0.0,
            wall: String::new(),
            audio_output: (2, Vec::new()),
        })
    }

    pub fn with_fetcher(
        gpu: Arc<Gpu>,
        fetcher: Arc<dyn Fetcher>,
        cache: DiskCache,
    ) -> Result<Stage> {
        Ok(Stage {
            r: renderer(gpu)?,
            tex: Textures::new(fetcher, cache),
            reduced: false,
            clock: 0.0,
            wall: String::new(),
            audio_output: (2, Vec::new()),
        })
    }

    pub fn begin_frame(&mut self, dt: f32) {
        self.clock += dt;
        self.tex.step(dt);
        self.tex.pump(&mut self.r, self.reduced);
    }

    pub fn poster_for(&mut self, item: &MediaItem, tile_aspect: f32) -> Option<Ready> {
        let (src, size) = Textures::tile_source(item, tile_aspect);
        self.tex.want(src.clone(), size);
        self.tex.get(&src, size)
    }

    pub fn icon_for(&mut self, url: &str) -> Option<Ready> {
        let src = crate::images::ImageSource::Url(format!("{}{url}", crate::textures::ICON_PREFIX));
        self.tex.want(src.clone(), ICON_SIZE);
        self.tex.get(&src, ICON_SIZE)
    }

    pub fn icon_failed(&self, url: &str) -> bool {
        let src = crate::images::ImageSource::Url(format!("{}{url}", crate::textures::ICON_PREFIX));
        self.tex.failed(&src, ICON_SIZE)
    }

    pub fn sheet(&mut self, url: &str) -> Option<Ready> {
        let src = crate::images::ImageSource::Sheet(url.to_string());
        self.tex.want(src.clone(), (0, 0));
        self.tex.get(&src, (0, 0))
    }

    pub fn backdrop_for(&mut self, item: &MediaItem) -> Option<Ready> {
        let (src, size) = Textures::source_for(item, ImageKind::Backdrop);
        self.tex.want(src.clone(), size);
        self.tex.get(&src, size)
    }

    pub fn backdrop_key(item: &MediaItem) -> u64 {
        let (src, _) = Textures::source_for(item, ImageKind::Backdrop);
        match src {
            crate::images::ImageSource::Generated { seed, .. } => seed,
            crate::images::ImageSource::Url(u) | crate::images::ImageSource::Sheet(u) => {
                tv_core::media::fnv(&u)
            }
        }
    }

    pub fn backdrop_by_key(&self, item: &MediaItem) -> Option<Ready> {
        let (src, size) = Textures::source_for(item, ImageKind::Backdrop);
        self.tex.get(&src, size)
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

pub fn accent_or(r: Option<Ready>, fallback: Color) -> Color {
    r.map(|r| r.accent).unwrap_or(fallback)
}
