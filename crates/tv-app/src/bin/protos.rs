use std::path::PathBuf;

use anyhow::Result;
use tv_app::proto::{H, Layout, Proto, W};
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::frames::{Frame, contact_sheet, downscale, write_apng};
use tv_render::image_out::write_png;

fn shot(st: &mut Stage, p: &mut Proto, w: f32, h: f32) -> Result<Frame> {
    let painter = p.paint(st, w, h);
    st.r.render(&painter)?;
    let (fw, fh, rgba) = st.r.read_rgba()?;
    Ok(Frame { w: fw, h: fh, rgba })
}

fn save(path: &std::path::Path, f: &Frame) -> Result<()> {
    write_png(path, f.w, f.h, &f.rgba)
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/proto".into()));
    let only = std::env::args().nth(2);
    let mut st = Stage::new()?;
    eprintln!("adapter {}", st.r.gpu.adapter_name());
    for (layout, name) in [(Layout::A, "a"), (Layout::B, "b"), (Layout::C, "c")] {
        if let Some(o) = &only
            && o != name
        {
            continue;
        }
        for (w, h, tag) in [(1920.0, 1080.0, "1080"), (3840.0, 2160.0, "2160")] {
            let mut p = Proto::new(layout);
            p.settle(1.0);
            let f = shot(&mut st, &mut p, w, h)?;
            save(&out.join(format!("proto_{name}_{tag}.png")), &f)?;
            eprintln!("{name} {tag} stats {:?}", st.r.stats);
        }

        let (fw, fh) = (960.0, 540.0);
        let mut p = Proto::new(layout);
        p.settle(1.0);
        let mut frames: Vec<Frame> = Vec::new();
        let dt = 1.0 / 60.0;
        let focus_keys = [Key::Down, Key::Right, Key::Right];
        for _ in 0..12 {
            frames.push(shot(&mut st, &mut p, fw, fh)?);
            p.step(dt);
        }
        for k in focus_keys {
            p.press(k);
            for _ in 0..26 {
                frames.push(shot(&mut st, &mut p, fw, fh)?);
                p.step(dt);
            }
        }
        for _ in 0..30 {
            frames.push(shot(&mut st, &mut p, fw, fh)?);
            p.step(dt);
        }
        write_apng(&out.join(format!("seq_focus_{name}.apng")), &frames, 30)?;
        let picks: Vec<&Frame> = (0..frames.len())
            .step_by(frames.len() / 12)
            .take(12)
            .map(|i| &frames[i])
            .collect();
        let sheet = contact_sheet(&picks, 4, 480, 10);
        save(&out.join(format!("sheet_focus_{name}.png")), &sheet)?;

        let mut p = Proto::new(layout);
        p.settle(1.0);
        p.press(Key::Down);
        p.settle(1.5);
        let mut cf: Vec<Frame> = Vec::new();
        for _ in 0..6 {
            cf.push(shot(&mut st, &mut p, fw, fh)?);
            p.step(dt);
        }
        p.press(Key::Right);
        for _ in 0..48 {
            cf.push(shot(&mut st, &mut p, fw, fh)?);
            p.step(dt);
        }
        write_apng(&out.join(format!("seq_crossfade_{name}.apng")), &cf, 30)?;
        let idx = [4usize, 8, 12, 16, 22, 30, 40, 53];
        let picks: Vec<&Frame> = idx.iter().map(|i| &cf[(*i).min(cf.len() - 1)]).collect();
        let sheet = contact_sheet(&picks, 4, 480, 10);
        save(&out.join(format!("sheet_crossfade_{name}.png")), &sheet)?;
        let _ = (W, H, downscale);
    }
    Ok(())
}
