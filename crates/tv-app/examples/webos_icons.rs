use std::path::{Path, PathBuf};

use anyhow::Result;
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Painter, Quality, TextStyle};
use tv_app::stage::Stage;
use tv_app::theme::Hue;
use tv_app::ui::{ink, paper};
use tv_core::geom::Rect;

fn centred(st: &mut Stage, p: &mut Painter, w: f32, h: f32, text: &str, size: f32) {
    let style = TextStyle::new(size, 700, paper(1.0));
    let m = st.r.measure_text(text, &style);
    p.text((w - m.width) * 0.5, (h - m.height) * 0.5, text, style);
}

fn render(st: &mut Stage, name: &str, w: u32, h: u32, text: &str, size: f32, out: &Path) -> Result<()> {
    let (wf, hf) = (w as f32, h as f32);
    let mut p = Painter::new(wf, hf);
    p.gradient(Rect::new(0.0, 0.0, wf, hf), 0.0, ink(), Hue::IconWash.color(), 135.0);
    let band = hf * 0.06;
    p.fill(Rect::new(wf * 0.2, hf * 0.5 + size * 0.62, wf * 0.6, band), band * 0.5, Hue::IconBand.color());
    centred(st, &mut p, wf, hf, text, size);
    st.begin_frame(1.0 / 60.0);
    st.r.render(&p)?;
    let (fw, fh, rgba) = st.r.read_rgba()?;
    write_png(&out.join(name), fw, fh, &rgba)
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/webos-icons".into()));
    std::fs::create_dir_all(&out)?;
    let mut st = Stage::new()?;
    tv_app::theme::install(tv_app::theme::STYLES[0]);
    st.r.quality = Quality::High;
    st.r.render_scale = 1.0;
    render(&mut st, "icon.png", 80, 80, "tv", 40.0, &out)?;
    render(&mut st, "largeIcon.png", 130, 130, "tv", 64.0, &out)?;
    render(&mut st, "splash.png", 1920, 1080, "tvbench", 200.0, &out)?;
    Ok(())
}
