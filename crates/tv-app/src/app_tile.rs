use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use tv_core::apps::{AppEntry, Verdict};
use tv_core::media::fnv;

use crate::art;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;
use glass_bench_ui::CardLook;

pub fn chip_text(app: &AppEntry) -> String {
    if app.needs_widevine {
        "Needs Widevine".to_string()
    } else if app.verdict == Verdict::No {
        "Not available".to_string()
    } else {
        app.kind_label().to_string()
    }
}

pub fn paint(st: &mut Stage, p: &mut Painter, app: &AppEntry, rect: Rect, mut look: CardLook) {
    let blocked = !app.launchable();
    let (from, to) = art::placeholder_colors(fnv(&app.id));
    let tag = chip_text(app);
    let card = glass_bench_ui::CardArt {
        title: &app.name,
        from,
        to,
        image: None,
        progress: None,
        tag: Some(&tag),
        tag_fill: blocked.then(|| Hue::Blocked.color()),
        note: Some(&app.note),
    };
    look.title_below = false;
    look.title_inside = true;
    look.badges = false;
    if !blocked {
        look.dim = 0.0;
    }
    let clock = st.clock;
    glass_bench_ui::card(
        &mut st.r,
        p,
        &ui::skin(),
        rect,
        &card,
        &look,
        clock,
        &mut |_, _| {},
    );
}
