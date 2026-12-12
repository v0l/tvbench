use std::sync::Arc;

use glass_bench_render::Gpu;
use hwmedia::fake::{FakeBackend, Script};
use hwmedia::{
    Capabilities, Chunk, ClockOwner, Codec, CodecCaps, Direction, Implementation, Media,
    OutputModes, PresentCaps, PresentTarget, PresentTargetKind,
};
use tv_app::app::App;
use tv_app::demux::{
    AudioInfo, DemuxOpener, Demuxer, MediaInfo, NoDemuxer, Packet, PacketKind, VideoInfo,
};
use tv_app::player::{Aspect, Player, PlayerEvent};
use tv_app::presented_player::{PresentedPlayer, VideoPlane, VideoRect, video_rect};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

fn tv_caps(hevc: bool) -> Capabilities {
    let mut caps = Capabilities::empty("fake tv");
    let layer = PresentCaps {
        targets: vec![PresentTargetKind::Layer],
        clocks: vec![ClockOwner::Platform],
    };
    let mut codecs = vec![Codec::H264];
    if hevc {
        codecs.push(Codec::Hevc);
    }
    for codec in codecs {
        let mut v = CodecCaps::new(Media::Video, Direction::Decode, codec, Implementation::Hardware);
        v.max_width = 3840;
        v.max_height = 2160;
        v.max_instances = 2;
        v.output = OutputModes::present_only(layer.clone());
        caps.entries.push(v);
    }
    let mut a = CodecCaps::new(
        Media::Audio,
        Direction::Decode,
        Codec::Aac,
        Implementation::Hardware,
    );
    a.sample_rates = vec![48_000];
    a.max_channels = 6;
    a.max_instances = 2;
    a.output = OutputModes::present_only(PresentCaps {
        targets: vec![PresentTargetKind::Default],
        clocks: vec![ClockOwner::Platform],
    });
    caps.entries.push(a);
    caps
}

fn media(codec: &str, audio_codec: &str, size: (u32, u32)) -> MediaInfo {
    MediaInfo {
        duration_secs: 600.0,
        video: Some(VideoInfo {
            codec: codec.into(),
            width: size.0,
            height: size.1,
            frame_rate: Some(24.0),
            bit_depth: 8,
            side_data: Vec::new(),
            sps: None,
        }),
        audio: vec![AudioInfo {
            id: 1,
            codec: audio_codec.into(),
            channels: 2,
            sample_rate: 48_000,
            lang: Some("eng".into()),
            title: None,
            side_data: Vec::new(),
        }],
        selected_audio: Some(1),
    }
}

struct FakeDemux {
    info: MediaInfo,
    packets: Vec<Packet>,
    at: usize,
    seeks: Arc<std::sync::Mutex<Vec<f64>>>,
}

fn packets_from(start_secs: f64, count: usize) -> Vec<Packet> {
    let mut out = Vec::new();
    for i in 0..count {
        let pts = (start_secs * 1e6) as i64 + i as i64 * 40_000;
        out.push(Packet {
            kind: PacketKind::Video,
            chunk: Chunk::new(vec![0; 8], pts, i == 0),
        });
        out.push(Packet {
            kind: PacketKind::Audio,
            chunk: Chunk::new(vec![0; 4], pts, true),
        });
    }
    out
}

impl Demuxer for FakeDemux {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn next(&mut self) -> Result<Option<Packet>, String> {
        let p = self.packets.get(self.at).cloned();
        self.at += 1;
        Ok(p)
    }
    fn seek(&mut self, secs: f64) -> Result<(), String> {
        self.seeks.lock().unwrap().push(secs);
        self.packets = packets_from(secs, 10);
        self.at = 0;
        Ok(())
    }
    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        self.info.selected_audio = Some(id);
        Ok(())
    }
}

struct FakeOpener {
    info: MediaInfo,
    seeks: Arc<std::sync::Mutex<Vec<f64>>>,
    count: usize,
}

impl DemuxOpener for FakeOpener {
    fn open(&self, _url: &str, start_secs: f64) -> Result<Box<dyn Demuxer>, String> {
        Ok(Box::new(FakeDemux {
            info: self.info.clone(),
            packets: packets_from(start_secs, self.count),
            at: 0,
            seeks: self.seeks.clone(),
        }))
    }
}

struct SlowOpener;

struct SlowDemux {
    inner: FakeDemux,
}

impl Demuxer for SlowDemux {
    fn info(&self) -> &MediaInfo {
        self.inner.info()
    }
    fn next(&mut self) -> Result<Option<Packet>, String> {
        std::thread::sleep(std::time::Duration::from_millis(30));
        self.inner.next()
    }
    fn seek(&mut self, secs: f64) -> Result<(), String> {
        self.inner.seek(secs)
    }
    fn select_audio(&mut self, id: i64) -> Result<(), String> {
        self.inner.select_audio(id)
    }
}

impl DemuxOpener for SlowOpener {
    fn open(&self, _url: &str, start_secs: f64) -> Result<Box<dyn Demuxer>, String> {
        Ok(Box::new(SlowDemux {
            inner: FakeDemux {
                info: media("h264", "aac", (1920, 1080)),
                packets: packets_from(start_secs, 1000),
                at: 0,
                seeks: Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        }))
    }
}

#[test]
fn a_slow_source_never_holds_the_frame_loop() {
    let mut p = PresentedPlayer::new(
        FakeBackend::shared(Script::new(tv_caps(false))),
        Box::new(SlowOpener),
        Some("window-1".into()),
        (1920, 1080),
    );
    p.start("fake://slow", 0).unwrap();
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..10 {
        let t = std::time::Instant::now();
        let _ = p.poll();
        worst = worst.max(t.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    p.stop();
    assert!(worst < std::time::Duration::from_millis(20), "a poll took {worst:?}");
}

fn player_for(
    info: MediaInfo,
    hevc: bool,
    screen: (u32, u32),
) -> (PresentedPlayer, Arc<std::sync::Mutex<Vec<f64>>>) {
    let seeks = Arc::new(std::sync::Mutex::new(Vec::new()));
    let backend = FakeBackend::shared(Script::new(tv_caps(hevc)));
    let p = PresentedPlayer::new(
        backend,
        Box::new(FakeOpener {
            info,
            seeks: seeks.clone(),
            count: 10,
        }),
        Some("window-1".into()),
        screen,
    );
    (p, seeks)
}

fn run_until(p: &mut PresentedPlayer, mut done: impl FnMut(&PlayerEvent) -> bool) -> Vec<PlayerEvent> {
    let mut all = Vec::new();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < until {
        let got = p.poll();
        if got.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for e in got {
            let stop = done(&e);
            all.push(e);
            if stop {
                return all;
            }
        }
    }
    all
}

#[test]
fn plays_to_the_end_with_position_and_an_ended_event() {
    let (mut p, _) = player_for(media("h264", "aac", (1920, 1080)), false, (1920, 1080));
    p.start("fake://movie", 0).unwrap();
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(events[0], PlayerEvent::Duration(d) if d == 600.0));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Tracks(t) if t.len() == 1)));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(_))));
    assert!(matches!(
        events.last(),
        Some(PlayerEvent::Ended { finished: true })
    ));
    assert!(!p.is_running());
    let log = p.log().join("\n");
    for line in ["video started", "video first presented", "audio first presented", "video ended"] {
        assert!(log.contains(line), "{line} missing in {log}");
    }
}

#[test]
fn seek_resets_both_decoders_and_starts_the_picture_again() {
    let (mut p, seeks) = player_for(media("h264", "aac", (1920, 1080)), false, (1920, 1080));
    p.start("fake://movie", 0).unwrap();
    let _ = run_until(&mut p, |e| matches!(e, PlayerEvent::Position(_)));
    p.seek_to(120.0);
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert_eq!(seeks.lock().unwrap().as_slice(), &[120.0]);
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(s) if *s >= 120.0)));
    let log = p.log().join("\n");
    assert!(log.contains("seek to 120.0 s, decoders reset"));
    assert_eq!(log.matches("video first presented").count(), 2);
}

#[test]
fn the_layer_follows_set_video_rect_on_resize() {
    let (mut p, _) = player_for(media("h264", "aac", (1920, 1080)), false, (1920, 1080));
    p.start("fake://movie", 0).unwrap();
    for screen in [(3840u32, 2160u32), (1920, 1080), (390, 844)] {
        let rect = video_rect(Some((1920, 1080)), screen, Aspect::Fit);
        p.set_video_rect(rect);
        assert_eq!(
            p.video_target(),
            Some(PresentTarget::Layer {
                window: Some("window-1".into()),
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            }),
            "{screen:?}"
        );
    }
}

#[test]
fn a_codec_the_tv_table_lacks_is_refused_with_a_plain_message() {
    let (mut p, _) = player_for(media("hevc", "aac", (3840, 2160)), false, (1920, 1080));
    let err = p.start("fake://movie", 0).unwrap_err();
    assert!(err.contains("HEVC"), "{err}");
    assert!(err.contains("cannot decode"), "{err}");
    assert!(!p.is_running());
    let (mut p, _) = player_for(media("hevc", "aac", (3840, 2160)), true, (1920, 1080));
    p.start("fake://movie", 0).unwrap();
    let (mut p, _) = player_for(media("h264", "eac3", (1920, 1080)), false, (1920, 1080));
    let err = p.start("fake://movie", 0).unwrap_err();
    assert!(err.contains("EAC3"), "{err}");
}

#[test]
fn a_build_without_a_demuxer_says_so() {
    let backend = FakeBackend::shared(Script::new(tv_caps(false)));
    let mut p = PresentedPlayer::new(backend, Box::new(NoDemuxer), None, (1920, 1080));
    let err = p.start("fake://movie", 0).unwrap_err();
    assert!(err.contains("no demuxer"), "{err}");
}

#[test]
fn without_the_app_window_a_video_is_refused_and_no_decoder_is_opened() {
    let backend = FakeBackend::shared(Script::new(tv_caps(false)));
    let mut p = tv_app::presented_player::webos_player(backend, None, (1920, 1080));
    let err = p.start(&clip_path(), 0).unwrap_err();
    assert!(err.contains("video window"), "{err}");
    assert!(!p.is_running());
    assert_eq!(p.video_target(), None);
}

#[derive(Default)]
struct PlaneLog {
    made: u32,
    placed: Vec<((u32, u32), VideoRect)>,
}

struct FakePlane(Arc<std::sync::Mutex<PlaneLog>>, Result<String, String>);

impl VideoPlane for FakePlane {
    fn window(&mut self) -> Result<String, String> {
        self.0.lock().unwrap().made += 1;
        self.1.clone()
    }

    fn place(&mut self, video: (u32, u32), rect: VideoRect) {
        self.0.lock().unwrap().placed.push((video, rect));
    }
}

fn planed_player(window: Result<String, String>) -> (PresentedPlayer, Arc<std::sync::Mutex<PlaneLog>>) {
    let log = Arc::new(std::sync::Mutex::new(PlaneLog::default()));
    let mut caps = tv_caps(false);
    for e in caps.entries.iter_mut() {
        if e.media == Media::Audio {
            e.sample_rates = vec![44_100, 48_000];
        }
    }
    let p = tv_app::presented_player::webos_player(
        FakeBackend::shared(Script::new(caps)),
        None,
        (1920, 1080),
    )
    .with_plane(Box::new(FakePlane(log.clone(), window)));
    (p, log)
}

#[test]
fn the_app_window_plane_is_handed_to_the_decoder_and_follows_the_fit_rectangle() {
    let (mut p, log) = planed_player(Ok("_Window_Id_7".into()));
    p.start(&clip_path(), 0).unwrap();
    let Some(PresentTarget::Layer { window, .. }) = p.video_target() else {
        panic!("no layer target");
    };
    assert_eq!(window.as_deref(), Some("_Window_Id_7"));
    let size = p.video_size().unwrap();
    assert_eq!(log.lock().unwrap().placed, vec![(size, VideoRect::full((1920, 1080)))]);
    let fit = video_rect(Some(size), (390, 844), Aspect::Fit);
    p.set_video_rect(fit);
    assert_eq!(log.lock().unwrap().placed.last(), Some(&(size, fit)));
    p.start(&clip_path(), 0).unwrap();
    assert_eq!(log.lock().unwrap().made, 2);
}

#[test]
fn a_tv_that_gives_no_video_window_is_a_plain_refusal() {
    let (mut p, log) = planed_player(Err("SDL_webOSCreateExportedWindow failed".into()));
    let err = p.start(&clip_path(), 0).unwrap_err();
    assert!(err.contains("video window"), "{err}");
    assert!(!p.is_running());
    assert!(log.lock().unwrap().placed.is_empty());
}

#[test]
fn the_fit_rectangle_keeps_the_aspect_and_centres() {
    let r = video_rect(Some((1920, 1080)), (390, 844), Aspect::Fit);
    assert_eq!((r.x, r.width), (0, 390));
    assert!(r.height == 219 || r.height == 220, "{r:?}");
    assert_eq!(r.y, ((844 - r.height) / 2) as i32);
    assert_eq!(
        video_rect(Some((1920, 1080)), (3840, 2160), Aspect::Fit),
        VideoRect { x: 0, y: 0, width: 3840, height: 2160 }
    );
    assert_eq!(
        video_rect(Some((1920, 1080)), (1920, 1080), Aspect::Fill),
        VideoRect::full((1920, 1080))
    );
}

fn live_app(st: &mut Stage, gpu: &Gpu, size: (u32, u32)) -> App {
    live_app_watched(st, gpu, size, &mut None)
}

fn live_app_watched(
    st: &mut Stage,
    gpu: &Gpu,
    size: (u32, u32),
    watch: &mut Option<Arc<std::sync::Mutex<VideoRect>>>,
) -> App {
    let mut app = App::stress();
    app.wait_loaded();
    let seeks = Arc::new(std::sync::Mutex::new(Vec::new()));
    let backend = FakeBackend::shared(Script::new(tv_caps(false)));
    let player = PresentedPlayer::new(
        backend,
        Box::new(FakeOpener {
            info: media("h264", "aac", (1920, 1080)),
            seeks,
            count: 100_000,
        }),
        Some("window-1".into()),
        size,
    );
    *watch = Some(player.rect_watch());
    app.use_presented(player, gpu, st);
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    for _ in 0..30 {
        app.settle(0.1);
        let _ = app.paint(st, size.0 as f32, size.1 as f32);
    }
    app
}

fn alpha_at(rgba: &[u8], w: u32, x: u32, y: u32) -> u8 {
    rgba[((y * w + x) * 4 + 3) as usize]
}

#[test]
fn the_hole_is_transparent_and_matches_the_video_rect_at_every_size() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    for size in [(3840u32, 2160u32), (1920, 1080), (390, 844)] {
        let mut st = Stage::with_gpu(gpu.clone()).unwrap();
        let mut app = live_app(&mut st, &gpu, size);
        let hole = app.video_hole().expect("a hole while the picture plays");
        let want = video_rect(Some((1920, 1080)), size, Aspect::Fit);
        assert_eq!(
            (hole.x, hole.y, hole.w, hole.h),
            (want.x as f32, want.y as f32, want.width as f32, want.height as f32),
            "{size:?}"
        );
        app.controls.overlay.focus = tv_app::overlay::Focus::Bar(0);
        let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
        st.r.render(&p).unwrap();
        let (w, _h, rgba) = st.r.read_rgba().unwrap();
        let cx = (want.x as u32 + want.width / 2).min(w - 1);
        let cy = want.y as u32 + want.height / 2;
        assert_eq!(alpha_at(&rgba, w, cx, cy), 0, "{size:?} centre of the video is not a hole");
        if want.y > 4 {
            assert_eq!(alpha_at(&rgba, w, cx, 1), 255, "{size:?} bars are opaque");
        }
    }
}

#[test]
fn the_debug_osd_toggles_and_draws_over_the_video_hole_with_live_numbers() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let size = (1920u32, 1080u32);
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = live_app(&mut st, &gpu, size);
    assert!(!app.debug_osd.shown);
    let stats = app.play_stats().expect("stats while the picture plays");
    assert!(stats.presented.is_some() && stats.feed.is_some(), "{stats:?}");
    app.toggle_debug_osd();
    for _ in 0..5 {
        app.settle(0.1);
        app.note_frame(4.0);
    }
    let lines = app.debug_osd.lines(app.play_stats().as_ref(), "12:00").join("\n");
    assert!(lines.contains("sent") && lines.contains("ui "), "{lines}");
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    let n = app.debug_osd.lines(None, "").len() + 7;
    let r = tv_app::debug_osd::panel_rect(&tv_app::layout::Layout::new(1920.0, 1080.0, 0), n);
    let hole = app.video_hole().unwrap();
    let x = (r.x + r.w - 40.0) as u32;
    let y = (hole.y + 10.0).max(r.y + 30.0) as u32;
    assert!(alpha_at(&rgba, w, x, y) > 150, "osd not drawn over the hole at {x},{y}");
    app.toggle_debug_osd();
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    assert_eq!(alpha_at(&rgba, w, x, y), 0, "osd still drawn after the second toggle");
}

#[test]
fn the_info_panel_names_the_decoder_and_the_hole_stays_under_it() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let size = (1920u32, 1080u32);
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = live_app(&mut st, &gpu, size);
    app.controls.overlay.focus = tv_app::overlay::Focus::Menu(tv_app::overlay::Menu::Stats, 0);
    app.controls.info_age = f32::MAX;
    for _ in 0..6 {
        app.settle(0.1);
        let _ = app.paint(&mut st, size.0 as f32, size.1 as f32);
    }
    let info = app.controls.info.as_ref().expect("panel rows");
    let decoder = info.value_in("Video", "Decoder").unwrap();
    assert!(!decoder.contains("Presented") && !decoder.contains("the TV"), "{decoder}");
    assert!(decoder.contains("hwmedia fake"), "{decoder}");
    assert!(decoder.contains("hardware"), "{decoder}");
    assert!(decoder.contains("H.264"), "{decoder}");
    assert!(decoder.contains("1920x1080"), "{decoder}");
    let picture = info.value_in("Video", "Picture").unwrap();
    assert!(picture.contains("deinterlacing") || picture.contains("Deinterlacing"));
    assert_eq!(info.value_in("Video", "Playing at"), None);
    assert_eq!(info.value_in("Video", "Deinterlacer"), None);
    let hole = app.video_hole().expect("the hole stays while the panel is open");
    assert_eq!((hole.w, hole.h), (1920.0, 1080.0));
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    let panel = app.player_hits.menu_rect.expect("panel painted");
    let (px, py) = ((panel.x + 6.0) as u32, (panel.y + panel.h * 0.5) as u32);
    assert!(alpha_at(&rgba, w, px, py) > 0, "the panel is drawn over the hole");
    assert_eq!(alpha_at(&rgba, w, 4, 4), 0, "outside the panel the hole stays clear");
}

#[test]
fn the_app_moves_the_layer_when_the_window_is_resized() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut watch = None;
    let mut app = live_app_watched(&mut st, &gpu, (1920, 1080), &mut watch);
    let watch = watch.unwrap();
    for size in [(3840u32, 2160u32), (390, 844)] {
        for _ in 0..3 {
            app.settle(0.1);
            let _ = app.paint(&mut st, size.0 as f32, size.1 as f32);
        }
        let want = video_rect(Some((1920, 1080)), size, Aspect::Fit);
        assert_eq!(*watch.lock().unwrap(), want, "{size:?}");
    }
}

#[test]
fn the_hole_is_gone_when_nothing_plays() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    let (player, _) = player_for(media("h264", "aac", (1920, 1080)), false, (1920, 1080));
    app.use_presented(player, &gpu, &mut st);
    assert_eq!(app.video_hole(), None);
}

fn clip_path() -> String {
    format!("{}/tests/data/bench_clip.mp4", env!("CARGO_MANIFEST_DIR"))
}

fn real_player(screen: (u32, u32)) -> PresentedPlayer {
    let mut caps = tv_caps(false);
    for e in caps.entries.iter_mut() {
        if e.media == Media::Audio {
            e.sample_rates = vec![44_100, 48_000];
        }
    }
    tv_app::presented_player::webos_player(
        FakeBackend::shared(Script::new(caps)),
        Some("window-1".into()),
        screen,
    )
}

#[test]
fn a_real_mp4_opens_shows_a_first_frame_and_plays_to_the_end() {
    let mut p = real_player((1920, 1080));
    p.start(&clip_path(), 0).unwrap();
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Duration(d) if *d > 5.0)));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(_))));
    assert!(matches!(events.last(), Some(PlayerEvent::Ended { finished: true })));
    let log = p.log().join("\n");
    assert!(log.contains("video first presented"), "{log}");
    assert!(log.contains("audio first presented"), "{log}");
}

#[test]
fn a_real_mp4_seeks_and_switches_to_the_same_track_and_stops() {
    let mut p = real_player((1920, 1080));
    p.start(&clip_path(), 0).unwrap();
    let _ = p.poll();
    p.seek_to(3.0);
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Position(s) if *s >= 2.0));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(s) if *s >= 2.0)), "{events:?}");
    let id = events
        .iter()
        .find_map(|e| match e {
            PlayerEvent::Tracks(t) => t.first().map(|t| t.id),
            _ => None,
        })
        .unwrap_or(1);
    p.set_audio(id);
    assert!(p.is_running());
    p.stop();
    assert!(!p.is_running());
    assert_eq!(p.video_target(), None);
}

#[test]
fn zapping_twenty_times_never_holds_two_streams_open() {
    let mut p = real_player((1920, 1080));
    for n in 0..20 {
        p.start(&clip_path(), 0).unwrap_or_else(|e| panic!("zap {n}: {e}"));
        let _ = p.poll();
        assert!(p.is_running());
    }
    p.stop();
    assert!(!p.is_running());
}

#[test]
fn a_real_file_the_demuxer_cannot_read_is_refused_with_a_plain_message() {
    let mut p = real_player((1920, 1080));
    let err = p.start("/nonexistent/clip.mp4", 0).unwrap_err();
    assert!(err.contains("cannot open"), "{err}");
    assert!(!p.is_running());
}

#[test]
fn a_real_hevc_mp4_is_refused_when_the_tv_table_lacks_hevc() {
    let mut p = real_player((3840, 2160));
    let path = format!("{}/tests/data/hdr10.mp4", env!("CARGO_MANIFEST_DIR"));
    let err = p.start(&path, 0).unwrap_err();
    assert!(err.contains("HEVC") && err.contains("cannot decode"), "{err}");
}

#[test]
fn the_reading_carries_the_feed_the_read_ahead_and_the_audio_buffer() {
    let (mut p, _) = soft_player((1920, 1080));
    assert!(p.reading().feed.is_none());
    p.start(&clip_path(), 0).unwrap();
    let _ = run_until(&mut p, |e| matches!(e, PlayerEvent::Position(s) if *s > 1.0));
    let r = p.reading();
    assert_eq!(r.presented.as_ref().map(|v| v.video_codec.as_str()), Some("H.264"), "{r:?}");
    let f = r.feed.clone().expect("feed reading while playing");
    assert!(f.read_ahead_kb.is_some() && r.buffer_percent.is_some(), "{r:?}");
    assert!(f.sink_delay_ms.is_some(), "{r:?}");
    assert!(r.audio_health.as_ref().is_some_and(|h| h.buffer_ms.is_some() && h.underruns.is_some()), "{r:?}");
    assert!(f.frame_interval_ms.is_some(), "{r:?}");
    p.stop();
    assert!(p.reading().feed.is_none());
}

struct RealtimeSink {
    written: u64,
    started: Option<std::time::Instant>,
}

impl RealtimeSink {
    fn played(&self) -> u64 {
        self.started.map(|t| (t.elapsed().as_secs_f64() * 48_000.0) as u64).unwrap_or(0)
    }
}

impl tv_app::app_audio::PcmSink for RealtimeSink {
    fn name(&self) -> String {
        "realtime sink".into()
    }
    fn space_frames(&self) -> usize {
        12_000usize.saturating_sub(self.delay_frames() as usize)
    }
    fn write(&mut self, interleaved: &[f32]) {
        if self.started.is_none() {
            self.started = Some(std::time::Instant::now());
        }
        self.written = self.written.max(self.played()) + (interleaved.len() / 2) as u64;
    }
    fn delay_frames(&self) -> u64 {
        self.written.saturating_sub(self.played())
    }
    fn flush(&mut self) {
        self.written = 0;
        self.started = None;
    }
}

#[test]
fn video_goes_out_one_frame_apart_while_the_ui_ticks_at_30_fps() {
    let mut caps = tv_caps(false);
    caps.entries.retain(|e| e.media != Media::Audio);
    let mut p = tv_app::presented_player::webos_player(
        FakeBackend::shared(Script::new(caps)),
        Some("window-1".into()),
        (1920, 1080),
    )
    .with_audio_sink(Box::new(|| {
        Ok(Box::new(RealtimeSink { written: 0, started: None }) as Box<dyn tv_app::app_audio::PcmSink>)
    }));
    p.start(&clip_path(), 0).unwrap();
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_millis(1800) {
        let _ = p.poll();
        std::thread::sleep(std::time::Duration::from_micros(33_400));
    }
    let r = p.reading();
    p.stop();
    let f = r.feed.clone().expect("feed reading");
    let frame = f.frame_interval_ms.expect("frame interval");
    let gap = f.send_gap_ms.expect("send gaps");
    assert!(f.sent > 25, "{f:?}");
    assert_eq!(r.dropped_frames, Some(0), "{r:?}");
    assert!(f.lead_ms.is_some(), "{f:?}");
    assert!((gap.median_ms - frame).abs() < 4.0, "send gap {gap:?} against a {frame} ms frame");
    assert!(gap.p99_ms < frame * 1.25, "send gap {gap:?} against a {frame} ms frame");
}

struct InstantSink {

    written: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl tv_app::app_audio::PcmSink for InstantSink {
    fn name(&self) -> String {
        "fake sink".into()
    }
    fn space_frames(&self) -> usize {
        1_000_000
    }
    fn write(&mut self, interleaved: &[f32]) {
        self.written
            .fetch_add((interleaved.len() / 2) as u64, std::sync::atomic::Ordering::Relaxed);
    }
    fn delay_frames(&self) -> u64 {
        0
    }
    fn flush(&mut self) {}
}

fn soft_player(
    screen: (u32, u32),
) -> (PresentedPlayer, std::sync::Arc<std::sync::atomic::AtomicU64>) {
    let mut caps = tv_caps(false);
    caps.entries.retain(|e| e.media != Media::Audio);
    let written = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let w = written.clone();
    let p = tv_app::presented_player::webos_player(
        FakeBackend::shared(Script::new(caps)),
        Some("window-1".into()),
        screen,
    )
    .with_audio_sink(Box::new(move || {
        Ok(Box::new(InstantSink { written: w.clone() }) as Box<dyn tv_app::app_audio::PcmSink>)
    }));
    (p, written)
}

#[test]
fn without_an_audio_output_an_aac_file_is_refused_naming_the_codec() {
    let mut caps = tv_caps(false);
    caps.entries.retain(|e| e.media != Media::Audio);
    let mut p = tv_app::presented_player::webos_player(
        FakeBackend::shared(Script::new(caps)),
        None,
        (1920, 1080),
    );
    let err = p.start(&clip_path(), 0).unwrap_err();
    assert!(err.contains("AAC"), "{err}");
}

#[test]
fn an_aac_mp4_the_tv_cannot_present_is_decoded_by_the_app_and_plays_to_the_end() {
    let (mut p, written) = soft_player((1920, 1080));
    p.start(&clip_path(), 0).unwrap();
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(events.last(), Some(PlayerEvent::Ended { finished: true })), "{events:?}");
    let log = p.log().join("\n");
    assert!(log.contains("audio: decoded by the app (AAC), output fake sink 48000 Hz stereo"), "{log}");
    assert!(log.contains("video first presented"), "{log}");
    assert!(written.load(std::sync::atomic::Ordering::Relaxed) > 48_000);
}

#[test]
fn a_dts_track_is_refused_naming_the_codec_even_with_an_audio_output() {
    let mut info = media("h264", "dts", (1920, 1080));
    info.audio[0].codec = "dts".into();
    let seeks = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut caps = tv_caps(false);
    caps.entries.retain(|e| e.media != Media::Audio);
    let mut p = PresentedPlayer::new(
        FakeBackend::shared(Script::new(caps)),
        Box::new(FakeOpener { info, seeks, count: 10 }),
        None,
        (1920, 1080),
    )
    .with_audio_sink(Box::new(|| Err("unused".into())));
    let err = p.start("fake://x", 0).unwrap_err();
    assert!(err.contains("DTS") && err.contains("No decoder"), "{err}");
}

#[test]
fn a_radio_stream_with_no_video_plays_from_the_recorded_capture() {
    let (mut p, written) = soft_player((1920, 1080));
    let path = format!("{}/tests/data/synth_radio_mp2.ts", env!("CARGO_MANIFEST_DIR"));
    p.start(&path, 0).unwrap();
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(events.last(), Some(PlayerEvent::Ended { finished: true })), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(s) if *s > 1.0)));
    assert_eq!(p.video_target(), None);
    let frames = written.load(std::sync::atomic::Ordering::Relaxed);
    assert!((frames as f64 / 48_000.0 - 5.8).abs() < 0.3, "{frames}");
}

#[test]
fn the_app_decoded_audio_drives_the_position_and_seeks_reset_it() {
    let (mut p, _) = soft_player((1920, 1080));
    p.start(&clip_path(), 0).unwrap();
    let _ = run_until(&mut p, |e| matches!(e, PlayerEvent::Position(s) if *s > 0.5));
    p.seek_to(2.0);
    let events = run_until(&mut p, |e| matches!(e, PlayerEvent::Position(s) if *s >= 2.0));
    assert!(events.iter().any(|e| matches!(e, PlayerEvent::Position(s) if *s >= 2.0)), "{events:?}");
    p.stop();
}
