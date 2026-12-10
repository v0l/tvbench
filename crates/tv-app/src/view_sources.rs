use std::sync::mpsc::{Receiver, Sender, channel};

use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::focus::{Focus, Key, Nav};
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Spring, Tween, curve, spring_cfg, time};
use tv_core::registry::Registry;
use tv_core::setup::keyboard::{ACTION_W, KEY_GAP, KEY_W};
use tv_core::sources::editor::{
    Editor, Effect, Event, Mode, Outcome, Reply, Stage, TestState, run_effect,
};
use tv_core::sources::{Book, ConfigSpec};

use crate::app::Env;
use crate::osk;
use crate::pointer::Hits;
use crate::stage::Stage as Canvas;
use crate::ui::{self, INK, paper, txt};

const ROW_PITCH: f32 = 104.0;
const ROW_H: f32 = 92.0;
const KEY_H: f32 = 80.0;
const ERROR: u32 = 0xff9a8a;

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
    scroll: Spring,
    keys: ui::FocusAnim,
    last_stage: Option<std::mem::Discriminant<Stage>>,
    last_key_focus: Option<(usize, usize)>,
    t: f32,
    hits: Hits,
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
            scroll: Spring::new(0.0, spring_cfg::CARD_LIFT),
            keys: ui::FocusAnim::new(),
            last_stage: None,
            last_key_focus: None,
            t: 0.0,
            hits: Hits::default(),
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

    pub fn field(&self) -> Option<&tv_core::text_field::TextField> {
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
        self.handle(Event::Key(key));
    }

    pub fn nav(&mut self, n: Nav) {
        self.handle(Event::Nav(n));
    }

    pub fn focus_at(&mut self, row: usize, col: usize) -> bool {
        if self.editor.keyboard().is_some() {
            self.handle(Event::FocusCell(row, col));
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

    pub fn paint(&mut self, st: &mut Canvas, p: &mut Painter, env: &Env) {
        self.editor.set_pick_columns(pick_columns(&env.layout));
        self.ui.paint(&self.editor, st, p, env);
    }
}

pub const CARD_W: f32 = 400.0;
pub const CARD_H: f32 = 176.0;
pub const CARD_GAP: f32 = 24.0;

pub fn pick_columns(lay: &crate::layout::Layout) -> usize {
    let w = lay.col_w().min(1700.0);
    (((w + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).clamp(1, 4)
}

impl SourceUi {
    pub fn step(&mut self, ed: &Editor, dt: f32, env: &Env) {
        if self.last_stage.is_none() {
            self.last_stage = Some(std::mem::discriminant(&ed.stage));
        }
        self.t += dt;
        self.appear.step(dt);
        let kind = std::mem::discriminant(&ed.stage);
        if self.last_stage != Some(kind) {
            self.last_stage = Some(kind);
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
            let s = ed.selected() as f32;
            self.sel.snap(s);
            self.scroll.snap(0.0);
            self.keys = ui::FocusAnim::new();
            self.last_key_focus = None;
        }
        if let Some(kb) = ed.keyboard() {
            let f = kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys.moved_to(Focus { row: f.0, col: f.1 });
                self.keys.sync(kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        }
        let selected = ed.selected();
        self.sel.set_target(selected as f32);
        let visible = self.visible.max(1);
        let spec = tv_core::scroll::ScrollSpec::new(
            self.rows(ed).len() as f32,
            visible as f32,
            env.layout.anchor,
        );
        let first = tv_core::scroll::scroll_target(&spec, selected as f32, 1.0).round();
        self.scroll.set_target(first);
        if env.settings.reduced {
            let (s, c) = (self.sel.target, self.scroll.target);
            self.sel.snap(s);
            self.scroll.snap(c);
        } else {
            self.sel.step(dt);
            self.scroll.step(dt);
        }
        self.keys.step(dt, env.settings.reduced);
    }

    fn title(&self, ed: &Editor) -> (String, String) {
        let spec_title = ed.spec.as_ref().map(|s| s.title).unwrap_or("source");
        match &ed.stage {
            Stage::Pick { .. } => (
                "Add a source".into(),
                "Pick the kind of source to add".into(),
            ),
            Stage::Form { .. } => {
                let name = ed.values.get("name").cloned().unwrap_or_default();
                let sub = ed
                    .spec
                    .as_ref()
                    .map(|s| s.description.to_string())
                    .unwrap_or_default();
                match ed.mode {
                    Mode::Add => (format!("Add {spec_title}"), sub),
                    Mode::Edit => (
                        format!("Edit {}", if name.is_empty() { spec_title } else { &name }),
                        sub,
                    ),
                }
            }
            Stage::Keyboard { key, .. } => {
                let label = match *key {
                    "username" => "User name".to_string(),
                    "password" => "Password".to_string(),
                    "address" => "Add by address".to_string(),
                    k => ed
                        .spec
                        .as_ref()
                        .and_then(|s| s.get(k))
                        .map(|f| f.label.to_string())
                        .unwrap_or_default(),
                };
                let help = ed
                    .spec
                    .as_ref()
                    .and_then(|s| s.get(key))
                    .map(|f| f.help.to_string())
                    .unwrap_or_default();
                (label, help)
            }
            Stage::Folder { path, .. } => ("Choose a folder".into(), path.clone()),
            Stage::Found { .. } => (
                ed.spec
                    .as_ref()
                    .and_then(|s| s.discovery.as_ref())
                    .map(|d| d.label.to_string())
                    .unwrap_or_else(|| "Found".into()),
                "Pick one to fill in the address".into(),
            ),
            Stage::Working { what } => (what.clone(), "This can take a few seconds".into()),
            Stage::QuickConnect { .. } => (
                "Quick Connect".into(),
                "On a device that is already signed in, open Quick Connect and enter this code"
                    .into(),
            ),
            Stage::Done => ("Saved".into(), String::new()),
        }
    }

    fn rows(&self, ed: &Editor) -> Vec<ListRow> {
        match &ed.stage {
            Stage::Pick { .. } => ed
                .types()
                .iter()
                .map(|t| ListRow {
                    title: t.title.into(),
                    value: String::new(),
                    detail: t.description.into(),
                    error: false,
                    icon: Some(t.icon),
                })
                .collect(),
            Stage::Form { .. } => ed
                .rows()
                .into_iter()
                .map(|r| ListRow {
                    title: r.label,
                    value: r.value,
                    error: r.error.is_some(),
                    detail: r.error.unwrap_or(r.help),
                    icon: None,
                })
                .collect(),
            Stage::Found { list, .. } => {
                let mut v: Vec<ListRow> = list
                    .iter()
                    .map(|f| ListRow {
                        title: f.label.clone(),
                        value: String::new(),
                        detail: f.detail.clone(),
                        error: false,
                        icon: ed.spec.as_ref().map(|s| s.icon),
                    })
                    .collect();
                v.push(plain("Back to the form"));
                v
            }
            Stage::Folder {
                path,
                entries,
                notice,
                ..
            } => {
                let mut v = vec![
                    ListRow {
                        detail: notice.clone().unwrap_or_else(|| path.clone()),
                        error: notice.is_some(),
                        ..plain("Use this folder")
                    },
                    plain("Up one level"),
                    plain("Cancel"),
                ];
                v.extend(entries.iter().map(|e| plain(e)));
                v
            }
            Stage::QuickConnect { .. } => vec![plain("Cancel")],
            _ => Vec::new(),
        }
    }

    fn status_lines(&self, ed: &Editor) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        if !matches!(ed.stage, Stage::Form { .. }) {
            return out;
        }
        if let Some(n) = &ed.notice {
            for line in n.lines().take(4) {
                out.push((line.to_string(), false));
            }
        }
        match &ed.test {
            TestState::Idle => {}
            TestState::Running => out.push(("Testing the connection".into(), false)),
            TestState::Passed(r) => {
                for l in r.lines.iter().take(4) {
                    out.push((l.clone(), false));
                }
            }
            TestState::Failed(e) => out.push((format!("Test failed: {e}"), true)),
        }
        out.truncate(4);
        out
    }

    pub fn paint(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        p.gradient(lay.full, 0.0, INK, Color::hex(0x161f33), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x3b4f8a).alpha(0.26),
            Color::hex(0x3b4f8a).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 820.0, -300.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x2f7a5f).alpha(0.18),
            Color::hex(0x2f7a5f).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        if !self.heading.is_empty() {
            p.text(
                lay.col_x(),
                58.0,
                self.heading,
                TextStyle::new(38.0, 700, txt(0.7)),
            );
            ui::clock(p, &st.wall, &lay);
        }
        if ed.keyboard().is_some() {
            self.paint_keyboard(ed, st, p, env);
        } else if ed.is_picking() {
            self.paint_pick(ed, st, p, env);
        } else {
            self.paint_list(ed, st, p, env);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    fn paint_pick(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1700.0);
        self.paint_heading(ed, p, x, w, dy);
        let cols = ed.pick_columns();
        let items = ed.pick_items();
        let detected = ed.detected().len();
        let selected = ed.selected();
        let top = 262.0 + dy;
        let bottom = lay.h - 60.0;
        let label_h = 56.0;
        let row_h = CARD_H + CARD_GAP;
        let det_rows = detected.div_ceil(cols);
        let type_rows = (items.len() - detected).div_ceil(cols);
        let summary = if ed.is_detecting() {
            Vec::new()
        } else {
            ed.search_summary()
        };
        let sum_h = summary.len() as f32 * 34.0 + if summary.is_empty() { 0.0 } else { 12.0 };
        let det_block = if detected > 0 {
            label_h + sum_h + det_rows as f32 * row_h
        } else if ed.is_detecting() || !summary.is_empty() {
            label_h + sum_h
        } else {
            0.0
        };
        let place = |i: usize| -> Rect {
            if i < detected {
                Rect::new(
                    x + (i % cols) as f32 * (CARD_W + CARD_GAP),
                    top + label_h + sum_h + (i / cols) as f32 * row_h,
                    CARD_W,
                    CARD_H,
                )
            } else {
                let k = i - detected;
                Rect::new(
                    x + (k % cols) as f32 * (CARD_W + CARD_GAP),
                    top + det_block + label_h + (k / cols) as f32 * row_h,
                    CARD_W,
                    CARD_H,
                )
            }
        };
        let total_bottom = top + det_block + label_h + type_rows as f32 * row_h;
        let sel_rect = place(selected.min(items.len().saturating_sub(1)));
        let shift = if sel_rect.bottom() > bottom {
            (sel_rect.bottom() - bottom).min((total_bottom - bottom).max(0.0))
        } else {
            0.0
        };
        let view = Rect::new(0.0, top - 8.0, lay.w, bottom - top + 8.0);
        p.push_clip(view);
        if detected > 0 || ed.is_detecting() || !summary.is_empty() {
            let ly = top - shift;
            let label = if ed.is_detecting() {
                ed.search_status()
            } else if detected > 0 {
                "Found on your network".to_string()
            } else {
                "Nothing usable found on your network".to_string()
            };
            p.text(
                x,
                ly,
                &label,
                TextStyle::new(30.0, 700, txt(0.8))
                    .width(w - 120.0)
                    .lines(1),
            );
            for (i, line) in summary.iter().enumerate() {
                p.text(
                    x,
                    ly + label_h - 6.0 + i as f32 * 34.0,
                    line,
                    TextStyle::new(24.0, 400, txt(0.62)).width(w).lines(1),
                );
            }
            if ed.is_detecting() {
                let bar = Rect::new(x + w - 100.0, ly + 14.0, 100.0, 8.0);
                p.fill(bar, 4.0, paper(0.12));
                let sweep = if env.settings.reduced {
                    0.4
                } else {
                    (self.t * 0.8).rem_euclid(1.0)
                };
                p.push_clip(bar);
                p.fill(
                    Rect::new(bar.x - 40.0 + (bar.w + 40.0) * sweep, bar.y, 40.0, bar.h),
                    4.0,
                    paper(0.85),
                );
                p.pop_clip();
            }
        }
        let ty = top + det_block - shift;
        p.text(
            x,
            ty,
            if detected > 0 || ed.is_detecting() || !summary.is_empty() {
                "Or pick a kind of source"
            } else {
                "Pick a kind of source"
            },
            TextStyle::new(30.0, 700, txt(0.8)).width(w).lines(1),
        );
        for (i, item) in items.iter().enumerate() {
            let mut r = place(i);
            r.y -= shift;
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            self.hits.item(r, Some(view), i, 0);
            let focused = i == selected;
            self.paint_card(ed, st, p, r, *item, focused, env.settings.reduced);
        }
        p.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_card(
        &self,
        ed: &Editor,
        st: &mut Canvas,
        p: &mut Painter,
        r: Rect,
        item: tv_core::sources::editor::PickItem,
        focused: bool,
        reduced: bool,
    ) {
        use tv_core::sources::editor::PickItem;
        let (icon, title, sub, note) = match item {
            PickItem::Detected(i) => {
                let d = &ed.detected()[i];
                (
                    Some(d.icon),
                    d.found.label.clone(),
                    d.found.detail.clone(),
                    d.kind_title.to_string(),
                )
            }
            PickItem::Type(i) => {
                let t = &ed.types()[i];
                (
                    Some(t.icon),
                    t.title.to_string(),
                    String::new(),
                    t.description.to_string(),
                )
            }
            PickItem::Skip => (
                None,
                "Skip for now".to_string(),
                String::new(),
                "Go to Home and add a source later in Settings".to_string(),
            ),
        };
        let detected = matches!(item, PickItem::Detected(_));
        if focused {
            if !reduced {
                p.glow(r, 36.0, 40.0, paper(0.22));
            }
            p.fill(r, 36.0, paper(0.96));
            if ui::high_contrast() {
                p.ring(r.inflate(5.0), 40.0, 5.0, Color::WHITE);
            }
        } else {
            ui::glass(p, r, 36.0, 0.25);
        }
        let main = if focused { INK } else { txt(0.95) };
        let dim = if focused { INK.alpha(0.7) } else { txt(0.62) };
        let badge = Rect::new(r.x + 24.0, r.y + 22.0, 72.0, 72.0);
        match icon {
            Some(k) => {
                let device = match item {
                    PickItem::Detected(i) => ed.detected()[i].found.values.get("icon_url"),
                    _ => None,
                };
                let ready = device.and_then(|u| st.icon_for(u));
                match ready {
                    Some(r) => {
                        let uv = crate::ui::cover_uv(r.size, 1.0, (0.5, 0.5));
                        p.image(r.tex, badge, badge.h * 0.28, uv, Color::WHITE.alpha(r.fade));
                    }
                    None => crate::glyphs::icon_badge(p, badge, k),
                }
            }
            None => crate::glyphs::skip_glyph(p, badge, main),
        }
        let tx = badge.right() + 20.0;
        let tw = r.right() - tx - 24.0;
        p.text(
            tx,
            r.y + 22.0,
            &title,
            TextStyle::new(32.0, 700, main).width(tw).lines(1),
        );
        if !sub.is_empty() {
            p.text(
                tx,
                r.y + 62.0,
                &sub,
                TextStyle::new(24.0, 400, dim).width(tw).lines(1),
            );
        }
        if detected {
            let pill = Rect::new(
                r.right() - 24.0 - 150.0,
                r.y + r.h - 24.0 - 48.0,
                150.0,
                48.0,
            );
            p.fill(pill, 24.0, if focused { INK } else { paper(0.16) });
            p.text(
                pill.x,
                pill.y + (48.0 - 26.0 * 1.25) * 0.5,
                "Connect",
                TextStyle::new(26.0, 700, if focused { paper(0.96) } else { txt(0.95) })
                    .width(pill.w)
                    .align(TextAlign::Center)
                    .lines(1),
            );
            p.text(
                r.x + 24.0,
                r.y + r.h - 24.0 - 34.0,
                &note,
                TextStyle::new(24.0, 400, dim)
                    .width(r.w - 48.0 - 170.0)
                    .lines(1),
            );
        } else {
            p.text(
                r.x + 24.0,
                r.y + 106.0,
                &note,
                TextStyle::new(24.0, 400, dim).width(r.w - 48.0).lines(2),
            );
        }
    }

    fn paint_heading(&self, ed: &Editor, p: &mut Painter, x: f32, w: f32, dy: f32) {
        let (title, sub) = self.title(ed);
        p.text(
            x,
            130.0 + dy,
            &title,
            TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
        );
        p.text(
            x,
            198.0 + dy,
            &sub,
            TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
        );
    }

    fn paint_list(&mut self, ed: &Editor, _st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        self.paint_heading(ed, p, x, w, dy);
        let mut top = 262.0 + dy;
        let status = self.status_lines(ed);
        if !status.is_empty() {
            let h = 28.0 + status.len() as f32 * 40.0;
            let panel = Rect::new(x, top, w, h);
            ui::glass(p, panel, 32.0, 0.3);
            for (i, (line, bad)) in status.iter().enumerate() {
                let c = if *bad { Color::hex(ERROR) } else { txt(0.9) };
                p.text(
                    x + 40.0,
                    top + 16.0 + i as f32 * 40.0,
                    line,
                    TextStyle::new(28.0, 500, c).width(w - 80.0).lines(1),
                );
            }
            top += h + 16.0;
        }
        let rows = self.rows(ed);
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let shown = rows.len().min(self.visible);
        if let Stage::QuickConnect { code, .. } = &ed.stage {
            self.paint_code(p, x, top, w, code.as_deref());
            top += 200.0;
        }
        if let Stage::Working { .. } = &ed.stage {
            self.paint_working(p, x, top, w, env.settings.reduced);
            return;
        }
        let panel = Rect::new(x, top, w, shown as f32 * ROW_PITCH + 12.0);
        ui::glass(p, panel, 40.0, 0.25);
        p.push_clip(panel);
        let scroll = self.scroll.value;
        let sel = self.sel.value;
        let row_y = |i: f32| panel.y + 12.0 + (i - scroll) * ROW_PITCH;
        let pill = Rect::new(panel.x + 12.0, row_y(sel), panel.w - 24.0, ROW_H);
        if !env.settings.reduced {
            p.glow(pill, 36.0, 40.0, paper(0.22));
        }
        p.fill(pill, 36.0, paper(0.96));
        if ui::high_contrast() {
            p.ring(pill.inflate(5.0), 40.0, 5.0, Color::WHITE);
        }
        for (i, row) in rows.iter().enumerate() {
            let y = row_y(i as f32);
            if y < panel.y - ROW_PITCH || y > panel.bottom() {
                continue;
            }
            self.hits.item(
                Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H),
                Some(panel),
                i,
                0,
            );
            let f = (1.0 - (i as f32 - sel).abs()).clamp(0.0, 1.0);
            let color = txt(0.92).mix(INK, f);
            let sub = if row.error {
                Color::hex(ERROR).mix(Color::hex(0xb02a1a), f)
            } else {
                txt(0.6).mix(INK.alpha(0.7), f)
            };
            let mut tx = panel.x + 48.0;
            if let Some(icon) = row.icon {
                icon_badge(p, Rect::new(tx - 12.0, y + 14.0, 64.0, 64.0), icon);
                tx += 80.0;
            }
            let value_w = if row.value.is_empty() { 0.0 } else { 320.0 };
            let text_w = (panel.right() - tx - 48.0 - value_w - 24.0).max(160.0);
            let two = !row.detail.is_empty();
            let ty = if two {
                y + 10.0
            } else {
                y + (ROW_H - 34.0 * 1.25) * 0.5
            };
            p.text(
                tx,
                ty,
                &row.title,
                TextStyle::new(34.0, 700, color).width(text_w).lines(1),
            );
            if two {
                p.text(
                    tx,
                    y + 54.0,
                    &row.detail,
                    TextStyle::new(24.0, 400, sub).width(text_w).lines(1),
                );
            }
            if !row.value.is_empty() {
                p.text(
                    panel.right() - 48.0 - value_w,
                    y + (ROW_H - 30.0 * 1.25) * 0.5,
                    &row.value,
                    TextStyle::new(30.0, 700, color)
                        .width(value_w)
                        .align(TextAlign::Right)
                        .lines(1),
                );
            }
        }
        p.pop_clip();
        if rows.len() > self.visible {
            let track = Rect::new(panel.right() - 14.0, panel.y + 24.0, 5.0, panel.h - 48.0);
            p.fill(track, 2.5, paper(0.12));
            let frac = self.visible as f32 / rows.len() as f32;
            let pos = scroll / (rows.len() - self.visible).max(1) as f32;
            let knob_h = track.h * frac;
            p.fill(
                Rect::new(
                    track.x,
                    track.y + (track.h - knob_h) * pos.clamp(0.0, 1.0),
                    5.0,
                    knob_h,
                ),
                2.5,
                paper(0.6),
            );
        }
    }

    fn paint_code(&self, p: &mut Painter, x: f32, top: f32, w: f32, code: Option<&str>) {
        let panel = Rect::new(x, top, w, 170.0);
        ui::glass(p, panel, 40.0, 0.3);
        p.text(
            x,
            top + 28.0,
            code.unwrap_or("Asking the server"),
            TextStyle::new(96.0, 700, txt(1.0))
                .width(w)
                .align(TextAlign::Center)
                .lines(1),
        );
    }

    fn paint_working(&self, p: &mut Painter, x: f32, top: f32, w: f32, reduced: bool) {
        let panel = Rect::new(x, top, w, 160.0);
        ui::glass(p, panel, 40.0, 0.25);
        let n = 3;
        for i in 0..n {
            let phase = if reduced {
                0.6
            } else {
                0.5 + 0.5 * (self.t * 4.0 - i as f32 * 0.9).sin()
            };
            p.fill(
                Rect::new(
                    panel.x + panel.w * 0.5 - 60.0 + i as f32 * 50.0,
                    panel.y + 64.0,
                    28.0,
                    28.0,
                ),
                14.0,
                paper(0.25 + 0.7 * phase),
            );
        }
    }

    fn paint_keyboard(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let Some(kb) = ed.keyboard() else {
            return;
        };
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let notice = match &ed.stage {
            Stage::Keyboard { notice, .. } => notice.clone(),
            _ => None,
        };
        let (title, sub) = self.title(ed);
        p.text(
            x,
            110.0 + dy,
            &title,
            TextStyle::new(52.0, 700, txt(1.0))
                .width(lay.col_w().min(1080.0))
                .lines(1),
        );
        let (line, color) = match &notice {
            Some(n) => (n.clone(), Color::hex(ERROR)),
            None => (sub, txt(0.7)),
        };
        p.text(
            x,
            178.0 + dy,
            &line,
            TextStyle::new(26.0, 400, color).width(lay.col_w()).lines(1),
        );
        let field = Rect::new(x, 232.0 + dy, 1068.0f32.min(lay.col_w()), 104.0);
        ui::glass(p, field, 52.0, 0.28);
        let geom = crate::text_widget::paint(
            st,
            p,
            field,
            &kb.field,
            &crate::text_widget::FieldLook {
                size: 44.0,
                pad: 44.0,
                focused: true,
                time: self.t,
                reduced: env.settings.reduced,
                placeholder: "Start typing",
            },
        );
        self.hits.set_field(geom);
        let keys_y = 372.0 + dy;
        let cols = tv_core::setup::keyboard::COLS;
        let letter_rows = if osk::system_keyboard() {
            0
        } else {
            tv_core::setup::keyboard::ROWS.len()
        };
        for r in 0..letter_rows {
            for c in 0..cols {
                let Some(cell) = kb.cell(r, c) else { continue };
                let rect = Rect::new(
                    x + c as f32 * (KEY_W + KEY_GAP),
                    keys_y + r as f32 * (KEY_H + KEY_GAP),
                    KEY_W,
                    KEY_H,
                );
                self.hits.item(rect, None, r, c);
                osk::paint_key(p, rect, &kb.label(cell), self.keys.amt(r, c), 36.0, false);
            }
        }
        let ar = tv_core::setup::keyboard::ACTION_ROW;
        let mut kx = x;
        let y = keys_y + ar as f32 * (KEY_H + KEY_GAP) + 8.0;
        for (c, w) in ACTION_W.iter().enumerate() {
            let Some(cell) = kb.cell(ar, c) else { continue };
            let rect = Rect::new(kx, y, *w, KEY_H);
            self.hits.item(rect, None, ar, c);
            let primary = matches!(cell, tv_core::setup::Cell::Done);
            let lit = matches!(cell, tv_core::setup::Cell::Shift) && kb.shift;
            osk::paint_key(
                p,
                rect,
                &kb.label(cell),
                self.keys.amt(ar, c).max(if lit { 0.5 } else { 0.0 }),
                30.0,
                primary,
            );
            kx += w + KEY_GAP;
        }
    }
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
