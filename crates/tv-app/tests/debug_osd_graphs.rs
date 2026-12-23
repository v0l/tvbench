use glass_bench_render::Painter;
use lumina_video_core::metrics::audio_health::AudioHealth;
use lumina_video_core::metrics::feed::FeedReading;
use lumina_video_core::player_api::PipelineReading;
use tv_app::debug_osd::{DebugOsd, STRIPS, Strip};
use tv_app::layout::Layout;
use tv_app::stage::Stage;

fn reading(step: usize) -> PipelineReading {
    let dip = (40..52).contains(&(step % 120));
    PipelineReading {
        buffer_percent: Some(if dip { 8 } else { 60 + (step % 40) as i32 }),
        audio_health: Some(AudioHealth {
            buffer_ms: Some(if dip { 0 } else { 300 + (step % 7) as u32 * 6 }),
            underruns: Some(2),
            ..Default::default()
        }),
        feed: Some(FeedReading {
            sent: step as u64,
            held_video: if dip { 0 } else { 20 + step % 14 },
            read_ahead_kb: Some(31_730),
            net_last_second_kb_s: Some(if dip { 0 } else { 2_000 }),
            ..Default::default()
        }),
        decoded_size: Some((3840, 1608)),
        ..Default::default()
    }
}

fn filled() -> DebugOsd {
    let mut osd = DebugOsd::shown_from_start(true);
    for step in 0..200 {
        osd.frame(
            step as f64 / 10.0,
            8.0,
            if step % 37 == 0 { 84.0 } else { 16.6 },
        );
        osd.sample_strips(step as f64 / 10.0, &reading(step));
    }
    osd
}

#[test]
fn the_buffer_graphs_are_drawn_with_their_dips_at_tv_and_phone_size() {
    let osd = filled();
    for strip in STRIPS {
        assert_eq!(osd.strip_values(strip).len(), 120, "{strip:?}");
    }
    assert!(osd.strip_values(Strip::AudioBuffer).contains(&0.0));

    let out = std::env::var("TVBENCH_STILLS").unwrap_or_else(|_| "/tmp".into());
    for (w, h) in [(1920.0f32, 1080.0f32), (390.0, 844.0)] {
        let mut st = Stage::new().unwrap();
        let lay = Layout::new(w, h, 0);
        let mut p = Painter::new(w, h);
        p.push_scale_about(0.0, 0.0, lay.scale);
        osd.paint(
            &mut p,
            &lay,
            Some(&reading(199)),
            "23:12  Low  q123 d3 img0",
        );
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        image::save_buffer(
            format!("{out}/debug_osd_{}x{}.png", w as u32, h as u32),
            &rgba,
            fw,
            fh,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let lit = rgba
            .chunks(4)
            .filter(|px| px[1] > 150 && px[0] < 120)
            .count();
        assert!(lit > 400, "{w}x{h}: only {lit} graph pixels drawn");
    }
}
