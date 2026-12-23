use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const USER_HZ: f64 = 100.0;
pub const TOP_PROCESSES: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t: f64,
    pub cpu_pct: Vec<f32>,
    pub load1: Option<f32>,
    pub runnable: Option<u32>,
    pub mem_available_kb: Option<u64>,
    pub swap_used_kb: Option<u64>,
    pub freq_khz: Vec<(String, u64)>,
    pub temp_c: Option<f32>,
    pub throttled: Option<u32>,
    pub undervoltage: Option<bool>,
    pub gpu_hz: Option<u64>,
    pub gpu_busy_pct: Option<f32>,
    pub drm_mode: Option<String>,
    pub link: Option<String>,
    pub top_processes: Vec<(String, f32)>,
    pub top_threads: Vec<(String, f32)>,
}

impl Sample {
    pub fn is_throttled(&self) -> bool {
        const NOW: u32 = 0x1 | 0x2 | 0x4 | 0x8;
        self.throttled.is_some_and(|t| t & NOW != 0) || self.undervoltage == Some(true)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Roots {
    pub proc: PathBuf,
    pub sys: PathBuf,
    pub hdmi_state: PathBuf,
}

impl Roots {
    pub fn real() -> Roots {
        Roots {
            proc: "/proc".into(),
            sys: "/sys".into(),
            hdmi_state: std::env::var_os("TVBENCH_HDMI_STATE")
                .map(PathBuf::from)
                .unwrap_or_else(default_hdmi_state),
        }
    }
}

#[cfg(feature = "os")]
fn default_hdmi_state() -> PathBuf {
    crate::hdmi_link::DEFAULT_STATE_FILE.into()
}

#[cfg(not(feature = "os"))]
fn default_hdmi_state() -> PathBuf {
    PathBuf::from("/nonexistent/hdmi-state")
}

type TicksByPid = HashMap<(u32, u32), (String, u64)>;
type TicksByTid = HashMap<u32, (String, u64)>;

struct Prev {
    t: f64,
    cores: Vec<(u64, u64)>,
    procs: HashMap<(u32, u32), (String, u64)>,
    threads: HashMap<u32, (String, u64)>,
    gpu_ns: Option<u64>,
}

pub struct SysReader {
    roots: Roots,
    prev: Option<Prev>,
    pid: u32,
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

fn read_num<T: std::str::FromStr>(p: &Path) -> Option<T> {
    read(p)?.trim().parse().ok()
}

pub fn parse_cpu_lines(stat: &str) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for line in stat.lines() {
        let mut it = line.split_whitespace();
        let Some(name) = it.next() else { continue };
        let is_core = name
            .strip_prefix("cpu")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !is_core {
            continue;
        }
        let v: Vec<u64> = it.filter_map(|x| x.parse().ok()).collect();
        if v.len() < 4 {
            continue;
        }
        let idle = v[3] + v.get(4).copied().unwrap_or(0);
        let total: u64 = v.iter().take(8).sum();
        out.push((total, idle));
    }
    out
}

pub fn status_rss_kb(status: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

pub fn parse_meminfo(text: &str) -> (Option<u64>, Option<u64>) {
    let mut fields: HashMap<&str, u64> = HashMap::new();
    for line in text.lines() {
        if let Some((k, rest)) = line.split_once(':')
            && let Some(n) = rest.split_whitespace().next().and_then(|n| n.parse().ok())
        {
            fields.insert(k, n);
        }
    }
    let avail = fields.get("MemAvailable").copied();
    let swap = match (fields.get("SwapTotal"), fields.get("SwapFree")) {
        (Some(t), Some(f)) => Some(t.saturating_sub(*f)),
        _ => None,
    };
    (avail, swap)
}

pub fn parse_pid_stat(text: &str) -> Option<(String, u64)> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_string();
    let rest: Vec<&str> = text.get(close + 2..)?.split_whitespace().collect();
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some((comm, utime + stime))
}

pub fn parse_runnable(loadavg: &str) -> Option<(f32, u32)> {
    let mut it = loadavg.split_whitespace();
    let load1 = it.next()?.parse().ok()?;
    let running = it.nth(2)?.split('/').next()?.parse().ok()?;
    Some((load1, running))
}

pub fn parse_drm_engine_ns(fdinfo: &str) -> Option<u64> {
    let mut sum = None;
    for line in fdinfo.lines() {
        if let Some(rest) = line.strip_prefix("drm-engine-")
            && let Some((name, value)) = rest.split_once(':')
            && !name.contains("capacity")
            && let Some(n) = value
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
        {
            sum = Some(sum.unwrap_or(0) + n);
        }
    }
    sum
}

impl SysReader {
    pub fn new(roots: Roots) -> SysReader {
        SysReader {
            roots,
            prev: None,
            pid: std::process::id(),
        }
    }

    pub fn for_pid(mut self, pid: u32) -> SysReader {
        self.pid = pid;
        self
    }

    fn cpu_dir(&self) -> PathBuf {
        self.roots.sys.join("devices/system/cpu")
    }

    fn frequencies(&self) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let policies = self.cpu_dir().join("cpufreq");
        if let Ok(rd) = std::fs::read_dir(&policies) {
            let mut names: Vec<String> = rd
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("policy"))
                .collect();
            names.sort();
            for n in names {
                if let Some(f) = read_num::<u64>(&policies.join(&n).join("scaling_cur_freq")) {
                    out.push((n, f));
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
        for i in 0..256 {
            let p = self
                .cpu_dir()
                .join(format!("cpu{i}/cpufreq/scaling_cur_freq"));
            match read_num::<u64>(&p) {
                Some(f) => out.push((format!("cpu{i}"), f)),
                None if !self.cpu_dir().join(format!("cpu{i}")).exists() => break,
                None => {}
            }
        }
        out
    }

    fn temperature(&self) -> Option<f32> {
        let zone = self.roots.sys.join("class/thermal/thermal_zone0/temp");
        read_num::<f32>(&zone).map(|m| m / 1000.0)
    }

    fn throttle(&self) -> (Option<u32>, Option<bool>) {
        let fw = self
            .roots
            .sys
            .join("devices/platform/soc/soc:firmware/get_throttled");
        let throttled = read(&fw).and_then(|t| {
            let t = t.trim();
            u32::from_str_radix(t.trim_start_matches("0x"), 16).ok()
        });
        let mut under = None;
        if let Ok(rd) = std::fs::read_dir(self.roots.sys.join("class/hwmon")) {
            for e in rd.filter_map(|e| e.ok()) {
                let name = read(&e.path().join("name")).unwrap_or_default();
                if name.trim() == "rpi_volt"
                    && let Some(v) = read_num::<u32>(&e.path().join("in0_lcd_alarm"))
                {
                    under = Some(v != 0);
                }
            }
        }
        (throttled, under)
    }

    fn gpu_clock(&self) -> Option<u64> {
        let rd = std::fs::read_dir(self.roots.sys.join("class/devfreq")).ok()?;
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if (name.contains("v3d") || name.contains("gpu"))
                && let Some(hz) = read_num::<u64>(&e.path().join("cur_freq"))
            {
                return Some(hz);
            }
        }
        None
    }

    fn gpu_engine_ns(&self) -> Option<u64> {
        let dir = self.roots.proc.join(self.pid.to_string()).join("fdinfo");
        let mut sum = None;
        for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
            if let Some(text) = read(&e.path())
                && text.contains("drm-driver:")
                && let Some(n) = parse_drm_engine_ns(&text)
            {
                sum = Some(sum.unwrap_or(0) + n);
            }
        }
        sum
    }

    fn drm_mode(&self) -> Option<String> {
        let rd = std::fs::read_dir(self.roots.sys.join("class/drm")).ok()?;
        let mut names: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        names.sort_by_key(|e| e.file_name());
        for e in names {
            let p = e.path();
            if read(&p.join("status")).is_some_and(|s| s.trim() == "connected")
                && let Some(modes) = read(&p.join("modes"))
                && let Some(first) = modes.lines().next()
            {
                return Some(format!("{} {}", e.file_name().to_string_lossy(), first));
            }
        }
        None
    }

    fn processes(&self, t: f64, dt: f64) -> (Vec<(String, f32)>, TicksByPid) {
        let mut now = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(&self.roots.proc) {
            for e in rd.filter_map(|e| e.ok()) {
                let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
                    continue;
                };
                if let Some(text) = read(&e.path().join("stat"))
                    && let Some((comm, ticks)) = parse_pid_stat(&text)
                {
                    now.insert((pid, 0), (comm, ticks));
                }
            }
        }
        let _ = t;
        let mut tops = Vec::new();
        if let Some(prev) = &self.prev
            && dt > 0.0
        {
            let mut by_name: HashMap<String, f32> = HashMap::new();
            for (k, (comm, ticks)) in &now {
                if let Some((_, before)) = prev.procs.get(k) {
                    let pct = (ticks.saturating_sub(*before)) as f64 / USER_HZ / dt * 100.0;
                    if pct > 0.0 {
                        *by_name.entry(comm.clone()).or_default() += pct as f32;
                    }
                }
            }
            tops = by_name.into_iter().collect();
            tops.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            tops.truncate(TOP_PROCESSES);
        }
        (tops, now)
    }

    fn threads(&self, dt: f64) -> (Vec<(String, f32)>, TicksByTid) {
        let mut now = HashMap::new();
        let dir = self.roots.proc.join(self.pid.to_string()).join("task");
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.filter_map(|e| e.ok()) {
                let Some(tid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
                    continue;
                };
                if let Some(text) = read(&e.path().join("stat"))
                    && let Some((comm, ticks)) = parse_pid_stat(&text)
                {
                    now.insert(tid, (comm, ticks));
                }
            }
        }
        let mut tops = Vec::new();
        if let Some(prev) = &self.prev
            && dt > 0.0
        {
            for (tid, (comm, ticks)) in &now {
                if let Some((_, before)) = prev.threads.get(tid) {
                    let pct = (ticks.saturating_sub(*before)) as f64 / USER_HZ / dt * 100.0;
                    if pct > 0.0 {
                        tops.push((comm.clone(), pct as f32));
                    }
                }
            }
            tops.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            tops.truncate(TOP_PROCESSES);
        }
        (tops, now)
    }

    pub fn sample(&mut self, t: f64) -> Sample {
        let mut s = Sample {
            t,
            ..Sample::default()
        };
        let dt = self.prev.as_ref().map(|p| t - p.t).unwrap_or(0.0);
        let cores = read(&self.roots.proc.join("stat"))
            .map(|x| parse_cpu_lines(&x))
            .unwrap_or_default();
        if let Some(prev) = &self.prev {
            s.cpu_pct = cores
                .iter()
                .zip(prev.cores.iter())
                .map(|((total, idle), (pt, pi))| {
                    let dtotal = total.saturating_sub(*pt);
                    let didle = idle.saturating_sub(*pi);
                    if dtotal == 0 {
                        0.0
                    } else {
                        (dtotal - didle.min(dtotal)) as f32 * 100.0 / dtotal as f32
                    }
                })
                .collect();
        }
        if let Some((load1, running)) =
            read(&self.roots.proc.join("loadavg")).and_then(|t| parse_runnable(&t))
        {
            s.load1 = Some(load1);
            s.runnable = Some(running);
        }
        if let Some(text) = read(&self.roots.proc.join("meminfo")) {
            let (avail, swap) = parse_meminfo(&text);
            s.mem_available_kb = avail;
            s.swap_used_kb = swap;
        }
        s.freq_khz = self.frequencies();
        s.temp_c = self.temperature();
        let (throttled, under) = self.throttle();
        s.throttled = throttled;
        s.undervoltage = under;
        s.gpu_hz = self.gpu_clock();
        s.drm_mode = self.drm_mode();
        #[cfg(feature = "os")]
        {
            s.link =
                crate::hdmi_link::HdmiLink::load_from(&self.roots.hdmi_state).map(|l| l.summary());
        }
        let gpu_ns = self.gpu_engine_ns();
        if let (Some(now), Some(prev)) = (gpu_ns, self.prev.as_ref().and_then(|p| p.gpu_ns))
            && dt > 0.0
        {
            s.gpu_busy_pct = Some((now.saturating_sub(prev) as f64 / 1e9 / dt * 100.0) as f32);
        }
        let (procs, proc_now) = self.processes(t, dt);
        let (threads, thread_now) = self.threads(dt);
        s.top_processes = procs;
        s.top_threads = threads;
        self.prev = Some(Prev {
            t,
            cores,
            procs: proc_now,
            threads: thread_now,
            gpu_ns,
        });
        s
    }
}

pub fn sources_note(samples: &[Sample]) -> Vec<(String, bool)> {
    let any = |f: &dyn Fn(&Sample) -> bool| samples.iter().any(f);
    vec![
        (
            "per core CPU use from /proc/stat".into(),
            any(&|s| !s.cpu_pct.is_empty()),
        ),
        (
            "load and runnable tasks from /proc/loadavg".into(),
            any(&|s| s.load1.is_some()),
        ),
        (
            "memory available and swap from /proc/meminfo".into(),
            any(&|s| s.mem_available_kb.is_some()),
        ),
        (
            "CPU frequency from cpufreq scaling_cur_freq".into(),
            any(&|s| !s.freq_khz.is_empty()),
        ),
        (
            "SoC temperature from thermal_zone0".into(),
            any(&|s| s.temp_c.is_some()),
        ),
        (
            "throttle flags from the firmware get_throttled file".into(),
            any(&|s| s.throttled.is_some()),
        ),
        (
            "undervoltage from the rpi_volt hwmon in0_lcd_alarm".into(),
            any(&|s| s.undervoltage.is_some()),
        ),
        (
            "GPU frequency from a devfreq v3d or gpu node".into(),
            any(&|s| s.gpu_hz.is_some()),
        ),
        (
            "GPU busy from drm-engine in /proc/self/fdinfo".into(),
            any(&|s| s.gpu_busy_pct.is_some()),
        ),
        (
            "connected DRM connector and its first mode from /sys/class/drm".into(),
            any(&|s| s.drm_mode.is_some()),
        ),
        (
            "HDMI link from the hdmi state file".into(),
            any(&|s| s.link.is_some()),
        ),
        (
            "top processes from /proc/PID/stat, names only".into(),
            any(&|s| !s.top_processes.is_empty()),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn stat(step: u64) -> String {
        let rows = [(100, 0), (50, 50), (0, 100), (10, 90)];
        let mut s = String::from("cpu 0 0 0 0 0 0 0 0\n");
        for (i, (busy, idle)) in rows.iter().enumerate() {
            s += &format!("cpu{i} {} 0 0 {} 0 0 0 0\n", busy * step, idle * step);
        }
        s + "procs_running 3\n"
    }

    fn pid_stat(comm: &str, ticks: u64) -> String {
        format!("1 ({comm}) S 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 1 0 1 0 0\n")
    }

    #[cfg(unix)]
    fn pi_tree(dir: &Path, step: u64) {
        put(dir, "proc/stat", &stat(step));
        put(dir, "proc/loadavg", "3.50 2.00 1.00 4/200 999\n");
        put(
            dir,
            "proc/meminfo",
            "MemTotal: 8000000 kB\nMemAvailable: 6000000 kB\nSwapTotal: 100 kB\nSwapFree: 40 kB\n",
        );
        put(dir, "proc/10/stat", &pid_stat("tvbench", 100 * step));
        put(
            dir,
            "proc/11/stat",
            &pid_stat("Xorg (weird) name", 20 * step),
        );
        put(dir, "proc/12/stat", &pid_stat("kworker", 10 * step));
        put(dir, "proc/13/stat", &pid_stat("sshd", step));
        put(dir, "proc/10/task/10/stat", &pid_stat("main", 10 * step));
        put(
            dir,
            "proc/10/task/11/stat",
            &pid_stat("avdec_h264:sink", 90 * step),
        );
        put(
            dir,
            "proc/10/fdinfo/5",
            &format!(
                "drm-driver:\tv3d\ndrm-engine-render:\t{} ns\ndrm-engine-capacity-render:\t1\n",
                500_000_000 * step
            ),
        );
        put(
            dir,
            "sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq",
            "2400000\n",
        );
        put(dir, "sys/class/thermal/thermal_zone0/temp", "61500\n");
        put(
            dir,
            "sys/devices/platform/soc/soc:firmware/get_throttled",
            "0x50005\n",
        );
        put(dir, "sys/class/hwmon/hwmon2/name", "rpi_volt\n");
        put(dir, "sys/class/hwmon/hwmon2/in0_lcd_alarm", "0\n");
        put(dir, "sys/class/devfreq/v3d/cur_freq", "960000000\n");
        put(dir, "sys/class/drm/card1-HDMI-A-1/status", "connected\n");
        put(
            dir,
            "sys/class/drm/card1-HDMI-A-1/modes",
            "3840x1080\n1920x1080\n",
        );
        put(
            dir,
            "hdmi-state",
            "connector[1]: HDMI-A-1\n\tcrtc=crtc-1\n\toutput_bpc=8\n\toutput_format=RGB\n\tmode: \"3840x1080\": 120 594000 3840 3888 3920 4000 1080 1083 1088 1100 0x0 0x0\n",
        );
    }

    fn roots(dir: &Path) -> Roots {
        Roots {
            proc: dir.join("proc"),
            sys: dir.join("sys"),
            hdmi_state: dir.join("hdmi-state"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pi_shaped_tree_gives_every_counter() {
        let dir = tempfile::tempdir().unwrap();
        pi_tree(dir.path(), 1);
        let mut r = SysReader::new(roots(dir.path())).for_pid(10);
        let first = r.sample(0.0);
        assert!(first.cpu_pct.is_empty());
        assert_eq!(first.temp_c, Some(61.5));
        pi_tree(dir.path(), 2);
        let s = r.sample(1.0);
        assert_eq!(s.cpu_pct.len(), 4);
        assert!((s.cpu_pct[0] - 100.0).abs() < 0.5, "{:?}", s.cpu_pct);
        assert!((s.cpu_pct[2]).abs() < 0.5);
        assert_eq!(s.load1, Some(3.5));
        assert_eq!(s.runnable, Some(4));
        assert_eq!(s.mem_available_kb, Some(6_000_000));
        assert_eq!(s.swap_used_kb, Some(60));
        assert_eq!(s.freq_khz, vec![("policy0".to_string(), 2_400_000)]);
        assert_eq!(s.throttled, Some(0x50005));
        assert!(s.is_throttled());
        assert_eq!(s.undervoltage, Some(false));
        assert_eq!(s.gpu_hz, Some(960_000_000));
        assert!((s.gpu_busy_pct.unwrap() - 50.0).abs() < 0.5);
        assert!(s.drm_mode.unwrap().contains("3840x1080"));
        #[cfg(feature = "os")]
        assert!(s.link.unwrap().contains("3840x1080@120"));
        #[cfg(not(feature = "os"))]
        assert!(s.link.is_none());
        assert_eq!(s.top_processes[0].0, "tvbench");
        assert!((s.top_processes[0].1 - 100.0).abs() < 0.5);
        assert_eq!(s.top_processes.len(), TOP_PROCESSES);
        assert_eq!(s.top_threads[0].0, "avdec_h264:sink");
        assert!((s.top_threads[0].1 - 90.0).abs() < 0.5);
    }

    #[test]
    fn a_desktop_tree_with_fields_missing_still_samples() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "proc/stat", &stat(1));
        put(dir.path(), "proc/meminfo", "MemAvailable: 100 kB\n");
        put(
            dir.path(),
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
            "3000000\n",
        );
        put(
            dir.path(),
            "sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq",
            "3100000\n",
        );
        let mut r = SysReader::new(roots(dir.path()));
        r.sample(0.0);
        let s = r.sample(1.0);
        assert_eq!(s.cpu_pct.len(), 4);
        assert_eq!(s.load1, None);
        assert_eq!(s.swap_used_kb, None);
        assert_eq!(s.mem_available_kb, Some(100));
        assert_eq!(s.freq_khz.len(), 2);
        assert_eq!(s.temp_c, None);
        assert_eq!(s.throttled, None);
        assert!(!s.is_throttled());
        assert_eq!(s.gpu_busy_pct, None);
        assert_eq!(s.drm_mode, None);
        assert!(s.top_processes.is_empty());
        let notes = sources_note(&[s]);
        assert!(notes.iter().any(|(n, ok)| n.contains("thermal") && !ok));
        assert!(notes.iter().any(|(n, ok)| n.contains("cpufreq") && *ok));
    }

    #[test]
    fn an_empty_root_gives_an_empty_sample_and_no_panic() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = SysReader::new(roots(dir.path()));
        let s = r.sample(0.0);
        assert!(s.cpu_pct.is_empty() && s.freq_khz.is_empty() && s.load1.is_none());
    }

    #[test]
    fn undervoltage_alarm_counts_as_throttled() {
        let s = Sample {
            undervoltage: Some(true),
            ..Sample::default()
        };
        assert!(s.is_throttled());
        let past_only = Sample {
            throttled: Some(0x50000),
            ..Sample::default()
        };
        assert!(!past_only.is_throttled());
    }

    #[test]
    fn parsers_handle_odd_names_and_short_lines() {
        assert_eq!(
            parse_pid_stat(&pid_stat("a) b", 7)),
            Some(("a) b".to_string(), 7))
        );
        assert_eq!(parse_pid_stat("garbage"), None);
        assert_eq!(parse_runnable("0.5 0.5 0.5 2/100 5"), Some((0.5, 2)));
        assert_eq!(parse_runnable("0.5"), None);
        assert_eq!(parse_cpu_lines("cpu 1 2 3 4\ncpu0 1 2\n"), vec![]);
    }
}
