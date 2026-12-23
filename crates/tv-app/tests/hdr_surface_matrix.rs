#![cfg(target_os = "linux")]

use std::sync::Arc;

use glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS;
use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::colour::{ColourInfo as Decoded, ContentLight, MasteringDisplay, Transfer};
use lumina_video_core::display_probe::{OutputMode, OutputNow, SurfaceHdr};
use lumina_video_core::playback_plan::{GpuCaps, SurfaceOffer};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::controls::HdrEnv;
use tv_app::lumina_player::{LuminaPlayer, tv_colour_from_decoder};
use tv_app::picture_watch::OffscreenWindow;
use tv_app::player::Player;
use tv_app::surface_plan::{HDR_FORMAT, SurfacePlan, WINDOW_FORMATS, plan_surface, window_plans};
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::dovi::DoviInfo;
use tv_core::hdr::{DisplayHdr, HdrDecision, HdrLink, SdrReason};

const PEAK: f32 = DEFAULT_DISPLAY_PEAK_NITS as f32;

fn software_gpu() -> Option<Arc<Gpu>> {
    Gpu::software().ok().map(Arc::new)
}

fn playing(gpu: &Arc<Gpu>, clip: &str) -> LuminaPlayer {
    lumina_video_core::audio_output::set_null_output(true);
    lumina_video_core::decode_open::force_software(true);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    let path = format!("{}/tests/data/{clip}", env!("CARGO_MANIFEST_DIR"));
    p.start(&format!("file://{path}"), 0).unwrap();
    tv_wait::until("a picture with its colour", || {
        for e in p.poll() {
            if let PlayerEvent::Failed(why) = e {
                panic!("{clip}: {why}");
            }
        }
        p.has_frame() && p.colour().is_some()
    });
    p
}

fn window(gpu: &Arc<Gpu>, p: &LuminaPlayer) -> OffscreenWindow {
    OffscreenWindow::new(gpu.clone(), p.layer(), (64, 36)).unwrap()
}

#[test]
fn a_film_with_an_unset_content_light_level_shows_a_picture_on_every_window_surface() {
    let Some(gpu) = software_gpu() else {
        return;
    };
    for clip in ["hdr10_unset_light.mp4", "hdr10.mp4", "hlg.mp4"] {
        let p = playing(&gpu, clip);
        let mut window = window(&gpu, &p);
        for plan in window_plans() {
            let got = window.picture(plan, PEAK).unwrap();
            assert!(got.source.mean > 0.2, "{clip} {plan:?}: {got:?}");
            assert!(got.presented.mean > 0.1, "{clip} {plan:?}: {got:?}");
        }
    }
}

fn dovi_for(range: VideoRange) -> Vec<Option<DoviInfo>> {
    let info = |profile, compat| DoviInfo {
        profile,
        level: 6,
        bl_compat_id: compat,
    };
    let known: Vec<_> = [(5, 0), (7, 6), (8, 1), (8, 2), (8, 4), (10, 0), (10, 1)]
        .into_iter()
        .map(|(p, c)| info(p, c))
        .filter(|d| d.range() == Some(range))
        .map(Some)
        .collect();
    if known.is_empty() { vec![None] } else { known }
}

fn sources() -> Vec<ColourInfo> {
    let lights = [None, Some((0, 0)), Some((0, 400)), Some((1000, 400))]
        .map(|l| l.map(|(max_cll, max_fall)| ContentLight { max_cll, max_fall }));
    let masterings = [None, Some(0.0), Some(1000.0), Some(4000.0)].map(|max| {
        max.map(|max_nits| MasteringDisplay {
            red: (0.68, 0.32),
            green: (0.265, 0.69),
            blue: (0.15, 0.06),
            white: (0.3127, 0.329),
            max_nits,
            min_nits: 0.0,
        })
    });
    let mut out: Vec<ColourInfo> = Vec::new();
    for range in VideoRange::ALL.into_iter().filter(|r| r.is_hdr()) {
        let transfer = match range.transfer() {
            Some(glass_bench_core::Transfer::Hlg) => Transfer::Hlg,
            _ => Transfer::Pq,
        };
        for dovi in dovi_for(range) {
            for content_light in lights {
                for mastering in masterings {
                    let decoded = Decoded {
                        transfer,
                        content_light,
                        mastering,
                        ..Decoded::default()
                    };
                    let read = tv_colour_from_decoder(&decoded).unwrap();
                    let colour = ColourInfo {
                        range,
                        dovi,
                        ..read
                    };
                    if !out.contains(&colour) {
                        out.push(colour);
                    }
                }
            }
        }
    }
    out
}

fn surfaces() -> Vec<HdrEnv> {
    let mut out = Vec::new();
    let pq_display = DisplayHdr {
        pq: true,
        hlg: true,
        static_metadata_type1: true,
    };
    let outputs = [
        None,
        Some(OutputMode::Sdr),
        Some(OutputMode::Pq),
        Some(OutputMode::Hlg),
    ];
    for display in [None, Some(DisplayHdr::from_edid(None)), Some(pq_display)] {
        for mode in outputs {
            for pq in [false, true] {
                for fullscreen in [false, true] {
                    out.push(HdrEnv {
                        display,
                        link: Some(HdrLink::Rgb10),
                        surface: Some(SurfaceOffer {
                            hdr: SurfaceHdr {
                                pq,
                                ..SurfaceHdr::default()
                            },
                            formats: Vec::new(),
                            output_now: mode.map(|mode| OutputNow {
                                name: None,
                                mode,
                                transfer: format!("{mode:?}"),
                                max_nits: None,
                                reference_nits: None,
                            }),
                            fullscreen,
                        }),
                        gpu: Some(GpuCaps {
                            name: "test".into(),
                            texture_format_16bit_norm: true,
                            rgb10a2_surface: true,
                            max_texture_dimension: 4096,
                            dmabuf_import: Err("test".into()),
                            detile_ms_per_megapixel: None,
                            pci_bus_id: None,
                        }),
                        ..HdrEnv::default()
                    });
                }
            }
        }
    }
    out
}

fn picks(colour: &ColourInfo) -> Vec<(SurfacePlan, HdrDecision)> {
    let mut out: Vec<(SurfacePlan, HdrDecision)> = Vec::new();
    for env in surfaces() {
        let decision = env.decide(true, Some(colour));
        let offers_pq = env.surface.as_ref().is_some_and(|s| s.hdr.pq);
        let pq_formats = if offers_pq { vec![HDR_FORMAT] } else { vec![] };
        for format in WINDOW_FORMATS {
            let plan = plan_surface(decision, &[format], &pq_formats);
            assert_eq!(plan.is_pq(), decision.is_hdr(), "{env:?}");
            if out.iter().all(|(p, _)| *p != plan) {
                out.push((plan, decision));
            }
        }
    }
    out
}

#[test]
fn every_hdr_source_on_every_surface_the_window_picks_is_lit() {
    let Some(gpu) = software_gpu() else {
        return;
    };
    let mut p = playing(&gpu, "hdr10_unset_light.mp4");
    let mut window = window(&gpu, &p);
    let mut black = Vec::new();
    let mut reached: Vec<SurfacePlan> = Vec::new();
    let mut cells = 0;
    for colour in sources() {
        for (plan, decision) in picks(&colour) {
            let got = loop {
                p.set_colour(Some(colour));
                let got = window.picture(plan, PEAK).unwrap();
                if p.colour() == Some(colour) {
                    break got;
                }
            };
            cells += 1;
            if !reached.contains(&plan) {
                reached.push(plan);
            }
            if got.presented.mean <= 0.1 || got.lost_picture() {
                black.push(format!("{colour:?} on {plan:?} ({decision:?}): {got:?}"));
            }
        }
    }
    println!("{cells} cells");
    assert!(
        black.is_empty(),
        "{} black:\n{}",
        black.len(),
        black.join("\n")
    );
    for plan in window_plans() {
        assert!(reached.contains(&plan), "{plan:?} is never picked");
    }
}

#[test]
fn a_window_on_an_sdr_output_names_why_and_fullscreen_sends_pq() {
    let film = ColourInfo::new(VideoRange::Hdr10);
    let env = |fullscreen| {
        surfaces()
            .into_iter()
            .find(|e| {
                let s = e.surface.as_ref().unwrap();
                e.display.is_some_and(|d| d.pq)
                    && s.hdr.pq
                    && s.fullscreen == fullscreen
                    && s.output_now.as_ref().map(|o| o.mode) == Some(OutputMode::Sdr)
            })
            .unwrap()
    };
    let windowed = env(false);
    assert_eq!(
        windowed.decide(true, Some(&film)),
        HdrDecision::Sdr(SdrReason::SurfaceHasNoPq)
    );
    assert!(!windowed.surface_reason().unwrap().is_empty());
    assert!(env(true).decide(true, Some(&film)).is_hdr());
}
