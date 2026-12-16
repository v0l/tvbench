use std::sync::Arc;

use glass_bench_render::Gpu;
use glass_bench_ui::QrModules;
use tv_app::app::App;
use tv_app::device_input::InputRouter;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use glass_bench::winit_keys::{key_name, mods_of};
use tv_core::about::{self, DONATE_ADDRESS, REPO_URL};
use winit::keyboard::{Key, ModifiersState, NamedKey};

const SIZES: [(f32, f32); 5] = [
    (390.0, 844.0),
    (412.0, 900.0),
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
];

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

struct Rig {
    app: App,
    router: InputRouter,
    at: f32,
}

impl Rig {
    fn new() -> Rig {
        let mut app = App::stress();
        app.wait_loaded();
        app.open_tab(tv_app::nav::Destination::Settings.index());
        app.settle(0.4);
        Rig {
            app,
            router: InputRouter::new(None),
            at: 0.0,
        }
    }

    fn press(&mut self, key: NamedKey) {
        let key = Key::Named(key);
        for down in [true, false] {
            self.at += 0.2;
            let events = self.router.window_keyboard(
                key_name(&key),
                down,
                false,
                mods_of(ModifiersState::empty()),
                None,
                self.at,
            );
            for e in events {
                self.app.input(e);
            }
        }
        self.app.settle(0.3);
    }

    fn open(&mut self, pref: Pref) {
        self.app.go_to_settings_row(pref);
        self.press(NamedKey::Enter);
        assert!(self.app.panel_open(), "{pref:?}");
    }
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<(String, f32, f32, f32, f32)> {
    for _ in 0..3 {
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
        app.step(1.0 / 60.0);
    }
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    p.text_boxes()
}

fn decode_screen(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<String> {
    frame(app, st, w, h);
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let (fw, fh) = (fw as usize, fh as usize);
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(fw, fh, |x, y| {
        let o = (y * fw + x) * 4;
        ((rgba[o] as u32 + rgba[o + 1] as u32 + rgba[o + 2] as u32) / 3) as u8
    });
    img.detect_grids()
        .into_iter()
        .filter_map(|g| g.decode().ok().map(|d| d.1))
        .collect()
}

fn write_still(st: &mut Stage, app: &mut App, w: f32, h: f32, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    frame(app, st, w, h);
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn the_donate_and_source_codes_decode_back_to_their_exact_text() {
    assert_eq!(about::donate_uri(), format!("bitcoin:{DONATE_ADDRESS}"));
    for (pref, want) in [
        (Pref::Donate, about::donate_uri()),
        (Pref::SourceCode, REPO_URL.to_string()),
    ] {
        let mut st = stage();
        for (w, h) in SIZES {
            let mut r = Rig::new();
            r.open(pref);
            assert_eq!(
                decode_screen(&mut r.app, &mut st, w, h),
                vec![want.clone()],
                "{pref:?} {w}x{h}"
            );
        }
    }
}

#[test]
fn the_about_screens_fit_every_window_without_cut_or_overlap() {
    let mut st = stage();
    let mut failures = Vec::new();
    for pref in [Pref::Donate, Pref::SourceCode, Pref::Licences] {
        for (w, h) in SIZES {
            let mut r = Rig::new();
            r.open(pref);
            let boxes = frame(&mut r.app, &mut st, w, h);
            let s = tv_app::layout::Layout::new(w, h, 0).scale;
            let scaled: Vec<_> = boxes.into_iter().collect();
            for v in tv_app::scenes::violations(&scaled, w, h, 0.0) {
                failures.push(format!("{pref:?} {w}x{h}: {v}"));
            }
            let want = match pref {
                Pref::Donate => DONATE_ADDRESS,
                Pref::SourceCode => REPO_URL,
                _ => "MIT License",
            };
            let joined: String = scaled
                .iter()
                .flat_map(|b| b.0.chars())
                .filter(|c| !c.is_whitespace())
                .collect();
            if !scaled.iter().any(|b| b.0.starts_with(want)) && !joined.contains(want) {
                failures.push(format!("{pref:?} {w}x{h}: no {want:?} on screen"));
            }
            if pref != Pref::Licences {
                let side = QrModules::new(&r.app_payload()).unwrap();
                let cell = side.fit(520.0 * s, 1.0);
                if cell < 2.0 {
                    failures.push(format!(
                        "{pref:?} {w}x{h}: modules smaller than 2 px ({cell})"
                    ));
                }
            }
            write_still(
                &mut st,
                &mut r.app,
                w,
                h,
                &format!("about_{pref:?}").to_lowercase(),
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

impl Rig {
    fn app_payload(&self) -> String {
        match self.app.panel_rows().first().map(|r| r.detail.clone()) {
            Some(d) if d == DONATE_ADDRESS => about::donate_uri(),
            Some(d) => d,
            None => String::new(),
        }
    }
}

#[test]
fn the_licence_panel_scrolls_with_the_keys_and_holds_every_licence() {
    let mut st = stage();
    let mut r = Rig::new();
    r.open(Pref::Licences);
    let first = frame(&mut r.app, &mut st, 1280.0, 720.0);
    assert!(first.iter().any(|b| b.0.starts_with("MIT License")));
    let lines = r.app.panel_rows();
    let text: String = lines
        .iter()
        .map(|l| l.title.clone())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("Permission is hereby granted, free of charge"));
    assert!(text.contains("LGPL"));
    for (licence, names) in about::third_party_groups() {
        assert!(text.contains(&licence), "{licence}");
        assert!(text.contains(&names[0]), "{}", names[0]);
    }
    for _ in 0..40 {
        r.press(NamedKey::ArrowDown);
    }
    let later = {
        for _ in 0..30 {
            frame(&mut r.app, &mut st, 1280.0, 720.0);
        }
        frame(&mut r.app, &mut st, 1280.0, 720.0)
    };
    assert!(!later.iter().any(|b| b.0.starts_with("MIT License")));
    assert_ne!(first, later);
    for _ in 0..40 {
        r.press(NamedKey::ArrowUp);
    }
    for _ in 0..30 {
        frame(&mut r.app, &mut st, 1280.0, 720.0);
    }
    let back = frame(&mut r.app, &mut st, 1280.0, 720.0);
    assert!(back.iter().any(|b| b.0.starts_with("MIT License")));
}

#[test]
fn select_copies_the_address_and_opens_the_link_or_falls_back_to_copying_it() {
    let mut r = Rig::new();
    r.open(Pref::Donate);
    r.press(NamedKey::Enter);
    assert_eq!(r.app.clipboard_text().as_deref(), Some(DONATE_ADDRESS));
    assert_eq!(r.app.toast_text(), Some("Address copied"));
    r.press(NamedKey::Escape);
    assert!(!r.app.panel_open());
    r.open(Pref::SourceCode);
    r.press(NamedKey::Enter);
    assert_eq!(r.app.clipboard_text().as_deref(), Some(REPO_URL));
    assert_eq!(
        r.app.toast_text(),
        Some("Link copied, there is no browser here")
    );
}

#[test]
fn the_keys_reach_about_and_back_out_to_settings() {
    let mut r = Rig::new();
    for pref in [Pref::Donate, Pref::SourceCode, Pref::Licences] {
        r.open(pref);
        r.press(NamedKey::Escape);
        assert!(!r.app.panel_open(), "{pref:?}");
        assert_eq!(
            r.app.settings_view().and_then(|s| s.focused_pref()),
            Some(pref)
        );
    }
}
