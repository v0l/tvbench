#![allow(clippy::duplicate_mod)]
#[path = "../card_focus_bounds.rs"]
mod card_focus_bounds;
#[path = "../debug_metrics.rs"]
mod debug_metrics;
#[path = "../debug_osd_graphs.rs"]
mod debug_osd_graphs;
#[path = "../focus_clearance.rs"]
mod focus_clearance;
#[path = "../ghost_letters.rs"]
mod ghost_letters;
#[path = "../hdmi_row_layout.rs"]
#[cfg(feature = "os")]
mod hdmi_row_layout;
#[path = "../hdr_badge.rs"]
mod hdr_badge;
#[path = "../high_contrast.rs"]
mod high_contrast;
#[path = "../keyboard_conformance.rs"]
mod keyboard_conformance;
#[path = "../keyboard_layout.rs"]
mod keyboard_layout;
#[path = "../layout.rs"]
mod layout;
#[path = "../live_chips_layout.rs"]
mod live_chips_layout;
#[path = "../media_badges_layout.rs"]
mod media_badges_layout;
#[path = "../partial_rows_text.rs"]
mod partial_rows_text;
#[path = "../quality_row.rs"]
mod quality_row;
#[path = "../row_layout.rs"]
mod row_layout;
#[path = "../single_text_owner.rs"]
mod single_text_owner;
#[path = "../single_text_owner_fields.rs"]
mod single_text_owner_fields;
#[path = "../state_contrast.rs"]
mod state_contrast;
#[path = "../state_layout.rs"]
#[cfg(target_os = "linux")]
mod state_layout;
#[path = "../stress_layout.rs"]
#[cfg(target_os = "linux")]
mod stress_layout;
#[path = "../tile_images.rs"]
mod tile_images;
#[path = "../toast_layout.rs"]
mod toast_layout;
#[path = "../trickplay_bubble.rs"]
mod trickplay_bubble;
#[path = "../widget_journeys.rs"]
mod widget_journeys;
#[path = "../widget_stills.rs"]
mod widget_stills;
