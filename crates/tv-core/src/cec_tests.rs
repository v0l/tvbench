use crate::cec::*;
use glass_bench_core::input::{Event, KeyName};

const MONITOR_EDID: &[u8] = include_bytes!("../tests/fixtures/monitor_edid.bin");

fn edid_with_vsdb(pa: u16) -> Vec<u8> {
    let mut e = MONITOR_EDID[..128].to_vec();
    e[126] = 1;
    let mut cta = vec![0u8; 128];
    cta[0] = 0x02;
    cta[1] = 0x03;
    cta[4] = 0x66;
    cta[5..11].copy_from_slice(&[0x03, 0x0c, 0x00, (pa >> 8) as u8, pa as u8, 0x80]);
    cta[2] = 11;
    e.extend(cta);
    e
}

fn tv_msg(opcode: u8, params: &[u8]) -> Msg {
    Msg::new(TV, 4, opcode, params)
}

fn box_at(pa: u16) -> Playback {
    Playback::new(4, pa, "tvbench")
}

#[test]
fn physical_address_comes_from_the_hdmi_vendor_block() {
    assert_eq!(edid_physical_address(&edid_with_vsdb(0x1000)), Some(0x1000));
    assert_eq!(edid_physical_address(&edid_with_vsdb(0x2130)), Some(0x2130));
    assert_eq!(format_phys(0x2130), "2.1.3.0");
    assert_eq!(parse_phys("2.1.3.0"), Some(0x2130));
    assert_eq!(parse_phys("f.f.f.f"), Some(0xffff));
    assert_eq!(parse_phys("garbage"), None);
}

#[test]
fn a_real_monitor_edid_without_an_hdmi_block_has_no_address() {
    assert_eq!(MONITOR_EDID.len(), 256);
    assert_eq!(edid_physical_address(MONITOR_EDID), None);
    assert_eq!(edid_physical_address(&MONITOR_EDID[..128]), None);
    assert_eq!(edid_physical_address(&[0u8; 256]), None);
    assert_eq!(edid_physical_address(&[]), None);
}

#[test]
fn logical_address_takes_the_first_free_playback_slot() {
    assert_eq!(allocate_logical_address(|_| false), 4);
    assert_eq!(allocate_logical_address(|la| la == 4), 8);
    assert_eq!(allocate_logical_address(|la| la == 4 || la == 8), 11);
    assert_eq!(allocate_logical_address(|_| true), 15);
}

#[test]
fn wake_sends_view_on_then_claims_the_source() {
    let mut p = box_at(0x1000);
    let out = p.wake();
    let ops: Vec<u8> = out.iter().map(|m| m.opcode).collect();
    assert_eq!(
        ops,
        vec![op::IMAGE_VIEW_ON, op::TEXT_VIEW_ON, op::ACTIVE_SOURCE]
    );
    assert_eq!(out[0].to, TV);
    assert_eq!(out[2].to, BROADCAST);
    assert_eq!(out[2].params, vec![0x10, 0x00]);
    assert_eq!(out[2].from, 4);
}

#[test]
fn nothing_is_sent_while_the_address_is_unknown() {
    let mut p = box_at(INVALID_PHYS);
    assert!(p.wake().is_empty());
    assert!(p.make_active().is_empty());
    let mut q = Playback::new(UNREGISTERED, 0x1000, "tvbench");
    assert!(q.wake().is_empty());
}

#[test]
fn the_address_appearing_after_edid_triggers_the_wake() {
    let mut p = box_at(INVALID_PHYS);
    let out = p.set_physical(0x1000);
    assert_eq!(out.len(), 3);
    assert!(p.set_physical(0x1000).is_empty());
}

#[test]
fn user_control_pressed_and_released_become_key_events() {
    let mut p = box_at(0x1000);
    let down = p.on_message(&tv_msg(op::USER_CONTROL_PRESSED, &[0x01]));
    assert_eq!(down.keys.len(), 1);
    assert!(matches!(
        down.keys[0],
        Event::Key {
            key: KeyName::Up,
            down: true,
            ..
        }
    ));
    let up = p.on_message(&tv_msg(op::USER_CONTROL_RELEASED, &[]));
    assert!(matches!(
        up.keys[0],
        Event::Key {
            key: KeyName::Up,
            down: false,
            ..
        }
    ));
    assert!(
        p.on_message(&tv_msg(op::USER_CONTROL_RELEASED, &[]))
            .keys
            .is_empty()
    );
}

#[test]
fn a_new_press_releases_the_held_key_first() {
    let mut p = box_at(0x1000);
    p.on_message(&tv_msg(op::USER_CONTROL_PRESSED, &[0x01]));
    let r = p.on_message(&tv_msg(op::USER_CONTROL_PRESSED, &[0x02]));
    assert_eq!(r.keys.len(), 2);
    assert!(matches!(
        r.keys[0],
        Event::Key {
            key: KeyName::Up,
            down: false,
            ..
        }
    ));
    assert!(matches!(
        r.keys[1],
        Event::Key {
            key: KeyName::Down,
            down: true,
            ..
        }
    ));
}

#[test]
fn unmapped_keys_make_no_event() {
    let mut p = box_at(0x1000);
    assert!(
        p.on_message(&tv_msg(op::USER_CONTROL_PRESSED, &[0x6d]))
            .keys
            .is_empty()
    );
}

#[test]
fn keys_for_other_devices_are_ignored() {
    let mut p = box_at(0x1000);
    let m = Msg::new(TV, 8, op::USER_CONTROL_PRESSED, &[0x01]);
    assert!(p.on_message(&m).keys.is_empty());
}

#[test]
fn power_status_is_answered_and_tracked() {
    let mut p = box_at(0x1000);
    let r = p.on_message(&tv_msg(op::GIVE_POWER_STATUS, &[]));
    assert_eq!(r.send, vec![Msg::new(4, TV, op::REPORT_POWER_STATUS, &[0])]);
    p.on_message(&tv_msg(op::REPORT_POWER_STATUS, &[1]));
    assert_eq!(p.tv_power, Some(Power::Standby));
    p.on_message(&tv_msg(op::REPORT_POWER_STATUS, &[0]));
    assert_eq!(p.tv_power, Some(Power::On));
}

#[test]
fn a_tv_that_wakes_after_the_box_gets_the_active_source() {
    let mut p = box_at(0x1000);
    p.on_message(&tv_msg(op::REPORT_POWER_STATUS, &[1]));
    let r = p.on_message(&tv_msg(op::REPORT_POWER_STATUS, &[0]));
    assert_eq!(r.send.len(), 1);
    assert_eq!(r.send[0].opcode, op::ACTIVE_SOURCE);
    let again = p.on_message(&tv_msg(op::REPORT_POWER_STATUS, &[0]));
    assert!(again.send.is_empty());
}

#[test]
fn standby_only_follows_the_tv_when_enabled() {
    let mut p = box_at(0x1000);
    let m = Msg::new(TV, BROADCAST, op::STANDBY, &[]);
    assert!(!p.on_message(&m).standby);
    assert_eq!(p.tv_power, Some(Power::Standby));
    p.standby_follows_tv = true;
    assert!(p.on_message(&m).standby);
}

#[test]
fn identity_queries_are_answered() {
    let mut p = box_at(0x1000);
    let name = p.on_message(&tv_msg(op::GIVE_OSD_NAME, &[]));
    assert_eq!(
        name.send,
        vec![Msg::new(4, TV, op::SET_OSD_NAME, b"tvbench")]
    );
    let ver = p.on_message(&tv_msg(op::GET_CEC_VERSION, &[]));
    assert_eq!(ver.send, vec![Msg::new(4, TV, op::CEC_VERSION, &[5])]);
    let vendor = p.on_message(&tv_msg(op::GIVE_VENDOR_ID, &[]));
    assert_eq!(vendor.send[0].opcode, op::DEVICE_VENDOR_ID);
    assert_eq!(vendor.send[0].to, BROADCAST);
    let pa = p.on_message(&tv_msg(op::GIVE_PHYSICAL_ADDRESS, &[]));
    assert_eq!(pa.send[0].params, vec![0x10, 0x00, 4]);
}

#[test]
fn the_tv_name_is_remembered() {
    let mut p = box_at(0x1000);
    p.on_message(&tv_msg(op::SET_OSD_NAME, b"LG TV"));
    assert_eq!(p.tv_name.as_deref(), Some("LG TV"));
}

#[test]
fn another_active_source_clears_ours_and_a_stream_path_claims_it() {
    let mut p = box_at(0x1000);
    p.make_active();
    assert!(p.active);
    p.on_message(&Msg::new(8, BROADCAST, op::ACTIVE_SOURCE, &[0x20, 0x00]));
    assert!(!p.active);
    let r = p.on_message(&Msg::new(TV, BROADCAST, op::SET_STREAM_PATH, &[0x10, 0x00]));
    assert!(p.active);
    assert_eq!(r.send[0].opcode, op::ACTIVE_SOURCE);
    let other = p.on_message(&Msg::new(TV, BROADCAST, op::SET_STREAM_PATH, &[0x20, 0x00]));
    assert!(other.send.is_empty());
}

#[test]
fn unknown_directed_opcodes_get_a_feature_abort() {
    let mut p = box_at(0x1000);
    let r = p.on_message(&tv_msg(0xa0, &[]));
    assert_eq!(r.send, vec![Msg::new(4, TV, op::FEATURE_ABORT, &[0xa0, 0])]);
    let b = p.on_message(&Msg::new(TV, BROADCAST, 0xa0, &[]));
    assert!(b.send.is_empty());
}

#[test]
fn the_message_log_keeps_the_last_twenty() {
    let mut p = box_at(0x1000);
    for i in 0..30u8 {
        p.on_message(&tv_msg(op::USER_CONTROL_PRESSED, &[i]));
    }
    let log = p.log();
    assert_eq!(log.len(), 20);
    assert!(log[19].contains("USER_CONTROL_PRESSED 1d"));
}

#[test]
fn diag_text_lists_each_adapter_and_says_no_reply() {
    let a = AdapterState {
        device: "/dev/cec0".into(),
        physical: Some(0x1000),
        logical: Some(4),
        tv_name: None,
        tv_power: Some("on".into()),
        log: vec!["0->4 GIVE_OSD_NAME".into()],
    };
    let b = AdapterState {
        device: "/dev/cec1".into(),
        ..AdapterState::default()
    };
    let t = diag_text(&[a.clone(), b]);
    assert!(t.contains("adapter /dev/cec0"));
    assert!(t.contains("physical address: 1.0.0.0"));
    assert!(t.contains("tv name: no reply"));
    assert!(t.contains("tv power: on"));
    assert!(t.contains("physical address: unknown"));
    assert!(t.contains("adapter /dev/cec1"));
    assert!(diag_text(&[]).contains("no CEC adapter"));
    assert_eq!(settings_lines(&[a]).len(), 1);
}

fn flag_dirs(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("tvbench-cec-flag-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    (root.clone(), root.join("boot-flag"))
}

#[test]
fn the_config_file_wins_and_the_boot_file_is_the_fallback() {
    let (cfg, boot) = flag_dirs("sources");
    assert!(!standby_follows_tv(&cfg, &boot));
    std::fs::write(&boot, "").unwrap();
    assert!(standby_follows_tv(&cfg, &boot));
    write_standby_follows_tv(&cfg, false).unwrap();
    assert!(!standby_follows_tv(&cfg, &boot));
    write_standby_follows_tv(&cfg, true).unwrap();
    assert!(standby_follows_tv(&cfg, &boot));
    std::fs::remove_file(&boot).unwrap();
    assert!(standby_follows_tv(&cfg, &boot));
    write_standby_follows_tv(&cfg, false).unwrap();
    assert!(!standby_follows_tv(&cfg, &boot));
    std::fs::write(cfg.join(STANDBY_CONFIG_FILE), "garbage").unwrap();
    assert!(!standby_follows_tv(&cfg, &boot));
    std::fs::write(&boot, "").unwrap();
    assert!(standby_follows_tv(&cfg, &boot));
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn both_flag_sources_drive_the_standby_reaction() {
    let (cfg, boot) = flag_dirs("reaction");
    let m = Msg::new(TV, BROADCAST, op::STANDBY, &[]);
    let mut p = box_at(0x1000);
    p.standby_follows_tv = standby_follows_tv(&cfg, &boot);
    assert!(!p.on_message(&m).standby);
    std::fs::write(&boot, "").unwrap();
    p.standby_follows_tv = standby_follows_tv(&cfg, &boot);
    assert!(p.on_message(&m).standby);
    write_standby_follows_tv(&cfg, false).unwrap();
    p.standby_follows_tv = standby_follows_tv(&cfg, &boot);
    assert!(!p.on_message(&m).standby);
    std::fs::remove_file(&boot).unwrap();
    write_standby_follows_tv(&cfg, true).unwrap();
    p.standby_follows_tv = standby_follows_tv(&cfg, &boot);
    assert!(p.on_message(&m).standby);
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_box_that_starts_with_the_tv_in_standby_sends_image_view_on_first() {
    let mut p = box_at(0x1000);
    let out = p.wake();
    assert_eq!(out[0], Msg::new(4, TV, op::IMAGE_VIEW_ON, &[]));
}
