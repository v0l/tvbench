mod paint;

use glass_bench_core::focus::{Key, Nav};
use glass_bench_core::geom::Rect;
use glass_bench_core::motion::{Spring, Tween, curve, spring_cfg, time};
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use tv_core::setup::Runner;
use tv_core::setup::machine::{Event, Screen, Setup};

use crate::app::Env;
use crate::layout::Layout;
use crate::osk;
use crate::stage::Stage;
use crate::ui::{self, FocusAnim, txt};
use crate::view_sources::SourceUi;
use glass_bench_core::router::Hits;

const VISIBLE_ROWS: usize = 7;
use crate::flow_list::{FlowRow, ROW_PITCH};
const PANEL_REL_X: f32 = 904.0;
const PANEL_W: f32 = 824.0;
const DONE_HOLD: f32 = 1.8;
const LINK_POLL_SECS: f32 = 1.0;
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
    keys: FocusAnim,
    last_key_focus: Option<(usize, usize)>,
    last_kind: std::mem::Discriminant<Screen>,
    last_selected: usize,
    t: f32,
    link_clock: f32,
    last_step: std::time::Instant,
    done_age: f32,
    traced_code: Option<String>,
    geo: Geo,
    hits: Hits,
    flow: crate::flow_list::FlowList,
    busy: crate::busy::Busy,
    head: crate::page_head::PageHead,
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
                        n => tv_core::count::counted_as(n, "source is", "sources are"),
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
            keys: FocusAnim::new(),
            last_key_focus: None,
            last_selected: 0,
            t: 0.0,
            link_clock: 0.0,
            last_step: std::time::Instant::now(),
            done_age: 0.0,
            traced_code: None,
            geo: Geo::new(&Layout::design()),
            hits: crate::ui::hits(),
            flow: crate::flow_list::FlowList::new(),
            busy: crate::busy::Busy::new(),
            head: crate::page_head::PageHead::new(),
            source_ui: {
                let mut u = SourceUi::new();
                u.heading = "";
                u
            },
        }
    }

    pub fn source_ui(&self) -> Option<&SourceUi> {
        matches!(self.setup.screen, Screen::Sources).then_some(&self.source_ui)
    }

    pub fn source_ui_mut(&mut self) -> Option<&mut SourceUi> {
        matches!(self.setup.screen, Screen::Sources).then_some(&mut self.source_ui)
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

    pub fn field(&self) -> Option<&glass_bench_core::text_field::TextField> {
        self.setup.keyboard().map(|k| &k.field)
    }

    pub fn handle(&mut self, event: Event) {
        self.feed(event);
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
        if let Some(kb) = self.setup.keyboard()
            && matches!(self.setup.screen, Screen::Sources)
            && let Some(cell) = self.source_ui.entry_key(key, kb)
        {
            if let Some((row, col)) = cell {
                self.feed(Event::FocusCell(row, col));
                self.feed(Event::Key(Key::Select));
            }
            return;
        }
        self.source_ui.light_for(key);
        self.feed(Event::Key(key));
    }

    pub fn nav(&mut self, n: Nav) {
        self.hits().follow_focus();
        self.source_ui.light();
        self.feed(Event::Nav(n));
    }

    pub fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) {
        self.hits().hold_scroll();
        self.source_ui.touched(via);
        let event = match self.setup.keyboard() {
            Some(_)
                if matches!(self.setup.screen, Screen::Sources)
                    && self.source_ui.entry_focus(row, via) =>
            {
                return;
            }
            Some(_) => Event::FocusCell(row, col),
            None => Event::Highlight(row),
        };
        self.feed(event);
    }

    pub fn back(&mut self) {
        self.hits().follow_focus();
        self.feed(Event::Back);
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
            let cols = crate::view_sources::pick_columns(env);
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
            self.hits
                .row_scroller()
                .restore(glass_bench_core::scroll::ScrollSnapshot { offset: 0.0 });
            self.last_selected = 0;
            self.keys = FocusAnim::new();
            self.last_key_focus = None;
        }
        if let Some(kb) = self.setup.keyboard() {
            let f = kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys
                    .moved_to(glass_bench_core::focus::Focus { row: f.0, col: f.1 });
                self.keys.sync(kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        } else {
            self.last_key_focus = None;
        }
        let selected = self.setup.selected();
        self.sel.set_target(selected as f32);
        let rows = describe(&self.setup).rows.len() as f32;
        let spec =
            tv_core::scroll::ScrollSpec::new(rows, VISIBLE_ROWS as f32, crate::ui::scroll_anchor());
        let first = tv_core::scroll::scroll_target(&spec, selected as f32, 1.0).round();
        self.hits
            .follow_rows(first, rows as usize, VISIBLE_ROWS, env.settings.reduced);
        if env.settings.reduced {
            let s = self.sel.target;
            self.sel.snap(s);
        } else {
            self.sel.step(dt);
        }
        self.hits.step_rows(dt);
        self.flow.step(dt);
        self.busy.step(dt);
        self.keys.step(dt, env.settings.reduced);
    }
}
