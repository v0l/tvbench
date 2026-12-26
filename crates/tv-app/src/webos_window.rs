#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::frame_pump::{Acquired, FramePump, FrameSurface};
use tv_app::stage::Stage;
use tv_app::webos_host::{
    Lifecycle, Out, SDL_EVENT_BYTES, WindowHost, decode_sdl, open_window, parse_size,
    pick_present_mode, translate,
};

const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_WINDOW_SHOWN: u32 = 0x4;
const SDL_WINDOW_FULLSCREEN_DESKTOP: u32 = 0x1001;
const SDL_SUBSYSTEM_WAYLAND: i32 = 6;
const LIBRARY: &str = "libSDL2-2.0.so.0";

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct DisplayMode {
    format: u32,
    w: c_int,
    h: c_int,
    refresh: c_int,
    driverdata: usize,
}

#[repr(C, align(8))]
struct WmInfo {
    version: [u8; 3],
    subsystem: i32,
    display: *mut c_void,
    surface: *mut c_void,
    rest: [usize; 28],
}

struct Sdl {
    lib: libloading::Library,
}

impl Sdl {
    fn load() -> Result<Sdl> {
        let lib = unsafe { libloading::Library::new(LIBRARY) }
            .map_err(|e| anyhow!("cannot load {LIBRARY}: {e}"))?;
        Ok(Sdl { lib })
    }

    fn sym<T>(&self, name: &str) -> Result<libloading::Symbol<'_, T>> {
        unsafe { self.lib.get(name.as_bytes()) }
            .map_err(|e| anyhow!("{LIBRARY} has no {name}: {e}"))
    }

    fn error(&self) -> String {
        let Ok(f) = self.sym::<unsafe extern "C" fn() -> *const c_char>("SDL_GetError") else {
            return String::new();
        };
        let p = unsafe { f() };
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }

    fn set_hint(&self, name: &str, value: &str) {
        if let Ok(f) =
            self.sym::<unsafe extern "C" fn(*const c_char, *const c_char) -> c_int>("SDL_SetHint")
        {
            let (n, v) = (CString::new(name).unwrap(), CString::new(value).unwrap());
            unsafe { f(n.as_ptr(), v.as_ptr()) };
        }
    }

    fn modes(&self) -> Vec<(u32, u32)> {
        let (Ok(count), Ok(get)) = (
            self.sym::<unsafe extern "C" fn(c_int) -> c_int>("SDL_GetNumDisplayModes"),
            self.sym::<unsafe extern "C" fn(c_int, c_int, *mut DisplayMode) -> c_int>(
                "SDL_GetDisplayMode",
            ),
        ) else {
            return Vec::new();
        };
        let n = unsafe { count(0) }.max(0);
        let mut out = Vec::new();
        for i in 0..n {
            let mut m = DisplayMode::default();
            if unsafe { get(0, i, &mut m) } == 0 && m.w > 0 && m.h > 0 {
                let size = (m.w as u32, m.h as u32);
                if !out.contains(&size) {
                    out.push(size);
                }
            }
        }
        out
    }
}

struct SdlHost<'a> {
    sdl: &'a Sdl,
    window: *mut c_void,
}

impl WindowHost for SdlHost<'_> {
    fn output_modes(&self) -> Vec<(u32, u32)> {
        self.sdl.modes()
    }

    fn create_fullscreen(&mut self, size: (u32, u32)) -> Result<(u32, u32), String> {
        let create = self
            .sdl
            .sym::<unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void>(
                "SDL_CreateWindow",
            )
            .map_err(|e| e.to_string())?;
        let title = CString::new("tvbench").unwrap();
        let w = unsafe {
            create(
                title.as_ptr(),
                0,
                0,
                size.0 as c_int,
                size.1 as c_int,
                SDL_WINDOW_SHOWN | SDL_WINDOW_FULLSCREEN_DESKTOP,
            )
        };
        if w.is_null() {
            return Err(format!("SDL_CreateWindow: {}", self.sdl.error()));
        }
        self.window = w;
        let get = self
            .sdl
            .sym::<unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int)>("SDL_GetWindowSize")
            .map_err(|e| e.to_string())?;
        let (mut aw, mut ah) = (0, 0);
        unsafe { get(w, &mut aw, &mut ah) };
        Ok((aw.max(1) as u32, ah.max(1) as u32))
    }
}

#[derive(Debug)]
struct WaylandDisplay(NonNull<c_void>);

unsafe impl Send for WaylandDisplay {}
unsafe impl Sync for WaylandDisplay {}

impl wgpu::rwh::HasDisplayHandle for WaylandDisplay {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        let raw =
            wgpu::rwh::RawDisplayHandle::Wayland(wgpu::rwh::WaylandDisplayHandle::new(self.0));
        Ok(unsafe { wgpu::rwh::DisplayHandle::borrow_raw(raw) })
    }
}

struct WindowSurface {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl FrameSurface for WindowSurface {
    type Frame = wgpu::SurfaceTexture;
    type Config = wgpu::SurfaceConfiguration;

    fn acquire(&mut self) -> Acquired<Self::Frame> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Acquired::Frame(f),
            wgpu::CurrentSurfaceTexture::Outdated => Acquired::Outdated,
            _ => Acquired::Retry,
        }
    }

    fn configure(&mut self, config: &Self::Config) {
        tv_app::surface_plan::log_configure(config);
        self.surface.configure(&self.device, config);
    }

    fn present(&mut self, frame: Self::Frame) {
        self.queue.present(frame);
    }
}

struct Log;

impl Log {
    fn open() -> Log {
        Log
    }

    fn line(&mut self, text: &str) {
        log::info!(target: "tv_app::webos", "{text}");
    }
}

struct Autoplay {
    plan: std::collections::VecDeque<(String, f32)>,
    lineup: Option<tv_app::jobs::Job<Vec<tv_app::data::LiveEntry>>>,
    entries: Vec<tv_app::data::LiveEntry>,
    current: Option<(String, Instant, f32)>,
    last_report: Instant,
}

fn autoplay_url(name: &str) -> Option<&str> {
    tv_app::playback::autoplay_target(name).map(|(url, _)| url)
}

impl Autoplay {
    fn apply_due_changes(&mut self, app: &mut App, log: &mut Log, elapsed_secs: f32) {
        while let Some((name, at)) = self.plan.front()
            && elapsed_secs >= *at
        {
            if let Some(preference) = tv_app::playback::autoplay_preference(name) {
                log.line(&format!(
                    "autoplay audio preference {} set",
                    preference.label()
                ));
                app.set_audio_preference(preference);
            } else if let Some(track) = tv_app::playback::autoplay_audio_track(name) {
                log.line(&format!("autoplay audio track {track} chosen"));
                app.playback.player.set_audio(track);
            } else {
                break;
            }
            self.plan.pop_front();
        }
    }

    fn from_file(app: &App) -> Option<Autoplay> {
        let text =
            std::fs::read_to_string(tv_app::config::config_dir().join("autoplay.txt")).ok()?;
        let plan: std::collections::VecDeque<(String, f32)> = text
            .lines()
            .filter_map(|l| {
                let (secs, name) = l.trim().split_once(' ')?;
                Some((name.trim().to_string(), secs.parse().ok()?))
            })
            .collect();
        if plan.is_empty() {
            return None;
        }
        let only_urls = plan.iter().all(|(n, _)| {
            autoplay_url(n).is_some()
                || tv_app::playback::autoplay_preference(n).is_some()
                || tv_app::playback::autoplay_audio_track(n).is_some()
        });
        Some(Autoplay {
            plan,
            lineup: (!only_urls).then(|| app.env.data.channels_job()),
            entries: Vec::new(),
            current: None,
            last_report: Instant::now(),
        })
    }

    fn tick(&mut self, app: &mut App, log: &mut Log) {
        if let Some(job) = &mut self.lineup {
            if let Some(list) = job.poll() {
                log.line(&format!(
                    "autoplay lineup {}",
                    tv_core::count::counted(list.len(), "service")
                ));
                self.entries = list;
                self.lineup = None;
            } else if !job.is_pending() {
                log.line("autoplay lineup failed");
                self.lineup = None;
                self.plan.clear();
            }
            return;
        }
        if let Some((name, since, secs)) = self.current.clone() {
            self.apply_due_changes(app, log, since.elapsed().as_secs_f32());
            if self.last_report.elapsed().as_secs_f32() >= 5.0 {
                self.last_report = Instant::now();
                let reading = app.playback.player.reading();
                let audio = app.playback.player.audio_reading();
                log.line(&format!(
                    "autoplay {name} t={:.0}s phase {:?} fps {:?} decoder {:?} size {:?} presented {:?} position {:?} audio {:?}",
                    since.elapsed().as_secs_f32(),
                    app.playback_phase(),
                    reading.fps,
                    reading.decoder,
                    reading.decoded_size,
                    reading.presented,
                    app.playback_position(),
                    audio
                ));
            }
            if since.elapsed().as_secs_f32() >= secs {
                app.stop_channel();
                log.line(&format!("autoplay {name} stopped after {secs:.0}s"));
                self.current = None;
                self.last_report = Instant::now() + Duration::from_secs(40);
            }
            return;
        }
        if self.last_report > Instant::now() {
            return;
        }
        self.apply_due_changes(app, log, f32::MAX);
        let Some((name, secs)) = self.plan.pop_front() else {
            return;
        };
        if let Some((url, start)) = tv_app::playback::autoplay_target(&name) {
            match app.playback_option_rows_for_url(url) {
                Ok(rows) => {
                    for r in rows {
                        log.line(&format!(
                            "autoplay option [{}] {} | {}",
                            r.value, r.title, r.detail
                        ));
                    }
                }
                Err(why) => log.line(&format!("autoplay options failed: {why}")),
            }
            log.line(&format!("autoplay url {url} from {start} s for {secs:.0}s"));
            app.play_url(url, "autoplay", start);
            self.current = Some((name, Instant::now(), secs));
            self.last_report = Instant::now();
            return;
        }
        match self
            .entries
            .iter()
            .find(|e| e.item.title.eq_ignore_ascii_case(&name))
        {
            Some(e) => {
                log.line(&format!("autoplay tune {name} for {secs:.0}s"));
                app.play_channel(e.item.id.clone());
                self.current = Some((name, Instant::now(), secs));
                self.last_report = Instant::now();
            }
            None => log.line(&format!("autoplay {name} not in the lineup")),
        }
    }
}

const RAW_LOG_LIMIT: u64 = 600;
const SLOW_FRAME_MS: f32 = 50.0;
const SLOW_FRAME_LOG_LIMIT: u32 = 200;

#[derive(Default)]
struct StageTimes {
    step: f32,
    interval: f32,
    acquire: f32,
    paint: f32,
    render: f32,
    prepare: f32,
    encode: f32,
    submit: f32,
    texts: usize,
    hidden: usize,
    opaque: usize,
    lean: usize,
    quads: usize,
    draws: usize,
    passes: usize,
}

impl StageTimes {
    fn take_line(&mut self, frames: f32) -> String {
        let t = std::mem::take(self);
        format!(
            "interval_ms {:.1} step_ms {:.2} acquire_ms {:.2} paint_ms {:.2} render_ms {:.2} (prepare {:.2} encode {:.2} submit {:.2}) quads {:.0} (hidden {:.0} opaque {:.0} lean {:.0}) texts {:.0} draws {:.0} passes {:.1}",
            t.interval / frames,
            t.step / frames,
            t.acquire / frames,
            t.paint / frames,
            t.render / frames,
            t.prepare / frames,
            t.encode / frames,
            t.submit / frames,
            t.quads as f32 / frames,
            t.hidden as f32 / frames,
            t.opaque as f32 / frames,
            t.lean as f32 / frames,
            t.texts as f32 / frames,
            t.draws as f32 / frames,
            t.passes as f32 / frames
        )
    }
}

fn memory_line() -> String {
    let rss = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|t| {
            t.split_whitespace()
                .nth(1)
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map(|pages| pages * 4)
        .unwrap_or(0);
    let available = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("MemAvailable:"))
                .and_then(|l| l.split_whitespace().nth(1).map(String::from))
        })
        .unwrap_or_default();
    format!("rss_kb {rss} mem_available_kb {available}")
}

#[repr(C)]
struct SdlRect {
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
}

struct ExportedPlane {
    lib: libloading::Library,
    ndl: Option<libloading::Library>,
    id: Option<CString>,
}

const NDL_LIBRARY: &str = "libNDL_directmedia.so.1";

impl ExportedPlane {
    fn open() -> Result<ExportedPlane> {
        let lib = unsafe { libloading::Library::new(LIBRARY) }
            .map_err(|e| anyhow!("cannot load {LIBRARY}: {e}"))?;
        let ndl = unsafe { libloading::Library::new(NDL_LIBRARY) }.ok();
        Ok(ExportedPlane { lib, ndl, id: None })
    }

    fn ndl_call(&self, name: &[u8], arg: Option<&CStr>, state: c_int) -> Option<c_int> {
        let ndl = self.ndl.as_ref()?;
        match arg {
            Some(text) => {
                let f = unsafe { ndl.get::<unsafe extern "C" fn(*const c_char) -> c_int>(name) }
                    .ok()?;
                Some(unsafe { f(text.as_ptr()) })
            }
            None => {
                let f = unsafe { ndl.get::<unsafe extern "C" fn(c_int) -> c_int>(name) }.ok()?;
                Some(unsafe { f(state) })
            }
        }
    }

    fn ndl_ready(&self) {
        let Some(ndl) = self.ndl.as_ref() else { return };
        let done = unsafe {
            ndl.get::<unsafe extern "C" fn() -> bool>(b"NDL_DirectMedia_DL_IsInitialized")
        }
        .map(|f| unsafe { f() })
        .unwrap_or(true);
        if !done
            && let Ok(init) = unsafe {
                ndl.get::<unsafe extern "C" fn() -> bool>(b"NDL_DirectMedia_DL_Initialize")
            }
        {
            let ok = unsafe { init() };
            log::info!(target: "tv_app::webos", "webos NDL loader initialised {ok}");
        }
    }

    fn error(&self) -> String {
        let Ok(f) = (unsafe {
            self.lib
                .get::<unsafe extern "C" fn() -> *const c_char>(b"SDL_GetError")
        }) else {
            return String::new();
        };
        let p = unsafe { f() };
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }
}

impl lumina_video_core::player_api::VideoPlane for ExportedPlane {
    fn window(&mut self) -> Result<String, String> {
        if let Some(id) = &self.id {
            return Ok(id.to_string_lossy().into_owned());
        }
        let create = unsafe {
            self.lib
                .get::<unsafe extern "C" fn(c_int) -> *const c_char>(
                    b"SDL_webOSCreateExportedWindow",
                )
        }
        .map_err(|e| e.to_string())?;
        let raw = unsafe { create(0) };
        if raw.is_null() {
            return Err(format!("SDL_webOSCreateExportedWindow: {}", self.error()));
        }
        let id = unsafe { CStr::from_ptr(raw) }.to_owned();
        let text = id.to_string_lossy().into_owned();
        self.ndl_ready();
        let set = if std::env::var("HWMEDIA_WEBOS_PIPELINE").as_deref() == Ok("ndl") {
            self.ndl_call(b"NDL_DirectMediaSetWindowId", Some(&id), 0)
        } else {
            None
        };
        log::info!(target: "tv_app::webos", "webos exported video window {text}, NDL window id {set:?}");
        self.id = Some(id);
        Ok(text)
    }

    fn place(&mut self, video: (u32, u32), rect: lumina_video_core::player_api::VideoRect) {
        let Some(id) = &self.id else { return };
        let Ok(set) = (unsafe {
            self.lib
                .get::<unsafe extern "C" fn(*const c_char, *const SdlRect, *const SdlRect)>(
                    b"SDL_webOSSetExportedWindow",
                )
        }) else {
            return;
        };
        let source = SdlRect {
            x: 0,
            y: 0,
            w: video.0 as c_int,
            h: video.1 as c_int,
        };
        let dest = SdlRect {
            x: rect.x,
            y: rect.y,
            w: rect.width as c_int,
            h: rect.height as c_int,
        };
        unsafe { set(id.as_ptr(), &source, &dest) };
        let direct = std::env::var("HWMEDIA_WEBOS_PIPELINE").as_deref() == Ok("ndl");
        let state = if direct {
            self.ndl_call(b"NDL_DirectMediaSetAppState", None, 0)
        } else {
            None
        };
        log::info!(target: "tv_app::webos", "webos video plane {}x{} at {rect:?}, foreground {state:?}", video.0, video.1);
    }

    fn render_queue(&mut self) -> Option<u32> {
        let ndl = self.ndl.as_ref()?;
        let f = unsafe {
            ndl.get::<unsafe extern "C" fn(*mut c_int) -> c_int>(
                b"NDL_DirectVideoGetRenderBufferLength",
            )
        }
        .ok()?;
        let mut len: c_int = 0;
        (unsafe { f(&mut len) } == 0).then_some(len.max(0) as u32)
    }
}

impl Drop for ExportedPlane {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else { return };
        if let Ok(destroy) = unsafe {
            self.lib
                .get::<unsafe extern "C" fn(*const c_char)>(b"SDL_webOSDestroyExportedWindow")
        } {
            unsafe { destroy(id.as_ptr()) };
        }
    }
}

fn log_raw_event(log: &mut Log, raw: &[u8; SDL_EVENT_BYTES], logged: &mut u64, motion: &mut u64) {
    let kind = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
    if kind == 0x400 {
        *motion += 1;
        if *motion % 200 != 1 {
            return;
        }
    }
    if *logged >= RAW_LOG_LIMIT {
        return;
    }
    *logged += 1;
    let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    log.line(&format!("sdl event type {kind:#x} raw {hex}"));
}

fn name_the_app() {
    if std::env::var_os(hwmedia::webos::APP_ID_ENV).is_none() {
        unsafe { std::env::set_var(hwmedia::webos::APP_ID_ENV, tv_update::webos::APP_ID) };
    }
}

type Layer = lumina_video_core::player_builder::PresentedLayer;

fn platform_layer(size: (u32, u32)) -> Result<Option<Layer>> {
    Layer::platform(size)
        .map(|l| ExportedPlane::open().map(|p| l.with_plane(Box::new(p))))
        .transpose()
}

fn start_sdl() -> Result<Sdl> {
    let sdl = Sdl::load()?;
    sdl.set_hint("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
    sdl.set_hint("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT", "true");
    let init = sdl.sym::<unsafe extern "C" fn(u32) -> c_int>("SDL_Init")?;
    if unsafe { init(SDL_INIT_VIDEO) } != 0 {
        return Err(anyhow!("SDL_Init: {}", sdl.error()));
    }
    Ok(sdl)
}

pub fn check_layer() -> Result<Option<Layer>, String> {
    name_the_app();
    let open = || {
        let sdl = start_sdl()?;
        let mut host = SdlHost {
            sdl: &sdl,
            window: std::ptr::null_mut(),
        };
        let config = open_window(&mut host, None).map_err(|e| anyhow!(e))?;
        platform_layer(config.size)
    };
    open().map_err(|e: anyhow::Error| format!("the TV gave the check no window: {e:#}"))
}

pub fn provide_platform() {
    tv_app::webos_update::provide_data_dir();
}

pub fn run() -> Result<()> {
    tv_app::webos_update::point_config_dir_at_data_dir();
    name_the_app();
    if std::env::var_os("TVBENCH_DIAG_DIR").is_none() {
        let diag = tv_app::config::config_dir().join("diag");
        let _ = std::fs::create_dir_all(&diag);
        unsafe { std::env::set_var("TVBENCH_DIAG_DIR", diag) };
    }
    if std::env::var_os("RUST_BACKTRACE").is_none() {
        unsafe { std::env::set_var("RUST_BACKTRACE", "1") };
    }
    let mut log = Log::open();
    if let Some(boot) = tv_app::webos_update::boot_check_at_start(tv_app::updates::CURRENT_VERSION)
    {
        log.line(&format!("update boot check {boot:?}"));
    }
    let result = run_webos_window(&mut log);
    if let Err(e) = &result {
        log.line(&format!("webos window failed: {e}"));
    }
    result
}

fn run_webos_window(log: &mut Log) -> Result<()> {
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    let sdl = start_sdl()?;
    let requested = std::env::var("TVBENCH_WEBOS_SIZE")
        .ok()
        .and_then(|v| parse_size(&v));
    let mut host = SdlHost {
        sdl: &sdl,
        window: std::ptr::null_mut(),
    };
    let config = open_window(&mut host, requested).map_err(|e| anyhow!(e))?;
    let window = host.window;
    log.line(&format!(
        "webos window {}x{} modes {:?}{}",
        config.size.0,
        config.size.1,
        sdl.modes(),
        config.note.map(|n| format!(" ({n})")).unwrap_or_default()
    ));

    let get_info =
        sdl.sym::<unsafe extern "C" fn(*mut c_void, *mut WmInfo) -> c_int>("SDL_GetWindowWMInfo")?;
    let mut info = WmInfo {
        version: [2, 0, 14],
        subsystem: 0,
        display: std::ptr::null_mut(),
        surface: std::ptr::null_mut(),
        rest: [0; 28],
    };
    if unsafe { get_info(window, &mut info) } == 0 {
        return Err(anyhow!("SDL_GetWindowWMInfo: {}", sdl.error()));
    }
    if info.subsystem != SDL_SUBSYSTEM_WAYLAND {
        return Err(anyhow!(
            "SDL window is not a wayland window ({})",
            info.subsystem
        ));
    }
    let display = NonNull::new(info.display).ok_or_else(|| anyhow!("no wl_display"))?;
    let wl_surface = NonNull::new(info.surface).ok_or_else(|| anyhow!("no wl_surface"))?;

    let mut desc =
        wgpu::InstanceDescriptor::new_with_display_handle(Box::new(WaylandDisplay(display)));
    desc.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(desc);
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Wayland(
            wgpu::rwh::WaylandDisplayHandle::new(display),
        )),
        raw_window_handle: wgpu::rwh::RawWindowHandle::Wayland(
            wgpu::rwh::WaylandWindowHandle::new(wl_surface),
        ),
    };
    let surface = unsafe { instance.create_surface_unsafe(target)? };
    let gpu = Arc::new(Gpu::with_instance(instance, Some(&surface))?);
    tv_app::diag::install_gpu_handlers(&gpu.device, tv_app::diag::diag_dir());
    let adapter = gpu.adapter.get_info();
    log.line(&format!(
        "webos adapter {:?} {:?}",
        adapter.name, adapter.backend
    ));

    let caps = surface.get_capabilities(&gpu.adapter);
    let mode = pick_present_mode(&caps.present_modes);
    log.line(&tv_app::webos_host::describe_capabilities(
        &caps.formats,
        &caps.present_modes,
        mode,
    ));
    let mut surface_config = surface
        .get_default_config(&gpu.adapter, config.size.0, config.size.1)
        .ok_or_else(|| anyhow!("surface not supported"))?;
    surface_config.present_mode = mode;
    surface_config.format = surface_config.format.remove_srgb_suffix();
    surface_config.view_formats = vec![];
    surface_config.desired_maximum_frame_latency = 1;
    surface.configure(&gpu.device, &surface_config);

    let mut stage = Stage::with_gpu(gpu.clone())?;
    stage.r.direct_present = true;
    let mut app = App::from_config();
    app.use_system_clipboard();
    app.use_remote_key_names(tv_app::webos_input::hint_names());
    let layer = platform_layer(config.size)?;
    app.use_lumina_layered(gpu.clone(), &mut stage, layer, tv_app::bitstream_output());
    app.set_refresh_hz(60.0);
    tv_app::remote_boot::attach_from_env(&mut app);

    let pump = FramePump::spawn(
        WindowSurface {
            surface,
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
        },
        || {},
    );
    pump.configure(surface_config.clone());

    let mut autoplay = Autoplay::from_file(&app);
    let poll = sdl.sym::<unsafe extern "C" fn(*mut u8) -> c_int>("SDL_PollEvent")?;
    let mut raw = [0u8; SDL_EVENT_BYTES];
    let mut suspended = false;
    let mut last = Instant::now();
    let mut frames = 0u64;
    let mut motion_events = 0u64;
    let mut raw_logged = 0u64;
    let mut last_rss = Instant::now();
    let mut render_ms_total = 0.0f32;
    let mut stages = StageTimes::default();
    let mut slow_frames = 0u32;
    let started = Instant::now();
    let mut closing = false;
    while !closing && !app.quit {
        while unsafe { poll(raw.as_mut_ptr()) } != 0 {
            log_raw_event(log, &raw, &mut raw_logged, &mut motion_events);
            let Some(event) = decode_sdl(&raw) else {
                continue;
            };
            for out in translate(event) {
                match out {
                    Out::Input(ev) => {
                        log.line(&format!("key event {ev:?}"));
                        app.input(ev)
                    }
                    Out::Focus(_) => {}
                    Out::Resize(w, h) => {
                        surface_config.width = w;
                        surface_config.height = h;
                        pump.configure(surface_config.clone());
                    }
                    Out::Lifecycle(Lifecycle::Suspend) => {
                        app.save_state();
                        suspended = true;
                        log.line("webos suspended, state saved");
                    }
                    Out::Lifecycle(Lifecycle::Resume) => {
                        suspended = false;
                        log.line("webos resumed");
                    }
                    Out::Lifecycle(Lifecycle::Close) => {
                        app.save_state();
                        log.line("webos closing, state saved");
                        closing = true;
                    }
                }
            }
        }
        if suspended {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        if last_rss.elapsed() >= Duration::from_secs(5) {
            last_rss = Instant::now();
            log.line(&format!(
                "webos alive frames {frames} {} loop_s {:.1}",
                memory_line(),
                started.elapsed().as_secs_f32()
            ));
        }
        pump.want_frame();
        if let Some(a) = &mut autoplay {
            a.tick(&mut app, log);
        }
        let Some(ready) = pump.take() else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        let now = Instant::now();
        let raw_interval_ms = now.duration_since(last).as_secs_f32() * 1000.0;
        let dt = now.duration_since(last).as_secs_f32().min(0.1);
        last = now;
        app.step(dt);
        let step_ms = now.elapsed().as_secs_f32() * 1000.0;
        if let Some(line) = app.metrics_log_line(started.elapsed().as_secs_f64()) {
            log.line(&line);
        }
        let frame = ready.frame;
        let view = frame.texture.create_view(&Default::default());
        let paint_started = Instant::now();
        let p = app.paint(
            &mut stage,
            surface_config.width as f32,
            surface_config.height as f32,
        );
        let built_ms = paint_started.elapsed().as_secs_f32() * 1000.0;
        stages.paint += built_ms;
        let render_started = Instant::now();
        if let Err(e) = stage.r.render_to(&p, Some((&view, surface_config.format))) {
            log.line(&format!("render: {e}"));
        }
        let rendered_ms = render_started.elapsed().as_secs_f32() * 1000.0;
        stages.render += rendered_ms;
        stages.prepare += stage.r.stats.prepare_ms;
        stages.encode += stage.r.stats.encode_ms;
        stages.submit += stage.r.stats.submit_ms;
        stages.texts += stage.r.stats.texts;
        stages.hidden += stage.r.stats.hidden_quads;
        stages.opaque += stage.r.stats.opaque_quads;
        stages.lean += stage.r.stats.lean_quads;
        stages.step += step_ms;
        stages.interval += raw_interval_ms;
        stages.acquire += ready.waited.as_secs_f32() * 1000.0;
        stages.quads += stage.r.stats.quads;
        stages.draws += stage.r.stats.draws;
        stages.passes += stage.r.stats.passes;
        let present_started = Instant::now();
        pump.present(frame);
        app.note_frame_parts(
            built_ms,
            rendered_ms,
            present_started.elapsed().as_secs_f32() * 1000.0,
        );
        let frame_ms = now.elapsed().as_secs_f32() * 1000.0;
        if frame_ms > SLOW_FRAME_MS {
            slow_frames += 1;
            if slow_frames <= SLOW_FRAME_LOG_LIMIT {
                log.line(&format!(
                    "slow frame {frame_ms:.0} ms: step {step_ms:.0} ms, paint and render {:.0} ms, player {:.0} ms",
                    frame_ms - step_ms,
                    app.last_player_poll_ms()
                ));
            }
        }
        app.note_frame(frame_ms);
        frames += 1;
        render_ms_total += now.elapsed().as_secs_f32() * 1000.0;
        if frames.is_multiple_of(120) {
            log.line(&format!(
                "webos frames {frames} window {}x{} render_ms_avg {:.2} elapsed_s {:.1} {} quality {:?} scale {:.2}",
                surface_config.width,
                surface_config.height,
                render_ms_total / 120.0,
                started.elapsed().as_secs_f32(),
                stages.take_line(120.0),
                stage.r.quality,
                stage.r.render_scale
            ));
            render_ms_total = 0.0;
        }
        if frames == 1 {
            log.line("webos first frame presented");
            if let Some(dir) = tv_app::webos_update::data_dir() {
                tv_update::webos::mark_started_ok(&dir);
            }
        }
    }
    drop(pump);
    let quit = sdl.sym::<unsafe extern "C" fn()>("SDL_Quit")?;
    unsafe { quit() };
    Ok(())
}

pub fn run_bench(_opts: tv_app::bench::options::Options) -> Result<()> {
    Err(anyhow!(
        "the benchmark window is not available on webOS yet, use the headless path"
    ))
}
