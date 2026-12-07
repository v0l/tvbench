#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfacePlan {
    pub size: (u32, u32),
    pub smaller_than_mode: bool,
}

pub fn plan_surface(window: (u32, u32), mode: Option<(u32, u32)>, kiosk: bool) -> SurfacePlan {
    let window = (window.0.max(1), window.1.max(1));
    match mode {
        Some(m) if kiosk && m.0 > 0 && m.1 > 0 => {
            let smaller = window.0 < m.0 || window.1 < m.1;
            SurfacePlan {
                size: if smaller { m } else { window },
                smaller_than_mode: smaller,
            }
        }
        _ => SurfacePlan {
            size: window,
            smaller_than_mode: false,
        },
    }
}

pub fn describe(plan: &SurfacePlan, window: (u32, u32), mode: (u32, u32), scale: f64) -> String {
    format!(
        "surface {}x{} from window {}x{}, output mode {}x{}, scale {:.2}{}",
        plan.size.0,
        plan.size.1,
        window.0,
        window.1,
        mode.0,
        mode.1,
        scale,
        if plan.smaller_than_mode {
            ", window smaller than the mode, using the mode size"
        } else {
            ""
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kiosk_on_1080p_with_a_matching_window_keeps_it() {
        let p = plan_surface((1920, 1080), Some((1920, 1080)), true);
        assert_eq!(p.size, (1920, 1080));
        assert!(!p.smaller_than_mode);
    }

    #[test]
    fn kiosk_on_4k_with_a_1080p_window_uses_the_mode_and_flags_it() {
        let p = plan_surface((1920, 1080), Some((3840, 2160)), true);
        assert_eq!(p.size, (3840, 2160));
        assert!(p.smaller_than_mode);
        assert!(describe(&p, (1920, 1080), (3840, 2160), 1.0).contains("smaller"));
    }

    #[test]
    fn a_desktop_window_is_never_resized_to_the_monitor() {
        let p = plan_surface((1280, 720), Some((3840, 2160)), false);
        assert_eq!(p.size, (1280, 720));
        assert!(!p.smaller_than_mode);
    }

    #[test]
    fn unknown_mode_and_zero_sizes_are_safe() {
        assert_eq!(plan_surface((0, 0), None, true).size, (1, 1));
        assert_eq!(
            plan_surface((800, 600), Some((0, 0)), true).size,
            (800, 600)
        );
    }

    #[test]
    fn a_larger_window_than_the_mode_is_kept() {
        let p = plan_surface((3840, 2160), Some((1920, 1080)), true);
        assert_eq!(p.size, (3840, 2160));
        assert!(!p.smaller_than_mode);
    }
}
