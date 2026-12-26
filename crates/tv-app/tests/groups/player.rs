#![allow(clippy::duplicate_mod)]
#[path = "../audio_outlook.rs"]
#[cfg(target_os = "linux")]
mod audio_outlook;
#[path = "../bench_run.rs"]
mod bench_run;
#[path = "../bench_window_player.rs"]
mod bench_window_player;
#[path = "../decoder_attempts_panel.rs"]
mod decoder_attempts_panel;
#[path = "../desktop_hdr.rs"]
mod desktop_hdr;
#[path = "../flat_frames.rs"]
mod flat_frames;
#[path = "../frame_pump_journey.rs"]
mod frame_pump_journey;
#[path = "../info_panel_columns.rs"]
mod info_panel_columns;
#[path = "../info_panel_reach.rs"]
mod info_panel_reach;
#[path = "../info_panel_window_edge.rs"]
mod info_panel_window_edge;
#[path = "../overlay_effect_stills.rs"]
mod overlay_effect_stills;
#[path = "../play_claim.rs"]
mod play_claim;
#[path = "../playback_info_panel.rs"]
mod playback_info_panel;
#[path = "../playback_options_panel.rs"]
mod playback_options_panel;
#[path = "../playback_outlook.rs"]
mod playback_outlook;
#[path = "../player_flow.rs"]
mod player_flow;
#[path = "../player_pointer.rs"]
mod player_pointer;
#[path = "../quality_parity.rs"]
mod quality_parity;
#[path = "../phone_player.rs"]
mod phone_player;
#[path = "../real_probe.rs"]
mod real_probe;
#[path = "../stalled_open.rs"]
mod stalled_open;
