use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn diag_dir() -> Option<PathBuf> {
    std::env::var_os("TVBENCH_DIAG_DIR").map(PathBuf::from)
}

pub fn pinned_uptime(value: Option<&str>) -> Option<Duration> {
    value?.trim().parse::<u64>().ok().map(Duration::from_secs)
}

fn uptime() -> Option<Duration> {
    if let Some(pinned) = pinned_uptime(std::env::var("TVBENCH_UPTIME_SECS").ok().as_deref()) {
        return Some(pinned);
    }
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    let secs: f64 = text.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_secs_f64(secs))
}

pub fn panic_report(info: &std::panic::PanicHookInfo<'_>, uptime: Option<Duration>) -> String {
    let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "no message".to_string()
    };
    let place = info
        .location()
        .map(|l| format!("{}:{}", l.file(), l.line()))
        .unwrap_or_else(|| "unknown place".into());
    let thread = std::thread::current();
    format!(
        "panic in thread {} at {place}: {message}\nuptime={}s\n{}\n",
        thread.name().unwrap_or("unnamed"),
        uptime.map(|u| u.as_secs()).unwrap_or(0),
        std::backtrace::Backtrace::force_capture()
    )
}

pub fn write_panic(dir: &Path, report: &str) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join("panic.txt"), report);
}

pub fn write_gpu_event(dir: &Path, kind: &str, text: &str) {
    let _ = std::fs::create_dir_all(dir);
    let line = format!(
        "uptime={}s {kind}: {}\n",
        uptime().map(|u| u.as_secs()).unwrap_or(0),
        text.replace('\n', " ")
    );
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("gpu-errors.txt"))
    {
        let _ = f.write_all(line.as_bytes());
    }
}

static GPU_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn record_gpu_failure(text: &str) {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or(text);
    if let Ok(mut slot) = GPU_FAILURE.lock()
        && slot.is_none()
    {
        *slot = Some(first.trim().to_string());
    }
}

pub fn take_gpu_failure() -> Option<String> {
    GPU_FAILURE.lock().ok().and_then(|mut slot| slot.take())
}

#[derive(Default)]
pub struct GpuErrorLog {
    seen: std::collections::HashMap<String, u64>,
}

impl GpuErrorLog {
    const MAX_KINDS: usize = 32;

    pub fn admit(&mut self, text: &str) -> Option<String> {
        let key: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
        if self.seen.len() >= Self::MAX_KINDS && !self.seen.contains_key(&key) {
            self.seen.clear();
        }
        let count = self.seen.entry(key).or_insert(0);
        *count += 1;
        match *count {
            1 => Some(text.to_string()),
            n if n.is_power_of_two() && n >= 1024 => Some(format!("{n} times so far: {text}")),
            _ => None,
        }
    }
}

pub fn install_gpu_handlers(device: &wgpu::Device, dir: Option<PathBuf>) {
    let on_error = dir.clone();
    let log = std::sync::Mutex::new(GpuErrorLog::default());
    device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
        let text = e.to_string();
        record_gpu_failure(&text);
        let Some(line) = log.lock().ok().and_then(|mut l| l.admit(&text)) else {
            return;
        };
        log::error!("gpu error: {line}");
        if let Some(d) = &on_error {
            write_gpu_event(d, "uncaptured gpu error", &line);
        }
    }));
    device.set_device_lost_callback(move |reason, message| {
        let text = format!("{reason:?}: {message}");
        log::error!("gpu device lost: {text}");
        if let Some(d) = &dir {
            write_gpu_event(d, "gpu device lost", &text);
        }
    });
}

pub fn install_panic_hook(dir: Option<PathBuf>) {
    thread_local! {
        static REPORTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = panic_report(info, uptime());
        let outer = !REPORTED.with(|r| r.replace(true));
        if outer {
            log::error!("{}", report.trim_end());
            crate::logging::flush_for_panic();
            if !crate::logging::is_installed() {
                eprintln!("tvbench: {report}");
            }
        }
        if let Some(dir) = &dir {
            write_panic(dir, &report);
        }
        previous(info);
        if outer {
            REPORTED.with(|r| r.set(false));
        }
    }));
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SystemInfo {
    pub uptime_secs: Option<u64>,
    pub boot_count: Option<u32>,
    pub previous: Option<String>,
    pub launcher_restarts: u32,
    pub undervoltage_now: Option<bool>,
    pub undervoltage_events: u32,
    pub restarts: Option<String>,
}

fn state_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().to_string())
}

impl SystemInfo {
    pub fn read(dir: Option<&Path>, uptime_secs: Option<u64>, hwmon: &Path) -> SystemInfo {
        let mut info = SystemInfo {
            uptime_secs,
            undervoltage_now: undervoltage_flag(hwmon),
            ..SystemInfo::default()
        };
        let Some(dir) = dir else { return info };
        if let Ok(state) = std::fs::read_to_string(dir.join("state.env")) {
            info.boot_count = state_value(&state, "boot_count").and_then(|v| v.parse().ok());
            info.previous = state_value(&state, "previous");
            info.undervoltage_events = state_value(&state, "undervoltage_events")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs());
        if let (Ok(boots), Ok(now), Some(uptime)) = (
            std::fs::read_to_string(dir.join("boots.txt")),
            now,
            uptime_secs,
        ) {
            info.restarts = tv_core::power::restarts_label(&boots, now, uptime);
        }
        info.launcher_restarts = std::fs::read_to_string(dir.join("launcher-stops-total"))
            .map(|t| t.lines().count() as u32)
            .unwrap_or(0);
        info
    }

    pub fn load() -> SystemInfo {
        SystemInfo::read(
            diag_dir().as_deref(),
            uptime().map(|u| u.as_secs()),
            Path::new("/sys/class/hwmon"),
        )
    }

    pub fn uptime_label(&self) -> String {
        match self.uptime_secs {
            None => "Unknown".into(),
            Some(s) if s >= 3600 => format!("{} h {} min", s / 3600, s % 3600 / 60),
            Some(s) if s >= 60 => format!("{} min {} s", s / 60, s % 60),
            Some(s) => format!("{s} s"),
        }
    }

    pub fn previous_label(&self) -> &str {
        match self.previous.as_deref() {
            Some("clean") => "clean shutdown",
            Some("unclean") => "unclean, power was cut or the box reset",
            Some("none") => "first boot",
            _ => "unknown",
        }
    }

    pub fn undervoltage_label(&self) -> &'static str {
        match self.undervoltage_now {
            Some(true) => "undervoltage now",
            Some(false) if self.undervoltage_events > 0 => "undervoltage before",
            Some(false) => "power ok",
            None => "power unknown",
        }
    }

    pub fn hint(&self) -> String {
        let boot = self
            .boot_count
            .map(|n| format!("Boot {n}"))
            .unwrap_or_else(|| "Boot unknown".into());
        let restarts = self
            .restarts
            .as_deref()
            .map(|r| format!(", {r}"))
            .unwrap_or_default();
        format!(
            "{boot}, last: {}, launcher restarts {}, {}{restarts}",
            self.previous_label(),
            self.launcher_restarts,
            self.undervoltage_label()
        )
    }
}

fn undervoltage_flag(hwmon: &Path) -> Option<bool> {
    for entry in std::fs::read_dir(hwmon).ok()?.flatten() {
        let dir = entry.path();
        let name = std::fs::read_to_string(dir.join("name")).unwrap_or_default();
        if name.trim() != "rpi_volt" {
            continue;
        }
        let alarm = std::fs::read_to_string(dir.join("in0_lcrit_alarm")).ok()?;
        return Some(alarm.trim() == "1");
    }
    None
}
