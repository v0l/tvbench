use std::collections::VecDeque;
use std::path::Path;
use std::time::Instant;

use glass_bench_core::focus::Key;
use tv_core::media::MediaId;

use super::model::{FrameRec, Meta, PlayerFrame, RunFile};
use super::options::Options;
use super::record::Recorder;
use super::scenario::{Action, KEY_GAP_SECS, Scenario, Step};
use super::summary;
use super::sysinfo::{Roots, SysReader};
use crate::app::App;
use crate::stage::Stage;

pub const SAMPLE_EVERY_SECS: f64 = 1.0;
pub const SETTLE_SECS: f64 = 0.5;
pub const DEFAULT_PLAY_SECS: f32 = 20.0;
pub const STOP_PRESSES: usize = 6;

pub const KIND_NAMES: [&str; 6] = ["fill", "shadow", "ring", "image", "shine", "radial"];

fn pass_entries(st: &Stage) -> Vec<(String, f32)> {
    if !st.r.pass_profiling() {
        return Vec::new();
    }
    let mut out: Vec<(String, f32)> =
        st.r.pass_times
            .iter()
            .map(|p| (p.label.to_string(), p.ms))
            .collect();
    for (k, name) in KIND_NAMES.iter().enumerate() {
        out.push((format!("mpx_{name}"), st.r.stats.kind_mpx[k]));
        out.push((format!("quads_{name}"), st.r.stats.kind_count[k] as f32));
    }
    out
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTimes {
    pub build_ms: f32,
    pub present_ms: f32,
    pub total_ms: f32,
    pub gpu_ms: Option<f32>,
}

struct Active {
    step: Step,
    started: f64,
    duration: f64,
    keys: VecDeque<Key>,
    next_key_at: f64,
}

pub struct Runner {
    steps: VecDeque<Step>,
    active: Option<Active>,
    item: Option<MediaId>,
    play_secs: Option<f32>,
    recorder: Recorder,
    sys: SysReader,
    next_sample: f64,
    finished: bool,
    watchdog: Option<super::watchdog::Watchdog>,
    pub error: Option<String>,
}

impl Runner {
    pub fn new(
        scenario: &Scenario,
        opts: &Options,
        item: Option<MediaId>,
        recorder: Recorder,
        sys: SysReader,
    ) -> Result<Runner, String> {
        if scenario.needs_item && item.is_none() {
            return Err(format!(
                "scenario {} plays a video: pass --bench-item with a provider:id item or a file path",
                scenario.name
            ));
        }
        Ok(Runner {
            steps: scenario.steps.iter().cloned().collect(),
            active: None,
            item,
            play_secs: opts.play_secs,
            recorder,
            sys,
            next_sample: 0.0,
            finished: false,
            watchdog: None,
            error: None,
        })
    }

    pub fn attach_watchdog(&mut self, watchdog: super::watchdog::Watchdog) {
        self.watchdog = Some(watchdog);
    }

    fn report_to_watchdog(&self, app: &App) {
        let (Some(dog), Some(a)) = (&self.watchdog, &self.active) else {
            return;
        };
        let r = app.playback.player.reading();
        let c = app.playback.player.counters();
        dog.update(super::watchdog::WatchState {
            step: a.step.name(),
            decoder: r
                .decoder
                .map(|d| d.element)
                .unwrap_or_else(|| "unknown".into()),
            frames_decoded: c.frames_decoded,
            queue_depth: c.queue_depth,
        });
    }

    fn stalled(&mut self, app: &App, now: f64) -> bool {
        let Some(a) = &self.active else {
            return false;
        };
        if a.step.action == Action::Play
            && let Some(note) = app.playback.software_note()
        {
            let meta = self.recorder.meta_mut();
            if !meta.notes.iter().any(|n| n == note) {
                meta.notes.push(note.to_string());
            }
        }
        if a.step.action == Action::Play
            && let Some(text) = app.playback.last_failure()
        {
            self.error = Some(format!("player_error: {text}"));
            self.recorder.meta_mut().player_error = Some(text.to_string());
            return true;
        }
        if a.step.action != Action::Play
            || now - a.started < a.duration.max(app.playback.stall_after_secs)
        {
            return false;
        }
        let r = app.playback.player.reading();
        let c = app.playback.player.counters();
        if c.frames_decoded > 0 {
            return false;
        }
        let decoder = r
            .decoder
            .map(|d| d.element)
            .unwrap_or_else(|| "unknown".into());
        let stall = super::model::PlayerStall {
            step: a.step.name(),
            waited_secs: now - a.started,
            decoder: decoder.clone(),
            frames_decoded: 0,
            queue_depth: c.queue_depth,
            reason: "no frame was decoded before the play step ended".into(),
        };
        self.error = Some(format!(
            "player_stalled: no frame decoded in {:.0} s, decoder {decoder}, queue depth {}",
            stall.waited_secs, c.queue_depth
        ));
        self.recorder.meta_mut().player_stalled = Some(stall);
        true
    }

    pub fn recorder(&self) -> &Recorder {
        &self.recorder
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    fn start(&mut self, step: Step, app: &mut App, now: f64) -> Active {
        self.recorder.begin_step(&step.name(), now);
        let mut keys = VecDeque::new();
        let duration = match step.action {
            Action::Idle | Action::Info => step.secs.unwrap_or(1.0) as f64,
            Action::Keys => {
                keys.extend(step.key_presses());
                0.0
            }
            Action::Tab => {
                app.open_tab(step.tab.unwrap_or(1));
                SETTLE_SECS
            }
            Action::Play => {
                match self.item.clone() {
                    Some(id) => app.start_playback_for_scene(id),
                    None => self.error = Some("no item to play".into()),
                }
                self.play_secs.or(step.secs).unwrap_or(DEFAULT_PLAY_SECS) as f64
            }
            Action::Seek => {
                app.playback.player.seek(step.secs.unwrap_or(0.0) as f64);
                SETTLE_SECS
            }
            Action::Include => 0.0,
        };
        if step.action == Action::Info {
            app.toggle_info();
        }
        Active {
            step,
            started: now,
            duration,
            keys,
            next_key_at: now,
        }
    }

    fn stop_playback(app: &mut App) {
        for _ in 0..STOP_PRESSES {
            if !app.playback.is_active() {
                break;
            }
            app.press(Key::Back);
            app.settle(0.05);
        }
    }

    pub fn before_frame(&mut self, app: &mut App, now: f64) -> bool {
        if self.finished {
            return false;
        }
        if now >= self.next_sample {
            self.next_sample = now + SAMPLE_EVERY_SECS;
            let s = self.sys.sample(now);
            self.recorder.sample(s);
        }
        self.recorder.checkpoint_if_due(now);
        self.report_to_watchdog(app);
        if self.stalled(app, now) {
            self.finished = true;
            return false;
        }
        loop {
            if self.active.is_none() {
                let Some(step) = self.steps.pop_front() else {
                    Self::stop_playback(app);
                    self.finished = true;
                    return false;
                };
                let a = self.start(step, app, now);
                self.active = Some(a);
                if self.error.is_some() {
                    self.finished = true;
                    return false;
                }
            }
            let Some(a) = self.active.as_mut() else {
                continue;
            };
            let done = if a.step.action == Action::Keys {
                if now >= a.next_key_at
                    && let Some(k) = a.keys.pop_front()
                {
                    app.press(k);
                    a.next_key_at = now + KEY_GAP_SECS as f64;
                }
                a.keys.is_empty() && now >= a.next_key_at
            } else if a.step.action == Action::Play {
                now - a.started >= a.duration && app.playback.player.counters().frames_decoded > 0
            } else {
                now - a.started >= a.duration
            };
            if done {
                self.active = None;
                continue;
            }
            return true;
        }
    }

    fn player_frame(app: &App) -> Option<PlayerFrame> {
        let s = app.playback.session.as_ref()?;
        if !app.playback.is_active() {
            return None;
        }
        let r = app.playback.player.reading();
        let c = app.playback.player.counters();
        let info = s.stream_info.as_ref();
        let (dw, dh) = r.decoded_size.unwrap_or((0, 0));
        let (sw, sh) = (
            info.and_then(|i| i.width).unwrap_or(dw),
            info.and_then(|i| i.height).unwrap_or(dh),
        );
        Some(PlayerFrame {
            decoder: r
                .decoder
                .as_ref()
                .map(|d| d.element.clone())
                .unwrap_or_else(|| "unknown".into()),
            hardware: r.decoder.as_ref().is_some_and(|d| d.hardware),
            src_w: sw,
            src_h: sh,
            dec_w: dw,
            dec_h: dh,
            src_fps: info.and_then(|i| i.frame_rate).or(c.src_fps),
            fps: r.fps,
            decoded: c.frames_decoded,
            dropped: r.dropped_frames.unwrap_or(0),
            late: r.late_frames.unwrap_or(0),
            pull_ms: c.pull_ms,
            upload_ms: c.upload_ms,
            queue_depth: c.queue_depth,
        })
    }

    pub fn after_frame(&mut self, app: &App, st: &Stage, times: FrameTimes, now: f64) {
        let stats = st.r.stats;
        self.recorder.frame(FrameRec {
            t: now,
            build_ms: times.build_ms,
            encode_ms: stats.cpu_ms,
            present_ms: times.present_ms,
            total_ms: times.total_ms,
            gpu_ms: times.gpu_ms,
            quality: format!("{:?}", app.quality()).to_lowercase(),
            quads: stats.quads as u32,
            texts: stats.texts as u32,
            blur_passes: stats.blur_passes as u32,
            passes: pass_entries(st),
            player: Self::player_frame(app),
            ..FrameRec::default()
        });
    }

    pub fn finish(self, app: &mut App) -> std::io::Result<RunFile> {
        if let Some(dog) = &self.watchdog {
            dog.disarm();
        }
        if self.active.is_some() || !self.steps.is_empty() {
            Self::stop_playback(app);
        }
        self.recorder.finish()
    }
}

pub fn headless_meta(
    opts: &Options,
    gpu: &glass_bench_render::Gpu,
    size: (u32, u32),
    hz: f32,
    source: &str,
) -> Meta {
    let info = gpu.adapter.get_info();
    let timestamps = gpu
        .adapter
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY);
    Meta {
        scenario: opts.scenario.clone(),
        item: opts.item.clone(),
        width: size.0,
        height: size.1,
        refresh_hz: hz,
        refresh_source: source.to_string(),
        interval_ms: 1000.0 / hz,
        adapter: info.name.clone(),
        backend: format!("{:?}", info.backend),
        software_renderer: info.device_type == wgpu::DeviceType::Cpu
            || info.name.to_lowercase().contains("llvmpipe")
            || info.name.to_lowercase().contains("lavapipe"),
        gpu_timestamps: match (timestamps, opts.passes) {
            (true, true) => "per pass GPU time from wgpu timestamp queries, summed per pass name and averaged over the frames frame GPU time is the wait for the queue to drain in headless runs and not recorded on a window".into(),
            (true, false) => "the adapter supports timestamp queries; run with --bench-passes for the per pass GPU table; GPU time is the wait for the queue to drain in headless runs and not recorded on a window".into(),
            (false, _) => "the adapter does not support timestamp queries, so GPU time is the wait for the queue to drain in headless runs and not recorded on a window".into(),
        },
        quality_pinned: opts.quality.map(|q| format!("{q:?}").to_lowercase()),
        host_cores: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        notes: Vec::new(),
        ..Meta::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchSink {
    Fake,
    System,
}

pub fn attach_player_for_scenario(
    app: &mut App,
    gpu: std::sync::Arc<glass_bench_render::Gpu>,
    stage: &mut Stage,
    scenario: &Scenario,
    sink: BenchSink,
) -> bool {
    if !scenario.needs_item && sink == BenchSink::Fake {
        return false;
    }
    #[cfg(all(any(target_os = "linux", target_os = "macos"), feature = "desktop"))]
    {
        #[cfg(target_os = "linux")]
        if sink == BenchSink::Fake {
            lumina_video_core::audio_output::set_null_output(true);
        }
        app.use_lumina(gpu, stage);
        if sink == BenchSink::System {
            app.env.audio.apply(&mut *app.playback.player);
        }
        true
    }
    #[cfg(not(all(any(target_os = "linux", target_os = "macos"), feature = "desktop")))]
    {
        let _ = (app, gpu, stage);
        false
    }
}

pub fn run_recorded(
    opts: &Options,
    mut app: App,
    stage: &mut Stage,
    size: (u32, u32),
    out_dir: &Path,
    roots: Roots,
) -> Result<RunFile, String> {
    let scenario = super::scenario::load(&opts.scenario, opts.scenario_dir.as_deref())
        .map_err(|e| e.to_string())?;
    let hz = opts.refresh_hz.unwrap_or(60.0);
    let source = if opts.refresh_hz.is_some() {
        "set on the command line"
    } else {
        "assumed, a headless run has no display"
    };
    if opts.passes {
        stage.r.set_pass_profiling(true);
    }
    let meta = headless_meta(opts, &stage.r.gpu, size, hz, source);
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let recorder = Recorder::new(out_dir, meta, unix).map_err(|e| e.to_string())?;
    let item = match &opts.item {
        Some(i) => Some(super::source::resolve_item(&mut app, i, out_dir)?),
        None => None,
    };
    if let Some(q) = opts.quality {
        app.pin_quality_for_run(q);
    }
    app.set_refresh_hz(hz);
    app.render_scale_override = opts.render_scale;
    let gpu = stage.r.gpu.clone();
    attach_player_for_scenario(&mut app, gpu, stage, &scenario, BenchSink::Fake);
    app.wait_loaded();
    let mut runner = Runner::new(&scenario, opts, item, recorder, SysReader::new(roots))?;
    runner.attach_watchdog(super::watchdog::Watchdog::spawn(
        super::watchdog::limit_secs(&scenario, opts.play_secs),
        runner.recorder().json_path().to_path_buf(),
        runner.recorder().meta().clone(),
        Box::new(|code| std::process::exit(code)),
    ));
    let start = Instant::now();
    let mut last = start;
    loop {
        let now = start.elapsed().as_secs_f64();
        if !runner.before_frame(&mut app, now) {
            break;
        }
        let frame_start = Instant::now();
        let dt = frame_start.duration_since(last).as_secs_f32().min(0.1);
        last = frame_start;
        app.step(dt);
        let painter = app.paint(stage, size.0 as f32, size.1 as f32);
        let built = frame_start.elapsed();
        let rendered = stage.r.render(&painter);
        let waited = Instant::now();
        let _ = stage.r.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let wait_ms = waited.elapsed().as_secs_f32() * 1000.0;
        let total = frame_start.elapsed().as_secs_f32() * 1000.0;
        if let Err(e) = rendered {
            runner.error = Some(format!("render failed: {e}"));
            break;
        }
        let times = FrameTimes {
            build_ms: built.as_secs_f32() * 1000.0,
            present_ms: wait_ms,
            total_ms: total,
            gpu_ms: Some(wait_ms),
        };
        runner.after_frame(&app, stage, times, now);
        app.note_frame(total);
    }
    let error = runner.error.clone();
    let run = runner.finish(&mut app).map_err(|e| e.to_string())?;
    match error {
        Some(e) => Err(e),
        None => Ok(run),
    }
}

pub fn headless_bench(opts: Options) -> Result<(), String> {
    let size = opts.size.unwrap_or((1920, 1080));
    let mut stage = Stage::new().map_err(|e| e.to_string())?;
    let mut app = App::from_config();
    app.set_refresh_hz(opts.refresh_hz.unwrap_or(60.0));
    app.render_scale_override = opts.render_scale;
    let out = opts
        .out_dir
        .clone()
        .unwrap_or_else(super::record::default_dir);
    let run = run_recorded(&opts, app, &mut stage, size, &out, Roots::real())?;
    print_summary(&run);
    Ok(())
}

pub fn print_summary(run: &RunFile) {
    if let Some(s) = &run.summary {
        println!("{}", summary::text(s, &run.meta));
    }
}
