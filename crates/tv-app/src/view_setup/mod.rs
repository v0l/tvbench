mod paint;

use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Spring, Tween, curve, spring_cfg, time};
use tv_core::setup::keyboard::{ACTION_W, KEY_GAP, KEY_W};
use tv_core::setup::machine::{Event, Screen, Setup};
use tv_core::setup::{Keyboard, Runner};
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::app::Env;
use crate::layout::Layout;
use crate::osk;
use crate::pointer::Hits;
use crate::stage::Stage;
use crate::ui::{self, FocusAnim, INK, paper, txt};
use crate::view_sources::SourceUi;

const VISIBLE_ROWS: usize = 7;
const ROW_PITCH: f32 = 104.0;
const ROW_H: f32 = 92.0;
const PANEL_REL_X: f32 = 904.0;
const PANEL_W: f32 = 824.0;
const DONE_HOLD: f32 = 1.8;
const LINK_POLL_SECS: f32 = 1.0;
const KEY_H: f32 = 80.0;
const KEYS_REL_Y: f32 = 410.0;

#[derive(Clone, Copy)]
struct Geo {
    x: f32,
    dy: f32,
    col_w: f32,
    stacked: bool,
}

impl Geo {
    fn new(lay: &Layout) -> Geo {
        Geo {
            x: lay.col_x(),
            dy: lay.vshift(),
            col_w: lay.col_w(),
            stacked: lay.col_w() < 1728.0,
        }
    }

    fn panel_x(&self, stacked_x: f32) -> f32 {
        if self.stacked {
            stacked_x
        } else {
            self.x + PANEL_REL_X
        }
    }

    fn panel_w(&self) -> f32 {
        if self.stacked { self.col_w } else { PANEL_W }
    }

    fn keys_y(&self) -> f32 {
        KEYS_REL_Y + self.dy
    }
}

struct Row {
    title: String,
    detail: Option<String>,
    signal: Option<u8>,
}

impl Row {
    fn plain(title: &str) -> Row {
        Row {
            title: title.into(),
            detail: None,
            signal: None,
        }
    }
}

struct Copy {
    title: String,
    sub: String,
    rows: Vec<Row>,
    waiting: bool,
}

pub struct SetupView {
    pub setup: Setup,
    runner: Runner,
    appear: Tween,
    sel: Spring,
    scroll: glass_bench_core::scroll::Scroller,    keys: FocusAnim,
    last_kind: std::mem::Discriminant<Screen>,
    last_selected: usize,
    t: f32,
    link_clock: f32,
    last_step: std::time::Instant,
    done_age: f32,
    traced_code: Option<String>,
    geo: Geo,
    hits: Hits,
    source_ui: SourceUi,
}

fn step_of(screen: &Screen) -> usize {
    match screen {
        Screen::Starting => 0,
        #[cfg(feature = "os")]
        Screen::WifiScanning
        | Screen::WifiList { .. }
        | Screen::WifiPassword { .. }
        | Screen::WifiConnecting { .. }
        | Screen::WifiFailed { .. } => 0,
        Screen::NoNetwork { .. } => 0,
        Screen::Sources | Screen::AddAnother { .. } => 1,
        Screen::Done { .. } => 2,
    }
}

fn describe(setup: &Setup) -> Copy {
    let mut rows = Vec::new();
    let mut waiting = false;
    let (title, sub) = match &setup.screen {
        Screen::Starting => {
            waiting = true;
            (
                "Checking your network".to_string(),
                "Looking for a network cable. If there is none, the box will look for wifi."
                    .to_string(),
            )
        }
        #[cfg(feature = "os")]
        Screen::WifiScanning => {
            waiting = true;
            (
                "Looking for wifi".to_string(),
                "No network cable found, so the box is scanning for wifi networks. Or plug in a network cable.".to_string(),
            )
        }
        #[cfg(feature = "os")]
        Screen::WifiList { networks, .. } => {
            for n in networks {
                rows.push(Row {
                    title: n.ssid.clone(),
                    detail: Some(
                        if n.secured {
                            "Password needed"
                        } else {
                            "Open network"
                        }
                        .into(),
                    ),
                    signal: Some(n.signal),
                });
            }
            rows.push(Row::plain("Scan again"));
            (
                "Choose your wifi".to_string(),
                if networks.is_empty() {
                    "No networks were found. Move the box closer to your router and scan again. Or plug in a network cable."
                        .to_string()
                } else {
                    "No network cable found. Pick your home network to get online. Or plug in a network cable.".to_string()
                },
            )
        }
        #[cfg(feature = "os")]
        Screen::WifiPassword { network, .. } => (
            format!("Password for {}", network.ssid),
            "Type the wifi password. It stays on this box.".to_string(),
        ),
        #[cfg(feature = "os")]
        Screen::WifiConnecting { ssid } => {
            waiting = true;
            (
                format!("Joining {ssid}"),
                "This takes a few seconds.".to_string(),
            )
        }
        #[cfg(feature = "os")]
        Screen::WifiFailed { ssid, reason, .. } => {
            rows.push(Row::plain("Try again"));
            rows.push(Row::plain("Choose another network"));
            (format!("Could not join {ssid}"), reason.clone())
        }
        Screen::NoNetwork { .. } => {
            rows.push(Row::plain("Retry"));
            rows.push(Row::plain("Add a source anyway"));
            (
                "No network".to_string(),
                "Connect the TV to your network in the TV's own settings, then press Retry."
                    .to_string(),
            )
        }
        Screen::Sources => (String::new(), String::new()),
        Screen::AddAnother { .. } => {
            rows.push(Row::plain("Add another source"));
            rows.push(Row::plain("Finish setup"));
            (
                "Source added".to_string(),
                format!(
                    "{} saved. Add another one, or finish and open Home.",
                    match setup.added() {
                        1 => "One source is".to_string(),
                        n => format!("{n} sources are"),
                    }
                ),
            )
        }
        Screen::Done { added } => (
            "You are all set".to_string(),
            if *added == 0 {
                "Opening Home. Add a source any time in Settings.".to_string()
            } else {
                "Opening Home.".to_string()
            },
        ),
    };
    Copy {
        title,
        sub,
        rows,
        waiting,
    }
}

impl SetupView {
    pub fn new(runner: Runner, factory: tv_core::setup::machine::EditorFactory) -> SetupView {
        let mut setup = Setup::new(factory);
        let effects = setup.handle(Event::Boot {
            has_ethernet: runner.has_ethernet(),
        });
        runner.run(effects);
        log::info!("setup: started at step {:?}", setup.screen);
        let mut appear = Tween::new(0.0);
        appear.retarget(1.0, time::SCREEN, curve::SCREEN);
        SetupView {
            last_kind: std::mem::discriminant(&setup.screen),
            setup,
            runner,
            appear,
            sel: Spring::new(0.0, spring_cfg::FOCUS_SCALE),
            scroll: crate::ui::scroller(),
            keys: FocusAnim::new(),
            last_selected: 0,
            t: 0.0,
            link_clock: 0.0,
            last_step: std::time::Instant::now(),
            done_age: 0.0,
            traced_code: None,
            geo: Geo::new(&Layout::design()),
            hits: Hits::default(),
            source_ui: {
                let mut u = SourceUi::new();
                u.heading = "";
                u
            },
        }
    }

    pub fn in_text_entry(&self) -> bool {
        self.setup.keyboard().is_some()
    }

    pub fn hits(&self) -> &Hits {
        if matches!(self.setup.screen, Screen::Sources) {
            self.source_ui.hits()
        } else {
            &self.hits
        }
    }

    pub fn field(&self) -> Option<&tv_core::text_field::TextField> {
        self.setup.keyboard().map(|k| &k.field)
    }

    pub fn handle(&mut self, event: Event) {
        self.feed(event);
    }

    pub fn sync_keys(&mut self) {
        if let Some(kb) = self.setup.keyboard() {
            self.keys.moved_to(tv_core::focus::Focus {
                row: kb.focus().0,
                col: kb.focus().1,
            });
            self.keys.sync(kb.grid(), false);
        }
    }

    pub fn is_complete(&self, reduced: bool) -> bool {
        self.setup.finished && self.done_age >= if reduced { 0.6 } else { DONE_HOLD }
    }

    fn feed(&mut self, event: Event) {
        let effects = self.setup.handle(event);
        self.runner.run(effects);
    }

    pub fn press(&mut self, key: Key) {
        self.hits().follow_focus();
        let before = self.setup.keyboard().map(Keyboard::focus);
        self.feed(Event::Key(key));
        if let (Some(before), Some(kb)) = (before, self.setup.keyboard())
            && before != kb.focus()
        {
            self.keys.moved_to(tv_core::focus::Focus {
                row: kb.focus().0,
                col: kb.focus().1,
            });
            self.keys.sync(kb.grid(), false);
        }
    }

    pub fn type_char(&mut self, c: char) {
        self.feed(Event::Text(c));
    }

    pub fn backspace(&mut self) {
        self.feed(Event::Backspace);
    }

    fn waits_for_link(&self) -> bool {
        match self.setup.screen {
            Screen::NoNetwork { .. } => true,
            #[cfg(feature = "os")]
            Screen::Starting | Screen::WifiScanning | Screen::WifiList { .. } => true,
            _ => false,
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        let wall = self.last_step.elapsed().as_secs_f32();
        self.last_step = std::time::Instant::now();
        let dt_clock = dt.max(wall);
        self.link_clock += dt_clock;
        if self.link_clock >= LINK_POLL_SECS {
            self.link_clock = 0.0;
            if self.waits_for_link() {
                self.runner.check_link();
            }
        }
        for ev in self.runner.poll() {
            self.feed(ev);
        }
        self.feed(Event::Tick(dt_clock));
        self.t += dt;
        if std::env::var("TVBENCH_TRACE").is_ok()
            && let Some(tv_core::sources::editor::Stage::QuickConnect { code: Some(c), .. }) =
                self.setup.editor().map(|e| &e.stage)
            && self.traced_code.as_deref() != Some(c.as_str())
        {
            log::info!("quick connect code shown");
            log::debug!("quick connect code {c}");
            self.traced_code = Some(c.clone());
        }
        self.appear.step(dt);
        if matches!(self.setup.screen, Screen::Sources) {
            let cols = crate::view_sources::pick_columns(&env.layout);
            if let Some(ed) = self.setup.editor_mut() {
                ed.set_pick_columns(cols);
            }
            if let Some(ed) = self.setup.editor() {
                self.source_ui.step(ed, dt, env);
            }
        }
        if self.setup.finished {
            self.done_age += dt;
        }
        let kind = std::mem::discriminant(&self.setup.screen);
        if kind != self.last_kind {
            self.last_kind = kind;
            self.appear.snap(0.0);
            self.appear.retarget(
                1.0,
                if env.settings.reduced {
                    0.0
                } else {
                    time::SCREEN
                },
                curve::SCREEN,
            );
            self.sel.snap(0.0);
            self.scroll
                .restore(glass_bench_core::scroll::ScrollSnapshot { offset: 0.0 });
            self.last_selected = 0;
            self.keys = FocusAnim::new();
            if let Some(kb) = self.setup.keyboard() {
                self.keys.sync(kb.grid(), true);
            }
        }
        let selected = self.setup.selected();
        self.sel.set_target(selected as f32);
        let rows = describe(&self.setup).rows.len() as f32;
        let spec = tv_core::scroll::ScrollSpec::new(rows, VISIBLE_ROWS as f32, env.layout.anchor);
        let first = tv_core::scroll::scroll_target(&spec, selected as f32, 1.0).round();
        self.scroll.set_reduced(env.settings.reduced);
        self.scroll.set_extent(rows, VISIBLE_ROWS as f32);
        self.scroll.scroll_to(first);
        if env.settings.reduced {
            let s = self.sel.target;
            self.sel.snap(s);
        } else {
            self.sel.step(dt);
        }
        self.scroll.step(dt);
        self.keys.step(dt, env.settings.reduced);
    }
}
