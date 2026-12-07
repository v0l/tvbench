use crate::cec::*;
use crate::cec_monitor::*;

fn feed_all(p: &mut MonitorParser, text: &str) -> Vec<Msg> {
    let mut out: Vec<Msg> = text.lines().filter_map(|l| p.feed(l)).collect();
    out.extend(p.flush());
    out
}

#[test]
fn a_key_press_in_cec_ctl_output_becomes_a_message() {
    let mut p = MonitorParser::new(4);
    let got = feed_all(
        &mut p,
        "Received from TV (0) to Playback Device 1 (4): USER_CONTROL_PRESSED (0x44):\n\tui-cmd: Down (0x02)\n",
    );
    assert_eq!(got, vec![Msg::new(0, 4, op::USER_CONTROL_PRESSED, &[2])]);
}

#[test]
fn messages_are_split_at_each_header_and_params_attach() {
    let mut p = MonitorParser::new(4);
    let got = feed_all(
        &mut p,
        "Received from TV (0) to all (15): REPORT_POWER_STATUS (0x90):\n\tpwr-state: standby (0x01)\nReceived from TV (0) to Playback Device 1 (4): SET_OSD_NAME (0x47):\n\tname: LG TV\nTransmitted by Playback Device 1 (4) to TV (0): GIVE_DEVICE_POWER_STATUS (0x8f)\n",
    );
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], Msg::new(0, 15, op::REPORT_POWER_STATUS, &[1]));
    assert_eq!(got[1].params, b"LG TV".to_vec());
    assert_eq!(got[2], Msg::new(4, 0, op::GIVE_POWER_STATUS, &[]));
}

#[test]
fn old_style_headers_without_a_destination_use_our_address() {
    let mut p = MonitorParser::new(8);
    let got = feed_all(&mut p, "Received from TV (0): STANDBY (0x36)\n");
    assert_eq!(got, vec![Msg::new(0, 8, op::STANDBY, &[])]);
}

#[test]
fn the_opcode_on_the_second_line_is_found() {
    let mut p = MonitorParser::new(4);
    let got = feed_all(
        &mut p,
        "Received from TV (0) to all (15):\nCEC_MSG_STANDBY (0x36)\n",
    );
    assert_eq!(got, vec![Msg::new(0, 15, op::STANDBY, &[])]);
}

#[test]
fn noise_lines_are_ignored() {
    let mut p = MonitorParser::new(4);
    assert!(feed_all(&mut p, "Initial Event: State Change: PA: 1.0.0.0\n\n").is_empty());
}

#[test]
fn a_reply_becomes_cec_ctl_arguments() {
    let wake = send_args(&Msg::new(4, 0, op::IMAGE_VIEW_ON, &[])).unwrap();
    assert_eq!(wake, vec!["--to", "0", "--image-view-on"]);
    let active = send_args(&Msg::new(4, 15, op::ACTIVE_SOURCE, &[0x21, 0x30])).unwrap();
    assert_eq!(active[2], "--active-source=phys-addr=2.1.3.0");
    let name = send_args(&Msg::new(4, 0, op::SET_OSD_NAME, b"tvbench")).unwrap();
    assert_eq!(name[2], "--set-osd-name=name=tvbench");
    assert!(send_args(&Msg::new(4, 0, 0xa0, &[])).is_none());
}

#[test]
fn the_physical_and_logical_address_are_read_from_plain_cec_ctl_output() {
    let out = "Driver Info:\n\tDriver Name                : vc4\n\tPhysical Address           : 1.0.0.0\n\tLogical Addresses          : 1 (Playback Device 1)\n\t  Logical Address          : 4 (Playback Device 1)\n";
    assert_eq!(parse_phys_line(out), Some(0x1000));
    assert_eq!(parse_logical_line(out), Some(1));
    assert_eq!(parse_phys_line("Physical Address : f.f.f.f"), Some(0xffff));
    assert_eq!(parse_phys_line("nothing"), None);
}
