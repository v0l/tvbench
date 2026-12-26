use glass_bench_widgets::{Align, Role, Space, Tree};
use tv_core::media::MediaItem;

use super::model::{Model, item};
use super::*;
use crate::app::Env;
use crate::data::RowState;
use crate::view_home::HomeView;

fn label(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Title)
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

fn soft(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Hint)
        .dim()
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

pub(super) fn button(
    t: &mut Tree,
    cell: Cell,
    text: &str,
    w: f32,
    h: f32,
    on: bool,
    focus: Option<Cell>,
) {
    let b = t
        .button(cell.id(), text)
        .size(w, h)
        .flex(0.0)
        .selected(on)
        .passive();
    if focus == Some(cell) {
        b.effects(focused_style());
    } else if matches!(cell, Cell::SeeAll | Cell::LibraryAll) {
        b.surface_none();
    }
}

fn heading(t: &mut Tree, title: &str, link: Option<(Cell, &str)>, w: f32, focus: Option<Cell>) {
    t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
    let link_w = if link.is_some() { LINK_W } else { 0.0 };
    label(t, title, 19.0, w - link_w);
    if let Some((cell, text)) = link {
        button(t, cell, text, LINK_W, TOUCH, false, focus);
    }
    t.end();
}

fn space(t: &mut Tree, h: f32) {
    t.spacer().h(h).flex(0.0);
}

fn art(t: &mut Tree, cell: Cell, w: f32, h: f32) {
    t.custom(cell.id(), w, h).flex(0.0);
}

fn posters(t: &mut Tree, view: &HomeView, m: &Model, list: &[(usize, usize)], w: f32) {
    let cw = (w - CELL_GAP * (m.cols as f32 - 1.0)) / m.cols as f32;
    for line in list.chunks(m.cols) {
        t.row().w(w).gap(Space::None).align(Align::Start);
        for (n, &at) in line.iter().enumerate() {
            let Some(it) = item(&view.rows, at) else {
                continue;
            };
            if n > 0 {
                t.spacer().w(CELL_GAP).flex(0.0);
            }
            t.col().w(cw).gap(Space::None).flex(0.0);
            art(t, Cell::Item(at.0, at.1), cw, cw * POSTER_ASPECT);
            space(t, POSTER_GAP);
            label(t, &it.title, 12.0, cw);
            let year = it.year.map(|y| y.to_string()).unwrap_or_default();
            soft(t, &year, 11.0, cw);
            t.end();
        }
        t.end();
        space(t, CELL_GAP);
    }
}

fn resume(t: &mut Tree, it: &MediaItem, w: f32, focus: Option<Cell>) {
    let inner = w - PAD * 2.0;
    t.stack().w(w).h(RESUME_H).flex(0.0);
    art(t, Cell::Details, w, RESUME_H);
    t.col()
        .w(w)
        .h(RESUME_H)
        .gap(Space::None)
        .align(Align::Start);
    space(t, 44.0);
    t.spacer();
    let inset = |t: &mut Tree| {
        t.row().w(w).gap(Space::None).align(Align::Center);
        t.spacer().w(PAD).flex(0.0);
    };
    inset(t);
    label(t, &it.title, 24.0, inner);
    t.end();
    let left = it
        .runtime_secs
        .zip(it.resume_secs)
        .map(|(all, at)| crate::live::left_text(i64::from(all.saturating_sub(at))))
        .unwrap_or_else(|| {
            it.next_up
                .clone()
                .map(|n| format!("Next {n}"))
                .unwrap_or_default()
        });
    let meta = [it.meta_line(), left]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ");
    inset(t);
    soft(t, &meta, 12.0, inner);
    t.end();
    space(t, 6.0);
    inset(t);
    t.progress(it.progress().unwrap_or(0.0)).w(inner).h(5.0);
    t.end();
    space(t, 10.0);
    inset(t);
    button(t, Cell::Resume, "Resume", 124.0, TOUCH, true, focus);
    t.end();
    space(t, 12.0);
    t.end();
    t.end();
}

pub(super) fn messages(view: &HomeView, env: &Env) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let tv_core::network::NetworkStatus::Down(why) = env.network {
        out.push((
            "No network.".to_string(),
            format!("{}. Waiting for it.", why.detail()),
        ));
    }
    if let Some(text) = env.metadata_view.chip() {
        out.push((text.to_string(), String::new()));
    }
    if view.loading {
        out.push(("Loading".to_string(), String::new()));
    } else if view.empty && out.is_empty() {
        if view.problems.is_empty() {
            out.push((
                "No sources yet.".to_string(),
                "Open Settings to add a source.".to_string(),
            ));
        } else {
            out.push((
                "Sources could not be reached.".to_string(),
                view.problems.join(". "),
            ));
        }
    }
    for row in &view.rows {
        if let RowState::Failed(e) = &row.state {
            out.push((
                format!("{} could not load", row.merged.title),
                e.to_string(),
            ));
        }
    }
    out
}

fn chips(t: &mut Tree, w: f32, filter: Filter, focus: Option<Cell>) {
    let fit = ((w - CHIP_GAP * 3.0) / CHIP_W.iter().sum::<f32>()).min(1.0);
    for (n, f) in Filter::ALL.into_iter().enumerate() {
        if n > 0 {
            t.spacer().w(CHIP_GAP).flex(0.0);
        }
        let cw = CHIP_W[n] * fit;
        button(t, Cell::Filter(f), f.label(), cw, TOUCH, f == filter, focus);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(
    t: &mut Tree,
    view: &HomeView,
    m: &Model,
    notes: &[(String, String)],
    filter: Filter,
    all_resume: bool,
    w: f32,
    focus: Option<Cell>,
) {
    t.col()
        .id(PAGE)
        .w(w)
        .gap(Space::None)
        .align(Align::Start)
        .align_self(Align::Start, Align::Start);
    space(t, 8.0);
    let wide = w >= ONE_ROW_W;
    t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
    let chips_w = CHIP_W.iter().sum::<f32>() + CHIP_GAP * 3.0;
    let lead = SETTINGS_W + TOUCH + CHIP_GAP;
    if wide {
        label(t, "tvbench", 17.0, TITLE_W);
        chips(t, chips_w, filter, focus);
        t.spacer().w(w - TITLE_W - chips_w - lead).flex(0.0);
    } else {
        label(t, "tvbench", 17.0, w - lead);
    }
    button(t, Cell::Search, "", TOUCH, TOUCH, false, focus);
    t.spacer().w(CHIP_GAP).flex(0.0);
    button(
        t,
        Cell::Settings,
        "Settings",
        SETTINGS_W,
        TOUCH,
        false,
        focus,
    );
    t.end();
    if !wide {
        space(t, 10.0);
        t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
        chips(t, w, filter, focus);
        t.end();
    }
    space(t, if wide { 8.0 } else { 14.0 });
    for (title, hint) in notes {
        label(t, title, 17.0, w);
        if !hint.is_empty() {
            t.label(hint)
                .role(Role::Hint)
                .text_size(13.0)
                .w(w)
                .wrap_lines(3);
        }
        space(t, 12.0);
    }
    if let Some(it) = m.resume.and_then(|at| item(&view.rows, at)) {
        let more = m.cells.iter().any(|r| r.first() == Some(&Cell::SeeAll));
        let text = if all_resume { "Less" } else { "See all" };
        let link = more.then_some((Cell::SeeAll, text));
        heading(t, "Pick up where you left", link, w, focus);
        space(t, 4.0);
        resume(t, it, w, focus);
        space(t, 14.0);
        posters(t, view, m, &m.more_resume, w);
    }
    if !view.empty {
        heading(
            t,
            "Recently added",
            Some((Cell::LibraryAll, "All")),
            w,
            focus,
        );
        space(t, 4.0);
        if m.grid.is_empty() {
            soft(t, "Nothing new here yet.", 13.0, w);
        }
        posters(t, view, m, &m.grid, w);
    }
    if !view.apps.is_empty() {
        heading(t, "Apps", None, w, focus);
        let cw = (w - CELL_GAP * (m.cols as f32 - 1.0)) / m.cols as f32;
        for (line, apps) in view.apps.chunks(m.cols).enumerate() {
            t.row().w(w).gap(Space::None);
            for (n, a) in apps.iter().enumerate() {
                if n > 0 {
                    t.spacer().w(CELL_GAP).flex(0.0);
                }
                button(
                    t,
                    Cell::App(line * m.cols + n),
                    &a.name,
                    cw,
                    TOUCH,
                    false,
                    focus,
                );
            }
            t.end();
            if apps.iter().any(|a| !a.launchable()) {
                space(t, POSTER_GAP);
                t.row().w(w).gap(Space::None);
                for (n, a) in apps.iter().enumerate() {
                    if n > 0 {
                        t.spacer().w(CELL_GAP).flex(0.0);
                    }
                    let why = (!a.launchable()).then(|| crate::app_tile::chip_text(a));
                    soft(t, why.as_deref().unwrap_or_default(), 11.0, cw);
                }
                t.end();
            }
            space(t, CELL_GAP);
        }
    }
    space(t, PAD * 2.0);
    t.end();
}
