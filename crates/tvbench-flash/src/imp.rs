use std::io::{self, BufRead, Write};
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use tvbench_flash::device::{
    DEFAULT_CEILING_BYTES, Node, Policy, Verdict, describe, find_disk, human, judge, read_listing,
    read_zpool_members, unmount_plan,
};
use tvbench_flash::writer::{Progress, verify, write_image};

const USAGE: &str = "usage:
  tvbench-flash list [--max-size-gb N]
  tvbench-flash write IMAGE DEVICE [--yes-device DEVICE] [--dry-run] [--max-size-gb N]";

struct Options {
    ceiling_bytes: u64,
    dry_run: bool,
    yes_device: Option<String>,
    positional: Vec<String>,
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        ceiling_bytes: DEFAULT_CEILING_BYTES,
        dry_run: false,
        yes_device: None,
        positional: Vec::new(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dry-run" => options.dry_run = true,
            "--max-size-gb" => {
                let value = iter.next().ok_or("--max-size-gb needs a number")?;
                let gb: u64 = value
                    .parse()
                    .map_err(|_| "--max-size-gb needs a whole number")?;
                options.ceiling_bytes = gb * 1_000_000_000;
            }
            "--yes-device" => {
                options.yes_device =
                    Some(iter.next().ok_or("--yes-device needs a device")?.clone());
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => options.positional.push(other.to_string()),
        }
    }
    Ok(options)
}

fn policy(options: &Options) -> Policy {
    Policy {
        ceiling_bytes: options.ceiling_bytes,
        zpool_members: read_zpool_members(),
    }
}

fn list(options: &Options) -> Result<ExitCode, String> {
    let listing = read_listing()?;
    let policy = policy(options);
    println!("ceiling {}", human(policy.ceiling_bytes));
    let mut allowed = 0;
    for disk in listing.iter().filter(|node| node.kind == "disk") {
        let verdict = judge(disk, &policy);
        if verdict.is_allowed() {
            allowed += 1;
        }
        println!("{}", describe(disk, &verdict));
    }
    println!("{allowed} candidate(s) allowed");
    Ok(ExitCode::SUCCESS)
}

fn resolve_device(arg: &str) -> Result<String, String> {
    let path = std::fs::canonicalize(arg).map_err(|err| format!("cannot resolve {arg}: {err}"))?;
    let meta =
        std::fs::metadata(&path).map_err(|err| format!("cannot stat {}: {err}", path.display()))?;
    if !meta.file_type().is_block_device() {
        return Err(format!("{} is not a block device", path.display()));
    }
    Ok(path.to_string_lossy().into_owned())
}

fn progress_printer(label: &'static str) -> impl FnMut(Progress) {
    let mut last_percent = u64::MAX;
    move |progress: Progress| {
        let percent = progress.done * 100 / progress.total;
        if percent != last_percent {
            last_percent = percent;
            eprint!(
                "\r{label} {percent:3}%  {}/{}  {}/s   ",
                human(progress.done),
                human(progress.total),
                human(progress.bytes_per_second as u64)
            );
            if progress.done == progress.total {
                eprintln!();
            }
        }
    }
}

fn confirm(device: &str, options: &Options) -> Result<(), String> {
    if let Some(given) = &options.yes_device {
        let given = resolve_device(given).unwrap_or_else(|_| given.clone());
        return if given == device {
            Ok(())
        } else {
            Err(format!(
                "--yes-device {given} does not match target {device}"
            ))
        };
    }
    eprint!("type the device name to confirm erasing {device}: ");
    io::stderr().flush().ok();
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|err| err.to_string())?;
    let typed = line.trim();
    let short = device.trim_start_matches("/dev/");
    if typed == device || typed == short {
        Ok(())
    } else {
        Err("confirmation did not match, nothing written".to_string())
    }
}

fn run_privileged(image: &Path, device: &str, options: &Options) -> Result<ExitCode, String> {
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let status = Command::new("sudo")
        .arg("-n")
        .arg(exe)
        .arg("write")
        .arg(image)
        .arg(device)
        .args(["--yes-device", device])
        .args([
            "--max-size-gb",
            &(options.ceiling_bytes / 1_000_000_000).to_string(),
        ])
        .status()
        .map_err(|err| format!("cannot run sudo: {err}"))?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn unmount(targets: &[String]) -> Result<(), String> {
    for target in targets {
        let status = Command::new("umount")
            .arg(target)
            .status()
            .map_err(|err| format!("cannot run umount: {err}"))?;
        if !status.success() {
            return Err(format!("unmount of {target} failed, nothing written"));
        }
    }
    Ok(())
}

fn print_partitions(device: &str) {
    let _ = Command::new("lsblk")
        .args(["--output", "NAME,SIZE,FSTYPE,LABEL", device])
        .status();
}

fn target_node<'a>(listing: &'a [Node], device: &str, policy: &Policy) -> Result<&'a Node, String> {
    let disk = find_disk(listing, device)
        .ok_or(format!("{device} is not a whole disk in the lsblk listing"))?;
    match judge(disk, policy) {
        Verdict::Allowed => Ok(disk),
        verdict => Err(format!("refused\n{}", describe(disk, &verdict))),
    }
}

fn write(options: &Options) -> Result<ExitCode, String> {
    let [image, device_arg] = options.positional.as_slice() else {
        return Err(USAGE.to_string());
    };
    let image = PathBuf::from(image);
    let image_len = std::fs::metadata(&image)
        .map_err(|err| format!("cannot read image {}: {err}", image.display()))?
        .len();
    let device = resolve_device(device_arg)?;
    let policy = policy(options);
    let listing = read_listing()?;
    let disk = target_node(&listing, &device, &policy)?;
    println!("{}", describe(disk, &Verdict::Allowed));
    if image_len > disk.size_bytes() {
        return Err(format!(
            "image is {} but {device} holds {}",
            human(image_len),
            human(disk.size_bytes())
        ));
    }
    let targets = unmount_plan(disk);
    if options.dry_run {
        println!("dry run: {device} passed every check");
        println!("dry run: would unmount [{}]", targets.join(", "));
        println!(
            "dry run: would write {} from {} and verify",
            human(image_len),
            image.display()
        );
        return Ok(ExitCode::SUCCESS);
    }
    confirm(&device, options)?;
    if euid() != 0 {
        return run_privileged(&image, &device, options);
    }
    unmount(&targets)?;
    let after = read_listing()?;
    let disk = target_node(&after, &device, &policy)?;
    if !disk.mounts().is_empty() {
        return Err("target still has mounted partitions, nothing written".to_string());
    }
    let written = write_image(&image, Path::new(&device), progress_printer("write "))
        .map_err(|err| err.to_string())?;
    println!("wrote {} sha256 {}", human(written.length), written.sha256);
    verify(Path::new(&device), &written, progress_printer("verify"))
        .map_err(|err| err.to_string())?;
    println!("verify ok");
    let _ = Command::new("blockdev")
        .args(["--rereadpt", &device])
        .status();
    print_partitions(&device);
    Ok(ExitCode::SUCCESS)
}

fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn run(args: Vec<String>) -> Result<ExitCode, String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.to_string());
    };
    let options = parse_options(rest)?;
    match command.as_str() {
        "list" => list(&options),
        "write" => write(&options),
        _ => Err(USAGE.to_string()),
    }
}

pub fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
