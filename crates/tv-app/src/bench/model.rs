use serde::{Deserialize, Serialize};

use super::summary::Summary;
use super::sysinfo::Sample;

pub const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerFrame {
    pub decoder: String,
    pub hardware: bool,
    pub src_w: u32,
    pub src_h: u32,
    pub dec_w: u32,
    pub dec_h: u32,
    pub src_fps: Option<f32>,
    pub fps: Option<f32>,
    pub decoded: u64,
    pub dropped: u64,
    pub late: u64,
    pub pull_ms: f32,
    pub upload_ms: f32,
    pub queue_depth: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameRec {
    pub i: u64,
    pub t: f64,
    pub step: u32,
    pub build_ms: f32,
    pub encode_ms: f32,
    pub present_ms: f32,
    pub total_ms: f32,
    pub gpu_ms: Option<f32>,
    pub quality: String,
    pub quads: u32,
    pub texts: u32,
    pub blur_passes: u32,
    #[serde(default)]
    pub passes: Vec<(String, f32)>,
    pub player: Option<PlayerFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub name: String,
    pub t: f64,
    pub frame: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub version: u32,
    pub started_unix: u64,
    pub scenario: String,
    pub item: Option<String>,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f32,
    pub refresh_source: String,
    pub interval_ms: f32,
    pub adapter: String,
    pub backend: String,
    pub software_renderer: bool,
    pub gpu_timestamps: String,
    pub quality_pinned: Option<String>,
    pub host_cores: usize,
    pub notes: Vec<String>,
    #[serde(default)]
    pub player_stalled: Option<PlayerStall>,
    #[serde(default)]
    pub player_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerStall {
    pub step: String,
    pub waited_secs: f64,
    pub decoder: String,
    pub frames_decoded: u64,
    pub queue_depth: u32,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunFile {
    pub meta: Meta,
    pub complete: bool,
    pub frames_recorded: u64,
    pub markers: Vec<Marker>,
    pub samples: Vec<Sample>,
    pub summary: Option<Summary>,
    pub sources: Vec<(String, bool)>,
}

pub const CSV_HEADER: &str = "frame,t,step,build_ms,encode_ms,present_ms,total_ms,gpu_ms,quality,quads,texts,blur_passes,decoder,hardware,src_w,src_h,dec_w,dec_h,src_fps,fps,decoded,dropped,late,pull_ms,upload_ms,queue_depth,passes";

pub fn passes_cell(passes: &[(String, f32)]) -> String {
    passes
        .iter()
        .map(|(n, ms)| format!("{n}={ms:.3}"))
        .collect::<Vec<_>>()
        .join(";")
}

pub fn parse_passes(cell: &str) -> Vec<(String, f32)> {
    cell.split(';')
        .filter_map(|p| {
            let (n, v) = p.split_once('=')?;
            Some((n.to_string(), v.parse().ok()?))
        })
        .collect()
}

fn opt(v: Option<f32>) -> String {
    v.map(|x| format!("{x:.3}")).unwrap_or_default()
}

pub fn csv_row(f: &FrameRec) -> String {
    let mut s = format!(
        "{},{:.4},{},{:.3},{:.3},{:.3},{:.3},{},{},{},{},{}",
        f.i,
        f.t,
        f.step,
        f.build_ms,
        f.encode_ms,
        f.present_ms,
        f.total_ms,
        opt(f.gpu_ms),
        f.quality,
        f.quads,
        f.texts,
        f.blur_passes
    );
    match &f.player {
        Some(p) => s.push_str(&format!(
            ",{},{},{},{},{},{},{},{},{},{},{},{:.3},{:.3},{}",
            p.decoder,
            p.hardware as u8,
            p.src_w,
            p.src_h,
            p.dec_w,
            p.dec_h,
            opt(p.src_fps),
            opt(p.fps),
            p.decoded,
            p.dropped,
            p.late,
            p.pull_ms,
            p.upload_ms,
            p.queue_depth
        )),
        None => s.push_str(",,,,,,,,,,,,,,"),
    }
    s.push(',');
    s.push_str(&passes_cell(&f.passes));
    s
}

pub fn parse_csv(text: &str) -> Vec<FrameRec> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let c: Vec<&str> = line.split(',').collect();
        if c.len() < 26 {
            continue;
        }
        let f = |i: usize| c[i].parse::<f32>().unwrap_or(0.0);
        let u = |i: usize| c[i].parse::<u64>().unwrap_or(0);
        let Ok(i) = c[0].parse::<u64>() else { continue };
        let player = (!c[12].is_empty()).then(|| super::model::PlayerFrame {
            decoder: c[12].to_string(),
            hardware: c[13] == "1",
            src_w: u(14) as u32,
            src_h: u(15) as u32,
            dec_w: u(16) as u32,
            dec_h: u(17) as u32,
            src_fps: c[18].parse().ok(),
            fps: c[19].parse().ok(),
            decoded: u(20),
            dropped: u(21),
            late: u(22),
            pull_ms: f(23),
            upload_ms: f(24),
            queue_depth: u(25) as u32,
        });
        out.push(FrameRec {
            i,
            t: c[1].parse().unwrap_or(0.0),
            step: u(2) as u32,
            build_ms: f(3),
            encode_ms: f(4),
            present_ms: f(5),
            total_ms: f(6),
            gpu_ms: c[7].parse().ok(),
            quality: c[8].to_string(),
            quads: u(9) as u32,
            texts: u(10) as u32,
            blur_passes: u(11) as u32,
            passes: c.get(26).map(|p| parse_passes(p)).unwrap_or_default(),
            player,
        });
    }
    out
}

pub fn csv_path_for(json: &std::path::Path) -> std::path::PathBuf {
    json.with_extension("csv")
}

pub fn load(json: &std::path::Path) -> Result<(RunFile, Vec<FrameRec>), String> {
    let text = std::fs::read_to_string(json).map_err(|e| format!("{}: {e}", json.display()))?;
    let run: RunFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", json.display()))?;
    let frames = std::fs::read_to_string(csv_path_for(json))
        .map(|t| parse_csv(&t))
        .unwrap_or_default();
    Ok((run, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_row_round_trips_with_and_without_player_columns() {
        let plain = FrameRec {
            i: 3,
            t: 0.5,
            step: 1,
            build_ms: 1.25,
            encode_ms: 2.5,
            present_ms: 3.0,
            total_ms: 6.75,
            gpu_ms: None,
            quality: "high".into(),
            quads: 100,
            texts: 7,
            blur_passes: 3,
            passes: vec![("scene".into(), 2.5), ("blur_h".into(), 0.75)],
            player: None,
        };
        let with = FrameRec {
            player: Some(PlayerFrame {
                decoder: "avdec_h264".into(),
                hardware: false,
                src_w: 3840,
                src_h: 2160,
                dec_w: 3840,
                dec_h: 2160,
                src_fps: Some(23.976),
                fps: Some(13.0),
                decoded: 40,
                dropped: 5,
                late: 6,
                pull_ms: 4.5,
                upload_ms: 3.25,
                queue_depth: 2,
            }),
            ..plain.clone()
        };
        let text = format!("{CSV_HEADER}\n{}\n{}\n", csv_row(&plain), csv_row(&with));
        let back = parse_csv(&text);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0], plain);
        assert_eq!(back[1].player.as_ref().unwrap().decoder, "avdec_h264");
        assert_eq!(back[1].player.as_ref().unwrap().dropped, 5);
        assert_eq!(csv_row(&back[1]), csv_row(&with));
    }

    #[test]
    fn a_torn_last_line_is_skipped() {
        let text = format!("{CSV_HEADER}\n1,0.1,0,1,1,1,3,,high,1,1,1,,,,,,,,,,,,,,,,\n2,0.2,0,1");
        assert_eq!(parse_csv(&text).len(), 1);
    }
}
