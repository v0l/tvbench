use std::path::Path;

use anyhow::Result;

pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub fn downscale(f: &Frame, nw: u32) -> Frame {
    let nh = (f.h as u64 * nw as u64 / f.w as u64).max(1) as u32;
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = (y as u64 * f.h as u64 / nh as u64) as u32;
        let y1 = (((y + 1) as u64 * f.h as u64 / nh as u64) as u32)
            .max(y0 + 1)
            .min(f.h);
        for x in 0..nw {
            let x0 = (x as u64 * f.w as u64 / nw as u64) as u32;
            let x1 = (((x + 1) as u64 * f.w as u64 / nw as u64) as u32)
                .max(x0 + 1)
                .min(f.w);
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * f.w + xx) * 4) as usize;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += f.rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for (c, a) in acc.iter().enumerate() {
                out[o + c] = (a / n.max(1)) as u8;
            }
        }
    }
    Frame {
        w: nw,
        h: nh,
        rgba: out,
    }
}

pub fn write_apng(path: &Path, frames: &[Frame], fps: u16) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let first = &frames[0];
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, first.w, first.h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_animated(frames.len() as u32, 0)?;
    enc.set_frame_delay(1, fps)?;
    let mut w = enc.write_header()?;
    for f in frames {
        w.write_image_data(&f.rgba)?;
    }
    w.finish()?;
    Ok(())
}

pub fn contact_sheet(frames: &[&Frame], cols: u32, cell_w: u32, gap: u32) -> Frame {
    let cells: Vec<Frame> = frames.iter().map(|f| downscale(f, cell_w)).collect();
    let cell_h = cells[0].h;
    let rows = (cells.len() as u32).div_ceil(cols);
    let w = cols * cell_w + (cols + 1) * gap;
    let h = rows * cell_h + (rows + 1) * gap;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for px in rgba.chunks_mut(4) {
        px.copy_from_slice(&[24, 24, 28, 255]);
    }
    for (i, c) in cells.iter().enumerate() {
        let cx = (i as u32 % cols) * (cell_w + gap) + gap;
        let cy = (i as u32 / cols) * (cell_h + gap) + gap;
        for y in 0..cell_h {
            let src = (y * cell_w * 4) as usize;
            let dst = (((cy + y) * w + cx) * 4) as usize;
            rgba[dst..dst + (cell_w * 4) as usize]
                .copy_from_slice(&c.rgba[src..src + (cell_w * 4) as usize]);
        }
    }
    Frame { w, h, rgba }
}
