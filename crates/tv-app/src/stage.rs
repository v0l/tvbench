use std::sync::Arc;

use anyhow::Result;
use glass_bench_core::geom::Color;
use glass_bench_render::{Gpu, Renderer};
use tv_core::media::{ImageKind, MediaItem};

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

const TMDB_LOGO: &[u8] = include_bytes!("../assets/tmdb/blue_short.png");

pub struct Stage {
    tmdb_logo: Option<(glass_bench_render::TextureId, (u32, u32))>,
    pub r: Renderer,
    pub tex: Textures,
    pub reduced: bool,
    pub clock: f32,
    pub wall: String,
    pub audio_output: crate::ui::AudioOut,
    pub cards: crate::overlay_cards::OverlayCards,
    pub menu_panel: crate::menu_panel::MenuPanel,
    pub bar_text: crate::bar_text::BarText,
    pub info_panel: crate::info_panel::InfoPanel,
    pub programme_card: crate::programme_card::ProgrammeCard,
    pub radio: crate::radio_screen::RadioScreen,
    pub live_cards: crate::live_cards::LiveCards,
    pub live_rows: crate::live_rows::LiveRows,
    pub shell_notes: crate::shell_notes::ShellNotes,
    pub scan_cards: crate::scan_cards::ScanCards,
    pub setup_cards: crate::setup_cards::SetupCards,
    pub pick_cards: crate::pick_cards::PickCards,
    pub result_titles: crate::result_titles::ResultTitles,
    pub now_playing: crate::now_playing::NowPlaying,
}

impl Stage {
    pub fn new() -> Result<Stage> {
        let gpu = Arc::new(Gpu::headless()?);
        Stage::with_gpu(gpu)
    }

    pub fn with_gpu(gpu: Arc<Gpu>) -> Result<Stage> {
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let mut st = Stage {
            tmdb_logo: None,
            r: renderer(gpu)?,
            tex: Textures::for_demo(),
            reduced: false,
            clock: 0.0,
            wall: String::new(),
            audio_output: (2, Vec::new()),
            cards: crate::overlay_cards::OverlayCards::new(),
            menu_panel: crate::menu_panel::MenuPanel::default(),
            bar_text: crate::bar_text::BarText::default(),
            info_panel: crate::info_panel::InfoPanel::default(),
            programme_card: crate::programme_card::ProgrammeCard::default(),
            radio: crate::radio_screen::RadioScreen::default(),
            live_cards: crate::live_cards::LiveCards::default(),
            live_rows: crate::live_rows::LiveRows::default(),
            shell_notes: crate::shell_notes::ShellNotes::default(),
            scan_cards: crate::scan_cards::ScanCards::default(),
            setup_cards: crate::setup_cards::SetupCards::default(),
            pick_cards: crate::pick_cards::PickCards::default(),
            result_titles: crate::result_titles::ResultTitles::default(),
            now_playing: crate::now_playing::NowPlaying::default(),
        };
        st.tex.limits = crate::art_size::Limits::detect(max_dim);
        Ok(st)
    }

    pub fn with_fetcher(
        gpu: Arc<Gpu>,
        fetcher: Arc<dyn Fetcher>,
        cache: DiskCache,
    ) -> Result<Stage> {
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let mut st = Stage {
            tmdb_logo: None,
            r: renderer(gpu)?,
            tex: Textures::new(fetcher, cache),
            reduced: false,
            clock: 0.0,
            wall: String::new(),
            audio_output: (2, Vec::new()),
            cards: crate::overlay_cards::OverlayCards::new(),
            menu_panel: crate::menu_panel::MenuPanel::default(),
            bar_text: crate::bar_text::BarText::default(),
            info_panel: crate::info_panel::InfoPanel::default(),
            programme_card: crate::programme_card::ProgrammeCard::default(),
            radio: crate::radio_screen::RadioScreen::default(),
            live_cards: crate::live_cards::LiveCards::default(),
            live_rows: crate::live_rows::LiveRows::default(),
            shell_notes: crate::shell_notes::ShellNotes::default(),
            scan_cards: crate::scan_cards::ScanCards::default(),
            setup_cards: crate::setup_cards::SetupCards::default(),
            pick_cards: crate::pick_cards::PickCards::default(),
            result_titles: crate::result_titles::ResultTitles::default(),
            now_playing: crate::now_playing::NowPlaying::default(),
        };
        st.tex.limits = crate::art_size::Limits::detect(max_dim);
        Ok(st)
    }

    pub fn begin_frame(&mut self, dt: f32) {
        self.clock += dt;
        self.cards.step(dt);
        self.menu_panel.step(dt);
        self.bar_text.step(dt);
        self.info_panel.step(dt);
        self.programme_card.step(dt);
        self.radio.step(dt);
        self.live_cards.step(dt);
        self.live_rows.step(dt);
        self.shell_notes.step(dt);
        self.scan_cards.step(dt);
        self.setup_cards.step(dt);
        self.pick_cards.step(dt);
        self.result_titles.step(dt);
        self.now_playing.step(dt);
        self.tex.step(dt);
        self.tex.pump(&mut self.r, self.reduced);
    }

    pub fn poster_for(
        &mut self,
        item: &MediaItem,
        tile_aspect: f32,
        drawn_px: f32,
    ) -> Option<Ready> {
        let drawn = (drawn_px * self.tex.ui_scale).ceil().max(1.0) as u32;
        let (src, size) = Textures::tile_source(item, tile_aspect, drawn, &self.tex.limits);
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

    pub fn tmdb_logo(&mut self) -> Option<Ready> {
        if self.tmdb_logo.is_none() {
            let art = crate::images::decode_whole(TMDB_LOGO)
                .inspect_err(|e| log::error!("the TMDB logo did not decode: {e}"))
                .ok()?;
            let tex = self.r.create_texture(art.w, art.h, &art.rgba);
            self.tmdb_logo = Some((tex, (art.w, art.h)));
        }
        let (tex, size) = self.tmdb_logo?;
        Some(Ready {
            tex,
            accent: crate::theme::Hue::Image.color(),
            fade: 1.0,
            size,
        })
    }

    pub fn sheet(&mut self, url: &str) -> Option<Ready> {
        let src = crate::images::ImageSource::Sheet(url.to_string());
        self.tex.want(src.clone(), (0, 0));
        self.tex.get(&src, (0, 0))
    }

    pub fn backdrop_for(&mut self, item: &MediaItem) -> Option<Ready> {
        let group = Stage::backdrop_key(item);
        let plan = self.tex.backdrop_plan(item, group);
        self.tex.want_backdrop(&plan);
        let (under, over) = self.tex.backdrop_layers(group);
        over.or(under)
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
        let (under, over) = self.tex.backdrop_layers(Stage::backdrop_key(item));
        over.or(under)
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
