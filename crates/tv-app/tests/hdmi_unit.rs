#![cfg(unix)]

use tv_app::hdmi_link::{HdmiLink, parse_state};

const SAMPLE: &str = include_str!("data/drm_state_sample.txt");

fn run_unit(dri: &std::path::Path, out: &std::path::Path) -> std::process::Output {
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../buildroot/board/tvbench/overlay/usr/libexec/tvbench-hdmi-link");
    std::process::Command::new("bash")
        .arg(script)
        .arg("once")
        .env("TVBENCH_DRI_DIR", dri)
        .env("TVBENCH_BOOT_DIR", out.join("boot"))
        .env("TVBENCH_DIAG_DIR", out.join("diag"))
        .env("TVBENCH_RUN_DIR", out.join("run"))
        .env("TVBENCH_NO_MOUNT", "1")
        .env("TVBENCH_NO_REMOUNT", "1")
        .env("TVBENCH_DIAG_OWNER", "nobody:nobody")
        .output()
        .unwrap()
}

#[test]
fn the_root_unit_writes_the_hdmi_lines_to_boot_data_and_run() {
    let tmp = std::env::temp_dir().join(format!("tvb-hdmi-{}", std::process::id()));
    let dri = tmp.join("dri");
    std::fs::create_dir_all(dri.join("0")).unwrap();
    std::fs::create_dir_all(tmp.join("boot")).unwrap();
    std::fs::write(dri.join("0/state"), SAMPLE).unwrap();
    let o = run_unit(&dri, &tmp);
    assert!(o.status.success(), "{o:?}");

    for path in ["boot/tvbench-diag/hdmi.txt", "diag/hdmi.txt"] {
        let text = std::fs::read_to_string(tmp.join(path)).unwrap();
        for want in [
            "connector[32]: HDMI-A-1",
            "output_bpc=8",
            "output_format=YUV 4:2:2",
            "tmds_char_rate=594000000",
            "max_requested_bpc=8",
            "mode: \"3840x2160\": 60 594000",
        ] {
            assert!(text.contains(want), "{path} lacks {want}:\n{text}");
        }
        assert!(!text.contains("Writeback"), "{path}");
    }

    let run = std::fs::read_to_string(tmp.join("run/hdmi-state")).unwrap();
    let link = parse_state(&run).into_iter().next().unwrap();
    assert_eq!(link.summary(), "HDMI-A-1 3840x2160@60 8 bpc YUV 4:2:2");
    assert!(link.subsampled());
    assert_eq!(link.max_requested_bpc, Some(8));
    assert_eq!(link.value_label(), "3840x2160 60 Hz 8 bit YUV 4:2:2");
    assert!(link.hint().contains("subsampled"));

    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(tmp.join("run/hdmi-state"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o004, 0o004, "world readable");
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn the_root_unit_keeps_the_crtc_lines_the_parser_follows() {
    let tmp = std::env::temp_dir().join(format!("tvb-hdmi-crtc-{}", std::process::id()));
    let dri = tmp.join("dri");
    std::fs::create_dir_all(dri.join("0")).unwrap();
    std::fs::create_dir_all(tmp.join("boot")).unwrap();
    let dump = format!(
        "crtc[90]: crtc-0\n\tenable=0\n\tactive=0\n\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0\n{}crtc[96]: crtc-1\n\tenable=0\n\tactive=0\n\tmode: \"\": 0 0 0 0 0 0 0 0 0 0 0x0 0x0\n",
        SAMPLE
    );
    std::fs::write(dri.join("0/state"), dump).unwrap();
    let o = run_unit(&dri, &tmp);
    assert!(o.status.success(), "{o:?}");
    let run = std::fs::read_to_string(tmp.join("run/hdmi-state")).unwrap();
    assert!(run.contains("crtc[84]: crtc-2"), "{run}");
    assert!(run.contains("active=1"), "{run}");
    let link = parse_state(&run).into_iter().next().unwrap();
    assert_eq!(link.value_label(), "3840x2160 60 Hz 8 bit YUV 4:2:2");
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn an_unreadable_debugfs_says_so_instead_of_failing() {
    let tmp = std::env::temp_dir().join(format!("tvb-hdmi-none-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let o = run_unit(&tmp.join("missing"), &tmp);
    assert!(o.status.success());
    let text = std::fs::read_to_string(tmp.join("diag/hdmi.txt")).unwrap();
    assert!(text.contains("no HDMI state readable"));
    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn the_settings_row_reads_the_file_the_unit_writes() {
    let tmp = std::env::temp_dir().join(format!("tvb-hdmi-row-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("hdmi-state"), SAMPLE).unwrap();
    let link = HdmiLink::load_from(&tmp.join("hdmi-state")).unwrap();
    assert!(link.subsampled());
    assert!(link.hint().contains("1080p"));
    assert!(HdmiLink::load_from(&tmp.join("missing")).is_none());
    let _ = std::fs::remove_dir_all(tmp);
}
