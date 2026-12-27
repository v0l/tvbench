use glass_bench_core::focus::{InputConfig, Key, KeyEvent, KeyState};
use glass_bench_core::geom::Rect;
use glass_bench_core::idle::IdleClock;
use glass_bench_render::{Painter, Quality};
use tv_core::media::{MediaId, MediaItem};

use crate::data::{Data, default_registry};
use crate::home_load::HomeLoader;
use crate::layout::Layout;
use crate::playback::Playback;
use crate::screensaver::Screensaver;
use crate::stage::Stage;
use crate::ui;
use crate::view_details::DetailsView;
use crate::view_home::{HomeView, Outcome, SourceCmd};
use crate::view_library::{Library, LibraryView};
use crate::view_search::SearchView;
use crate::view_settings::{Settings, SettingsView};
use crate::view_setup::SetupView;
use crate::view_sources::SourceFlow;

mod controls_list;
mod geometry;
mod overlays;
mod player_pointer;
mod pointer_input;
mod pointer_pick;
mod remote;
mod shell;
mod surfaces;

pub use remote::RemoteLink;

pub struct Env {
    pub remote: Option<RemoteLink>,
    pub data: Data,
    pub settings: Settings,
    pub layout: Layout,
    pub screen: crate::layout::ScreenFacts,
    pub updates: crate::updates::UpdateCheck,
    #[cfg(feature = "os")]
    pub os_updates: crate::os_updates::OsUpdates,
    #[cfg(feature = "os")]
    pub cec: crate::cec_link::CecLink,
    #[cfg(feature = "os")]
    pub power: Option<crate::power_health::PowerHealth>,
    #[cfg(feature = "os")]
    pub ssh: Option<tv_core::ssh_switch::SshSwitch>,
    pub from_phone: bool,
    pub ladder: glass_bench_render::governor::Ladder,
    pub audio: crate::audio_control::AudioControl,
    pub network: tv_core::network::NetworkStatus,
    pub network_state: tv_core::network::NetworkState,
    #[cfg(feature = "os")]
    pub net_backend: std::sync::Arc<dyn tv_core::netstatus::NetBackend>,
    pub caps: tv_core::outlook::DecoderCaps,
    pub display: tv_core::outlook::DisplayFacts,
    pub hdr: crate::controls::HdrEnv,
    pub choices: std::collections::HashMap<MediaId, tv_core::outlook::Choice>,
    pub guide_view: crate::guide_worker::GuideView,
    pub metadata_view: crate::metadata_runner::WorkerView,
}

enum Page {
    Home(Box<HomeView>),
    Search(Box<SearchView>),
    Settings(Box<SettingsView>),
    Library(Box<LibraryView>),
    Live(Box<crate::view_live::LiveView>),
}

type Finished = (
    Vec<crate::data::HomeRow>,
    Vec<String>,
    bool,
    Vec<(String, tv_core::provider::ProviderError)>,
);

const BANNER_SECS: f32 = 3.0;
const METADATA_OFFER_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
struct SimpleSettings {
    render_scale: Option<f32>,
    reduced: bool,
    high_contrast: bool,
    key_hints: bool,
    debug_overlay: bool,
    scroll_anchor: f32,
    quality: &'static str,
    overscan: u32,
    screensaver: usize,
    style: String,
    refresh_match: tv_core::refresh::Match,
}

impl SimpleSettings {
    fn of(s: &crate::view_settings::Settings) -> SimpleSettings {
        SimpleSettings {
            render_scale: s.render_scale,
            reduced: s.reduced,
            high_contrast: s.high_contrast,
            key_hints: s.key_hints,
            debug_overlay: s.debug_overlay,
            scroll_anchor: s.scroll_anchor,
            quality: crate::view_settings::quality_key(s.quality),
            overscan: s.overscan,
            screensaver: s.screensaver,
            style: s.style.clone(),
            refresh_match: s.refresh_match,
        }
    }

    fn entries(&self) -> Vec<(&'static str, serde_json::Value)> {
        use serde_json::json;
        vec![
            ("render_scale", json!(self.render_scale)),
            ("reduced_motion", json!(self.reduced)),
            ("high_contrast", json!(self.high_contrast)),
            ("key_hints", json!(self.key_hints)),
            ("debug_overlay", json!(self.debug_overlay)),
            ("scroll_anchor", json!(self.scroll_anchor)),
            ("quality", json!(self.quality)),
            ("safe_area", json!(self.overscan)),
            ("screensaver", json!(self.screensaver)),
            ("style", json!(self.style)),
            ("refresh_match", json!(self.refresh_match)),
        ]
    }
}
const TOAST_SECS: f32 = 1.8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOpened {
    pub id: String,
    pub plan: String,
    pub backend: &'static str,
    pub transponders: usize,
}

pub fn scan_job_for(
    entry: &tv_core::registry::ProviderEntry,
) -> Result<crate::view_scan::ScanJob, String> {
    if entry.options.get("backend").map(String::as_str) == Some("hdhomerun") {
        return Err(
            "An HDHomeRun keeps its own channels. Use Rescan on the device in its source settings"
                .into(),
        );
    }
    let (backend, plan, table) = tv_providers::tuner::connector::scan_inputs(
        entry.url.as_deref().unwrap_or(""),
        &entry.options,
    )?;
    Ok(crate::view_scan::ScanJob {
        id: entry.id.clone(),
        plan,
        backend,
        table,
        timing: tv_providers::tuner::scan::Collect::default(),
    })
}

fn toast_config() -> glass_bench_ui::ToastConfig {
    glass_bench_ui::ToastConfig {
        max_visible: 1,
        duration: TOAST_SECS,
        max_lines: 6,
        ..Default::default()
    }
}

fn new_toasts(reduced: bool) -> glass_bench_ui::ToastStack {
    glass_bench_ui::ToastStack::new(
        &ui::skin().theme.with_reduced_motion(reduced),
        toast_config(),
    )
}

pub struct App {
    pub env: Env,
    pub wall_clock: Box<dyn Fn() -> String + Send>,
    idle: IdleClock,
    pub idle_override: Option<f32>,
    saver: Option<Screensaver>,
    screen: Page,
    shell: shell::Shell,
    setup: Option<Box<SetupView>>,
    sources: Option<Box<SourceFlow>>,
    scan_opened: Option<ScanOpened>,
    network_view: Option<Box<crate::view_network::NetworkView>>,
    pub book: tv_core::sources::Book,
    home_load: Option<HomeLoader>,
    saved_focus: Option<(glass_bench_core::focus::Focus, Option<(usize, usize)>)>,
    sources_failing: bool,
    details: Vec<DetailsView>,
    panel: Option<Box<dyn crate::panel::Panel>>,
    zap_list: Vec<crate::data::LiveEntry>,
    zap_job: Option<crate::jobs::Job<Vec<crate::data::LiveEntry>>>,
    zap_pending: Option<i32>,
    zap_calls: Vec<i32>,
    banner_age: f32,
    playing_guide: crate::playing_guide::PlayingGuide,
    epoch_clock: Box<dyn Fn() -> i64 + Send>,
    underlay_hide: Option<(usize, usize)>,
    toast: glass_bench_ui::ToastStack,
    toast_shown: Option<String>,
    preplay_toast: Option<(MediaId, crate::jobs::Job<crate::data::Preplay>)>,
    keys: KeyState,
    now: f32,
    last_dt: f32,
    pub playing: Option<MediaId>,
    pub playback: Playback,
    planner: crate::playback_options::Planner,
    pub controls: crate::controls::Controls,
    pub pause_card: bool,
    pub player_hits: crate::overlay_view::PlayerHits,
    video_live: bool,
    pub video_backdrop: Option<(glass_bench_render::TextureId, (u32, u32))>,
    lumina: bool,
    persist_dir: Option<std::path::PathBuf>,
    quality_pinned_for_run: bool,
    saved_simple: Option<SimpleSettings>,
    pub debug_osd: crate::debug_osd::DebugOsd,
    ladder_sig: (&'static str, usize, bool, bool, (u32, u32)),
    paint_size: (u32, u32),
    pub render_scale_override: Option<f32>,
    pub quit: bool,
    input: glass_bench_core::input::Input,
    clipboard: Box<dyn crate::clipboard::Clipboard>,
    opener: crate::open_url::Opener,
    hint_age: f32,
    focus_logged: Option<(&'static str, usize, usize)>,
    remote_names: Option<crate::webos_input::Hints>,
    scroll_age: f32,
    hover_guard: crate::hover_guard::HoverGuard,
    drag_field: bool,
    ime_show: bool,
    back_hit: Option<Rect>,
    fullscreen_toggle: bool,
    video_layer: Option<crate::lumina_player::LuminaLayer>,
    hold_overlays: bool,
    pub catalogue: tv_core::apps::Catalogue,
    pub launcher: Box<dyn crate::launch_app::AppLauncher>,
    pub opened_settings_for: Option<String>,
    audio_poll: f32,
    net: tv_core::network::NetworkMonitor,
    net_backoff: tv_core::retry::Backoff,
    pub guide: crate::guide_worker::GuideWorker,
    pub metadata: Option<crate::metadata_runner::MetadataRunner>,
    metadata_offer: tv_core::retry::Backoff,
    metadata_clock: std::time::Duration,
    metadata_offered: usize,
    metadata_details_offered: Option<MediaId>,
    last_hdr_logged: Option<tv_core::hdr::HdrDecision>,
    followed_monitor: Option<Option<String>>,
}

impl App {
    pub fn new() -> App {
        App::with_data(Data::new(default_registry()))
    }

    pub fn stress() -> App {
        App::with_data(Data::new(crate::data::stress_registry()))
    }

    pub fn open_tab(&mut self, i: usize) {
        self.details.clear();
        self.set_hide(None);
        self.switch_tab(i);
        self.focus_content();
        if let Page::Settings(s) = &mut self.screen {
            s.enter_rows_now(&mut self.env);
        }
    }

    pub fn open_details(&mut self, id: &MediaId) {
        let from = Rect::new(self.env.layout.w * 0.5 - 100.0, 400.0, 200.0, 300.0);
        let ctx = tv_core::provider::Ctx::default();
        let result = self
            .env
            .data
            .details_blocking(&ctx, id)
            .map_err(|e| format!("{e:?}"));
        let item = match &result {
            Ok(d) => d.item.clone(),
            Err(_) => return,
        };
        self.details
            .push(DetailsView::with_result(item, result, from, &self.env));
    }

    pub fn search_for(&mut self, q: &str) {
        self.open_tab(0);
        self.type_text(q);
    }

    pub fn from_config() -> App {
        let started = std::time::Instant::now();
        let mut app = App::from_config_inner();
        if let Some(problem) = crate::config_access::problem(&crate::config::config_dir()) {
            app.report_config_problem(&problem);
        }
        for report in tv_core::store::take_import_reports(&crate::config::config_dir()) {
            log::info!("{}", report.line());
        }
        log::info!("config ready in {:?}", started.elapsed());
        let caps = &app.env.caps;
        log::info!(
            "decoder candidates: {} (probe known {}, {} measured)",
            if caps.hardware.is_empty() {
                "software only".to_string()
            } else {
                let mut codecs: Vec<&str> =
                    caps.hardware.iter().map(|c| c.codec.as_str()).collect();
                codecs.sort_unstable();
                codecs.dedup();
                codecs.join(", ")
            },
            caps.known,
            caps.measured.len()
        );
        log::info!(
            "boots to {} ({}, {} failed)",
            if app.in_setup() {
                "setup"
            } else {
                app.screen_name()
            },
            tv_core::count::counted(app.env.data.registry.providers().len(), "source"),
            app.env.data.failures.len()
        );
        app
    }

    fn from_config_inner() -> App {
        if crate::setup_boot::needed() {
            let mut app = App::new();
            app.use_config_dir_for_sources();
            let (runner, factory) = crate::setup_boot::production_parts();
            app.begin_setup(runner, factory);
            return app;
        }
        let (registry, failures) = crate::data::registry_from_config_dir();
        let mut data = Data::new(registry);
        data.failures = failures;
        let mut app = App::with_data(data);
        app.catalogue = crate::launch_app::load_catalogue();
        app.launcher = Box::new(crate::launch_app::SystemLauncher);
        app.load_saved_settings();
        app.use_system_audio();
        app.use_config_dir_for_sources();
        if let Some(e) = crate::data::metadata_enricher(&crate::config::config_dir()) {
            let images = std::sync::Arc::new(crate::metadata_runner::DiskImages::new(
                crate::images::default_cache_dir(),
            ));
            app.start_metadata(e, images);
        }
        app.env.updates = crate::updates::UpdateCheck::from_dir(&crate::config::config_dir());
        if let (Some(dir), Some(feed)) = (
            crate::webos_update::data_dir(),
            crate::webos_update::default_feed(),
        ) {
            app.env.updates = crate::updates::UpdateCheck::webos(
                feed,
                dir,
                std::sync::Arc::new(crate::webos_update::HttpFetch),
                std::sync::Arc::new(crate::webos_update::LunaInstaller),
            );
        }
        #[cfg(feature = "os")]
        {
            app.env.os_updates = crate::os_updates::OsUpdates::from_env();
            app.env.cec = crate::cec_link::CecLink::from_env();
            app.env.power = Some(crate::power_health::PowerHealth::system());
            app.env.ssh = tv_core::ssh_switch::SshSwitch::from_env();
            if let Some(ssh) = &app.env.ssh {
                log::info!("ssh switch {:?}", ssh.read());
            }
            app.env.net_backend = std::sync::Arc::new(tv_core::netsys::SystemBackend::system());
        }
        app.net = if tv_providers::lan_sweep::sandboxed() {
            tv_core::network::NetworkMonitor::new(Box::new(tv_providers::lan_sweep::RoutedProbe))
        } else {
            tv_core::network::NetworkMonitor::new(Box::new(tv_core::network::LinuxProbe::system()))
        };
        app.env.caps = crate::platform::probe();
        app.toast_config_problem();
        app
    }

    pub fn report_config_problem(&mut self, problem: &crate::config_access::ConfigDirProblem) {
        let text = problem.message();
        log::error!("{text}");
        self.toast = new_toasts(self.env.settings.reduced);
        self.toast
            .push(glass_bench_ui::ToastSpec::new(text.clone()).duration(86_400.0));
        self.toast_shown = Some(text);
    }

    fn toast_config_problem(&mut self) {
        let message = self
            .env
            .data
            .failures
            .iter()
            .find_map(|(id, e)| (id == tv_core::sources::manage::FILE).then(|| e.to_string()));
        if let Some(m) = message {
            self.toast(&m);
        }
    }

    pub fn begin_setup(
        &mut self,
        runner: tv_core::setup::Runner,
        factory: tv_core::setup::machine::EditorFactory,
    ) {
        self.home_load = None;
        self.setup = Some(Box::new(SetupView::new(runner, factory)));
    }

    pub fn in_setup(&self) -> bool {
        self.setup.is_some()
    }

    pub fn setup_screen(&self) -> Option<&tv_core::setup::Screen> {
        self.setup.as_ref().map(|s| &s.setup.screen)
    }

    pub fn setup_editor(&self) -> Option<&tv_core::sources::Editor> {
        self.setup.as_ref().and_then(|s| s.setup.editor())
    }

    pub fn setup_editor_mut(&mut self) -> Option<&mut tv_core::sources::Editor> {
        self.setup.as_mut().and_then(|s| s.setup.editor_mut())
    }

    pub fn setup_submit(&mut self) {
        if let Some(s) = &mut self.setup {
            s.handle(tv_core::setup::Event::Submit);
        }
    }

    fn finish_setup(&mut self) {
        let scan = self.setup.as_mut().and_then(|s| s.setup.scan_after.take());
        self.setup = None;
        let (registry, failures) = crate::data::registry_from_config_dir();
        let mut data = Data::new(registry);
        data.failures = failures;
        self.env.data = data;
        self.use_config_dir_for_sources();
        self.load_saved_settings();
        self.screen = Page::Home(Box::new(HomeView::loading()));
        self.home_load = Some(HomeLoader::start(&self.env.data));
        if let Some(id) = scan {
            self.open_scan_for_entry(Some(&id));
        }
    }

    pub fn with_data(data: Data) -> App {
        let env = Env {
            remote: None,
            data,
            settings: Settings::default(),
            layout: Layout::design(),
            screen: Default::default(),
            updates: crate::updates::UpdateCheck::new(None),
            #[cfg(feature = "os")]
            os_updates: crate::os_updates::OsUpdates::absent(),
            #[cfg(feature = "os")]
            cec: crate::cec_link::CecLink::new(None),
            #[cfg(feature = "os")]
            power: None,
            #[cfg(feature = "os")]
            ssh: None,
            from_phone: false,
            ladder: glass_bench_render::governor::Ladder::new(
                Quality::from_env_var("TVBENCH_QUALITY").unwrap_or(Quality::High),
            ),
            audio: crate::audio_control::AudioControl::empty(),
            network: tv_core::network::NetworkStatus::Up,
            network_state: tv_core::network::NetworkState::up(),
            #[cfg(feature = "os")]
            net_backend: std::sync::Arc::new(tv_core::netfake::FakeBackend::pi()),
            caps: tv_core::outlook::DecoderCaps::default(),
            display: tv_core::outlook::DisplayFacts::default(),
            hdr: crate::controls::HdrEnv::default(),
            choices: std::collections::HashMap::new(),
            guide_view: crate::guide_worker::GuideView::default(),
            metadata_view: crate::metadata_runner::WorkerView::default(),
        };
        let net_backoff = tv_core::retry::Backoff::new(env.data.timeout);
        let book = tv_core::sources::Book::in_memory(
            env.data.registry.to_config(),
            std::sync::Arc::new(tv_core::registry::MemoryCredentials::default()),
        );
        let loader = HomeLoader::start(&env.data);
        let idle_override = std::env::var("TVBENCH_SCREENSAVER_SECS")
            .ok()
            .and_then(|v| v.parse::<f32>().ok());
        let mut env = env;
        env.settings.screensaver = 2;
        App {
            env,
            wall_clock: Box::new(ui::wall_clock_text),
            idle_override,
            idle: IdleClock::new(idle_override.unwrap_or(300.0)),
            saver: None,
            screen: Page::Home(Box::new(HomeView::loading())),
            shell: shell::Shell::new(),
            setup: None,
            sources: None,
            scan_opened: None,
            network_view: None,
            book,
            home_load: Some(loader),
            saved_focus: None,
            sources_failing: false,
            details: Vec::new(),
            panel: None,
            planner: crate::playback_options::planner_for(None, None),
            zap_list: Vec::new(),
            zap_job: None,
            zap_pending: None,
            zap_calls: Vec::new(),
            banner_age: 99.0,
            playing_guide: Default::default(),
            epoch_clock: Box::new(crate::view_details::now_secs),
            underlay_hide: None,
            toast: new_toasts(false),
            toast_shown: None,
            preplay_toast: None,
            keys: KeyState::new(InputConfig::default()),
            now: 0.0,
            last_dt: 0.0,
            playing: None,
            playback: Playback::new(Box::new(crate::player::FakePlayer::default())),
            controls: crate::controls::Controls::new(crate::controls::Prefs::default()),
            pause_card: true,
            player_hits: crate::overlay_view::PlayerHits::default(),
            video_live: false,
            video_backdrop: None,
            lumina: false,
            persist_dir: None,
            quality_pinned_for_run: false,
            saved_simple: None,
            debug_osd: crate::debug_osd::DebugOsd::shown_from_start(
                std::env::var("TVBENCH_STATS").is_ok(),
            ),
            ladder_sig: ("home", 0, false, false, (0, 0)),
            paint_size: (0, 0),
            render_scale_override: None,
            quit: false,
            input: glass_bench_core::input::Input::new(std::env::var("TVBENCH_KIOSK").is_ok()),
            clipboard: Box::new(crate::clipboard::MemoryClipboard::default()),
            opener: crate::open_url::none,
            hint_age: 99.0,
            focus_logged: None,
            remote_names: None,
            scroll_age: 99.0,
            hover_guard: crate::hover_guard::HoverGuard::default(),
            drag_field: false,
            ime_show: false,
            back_hit: None,
            fullscreen_toggle: false,
            video_layer: None,
            hold_overlays: false,
            catalogue: tv_core::apps::Catalogue::builtin(),
            launcher: Box::new(crate::launch_app::FakeLauncher::default()),
            opened_settings_for: None,
            audio_poll: 0.0,
            net: tv_core::network::NetworkMonitor::always_up(),
            net_backoff,
            guide: crate::guide_worker::GuideWorker::default(),
            metadata: None,
            metadata_offer: tv_core::retry::Backoff::new(METADATA_OFFER_EVERY),
            metadata_clock: std::time::Duration::ZERO,
            metadata_offered: 0,
            metadata_details_offered: None,
            last_hdr_logged: None,
            followed_monitor: None,
        }
    }

    pub fn audio_changed(&mut self) {
        self.controls.volume = self.env.audio.settings.volume;
        self.controls.muted = self.env.audio.settings.mute;
        self.env.audio.save();
        if let Some(msg) = self.env.audio.refresh() {
            self.toast(&msg);
        }
        self.env.audio.apply(&mut *self.playback.player);
        self.env.audio.read_ability();
    }

    pub(crate) fn adopt_player_volume_now(&mut self) {
        self.adopt_player_volume();
    }

    fn adopt_player_volume(&mut self) {
        let s = &mut self.env.audio.settings;
        if s.volume != self.controls.volume || s.mute != self.controls.muted {
            s.volume = self.controls.volume;
            s.mute = self.controls.muted;
            self.env.audio.save();
        }
    }

    fn poll_audio_outputs(&mut self, dt: f32) {
        if let Some(r) = self.env.audio.poll_test() {
            match r {
                Ok(()) => self.toast("You should hear a tone"),
                Err(e) => self.toast(&format!("The output did not open: {e}")),
            }
        }
        self.env.audio.poll_ability();
        self.audio_poll += dt;
        if self.audio_poll < 2.0 {
            return;
        }
        self.audio_poll = 0.0;
        let before = self
            .env
            .audio
            .resolved
            .output
            .as_ref()
            .map(|o| o.id.clone());
        if let Some(msg) = self.env.audio.refresh() {
            self.toast(&msg);
        }
        let after = self
            .env
            .audio
            .resolved
            .output
            .as_ref()
            .map(|o| o.id.clone());
        if before != after {
            self.env.audio.apply(&mut *self.playback.player);
            self.env.audio.read_ability();
        }
    }

    pub fn use_system_audio(&mut self) {
        let reader = self.env.audio.reader();
        self.env.audio = crate::audio_control::AudioControl::system();
        self.env.audio.load_from(&crate::config::config_dir());
        self.controls.volume = self.env.audio.settings.volume;
        self.controls.muted = self.env.audio.settings.mute;
        if let Some(n) = self.env.audio.notice.clone() {
            self.toast(&n);
        }
        self.env.audio.apply(&mut *self.playback.player);
        self.env.audio.use_reader(reader);
    }

    pub fn use_system_clipboard(&mut self) {
        self.clipboard = Box::new(crate::clipboard::system());
        self.opener = crate::open_url::system;
    }

    pub fn saver_active(&self) -> bool {
        self.saver.is_some()
    }

    pub fn saver_index(&self) -> Option<usize> {
        self.saver.as_ref().map(|s| s.index())
    }

    pub fn wake_sources(
        &self,
        images_in_flight: usize,
        external_event: bool,
    ) -> crate::wake::Sources {
        crate::wake::Sources {
            recent_input: self.idle.idle_for() < crate::wake::INPUT_ACTIVE_SECS,
            external_event,
            pending_job: self.is_busy()
                || self.zap_job.is_some()
                || self.preplay_toast.is_some()
                || self.playback.is_resolving()
                || self.playback.is_switching()
                || self.playback.extras_pending(),
            image_in_flight: images_in_flight > 0,
            player_active: self.playback.is_active(),
            toast: !self.toast.is_empty(),
            screensaver: self.saver.is_some(),
            overlay_flow: self.setup.is_some()
                || self.sources.is_some()
                || self.network_open()
                || self.panel.is_some(),
        }
    }

    pub fn frame_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(self.env.ladder.interval_ms().max(1.0) / 1000.0)
    }

    pub fn idle_secs(&self) -> f32 {
        self.idle.idle_for()
    }

    fn wake(&mut self) -> bool {
        self.idle.activity();
        self.saver.take().is_some()
    }

    fn idle_activity(&mut self) {
        self.wake();
    }

    fn setup_active(&self) -> bool {
        self.setup.is_some()
            || self.sources.is_some()
            || self.network_open()
            || self.panel.is_some()
    }

    pub fn network_open(&self) -> bool {
        self.network_view.is_some()
    }

    #[cfg(feature = "os")]
    pub fn open_power_menu(&mut self) {
        if self.setup.is_some() || self.sources.is_some() || self.network_view.is_some() {
            return;
        }
        if self.panel_modal() {
            return;
        }
        self.wake();
        log::info!("panel power opened");
        self.panel = Some(Box::new(crate::view_power::PowerView::new()));
    }

    #[cfg(feature = "os")]
    pub fn open_power_menu_at(&mut self, dir: std::path::PathBuf) {
        self.panel = Some(Box::new(crate::view_power::PowerView::at(dir)));
    }

    pub fn panel_modal(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.modal())
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_some()
    }

    pub fn panel_rows(&self) -> Vec<crate::panel::PanelRow> {
        self.panel.as_ref().map(|p| p.rows()).unwrap_or_default()
    }

    pub fn panel_scan_code_rect(&self) -> Option<glass_bench_core::geom::Rect> {
        let r = self.panel.as_ref().and_then(|p| p.scan_code_rect())?;
        let k = self.env.layout.scale;
        Some(glass_bench_core::geom::Rect::new(
            r.x * k,
            r.y * k,
            r.w * k,
            r.h * k,
        ))
    }

    pub fn panel_question(&self) -> Option<String> {
        self.panel.as_ref()?.question()
    }

    pub fn panel_selected(&self) -> usize {
        self.panel.as_ref().map(|p| p.selected()).unwrap_or(0)
    }

    pub fn open_channels(&mut self) {
        self.apply(Outcome::OpenChannels);
    }

    pub fn open_scan_with(&mut self, job: crate::view_scan::ScanJob) {
        self.scan_opened = Some(ScanOpened {
            id: job.id.clone(),
            plan: job.plan.clone(),
            backend: job.backend.kind(),
            transponders: job.table.len(),
        });
        self.panel = Some(Box::new(crate::view_scan::ScanScreen::new(job)));
    }

    pub fn scan_opened(&self) -> Option<&ScanOpened> {
        self.scan_opened.as_ref()
    }

    pub fn open_scan_showing(&mut self, view: tv_providers::tuner::connector::ScanView) {
        self.panel = Some(Box::new(crate::view_scan::ScanScreen::showing(
            view, "sat", "plan",
        )));
    }

    pub fn open_scan_for_entry(&mut self, id: Option<&str>) {
        let Some(e) = self
            .env
            .data
            .registry
            .configured()
            .iter()
            .find(|e| e.kind == "tuner" && id.is_none_or(|id| e.id == id))
            .cloned()
        else {
            self.toast("Add a tuner first");
            return;
        };
        match scan_job_for(&e) {
            Ok(job) => self.open_scan_with(job),
            Err(m) => self.toast(&m),
        }
    }

    pub fn open_logs(&mut self) {
        self.apply(Outcome::OpenLogs);
    }

    pub fn open_share(&mut self, discovery: crate::view_share::Discovery) {
        let data = match self.book.dir() {
            Some(dir) => dir.join("share"),
            None => {
                static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                std::env::temp_dir().join(format!(
                    "tvbench-share-{}-{}",
                    std::process::id(),
                    OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ))
            }
        };
        self.panel = Some(Box::new(crate::view_share::ShareView::new(
            crate::view_share::Setup {
                book: self.book.clone(),
                data,
                name: crate::share_cli::machine_name(),
                discovery,
            },
        )));
    }

    pub fn open_about(&mut self, page: crate::view_about::Page) {
        self.apply(Outcome::OpenAbout(page));
    }

    pub fn open_tuner(&mut self) {
        self.apply(Outcome::OpenTuner);
    }

    pub fn open_channels_with(&mut self, entries: Vec<crate::data::LiveEntry>, now: i64) {
        self.screen = Page::Live(Box::new(crate::view_live::LiveView::with_entries(
            entries, now,
        )));
        self.shell.menu_tab = crate::nav::Destination::Live.index();
    }

    pub fn open_live_with_model(&mut self, model: tv_core::epg::EpgModel) {
        self.screen = Page::Live(Box::new(crate::view_live::LiveView::with_model(model)));
        self.shell.menu_tab = crate::nav::Destination::Live.index();
        self.shell.region = Some(crate::nav::Region::Content);
    }

    pub fn live_view(&self) -> Option<&crate::view_live::LiveView> {
        match &self.screen {
            Page::Live(v) => Some(v),
            _ => None,
        }
    }

    pub fn live_view_mut(&mut self) -> Option<&mut crate::view_live::LiveView> {
        match &mut self.screen {
            Page::Live(v) => Some(v),
            _ => None,
        }
    }

    pub fn open_tuner_with(&mut self, groups: Vec<(String, Vec<tv_core::media::FrontendRow>)>) {
        self.panel = Some(Box::new(crate::view_tuner::TunerView::with_groups(groups)));
    }

    pub fn zap_requested(&self) -> Option<i32> {
        self.zap_calls.last().copied()
    }

    pub fn zap(&mut self, step: i32) {
        if !self.playback_is_live() {
            log::info!("channel key ({step:+}) ignored: nothing live is playing");
            return;
        }
        log::info!(
            "channel key ({step:+}): lineup of {}, playing {:?}",
            self.zap_list.len(),
            self.playing.as_ref().map(|id| id.id.as_str())
        );
        self.zap_calls.push(step);
        if self.zap_list.is_empty() {
            if self.zap_job.is_none() {
                self.zap_job = Some(self.env.data.channels_job());
            }
            self.zap_pending = Some(step);
            return;
        }
        self.zap_now(step);
    }

    fn zap_now(&mut self, step: i32) {
        let Some(current) = self.playing.clone() else {
            return;
        };
        if let Some(i) = crate::live::neighbour(&self.zap_list, &current, step) {
            let id = self.zap_list[i].item.id.clone();
            self.controls.reset();
            self.start_playback(id);
        } else {
            log::warn!(
                "channel key: no other channel to go to from {} among {}",
                current.id,
                self.zap_list.len()
            );
        }
    }

    fn tick_zap(&mut self) {
        let Some(job) = &mut self.zap_job else { return };
        match job.poll() {
            Some(list) => {
                self.zap_list = list;
                self.zap_job = None;
                if let Some(step) = self.zap_pending.take() {
                    self.zap_now(step);
                }
            }
            None if !job.is_pending() => {
                self.zap_job = None;
                self.zap_pending = None;
            }
            None => {}
        }
    }

    fn panel_key(&mut self, key: Key) {
        let Some(p) = &mut self.panel else { return };
        p.hits().follow_focus();
        let out = p.press(key, &self.env);
        self.panel_outcome(out);
    }

    pub(crate) fn panel_outcome(&mut self, out: crate::panel::PanelOutcome) {
        match out {
            crate::panel::PanelOutcome::None => {}
            crate::panel::PanelOutcome::Close => {
                log::info!("panel closed");
                self.panel = None
            }
            crate::panel::PanelOutcome::CloseWith(text) => {
                self.panel = None;
                self.toast(&text);
            }
            crate::panel::PanelOutcome::Reload => {
                self.panel = None;
                if let Some(d) = self.details.last_mut() {
                    d.reload(&self.env);
                }
            }
            crate::panel::PanelOutcome::Play(id) => {
                self.panel = None;
                self.controls.reset();
                self.start_playback(id);
            }
            crate::panel::PanelOutcome::Copy(text) => {
                self.clipboard.set(&text);
                self.toast(if text == tv_core::about::DONATE_ADDRESS {
                    "Address copied"
                } else {
                    "Path copied"
                });
            }
            crate::panel::PanelOutcome::OpenUrl(url) => {
                if !(self.opener)(&url) {
                    self.clipboard.set(&url);
                    self.toast("Link copied, there is no browser here");
                }
            }
        }
    }

    pub fn use_config_dir_for_sources(&mut self) {
        self.use_sources_in(crate::config::config_dir());
    }

    pub fn use_sources_in(&mut self, dir: std::path::PathBuf) {
        let creds = tv_core::store::credentials_at(&dir);
        self.book = tv_core::sources::Book::on_disk(dir, creds);
    }

    pub fn share_found_as(&self) -> Option<sharebench::discovery::Found> {
        self.panel.as_ref()?.found_as()
    }

    pub fn share_address(&self) -> Option<std::net::SocketAddr> {
        self.share_found_as()?.addrs.first().copied()
    }

    pub fn network(&self) -> Option<&crate::view_network::NetworkView> {
        self.network_view.as_deref()
    }

    pub fn network_mut(&mut self) -> Option<&mut crate::view_network::NetworkView> {
        self.network_view.as_deref_mut()
    }

    #[cfg(feature = "os")]
    pub fn open_network(&mut self) {
        self.apply(Outcome::OpenNetwork);
    }

    pub fn in_sources(&self) -> bool {
        self.sources.is_some()
    }

    pub fn sources_stage(&self) -> Option<&tv_core::sources::editor::Stage> {
        self.sources.as_ref().map(|s| &s.editor.stage)
    }

    pub fn sources_editor(&self) -> Option<&tv_core::sources::Editor> {
        self.sources.as_ref().map(|s| &s.editor)
    }

    pub fn source_ui(&self) -> Option<&crate::view_sources::SourceUi> {
        match &self.setup {
            Some(s) => s.source_ui(),
            None => self.sources.as_ref().map(|s| s.ui()),
        }
    }

    pub fn open_add_source(&mut self) {
        self.source_command(SourceCmd::Add);
    }

    pub fn sources_submit(&mut self) {
        if let Some(s) = &mut self.sources {
            s.handle(tv_core::sources::editor::Event::Submit);
        }
    }

    pub fn press_test_in_sources(&mut self) {
        if let Some(s) = &mut self.sources {
            s.start_test();
        }
    }

    pub fn sources_editor_mut(&mut self) -> Option<&mut tv_core::sources::Editor> {
        self.sources.as_mut().map(|s| &mut s.editor)
    }
    fn source_command(&mut self, cmd: SourceCmd) {
        let mut book = self.book.clone();
        let result = match &cmd {
            SourceCmd::Add => {
                let flow = SourceFlow::add(&self.env.data.registry, book.clone());
                self.sources = Some(Box::new(flow));
                return;
            }
            SourceCmd::Edit { id, test } => {
                let entry = book
                    .config()
                    .ok()
                    .and_then(|c| c.providers.into_iter().find(|p| &p.id == id));
                match entry
                    .and_then(|e| SourceFlow::edit(&self.env.data.registry, book.clone(), &e))
                {
                    Some(mut flow) => {
                        if *test {
                            flow.start_test();
                        }
                        self.sources = Some(Box::new(flow));
                    }
                    None => self.toast("That source type is not available"),
                }
                return;
            }
            SourceCmd::Toggle(id) => {
                let on = book
                    .config()
                    .ok()
                    .and_then(|c| c.providers.iter().find(|p| &p.id == id).map(|p| p.enabled))
                    .unwrap_or(true);
                book.set_enabled(id, !on)
            }
            SourceCmd::Up(id) => book.move_up(id),
            SourceCmd::Remove(id) => book.remove(id),
        };
        match result {
            Ok(_) => self.sources_changed(Some(match cmd {
                SourceCmd::Toggle(_) => "Source updated",
                SourceCmd::Up(_) => "Source moved up",
                _ => "Source removed",
            })),
            Err(e) => self.toast(&e),
        }
    }

    #[cfg(feature = "os")]
    fn sync_restart_row(&mut self) {
        let Page::Settings(old) = &self.screen else {
            return;
        };
        if old.shows_restart() == self.env.os_updates.reboot_required() {
            return;
        }
        let mut s = SettingsView::new(&self.env);
        s.open(true);
        s.carry_over(old, &mut self.env);
        self.screen = Page::Settings(Box::new(s));
    }

    pub fn failure_text(&self) -> String {
        self.toast_text().unwrap_or_default().to_string()
    }

    pub fn show_toast(&mut self, text: &str) {
        self.toast(text);
    }

    fn toast(&mut self, text: &str) {
        self.toast = new_toasts(self.env.settings.reduced);
        self.toast.say(text);
        self.toast_shown = Some(text.to_string());
    }

    fn sources_changed(&mut self, message: Option<&str>) {
        match self.book.config() {
            Ok(cfg) => {
                let creds = self.book.credentials();
                let failures = self.env.data.registry.build(&cfg, &*creds);
                self.env.data.failures = failures;
            }
            Err(e) => {
                self.toast(&e);
                return;
            }
        }
        if let Page::Settings(old) = &self.screen {
            let mut s = SettingsView::new(&self.env);
            s.open(true);
            s.carry_over(old, &mut self.env);
            self.screen = Page::Settings(Box::new(s));
        }
        if let Some(m) = message {
            self.toast(m);
        }
        self.reload_home();
    }

    fn finish_sources(&mut self) {
        let Some(flow) = &self.sources else { return };
        let Some(outcome) = flow.finished() else {
            return;
        };
        self.sources = None;
        match outcome {
            tv_core::sources::editor::Outcome::Saved { id } => {
                self.sources_changed(Some(&format!("Saved {id}")))
            }
            tv_core::sources::editor::Outcome::Scan { id } => {
                self.sources_changed(None);
                self.open_scan_for_entry(Some(&id));
            }
            _ => {}
        }
    }

    fn start_saver(&mut self) {
        let mut items: Vec<tv_core::media::MediaItem> = Vec::new();
        if let Page::Home(h) = &self.screen {
            for r in &h.rows {
                if let crate::data::RowState::Ready(v) = &r.state {
                    for b in v {
                        if !items.iter().any(|i| i.id == b.item.id) {
                            items.push(b.item.clone());
                        }
                    }
                }
            }
        }
        if items.is_empty() {
            self.idle.activity();
            return;
        }
        items.truncate(12);
        self.saver = Some(Screensaver::new(items, self.env.settings.reduced));
    }

    pub fn key_down(&mut self, key: Key) {
        if self.wake() {
            return;
        }
        for ev in self.keys.down(key, self.now) {
            self.dispatch(ev);
        }
    }

    pub fn key_up(&mut self, key: Key) {
        self.idle.activity();
        for ev in self.keys.up(key) {
            self.dispatch(ev);
        }
    }

    pub fn back_pressed(&mut self) {
        if self.wake() {
            return;
        }
        self.go_back();
    }

    pub(crate) fn go_back(&mut self) {
        log::debug!("back on {}", self.screen_name());
        let mut nav = glass_bench_core::nav::NavStack::new(());
        let mut text = glass_bench_core::text_focus::TextFocus::new();
        let (_, pending) =
            self.with_back_top(|l| glass_bench_core::router::back(l, &mut nav, &mut text));
        self.finish(pending);
    }

    pub fn press(&mut self, key: Key) {
        log::trace!("key {key:?}");
        self.key_down(key);
        self.key_up(key);
    }

    pub fn type_text(&mut self, text: &str) {
        self.wake();
        self.apply_edit(glass_bench_core::text_field::Edit::Insert(text.to_string()));
    }

    pub fn backspace(&mut self) {
        self.apply_edit(glass_bench_core::text_field::Edit::Backspace { word: false });
    }

    fn network_in_text_entry(&self) -> bool {
        self.network_view
            .as_ref()
            .is_some_and(|s| s.in_text_entry())
    }

    pub fn in_search(&self) -> bool {
        matches!(self.screen, Page::Search(_))
            || self.setup.as_ref().is_some_and(|s| s.in_text_entry())
            || self.sources.as_ref().is_some_and(|s| s.in_text_entry())
            || self.network_in_text_entry()
            || self.panel.as_ref().is_some_and(|p| p.keyboard().is_some())
    }

    fn dispatch(&mut self, ev: KeyEvent) {
        let key = match ev {
            KeyEvent::Press(k) => k,
            KeyEvent::LongSelect => {
                if self.details.is_empty()
                    && !self.playback.is_active()
                    && self.panel.is_none()
                    && self.setup.is_none()
                    && self.sources.is_none()
                    && !self.network_open()
                    && self.shell.region != Some(crate::nav::Region::Menu)
                {
                    match &mut self.screen {
                        Page::Live(v) => {
                            v.toggle_favourite(&self.env);
                        }
                        Page::Library(v) => {
                            if let Some(msg) = v.phone_toggle_favourite(&self.env) {
                                self.toast(msg);
                            }
                        }
                        _ => {}
                    }
                }
                return;
            }
        };
        if key == Key::Back {
            self.go_back();
            return;
        }
        if self.playback.is_active() && !self.panel_modal() {
            self.playback_key(key);
            return;
        }
        if let Some(s) = &mut self.setup {
            s.press(key);
            return;
        }
        if let Some(s) = &mut self.sources {
            s.press(key);
            return;
        }
        if let Some(n) = &mut self.network_view {
            n.press(key, &self.env);
            return;
        }
        if self.panel.is_some() {
            self.panel_key(key);
            return;
        }
        if self.details.is_empty() && self.shell.region == Some(crate::nav::Region::Menu) {
            self.menu_key(key);
            return;
        }
        let out = if let Some(d) = self.details.last_mut() {
            d.press_key(key, &mut self.env)
        } else {
            match &mut self.screen {
                Page::Home(h) => h.press_key(key, &mut self.env),
                Page::Search(s) => s.press_key(key, &mut self.env),
                Page::Settings(s) => s.press_key(key, &mut self.env),
                Page::Library(s) => s.press_key(key, &mut self.env),
                Page::Live(s) => s.press_key(key, &mut self.env),
            }
        };
        self.apply(out);
    }

    fn apply(&mut self, out: Outcome) {
        self.apply_outcome(out);
        self.persist_simple_settings();
    }

    fn persist_simple_settings(&mut self) {
        let Some(dir) = self.persist_dir.clone() else {
            return;
        };
        let now = SimpleSettings::of(&self.env.settings);
        if self.saved_simple.as_ref() == Some(&now) {
            return;
        }
        let before = self.saved_simple.as_ref().map(SimpleSettings::entries);
        for (i, (name, value)) in now.entries().iter().enumerate() {
            let unchanged = before.as_ref().is_some_and(|b| b[i].1 == *value);
            if unchanged || (*name == "quality" && self.quality_pinned_for_run) {
                continue;
            }
            let _ = tv_core::store::save_setting(&dir, name, value);
        }
        self.saved_simple = Some(now);
    }

    fn apply_outcome(&mut self, out: Outcome) {
        match out {
            Outcome::None => {}
            Outcome::OpenDetails { item, from, slot } => {
                let from = if from.w <= 0.0 {
                    let lay = &self.env.layout;
                    Rect::new(lay.w * 0.5 - 100.0, lay.h * 0.5 - 150.0, 200.0, 300.0)
                } else {
                    from
                };
                self.env.audio.read_ability();
                let view = DetailsView::new(*item, from, &self.env);
                if self.details.is_empty() {
                    self.underlay_hide = Some(slot);
                    self.set_hide(Some(slot));
                }
                self.details.push(view);
                log::info!("details pushed, depth {}", self.details.len());
            }
            Outcome::Go(to) => {
                self.switch_tab(to.index());
                self.focus_content();
                self.shell.jump_from = Some(shell::JumpOrigin::Home);
            }
            Outcome::FocusMenu => {
                if self.details.is_empty() {
                    self.focus_menu();
                }
            }
            Outcome::OpenApp(id) => self.open_app(&id),
            Outcome::Back => {
                if !self.return_from_jump() {
                    self.focus_menu();
                }
            }
            Outcome::Toast(t) => self.toast(&t),
            Outcome::Play(id) => {
                if self.details.is_empty() {
                    self.preplay_toast = Some((id.clone(), self.env.data.preplay_job(id.clone())));
                }
                self.start_playback(id)
            }
            Outcome::PlayWith { id, option, choice } => {
                self.env.choices.insert(id.clone(), choice);
                self.env.audio.refresh();
                self.env.audio.apply(&mut *self.playback.player);
                self.playback.play_with(&self.env.data, &id, option);
                self.playing = Some(id);
            }
            Outcome::ProvidersChanged => {
                self.net_backoff.reset();
                self.reload_home()
            }
            Outcome::Sources(cmd) => self.source_command(cmd),
            Outcome::OpenChannels => {
                self.switch_tab(crate::nav::Destination::Live.index());
                self.shell.jump_from = Some(shell::JumpOrigin::SettingsRow(
                    crate::view_settings::Pref::LiveTv,
                ));
                self.focus_content();
            }
            Outcome::PlayLive(id) => {
                if let Page::Live(v) = &mut self.screen {
                    v.set_watching(true);
                }
                self.controls.reset();
                self.start_playback(id);
            }
            Outcome::OpenTuner => {
                log::info!("panel tuner opened");
                self.panel = Some(Box::new(crate::view_tuner::TunerView::new(&self.env)));
            }
            Outcome::OpenScan => self.open_scan_for_entry(None),
            Outcome::OpenFixMatch(item) => {
                self.panel = Some(Box::new(crate::view_fixmatch::FixMatchView::new(&item)));
            }
            Outcome::OpenPlaybackOptions(item, id) => {
                self.panel = Some(Box::new(
                    crate::view_playback_options::PlaybackOptionsView::new(
                        &item,
                        id,
                        self.planner.clone(),
                        &self.env,
                    ),
                ));
            }
            Outcome::OpenMetadata => {
                log::info!("panel metadata opened");
                self.panel = Some(Box::new(crate::view_metadata::MetadataView::new(&self.env)));
            }
            Outcome::OpenLogs => {
                log::info!("panel logs opened");
                self.panel = Some(Box::new(crate::view_logs::LogsView::new()));
            }
            Outcome::OpenShare => self.open_share(crate::view_share::Discovery::Network),
            #[cfg(feature = "os")]
            Outcome::OpenPower => self.open_power_menu(),
            Outcome::OpenAbout(page) => {
                log::info!("panel about {page:?} opened");
                let view =
                    crate::view_about::AboutView::new(page).with_remote(self.env.remote.as_ref());
                #[cfg(feature = "os")]
                let view = view.with_ssh(self.env.ssh.as_ref());
                self.panel = Some(Box::new(view));
            }
            #[cfg(feature = "os")]
            Outcome::OpenNetwork => {
                self.network_view = Some(Box::new(crate::view_network::NetworkView::new(
                    self.env.net_backend.clone(),
                    self.net.state(),
                )));
            }
            Outcome::SubtitlesChanged => self.subtitles_changed(),
            Outcome::LiveChanged => self.live_changed(),
            Outcome::DeinterlaceChanged => self.deinterlace_changed(),
            Outcome::AudioChanged => self.audio_changed(),
        }
    }

    fn open_app(&mut self, id: &str) {
        let Some(entry) = self.catalogue.get(id).cloned() else {
            return;
        };
        let profile = crate::launch_app::profile_dir();
        let browser = crate::launch_app::browser_program();
        let text = match crate::launch_app::plan(&entry, &browser, &profile) {
            crate::launch_app::Launch::Blocked(why) => why,
            crate::launch_app::Launch::Settings => {
                self.opened_settings_for = Some(entry.id.clone());
                self.switch_tab(crate::nav::Destination::Settings.index());
                self.shell.jump_from = Some(shell::JumpOrigin::Home);
                return;
            }
            crate::launch_app::Launch::Browser(plan) => match self.launcher.spawn(&plan) {
                Ok(()) => format!("Opening {}", entry.name),
                Err(e) => format!("Cannot open {}: {e}", entry.name),
            },
        };
        self.toast(&text);
    }

    pub fn deinterlace_changed(&mut self) {
        let settings = self.env.settings.deinterlace;
        self.playback.player.set_deinterlace(settings);
        if let Some(dir) = &self.persist_dir {
            crate::deinterlace_prefs::save(dir, &settings);
        }
    }

    fn live_changed(&mut self) {
        if let Some(dir) = &self.persist_dir {
            self.env.settings.live.save(dir);
        }
    }

    pub fn start_metadata(
        &mut self,
        enricher: tv_core::metadata::enricher::Enricher,
        images: std::sync::Arc<dyn tv_core::metadata::worker::ImageSink>,
    ) {
        self.metadata = Some(crate::metadata_runner::MetadataRunner::start(
            enricher, images,
        ));
    }

    pub fn start_metadata_with(
        &mut self,
        enricher: tv_core::metadata::enricher::Enricher,
        images: std::sync::Arc<dyn tv_core::metadata::worker::ImageSink>,
        options: crate::metadata_runner::Options,
    ) {
        self.metadata = Some(crate::metadata_runner::MetadataRunner::start_with(
            enricher, images, options,
        ));
    }

    pub fn offer_due(&mut self, dt: f32) -> bool {
        self.metadata_clock += std::time::Duration::from_secs_f32(dt.max(0.0));
        if !self.metadata_offer.is_ready(self.metadata_clock) {
            return false;
        }
        let frame = self.frame_interval();
        self.metadata_offer.rearm(
            tv_core::retry::Outcome::Wait(METADATA_OFFER_EVERY),
            self.metadata_clock,
            frame,
        );
        true
    }

    fn step_metadata(&mut self, dt: f32) {
        let due = self.offer_due(dt);
        let Some(run) = &self.metadata else { return };
        run.set_playing(self.playing.is_some() || self.playback.is_active());
        run.set_frame(self.frame_interval());
        run.set_online(self.env.network.is_up());
        self.env.metadata_view = run.view();
        let keys = run.drain_changes(256);
        if !keys.is_empty() {
            let enricher = run.enricher().clone();
            let fill = move |it: &mut MediaItem| enricher.fill_from_cache(it);
            match &mut self.screen {
                Page::Home(h) => {
                    h.refresh_items(&keys, &fill);
                }
                Page::Library(l) => {
                    l.refresh_items(&keys, &fill);
                }
                _ => {}
            }
        }
        if !due {
            return;
        }
        if let Some(d) = self.details.last() {
            let it = d.item.clone();
            if self.metadata_details_offered.as_ref() != Some(&it.id) {
                self.metadata_details_offered = Some(it.id.clone());
                run.offer_details(it);
            }
        } else {
            self.metadata_details_offered = None;
        }
        if let Page::Live(l) = &self.screen {
            let (logos, programmes) = l.metadata_wants();
            for (source, names) in logos {
                run.offer_logos(&source, names);
            }
            for (source, queries) in programmes {
                run.offer_programmes(&source, queries, tv_store::work::PRIORITY_VISIBLE);
            }
        }
        match &self.screen {
            Page::Home(h) => run.offer_visible(h.visible_items()),
            Page::Library(l) => {
                run.offer_visible(l.visible_items());
                let all = l.all_items();
                if all.len() != self.metadata_offered {
                    self.metadata_offered = all.len();
                    run.offer_browsed(all);
                }
            }
            _ => {}
        }
    }

    fn step_guide(&mut self, dt: f32) {
        use chrono::Timelike;
        let watching = self.playing.is_some() || self.playback.is_active();
        let c = crate::guide_worker::Conditions {
            watching,
            other_tuner_use: matches!(&self.screen, Page::Live(v) if v.is_refreshing()),
            idle_secs: self.idle.idle_for(),
            hour: chrono::Local::now().hour(),
            prefs: self.env.settings.live,
            frame: self.frame_interval(),
        };
        self.guide.step(dt, &self.env.data, &c);
        self.env.guide_view = self.guide.view.clone();
    }

    fn subtitles_changed(&mut self) {
        self.controls.prefs.subtitles = self.env.settings.subtitles.clone();
        if let Some(dir) = &self.persist_dir {
            self.env.settings.subtitles.save(dir);
        }
    }

    pub fn persist_to(&mut self, dir: &std::path::Path) {
        self.persist_dir = Some(dir.to_path_buf());
        self.saved_simple = Some(SimpleSettings::of(&self.env.settings));
        self.env.settings.live = crate::live_prefs::LivePrefs::load(dir);
        self.env.audio.persist_to(dir);
    }

    pub fn settings_provider_rows(&self) -> usize {
        self.env.data.registry.configured().len() + 1
    }

    pub fn go_to_settings_row(&mut self, pref: crate::view_settings::Pref) {
        if let Page::Settings(s) = &mut self.screen {
            s.goto(pref, &mut self.env);
        }
        self.focus_content();
        self.settle(1.0);
    }

    pub fn open_settings(&mut self, path: &str) -> bool {
        if !matches!(self.screen, Page::Settings(_)) {
            self.open_tab(crate::nav::Destination::Settings.index());
        }
        let found = match &mut self.screen {
            Page::Settings(s) => s.open_path(path, &mut self.env),
            _ => false,
        };
        if found {
            self.focus_content();
        }
        found
    }

    pub fn settings_view(&self) -> Option<&SettingsView> {
        match &self.screen {
            Page::Settings(s) => Some(s),
            _ => None,
        }
    }

    pub fn settings_row_of(&self, pref: crate::view_settings::Pref) -> Option<usize> {
        match &self.screen {
            Page::Settings(s) => s.row_of(pref),
            _ => None,
        }
    }

    pub fn load_saved_settings(&mut self) {
        self.load_saved_settings_from(&crate::config::config_dir());
    }

    pub fn pin_quality_for_run(&mut self, q: Quality) {
        self.env.settings.quality = Some(q);
        self.quality_pinned_for_run = true;
    }

    pub fn load_saved_settings_from(&mut self, dir: &std::path::Path) {
        if let Ok(store) = tv_core::store::config_store(dir) {
            for name in store.forget_retired_settings() {
                log::info!("retired setting {name} deleted");
            }
        }
        let saved = crate::subtitle_prefs::SubtitlePrefs::load(dir);
        self.env.settings.subtitles = saved.clone();
        self.controls.prefs.subtitles = saved;
        let deinterlace = crate::deinterlace_prefs::load(dir);
        self.env.settings.deinterlace = deinterlace;
        self.playback.player.set_deinterlace(deinterlace);
        let s = &mut self.env.settings;
        let stored = |name: &str| tv_core::store::settings_json::<serde_json::Value>(dir, name);
        if let Some(v) = stored("render_scale") {
            s.render_scale = serde_json::from_value(v).unwrap_or(None);
        }
        if let Some(v) = stored("reduced_motion").and_then(|v| v.as_bool()) {
            s.reduced = v;
        }
        if let Some(v) = stored("high_contrast").and_then(|v| v.as_bool()) {
            s.high_contrast = v;
        }
        if let Some(v) = stored("debug_overlay").and_then(|v| v.as_bool()) {
            s.debug_overlay = v;
            self.debug_osd.shown |= v;
        }
        if let Some(v) = stored("key_hints").and_then(|v| v.as_bool()) {
            s.key_hints = v;
        }
        if let Some(v) = stored("scroll_anchor").and_then(|v| v.as_f64()) {
            s.scroll_anchor = v as f32;
        }
        if let Some(v) = stored("quality").and_then(|v| v.as_str().map(str::to_string)) {
            s.quality = crate::view_settings::quality_from_key(&v);
        }
        if let Some(v) = stored("safe_area").and_then(|v| v.as_u64()) {
            s.overscan = (v as u32).min(5);
        }
        if let Some(v) = stored("screensaver").and_then(|v| v.as_u64()) {
            s.screensaver = (v as usize).min(crate::view_settings::idle_choices().len() - 1);
        }
        if let Some(v) = stored("refresh_match").and_then(|v| serde_json::from_value(v).ok()) {
            s.refresh_match = v;
        }
        if let Some(v) = stored("style").and_then(|v| v.as_str().map(str::to_string)) {
            s.style = crate::theme::style_or_default(&v).to_string();
        }
        self.saved_simple = Some(SimpleSettings::of(s));
        self.persist_dir = Some(dir.to_path_buf());
        self.env.audio.persist_to(dir);
        self.env.audio.load_preference(dir);
        self.env.settings.live = crate::live_prefs::LivePrefs::load(dir);
    }

    fn reload_home(&mut self) {
        if matches!(self.screen, Page::Home(_)) {
            self.screen = Page::Home(Box::new(HomeView::loading()));
        }
        self.home_load = Some(HomeLoader::start(&self.env.data));
    }

    fn banner_visible(&self) -> bool {
        self.banner_age < BANNER_SECS
            && self.playback_is_live()
            && !self.controls.overlay.visible()
            && !self.playback.session.as_ref().is_some_and(|s| s.audio_only)
    }

    pub fn programme_now(&self) -> i64 {
        (self.epoch_clock)()
    }

    pub fn set_epoch_clock(&mut self, clock: Box<dyn Fn() -> i64 + Send>) {
        self.epoch_clock = clock;
        self.playing_guide.invalidate();
    }

    pub fn programme_info(&self) -> Option<&crate::live::ProgrammeInfo> {
        self.playing_guide
            .current()
            .filter(|_| self.playback_is_live())
    }

    fn refresh_programme(&mut self) {
        if !self.playback_is_live() {
            return;
        }
        let now = self.programme_now();
        let reading = self.guide.reading_now_next();
        let len = self.zap_list.len();
        if !self.playing_guide.stale(now, len, reading) {
            return;
        }
        let Some(s) = self.playback.session.as_ref() else {
            return;
        };
        let entry = self
            .zap_list
            .iter()
            .enumerate()
            .find(|(_, e)| e.item.id == s.id);
        let number = entry
            .map(|(i, e)| crate::live::number_of(e, i))
            .unwrap_or_default();
        let line = crate::playing_guide::Lineup {
            number,
            name: entry
                .map(|(_, e)| e.item.title.as_str())
                .unwrap_or(&s.title),
            guide: entry.map(|(_, e)| e.guide.as_slice()).unwrap_or(&[]),
            offset: entry.and_then(|(_, e)| e.offset_minutes),
        };
        self.playing_guide.refresh(now, len, reading, line);
    }

    fn start_playback(&mut self, id: MediaId) {
        log::info!("play requested from {}", self.screen_name());
        self.playback
            .player
            .set_deinterlace(self.env.settings.deinterlace);
        self.banner_age = 0.0;
        if self.zap_list.is_empty() && self.zap_job.is_none() {
            self.zap_job = Some(self.env.data.channels_job());
        }
        self.env.audio.refresh();
        self.env.audio.apply(&mut *self.playback.player);
        self.guide.yield_tuner();
        self.playback.play(&self.env.data, &id);
        self.guide.note_tune(&self.env.data, &id);
        self.playing_guide
            .tune(&self.env.data, &id, self.guide.view.generation);
        self.playing = Some(id);
    }

    fn net_tick(&mut self) {
        let now = std::time::Duration::from_secs_f32(self.now);
        let change = self.net.poll(now);
        if change.is_some() {
            crate::wake::notify();
        }
        self.env.network = self.net.status();
        self.env.network_state = self.net.state();
        if !self.env.network.is_up() {
            self.net_backoff.cancel();
            return;
        }
        let regained = change.is_some() && self.sources_failing;
        if regained {
            self.net_backoff.reset();
            self.retry_sources();
        } else if self.net_backoff.is_due(now) {
            self.retry_sources();
        }
    }

    fn retry_sources(&mut self) {
        self.net_backoff.cancel();
        match &mut self.screen {
            Page::Settings(s) => s.recheck_failed(&self.env),
            Page::Home(_) => self.refresh_home(),
            _ => {}
        }
        if !matches!(self.screen, Page::Home(_)) {
            self.home_load = Some(HomeLoader::start(&self.env.data));
        }
    }

    fn note_load_result(&mut self, failing: bool) {
        self.sources_failing = failing;
        let now = std::time::Duration::from_secs_f32(self.now);
        if !failing {
            self.net_backoff.reset();
        } else if self.env.network.is_up() && !self.net_backoff.is_waiting() {
            self.net_backoff.failed(now);
        }
    }

    pub fn set_network_probe(&mut self, probe: Box<dyn tv_core::network::NetworkProbe>) {
        self.net = tv_core::network::NetworkMonitor::new(probe);
    }

    pub fn network_status(&self) -> tv_core::network::NetworkStatus {
        self.env.network
    }

    pub fn retry_waiting(&self) -> bool {
        self.net_backoff.is_waiting()
    }

    fn poll_loaders(&mut self) {
        let mut finished: Option<Finished> = None;
        if let Some(l) = &mut self.home_load {
            let changed = l.poll();
            if changed || l.is_done() {
                finished = Some((
                    l.rows(),
                    l.problems.clone(),
                    l.is_pending(),
                    l.failed.clone(),
                ));
            }
            if l.is_done() {
                self.home_load = None;
            }
        }
        if let Some((rows, mut problems, pending, failed)) = finished {
            if !pending {
                self.note_load_result(!failed.is_empty());
            }
            for (name, e) in &failed {
                let host = self.env.data.registry.host_of_badge(name);
                let text =
                    tv_core::network::network_failure_text(self.env.network, e, host.as_deref());
                problems.push(format!("{name}: {text}"));
            }
            let was = match &self.screen {
                Page::Home(h) if !h.empty => Some((h.grid.focus(), h.hide)),
                _ => None,
            };
            let phone = match &mut self.screen {
                Page::Home(h) => h.take_phone(),
                _ => None,
            };
            let mut view = HomeView::build_with_apps(
                rows,
                problems,
                pending,
                self.catalogue.entries().to_vec(),
            );
            if let Some((f, hide)) = was.or(self.saved_focus.take()) {
                view.restore_focus(f, hide);
            }
            view.put_phone(phone);
            if matches!(self.screen, Page::Home(_)) {
                self.screen = Page::Home(Box::new(view));
            }
        }
        if let Some(msg) = self.playback.take_failure() {
            self.playing = None;
            self.playing_guide.clear();
            let text = crate::play_failure::cannot_play(&msg);
            self.toast(&text);
        }
    }

    fn playback_key(&mut self, key: Key) {
        if matches!(key, Key::Up | Key::Down) && self.playback_is_live() {
            self.banner_age = 0.0;
        }
        if key == Key::Select
            && self.banner_visible()
            && self.controls.overlay.focus == crate::overlay::Focus::Hidden
            && self.programme_info().is_some()
        {
            self.open_info_tab(crate::overlay::Menu::Programme);
            return;
        }
        self.sync_programme_ready();
        if key == Key::Select && self.run_info_row_action() {
            return;
        }
        if self.controls.key(key, &mut self.playback, &self.env.data) {
            self.finish_playback_key(true);
        }
    }

    fn run_info_row_action(&mut self) -> bool {
        let crate::overlay::Focus::Menu(crate::overlay::Menu::Stats, i) =
            self.controls.overlay.focus
        else {
            return false;
        };
        let Some(info) = self.controls.info.as_ref() else {
            return false;
        };
        let Some(action) = crate::info_panel::flat_rows(info)
            .get(i)
            .and_then(|r| r.action)
        else {
            return false;
        };
        match action {
            crate::playback_info::RowAction::ShowSdr => {
                self.env.settings.hdr_output = false;
                self.toast("Showing as SDR until restart");
            }
            crate::playback_info::RowAction::ShowHdr => {
                self.env.settings.hdr_output = true;
                self.toast("HDR output is automatic");
            }
        }
        self.controls.info_age = f32::MAX;
        true
    }

    fn finish_playback_key(&mut self, stop: bool) {
        if stop {
            self.playback.stop(&self.env.data);
            self.playing = None;
            self.playing_guide.clear();
            self.controls.reset();
            self.refresh_home();
        }
    }

    pub fn refresh_home_for_test(&mut self) {
        self.refresh_home();
    }

    fn refresh_home(&mut self) {
        if let Page::Home(h) = &self.screen {
            self.saved_focus = Some((h.grid.focus(), h.hide));
            self.reload_home();
        }
    }

    pub fn play_channel(&mut self, id: MediaId) {
        self.controls.reset();
        self.start_playback(id);
    }

    pub fn play_url(&mut self, url: &str, title: &str, resume_secs: u32) {
        self.controls.reset();
        self.playback
            .play_url(&self.env.data, url, title, resume_secs);
    }

    pub fn stop_channel(&mut self) {
        self.playback.stop(&self.env.data);
        self.playing = None;
    }

    pub fn playback_phase(&self) -> Option<crate::playback::Phase> {
        self.playback.session.as_ref().map(|s| s.phase.clone())
    }

    pub fn playback_position(&self) -> Option<f64> {
        self.playback.session.as_ref().map(|s| s.position)
    }

    pub fn playback_is_live(&self) -> bool {
        self.playback
            .session
            .as_ref()
            .map(|s| s.live)
            .unwrap_or(false)
    }

    pub fn use_fake_player(&mut self) {
        self.playback = Playback::with_fake();
    }

    pub fn fake_event(&self, e: lumina_video_core::player_api::PlayerEvent) {
        self.playback.push_event(e);
    }

    pub fn fake_actions(&self) -> Vec<String> {
        self.playback
            .fake
            .as_ref()
            .map(|f| f.lock().unwrap().actions.clone())
            .unwrap_or_default()
    }

    pub fn fake_started(&self) -> Vec<(String, u32)> {
        self.playback
            .fake
            .as_ref()
            .map(|f| f.lock().unwrap().started.clone())
            .unwrap_or_default()
    }

    pub fn start_playback_for_scene(&mut self, id: MediaId) {
        self.controls.reset();
        self.start_playback(id);
        let t = std::time::Instant::now();
        while (self.playback.is_resolving() || self.playback.extras_pending())
            && t.elapsed() < std::time::Duration::from_secs(10)
        {
            self.step(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    pub fn playback_set_segments(&mut self, segments: Vec<tv_core::playback::Segment>) {
        if let Some(s) = self.playback.session.as_mut() {
            s.segments = segments;
        }
    }

    pub fn playback_clear_trickplay(&mut self) {
        if let Some(s) = self.playback.session.as_mut() {
            s.trickplay = None;
        }
    }

    pub fn playback_clear_chapters(&mut self) {
        if let Some(s) = self.playback.session.as_mut() {
            s.chapters.clear();
        }
        self.fake_event(lumina_video_core::player_api::PlayerEvent::Chapters(
            Vec::new(),
        ));
        self.settle(0.1);
    }

    pub fn playback_force_stall(&mut self) {
        let now = std::time::Instant::now();
        let later = now + std::time::Duration::from_secs_f64(self.playback.stall_after_secs + 1.0);
        self.playback.tick_at(&self.env.data, later);
    }

    pub fn set_scene_subtitle(&mut self, text: &str) {
        if let Some(f) = &self.playback.fake {
            f.lock().unwrap().subtitle_cues = vec![(0.0, 1.0e9, text.to_string())];
        }
        self.controls.subtitle_track = Some(0);
    }

    pub fn player_keys(&mut self, keys: &[Key]) {
        for k in keys {
            self.press(*k);
            self.settle(0.05);
        }
    }

    fn trace_player(&self) {
        static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        if !log::log_enabled!(log::Level::Debug) {
            return;
        }
        let Some(s) = self.playback.session.as_ref() else {
            return;
        };
        let line = format!(
            "player {} pos={} phase={:?} flow={:?} focus={:?} sub={:?} method={:?} next={} countdown={:?} audio={:?} skip={} skipf={} cardf={}",
            s.title,
            s.position as u32,
            s.phase,
            s.flow,
            self.controls.overlay.focus,
            self.controls.subtitle_track,
            s.stream_info.as_ref().map(|i| i.method),
            s.next.is_some(),
            s.countdown.map(|c| c as u32),
            s.audio.iter().position(|t| t.selected),
            self.playback.skip_target().is_some(),
            self.controls.overlay.skip_focused,
            self.controls.overlay.card_focused,
        );
        let mut last = LAST.lock().unwrap();
        if *last != line {
            log::debug!("{line}");
            *last = line;
        }
    }

    pub fn scene_playback_info(&mut self) {
        use tv_core::colour::{ColourInfo, VideoRange};
        use tv_core::playback::{PlayMethod, PlayReport, StreamInfo};
        let Some(fake) = self.playback.fake.clone() else {
            return;
        };
        fake.lock().unwrap().reading = lumina_video_core::player_api::PipelineReading {
            decoder: Some(lumina_video_core::player_api::DecoderPick::named(
                "hwmedia:v4l2 with-a-very-long-backend-name on /dev/video19",
                true,
            )),
            decoded_size: Some((1920, 1080)),
            fps: Some(23.97),
            dropped_frames: Some(12),
            late_frames: Some(340),
            buffer_percent: Some(87),
            average_bitrate: Some(61_300_000),
            audio_out: Some(lumina_video_core::player_api::AudioOut {
                passthrough: false,
                codec: "TrueHD".into(),
                channels: 2,
                atmos: false,
                sample_rate: Some(48_000),
            }),
            ..Default::default()
        };
        if let Some(s) = self.playback.session.as_mut() {
            s.stream_info = Some(StreamInfo {
                container: Some("matroska,webm,extra-long-container-name".into()),
                video_codec: Some("hevc".into()),
                audio_codec: Some("truehd".into()),
                width: Some(3840),
                height: Some(2160),
                bitrate: Some(86_400_000),
                method: PlayMethod::Transcode,
                reason: None,
                colour: Some(ColourInfo::new(VideoRange::Hdr10Plus)),
                video_profile: Some("Main 10 Tier High Extended Range".into()),
                video_level: Some(5.1),
                frame_rate: Some(23.976),
                bit_depth: Some(10),
            });
        }
        self.playback.set_report(PlayReport {
            method: Some(PlayMethod::Transcode),
            video_direct: Some(false),
            audio_direct: Some(false),
            reasons: [
                "ContainerNotSupported",
                "VideoCodecNotSupported",
                "AudioCodecNotSupported",
                "AudioChannelsNotSupported",
                "SubtitleCodecNotSupported",
                "ContainerBitrateExceedsLimit",
                "DirectPlayError",
                "UnknownAudioStreamInfo",
            ]
            .iter()
            .map(|r| r.to_string())
            .collect(),
            ..PlayReport::unknown()
        });
        self.controls.subtitle_track = Some(0);
        self.controls.info_age = f32::MAX;
    }

    pub fn set_hdr_env(&mut self, env: crate::controls::HdrEnv) {
        self.env.hdr = env;
        self.followed_monitor = None;
    }

    pub fn follow_monitor(
        &mut self,
        monitor: Option<&str>,
        read: impl FnOnce(Option<&str>) -> crate::display_cli::Read,
    ) {
        if self
            .followed_monitor
            .as_ref()
            .is_some_and(|m| m.as_deref() == monitor)
        {
            return;
        }
        self.followed_monitor = Some(monitor.map(str::to_string));
        let read = read(monitor);
        let (display, peak, link, name) = (
            read.display(),
            read.peak_nits(),
            read.link(),
            read.screen_name(),
        );
        let env = &mut self.env.hdr;
        env.display = display;
        env.peak_nits = peak;
        env.link = Some(link);
        env.display_name = name;
        env.output_ramp = read.ramp;
        log::info!(
            "display for monitor {monitor:?} read {:?} {:?}: {}",
            read.connector,
            read.edid,
            env.display_text()
        );
        self.set_output_now(read.output_now);
    }

    pub fn set_output_now(&mut self, now: Option<lumina_video_core::display_probe::OutputNow>) {
        if let Some(surface) = self.env.hdr.surface.as_mut() {
            if surface.output_now != now {
                log::info!("compositor output now {now:?}");
            }
            surface.output_now = now;
        }
    }

    pub fn set_window_fullscreen(&mut self, fullscreen: bool) {
        if let Some(surface) = self.env.hdr.surface.as_mut() {
            if surface.fullscreen != fullscreen {
                log::info!("window fullscreen {fullscreen}");
            }
            surface.fullscreen = fullscreen;
        }
    }

    pub fn hdr_link_text(&self) -> Option<String> {
        #[cfg(feature = "os")]
        return crate::hdmi_link::HdmiLink::load()
            .map(|l| l.value_label())
            .or_else(|| self.env.hdr.link_text.clone());
        #[cfg(not(feature = "os"))]
        self.env.hdr.link_text.clone()
    }

    pub fn signal_seen(&self) -> bool {
        self.playback.signal.is_some()
    }

    pub fn info_text(&self) -> String {
        self.controls
            .info
            .as_ref()
            .map(|i| i.all_text())
            .unwrap_or_default()
    }

    pub fn start_playback_for_scene_wait(&mut self) {
        tv_wait::until("the source to resolve", || {
            let resolving = self.playback.is_resolving();
            if resolving {
                self.step(0.0);
            }
            !resolving
        });
        self.step(1.0 / 60.0);
    }

    pub fn toggle_info(&mut self) {
        log::debug!(
            "toggle_info active {} live {}",
            self.playback.is_active(),
            self.playback_is_live()
        );
        if self.playback.is_active() {
            self.sync_programme_ready();
            self.controls.toggle_info(&self.playback);
        }
    }

    pub fn toggle_debug_osd(&mut self) {
        self.debug_osd.shown = !self.debug_osd.shown;
        log::info!(
            "debug osd {}",
            if self.debug_osd.shown {
                "shown"
            } else {
                "hidden"
            }
        );
    }

    pub fn play_stats(&self) -> Option<lumina_video_core::player_api::PipelineReading> {
        if !self.playback.is_active() {
            return None;
        }
        Some(self.playback.player.reading())
    }

    pub fn last_player_poll_ms(&self) -> f32 {
        self.playback.last_poll_ms
    }

    pub fn metrics_log_line(&mut self, now_secs: f64) -> Option<String> {
        if !self.debug_osd.sample_due(now_secs) {
            return None;
        }
        let stats = self.play_stats()?;
        self.debug_osd.log_due(now_secs, &stats)
    }

    pub fn sync_programme_ready(&mut self) {
        self.controls.programme_ready = self
            .programme_info()
            .is_some_and(|i| i.status == crate::live::GuideStatus::Ready && i.now.is_some());
    }

    pub fn open_info_tab(&mut self, tab: crate::overlay::Menu) {
        if !self.playback.is_active() {
            return;
        }
        self.sync_programme_ready();
        self.controls.open_info_tab(&self.playback, tab);
    }

    pub fn toggle_stats(&mut self) {
        if self.playback.is_active() {
            self.sync_programme_ready();
            if matches!(
                self.controls.overlay.focus.menu(),
                Some(crate::overlay::Menu::Stats)
            ) {
                self.controls.toggle_info(&self.playback);
            } else {
                self.controls.open_stats(&self.playback);
            }
        }
    }

    fn hero_warning(&self, id: &MediaId, pre: crate::data::Preplay) -> Option<String> {
        use tv_core::outlook::*;
        if self.playing.as_ref() != Some(id)
            || matches!(self.env.choices.get(id), Some(Choice::Transcoded { .. }))
        {
            return None;
        }
        let facts = StreamFacts::from_info(pre.info.as_ref()?)?;
        let outlook = playback_outlook(&facts, &self.env.caps, &self.env.display);
        let mut text = warning_sentence(&outlook)?;
        let allowed = self.env.data.transcode_allowed(&id.provider);
        let server = ServerFacts {
            can_transcode: pre.can_transcode,
        };
        let offer = transcode_offer(
            &outlook,
            &facts,
            &self.env.caps,
            &self.env.display,
            &server,
            allowed,
        );
        let extra = match offer {
            Offer::Available(_) => Some("Open Details to play transcoded.".to_string()),
            other => offer_sentence(&other),
        };
        if let Some(e) = extra {
            text.push(' ');
            text.push_str(&e);
        }
        Some(text)
    }

    pub fn outlook_reason(&self) -> Option<String> {
        let s = self.playback.session.as_ref()?;
        let choice = self.env.choices.get(&s.id);
        if let Some(c @ tv_core::outlook::Choice::Transcoded { .. }) = choice {
            return tv_core::outlook::reason_line(&tv_core::outlook::Outlook::Smooth, Some(c), "");
        }
        let facts = tv_core::outlook::StreamFacts::from_info(s.stream_info.as_ref()?)?;
        let outlook = tv_core::outlook::playback_outlook(&facts, &self.env.caps, &self.env.display);
        tv_core::outlook::reason_line(&outlook, choice, &facts.label())
    }

    fn refresh_stats(&mut self) {
        let open = matches!(
            self.controls.overlay.focus.menu(),
            Some(crate::overlay::Menu::Stats)
        );
        if !open {
            self.controls.info_age = f32::MAX;
            return;
        }
        self.playback
            .want_report(&self.env.data, self.last_dt as f64);
        self.controls.info_age += self.last_dt;
        if self.controls.info_age >= crate::controls::INFO_REFRESH_SECS {
            self.controls.outlook_reason = self.outlook_reason();
            let link = self.hdr_link_text();
            self.controls.refresh_info(
                &self.playback,
                self.env.settings.hdr_output,
                &self.env.hdr,
                link,
            );
        }
    }

    pub fn tick_playback(&mut self) {
        let on_layer = self.playback.player.shows_on_platform_layer();
        if on_layer {
            let (w, h) = self.paint_size;
            let video = self.playback.player.video_size();
            let rect =
                lumina_video_core::player_api::video_rect(video, (w, h), self.controls.aspect);
            self.playback.player.set_video_rect(rect);
        }
        if self.lumina {
            self.video_live =
                self.playback.session.as_ref().is_some_and(|s| {
                    s.position > 0.0 || s.phase != crate::playback::Phase::Starting
                });
        }
        let paused = self
            .playback
            .session
            .as_ref()
            .is_some_and(|s| s.phase == crate::playback::Phase::Paused);
        self.controls
            .step(self.last_dt, paused, self.env.settings.reduced);
        self.adopt_player_volume();
        self.poll_audio_outputs(self.last_dt);
        let refusal = self.playback.player.bitstream_refusal();
        self.controls.log_bitstream_refusal(refusal.as_deref());
        self.refresh_stats();
        if self.playback.tick(&self.env.data) {
            self.playing = None;
            self.playing_guide.clear();
            self.controls.reset();
            self.refresh_home();
        }
        self.trace_player();
        if let Some(note) = self.playback.take_notice() {
            self.toast(&note);
        }
        if let Some(next) = self.playback.take_autoplay() {
            self.controls.reset();
            self.start_playback(next);
        }
    }

    fn set_hide(&mut self, slot: Option<(usize, usize)>) {
        match &mut self.screen {
            Page::Home(h) => h.hide = slot,
            Page::Search(s) => {
                let flat = slot.map(|(r, c)| s.slot_index(r, c));
                s.hide = flat;
            }
            Page::Settings(_) => {}
            Page::Live(_) => {}
            Page::Library(s) => {
                let flat = slot.map(|(r, c)| s.slot_index(r, c));
                s.hide = flat;
            }
        }
    }

    fn switch_tab(&mut self, i: usize) {
        self.shell.jump_from = None;
        self.remember_screen();
        self.shell.menu_tab = i;
        self.switch_screen(i);
        self.restore_screen();
        log::info!("screen {}", self.screen_name());
    }

    fn switch_screen(&mut self, i: usize) {
        let reduced = self.env.settings.reduced;
        match i {
            0 => {
                let mut s = SearchView::new();
                s.open(reduced);
                self.screen = Page::Search(Box::new(s));
            }
            2..=4 => {
                let lib = match i {
                    2 => Library::Movies,
                    3 => Library::Shows,
                    _ => Library::All,
                };
                let mut v = LibraryView::new(lib, &self.env.data);
                v.open(reduced);
                self.screen = Page::Library(Box::new(v));
            }
            5 => {
                let v = crate::view_live::LiveView::new(&self.env);
                self.screen = Page::Live(Box::new(v));
            }
            6 => {
                let mut s = SettingsView::new(&self.env);
                s.open(reduced);
                self.screen = Page::Settings(Box::new(s));
            }
            _ => {
                if !matches!(self.screen, Page::Home(_)) {
                    self.screen = Page::Home(Box::new(HomeView::loading()));
                    self.saved_focus =
                        self.shell
                            .memos
                            .get(&crate::nav::Destination::Home)
                            .map(|m| {
                                (
                                    glass_bench_core::focus::Focus {
                                        row: m.row,
                                        col: m.col,
                                    },
                                    None,
                                )
                            });
                    self.home_load = Some(HomeLoader::start(&self.env.data));
                }
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        crate::theme::install(&self.env.settings.style);
        #[cfg(feature = "os")]
        if crate::view_power::take_menu_ask() {
            self.open_power_menu();
        }
        self.tick_zap();
        self.sync_programme_ready();
        if let Some(p) = &mut self.panel {
            p.step(dt, &self.env);
            if p.sources_changed() {
                self.sources_changed(Some("Sources added"));
            }
        }
        if self.playback.is_active() {
            self.playback.want_signal(&self.env.data, dt as f64);
        }
        if let Some(n) = &mut self.network_view {
            let state = self.env.network_state.clone();
            n.step(dt, &self.env, &state);
            if n.finished() {
                self.network_view = None;
            }
        }
        if let Some(s) = &mut self.sources {
            s.step(dt, &self.env);
            if s.take_reload() {
                self.sources_changed(None);
            }
        }
        self.finish_sources();
        #[cfg(feature = "os")]
        if matches!(self.screen, Page::Settings(_)) {
            self.env.cec.refresh();
        }
        #[cfg(feature = "os")]
        if let Some(text) = self.env.power.as_mut().and_then(|p| p.step(dt)) {
            self.show_toast(text);
        }
        self.pump_remote();
        self.input_tick(dt);
        if let Some(s) = &mut self.setup {
            s.step(dt, &self.env);
            if s.is_complete(self.env.settings.reduced) {
                self.finish_setup();
            }
            self.last_dt = dt;
            self.now += dt;
            for ev in self.keys.tick(self.now) {
                self.dispatch(ev);
            }
            return;
        }
        self.net_tick();
        self.poll_loaders();
        self.env.updates.poll();
        #[cfg(feature = "os")]
        {
            self.env.os_updates.poll(
                std::time::Duration::from_secs_f32(dt.max(0.0)),
                self.frame_interval(),
            );
            self.sync_restart_row();
        }
        self.tick_playback();
        self.idle.set_timeout(
            self.idle_override.unwrap_or_else(|| {
                crate::view_settings::idle_seconds(self.env.settings.screensaver)
            }),
        );
        if self.playback.is_active() {
            self.idle.activity();
        }
        self.idle.tick(dt);
        if self.saver.is_none()
            && self.idle.is_idle()
            && !self.playback.is_active()
            && matches!(self.screen, Page::Home(_))
            && self.details.is_empty()
        {
            self.start_saver();
        }
        if let Some(s) = &mut self.saver {
            s.step(dt);
        }
        self.last_dt = dt;
        self.banner_age += dt;
        self.now += dt;
        self.shell.anim.step(dt, self.env.settings.reduced);
        for ev in self.keys.tick(self.now) {
            self.dispatch(ev);
        }
        match &mut self.screen {
            Page::Home(h) => h.step(dt, &self.env),
            Page::Search(s) => s.step(dt, &self.env),
            Page::Settings(s) => s.step(dt, &self.env),
            Page::Library(s) => s.step(dt, &self.env),
            Page::Live(s) => {
                s.set_playing(self.playing.clone());
                s.set_watching(self.playing.is_some() || self.playback.is_active());
                s.step(dt, &self.env);
                if let Some(list) = s.take_view_change() {
                    self.env.settings.live.list = list;
                    self.live_changed();
                }
            }
        }
        self.apply_pending();
        self.step_guide(dt);
        self.step_metadata(dt);
        self.playing_guide
            .step(&self.env.data, self.guide.view.generation);
        self.refresh_programme();
        for d in &mut self.details {
            d.step(dt, &self.env);
        }
        if self.details.last().map(|d| d.is_closed()).unwrap_or(false) {
            self.details.pop();
            log::info!("details popped, depth {}", self.details.len());
            if self.details.is_empty() {
                self.underlay_hide = None;
                self.set_hide(None);
            }
        }
        if let Some((id, job)) = &mut self.preplay_toast {
            let done = match job.poll() {
                Some(pre) => Some(Some(pre)),
                None if !job.is_pending() => Some(None),
                None => None,
            };
            if let Some(pre) = done {
                let id = id.clone();
                self.preplay_toast = None;
                if let Some(text) = pre.and_then(|p| self.hero_warning(&id, p)) {
                    self.toast(&text);
                }
            }
        }
        self.toast.step(dt);
        self.toast.take_events();
        if self.toast.is_empty() {
            self.toast_shown = None;
        }
    }

    fn video_on_screen(&self) -> bool {
        use crate::playback::Phase;
        self.video_live
            && self
                .playback
                .session
                .as_ref()
                .is_some_and(|s| !matches!(s.phase, Phase::Starting | Phase::Failed(_)))
    }

    pub fn use_lumina(&mut self, gpu: std::sync::Arc<glass_bench_render::Gpu>, st: &mut Stage) {
        let layer = lumina_video_core::player_builder::PresentedLayer::platform(self.paint_size);
        let bitstream = crate::bitstream_output();
        self.use_lumina_layered(gpu, st, layer, bitstream);
    }

    pub fn use_lumina_layered(
        &mut self,
        gpu: std::sync::Arc<glass_bench_render::Gpu>,
        st: &mut Stage,
        layer: Option<lumina_video_core::player_builder::PresentedLayer>,
        bitstream: Option<lumina_video_core::audio_passthrough::BitstreamOutput>,
    ) {
        self.planner = crate::playback_options::planner_for(layer.clone(), bitstream.clone());
        let reader = crate::audio_outlook::reader_for(layer.clone(), bitstream.clone());
        let player = crate::lumina_player::LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT)
            .with_presented_layer(layer)
            .with_bitstream(bitstream);
        st.r.set_video(Some(std::sync::Arc::new(player.layer())));
        self.video_layer = Some(player.layer());
        self.playback = Playback::new(Box::new(player));
        self.env.audio.apply(&mut *self.playback.player);
        self.env.audio.use_reader(reader);
        self.lumina = true;
    }

    pub fn video_layer(&self) -> Option<&crate::lumina_player::LuminaLayer> {
        self.video_layer.as_ref()
    }

    pub fn presented_mode(&self) -> bool {
        self.playback.player.shows_on_platform_layer()
    }

    pub fn video_hole(&self) -> Option<glass_bench_core::geom::Rect> {
        self.presented_mode().then(|| self.picture_rect()).flatten()
    }

    pub fn picture_rect(&self) -> Option<glass_bench_core::geom::Rect> {
        if !self.video_on_screen() {
            return None;
        }
        let (w, h) = self.paint_size;
        let video = self.playback.player.video_size();
        let r = lumina_video_core::player_api::video_rect(video, (w, h), self.controls.aspect);
        Some(glass_bench_core::geom::Rect::new(
            r.x as f32,
            r.y as f32,
            r.width as f32,
            r.height as f32,
        ))
    }

    pub fn video_is_live(&self) -> bool {
        self.video_live
    }

    pub fn set_video_live(&mut self, live: bool) {
        self.video_live = live;
    }

    fn show_player(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        s: &crate::playback::Session,
        lay: &Layout,
    ) -> crate::overlay_view::PlayerHits {
        use crate::overlay::Focus;
        use crate::playback::Phase;
        if s.audio_only && !matches!(s.phase, Phase::Starting | Phase::Failed(_)) {
            let index = self.zap_list.iter().position(|e| e.item.id == s.id);
            let status = if s.phase == Phase::Paused {
                "Paused"
            } else {
                "Radio"
            };
            let screen = &mut st.radio;
            screen.show(
                &mut st.programme_card,
                p,
                lay,
                &crate::radio_screen::RadioLook {
                    title: &s.title,
                    entry: index.map(|i| &self.zap_list[i]),
                    index: index.unwrap_or(0),
                    now: self.programme_now(),
                    info: self.playing_guide.current(),
                    status,
                    reading: self.playback.player.audio_reading(),
                    signal: self.playback.signal,
                    phase_secs: self.now,
                },
            );
        } else if !self.video_live || matches!(s.phase, Phase::Starting | Phase::Failed(_)) {
            st.now_playing.show(p, s, lay);
            return crate::overlay_view::PlayerHits::default();
        }
        let c = &self.controls;
        let chips = crate::controls::chips_for(s);
        let subtitle = c.subtitle_for(&self.playback);
        let episode = episode_line(s);
        let end_clock = end_clock_text(s, &self.wall_clock);
        let menu = match c.overlay.focus {
            Focus::Menu(m, _) | Focus::Tabs(m) => Some((m, c.menu_items(m, s))),
            _ => None,
        };
        let aspect = crate::controls::aspect_name(c.aspect);
        let synopsis = s.synopsis.clone();
        let view = crate::overlay_view::View {
            programme: self.playing_guide.current().filter(|_| s.live),
            session: s,
            overlay: &c.overlay,
            chips: &chips,
            menu,
            info_tabs: crate::controls::info_tabs(s, c.programme_ready),
            subtitle: subtitle.as_ref(),
            episode_line: episode.as_deref(),
            volume: c.volume,
            muted: c.muted,
            speed: c.speed,
            aspect,
            end_clock: end_clock.as_deref(),
            fade: c.fade.value(),
            thumb: s.trickplay.as_ref(),
            stats: c.info.as_ref(),
            synopsis: synopsis.as_deref(),
            reduced: self.env.settings.reduced,
            key_hints: self.env.settings.key_hints,
            info_scroll: &c.info_scroll,
            menu_scroll: &c.menu_scroll,
            phone: crate::layout::phone_of(lay, &self.env.screen),
            pause_card: self.pause_card,
        };
        let accent = crate::theme::Hue::PlayerAccent.color();
        let hits = crate::overlay_view::paint(st, p, &view, lay, accent);
        if view.phone.is_none()
            && s.phase == Phase::Paused
            && self.pause_card
            && !c.overlay.visible()
            && let Some(text) = synopsis.as_deref()
        {
            let w = (lay.col_w() * 0.55).clamp(640.0, 1000.0);
            let mut lines = vec![crate::overlay_cards::CardLine::new(
                &s.title,
                glass_bench_widgets::Role::Title,
                2,
            )];
            if let Some(line) = episode.as_deref() {
                lines.push(crate::overlay_cards::CardLine::new(
                    line,
                    glass_bench_widgets::Role::Body,
                    1,
                ));
            }
            lines.push(crate::overlay_cards::CardLine::new(
                text,
                glass_bench_widgets::Role::Body,
                6,
            ));
            st.cards.fitted_card(p, (lay.col_x(), 96.0), w, &lines);
        }
        hits
    }

    pub fn hdr_decision(
        &self,
    ) -> (
        tv_core::hdr::HdrDecision,
        Option<tv_core::colour::ColourInfo>,
    ) {
        let colour = self
            .playback
            .player_colour()
            .filter(|_| self.video_on_screen());
        let decision = self
            .env
            .hdr
            .decide(self.env.settings.hdr_output, colour.as_ref());
        (decision, colour)
    }

    pub fn refresh_want(&self) -> tv_core::refresh::Want {
        let session = self.playback.session.as_ref();
        let content = session.and_then(|s| {
            let info = s.stream_info.as_ref();
            let fps =
                info.and_then(|i| i.frame_rate)
                    .or(self.playback.player.counters().src_fps)?;
            let height = info
                .and_then(|i| i.height)
                .or_else(|| self.playback.player.video_size().map(|d| d.1))
                .unwrap_or(0);
            Some(tv_core::refresh::Content { fps, height })
        });
        tv_core::refresh::want(
            self.playback.is_active() && !session.is_some_and(|s| s.audio_only),
            self.video_on_screen(),
            content,
        )
    }

    pub fn refresh_match(&self) -> tv_core::refresh::Match {
        self.env.settings.refresh_match
    }

    pub fn take_hdr_decision_line(&mut self) -> Option<String> {
        let (decision, colour) = self.hdr_decision();
        let key = colour.map(|_| decision);
        if key == self.last_hdr_logged {
            return None;
        }
        self.last_hdr_logged = key;
        let colour = colour?;
        Some(format!(
            "hdr decision {decision:?} for {:?} (mastering {:?}, light {:?}), setting {}, display {}, hdmi link {}",
            colour.range,
            colour.mastering,
            colour.light,
            if self.env.settings.hdr_output {
                "auto"
            } else {
                "off"
            },
            self.env.hdr.display_text(),
            self.hdr_link_text().unwrap_or_else(|| "unknown".into())
        ))
    }

    pub fn hdr_output_peak_nits(&self) -> Option<f32> {
        let (decision, _) = self.hdr_decision();
        decision.is_hdr().then(|| {
            self.env
                .hdr
                .peak_nits
                .unwrap_or(glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS as f32)
        })
    }

    pub fn note_sleep(&mut self, planned: std::time::Duration) {
        self.debug_osd.ui.sleeping(planned);
    }

    pub fn note_frame_parts(&mut self, build_ms: f32, render_ms: f32, present_ms: f32) {
        self.debug_osd.ui.parts(build_ms, render_ms, present_ms);
    }

    pub fn note_frame(&mut self, ms: f32) {
        self.debug_osd.first_frame_ms = self.playback.zap.total_ms();
        self.debug_osd
            .frame(self.now as f64, ms, self.last_dt * 1000.0);
        let sig = (
            self.screen_name(),
            self.details.len(),
            self.playing.is_some(),
            self.setup.is_some(),
            self.paint_size,
        );
        if sig != self.ladder_sig {
            self.ladder_sig = sig;
            self.env.ladder.hold(self.now as f64);
        }
        self.env.ladder.pinned = self.env.settings.quality.is_some();
        self.env.ladder.frame(self.now as f64, ms);
    }

    pub fn set_refresh_hz(&mut self, hz: f32) {
        self.env.ladder.set_refresh_hz(hz);
        self.playback.player.set_refresh_hz(hz);
    }

    pub fn quality(&self) -> Quality {
        self.env.settings.quality.unwrap_or(self.env.ladder.level)
    }

    pub fn paint(&mut self, st: &mut Stage, w: f32, h: f32) -> Painter {
        self.paint_size = (w as u32, h as u32);
        let holes: Vec<(u32, glass_bench_core::geom::Rect)> =
            self.video_hole().map(|r| (0, r)).into_iter().collect();
        st.r.set_holes(&holes);
        self.env.display.width = w as u32;
        self.env.display.height = h as u32;
        self.env.display.refresh_hz = 1000.0 / self.env.ladder.interval_ms().max(1.0);
        st.r.quality = self.quality();
        st.r.render_scale = if let Some(s) = self.render_scale_override {
            s
        } else if let Some(s) = self.env.settings.render_scale {
            s
        } else if self.env.settings.quality.is_some() {
            1.0
        } else {
            self.env.ladder.render_scale
        };
        st.reduced = self.env.settings.reduced;
        crate::theme::install(&self.env.settings.style);
        ui::set_quality(st.r.quality);
        ui::set_high_contrast(self.env.settings.high_contrast);
        ui::set_scroll_anchor(self.env.settings.scroll_anchor);
        ui::set_pointer_mode(
            !self.hover_guard.keyboard_owns_focus()
                && match self.input.device() {
                    glass_bench_core::input::Device::Pointer => self.input.pointer_present(),
                    glass_bench_core::input::Device::Touch => true,
                    _ => false,
                },
        );
        st.begin_frame(self.last_dt);
        st.wall = (self.wall_clock)();
        let mut p = Painter::new(w, h);
        if let Some(hole) = self.video_hole() {
            let bottom = hole.y + hole.h;
            let right = hole.x + hole.w;
            for bar in [
                Rect::new(0.0, 0.0, w, hole.y),
                Rect::new(0.0, bottom, w, h - bottom),
                Rect::new(0.0, hole.y, hole.x, hole.h),
                Rect::new(right, hole.y, w - right, hole.h),
            ] {
                if bar.w > 0.0 && bar.h > 0.0 {
                    crate::ui::look()
                        .with_accent(crate::theme::Hue::Letterbox.color())
                        .fill(&mut p, bar, 0.0, glass_bench_ui::Tone::Accent, 1.0);
                }
            }
        }
        let lay = Layout::new(w, h, self.env.settings.overscan);
        st.tex.view = (w as u32, h as u32);
        st.tex.ui_scale = lay.scale;
        self.set_input_width(w);
        self.set_input_screen(w, h);
        self.env.layout = lay;
        p.push_scale_about(0.0, 0.0, lay.scale);
        let m = self.env.settings.overscan as f32 * 0.01;
        if m > 0.0 {
            p.push_scale_about(lay.w * 0.5, lay.h * 0.5, lay.content_scale());
        }
        if let Some(v) = &mut self.setup {
            v.paint(st, &mut p, &self.env);
        } else if let Some(v) = &mut self.sources {
            v.paint(st, &mut p, &self.env);
        } else if let Some(v) = &mut self.network_view {
            v.paint(st, &mut p, &self.env);
        } else if let Some(v) = &mut self.panel {
            v.paint(st, &mut p, &self.env);
        } else if self.saver.is_none() && !self.video_on_screen() {
            let covered = self.details.last().is_some_and(|d| d.covers_screen());
            if !covered {
                match &mut self.screen {
                    Page::Home(v) => v.paint(st, &mut p, &self.env),
                    Page::Search(v) => v.paint(st, &mut p, &self.env),
                    Page::Settings(v) => v.paint(st, &mut p, &self.env),
                    Page::Library(v) => v.paint(st, &mut p, &self.env),
                    Page::Live(v) => v.paint(st, &mut p, &self.env),
                }
                self.show_menu(st, &mut p);
            }
            for d in &mut self.details {
                d.paint(st, &mut p, &self.env);
            }
        }
        if let (true, Some((tex, size))) = (self.video_on_screen(), self.video_backdrop) {
            glass_bench_ui::cover_image(
                &mut p,
                glass_bench_ui::CoverLayer {
                    tex,
                    size,
                    fade: 1.0,
                },
                lay.full,
                0.0,
                (0.5, 0.5),
                crate::theme::Hue::Image.color(),
                1.0,
            );
        }
        let hits = self
            .playback
            .session
            .as_ref()
            .filter(|_| !self.panel_modal())
            .map(|s| self.show_player(st, &mut p, s, &lay));
        self.player_hits = hits.unwrap_or_default();
        if self.banner_visible()
            && let Some(info) = self.playing_guide.current()
        {
            let a = (1.0 - (self.banner_age - (BANNER_SECS - 0.4)).max(0.0) / 0.4).clamp(0.0, 1.0);
            let h = crate::programme_card::card_height(lay.stacked());
            let r = Rect::new(lay.col_x(), lay.h - 56.0 - h, lay.col_w(), h);
            st.programme_card.summary(&mut p, r, info, lay.stacked(), a);
        }
        self.register_seek_bar();
        let toasts = self.toast.views();
        if !toasts.is_empty() {
            let skin = ui::skin();
            let measures = glass_bench_ui::measure_toasts_with(&mut st.r, &skin, &toasts);
            let safe = Rect::new(56.0, 0.0, (lay.w - 112.0).max(1.0), lay.h - 22.0);
            let layout = glass_bench_ui::layout_toasts_broken(
                &mut st.r,
                &skin,
                &toast_config(),
                &toasts,
                &measures,
                safe,
            );
            glass_bench_ui::toast_stack(&mut p, &skin, &toasts, &layout);
        }
        if self.saver.is_none() {
            self.draw_input_overlays(st, &mut p, &lay);
        }
        if m > 0.0 {
            p.pop_transform();
        }
        if let Some(s) = &mut self.saver {
            let clock = st.wall.clone();
            s.paint(st, &mut p, self.env.settings.reduced, &clock, &lay);
        }
        if self.debug_osd.shown {
            let stats = self.play_stats();
            let ui = format!(
                "{}  {:?}  q{} d{} img{}",
                st.wall,
                self.quality(),
                st.r.stats.quads,
                st.r.stats.draws,
                st.tex.in_flight()
            );
            self.debug_osd.paint(&mut p, &lay, stats.as_ref(), &ui);
        }
        self.log_focus_move(&lay);
        p
    }

    fn log_focus_move(&mut self, lay: &Layout) {
        if self.setup.is_some() || self.sources.is_some() || self.network_view.is_some() {
            return;
        }
        let name = if self.details.is_empty() {
            self.screen_name()
        } else {
            "details"
        };
        let Some((row, col)) = self.focused() else {
            return;
        };
        if self.focus_logged == Some((name, row, col)) {
            return;
        }
        let Some(r) = self.slot_rect(row, col) else {
            return;
        };
        self.focus_logged = Some((name, row, col));
        let content = self
            .active_ref()
            .scroll_bar(lay)
            .map(|(sc, _)| sc.content())
            .unwrap_or(lay.h);
        log::info!(
            "focus {name} row {row} col {col} centre_y {:.3} content_h {:.0} view_h {:.0}",
            r.center().1 / lay.h,
            content,
            lay.h
        );
    }

    pub fn reduced(&self) -> bool {
        self.env.settings.reduced
    }

    pub fn home_row_titles(&self) -> Vec<String> {
        match &self.screen {
            Page::Home(h) => h.rows.iter().map(|r| r.merged.title.clone()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn wait_sources_idle(&mut self) {
        tv_wait::until("the sources editor to be idle", || {
            self.step(1.0 / 60.0);
            !self.sources_editor().is_some_and(|e| e.is_waiting())
        });
    }

    pub fn open_home(&mut self) {
        self.open_tab(1);
        self.wait_loaded();
    }

    pub fn home_is_empty(&self) -> bool {
        matches!(&self.screen, Page::Home(h) if h.empty && !h.loading)
    }

    pub fn home_is_loading(&self) -> bool {
        self.home_load.is_some() || matches!(&self.screen, Page::Home(h) if h.loading)
    }

    pub fn wait_loaded(&mut self) {
        tv_wait::until("the app to stop loading", || self.loaded_step());
        self.step(1.0 / 60.0);
    }

    pub fn wait_loaded_within(&mut self, limit: std::time::Duration) {
        let t = std::time::Instant::now();
        while !self.loaded_step() && t.elapsed() < limit {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.step(1.0 / 60.0);
    }

    fn loaded_step(&mut self) -> bool {
        let busy = self.is_busy();
        if busy {
            self.step(1.0 / 60.0);
        }
        !busy
    }

    pub fn is_busy(&self) -> bool {
        self.home_load.is_some()
            || self.playback.is_resolving()
            || self.details.iter().any(|d| d.is_loading())
            || match &self.screen {
                Page::Library(v) => v.loading,
                Page::Live(v) => v.loading,
                Page::Search(s) => s.is_searching(),
                Page::Settings(s) => s.is_checking_sources(),
                _ => false,
            }
    }

    pub fn home_apps_row(&self) -> Option<usize> {
        match &self.screen {
            Page::Home(h) => h.apps_row(),
            _ => None,
        }
    }

    pub fn home_app_count(&self) -> usize {
        match &self.screen {
            Page::Home(h) => h.apps.len(),
            _ => 0,
        }
    }

    pub fn toast_text(&self) -> Option<&str> {
        self.toast_shown.as_deref()
    }

    pub fn home_problems(&self) -> Vec<String> {
        match &self.screen {
            Page::Home(h) => h.problems.clone(),
            _ => Vec::new(),
        }
    }

    pub fn library_overviews(&self) -> Vec<Option<String>> {
        match &self.screen {
            Page::Library(v) => v.all_items().into_iter().map(|i| i.overview).collect(),
            _ => Vec::new(),
        }
    }

    pub fn library_focus(&self) -> Option<(usize, usize)> {
        match &self.screen {
            Page::Library(v) => {
                let f = v.grid.focus();
                Some((f.row, f.col))
            }
            _ => None,
        }
    }

    pub fn metadata_worker(&self) -> Option<&crate::metadata_runner::MetadataRunner> {
        self.metadata.as_ref()
    }

    pub fn library_titles(&self) -> Vec<String> {
        match &self.screen {
            Page::Library(v) => v.shown.iter().filter_map(|i| v.title_at(*i)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn focus_amount(&self, row: usize, col: usize) -> f32 {
        match &self.screen {
            Page::Home(h) => h.anim.amt(row, col),
            _ => 0.0,
        }
    }

    pub fn settings_rows(&self) -> usize {
        match &self.screen {
            Page::Settings(s) => s.active_grid().row_count(),
            _ => 0,
        }
    }

    pub fn details_open(&self) -> usize {
        self.details.len()
    }

    pub fn details_item(&self) -> Option<&MediaItem> {
        self.details.last().map(|d| &d.item)
    }

    pub fn details_buttons(&self) -> Vec<String> {
        self.details
            .last()
            .map(|d| d.button_labels())
            .unwrap_or_default()
    }

    pub fn open_metadata(&mut self) {
        self.apply(Outcome::OpenMetadata);
    }

    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.get()
    }

    pub fn open_details_item(&mut self, item: MediaItem) {
        let from = Rect::new(self.env.layout.w * 0.5 - 100.0, 400.0, 200.0, 300.0);
        let d = tv_core::provider::Details {
            item: item.clone(),
            children: Vec::new(),
            similar: Vec::new(),
        };
        self.details
            .push(DetailsView::with_result(item, Ok(d), from, &self.env));
    }

    pub fn use_planner(&mut self, planner: crate::playback_options::Planner) {
        self.planner = planner;
    }

    pub fn playback_option_rows_for_url(
        &self,
        url: &str,
    ) -> Result<Vec<crate::panel::PanelRow>, String> {
        (self.planner)(&crate::playback_options::PlanRequest {
            url: url.to_string(),
            start_secs: 0,
            preference: self.env.audio.preference,
            speaker_limit: self.env.audio.speaker_limit(),
        })
        .map(|options| crate::playback_options::rows(&options))
    }

    pub fn set_audio_preference(
        &mut self,
        preference: lumina_video_core::audio_policy::OutputPreference,
    ) {
        self.env.audio.preference = preference;
        self.audio_changed();
    }

    pub fn open_playback_options(&mut self, item: MediaItem) {
        let id = item.id.clone();
        self.apply(Outcome::OpenPlaybackOptions(Box::new(item), id));
    }

    pub fn open_fix_match(&mut self, item: MediaItem) {
        self.apply(Outcome::OpenFixMatch(Box::new(item)));
    }

    pub fn open_fix_match_with(
        &mut self,
        item: MediaItem,
        enricher: tv_core::metadata::enricher::Enricher,
    ) {
        self.panel = Some(Box::new(crate::view_fixmatch::FixMatchView::with_enricher(
            &item,
            Some(enricher),
        )));
    }
    pub fn panel_submit(&mut self) {
        self.submit();
    }

    pub fn panel_testing(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.busy())
    }

    pub fn panel_busy(&self) -> bool {
        self.panel_testing()
    }

    pub fn details_warning(&self) -> Option<&crate::view_details::Warn> {
        self.details.last().and_then(|d| d.warning())
    }

    pub fn details_have_guide(&self) -> bool {
        self.details.last().is_some_and(|d| !d.guide.is_empty())
    }

    pub fn phone_details(&self) -> Option<&DetailsView> {
        self.details.last()
    }

    pub fn details_poster_rect(&self) -> Option<Rect> {
        self.details.last().map(|d| d.poster_rect())
    }

    pub fn screen_name(&self) -> &'static str {
        match &self.screen {
            Page::Home(_) => "home",
            Page::Search(_) => "search",
            Page::Settings(_) => "settings",
            Page::Live(_) => "live",
            Page::Library(v) => match v.lib {
                Library::Movies => "movies",
                Library::Shows => "shows",
                Library::All => "library",
            },
        }
    }

    pub fn search_results(&self) -> Vec<String> {
        match &self.screen {
            Page::Search(s) => s.results.iter().map(|(i, _)| i.title.clone()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn search_pending(&self) -> bool {
        matches!(&self.screen, Page::Search(s) if s.is_searching())
    }

    pub fn search_query(&self) -> String {
        match &self.screen {
            Page::Search(s) => s.query_text().to_string(),
            _ => String::new(),
        }
    }

    pub fn search_suggestion(&self) -> Option<String> {
        match &self.screen {
            Page::Search(s) => s.suggestion.clone(),
            _ => None,
        }
    }

    pub fn search_spans(&self) -> Vec<Vec<std::ops::Range<usize>>> {
        match &self.screen {
            Page::Search(s) => s.spans.clone(),
            _ => Vec::new(),
        }
    }

    pub fn set_input_width(&mut self, w: f32) {
        self.input.set_width(w);
    }

    pub fn set_screen_facts(&mut self, density: f32, safe_dp: [f32; 4]) {
        self.env.screen = crate::layout::ScreenFacts::new(density, safe_dp);
    }

    fn set_input_screen(&mut self, w: f32, h: f32) {
        let facts = self.env.screen;
        self.input.set_scale(glass_bench_core::Scale::fit_touch(
            w,
            h,
            crate::layout::DESIGN_H,
            crate::layout::MIN_W,
            facts.density,
        ));
        self.input.set_safe_area(facts.safe.into());
    }

    pub fn phone_home(&self) -> Option<&HomeView> {
        match &self.screen {
            Page::Home(h) if h.is_phone() => Some(h),
            _ => None,
        }
    }

    pub fn phone_library(&self) -> Option<&LibraryView> {
        match &self.screen {
            Page::Library(v) if v.phone_on() => Some(v),
            _ => None,
        }
    }

    pub fn phone_search(&self) -> Option<&SearchView> {
        match &self.screen {
            Page::Search(s) if s.phone_on() => Some(s),
            _ => None,
        }
    }

    pub fn phone_live(&self) -> Option<&crate::view_live::LiveView> {
        match &self.screen {
            Page::Live(v) if v.phone_on() => Some(v),
            _ => None,
        }
    }

    pub fn on_phone(&self) -> bool {
        self.phone_home().is_some()
            || self.phone_library().is_some()
            || self.phone_search().is_some()
            || self.phone_live().is_some()
            || self.source_ui().is_some_and(|u| u.phone_screen().is_some())
    }

    pub fn settle(&mut self, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            self.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }
}

pub fn episode_line(s: &crate::playback::Session) -> Option<String> {
    let (season, episode) = (s.season?, s.episode?);
    let mut line = format!("Season {season}, episode {episode}");
    if let Some(name) = &s.episode_title {
        line.push_str(&format!(": {name}"));
    }
    Some(line)
}

pub fn end_clock_text(s: &crate::playback::Session, now: &dyn Fn() -> String) -> Option<String> {
    if s.duration <= 0.0 {
        return None;
    }
    let now_text = now();
    let (h, m) = now_text.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let left = ((s.duration - s.position).max(0.0) / 60.0).round() as u32;
    let total = h * 60 + m + left;
    Some(format!("{:02}:{:02}", (total / 60) % 24, total % 60))
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
