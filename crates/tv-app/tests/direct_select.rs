use tv_app::direct_run::direct_selected;

#[test]
fn only_the_exact_value_direct_selects_the_direct_path() {
    assert!(direct_selected(Some("direct")));
}

#[test]
fn unset_cage_and_other_values_keep_the_windowed_path() {
    assert!(!direct_selected(None));
    assert!(!direct_selected(Some("cage")));
    assert!(!direct_selected(Some("")));
    assert!(!direct_selected(Some("Direct")));
    assert!(!direct_selected(Some("direct ")));
}

#[test]
fn main_dispatches_on_the_selector_before_the_windowed_run() {
    let main = include_str!("../src/main.rs");
    let direct = main.find("direct_requested()").unwrap();
    let windowed = main.find("window::run,").unwrap();
    assert!(direct < windowed);
    assert!(main.contains("tv_app::direct_boot::run_with_fallback("));
    assert!(main.contains("tv_app::direct_run::run,"));
}

#[test]
fn the_default_unit_starts_through_the_selector_script_and_direct_is_the_default() {
    let unit = include_str!(
        "../../../buildroot/board/tvbench/overlay/usr/lib/systemd/system/tvbench.service"
    );
    assert!(unit.contains("ExecStart=/usr/libexec/tvbench-start"));
    assert!(!unit.contains("TVBENCH_DISPLAY="));
    assert!(unit.contains("Description=tvbench launcher\n"));
    let script = include_str!("../../../buildroot/board/tvbench/overlay/usr/libexec/tvbench-start");
    assert!(script.contains("mode=${TVBENCH_DISPLAY:-direct}"));
    assert!(script.contains("TVBENCH_CAGE_CMD:-/usr/bin/cage -s -- /usr/bin/tvbench"));
    assert!(script.contains("if [ \"$mode\" = cage ]; then"));
    assert!(script.contains("cage_installed"));
}
