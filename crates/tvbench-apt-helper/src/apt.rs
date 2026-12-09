use std::ffi::OsStr;
use std::process::{Command, Stdio};

use crate::status::{Installed, Package};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Update,
    SimulateUpgrade,
    Upgrade,
}

impl Verb {
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Verb::Update => &["-q", "update"],
            Verb::SimulateUpgrade => &["-q", "-s", "upgrade"],
            Verb::Upgrade => &[
                "-y",
                "-q",
                "-o",
                "Dpkg::Options::=--force-confold",
                "-o",
                "APT::Keep-Downloaded-Packages=true",
                "upgrade",
            ],
        }
    }
}

pub struct Output {
    pub code: Option<i32>,
    pub text: String,
}

fn run(path: Option<&OsStr>, program: &str, args: &[&str]) -> Output {
    let mut command = Command::new(program);
    if let Some(p) = path {
        command.env("PATH", p);
    }
    let result = command
        .args(args)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    match result {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            Output {
                code: o.status.code(),
                text,
            }
        }
        Err(e) => Output {
            code: None,
            text: format!("could not run {program}: {e}"),
        },
    }
}

pub fn apt_get(path: Option<&OsStr>, verb: Verb) -> Output {
    run(path, "apt-get", verb.args())
}

pub fn reboot_now(path: Option<&OsStr>) -> Output {
    run(path, "systemctl", &["reboot"])
}

pub fn installed_versions(path: Option<&OsStr>, names: &[String]) -> Vec<Installed> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["-W", "-f", "${binary:Package} ${Version}\\n"];
    let refs: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
    args.extend(refs);
    parse_installed(&run(path, "dpkg-query", &args).text)
}

pub fn parse_installed(text: &str) -> Vec<Installed> {
    text.lines()
        .filter_map(|l| {
            let (name, version) = l.trim().split_once(' ')?;
            Some(Installed {
                name: name.to_string(),
                version: version.trim().to_string(),
            })
        })
        .collect()
}

pub fn parse_upgradable(text: &str) -> Vec<Package> {
    text.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("Inst ")?;
            let (name, rest) = rest.split_once(' ')?;
            let rest = rest.strip_prefix('[')?;
            let (from, rest) = rest.split_once(']')?;
            let rest = rest.trim_start().strip_prefix('(')?;
            let to = rest.split_whitespace().next()?;
            Some(Package {
                name: name.to_string(),
                from: from.to_string(),
                to: to.to_string(),
            })
        })
        .collect()
}

pub fn last_lines(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|l| l.chars().take(200).collect())
        .collect()
}

pub fn plain_error(code: Option<i32>, text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains("could not resolve")
        || lower.contains("temporary failure")
        || lower.contains("failed to fetch")
        || lower.contains("network is unreachable")
    {
        "The box could not reach the update servers. Check the network and try again".into()
    } else if lower.contains("could not get lock") || lower.contains("dpkg frontend lock") {
        "Another package tool is running. Wait a minute and try again".into()
    } else if lower.contains("dpkg was interrupted") {
        "An earlier update was interrupted. Run dpkg --configure -a over ssh".into()
    } else if lower.contains("no space left") {
        "The disk is full".into()
    } else {
        match code {
            Some(c) => format!("apt stopped with exit code {c}"),
            None => "apt could not be started".into(),
        }
    }
}
