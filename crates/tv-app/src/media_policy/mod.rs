#[cfg(feature = "desktop")]
pub use lumina_video_core::{audio_policy, subtitles};

#[cfg(not(feature = "desktop"))]
pub mod audio_policy;
#[cfg(not(feature = "desktop"))]
pub mod subtitles;

#[cfg(all(test, feature = "desktop"))]
#[allow(dead_code)]
#[path = "audio_policy.rs"]
mod audio_policy_copy;
#[cfg(all(test, feature = "desktop"))]
#[allow(dead_code)]
#[path = "subtitles.rs"]
mod subtitles_copy;

#[cfg(all(test, feature = "desktop"))]
mod drift {
    use std::time::Duration;

    use super::{audio_policy as up, audio_policy_copy as cp, subtitles as us, subtitles_copy as cs};

    const SRT: &[&str] = &[
        "1\n00:00:01,000 --> 00:00:04,000\nFirst\n\n2\n00:00:05,000 --> 00:00:08,000\nSecond\nline\n",
        "1\r\n00:00:01,000 --> 00:00:04,000\r\nCRLF\r\n\r\n",
        "00:00:09,500 --> 00:00:10,000\nNo index\n\n1\n00:00:01,000 --> 00:00:02,000\nOut of order\n",
        "",
        "garbage\n\nmore garbage\n",
        "1\n00:00:xx,000 --> 00:00:04,000\nBad stamp\n",
        "1\n01:02:03,004 --> 01:02:05,006\nHours <i>markup</i>\n",
        "1\n00:00:01,000 --> 00:00:04,000\n\n\n\n2\n00:00:05,000 --> 00:00:06,000\nAfter blanks\n",
        "1\n00:00:01,000 -> 00:00:04,000\nWrong arrow\n",
        "1\n00:00:01,000 --> 00:00:04,000\nUnicode \u{e9}\u{4e2d}\n",
    ];

    const VTT: &[&str] = &[
        "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\nFirst\n\n00:00:05.000 --> 00:00:08.000\nSecond\n",
        "WEBVTT\n\ncue1\n00:01.000 --> 00:04.000\nShort stamps\n",
        "WEBVTT\n\nNOTE a note\n\n00:00:01.000 --> 00:00:04.000 align:start\nSettings\n",
        "",
        "no header\n\n00:00:01.000 --> 00:00:04.000\nText\n",
        "WEBVTT\r\n\r\n00:00:01.000 --> 00:00:04.000\r\nCRLF\r\n",
        "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\nA\nB\nC\n",
        "WEBVTT\n\n00:00:zz.000 --> 00:00:04.000\nBad\n",
    ];

    fn shown_up(r: Result<us::SubtitleTrack, us::SubtitleError>) -> String {
        format!("{r:?}")
    }

    fn shown_cp(r: Result<cs::SubtitleTrack, cs::SubtitleError>) -> String {
        format!("{r:?}")
    }

    #[test]
    fn the_subtitle_copy_parses_srt_like_lumina() {
        for input in SRT {
            assert_eq!(
                shown_up(us::SubtitleTrack::from_srt(input)),
                shown_cp(cs::SubtitleTrack::from_srt(input)),
                "{input:?}"
            );
        }
    }

    #[test]
    fn the_subtitle_copy_parses_vtt_like_lumina() {
        for input in VTT {
            assert_eq!(
                shown_up(us::SubtitleTrack::from_vtt(input)),
                shown_cp(cs::SubtitleTrack::from_vtt(input)),
                "{input:?}"
            );
        }
    }

    #[test]
    fn the_subtitle_copy_looks_up_cues_like_lumina() {
        let input = SRT[0];
        let a = us::SubtitleTrack::from_srt(input).unwrap();
        let b = cs::SubtitleTrack::from_srt(input).unwrap();
        for ms in [0u64, 999, 1000, 3999, 4000, 4500, 5000, 7999, 8000, 60_000] {
            let at = Duration::from_millis(ms);
            assert_eq!(
                format!("{:?}", a.get_cue_at(at)),
                format!("{:?}", b.get_cue_at(at)),
                "{ms}"
            );
            let end = at + Duration::from_millis(2500);
            assert_eq!(
                format!("{:?}", a.get_cues_in_range(at, end)),
                format!("{:?}", b.get_cues_in_range(at, end)),
                "{ms}"
            );
        }
        assert_eq!(a.len(), b.len());
        assert_eq!(a.is_empty(), b.is_empty());
    }

    const CODEC_TEXT: &[&str] = &[
        "aac", "AAC LC", "mpeg4audio", "ac3", "AC-3", "Dolby Digital", "a52", "eac3", "E-AC-3",
        "DDP", "Enhanced AC-3", "dts", "DCA", "Coherent Acoustics", "dts-hd ma", "DTS:X",
        "truehd", "MLP", "opus", "flac", "vorbis", "mp3", "MPEG Layer 3", "pcm_s16le",
        "rawaudio", "", "subrip", "wmav2",
    ];

    fn codecs() -> Vec<(up::AudioCodec, cp::AudioCodec)> {
        use cp::AudioCodec as C;
        use up::AudioCodec as U;
        vec![
            (U::Aac, C::Aac),
            (U::Ac3, C::Ac3),
            (U::Eac3, C::Eac3),
            (U::Dts, C::Dts),
            (U::DtsHd, C::DtsHd),
            (U::TrueHd, C::TrueHd),
            (U::Opus, C::Opus),
            (U::Flac, C::Flac),
            (U::Mp3, C::Mp3),
            (U::Vorbis, C::Vorbis),
            (U::Pcm, C::Pcm),
            (U::Other, C::Other),
        ]
    }

    #[test]
    fn the_audio_copy_classifies_and_labels_like_lumina() {
        for text in CODEC_TEXT {
            assert_eq!(
                format!("{:?}", up::AudioCodec::classify(text)),
                format!("{:?}", cp::AudioCodec::classify(text)),
                "{text}"
            );
        }
        for (u, c) in codecs() {
            assert_eq!(u.is_bitstream(), c.is_bitstream());
            assert_eq!(u.display(), c.display());
            for title in [None, Some("Atmos"), Some("plain")] {
                assert_eq!(up::label_suffix(u, title), cp::label_suffix(c, title));
            }
        }
    }

    #[test]
    fn the_audio_copy_ranks_and_chooses_tracks_like_lumina() {
        let table = codecs();
        let tracks: Vec<(u32, usize, u32, &str, bool)> = vec![
            (0, 0, 2, "eng", false),
            (1, 1, 6, "eng", false),
            (2, 5, 8, "eng", true),
            (3, 3, 6, "fra", false),
            (4, 11, 2, "", false),
            (5, 4, 6, "deu", false),
            (6, 6, 2, "ENG", true),
        ];
        let up_tracks: Vec<up::TrackDesc> = tracks
            .iter()
            .map(|(i, c, ch, l, d)| up::TrackDesc {
                index: *i,
                codec: table[*c].0,
                channels: *ch,
                language: (!l.is_empty()).then(|| l.to_string()),
                default: *d,
            })
            .collect();
        let cp_tracks: Vec<cp::TrackDesc> = tracks
            .iter()
            .map(|(i, c, ch, l, d)| cp::TrackDesc {
                index: *i,
                codec: table[*c].1,
                channels: *ch,
                language: (!l.is_empty()).then(|| l.to_string()),
                default: *d,
            })
            .collect();
        for max in [1u32, 2, 6, 8] {
            for pass in [vec![], vec![5usize, 3], vec![1, 2, 3, 4, 5]] {
                let us_sink = up::SinkCaps {
                    max_channels: max,
                    passthrough: pass.iter().map(|i| table[*i].0).collect(),
                };
                let cs_sink = cp::SinkCaps {
                    max_channels: max,
                    passthrough: pass.iter().map(|i| table[*i].1).collect(),
                };
                assert_eq!(
                    format!("{:?}", us_sink.channel_mask_candidates()),
                    format!("{:?}", cs_sink.channel_mask_candidates())
                );
                for ch in [1u32, 2, 6, 8, 12] {
                    assert_eq!(us_sink.output_channels(ch), cs_sink.output_channels(ch));
                }
                for lang in [None, Some("eng"), Some("fr"), Some("de")] {
                    for decodes in [true, false] {
                        let hu = move |_: up::AudioCodec| decodes;
                        let hc = move |_: cp::AudioCodec| decodes;
                        assert_eq!(
                            format!("{:?}", up::rank_tracks(&up_tracks, &us_sink, lang, &hu)),
                            format!("{:?}", cp::rank_tracks(&cp_tracks, &cs_sink, lang, &hc)),
                            "{max} {pass:?} {lang:?} {decodes}"
                        );
                        assert_eq!(
                            up::choose_track(&up_tracks, &us_sink, lang, &hu),
                            cp::choose_track(&cp_tracks, &cs_sink, lang, &hc)
                        );
                    }
                }
                for t in 0..up_tracks.len() {
                    let hu = |_: up::AudioCodec| false;
                    let hc = |_: cp::AudioCodec| false;
                    assert_eq!(
                        format!("{:?}", up::playability(&up_tracks[t], &us_sink, &hu)),
                        format!("{:?}", cp::playability(&cp_tracks[t], &cs_sink, &hc))
                    );
                }
            }
        }
        assert_eq!(
            format!("{:?}", up::SinkCaps::pcm(0)),
            format!("{:?}", cp::SinkCaps::pcm(0))
        );
    }
}
