#![allow(clippy::duplicate_mod)]
#[path = "../boot_diag.rs"]
mod boot_diag;
#[path = "../device_wiring.rs"]
mod device_wiring;
#[path = "../diag.rs"]
mod diag;
#[path = "../direct_display.rs"]
mod direct_display;
#[path = "../direct_run.rs"]
mod direct_run;
#[path = "../direct_select.rs"]
mod direct_select;
mod files;
#[path = "../hdmi_unit.rs"]
mod hdmi_unit;
#[path = "../logs_panel.rs"]
mod logs_panel;
#[path = "../network_retry.rs"]
mod network_retry;
#[path = "../network_settings.rs"]
mod network_settings;
#[path = "../no_glass_copy.rs"]
mod no_glass_copy;
#[path = "../os_updates.rs"]
mod os_updates;
#[path = "../remote.rs"]
mod remote;
#[path = "../updates.rs"]
mod updates;
#[path = "../webos_remote.rs"]
mod webos_remote;
#[path = "../webos_update.rs"]
mod webos_update;
