mod paint;
mod phone;
mod rows;

use paint::{kinds_heading, pick_badge, pick_heading, pick_text};
pub use phone::Cell;

use std::sync::mpsc::{Receiver, Sender, channel};

use glass_bench_core::focus::{Focus, Key, Nav};
use glass_bench_core::geom::Rect;
use glass_bench_core::motion::{Spring, Tween, curve, spring_cfg, time};
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use tv_core::registry::Registry;
use tv_core::sources::editor::{
    Editor, Effect, Event, Mode, Outcome, Reply, Stage, TestState, run_effect,
};
use tv_core::sources::{Book, ConfigSpec};

use crate::app::Env;
use crate::osk;
use crate::stage::Stage as Canvas;
use crate::ui::{self, ink, txt};
use glass_bench_core::router::Hits;

use crate::flow_list::{FlowRow, ROW_PITCH};
use crate::page_head;
use crate::theme::Hue;

struct ListRow {
    title: String,
    value: String,
    detail: String,
    error: bool,
    icon: Option<&'static str>,
}

pub struct SourceFlow {
    pub editor: Editor,
    tx: Sender<(u64, Reply)>,
    rx: Receiver<(u64, Reply)>,
    ui: SourceUi,
    search: Option<tv_providers::lan::Search>,
}

pub struct SourceUi {
    appear: Tween,
    sel: Spring,
    keys: ui::FocusAnim,
    last_stage: Option<std::mem::Discriminant<Stage>>,
    last_key_focus: Option<(usize, usize)>,
    t: f32,
    hits: Hits,
    flow: crate::flow_list::FlowList,
    phone: Option<Box<phone::Phone>>,
    busy: crate::busy::Busy,
    head: crate::page_head::PageHead,
    pick_shift: f32,
    visible: usize,
    pub heading: &'static str,
}

pub fn specs_of(registry: &Registry) -> Vec<ConfigSpec> {
    let mut v: Vec<ConfigSpec> = registry.listed_types().into_iter().cloned().collect();
    v.extend(registry.types().into_iter().filter(|s| !s.listed).cloned());
    v
}

pub fn connectors_of(
    registry: &Registry,
) -> Vec<(
    &'static str,
    std::sync::Arc<dyn tv_core::sources::Connector>,
)> {
    registry
        .types()
        .into_iter()
        .filter_map(|s| registry.connector(s.kind).map(|c| (s.kind, c)))
        .collect()
}

impl SourceUi {
    pub fn new() -> SourceUi {
        let mut appear = Tween::new(0.0);
        appear.retarget(1.0, time::SCREEN, curve::SCREEN);
        SourceUi {
            appear,
            sel: Spring::new(0.0, spring_cfg::FOCUS_SCALE),
            keys: ui::FocusAnim::new(),
            last_stage: None,
            last_key_focus: None,
            t: 0.0,
            hits: crate::ui::hits(),
            flow: crate::flow_list::FlowList::new(),
            phone: None,
            busy: crate::busy::Busy::new(),
            head: crate::page_head::PageHead::new(),
            pick_shift: 0.0,
            visible: 6,
            heading: "Sources",
        }
    }

    pub fn hits(&self) -> &Hits {
        &self.hits
    }
}

impl Default for SourceUi {
    fn default() -> Self {
        SourceUi::new()
    }
}

impl SourceFlow {
    pub fn new(editor: Editor) -> SourceFlow {
        let (tx, rx) = channel();
        SourceFlow {
            editor,
            tx,
            rx,
            ui: SourceUi::new(),
            search: None,
        }
    }

    pub fn add(registry: &Registry, book: Book) -> SourceFlow {
        let mut flow = SourceFlow::new(Editor::add(
            specs_of(registry),
            connectors_of(registry),
            book,
        ));
        let fx = flow.editor.detect();
        flow.run(fx);
        flow
    }

    pub fn edit(
        registry: &Registry,
        book: Book,
        entry: &tv_core::registry::ProviderEntry,
    ) -> Option<SourceFlow> {
        let mut flow = Editor::edit(specs_of(registry), connectors_of(registry), book, entry)
            .map(SourceFlow::new)?;
        let fx = flow.editor.start_libraries();
        flow.run(fx);
        Some(flow)
    }

    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.editor.reload)
    }

    pub fn hits(&self) -> &Hits {
        &self.ui.hits
    }

    pub fn finished(&self) -> Option<Outcome> {
        self.editor.outcome.clone()
    }

    pub fn in_text_entry(&self) -> bool {
        self.editor.keyboard().is_some()
    }

    pub fn field(&self) -> Option<&glass_bench_core::text_field::TextField> {
        self.editor.keyboard().map(|k| &k.field)
    }

    pub fn start_test(&mut self) {
        let fx = self.editor.start_test();
        self.run(fx);
    }

    pub fn handle(&mut self, event: Event) {
        let fx = self.editor.handle(event);
        self.run(fx);
    }

    pub fn press(&mut self, key: Key) {
        self.ui.hits.follow_focus();
        if let Some(kb) = self.editor.keyboard()
            && let Some(cell) = self.ui.entry_key(key, kb)
        {
            if let Some((row, col)) = cell {
                self.handle(Event::FocusCell(row, col));
                self.handle(Event::Key(Key::Select));
            }
            return;
        }
        self.ui.light_for(key);
        self.handle(Event::Key(key));
    }

    pub fn back(&mut self) {
        self.ui.hits.follow_focus();
        self.handle(Event::Back);
    }

    pub fn nav(&mut self, n: Nav) {
        self.ui.hits.follow_focus();
        self.ui.light();
        self.handle(Event::Nav(n));
    }

    pub fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        self.ui.hits.hold_scroll();
        self.ui.pointed(&self.editor, row, via);
        if self.editor.keyboard().is_some() {
            if self.ui.phone_screen().is_none() {
                self.handle(Event::FocusCell(row, col));
            }
        } else {
            self.handle(Event::Highlight(row));
        }
        true
    }

    fn run(&mut self, effects: Vec<Effect>) {
        if effects
            .iter()
            .any(|e| matches!(e.task, tv_core::sources::editor::Task::Detect))
        {
            self.search = Some(tv_providers::lan::begin_search());
        }
        for e in effects {
            let tx = self.tx.clone();
            let connectors = self.editor.connectors();
            let token = match e.task {
                tv_core::sources::editor::Task::Detect => self.search.as_ref().map(|s| s.token()),
                _ => None,
            };
            std::thread::spawn(move || {
                let reply = match token {
                    Some(t) => t.enter(|| run_effect(&connectors, &e)),
                    None => run_effect(&connectors, &e),
                };
                let _ = tx.send((e.id, reply));
                crate::wake::notify();
            });
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        let replies: Vec<(u64, Reply)> = self.rx.try_iter().collect();
        for (id, reply) in replies {
            self.handle(Event::Reply { id, reply });
        }
        self.handle(Event::Tick(dt));
        self.ui.step(&self.editor, dt, env);
    }

    pub fn ui(&self) -> &SourceUi {
        &self.ui
    }

    pub fn ui_mut(&mut self) -> &mut SourceUi {
        &mut self.ui
    }

    pub fn paint(&mut self, st: &mut Canvas, p: &mut Painter, env: &Env) {
        self.editor.set_pick_columns(pick_columns(env));
        self.ui.paint(&self.editor, st, p, env);
    }
}

pub const CARD_W: f32 = 400.0;
pub const ADDRESS_TITLE: &str = "Add by address";
pub const CARD_H: f32 = 176.0;
pub const CARD_GAP: f32 = 24.0;

pub fn pick_columns(env: &Env) -> usize {
    if crate::phone_page::screen(env).is_some() {
        return 1;
    }
    let w = env.layout.col_w().min(1700.0);
    (((w + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).clamp(1, 4)
}

fn plain(title: &str) -> ListRow {
    ListRow {
        title: title.into(),
        value: String::new(),
        detail: String::new(),
        error: false,
        icon: None,
    }
}

pub use crate::glyphs::{icon_badge, icon_color};
