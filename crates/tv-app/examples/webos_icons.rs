use std::path::{Path, PathBuf};

use anyhow::Result;
use glass_bench_core::geom::Rect;
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Painter, Quality, TextStyle};
use tv_app::stage::Stage;
use tv_app::theme::Hue;
use tv_app::ui::{ink, paper};

fn centred(st: &mut Stage, p: &mut Painter, w: f32, h: f32, text: &str, size: f32) {
    let style = TextStyle::new(size, 700, paper(1.0));
    let m = st.r.measure_text(text, &style);
    p.text((w - m.width) * 0.5, (h - m.height) * 0.5, text, style);
}

fn render(
    st: &mut Stage,
    name: &str,
    w: u32,
    h: u32,
    text: &str,
    size: f32,
    out: &Path,
) -> Result<()> {
    let (wf, hf) = (w as f32, h as f32);
    let mut p = Painter::new(wf, hf);
    p.gradient(
        Rect::new(0.0, 0.0, wf, hf),
        0.0,
        ink(),
        Hue::IconWash.color(),
        135.0,
    );
    centred(st, &mut p, wf, hf, text, size);
    write_stage(st, &p, name, out)
}

fn write_stage(st: &mut Stage, p: &Painter, name: &str, out: &Path) -> Result<()> {
    st.begin_frame(1.0 / 60.0);
    st.r.render(p)?;
    let (fw, fh, rgba) = st.r.read_rgba()?;
    write_png(&out.join(name), fw, fh, &rgba)
}

fn render_splash(st: &mut Stage, w: u32, h: u32, out: &Path) -> Result<()> {
    let p = tv_app::splash::painter(w as f32, h as f32);
    write_stage(st, &p, "splash.png", out)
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
    render_splash(&mut st, 1920, 1080, &out)?;
    Ok(())
}
