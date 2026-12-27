use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::controls::HdrEnv;
use tv_app::data::Data;
use tv_app::stage::Stage;
use tv_core::media::MediaId;
use tv_core::provider::{
    Browse, Capability, Ctx, DetailsCap, Health, Live, Playable, Provider, ProviderResult, Search,
};
use tv_core::registry::ProviderEntry;

struct ReadOnly(Arc<dyn Provider>);

#[async_trait]
impl Provider for ReadOnly {
    fn id(&self) -> &str {
        self.0.id()
    }
    fn display_name(&self) -> &str {
        self.0.display_name()
    }
    fn capabilities(&self) -> Vec<Capability> {
        self.0
            .capabilities()
            .into_iter()
            .filter(|c| !matches!(c, Capability::Progress | Capability::PlaySession))
            .collect()
    }
    fn auth_state(&self) -> tv_core::provider::AuthState {
        self.0.auth_state()
    }
    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        self.0.health(ctx).await
    }
    async fn play_report(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<tv_core::playback::PlayReport> {
        self.0.play_report(ctx, id).await
    }
    fn browse(&self) -> Option<&dyn Browse> {
        self.0.browse()
    }
    fn search(&self) -> Option<&dyn Search> {
        self.0.search()
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        self.0.details()
    }
    fn playable(&self) -> Option<&dyn Playable> {
        self.0.playable()
    }
    fn live(&self) -> Option<&dyn Live> {
        self.0.live()
    }
    fn tracks(&self) -> Option<&dyn tv_core::playback::Tracks> {
        self.0.tracks()
    }
    fn chapters(&self) -> Option<&dyn tv_core::playback::Chapters> {
        self.0.chapters()
    }
    fn quality(&self) -> Option<&dyn tv_core::playback::Quality> {
        self.0.quality()
    }
}

fn main() {
    tv_app::logging::init_console();
    let item = std::env::args().nth(1).expect("provider:id");
    let secs: f64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(12.0);
    let monitor = std::env::var("HDRCHECK_MONITOR").unwrap_or_else(|_| "DP-1".into());
    if std::env::var_os("HDRCHECK_REAL_AUDIO").is_none() {
        lumina_video_core::audio_output::set_null_output(true);
    }
    if let Some(device) = std::env::var("HDRCHECK_SINK")
        .ok()
        .filter(|d| !d.is_empty())
    {
        lumina_video_core::audio_output::set_preferred_output(
            lumina_video_core::audio_output::find_output_id(&device),
        );
    }
    if std::env::var_os("HDRCHECK_SOFTWARE").is_some() {
        lumina_video_core::decode_open::force_software(true);
    }
    let dir = tv_app::config::config_dir();
    let (mut registry, _) = tv_app::data::registry_from_config_dir();
    let id = MediaId::parse(&item).expect("provider:id");
    let real = registry.get(&id.provider).expect("provider in the config");
    registry.remove("sat");
    registry.remove(&id.provider);
    registry.add_instance(
        ProviderEntry {
            id: id.provider.clone(),
            kind: "jellyfin".into(),
            enabled: true,
            name: None,
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(ReadOnly(real)),
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu: Arc<Gpu> = Arc::new(
        lumina_video_core::capabilities::open_gpu(
            &instance,
            None,
            &lumina_video_core::capabilities::GpuSelection {
                pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
                masked: wgpu::Features::empty(),
            },
        )
        .map(|(adapter, device, queue)| glass_bench_render::Gpu {
            instance,
            adapter,
            device,
            queue,
        })
        .expect("gpu"),
    );
    println!("adapter {}", gpu.adapter_name());
    let mut stage = Stage::with_gpu(gpu.clone()).expect("stage");
    let mut app = App::with_data(Data::new(registry));
    app.load_saved_settings_from(&dir);
    app.use_lumina(gpu.clone(), &mut stage);
    let read = lumina_video_core::display_probe::read_window_display(
        std::path::Path::new("/sys/class/drm"),
        Some(&monitor),
    );
    println!("display read {read:?}");
    app.set_hdr_env(HdrEnv {
        display: read
            .as_ref()
            .map(|r| tv_core::hdr::DisplayHdr::from_edid(r.1.as_ref())),
        link: Some(tv_core::hdr::HdrLink::Rgb10),
        kind: tv_core::hdr::DisplayKind::Monitor,
        peak_nits: read.as_ref().and_then(|r| r.1?.max_nits),
        display_name: None,
        link_text: None,
        surface: Some(lumina_video_core::playback_plan::SurfaceOffer {
            hdr: lumina_video_core::display_probe::SurfaceHdr {
                pq: true,
                hlg: true,
                scrgb: false,
            },
            formats: vec!["Rgb10a2Unorm BT2100_PQ".into()],
            output_now: None,
            fullscreen: false,
        }),
        gpu: Some(lumina_video_core::capabilities::gpu_caps(
            &gpu.adapter,
            &gpu.device,
        )),
        output_ramp: tv_app::display_cli::colour_ramp(
            std::path::Path::new(tv_app::display_cli::DRI_DIR),
            &monitor,
        ),
    });
    app.start_playback_for_scene(id);
    let started = Instant::now();
    let mut last_hdr: Option<bool> = None;
    let mut last_print = Instant::now() - Duration::from_secs(5);
    while started.elapsed().as_secs_f64() < secs {
        app.step(1.0 / 60.0);
        let peak = app.hdr_output_peak_nits();
        let want = peak.is_some();
        if last_hdr != Some(want) {
            println!(
                "window hdr output {} ({:?}, peak {:?} nits) after {:.1} s",
                if want { "on" } else { "off" },
                app.hdr_decision().0,
                peak,
                started.elapsed().as_secs_f64()
            );
            last_hdr = Some(want);
        }
        if last_print.elapsed() > Duration::from_secs(2) {
            last_print = Instant::now();
            let r = app.playback.player.reading();
            let c = app.playback.player.counters();
            println!(
                "t={:.1} frames={} fps={:?} dropped={:?} colour={:?} decision={:?} decoder={:?}",
                started.elapsed().as_secs_f64(),
                c.frames_decoded,
                r.fps,
                r.dropped_frames,
                app.playback.player_colour(),
                app.hdr_decision().0,
                r.decoder.as_ref().map(|d| (&d.element, &d.reason)),
            );
            if let Some(h) = &r.audio_health {
                println!("audio rows {:?}", h.rows());
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    println!(
        "frame format {:?}",
        app.playback.player.reading().decoder.map(|d| d.attempts)
    );
    app.playback.stop(&app.env.data);
}
