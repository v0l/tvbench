use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tv_core::cec::{
    AdapterState, INVALID_PHYS, Msg, Playback, STANDBY_BOOT_FILE, diag_text, format_phys,
    settings_lines, standby_follows_tv,
};
use tv_core::cec_monitor::{MonitorParser, parse_logical_line, parse_phys_line, send_args};

const RUN_DIR: &str = "/run/tvbench-cec";
const BOOT_DIAG: &str = "/usr/libexec/tvbench-boot-diag";
const OSD_NAME: &str = "tvbench";
const POLL: Duration = Duration::from_secs(3);

type Shared = Arc<Mutex<Vec<AdapterState>>>;

fn cec_ctl(dev: &str, args: &[&str]) -> Option<String> {
    let out = Command::new("cec-ctl")
        .arg("-d")
        .arg(dev)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn send(dev: &str, m: &Msg) {
    if let Some(args) = send_args(m) {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let _ = cec_ctl(dev, &refs);
    }
}

fn update(shared: &Shared, dev: &str, f: impl FnOnce(&mut AdapterState)) {
    let mut all = shared.lock().unwrap();
    if let Some(a) = all.iter_mut().find(|a| a.device == dev) {
        f(a);
    } else {
        let mut a = AdapterState {
            device: dev.to_string(),
            ..AdapterState::default()
        };
        f(&mut a);
        all.push(a);
        all.sort_by(|a, b| a.device.cmp(&b.device));
    }
}

fn adapters_present() -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir("/dev")
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("cec") && n[3..].chars().all(|c| c.is_ascii_digit()))
                .map(|n| format!("/dev/{n}"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

enum Command_ {
    Wake,
    Active,
}

fn run_adapter(dev: String, shared: Shared, commands: Receiver<Command_>) {
    loop {
        let info = cec_ctl(&dev, &[]).unwrap_or_default();
        let phys = parse_phys_line(&info).unwrap_or(INVALID_PHYS);
        update(&shared, &dev, |a| {
            a.physical = (phys != INVALID_PHYS).then_some(phys);
        });
        if phys == INVALID_PHYS {
            drain_idle(&commands);
            thread::sleep(POLL);
            continue;
        }
        serve(&dev, phys, &shared, &commands);
        update(&shared, &dev, |a| a.logical = None);
        thread::sleep(POLL);
    }
}

fn drain_idle(commands: &Receiver<Command_>) {
    while commands.try_recv().is_ok() {}
}

fn standby_flag() -> bool {
    let dir = std::env::var_os("TVBENCH_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/data/tvbench/config"));
    standby_follows_tv(&dir, Path::new(STANDBY_BOOT_FILE))
}

fn serve(dev: &str, phys: u16, shared: &Shared, commands: &Receiver<Command_>) {
    let pa = format_phys(phys);
    let child = Command::new("cec-ctl")
        .args([
            "-d",
            dev,
            "--playback",
            "--osd-name",
            OSD_NAME,
            "--cec-version-1.4",
        ])
        .args(["--phys-addr", &pa, "-W"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return;
    };
    thread::sleep(Duration::from_millis(1500));
    let info = cec_ctl(dev, &[]).unwrap_or_default();
    let logical = parse_logical_line(&info).unwrap_or(15);
    let mut state = Playback::new(logical, phys, OSD_NAME);
    state.standby_follows_tv = standby_flag();
    update(shared, dev, |a| {
        a.physical = Some(phys);
        a.logical = Some(logical);
    });
    for m in state.wake() {
        send(dev, &m);
        state.note(format!("sent {}", m.describe()));
    }
    for ask in ["--give-device-power-status", "--give-osd-name"] {
        let _ = cec_ctl(dev, &["--to", "0", ask]);
    }
    let (tx, rx) = channel::<Msg>();
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || read_messages(stdout, tx));
    let mut last_phys_check = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(m) => {
                state.standby_follows_tv = standby_flag();
                let r = state.on_message(&m);
                for out in r.send {
                    send(dev, &out);
                    state.note(format!("sent {}", out.describe()));
                }
                if r.standby {
                    let _ = cec_ctl(dev, &["--to", "0", "--standby"]);
                    let _ = Command::new("systemctl").arg("poweroff").status();
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        while let Ok(c) = commands.try_recv() {
            let out = match c {
                Command_::Wake => state.wake(),
                Command_::Active => state.make_active(),
            };
            for m in out {
                send(dev, &m);
                state.note(format!("sent {}", m.describe()));
            }
        }
        update(shared, dev, |a| {
            a.tv_name = state.tv_name.clone();
            a.tv_power = state.tv_power.map(|p| p.label().to_string());
            a.log = state.log();
        });
        if last_phys_check.elapsed() > POLL {
            last_phys_check = Instant::now();
            let now = cec_ctl(dev, &[]).and_then(|i| parse_phys_line(&i));
            if now != Some(phys) {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
}

fn read_messages(stdout: std::process::ChildStdout, tx: Sender<Msg>) {
    let mut parser = MonitorParser::new();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(m) = parser.feed(&line)
            && tx.send(m).is_err()
        {
            return;
        }
    }
    if let Some(m) = parser.flush() {
        let _ = tx.send(m);
    }
}

fn command_files() -> Vec<(PathBuf, Command_)> {
    let dir = Path::new(RUN_DIR).join("cmd");
    let mut out = Vec::new();
    for (name, c) in [("wake", Command_::Wake), ("active", Command_::Active)] {
        let p = dir.join(name);
        if p.exists() {
            out.push((p, c));
        }
    }
    out
}

fn journal_and_dmesg() -> String {
    let run = |cmd: &str, args: &[&str]| {
        Command::new(cmd)
            .args(args)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let journal = run("journalctl", &["-b", "-u", "tvbench-cec", "--no-pager"]);
    let dmesg = run("dmesg", &[]);
    let mut text = String::from("\njournalctl -b -u tvbench-cec (first 200 lines)\n");
    for l in journal.lines().take(200) {
        text.push_str(l);
        text.push('\n');
    }
    text.push_str("\ndmesg | grep -i cec\n");
    for l in dmesg.lines().filter(|l| l.to_lowercase().contains("cec")) {
        text.push_str(l);
        text.push('\n');
    }
    text
}

fn write_boot_diag(text: &str) {
    let staged = Path::new(RUN_DIR).join("cec.txt");
    if let Err(e) = fs::write(&staged, text) {
        log::warn!("cannot stage {}: {e}", staged.display());
        return;
    }
    match Command::new(BOOT_DIAG).arg(&staged).arg("cec.txt").status() {
        Ok(s) if s.success() => {}
        Ok(s) => log::warn!("{BOOT_DIAG} failed with {s}"),
        Err(e) => log::warn!("cannot run {BOOT_DIAG}: {e}"),
    }
}

fn publish(shared: &Shared, with_boot: bool) {
    let adapters = shared.lock().unwrap().clone();
    let _ = fs::write(
        Path::new(RUN_DIR).join("summary"),
        settings_lines(&adapters).join("\n"),
    );
    let mut text = diag_text(&adapters);
    let _ = fs::write(Path::new(RUN_DIR).join("diag.txt"), &text);
    if with_boot {
        text.push_str(&journal_and_dmesg());
        write_boot_diag(&text);
    }
}

fn main() {
    tv_app::logging::init_console();
    let _ = fs::create_dir_all(Path::new(RUN_DIR).join("cmd"));
    let _ = Command::new("chmod")
        .args(["-R", "a+rwX", RUN_DIR])
        .status();
    let shared: Shared = Arc::new(Mutex::new(Vec::new()));
    let mut senders: Vec<(String, Sender<Command_>)> = Vec::new();
    let started = Instant::now();
    let mut next_boot_write = Duration::from_secs(15);
    loop {
        for dev in adapters_present() {
            if senders.iter().any(|(d, _)| *d == dev) {
                continue;
            }
            let (tx, rx) = channel();
            let (s, d) = (shared.clone(), dev.clone());
            thread::spawn(move || run_adapter(d, s, rx));
            update(&shared, &dev, |_| {});
            senders.push((dev, tx));
        }
        for (path, c) in command_files() {
            let _ = fs::remove_file(path);
            for (_, tx) in &senders {
                let _ = tx.send(match c {
                    Command_::Wake => Command_::Wake,
                    Command_::Active => Command_::Active,
                });
            }
        }
        let dump = Path::new(RUN_DIR).join("cmd/dump");
        let on_demand = dump.exists();
        if on_demand {
            let _ = fs::remove_file(dump);
        }
        let scheduled =
            started.elapsed() >= next_boot_write && next_boot_write < Duration::from_secs(600);
        if scheduled {
            next_boot_write *= 3;
        }
        publish(&shared, on_demand || scheduled);
        thread::sleep(Duration::from_millis(700));
    }
}
