use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime};

pub const REQUEST_FILE: &str = "power-request";
pub const REQUEST_DIR: &str = "/run/tvbench";
const MAX_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    PowerOff,
    Reboot,
    RestartLauncher,
    TvStandby,
    TvOn,
}

impl PowerAction {
    pub const ALL: [PowerAction; 5] = [
        PowerAction::PowerOff,
        PowerAction::Reboot,
        PowerAction::RestartLauncher,
        PowerAction::TvStandby,
        PowerAction::TvOn,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PowerAction::PowerOff => "poweroff",
            PowerAction::Reboot => "reboot",
            PowerAction::RestartLauncher => "restart-launcher",
            PowerAction::TvStandby => "tv-standby",
            PowerAction::TvOn => "tv-on",
        }
    }

    pub fn parse(word: &str) -> Option<PowerAction> {
        PowerAction::ALL.into_iter().find(|a| a.name() == word)
    }

    pub fn command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            PowerAction::PowerOff => ("systemctl", &["poweroff"]),
            PowerAction::Reboot => ("systemctl", &["reboot"]),
            PowerAction::RestartLauncher => ("systemctl", &["restart", "tvbench.service"]),
            PowerAction::TvStandby => ("cec-ctl", &["--to", "0", "--standby"]),
            PowerAction::TvOn => ("cec-ctl", &["--to", "0", "--image-view-on"]),
        }
    }

    pub fn needs_confirmation(self) -> bool {
        matches!(self, PowerAction::PowerOff | PowerAction::Reboot)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteError {
    NotWritable(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::NotWritable(why) => write!(f, "cannot write the power request: {why}"),
        }
    }
}

impl std::error::Error for WriteError {}

pub fn write_request(dir: &Path, action: PowerAction) -> Result<(), WriteError> {
    let fail = |e: std::io::Error| WriteError::NotWritable(format!("{}: {e}", dir.display()));
    let tmp = dir.join(format!("{REQUEST_FILE}.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(fail)?;
    let written = file
        .write_all(format!("{}\n", action.name()).as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    std::fs::rename(&tmp, dir.join(REQUEST_FILE)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(e)
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Unsafe(&'static str),
    NotOwner(u32),
    BeforeBoot,
    Unreadable,
    TooLong,
    Unknown(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unsafe(why) => write!(f, "{why}"),
            Refused::NotOwner(uid) => write!(f, "owner {uid} is not allowed"),
            Refused::BeforeBoot => write!(f, "written before this boot"),
            Refused::Unreadable => write!(f, "unreadable"),
            Refused::TooLong => write!(f, "too long"),
            Refused::Unknown(w) => write!(f, "not one of the five words: {w:?}"),
        }
    }
}

pub fn take_request(
    path: &Path,
    allowed_uids: &[u32],
    boot: SystemTime,
) -> Option<Result<PowerAction, Refused>> {
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path);
    let mut file = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            let _ = std::fs::remove_file(path);
            return Some(Err(Refused::Unsafe("could not open it safely")));
        }
    };
    let Ok(meta) = file.metadata() else {
        let _ = std::fs::remove_file(path);
        return Some(Err(Refused::Unreadable));
    };
    let mut bytes = Vec::new();
    let read = if meta.is_file() {
        Read::take(&mut file, MAX_BYTES as u64 + 1).read_to_end(&mut bytes)
    } else {
        Ok(0)
    };
    let _ = std::fs::remove_file(path);
    Some(judge(&meta, read.is_ok(), &bytes, allowed_uids, boot))
}

fn judge(
    meta: &std::fs::Metadata,
    read_ok: bool,
    bytes: &[u8],
    allowed_uids: &[u32],
    boot: SystemTime,
) -> Result<PowerAction, Refused> {
    if !meta.is_file() {
        return Err(Refused::Unsafe("not a regular file"));
    }
    if !allowed_uids.contains(&meta.uid()) {
        return Err(Refused::NotOwner(meta.uid()));
    }
    if meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) < boot {
        return Err(Refused::BeforeBoot);
    }
    if !read_ok {
        return Err(Refused::Unreadable);
    }
    if bytes.len() > MAX_BYTES {
        return Err(Refused::TooLong);
    }
    let text = String::from_utf8_lossy(bytes);
    let word = text.strip_suffix('\n').unwrap_or(&text);
    PowerAction::parse(word).ok_or_else(|| Refused::Unknown(word.chars().take(32).collect()))
}

pub fn boot_time() -> SystemTime {
    let up = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    SystemTime::now()
        .checked_sub(Duration::from_secs_f64(up))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let p =
                std::env::temp_dir().join(format!("tvbench-power-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
        fn file(&self) -> PathBuf {
            self.0.join(REQUEST_FILE)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn me() -> u32 {
        let probe = std::env::temp_dir().join(format!("tvbench-power-me-{}", std::process::id()));
        std::fs::write(&probe, "").unwrap();
        let uid = std::fs::metadata(&probe).unwrap().uid();
        let _ = std::fs::remove_file(&probe);
        uid
    }

    fn long_ago() -> SystemTime {
        SystemTime::now() - Duration::from_secs(3600)
    }

    fn take(d: &Dir) -> Option<Result<PowerAction, Refused>> {
        take_request(&d.file(), &[me()], long_ago())
    }

    #[test]
    fn each_word_round_trips_through_the_file() {
        let d = Dir::new("words");
        for a in PowerAction::ALL {
            write_request(&d.0, a).unwrap();
            assert_eq!(take(&d), Some(Ok(a)));
            assert!(!d.file().exists());
            assert_eq!(PowerAction::parse(a.name()), Some(a));
        }
    }

    #[test]
    fn the_file_is_one_word_with_mode_0600() {
        let d = Dir::new("mode");
        write_request(&d.0, PowerAction::PowerOff).unwrap();
        let meta = std::fs::metadata(d.file()).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(d.file()).unwrap(), "poweroff\n");
        assert!(!d.0.join("power-request.tmp").exists());
    }

    #[test]
    fn a_missing_file_is_nothing() {
        let d = Dir::new("none");
        assert_eq!(take(&d), None);
    }

    #[test]
    fn anything_but_the_five_words_is_refused_and_deleted() {
        let d = Dir::new("bad");
        for text in [
            "",
            "\n",
            "shutdown",
            "POWEROFF",
            " poweroff",
            "poweroff\n\n",
            "poweroff\nreboot\n",
            "poweroff now",
            "poweroff; reboot",
            "reboot\r\n",
            "poweroff\0",
        ] {
            std::fs::write(d.file(), text).unwrap();
            assert!(
                matches!(take(&d), Some(Err(Refused::Unknown(_)))),
                "{text:?}"
            );
            assert!(!d.file().exists(), "{text:?}");
        }
        std::fs::write(d.file(), vec![b'a'; 4096]).unwrap();
        assert_eq!(take(&d), Some(Err(Refused::TooLong)));
        assert!(!d.file().exists());
    }

    #[test]
    fn a_word_without_a_newline_is_accepted() {
        let d = Dir::new("bare");
        std::fs::write(d.file(), "tv-on").unwrap();
        assert_eq!(take(&d), Some(Ok(PowerAction::TvOn)));
    }

    #[test]
    fn a_file_from_before_this_boot_never_powers_the_box_off() {
        let d = Dir::new("stale");
        write_request(&d.0, PowerAction::PowerOff).unwrap();
        let boot = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(
            take_request(&d.file(), &[me()], boot),
            Some(Err(Refused::BeforeBoot))
        );
        assert!(!d.file().exists());
    }

    #[test]
    fn a_symlink_is_not_followed() {
        let d = Dir::new("link");
        let real = d.0.join("elsewhere");
        std::fs::write(&real, "poweroff\n").unwrap();
        std::os::unix::fs::symlink(&real, d.file()).unwrap();
        assert!(matches!(take(&d), Some(Err(Refused::Unsafe(_)))));
        assert!(real.exists());
        assert!(std::fs::symlink_metadata(d.file()).is_err());
    }

    #[test]
    fn a_directory_or_a_fifo_is_refused() {
        let d = Dir::new("dir");
        std::fs::create_dir(d.file()).unwrap();
        assert!(matches!(take(&d), Some(Err(Refused::Unsafe(_)))));
    }

    #[test]
    fn a_file_owned_by_a_stranger_is_refused() {
        let d = Dir::new("owner");
        write_request(&d.0, PowerAction::Reboot).unwrap();
        let other = me().wrapping_add(7);
        assert_eq!(
            take_request(&d.file(), &[other], long_ago()),
            Some(Err(Refused::NotOwner(me())))
        );
        assert!(!d.file().exists());
    }

    #[test]
    fn writing_to_a_missing_directory_says_why() {
        let d = Dir::new("missing");
        let gone = d.0.join("nope");
        let err = write_request(&gone, PowerAction::TvOn).unwrap_err();
        assert!(err.to_string().contains("nope"), "{err}");
    }

    #[test]
    fn writing_replaces_an_older_request() {
        let d = Dir::new("replace");
        write_request(&d.0, PowerAction::TvOn).unwrap();
        write_request(&d.0, PowerAction::TvStandby).unwrap();
        assert_eq!(take(&d), Some(Ok(PowerAction::TvStandby)));
    }

    #[test]
    fn every_action_has_a_fixed_command_and_a_unique_word() {
        let mut words: Vec<_> = PowerAction::ALL.iter().map(|a| a.name()).collect();
        words.sort();
        words.dedup();
        assert_eq!(words.len(), 5);
        assert_eq!(
            PowerAction::RestartLauncher.command(),
            ("systemctl", &["restart", "tvbench.service"][..])
        );
        assert_eq!(
            PowerAction::TvStandby.command(),
            ("cec-ctl", &["--to", "0", "--standby"][..])
        );
        assert_eq!(
            PowerAction::TvOn.command(),
            ("cec-ctl", &["--to", "0", "--image-view-on"][..])
        );
    }

    #[test]
    fn only_turning_off_and_restarting_ask_first() {
        let asking: Vec<_> = PowerAction::ALL
            .into_iter()
            .filter(|a| a.needs_confirmation())
            .collect();
        assert_eq!(asking, [PowerAction::PowerOff, PowerAction::Reboot]);
    }
}
