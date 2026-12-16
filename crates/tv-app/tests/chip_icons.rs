use glass_bench_ui::ICONS;
use tv_app::overlay::Chip;

#[test]
fn every_chip_has_an_icon_and_every_icon_is_reachable_from_a_chip() {
    use glass_bench_ui::Icon;
    let chips = Chip::ALL;
    assert_eq!(chips.len(), 12);
    let mut reached: Vec<Icon> = Vec::new();
    for paused in [false, true] {
        for muted in [false, true] {
            for aspect in ["Fit", "Fill"] {
                for chip in chips {
                    let (icon, _) =
                        tv_app::overlay_view::icon_for_state(chip, paused, muted, aspect, "1x");
                    if !reached.contains(&icon) {
                        reached.push(icon);
                    }
                }
            }
        }
    }
    for i in ICONS {
        if matches!(i, Icon::Check | Icon::Like | Icon::Liked) {
            continue;
        }
        assert!(reached.contains(&i), "{i:?} has no chip");
    }
}
