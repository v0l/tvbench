#![allow(clippy::duplicate_mod)]
#[path = "../app.rs"]
mod app;
#[path = "../apps_row.rs"]
mod apps_row;
#[path = "../audio_settings.rs"]
mod audio_settings;
#[path = "../back_navigation.rs"]
mod back_navigation;
#[path = "../cec_settings.rs"]
#[cfg(feature = "os")]
mod cec_settings;
#[path = "../error_states.rs"]
mod error_states;
#[path = "../hover_everywhere.rs"]
mod hover_everywhere;
#[path = "../hover_pill.rs"]
mod hover_pill;
#[path = "../hover_player_menus.rs"]
mod hover_player_menus;
#[path = "../hover_scroll.rs"]
mod hover_scroll;
#[path = "../input.rs"]
mod input;
#[path = "../late_input.rs"]
#[cfg(feature = "os")]
mod late_input;
#[path = "../media_badges_ui.rs"]
mod media_badges_ui;
#[path = "../navigation.rs"]
mod navigation;
#[path = "../navigation_banner.rs"]
mod navigation_banner;
#[path = "../navigation_keys.rs"]
mod navigation_keys;
#[path = "../navigation_pointer.rs"]
mod navigation_pointer;
#[path = "../panel_touch.rs"]
mod panel_touch;
#[path = "../phone_details.rs"]
mod phone_details;
#[path = "../phone_home.rs"]
mod phone_home;
#[path = "../phone_library.rs"]
mod phone_library;
#[path = "../phone_live.rs"]
mod phone_live;
#[path = "../phone_search.rs"]
mod phone_search;
#[path = "../phone_sources.rs"]
mod phone_sources;
#[path = "../screensaver.rs"]
mod screensaver;
#[path = "../scroll_anchor.rs"]
mod scroll_anchor;
#[path = "../shared_row_look.rs"]
mod shared_row_look;

#[path = "../scroll_clamp.rs"]
mod scroll_clamp;
#[path = "../scroll_lists.rs"]
mod scroll_lists;
#[path = "../scroll_stills.rs"]
mod scroll_stills;
#[path = "../scroll_walk.rs"]
mod scroll_walk;
#[path = "../search_fuzzy.rs"]
mod search_fuzzy;
#[path = "../search_grid.rs"]
mod search_grid;
#[path = "../settings_browse_journey.rs"]
mod settings_browse_journey;
#[path = "../settings_categories.rs"]
mod settings_categories;
#[path = "../settings_end_room.rs"]
mod settings_end_room;
#[path = "../settings_focus_contrast.rs"]
mod settings_focus_contrast;
#[path = "../settings_frame_cost.rs"]
mod settings_frame_cost;
#[path = "../settings_pointer.rs"]
mod settings_pointer;
#[path = "../settings_search.rs"]
mod settings_search;
#[path = "../settings_source_card.rs"]
mod settings_source_card;
#[path = "../stored_settings.rs"]
mod stored_settings;
#[path = "../subtitle_settings.rs"]
mod subtitle_settings;
