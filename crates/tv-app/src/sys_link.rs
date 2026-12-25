use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use tv_core::setup::{Network, WifiNetwork, WiredLink};

pub struct SysLinkNetwork {
    root: PathBuf,
    route: fn() -> Option<Ipv4Addr>,
}

impl SysLinkNetwork {
    pub fn new() -> SysLinkNetwork {
        SysLinkNetwork {
            route: tv_providers::lan_sweep::local_ipv4,
            ..SysLinkNetwork::at("/sys/class/net")
        }
    }

    pub fn at(root: impl Into<PathBuf>) -> SysLinkNetwork {
        SysLinkNetwork {
            root: root.into(),
            route: || None,
        }
    }

    pub fn routed_by(mut self, route: fn() -> Option<Ipv4Addr>) -> SysLinkNetwork {
        self.route = route;
        self
    }

    pub fn online(&self) -> bool {
        !up_interfaces(&self.root).is_empty()
            || (!readable(&self.root) && (self.route)().is_some())
    }
}

impl Default for SysLinkNetwork {
    fn default() -> Self {
        SysLinkNetwork::new()
    }
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn readable(root: &Path) -> bool {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| !read(&e.path(), "operstate").is_empty())
}

fn up_interfaces(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n != "lo")
        .filter(|n| {
            let dir = root.join(n);
            read(&dir, "operstate") == "up" && read(&dir, "carrier") != "0"
        })
        .collect();
    names.sort();
    names
}

fn is_wireless(root: &Path, name: &str) -> bool {
    root.join(name).join("wireless").exists() || name.starts_with("wl")
}

impl Network for SysLinkNetwork {
    fn has_ethernet(&self) -> bool {
        self.wired_link().is_some()
    }

    fn wired_link(&self) -> Option<WiredLink> {
        up_interfaces(&self.root)
            .into_iter()
            .find(|n| !is_wireless(&self.root, n))
            .map(|interface| WiredLink {
                source: "sysfs",
                interface,
            })
            .or_else(|| {
                if readable(&self.root) {
                    return None;
                }
                (self.route)().map(|address| WiredLink {
                    source: "route",
                    interface: address.to_string(),
                })
            })
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, String> {
        Err("The operating system manages the network".into())
    }

    fn connect(&self, _ssid: &str, _password: Option<&str>) -> Result<(), String> {
        Err("The operating system manages the network".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str, ifaces: &[(&str, &str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tvb-sys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (n, state, carrier) in ifaces {
            std::fs::create_dir_all(dir.join(n)).unwrap();
            std::fs::write(dir.join(n).join("operstate"), format!("{state}\n")).unwrap();
            std::fs::write(dir.join(n).join("carrier"), format!("{carrier}\n")).unwrap();
        }
        dir
    }

    #[test]
    fn a_wired_link_that_is_up_is_online_and_wired() {
        let dir = tree(
            "wired",
            &[
                ("lo", "unknown", "1"),
                ("eth0", "up", "1"),
                ("wlan0", "down", "0"),
            ],
        );
        let net = SysLinkNetwork::at(&dir);
        assert!(net.online());
        assert!(net.has_ethernet());
        assert_eq!(net.wired_link().unwrap().interface, "eth0");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wifi_only_tv_is_online_without_ethernet() {
        let dir = tree(
            "wifi",
            &[
                ("lo", "up", "1"),
                ("eth0", "down", "0"),
                ("wlan0", "up", "1"),
            ],
        );
        let net = SysLinkNetwork::at(&dir);
        assert!(net.online());
        assert!(!net.has_ethernet());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn loopback_alone_and_down_links_are_no_link() {
        let dir = tree(
            "none",
            &[
                ("lo", "up", "1"),
                ("eth0", "down", "0"),
                ("wlan0", "down", "0"),
            ],
        );
        let net = SysLinkNetwork::at(&dir);
        assert!(!net.online());
        assert!(!net.has_ethernet());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_routed_address_is_a_link_where_the_os_hides_or_has_no_interface_tree() {
        let net = SysLinkNetwork::at("/nonexistent/tvbench-sys")
            .routed_by(|| Some(Ipv4Addr::new(192, 168, 1, 7)));
        assert!(net.online());
        assert!(net.has_ethernet());
        assert_eq!(net.wired_link().unwrap().source, "route");
    }

    #[test]
    fn a_readable_interface_tree_is_believed_over_the_route() {
        let dir = tree("routed", &[("eth0", "down", "0"), ("wlan0", "up", "1")]);
        let net = SysLinkNetwork::at(&dir).routed_by(|| Some(Ipv4Addr::new(192, 168, 1, 7)));
        assert!(net.online());
        assert!(!net.has_ethernet());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_tree_is_no_link_and_needs_no_nmcli() {
        let net = SysLinkNetwork::at("/nonexistent/tvbench-sys");
        assert!(!net.online());
        assert!(net.scan().is_err());
    }
}
