use tv_core::apps::{AppEntry, Verdict};
use tv_core::geom::Rect;
use tv_core::media::fnv;
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::art;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui::{CardLook, ink, paper, pointer_mode, txt};

pub fn chip_text(app: &AppEntry) -> String {
    if app.needs_widevine {
        "Needs Widevine".to_string()
    } else if app.verdict == Verdict::No {
        "Not available".to_string()
    } else {
        app.kind_label().to_string()
    }
}

pub fn paint(st: &mut Stage, p: &mut Painter, app: &AppEntry, rect: Rect, look: CardLook) {
    let f = look.focus.clamp(0.0, 1.25);
    let fc = f.min(1.0);
    let radius = look.radius;
    let blocked = !app.launchable();
    let (cx, cy) = rect.center();
    p.push_scale_about(cx, cy, 1.0 + 0.11 * f);
    let (pa, pb) = art::placeholder_colors(fnv(&app.id));
    let accent = pb.mix(Hue::OnBadge.color(), 0.35);
    if fc > 0.02 {
        p.shadow(
            rect,
            radius,
            30.0 + 80.0 * fc,
            Hue::Shadow.color().alpha(0.6 * fc),
            0.0,
            12.0 + 34.0 * fc,
        );
        if pointer_mode() {
            p.ring(rect.inflate(4.0), radius + 4.0, 4.0, paper(0.95 * fc));
        } else {
            p.glow(
                rect.inflate(6.0 * fc),
                radius + 6.0,
                50.0 + 50.0 * fc,
                accent.alpha(0.75 * fc),
            );
        }
    } else {
        p.shadow(rect, radius, 22.0, Hue::Shadow.color().alpha(0.35), 0.0, 8.0);
    }
    p.gradient(rect, radius, pa, pb, 160.0);
    let initial: String = app
        .name
        .chars()
        .next()
        .map(String::from)
        .unwrap_or_default();
    p.text(
        rect.x + 20.0,
        rect.y + 60.0,
        &initial,
        TextStyle::new(48.0, 700, txt(0.32))
            .width(rect.w * 0.5)
            .lines(1)
            .align(TextAlign::Left),
    );
    p.gradient(
        Rect::new(rect.x, rect.bottom() - 100.0, rect.w, 100.0),
        radius,
        ink().alpha(0.0),
        ink().alpha(0.72),
        180.0,
    );
    let name_a = if blocked { 0.6 } else { 0.98 };
    p.text(
        rect.x + 20.0,
        rect.bottom() - 54.0,
        &app.name,
        TextStyle::new(32.0, 700, txt(name_a))
            .width(rect.w - 40.0)
            .lines(1),
    );
    let tag = chip_text(app);
    let style = TextStyle::new(22.0, 700, txt(if blocked { 0.8 } else { 0.95 }));
    let tw = st.r.measure_text(&tag, &style).width.min(rect.w - 56.0);
    let chip = Rect::new(rect.x + 14.0, rect.y + 14.0, tw + 28.0, 40.0);
    let chip_fill = if blocked {
        Hue::Blocked.color()
    } else {
        ink().alpha(0.55)
    };
    p.fill(chip, 20.0, chip_fill);
    p.ring(chip, 20.0, 1.0, paper(0.2));
    p.text(chip.x + 14.0, chip.y + 7.0, &tag, style.width(tw + 4.0));
    if blocked {
        p.fill(rect, radius, ink().alpha(0.38 * (1.0 - fc)));
    }
    if fc > 0.02 && crate::ui::high_contrast() {
        p.ring(rect.inflate(7.0), radius + 7.0, 6.0, Hue::FocusRing.color().alpha(fc));
    }
    if fc > 0.02 {
        p.ring(rect.inflate(1.0), radius, 3.0, paper(0.10 * fc));
        p.ring(
            rect.inflate(-2.0),
            radius - 2.0,
            3.0,
            accent.mix(Hue::OnBadge.color(), 0.4).alpha(0.38 * fc),
        );
    }
    if let Some(s) = look.shine {
        p.shine(rect, radius, s, paper(0.34));
    }
    if fc > 0.6 {
        p.text(
            rect.x + 2.0,
            rect.bottom() + 20.0 + 8.0 * fc,
            &app.note,
            TextStyle::new(24.0, 500, txt(0.62 + 0.38 * fc))
                .width(rect.w * 1.4)
                .lines(3),
        );
    }
    p.pop_transform();
}
