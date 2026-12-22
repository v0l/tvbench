use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Query, Responses, Role, Space, Tree};

use crate::layout::Layout;
use crate::pane::Pane;
use crate::playback::{Phase, Session};

#[derive(Default)]
pub struct NowPlaying {
    pane: Pane,
}

fn clock_text(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn languages(tracks: &[lumina_video_core::player_api::Track]) -> String {
    tracks
        .iter()
        .map(|t| t.lang.clone().unwrap_or_else(|| format!("track {}", t.id)))
        .collect::<Vec<_>>()
        .join(", ")
}

impl NowPlaying {
    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn show(&mut self, p: &mut Painter, s: &Session, lay: &Layout) {
        crate::ui::look().wash(p, lay.full, 0.94);
        let x = lay.col_x() + 64.0;
        let cw = lay.col_w() - 128.0;
        let status = match &s.phase {
            Phase::Starting | Phase::Idle => "Starting playback".to_string(),
            Phase::Playing => "Now playing".to_string(),
            Phase::Paused => "Paused".to_string(),
            Phase::Failed(e) => format!("Playback failed: {e}"),
        };
        let sy = lay.h * 0.5 - 180.0;
        let area = Rect::new(x, sy, cw, lay.h - sy - 80.0);
        let times = format!("{} of {}", clock_text(s.position), clock_text(s.duration));
        let audio = (!s.audio.is_empty()).then(|| format!("Audio {}", languages(&s.audio)));
        let hint = if s.live {
            "Select pauses, back returns to the launcher"
        } else {
            "Select pauses, left and right seek, back returns to the launcher"
        };
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(cw).h(area.h).align(Align::Start).gap(Space::Sm);
            t.label(&status)
                .role(Role::Title)
                .text_size(34.0)
                .dim()
                .w(cw)
                .wrap_lines(2);
            t.label(&s.title)
                .role(Role::Display)
                .text_size(84.0)
                .w(cw)
                .wrap_lines(2);
            t.spacer().flex(0.0).h(30.0);
            if s.live {
                t.label("Live")
                    .role(Role::Body)
                    .text_size(30.0)
                    .dim()
                    .w(900.0)
                    .wrap_lines(1);
            } else {
                let f = if s.duration > 0.0 {
                    (s.position / s.duration).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                t.progress(f).w(cw).h(10.0);
                t.label(&times)
                    .role(Role::Body)
                    .text_size(30.0)
                    .dim()
                    .w(900.0)
                    .wrap_lines(1);
            }
            if let Some(a) = &audio {
                t.label(a)
                    .role(Role::Hint)
                    .text_size(26.0)
                    .dim()
                    .w(cw)
                    .wrap_lines(1);
            }
            t.spacer().flex(1.0);
            t.label(hint)
                .role(Role::Hint)
                .text_size(26.0)
                .dim()
                .w(cw)
                .wrap_lines(1);
            t.end();
        };
        self.pane.run(p, area, false, &mut build);
    }
}
