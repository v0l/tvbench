use std::sync::Arc;

use glasswork_render::Gpu;
use hwmedia::fake::{FakeBackend, Script};
use hwmedia::webos::device::{
    ArcState, AudioLimit, CodecFile, DeviceReading, DisplayConfig, SoundOutput, SoundReading,
    VideoLimit, sink_from,
};
use hwmedia::webos::offer;
use lumina_video_core::audio_passthrough::{
    BitstreamDevice, BitstreamOutput, Eld, PassthroughRoute, PassthroughSink, SinkError, hdmi_route,
};
use lumina_video_core::audio_policy::{AudioCodec, OutputPreference};
use lumina_video_core::player_builder::PresentedLayer;
use tv_app::app::App;
use tv_app::audio_control::Row;
use tv_app::audio_outlook::{facts_of, note};
use tv_app::stage::Stage;
use tv_core::badges::{AudioInfo, MediaInfo, VideoInfo, best_track};
use tv_core::media::{MediaId, MediaItem, MediaKind};

fn c4_device() -> DeviceReading {
    let audio = |name: &str, channels| AudioLimit {
        name: name.into(),
        channels,
    };
    DeviceReading {
        codec_file: Ok(CodecFile {
            video: vec![VideoLimit {
                name: "HEVC".into(),
                codec: Some(hwmedia::Codec::Hevc),
                max_width: 4096,
                max_height: 2304,
                max_frame_rate: 120,
            }],
            audio: vec![
                audio("PCM", 2),
                audio("AC3", 6),
                audio("EAC3", 8),
                audio("DTS", 6),
            ],
        }),
        display: Ok(DisplayConfig {
            hdr: Some(true),
            dolby_vision: Some(true),
            dolby_atmos: Some(true),
        }),
    }
}

fn earc_receiver() -> SoundReading {
    SoundReading {
        output: Ok(SoundOutput::Arc),
        arc: Ok(ArcState {
            activation: "eARC".into(),
            sads: vec![
                [0x15, 0x07, 0x50],
                [0x3d, 0x1e, 0xc0],
                [0x57, 0x06, 0x03],
                [0x67, 0x7e, 0x01],
                [0x5f, 0x7e, 0x01],
            ],
            object_audio: Some(true),
        }),
        route: None,
    }
}

fn tv_layer(sound: SoundReading) -> PresentedLayer {
    let device = c4_device();
    let mut caps = hwmedia::Capabilities::empty("fake tv");
    caps.entries.extend(offer::starfish_video_entries(&device));
    caps.entries.extend(offer::starfish_audio_entries(&device));
    PresentedLayer::new(FakeBackend::shared(Script::new(caps)), (1920, 1080))
        .with_window("window-1")
        .with_sound(Arc::new(move || sink_from(&sound)))
}

fn track(codec: &str, channels: u32, default: bool) -> AudioInfo {
    AudioInfo {
        codec: Some(codec.into()),
        channels: Some(channels),
        default,
        ..AudioInfo::default()
    }
}

fn toy_story_tracks() -> Vec<AudioInfo> {
    vec![
        AudioInfo {
            title: Some("TrueHD Atmos 7.1".into()),
            spatial: Some("DolbyAtmos".into()),
            ..track("truehd", 8, true)
        },
        track("ac3", 6, false),
    ]
}

fn film(audio: Vec<AudioInfo>) -> MediaItem {
    let mut item = MediaItem::new(
        MediaId::new("demo", "toy-story-4"),
        MediaKind::Movie,
        "Toy Story 4",
    );
    item.year = Some(2019);
    item.overview = Some("A road trip with old and new friends.".into());
    item.media = MediaInfo {
        video: Some(VideoInfo {
            width: Some(3840),
            height: Some(1600),
            codec: Some("hevc".into()),
        }),
        audio,
        subtitles: Vec::new(),
    };
    item
}

fn note_on_details(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Option<String> {
    for _ in 0..60 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(st, w, h);
        let note = p
            .text_runs()
            .iter()
            .find(|t| t.to_lowercase().starts_with("plays "))
            .cloned();
        if note.is_some() {
            return note;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    None
}

#[test]
fn toy_story_4_on_the_c4_says_the_dolby_digital_track_passes_through() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_lumina_layered(gpu, &mut st, Some(tv_layer(earc_receiver())), None);
    app.open_details_item(film(toy_story_tracks()));
    assert_eq!(
        note_on_details(&mut app, &mut st, 1920.0, 1080.0).as_deref(),
        Some("Plays Dolby Digital 5.1 passthrough, Dolby Atmos 7.1 not used here")
    );
}

fn app_on(gpu: &Arc<Gpu>, st: &mut Stage, sound: SoundReading) -> App {
    let mut app = App::stress();
    app.wait_loaded();
    app.use_lumina_layered(gpu.clone(), st, Some(tv_layer(sound)), None);
    while app.env.audio.ability().is_none() {
        app.env.audio.poll_ability();
        std::thread::yield_now();
    }
    app
}

fn speakers() -> SoundReading {
    SoundReading {
        output: Ok(SoundOutput::TvSpeaker),
        arc: Err("not asked".into()),
        route: None,
    }
}

fn soundbar() -> SoundReading {
    SoundReading {
        output: Ok(SoundOutput::Arc),
        arc: Ok(ArcState {
            activation: "ARC".into(),
            sads: vec![[0x15, 0x07, 0x50]],
            object_audio: Some(false),
        }),
        route: None,
    }
}

fn unread() -> SoundReading {
    SoundReading {
        output: Err("permission denied".into()),
        arc: Err("permission denied".into()),
        route: None,
    }
}

fn track_sets() -> Vec<Vec<AudioInfo>> {
    let mut sets = vec![
        toy_story_tracks(),
        vec![track("eac3", 6, true), track("ac3", 6, false)],
        vec![dts_hd()],
        vec![
            AudioInfo {
                language: Some("fre".into()),
                ..track("ac3", 6, false)
            },
            AudioInfo {
                language: Some("eng".into()),
                ..track("aac", 2, true)
            },
        ],
    ];
    for codec in ["aac", "ac3", "eac3", "dts", "truehd", "flac", "opus"] {
        for channels in [2, 6, 8] {
            sets.push(vec![track(codec, channels, true)]);
        }
    }
    sets
}

fn dts_hd() -> AudioInfo {
    AudioInfo {
        profile: Some("DTS-HD MA".into()),
        ..track("dts", 8, true)
    }
}

#[test]
fn the_note_names_the_track_and_the_route_the_plan_chose_in_every_cell() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let (mut silent, mut passed, mut decoded) = (0, 0, 0);
    for sound in [earc_receiver(), soundbar(), speakers(), unread()] {
        let app = app_on(&gpu, &mut st, sound);
        let ability = app.env.audio.ability().unwrap();
        for audio in track_sets() {
            for preference in OutputPreference::ALL {
                let facts: Vec<_> = audio.iter().map(facts_of).collect();
                let chosen = ability.outlook(&facts, preference).unwrap();
                let source = audio[chosen.track].choice().unwrap();
                let (_, best) = best_track(&audio).unwrap();
                let lesser = source.is_spatial() || source.channels > Some(chosen.out.channels);
                let Some(text) = note(ability, &audio, preference) else {
                    assert_eq!(source, best);
                    assert!(chosen.out.passthrough || !lesser);
                    silent += 1;
                    continue;
                };
                let want = if chosen.out.passthrough {
                    passed += 1;
                    let name = if source == dts_hd().choice().unwrap() {
                        chosen.out.codec.clone()
                    } else {
                        source.text()
                    };
                    format!("Plays {name} passthrough, {} not used here", best.text())
                } else {
                    decoded += 1;
                    let to = if lesser { " decoded to stereo" } else { "" };
                    let unused = if source == best {
                        String::new()
                    } else {
                        format!(", {} not used here", best.text())
                    };
                    format!("Plays {}{to}{unused}", source.text())
                };
                assert_eq!(text, want);
            }
        }
    }
    assert!(silent > 0 && passed > 0 && decoded > 0);
}

#[test]
fn a_dts_hd_track_sent_as_its_core_is_never_called_dts_hd_passthrough() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let app = app_on(&gpu, &mut st, earc_receiver());
    let text = note(
        app.env.audio.ability().unwrap(),
        &[dts_hd()],
        OutputPreference::Auto,
    );
    assert_eq!(
        text.as_deref(),
        Some("Plays DTS passthrough, DTS-HD MA 7.1 not used here")
    );
}

fn video_drivers_loaded() -> usize {
    std::fs::read_to_string("/proc/self/maps")
        .unwrap_or_default()
        .lines()
        .filter(|line| {
            ["libcuda", "libnvcuvid", "libva.so", "_drv_video"]
                .iter()
                .any(|name| line.contains(name))
        })
        .count()
}

#[test]
fn the_audio_reader_follows_the_bitstream_output_it_is_given() {
    const LPCM: [u8; 3] = [0x0f, 0x7f, 0x07];
    const TRUEHD: [u8; 3] = [0x67, 0x04, 0x00];
    struct LgTv;
    impl BitstreamDevice for LgTv {
        fn route(&self) -> PassthroughRoute {
            let sads = [&LPCM[..], &TRUEHD[..]].concat();
            hdmi_route("tv", "test", &Eld::from_sad_bytes("LG TV", sads))
        }
        fn sink(&self) -> Result<Box<dyn PassthroughSink>, SinkError> {
            Err(SinkError::Open("a test opens no card".into()))
        }
    }
    lumina_video_core::audio_output::set_null_output(true);
    let output = BitstreamOutput::new(LgTv);
    let reader = tv_app::audio_outlook::reader_for(None, Some(output));
    let ability = reader(None).unwrap();
    let accepted: Vec<AudioCodec> = ability
        .bitstreams(OutputPreference::PreferPassthrough)
        .into_iter()
        .filter(|v| v.refusal.is_none())
        .map(|v| v.codec)
        .collect();
    assert_eq!(accepted, vec![AudioCodec::TrueHd]);
    let facts: Vec<_> = toy_story_tracks().iter().map(facts_of).collect();
    let outlook = ability
        .outlook(&facts, OutputPreference::PreferPassthrough)
        .unwrap();
    assert!(outlook.out.passthrough);
    assert_eq!(outlook.track, 0);
    assert_eq!(outlook.out.codec, "TrueHD");
    let reader = tv_app::audio_outlook::reader_for(None, None);
    let drivers = video_drivers_loaded();
    assert!(
        reader(None).is_ok(),
        "the machine's own output is still read"
    );
    assert_eq!(
        video_drivers_loaded(),
        drivers,
        "reading the sound output opened a video driver"
    );
}

#[test]
fn the_settings_rows_say_what_the_tv_and_its_receiver_take() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let app = app_on(&gpu, &mut st, earc_receiver());
    let audio = &app.env.audio;
    assert_eq!(audio.value(Row::Passthrough), "Available");
    assert_eq!(
        audio.hint(Row::Passthrough),
        "Passed through: Dolby Digital, Dolby Digital Plus, DTS. Not passed through: DTS-HD, TrueHD"
    );
    assert_eq!(audio.value(Row::Receiver), "eARC");
    assert!(audio.hint(Row::Receiver).contains("TrueHD"));
    assert_eq!(audio.value(Row::Channels), "Auto, stereo");

    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (390.0, 844.0)] {
        for preference in OutputPreference::ALL {
            for sound in [earc_receiver(), speakers(), unread()] {
                let mut app = app_on(&gpu, &mut st, sound);
                app.env.audio.preference = preference;
                app.open_tab(tv_app::nav::Destination::Settings.index());
                app.go_to_settings_row(tv_app::view_settings::Pref::Audio(Row::Passthrough));
                for _ in 0..8 {
                    app.settle(0.3);
                    st.begin_frame(1.0 / 60.0);
                    let _ = app.paint(&mut st, w, h);
                }
                let p = app.paint(&mut st, w, h);
                let cut = st.r.truncated_texts(&p);
                let line = app.env.audio.hint(Row::Passthrough);
                assert!(p.text_runs().contains(&line), "{w}x{h}: no {line}");
                for text in [line, app.env.audio.hint(Row::Preference)] {
                    assert!(!cut.contains(&text), "{w}x{h}: {text} is cut");
                }
            }
        }
    }

    let app = app_on(&gpu, &mut st, speakers());
    let hint = app.env.audio.hint(Row::Passthrough);
    assert_eq!(app.env.audio.value(Row::Passthrough), "Not possible");
    assert!(hint.ends_with("which takes no bitstream"), "{hint}");
    let preference_hint = app.env.audio.hint(Row::Preference);
    assert!(
        preference_hint.contains("Other sound on that card stops during a bitstream"),
        "{preference_hint}"
    );

    let app = App::stress();
    assert_eq!(app.env.audio.value(Row::Passthrough), "Not read");
}

fn source_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

const STATES_AUDIO_OUTPUT: [(&str, &str); 3] = [
    ("tv-app/src/audio_control.rs", "AudioAbility"),
    ("tv-app/src/audio_outlook.rs", "AudioAbility"),
    ("tv-app/src/playback_info.rs", "reading.audio_out"),
];

const OUTPUT_WORDS: [&str; 6] = [
    "passthrough",
    "passed through",
    "bitstream",
    "downmix",
    "as pcm",
    "plays as {",
];

const SECOND_MODELS: [&str; 5] = [
    "SinkCaps",
    "SinkRange",
    "EldLayout",
    "accept_bitstream",
    "channels=(int)",
];

#[test]
fn only_the_places_that_read_luminas_answer_state_what_the_audio_output_does() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut files = Vec::new();
    for name in ["tv-app", "tv-core", "tv-providers", "tv-store"] {
        source_files(&crates.join(name).join("src"), &mut files);
    }
    let mut stating = Vec::new();
    let mut models = Vec::new();
    for file in files {
        let name = file
            .strip_prefix(crates)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&file).unwrap();
        let code = text.split("\n#[cfg(test)]").next().unwrap();
        let states = code.lines().any(|line| {
            line.split('"').skip(1).step_by(2).any(|words| {
                let words = words.to_lowercase();
                OUTPUT_WORDS.iter().any(|w| words.contains(w))
            })
        });
        if states {
            stating.push((name.clone(), code.to_string()));
        }
        for model in SECOND_MODELS.iter().filter(|m| code.contains(*m)) {
            models.push(format!("{name}: {model}"));
        }
    }
    stating.sort();
    assert_eq!(
        stating.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        STATES_AUDIO_OUTPUT.map(|(n, _)| n),
        "text about the audio output comes from lumina's plan or reading"
    );
    for ((name, code), (_, source)) in stating.iter().zip(STATES_AUDIO_OUTPUT) {
        assert!(code.contains(source), "{name} no longer reads {source}");
    }
    assert_eq!(models, Vec::<String>::new(), "a second model of the sink");
}

#[test]
fn stills_of_the_toy_story_4_details_page_with_the_whole_note_in_view() {
    let dir = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(dir).unwrap();
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        let mut app = app_on(&gpu, &mut st, earc_receiver());
        app.open_details_item(film(toy_story_tracks()));
        let note = note_on_details(&mut app, &mut st, w, h).expect("a note");
        for _ in 0..8 {
            app.settle(0.5);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, w, h);
        }
        let p = app.paint(&mut st, w, h);
        assert!(
            !st.r.truncated_texts(&p).contains(&note),
            "{w}x{h}: {note} is cut"
        );
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = dir.join(format!("audio_note_{w}x{h}.png"));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}
