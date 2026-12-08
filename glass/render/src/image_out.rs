use std::path::Path;

use anyhow::Result;

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

pub fn read_png(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf)?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        other => anyhow::bail!("unsupported png colour type {other:?}"),
    };
    Ok((info.width, info.height, rgba))
}

#[derive(Clone, Copy, Debug)]
pub struct Diff {
    pub max_channel: u8,
    pub mean_abs: f64,
    pub bad_fraction: f64,
}

pub fn diff(a: &[u8], b: &[u8], tolerance: u8) -> Diff {
    let mut max = 0u8;
    let mut sum = 0u64;
    let mut bad = 0usize;
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        max = max.max(d);
        sum += d as u64;
        if d > tolerance {
            bad += 1;
        }
    }
    let n = a.len().max(1);
    Diff {
        max_channel: max,
        mean_abs: sum as f64 / n as f64,
        bad_fraction: bad as f64 / n as f64,
    }
}
