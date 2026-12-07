use crate::cec::*;
use crate::cec_monitor::*;

fn feed_all(p: &mut MonitorParser, text: &str) -> Vec<Msg> {
    let mut out: Vec<Msg> = text.lines().filter_map(|l| p.feed(l)).collect();
    out.extend(p.flush());
    out
}

#[test]
fn a_key_press_in_cec_ctl_output_becomes_a_message() {
    let mut p = MonitorParser::new();
    let got = feed_all(
        &mut p,
        "Received from TV to Playback Device 1 (0 to 4): USER_CONTROL_PRESSED (0x44):\n\tui-cmd: down (0x02)\n",
    );
    assert_eq!(got, vec![Msg::new(0, 4, op::USER_CONTROL_PRESSED, &[2])]);
}

#[test]
fn messages_are_split_at_each_header_and_params_attach() {
    let mut p = MonitorParser::new();
    let got = feed_all(
        &mut p,
        "Received from TV to all (0 to 15): REPORT_POWER_STATUS (0x90):\n\tpwr-state: standby (0x01)\nReceived from TV to Playback Device 1 (0 to 4): SET_OSD_NAME (0x47):\n\tname: LG TV\nTransmitted by Playback Device 1 to TV (4 to 0): GIVE_DEVICE_POWER_STATUS (0x8f)\n",
    );
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], Msg::new(0, 15, op::REPORT_POWER_STATUS, &[1]));
    assert_eq!(got[1].params, b"LG TV".to_vec());
    assert_eq!(got[2], Msg::new(4, 0, op::GIVE_POWER_STATUS, &[]));
}

#[test]
fn power_on_and_active_source_params_parse() {
    let mut p = MonitorParser::new();
    let got = feed_all(
        &mut p,
        "Received from TV to all (0 to 15): REPORT_POWER_STATUS (0x90):\n\tpwr-state: on (0x00)\nReceived from Playback Device 2 to all (8 to 15): ACTIVE_SOURCE (0x82):\n\tphys-addr: 2.1.0.0\n",
    );
    assert_eq!(got[0].params, vec![0]);
    assert_eq!(got[1], Msg::new(8, 15, op::ACTIVE_SOURCE, &[0x21, 0x00]));
}

#[test]
fn a_poll_and_zero_argument_messages_have_no_params() {
    let mut p = MonitorParser::new();
    let got = feed_all(
        &mut p,
        "Received from TV to all (0 to 15): STANDBY (0x36)\nReceived from TV to Playback Device 1 (0 to 4): USER_CONTROL_RELEASED (0x45)\n",
    );
    assert_eq!(
        got,
        vec![
            Msg::new(0, 15, op::STANDBY, &[]),
            Msg::new(0, 4, op::USER_CONTROL_RELEASED, &[])
        ]
    );
}

#[test]
fn a_transmit_failure_line_is_not_a_header() {
    let mut p = MonitorParser::new();
    let got = feed_all(
        &mut p,
        "Transmitted by Playback Device 1 to TV (4 to 0): IMAGE_VIEW_ON (0x04)\n\tTx, Not Acknowledged (4 attempts)\n",
    );
    assert_eq!(got, vec![Msg::new(4, 0, op::IMAGE_VIEW_ON, &[])]);
}

#[test]
fn noise_lines_are_ignored() {
    let mut p = MonitorParser::new();
    assert!(
        feed_all(
            &mut p,
            "Event: State Change: PA: 1.0.0.0, LA mask: 0x0010, Conn Info: yes\n\n"
        )
        .is_empty()
    );
}

#[test]
fn a_reply_becomes_cec_ctl_arguments_the_source_accepts() {
    let wake = send_args(&Msg::new(4, 0, op::IMAGE_VIEW_ON, &[])).unwrap();
    assert_eq!(wake, vec!["--to", "0", "--image-view-on"]);
    let active = send_args(&Msg::new(4, 15, op::ACTIVE_SOURCE, &[0x21, 0x30])).unwrap();
    assert_eq!(active[2], "--active-source=phys-addr=2.1.3.0");
    let name = send_args(&Msg::new(4, 0, op::SET_OSD_NAME, b"tvbench")).unwrap();
    assert_eq!(name[2], "--set-osd-name=name=tvbench");
    let ver = send_args(&Msg::new(4, 0, op::CEC_VERSION, &[5])).unwrap();
    assert_eq!(ver[2], "--cec-version=cec-version=version-1-4");
    let abort = send_args(&Msg::new(4, 0, op::FEATURE_ABORT, &[0xa0, 0])).unwrap();
    assert_eq!(
        abort[2],
        "--feature-abort=abort-msg=0xa0,reason=unrecognized-op"
    );
    let pa = send_args(&Msg::new(4, 15, op::REPORT_PHYSICAL_ADDRESS, &[0x10, 0, 4])).unwrap();
    assert_eq!(
        pa[2],
        "--report-physical-addr=phys-addr=1.0.0.0,prim-devtype=playback"
    );
    assert!(send_args(&Msg::new(4, 0, 0xa0, &[])).is_none());
}

const INFO: &str = "Driver Info:\n\tDriver Name                : vc4_hdmi\n\tAdapter Name               : vc4\n\tCapabilities               : 0x0000010f\n\tDriver version             : 6.12.0\n\tAvailable Logical Addresses: 1\n\tPhysical Address           : 1.0.0.0\n\tLogical Address Mask       : 0x0010\n\tCEC Version                : 1.4\n\tOSD Name                   : 'tvbench'\n\tLogical Addresses          : 1 (Allow Fallback to Unregistered)\n\n\t  Logical Address          : 4 (Playback Device 1)\n\t    Primary Device Type    : Playback\n\t    Logical Address Type   : Playback\n";

#[test]
fn the_physical_and_logical_address_are_read_from_plain_cec_ctl_output() {
    assert_eq!(parse_phys_line(INFO), Some(0x1000));
    assert_eq!(parse_logical_line(INFO), Some(4));
}

#[test]
fn an_unconfigured_adapter_has_no_logical_address_and_no_physical_address() {
    let out = "\tPhysical Address           : f.f.f.f\n\tLogical Address Mask       : 0x0000\n\tLogical Addresses          : 0\n";
    assert_eq!(parse_phys_line(out), Some(0xffff));
    assert_eq!(parse_logical_line(out), None);
    let na = "\tLogical Addresses          : 1\n\n\t  Logical Address          : Not Allocated\n";
    assert_eq!(parse_logical_line(na), None);
    assert_eq!(parse_phys_line("nothing"), None);
}
