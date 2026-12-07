use crate::devices::Candidate;
use crate::source::{Source, resolve};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tvbench_flash::device::{Policy, Verdict, find_disk, judge, read_listing, unmount_plan};
use tvbench_flash::writer::{Progress, verify, write_image};

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Downloading { done: u64, total: Option<u64> },
    Writing { done: u64, total: u64 },
    Verifying { done: u64, total: u64 },
    Done { sha256: String, bytes: u64 },
    Failed(String),
}

impl Phase {
    pub fn running(&self) -> bool {
        matches!(
            self,
            Phase::Downloading { .. } | Phase::Writing { .. } | Phase::Verifying { .. }
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Phase::Idle => "ready",
            Phase::Downloading { .. } => "downloading",
            Phase::Writing { .. } => "writing",
            Phase::Verifying { .. } => "verifying",
            Phase::Done { .. } => "done",
            Phase::Failed(_) => "failed",
        }
    }

    pub fn fraction(&self) -> Option<(u64, Option<u64>)> {
        match self {
            Phase::Downloading { done, total } => Some((*done, *total)),
            Phase::Writing { done, total } | Phase::Verifying { done, total } => {
                Some((*done, Some(*total)))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Target {
    Device(Candidate),
    File(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub source: Source,
    pub target: Target,
}

#[derive(Clone)]
pub struct Handle {
    phase: Arc<Mutex<Phase>>,
    cancel: Arc<AtomicBool>,
}

impl Default for Handle {
    fn default() -> Self {
        Handle {
            phase: Arc::new(Mutex::new(Phase::Idle)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Handle {
    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }

    pub fn set(&self, phase: Phase) {
        *self.phase.lock().unwrap() = phase;
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.cancel.store(false, Ordering::SeqCst);
        self.set(Phase::Idle);
    }
}

pub fn start(plan: Plan, handle: Handle) -> std::thread::JoinHandle<()> {
    handle.set(Phase::Downloading {
        done: 0,
        total: None,
    });
    std::thread::spawn(move || {
        let result = run(&plan, &handle);
        match result {
            Ok(done) => handle.set(done),
            Err(message) => handle.set(Phase::Failed(message)),
        }
    })
}

pub fn run(plan: &Plan, handle: &Handle) -> Result<Phase, String> {
    let image = resolve(&plan.source, |done, total| {
        if !handle.cancelled() {
            handle.set(Phase::Downloading { done, total });
        }
    })?;
    if handle.cancelled() {
        return Err("stopped before anything was written".to_string());
    }
    match &plan.target {
        Target::File(path) => write_direct(&image, path, handle),
        Target::Device(candidate) => write_device(&image, candidate, handle),
    }
}

fn write_direct(image: &Path, target: &Path, handle: &Handle) -> Result<Phase, String> {
    let written = write_image(image, target, |p: Progress| {
        handle.set(Phase::Writing {
            done: p.done,
            total: p.total,
        })
    })
    .map_err(|err| err.to_string())?;
    verify(target, &written, |p: Progress| {
        handle.set(Phase::Verifying {
            done: p.done,
            total: p.total,
        })
    })
    .map_err(|err| err.to_string())?;
    Ok(Phase::Done {
        sha256: written.sha256,
        bytes: written.length,
    })
}

fn effective_uid() -> u32 {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse().ok())
        .unwrap_or(1000)
}

fn recheck(candidate: &Candidate, image_len: u64) -> Result<Vec<String>, String> {
    let listing = read_listing()?;
    let disk = find_disk(&listing, &candidate.path)
        .ok_or(format!("{} is no longer present", candidate.path))?;
    if let Verdict::Rejected(reasons) = judge(disk, &Policy::default()) {
        let text: Vec<String> = reasons.iter().map(|r| r.to_string()).collect();
        return Err(format!("{} refused: {}", candidate.path, text.join("; ")));
    }
    if image_len > disk.size_bytes() {
        return Err(format!("image does not fit on {}", candidate.path));
    }
    Ok(unmount_plan(disk))
}

fn write_device(image: &Path, candidate: &Candidate, handle: &Handle) -> Result<Phase, String> {
    let image_len = std::fs::metadata(image)
        .map_err(|err| err.to_string())?
        .len();
    let unmounts = recheck(candidate, image_len)?;
    if effective_uid() == 0 {
        for target in &unmounts {
            let status = Command::new("umount")
                .arg(target)
                .status()
                .map_err(|err| format!("cannot run umount: {err}"))?;
            if !status.success() {
                return Err(format!("unmount of {target} failed, nothing written"));
            }
        }
        return write_direct(image, Path::new(&candidate.path), handle);
    }
    write_through_cli(image, candidate, image_len, handle)
}

pub fn flash_binary() -> PathBuf {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("tvbench-flash")))
        .filter(|path| path.exists());
    sibling.unwrap_or_else(|| PathBuf::from("tvbench-flash"))
}

fn write_through_cli(
    image: &Path,
    candidate: &Candidate,
    image_len: u64,
    handle: &Handle,
) -> Result<Phase, String> {
    let mut child = Command::new("pkexec")
        .arg(flash_binary())
        .arg("write")
        .arg(image)
        .arg(&candidate.path)
        .args(["--yes-device", &candidate.path])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot ask for permission (pkexec): {err}"))?;
    let mut stderr = child.stderr.take().ok_or("no output from tvbench-flash")?;
    let mut text = String::new();
    let mut chunk = [0u8; 512];
    loop {
        let n = stderr.read(&mut chunk).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        text.push_str(&String::from_utf8_lossy(&chunk[..n]));
        if let Some(phase) = latest_phase(&text, image_len) {
            handle.set(phase);
        }
        if text.len() > 8192 {
            text.drain(..text.len() - 1024);
        }
    }
    let status = child.wait().map_err(|err| err.to_string())?;
    if status.success() {
        Ok(Phase::Done {
            sha256: String::new(),
            bytes: image_len,
        })
    } else {
        let last = text
            .rsplit(['\r', '\n'])
            .find(|line| !line.trim().is_empty())
            .unwrap_or("tvbench-flash failed")
            .trim()
            .to_string();
        Err(last)
    }
}

pub fn latest_phase(text: &str, image_len: u64) -> Option<Phase> {
    let line = text
        .rsplit(['\r', '\n'])
        .find(|line| line.starts_with("write ") || line.starts_with("verify"))?;
    let percent: u64 = line
        .split_whitespace()
        .find_map(|word| word.strip_suffix('%'))?
        .parse()
        .ok()?;
    let done = image_len / 100 * percent.min(100);
    if line.starts_with("write ") {
        Some(Phase::Writing {
            done,
            total: image_len,
        })
    } else {
        Some(Phase::Verifying {
            done,
            total: image_len,
        })
    }
}
