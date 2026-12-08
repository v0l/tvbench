pub const HIDE_AFTER_SECS: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorPolicy {
    pub kiosk: bool,
    pub pointer_present: bool,
    pub idle_secs: f32,
    pub overlay_visible: bool,
}

impl CursorPolicy {
    pub fn visible(&self) -> bool {
        if self.kiosk || !self.pointer_present {
            return false;
        }
        self.overlay_visible || self.idle_secs < HIDE_AFTER_SECS
    }
}

pub trait CursorSink {
    fn set_visible(&mut self, visible: bool);
    fn set_transparent(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorEvent {
    Entered,
    Left,
    FocusGained,
    Resized,
    FullscreenChanged,
    Moved,
}

pub struct CursorDriver {
    kiosk: bool,
    shown: bool,
    armed: bool,
}

impl CursorDriver {
    pub fn new(kiosk: bool) -> CursorDriver {
        CursorDriver {
            kiosk,
            shown: !kiosk,
            armed: true,
        }
    }

    pub fn init(&mut self, sink: &mut dyn CursorSink) {
        if self.kiosk {
            hide(sink);
        } else {
            sink.set_visible(true);
        }
    }

    pub fn event(&mut self, event: CursorEvent, sink: &mut dyn CursorSink) {
        if !self.kiosk {
            return;
        }
        let reapply = match event {
            CursorEvent::Entered
            | CursorEvent::FocusGained
            | CursorEvent::Resized
            | CursorEvent::FullscreenChanged => true,
            CursorEvent::Left => {
                self.armed = true;
                false
            }
            CursorEvent::Moved => std::mem::take(&mut self.armed),
        };
        if reapply {
            hide(sink);
        }
    }

    pub fn update(&mut self, want_visible: bool, sink: &mut dyn CursorSink) {
        if self.kiosk || want_visible == self.shown {
            return;
        }
        sink.set_visible(want_visible);
        self.shown = want_visible;
    }
}

fn hide(sink: &mut dyn CursorSink) {
    sink.set_transparent();
    sink.set_visible(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(kiosk: bool, present: bool, idle: f32, overlay: bool) -> bool {
        CursorPolicy {
            kiosk,
            pointer_present: present,
            idle_secs: idle,
            overlay_visible: overlay,
        }
        .visible()
    }

    #[test]
    fn policy_table() {
        let rows = [
            (false, true, 0.0, false, true),
            (false, true, 2.9, false, true),
            (false, true, 3.0, false, false),
            (false, true, 60.0, false, false),
            (false, true, 60.0, true, true),
            (false, false, 0.0, false, false),
            (false, false, 0.0, true, false),
            (true, true, 0.0, false, false),
            (true, true, 0.0, true, false),
            (true, false, 0.0, true, false),
        ];
        for (kiosk, present, idle, overlay, want) in rows {
            assert_eq!(
                policy(kiosk, present, idle, overlay),
                want,
                "kiosk={kiosk} present={present} idle={idle} overlay={overlay}"
            );
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
    }

    impl CursorSink for Fake {
        fn set_visible(&mut self, visible: bool) {
            self.calls
                .push(if visible { "visible" } else { "invisible" });
        }
        fn set_transparent(&mut self) {
            self.calls.push("transparent");
        }
    }

    const HIDDEN: [&str; 2] = ["transparent", "invisible"];

    #[test]
    fn kiosk_init_requests_transparent_cursor() {
        let mut d = CursorDriver::new(true);
        let mut f = Fake::default();
        d.init(&mut f);
        assert_eq!(f.calls, HIDDEN);
    }

    #[test]
    fn kiosk_reapplies_on_each_event() {
        for ev in [
            CursorEvent::Entered,
            CursorEvent::FocusGained,
            CursorEvent::Resized,
            CursorEvent::FullscreenChanged,
        ] {
            let mut d = CursorDriver::new(true);
            let mut f = Fake::default();
            d.event(ev, &mut f);
            assert_eq!(f.calls, HIDDEN, "{ev:?}");
        }
    }

    #[test]
    fn kiosk_reapplies_on_first_motion_only_until_left() {
        let mut d = CursorDriver::new(true);
        let mut f = Fake::default();
        d.event(CursorEvent::Moved, &mut f);
        d.event(CursorEvent::Moved, &mut f);
        assert_eq!(f.calls, HIDDEN);
        d.event(CursorEvent::Left, &mut f);
        d.event(CursorEvent::Moved, &mut f);
        assert_eq!(f.calls.len(), 4);
    }

    #[test]
    fn kiosk_never_shows_cursor() {
        let mut d = CursorDriver::new(true);
        let mut f = Fake::default();
        d.update(true, &mut f);
        assert!(f.calls.is_empty());
    }

    #[test]
    fn desktop_cursor_visible_while_pointer_moves() {
        let mut d = CursorDriver::new(false);
        let mut f = Fake::default();
        d.init(&mut f);
        d.event(CursorEvent::Moved, &mut f);
        d.update(true, &mut f);
        assert_eq!(f.calls, ["visible"]);
        d.update(false, &mut f);
        d.update(true, &mut f);
        assert_eq!(f.calls, ["visible", "invisible", "visible"]);
    }
}
