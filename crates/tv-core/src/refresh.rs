use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Match {
    Off,
    #[default]
    Auto,
    Always,
}

impl Match {
    pub const ALL: [Match; 3] = [Match::Off, Match::Auto, Match::Always];

    pub fn label(self) -> &'static str {
        match self {
            Match::Off => "Off",
            Match::Auto => "Auto",
            Match::Always => "Always",
        }
    }

    pub fn index(self) -> usize {
        Match::ALL.iter().position(|m| *m == self).unwrap_or(1)
    }

    pub fn from_index(i: usize) -> Match {
        Match::ALL.get(i).copied().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Content {
    pub fps: f32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    Keep,
    Desktop,
    Content(Content),
}

pub fn want(active: bool, video_on_screen: bool, content: Option<Content>) -> Want {
    match (active, video_on_screen, content) {
        (false, _, _) => Want::Desktop,
        (true, true, Some(c)) if c.fps > 0.0 => Want::Content(c),
        _ => Want::Keep,
    }
}

pub fn target(policy: Match, want: Want, modes: &[Mode], desktop: Mode) -> Option<Mode> {
    match want {
        Want::Keep => None,
        Want::Desktop => Some(desktop),
        Want::Content(c) => Some(choose(policy, modes, desktop, c).unwrap_or(desktop)),
    }
}

const NTSC_RATIO: f64 = 1000.0 / 1001.0;

pub fn tolerance() -> f64 {
    (1.0 - NTSC_RATIO) / 2.0
}

pub fn multiple(refresh_mhz: u32, fps: f32) -> Option<u32> {
    if fps <= 0.0 || refresh_mhz == 0 {
        return None;
    }
    let hz = refresh_mhz as f64 / 1000.0;
    let n = (hz / fps as f64).round();
    if n < 1.0 {
        return None;
    }
    let error = (hz - n * fps as f64).abs() / hz;
    (error <= tolerance()).then_some(n as u32)
}

pub fn choose(policy: Match, modes: &[Mode], desktop: Mode, content: Content) -> Option<Mode> {
    if policy == Match::Off || multiple(desktop.refresh_mhz, content.fps).is_some() {
        return None;
    }
    let same_size = |m: &Mode| m.width == desktop.width && m.height == desktop.height;
    let allowed = |m: &Mode| match policy {
        Match::Off => false,
        Match::Auto => same_size(m) || m.height >= content.height,
        Match::Always => true,
    };
    modes
        .iter()
        .filter(|m| allowed(m) && multiple(m.refresh_mhz, content.fps).is_some())
        .min_by_key(|m| {
            (
                !same_size(m),
                u64::MAX - m.width as u64 * m.height as u64,
                m.refresh_mhz.abs_diff(desktop.refresh_mhz),
                u32::MAX - m.refresh_mhz,
            )
        })
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(width: u32, height: u32, refresh_mhz: u32) -> Mode {
        Mode {
            width,
            height,
            refresh_mhz,
        }
    }

    fn pi_tv() -> Vec<Mode> {
        vec![
            m(2560, 1440, 59_951),
            m(1920, 1080, 60_000),
            m(1920, 1080, 59_940),
            m(1920, 1080, 50_000),
            m(1680, 1050, 59_883),
            m(1280, 720, 60_000),
            m(1280, 720, 59_940),
            m(1280, 720, 50_000),
            m(720, 576, 50_000),
        ]
    }

    fn uhd_tv() -> Vec<Mode> {
        vec![
            m(3840, 2160, 60_000),
            m(3840, 2160, 59_940),
            m(3840, 2160, 50_000),
            m(3840, 2160, 30_000),
            m(3840, 2160, 29_970),
            m(3840, 2160, 25_000),
            m(3840, 2160, 24_000),
            m(3840, 2160, 23_976),
            m(1920, 1080, 120_000),
            m(1920, 1080, 72_000),
            m(1920, 1080, 48_000),
            m(1920, 1080, 47_952),
        ]
    }

    fn film(fps: f32) -> Content {
        Content { fps, height: 1080 }
    }

    #[test]
    fn the_tolerance_tells_sixty_from_fifty_nine_ninety_four() {
        assert_eq!(multiple(60_000, 30.0), Some(2));
        assert_eq!(multiple(59_940, 30.0), None);
        assert_eq!(multiple(60_000, 30_000.0 / 1001.0), None);
        assert_eq!(multiple(59_940, 30_000.0 / 1001.0), Some(2));
        assert_eq!(multiple(59_951, 25.0), None);
        assert_eq!(multiple(50_000, 25.0), Some(2));
        assert_eq!(multiple(50_000, 50.0), Some(1));
        assert_eq!(multiple(60_000, 25.0), None);
    }

    #[test]
    fn twenty_five_on_the_pi_tv_goes_to_1080p50() {
        let desktop = pi_tv()[0];
        assert_eq!(
            choose(Match::Auto, &pi_tv(), desktop, film(25.0)),
            Some(m(1920, 1080, 50_000))
        );
        assert_eq!(
            choose(Match::Auto, &pi_tv(), desktop, film(50.0)),
            Some(m(1920, 1080, 50_000))
        );
    }

    #[test]
    fn auto_keeps_the_desktop_size_when_it_has_the_rate() {
        let desktop = uhd_tv()[0];
        assert_eq!(
            choose(Match::Auto, &uhd_tv(), desktop, film(25.0)),
            Some(m(3840, 2160, 50_000))
        );
        assert_eq!(
            choose(Match::Auto, &uhd_tv(), desktop, film(24.0)),
            Some(m(3840, 2160, 24_000))
        );
        assert_eq!(
            choose(Match::Auto, &uhd_tv(), desktop, film(24_000.0 / 1001.0)),
            Some(m(3840, 2160, 23_976))
        );
        assert_eq!(
            choose(Match::Auto, &uhd_tv(), desktop, film(30_000.0 / 1001.0)),
            Some(m(3840, 2160, 59_940))
        );
    }

    #[test]
    fn content_the_desktop_already_fits_changes_nothing() {
        let desktop = uhd_tv()[0];
        assert_eq!(choose(Match::Auto, &uhd_tv(), desktop, film(30.0)), None);
        assert_eq!(choose(Match::Auto, &uhd_tv(), desktop, film(60.0)), None);
    }

    #[test]
    fn off_never_changes_the_mode() {
        assert_eq!(choose(Match::Off, &pi_tv(), pi_tv()[0], film(25.0)), None);
    }

    #[test]
    fn a_tv_with_only_sixty_stays_where_it_is() {
        let only = vec![m(1920, 1080, 60_000), m(1280, 720, 60_000)];
        assert_eq!(choose(Match::Always, &only, only[0], film(25.0)), None);
        assert_eq!(choose(Match::Auto, &only, only[0], film(24.0)), None);
    }

    #[test]
    fn auto_does_not_drop_below_the_picture_height_but_always_does() {
        let modes = vec![m(1920, 1080, 60_000), m(1280, 720, 50_000)];
        assert_eq!(choose(Match::Auto, &modes, modes[0], film(25.0)), None);
        assert_eq!(
            choose(Match::Always, &modes, modes[0], film(25.0)),
            Some(m(1280, 720, 50_000))
        );
        let sd = Content {
            fps: 25.0,
            height: 576,
        };
        assert_eq!(
            choose(Match::Auto, &modes, modes[0], sd),
            Some(m(1280, 720, 50_000))
        );
    }

    #[test]
    fn film_at_1080_prefers_the_refresh_nearest_the_desktop() {
        let modes = vec![
            m(1920, 1080, 60_000),
            m(1920, 1080, 72_000),
            m(1920, 1080, 48_000),
            m(1920, 1080, 24_000),
        ];
        assert_eq!(
            choose(Match::Auto, &modes, modes[0], film(24.0)),
            Some(m(1920, 1080, 72_000))
        );
    }

    #[test]
    fn the_wish_follows_the_session() {
        let c = film(25.0);
        assert_eq!(want(false, false, None), Want::Desktop);
        assert_eq!(want(false, true, Some(c)), Want::Desktop);
        assert_eq!(want(true, false, Some(c)), Want::Keep);
        assert_eq!(want(true, true, None), Want::Keep);
        assert_eq!(want(true, true, Some(c)), Want::Content(c));
        assert_eq!(want(true, true, Some(film(0.0))), Want::Keep);
    }

    #[test]
    fn the_target_keeps_restores_or_matches() {
        let desktop = pi_tv()[0];
        let modes = pi_tv();
        assert_eq!(target(Match::Auto, Want::Keep, &modes, desktop), None);
        assert_eq!(
            target(Match::Auto, Want::Desktop, &modes, desktop),
            Some(desktop)
        );
        assert_eq!(
            target(Match::Auto, Want::Content(film(25.0)), &modes, desktop),
            Some(m(1920, 1080, 50_000))
        );
        assert_eq!(
            target(Match::Off, Want::Content(film(25.0)), &modes, desktop),
            Some(desktop)
        );
    }

    #[test]
    fn the_match_setting_round_trips_its_index() {
        for (i, m) in Match::ALL.iter().enumerate() {
            assert_eq!(m.index(), i);
            assert_eq!(Match::from_index(i), *m);
        }
        assert_eq!(Match::default(), Match::Auto);
    }
}
