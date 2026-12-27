#![allow(clippy::duplicate_mod)]
#[path = "../appshots_run.rs"]
mod appshots_run;
#[path = "../about_screen.rs"]
mod about_screen;
#[path = "../boot_diag.rs"]
mod boot_diag;
#[path = "../busy_still.rs"]
mod busy_still;
#[path = "../chip_icons.rs"]
mod chip_icons;
#[path = "../colour_literals.rs"]
mod colour_literals;
#[path = "../device_wiring.rs"]
mod device_wiring;
#[path = "../diag.rs"]
mod diag;
#[path = "../direct_display.rs"]
#[cfg(feature = "os")]
mod direct_display;
#[path = "../direct_run.rs"]
#[cfg(feature = "os")]
mod direct_run;
#[path = "../direct_select.rs"]
#[cfg(feature = "os")]
mod direct_select;
mod files;
#[path = "../hdmi_unit.rs"]
#[cfg(feature = "os")]
mod hdmi_unit;
#[path = "../logs_panel.rs"]
mod logs_panel;
#[path = "../network_retry.rs"]
mod network_retry;
#[path = "../network_settings.rs"]
#[cfg(feature = "os")]
mod network_settings;
#[path = "../no_glass_copy.rs"]
mod no_glass_copy;
#[path = "../os_updates.rs"]
#[cfg(feature = "os")]
mod os_updates;
#[path = "../play_cli.rs"]
mod play_cli;
#[path = "../one_app.rs"]
mod one_app;
#[path = "../info_plist.rs"]
mod info_plist;
#[path = "../player_boundary.rs"]
mod player_boundary;
#[path = "../power_helper.rs"]
#[cfg(feature = "os")]
mod power_helper;
#[path = "../power_menu.rs"]
#[cfg(feature = "os")]
mod power_menu;
#[path = "../remote.rs"]
mod remote;
#[path = "../splash.rs"]
mod splash;
#[path = "../ssh_settings.rs"]
#[cfg(feature = "os")]
mod ssh_settings;
#[path = "../updates.rs"]
mod updates;
#[path = "../webos_remote.rs"]
mod webos_remote;
#[path = "../webos_update.rs"]
mod webos_update;
