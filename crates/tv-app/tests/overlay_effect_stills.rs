use std::path::Path;
use std::sync::Arc;

use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Painter};
use glass_bench_widgets::Role;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::live::{GuideStatus, ProgrammeInfo};
use tv_app::menu_panel::{MenuPanel, MenuSpec};
use tv_app::overlay_cards::{CardLine, OverlayCards};
use tv_app::overlay_view::MenuItem;
use tv_app::programme_card::ProgrammeCard;
use tv_app::radio_screen::{RadioLook, RadioScreen};
use tv_app::stage::Stage;
use tv_core::media::{MediaId, Programme};

const SIZES: [(f32, f32); 2] = [(1280.0, 720.0), (390.0, 844.0)];

fn save(st: &mut Stage, p: &Painter, dir: &Path, name: &str, w: f32, h: f32) {
    st.r.render(p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    write_png(
        &dir.join(format!("{name}_{}x{}.png", w as u32, h as u32)),
        fw,
        fh,
        &rgba,
    )
    .unwrap();
}

fn info() -> ProgrammeInfo {
    let id = MediaId::new("demo", "ch1");
    ProgrammeInfo {
        id: id.clone(),
        number: "7".into(),
        name: "Channel Seven".into(),
        now: Some(Programme::new(id.clone(), "Evening News", 0, 1800)),
        next: Some(Programme::new(id.clone(), "Weather", 1800, 2400)),
        after: Some(Programme::new(id, "Late Film", 2400, 9000)),
        fraction: Some(0.4),
        elapsed: 720,
        remaining: 1080,
        status: GuideStatus::Ready,
        offset_minutes: None,
    }
}

#[test]
fn the_overlay_surface_stills_at_both_sizes() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    let dir = Path::new(&dir);
    let gpu = Arc::new(Gpu::headless().unwrap());
    for (w, h) in SIZES {
        let mut st = Stage::with_gpu(gpu.clone()).unwrap();
        let lay = Layout::new(w, h, 0);
        let bg = |p: &mut Painter| {
            p.fill(
                Rect::new(0.0, 0.0, w, h),
                0.0,
                Color::new(0.2, 0.3, 0.5, 1.0),
            )
        };

        let items: Vec<MenuItem> = (0..5)
            .map(|i| MenuItem {
                label: format!("Option {i}"),
                detail: "detail".into(),
                selected: i == 1,
                disabled: None,
            })
            .collect();
        let mut p = Painter::new(w, h);
        bg(&mut p);
        let mut menu = MenuPanel::default();
        menu.show(
            &mut p,
            &MenuSpec {
                title: "Audio",
                items: &items,
                first: 0,
                shown: 5,
                focus: 2,
                rect: Rect::new(w * 0.1, h * 0.1, w * 0.8, h * 0.7),
                head: 96.0,
                row_h: 76.0,
                reduced: true,
                accent: Color::WHITE,
                look: tv_app::ui::look(),
            },
        );
        save(&mut st, &p, dir, "menu_panel", w, h);

        let mut cards = OverlayCards::new();
        let mut p = Painter::new(w, h);
        bg(&mut p);
        cards.fitted_card(
            &mut p,
            (w * 0.1, 60.0),
            w * 0.8,
            &[
                CardLine::new("Title", Role::Title, 1),
                CardLine::new("Body text of the card", Role::Body, 2),
            ],
        );
        cards.text_card(
            &mut p,
            Rect::new(w * 0.1, h * 0.5, w * 0.8, 200.0),
            &[CardLine::new("Next episode", Role::Title, 1)],
            true,
            Some(Color::new(0.55, 0.78, 1.0, 0.9)),
        );
        save(&mut st, &p, dir, "cards", w, h);

        let mut p = Painter::new(w, h);
        bg(&mut p);
        let mut card = ProgrammeCard::default();
        card.panel(
            &mut p,
            Rect::new(w * 0.05, h * 0.1, w * 0.9, h * 0.8),
            &info(),
        );
        save(&mut st, &p, dir, "programme_panel", w, h);

        let mut p = Painter::new(w, h);
        bg(&mut p);
        let mut radio = RadioScreen::default();
        let mut card = ProgrammeCard::default();
        let i = info();
        radio.show(
            &mut card,
            &mut p,
            &lay,
            &RadioLook {
                title: "Radio One",
                entry: None,
                index: 0,
                now: 600,
                info: Some(&i),
                status: "Radio",
                reading: None,
                signal: None,
                phase_secs: 1.0,
            },
        );
        save(&mut st, &p, dir, "radio", w, h);

        let mut app = App::stress();
        app.wall_clock = Box::new(|| "12:00".to_string());
        app.wait_loaded();
        app.use_fake_player();
        app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
        app.wait_loaded();
        app.set_video_live(false);
        for _ in 0..6 {
            app.settle(0.05);
            st.begin_frame(1.0 / 60.0);
            let p = app.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
        }
        let p = app.paint(&mut st, w, h);
        save(&mut st, &p, dir, "now_playing", w, h);

        let mut p = Painter::new(w, h);
        bg(&mut p);
        let tile = 64.0;
        let per_row = ((w - 32.0) / (tile + 12.0)).floor().max(1.0) as usize;
        for (i, key) in tv_app::theme::ICON_KEYS.iter().enumerate() {
            let x = 16.0 + (i % per_row) as f32 * (tile + 12.0);
            let y = 16.0 + (i / per_row) as f32 * (tile + 12.0);
            tv_app::glyphs::icon_badge(&mut p, Rect::new(x, y, tile, tile), key);
        }
        let y = 16.0 + (tv_app::theme::ICON_KEYS.len().div_ceil(per_row) as f32) * (tile + 12.0);
        tv_app::glyphs::skip_glyph(&mut p, Rect::new(16.0, y, tile, tile), Color::WHITE);
        save(&mut st, &p, dir, "glyphs", w, h);

        let mut p = Painter::new(w, h);
        bg(&mut p);
        let mut osd = tv_app::debug_osd::DebugOsd::shown_from_start(true);
        for i in 0..140 {
            osd.frame(0.0, 4.0, 8.0 + (i % 23) as f32 * 3.0);
        }
        osd.paint(&mut p, &lay, None, "12:00");
        save(&mut st, &p, dir, "debug_osd", w, h);

        let mut radio = RadioScreen::default();
        let mut card = ProgrammeCard::default();
        let mut p = Painter::new(w, h);
        bg(&mut p);
        radio.show(
            &mut card,
            &mut p,
            &lay,
            &RadioLook {
                title: "Radio One",
                entry: None,
                index: 0,
                now: 600,
                info: None,
                status: "Radio",
                reading: Some(lumina_video_core::player_api::AudioReading {
                    frames: 1,
                    rms: 0.2,
                    peak: 0.4,
                }),
                signal: None,
                phase_secs: 1.0,
            },
        );
        save(&mut st, &p, dir, "radio_meter", w, h);

        let mut saver = App::new();
        saver.wall_clock = Box::new(|| "12:00".to_string());
        saver.wait_loaded();
        saver.settle(1.0);
        saver.idle_override = Some(5.0);
        saver.press(glass_bench_core::focus::Key::Up);
        saver.press(glass_bench_core::focus::Key::Down);
        saver.settle(8.0);
        for _ in 0..30 {
            saver.settle(0.05);
            st.begin_frame(1.0 / 60.0);
            let p = saver.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
        }
        let p = saver.paint(&mut st, w, h);
        save(&mut st, &p, dir, "screensaver", w, h);
    }
}
