use std::fs;
use std::path::{Path, PathBuf};

pub const SYSFS_DRM: &str = "/sys/class/drm";
pub const DEV_DRI: &str = "/dev/dri";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFacts {
    pub name: String,
    pub connectors: Vec<String>,
    pub connected: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayCard {
    pub path: String,
    pub reason: String,
}

fn is_card_name(name: &str) -> bool {
    name.strip_prefix("card")
        .map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

pub fn scan(sysfs: &Path) -> Vec<CardFacts> {
    let Ok(entries) = fs::read_dir(sysfs) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut cards: Vec<CardFacts> = names
        .iter()
        .filter(|n| is_card_name(n))
        .map(|card| {
            let prefix = format!("{card}-");
            let mut connectors: Vec<String> = names
                .iter()
                .filter(|n| n.starts_with(&prefix))
                .cloned()
                .collect();
            connectors.sort();
            let connected = connectors
                .iter()
                .filter(|c| {
                    fs::read_to_string(sysfs.join(c).join("status"))
                        .map(|s| s.trim() == "connected")
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            CardFacts {
                name: card.clone(),
                connectors,
                connected,
            }
        })
        .collect();
    cards.sort_by_key(|c| {
        c.name
            .trim_start_matches("card")
            .parse::<u32>()
            .unwrap_or(u32::MAX)
    });
    cards
}

pub fn choose(cards: &[CardFacts], dev: &Path) -> Result<DisplayCard, String> {
    let path = |c: &CardFacts| dev.join(&c.name).to_string_lossy().into_owned();
    if let Some(c) = cards.iter().find(|c| !c.connected.is_empty()) {
        return Ok(DisplayCard {
            path: path(c),
            reason: format!("{} has a connected connector ({})", c.name, c.connected[0]),
        });
    }
    if let Some(c) = cards.iter().find(|c| !c.connectors.is_empty()) {
        return Ok(DisplayCard {
            path: path(c),
            reason: format!(
                "{} has connectors but none connected ({})",
                c.name, c.connectors[0]
            ),
        });
    }
    if let [only] = cards {
        return Ok(DisplayCard {
            path: path(only),
            reason: format!("{} is the only card", only.name),
        });
    }
    Err(format!(
        "no DRM card with a connector among {} cards",
        cards.len()
    ))
}

pub fn discover(sysfs: &Path, dev: &Path) -> Result<DisplayCard, String> {
    choose(&scan(sysfs), dev)
}

pub fn discover_waiting(
    sysfs: &Path,
    dev: &Path,
    wait: std::time::Duration,
    poll: std::time::Duration,
) -> Result<DisplayCard, String> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        match discover(sysfs, dev) {
            Ok(card) => return Ok(card),
            Err(e) if std::time::Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(poll),
        }
    }
}

pub const DEFAULT_CARD_WAIT_SECS: u64 = 60;

pub fn display_card(override_path: Option<&str>) -> Result<DisplayCard, String> {
    if let Some(p) = override_path.filter(|p| !p.is_empty()) {
        return Ok(DisplayCard {
            path: p.to_string(),
            reason: "TVBENCH_DRM_CARD override".into(),
        });
    }
    let wait = std::env::var("TVBENCH_CARD_WAIT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CARD_WAIT_SECS);
    discover_waiting(
        Path::new(SYSFS_DRM),
        &PathBuf::from(DEV_DRI),
        std::time::Duration::from_secs(wait),
        std::time::Duration::from_millis(500),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn connector(root: &Path, name: &str, status: &str) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("status"), format!("{status}\n")).unwrap();
    }

    fn card(root: &Path, name: &str) {
        fs::create_dir_all(root.join(name)).unwrap();
    }

    fn pi5() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        card(t.path(), "card0");
        card(t.path(), "renderD128");
        card(t.path(), "card1");
        connector(t.path(), "card1-HDMI-A-1", "connected");
        connector(t.path(), "card1-HDMI-A-2", "disconnected");
        connector(t.path(), "card1-Writeback-1", "unknown");
        t
    }

    #[test]
    fn pi5_split_gpus_pick_the_vc4_display_card_not_the_v3d_render_card() {
        let t = pi5();
        let got = discover(t.path(), Path::new("/dev/dri")).unwrap();
        assert_eq!(got.path, "/dev/dri/card1");
        assert!(got.reason.contains("card1-HDMI-A-1"), "{}", got.reason);
    }

    #[test]
    fn single_card_box_still_works_with_or_without_a_connector() {
        let t = tempfile::tempdir().unwrap();
        card(t.path(), "card0");
        let got = discover(t.path(), Path::new("/dev/dri")).unwrap();
        assert_eq!(got.path, "/dev/dri/card0");
        connector(t.path(), "card0-HDMI-A-1", "connected");
        assert_eq!(
            discover(t.path(), Path::new("/dev/dri")).unwrap().path,
            "/dev/dri/card0"
        );
    }

    #[test]
    fn a_connected_card_beats_an_earlier_card_with_unplugged_connectors() {
        let t = tempfile::tempdir().unwrap();
        card(t.path(), "card0");
        connector(t.path(), "card0-DP-1", "disconnected");
        card(t.path(), "card1");
        connector(t.path(), "card1-HDMI-A-1", "connected");
        assert_eq!(
            discover(t.path(), Path::new("/dev/dri")).unwrap().path,
            "/dev/dri/card1"
        );
    }

    #[test]
    fn nothing_plugged_picks_the_card_that_has_connectors() {
        let t = pi5();
        connector(t.path(), "card1-HDMI-A-1", "disconnected");
        let got = discover(t.path(), Path::new("/dev/dri")).unwrap();
        assert_eq!(got.path, "/dev/dri/card1");
        assert!(got.reason.contains("none connected"));
    }

    #[test]
    fn cards_numbered_past_nine_sort_numerically() {
        let t = tempfile::tempdir().unwrap();
        card(t.path(), "card10");
        card(t.path(), "card2");
        let cards = scan(t.path());
        assert_eq!(cards[0].name, "card2");
    }

    #[test]
    fn two_cards_without_connectors_is_an_error_naming_the_count() {
        let t = tempfile::tempdir().unwrap();
        card(t.path(), "card0");
        card(t.path(), "card1");
        let err = discover(t.path(), Path::new("/dev/dri")).unwrap_err();
        assert!(err.contains("2 cards"), "{err}");
    }

    #[test]
    fn a_card_that_appears_after_the_start_is_found_by_waiting() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().to_path_buf();
        let late = root.clone();
        let maker = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            card(&late, "card0");
        });
        let got = discover_waiting(
            &root,
            Path::new("/dev/dri"),
            std::time::Duration::from_secs(10),
            std::time::Duration::from_millis(20),
        )
        .unwrap();
        maker.join().unwrap();
        assert_eq!(got.path, "/dev/dri/card0");
    }

    #[test]
    fn waiting_gives_up_with_the_card_count_after_the_deadline() {
        let t = tempfile::tempdir().unwrap();
        let err = discover_waiting(
            t.path(),
            Path::new("/dev/dri"),
            std::time::Duration::from_millis(100),
            std::time::Duration::from_millis(20),
        )
        .unwrap_err();
        assert!(err.contains("0 cards"), "{err}");
    }

    #[test]
    fn the_env_override_wins_without_touching_sysfs() {
        let got = display_card(Some("/dev/dri/card7")).unwrap();
        assert_eq!(got.path, "/dev/dri/card7");
        assert!(got.reason.contains("TVBENCH_DRM_CARD"));
    }
}
