use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;
use glass_bench_render::{Gpu, SCENE_FORMAT};

const FRAME_TICK: Duration = Duration::from_micros(16_667);

struct Clip {
    name: String,
    path: PathBuf,
    width: u32,
}

fn make_clip(dir: &Path, codec: &str, width: u32, height: u32, channels: u32) -> Option<Clip> {
    let name = format!("{codec}_{width}x{height}_{channels}ch");
    let path = dir.join(format!("{name}.mkv"));
    let partial = dir.join(format!("{name}.partial.mkv"));
    if !path.exists() {
        let video: Vec<&str> = match codec {
            "hevc" => vec![
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-x265-params",
                "log-level=error",
            ],
            _ => vec!["-c:v", "libx264", "-preset", "ultrafast"],
        };
        let layout = match channels {
            8 => "7.1",
            6 => "5.1",
            _ => "stereo",
        };
        let ok = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=s={width}x{height}:r=24:d=10"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!(
                "sine=frequency=440:duration=10,aformat=channel_layouts={layout}"
            ))
            .args(&video)
            .args([
                "-g",
                &std::env::var("PLAYBENCH_GOP").unwrap_or_else(|_| "48".into()),
            ])
            .args([
                "-b:v", "19M", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "384k",
            ])
            .arg(&partial)
            .status()
            .ok()?
            .success();
        if !ok {
            std::fs::remove_file(&partial).ok();
            return None;
        }
        std::fs::rename(&partial, &path).ok()?;
    }
    Some(Clip { name, path, width })
}

fn pick_gpu() -> Arc<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let want = std::env::var("PLAYBENCH_ADAPTER").unwrap_or_else(|_| "llvmpipe".into());
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|a| {
            let i = a.get_info();
            i.name.to_lowercase().contains(&want.to_lowercase()) || i.device_pci_bus_id == want
        })
        .unwrap_or_else(|| panic!("no adapter matches {want}"));
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("playbench"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .expect("device");
    Arc::new(Gpu {
        instance,
        adapter,
        device,
        queue,
    })
}

fn cpu_secs(path: &str) -> f64 {
    let stat = std::fs::read_to_string(path).unwrap_or_default();
    let tail = stat.rsplit(')').next().unwrap_or("");
    let f: Vec<&str> = tail.split_whitespace().collect();
    let ticks: f64 = f.get(11).and_then(|v| v.parse().ok()).unwrap_or(0.0)
        + f.get(12).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    ticks / 100.0
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p) as usize]
}

fn run(gpu: &Arc<Gpu>, clip: &Clip, measure_secs: f64) -> String {
    lumina_video_core::linux_video::set_audio_sink_channel_limit(
        std::env::var("PLAYBENCH_SINK_CHANNELS")
            .ok()
            .and_then(|v| v.parse().ok()),
    );
    lumina_video_core::linux_video::set_audio_sink(Some(
        &std::env::var("PLAYBENCH_SINK").unwrap_or_else(|_| "fakesink".into()),
    ));
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.start(&format!("file://{}", clip.path.display()), 0)
        .unwrap();
    let boot = Instant::now();
    while !p.has_frame() {
        p.poll();
        std::thread::sleep(Duration::from_millis(5));
        if boot.elapsed() > Duration::from_secs(20) {
            return format!("FAIL {}: no frame in 20 s", clip.name);
        }
    }
    let first_frame_ms = boot.elapsed().as_millis();
    let zero_copy = p.is_zero_copy();
    let mut pulls = Vec::new();
    let mut delivered = 0u32;
    let mut last_pts = p.last_frame_pts();
    let first_pts = last_pts;
    let cpu0 = cpu_secs("/proc/thread-self/stat");
    let proc0 = cpu_secs("/proc/self/stat");
    let start = Instant::now();
    let mut next = start;
    while start.elapsed().as_secs_f64() < measure_secs {
        let t = Instant::now();
        p.poll();
        pulls.push(t.elapsed().as_secs_f64() * 1000.0);
        let pts = p.last_frame_pts();
        if pts != last_pts {
            delivered += 1;
            last_pts = pts;
        }
        next += FRAME_TICK;
        if let Some(d) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(d);
        }
    }
    let wall = start.elapsed().as_secs_f64();
    let main_cpu = (cpu_secs("/proc/thread-self/stat") - cpu0) / wall * 100.0;
    let proc_cpu = (cpu_secs("/proc/self/stat") - proc0) / wall * 100.0;
    let stats = p.stats();
    let media_secs = p.last_frame_pts() - first_pts;
    let fps = delivered as f64 / wall;
    let mean = pulls.iter().sum::<f64>() / pulls.len() as f64;
    let p95 = percentile(&mut pulls, 0.95);
    let max = pulls.iter().cloned().fold(0.0, f64::max);
    let dropped = (media_secs * 24.0 - delivered as f64).max(0.0);
    let rate = media_secs / wall;
    let sink = lumina_video_core::audio_policy::last_sink_caps();
    let negotiated = lumina_video_core::audio_policy::negotiated_sink_caps().unwrap_or_default();
    println!(
        "   sink max channels {} negotiated {}",
        sink.max_channels, negotiated
    );
    let verdict =
        if rate < 0.97 || dropped > media_secs * 24.0 * 0.2 || (clip.width <= 1920 && p95 > 8.0) {
            "FAIL"
        } else {
            "ok"
        };
    format!(
        "{verdict} {name:22} fps {fps:5.1} media {media_secs:4.2}s dropped {dropped:3.0} first {first_frame_ms:4} ms zero_copy {zero_copy} poll mean {mean:6.2} p95 {p95:6.2} max {max:6.1} ms | pull {pm:6.2} get_next {gm:6.2} import {im:6.2} ms per frame | main cpu {main_cpu:5.1}% process {proc_cpu:6.1}%",
        name = clip.name,
        pm = stats.pull_ms_per_frame(),
        gm = stats.poll_frame_ms_per_frame(),
        im = stats.import_ms_per_frame(),
    )
}

pub fn main() {
    if let Ok(filter) = std::env::var("PLAYBENCH_LOG") {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .init();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let secs: f64 = std::env::var("PLAYBENCH_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3.0);
    let dir = std::env::temp_dir().join(format!(
        "tvb-playbench-g{}",
        std::env::var("PLAYBENCH_GOP").unwrap_or_else(|_| "48".into())
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let gpu = pick_gpu();
    println!("adapter {}", gpu.adapter_name());
    let all: [(&str, u32, u32, u32); 7] = [
        ("hevc", 1920, 1080, 2),
        ("h264", 1920, 1080, 2),
        ("hevc", 3072, 1632, 2),
        ("h264", 3072, 1632, 2),
        ("hevc", 3840, 2160, 2),
        ("h264", 3840, 2160, 2),
        ("hevc", 1920, 1080, 8),
    ];
    let mut failed = false;
    for (codec, w, h, ch) in all {
        let key = format!("{codec}_{w}x{h}_{ch}ch");
        if !args.is_empty() && !args.iter().any(|a| key.contains(a.as_str())) {
            continue;
        }
        let Some(clip) = make_clip(&dir, codec, w, h, ch) else {
            println!("could not make {key}");
            continue;
        };
        let line = run(&gpu, &clip, secs);
        failed |= line.starts_with("FAIL");
        println!("{line}");
    }
    if failed {
        std::process::exit(1);
    }
}
