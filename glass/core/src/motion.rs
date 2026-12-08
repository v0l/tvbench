use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ease {
    Linear,
    OutQuad,
    OutCubic,
    InOutCubic,
    OutExpo,
    OutQuint,
}

impl Ease {
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Ease::Linear => t,
            Ease::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::OutExpo => {
                if t <= 0.0 {
                    0.0
                } else {
                    1.0 - 2f32.powf(-10.0 * t)
                }
            }
            Ease::OutQuint => 1.0 - (1.0 - t).powi(5),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub reduced: bool,
}

pub mod curve {
    use super::Ease;

    pub const FOCUS_MOVE: Ease = Ease::OutCubic;
    pub const CROSSFADE: Ease = Ease::InOutCubic;
    pub const SCREEN: Ease = Ease::OutExpo;
    pub const SCROLL: Ease = Ease::OutQuint;
    pub const FADE_IN: Ease = Ease::OutQuad;
}

pub mod time {
    pub const FOCUS_MOVE: f32 = 0.22;
    pub const CROSSFADE: f32 = 0.55;
    pub const SCREEN: f32 = 0.45;
    pub const SCROLL: f32 = 0.30;
    pub const FADE_IN: f32 = 0.25;
    pub const STAGGER_STEP: f32 = 0.035;
    pub const STAGGER_CAP: f32 = 0.25;
    pub const SHINE: f32 = 0.9;
}

pub mod spring_cfg {
    use super::SpringConfig;

    pub const FOCUS_SCALE: SpringConfig = SpringConfig {
        stiffness: 380.0,
        damping: 26.0,
    };
    pub const CARD_LIFT: SpringConfig = SpringConfig {
        stiffness: 300.0,
        damping: 30.0,
    };
}

#[derive(Clone, Copy, Debug)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringConfig {
    pub fn damping_ratio(&self) -> f32 {
        self.damping / (2.0 * self.stiffness.sqrt())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    cfg: SpringConfig,
}

const REST_EPS: f32 = 0.0005;
const SUBSTEP: f32 = 1.0 / 240.0;

impl Spring {
    pub fn new(value: f32, cfg: SpringConfig) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            cfg,
        }
    }

    pub fn set_target(&mut self, t: f32) {
        self.target = t;
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    pub fn step(&mut self, dt: f32) {
        if self.is_settled() {
            return;
        }
        let mut left = dt.max(0.0);
        while left > 0.0 {
            let h = left.min(SUBSTEP);
            left -= h;
            let a =
                -self.cfg.stiffness * (self.value - self.target) - self.cfg.damping * self.velocity;
            self.velocity += a * h;
            self.value += self.velocity * h;
        }
        if (self.value - self.target).abs() < REST_EPS && self.velocity.abs() < REST_EPS * 4.0 {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
    ease: Ease,
    value: f32,
}

impl Tween {
    pub fn new(v: f32) -> Self {
        Self {
            from: v,
            to: v,
            elapsed: 0.0,
            duration: 0.0,
            ease: Ease::Linear,
            value: v,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn is_done(&self) -> bool {
        self.elapsed >= self.duration
    }

    pub fn retarget(&mut self, to: f32, duration: f32, ease: Ease) {
        self.from = self.value;
        self.to = to;
        self.elapsed = 0.0;
        self.duration = duration;
        self.ease = ease;
        if duration <= 0.0 {
            self.value = to;
        }
    }

    pub fn snap(&mut self, v: f32) {
        *self = Tween::new(v);
    }

    pub fn step(&mut self, dt: f32) {
        if self.is_done() {
            self.value = self.to;
            return;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= self.duration {
            self.value = self.to;
        } else {
            let k = self.ease.at(self.elapsed / self.duration);
            self.value = self.from + (self.to - self.from) * k;
        }
    }
}

pub fn stagger_delay(index: usize) -> f32 {
    (index as f32 * time::STAGGER_STEP).min(time::STAGGER_CAP)
}

pub fn staggered_progress(elapsed: f32, index: usize, duration: f32, ease: Ease) -> f32 {
    let t = (elapsed - stagger_delay(index)) / duration;
    ease.at(t)
}

#[derive(Clone, Copy, Debug)]
pub struct Crossfade {
    pub from: Option<u64>,
    pub to: Option<u64>,
    progress: Tween,
}

impl Default for Crossfade {
    fn default() -> Self {
        Self::new()
    }
}

impl Crossfade {
    pub fn new() -> Self {
        let mut p = Tween::new(1.0);
        p.snap(1.0);
        Self {
            from: None,
            to: None,
            progress: p,
        }
    }

    pub fn show(&mut self, key: u64, reduced: bool) {
        if self.to == Some(key) {
            return;
        }
        let mix = self.progress.value();
        if self.to.is_some() && mix < 1.0 && self.from.is_some() {
            self.from = self.to;
            self.progress.snap(1.0 - mix);
        } else {
            self.from = self.to;
            self.progress.snap(0.0);
        }
        self.to = Some(key);
        let d = if reduced { 0.0 } else { time::CROSSFADE };
        let start = self.progress.value();
        self.progress
            .retarget(1.0, d * (1.0 - start).max(0.2), curve::CROSSFADE);
        if reduced {
            self.progress.snap(1.0);
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.progress.step(dt);
        if self.progress.value() >= 1.0 {
            self.from = None;
        }
    }

    pub fn mix(&self) -> f32 {
        self.progress.value()
    }
}

pub fn slow_drift(t: f32, period: f32, amplitude: f32) -> (f32, f32) {
    let a = t / period * 2.0 * PI;
    (a.sin() * amplitude, (a * 0.7).cos() * amplitude * 0.6)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Ease; 6] = [
        Ease::Linear,
        Ease::OutQuad,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::OutExpo,
        Ease::OutQuint,
    ];

    #[test]
    fn every_ease_starts_at_zero_and_ends_exactly_at_one() {
        for e in ALL {
            assert_eq!(e.at(0.0), 0.0, "{e:?}");
            assert_eq!(e.at(1.0), 1.0, "{e:?}");
            assert_eq!(e.at(5.0), 1.0, "{e:?}");
            assert_eq!(e.at(-1.0), 0.0, "{e:?}");
        }
    }

    #[test]
    fn every_ease_is_monotonic() {
        for e in ALL {
            let mut prev = -1.0;
            for i in 0..=1000 {
                let v = e.at(i as f32 / 1000.0);
                assert!(v >= prev, "{e:?} decreased at {i}");
                prev = v;
            }
        }
    }

    #[test]
    fn known_values() {
        assert!((Ease::OutCubic.at(0.5) - 0.875).abs() < 1e-6);
        assert!((Ease::InOutCubic.at(0.5) - 0.5).abs() < 1e-6);
        assert!((Ease::OutQuad.at(0.5) - 0.75).abs() < 1e-6);
        assert!(Ease::OutExpo.at(0.5) > 0.96);
    }

    #[test]
    fn focus_curve_is_front_loaded() {
        assert!(curve::FOCUS_MOVE.at(0.25) > 0.5);
    }

    #[test]
    fn spring_settles_exactly_on_target() {
        let mut s = Spring::new(1.0, spring_cfg::FOCUS_SCALE);
        s.set_target(1.12);
        let mut t = 0.0;
        while !s.is_settled() && t < 5.0 {
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        assert!(s.is_settled(), "did not settle in 5 s");
        assert_eq!(s.value, 1.12);
        assert!(t < 1.5);
    }

    #[test]
    fn focus_spring_is_underdamped_with_small_overshoot() {
        let cfg = spring_cfg::FOCUS_SCALE;
        let z = cfg.damping_ratio();
        assert!(z > 0.6 && z < 1.0, "ratio {z}");
        let mut s = Spring::new(1.0, cfg);
        s.set_target(1.1);
        let mut peak: f32 = 0.0;
        for _ in 0..240 {
            s.step(1.0 / 120.0);
            peak = peak.max(s.value);
        }
        assert!(peak > 1.1 && peak < 1.1 + 0.1 * 0.15, "peak {peak}");
    }

    #[test]
    fn spring_is_frame_rate_independent() {
        let run = |dt: f32| {
            let mut s = Spring::new(0.0, spring_cfg::FOCUS_SCALE);
            s.set_target(1.0);
            let mut t = 0.0;
            while t < 0.2 {
                s.step(dt);
                t += dt;
            }
            s.value
        };
        let a = run(1.0 / 30.0);
        let b = run(1.0 / 144.0);
        assert!((a - b).abs() < 0.02, "{a} vs {b}");
    }

    #[test]
    fn spring_retarget_keeps_value_and_velocity() {
        let mut s = Spring::new(0.0, spring_cfg::FOCUS_SCALE);
        s.set_target(1.0);
        for _ in 0..6 {
            s.step(1.0 / 60.0);
        }
        let (v, vel) = (s.value, s.velocity);
        s.set_target(0.0);
        assert_eq!(s.value, v);
        assert_eq!(s.velocity, vel);
        s.step(1.0 / 240.0);
        let moved = (s.value - v).abs();
        assert!(moved <= vel.abs() / 240.0 * 1.5 + 1e-4, "jumped {moved}");
    }

    #[test]
    fn tween_retarget_has_no_jump() {
        let mut t = Tween::new(0.0);
        t.retarget(100.0, 0.3, Ease::OutCubic);
        for _ in 0..9 {
            t.step(0.01);
        }
        let before = t.value();
        t.retarget(0.0, 0.3, Ease::OutCubic);
        assert_eq!(t.value(), before);
        t.step(0.001);
        assert!((t.value() - before).abs() < 2.0);
    }

    #[test]
    fn tween_ends_exactly_and_monotonic() {
        let mut t = Tween::new(10.0);
        t.retarget(50.0, 0.5, curve::SCROLL);
        let mut prev = 10.0;
        for _ in 0..100 {
            t.step(1.0 / 120.0);
            assert!(t.value() >= prev);
            prev = t.value();
        }
        assert_eq!(t.value(), 50.0);
        assert!(t.is_done());
    }

    #[test]
    fn zero_duration_snaps() {
        let mut t = Tween::new(0.0);
        t.retarget(9.0, 0.0, Ease::Linear);
        assert_eq!(t.value(), 9.0);
    }

    #[test]
    fn stagger_is_capped_and_ordered() {
        assert_eq!(stagger_delay(0), 0.0);
        assert!(stagger_delay(3) > stagger_delay(2));
        assert_eq!(stagger_delay(1000), time::STAGGER_CAP);
        assert_eq!(staggered_progress(0.0, 4, 0.3, Ease::OutCubic), 0.0);
        assert_eq!(staggered_progress(5.0, 4, 0.3, Ease::OutCubic), 1.0);
    }

    #[test]
    fn crossfade_runs_to_one_and_clears_source() {
        let mut c = Crossfade::new();
        c.show(1, false);
        c.show(2, false);
        assert_eq!(c.to, Some(2));
        let mut prev = c.mix();
        for _ in 0..120 {
            c.step(1.0 / 120.0);
            assert!(c.mix() >= prev - 1e-6);
            prev = c.mix();
        }
        assert_eq!(c.mix(), 1.0);
        assert_eq!(c.from, None);
    }

    #[test]
    fn crossfade_interrupted_midway_does_not_jump() {
        let mut c = Crossfade::new();
        c.show(1, false);
        for _ in 0..200 {
            c.step(1.0 / 120.0);
        }
        c.show(2, false);
        for _ in 0..24 {
            c.step(1.0 / 120.0);
        }
        let mid = c.mix();
        assert!(mid > 0.0 && mid < 1.0);
        c.show(3, false);
        assert_eq!(c.to, Some(3));
        assert_eq!(c.from, Some(2));
        assert!((c.mix() - (1.0 - mid)).abs() < 0.3);
    }

    #[test]
    fn reduced_motion_crossfade_is_instant() {
        let mut c = Crossfade::new();
        c.show(1, true);
        assert_eq!(c.mix(), 1.0);
    }

    #[test]
    fn drift_is_bounded() {
        for i in 0..1000 {
            let (x, y) = slow_drift(i as f32, 40.0, 10.0);
            assert!(x.abs() <= 10.0 && y.abs() <= 6.0);
        }
    }
}
