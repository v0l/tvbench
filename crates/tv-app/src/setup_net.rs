use std::path::Path;
use std::time::Instant;

use tv_core::netctl::{REPLY_LIMIT, Request};
use tv_core::netstatus::{IfaceInfo, Kind, SCAN_SETTLE};
use tv_core::netsys::SystemBackend;
use tv_core::setup::{Network, WifiNetwork, WiredLink};

pub struct NmcliNetwork {
    backend: SystemBackend,
}

impl NmcliNetwork {
    pub fn system() -> NmcliNetwork {
        NmcliNetwork {
            backend: SystemBackend::system(),
        }
    }
}

fn is_wired_name(name: &str) -> bool {
    name.starts_with("eth") || name.starts_with("en")
}

pub fn carrier_interface(sys_class_net: &Path) -> Option<String> {
    let entries = std::fs::read_dir(sys_class_net).ok()?;
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| is_wired_name(n))
        .filter(|n| {
            std::fs::read_to_string(sys_class_net.join(n).join("carrier"))
                .map(|c| c.trim() == "1")
                .unwrap_or(false)
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

pub fn carrier_on(sys_class_net: &Path) -> bool {
    carrier_interface(sys_class_net).is_some()
}

fn wired_connected_device(devices: Vec<IfaceInfo>) -> Option<String> {
    devices
        .into_iter()
        .find(|d| d.kind == Kind::Ethernet && d.state == "connected")
        .map(|d| d.name)
}

impl Network for NmcliNetwork {
    fn has_ethernet(&self) -> bool {
        self.wired_link().is_some()
    }

    fn wired_link(&self) -> Option<WiredLink> {
        if let Some(interface) = carrier_interface(Path::new("/sys/class/net")) {
            return Some(WiredLink {
                source: "carrier",
                interface,
            });
        }
        let interface = wired_connected_device(self.backend.devices().ok()?)?;
        Some(WiredLink {
            source: "nmcli",
            interface,
        })
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, String> {
        log::info!("setup: wifi scan started");
        let started = Instant::now();
        let found = self.backend.fresh_scan(SCAN_SETTLE);
        let secs = started.elapsed().as_secs_f32();
        match &found {
            Ok(list) => log::info!("setup: wifi scan found {} in {secs:.1} s", list.len()),
            Err(why) => log::warn!("setup: wifi scan failed after {secs:.1} s: {why}"),
        }
        Ok(found?
            .into_iter()
            .map(|ap| WifiNetwork {
                ssid: ap.ssid,
                signal: ap.signal,
                secured: ap.secured,
            })
            .collect())
    }

    fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
        let join = Request::WifiConnect {
            ssid: ssid.into(),
            hidden: false,
        };
        log::info!("setup: wifi join asked of the network helper");
        let started = Instant::now();
        let result = match self.backend.request(&join, password, REPLY_LIMIT) {
            Ok(reply) if reply.is_error() => Err(reply.message),
            Ok(_) => Ok(()),
            Err(why) => Err(why),
        };
        let secs = started.elapsed().as_secs_f32();
        match &result {
            Ok(()) => log::info!("setup: wifi joined in {secs:.1} s"),
            Err(why) => log::warn!("setup: wifi join failed after {secs:.1} s: {why}"),
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::netstatus::parse_devices;

    fn wired(nmcli_states: &str) -> Option<String> {
        wired_connected_device(parse_devices(nmcli_states))
    }

    #[test]
    fn nmcli_device_states_from_a_pi_and_a_laptop_are_read_correctly() {
        let pi_up = "end0:ethernet:connected\nwlan0:wifi:disconnected\np2p-dev-wlan0:wifi-p2p:disconnected\nlo:loopback:connected (externally)\n";
        let pi_down =
            "end0:ethernet:unavailable\nwlan0:wifi:connected\nlo:loopback:connected (externally)\n";
        let negotiating =
            "eth0:ethernet:connecting (getting IP configuration)\nwlan0:wifi:disconnected\n";
        let preparing = "eth0:ethernet:connecting (prepare)\n";
        let unmanaged = "enp1s0:ethernet:unmanaged\nlo:loopback:unmanaged\n";
        let wifi_only = "wlan0:wifi:connected\nlo:loopback:connected (externally)\n";
        let two = "eth1:ethernet:unavailable\neth0:ethernet:connected\nwlan0:wifi:connected\n";
        assert_eq!(wired(pi_up).as_deref(), Some("end0"));
        assert_eq!(wired(two).as_deref(), Some("eth0"));
        for no in [pi_down, negotiating, preparing, unmanaged, wifi_only, ""] {
            assert!(wired(no).is_none(), "{no}");
        }
    }

    #[test]
    fn the_pi5_onboard_nic_named_end0_or_eth0_is_found_by_carrier() {
        for name in ["end0", "eth0"] {
            let dir = std::env::temp_dir().join(format!("tvb-net-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for n in ["lo", "wlan0", name] {
                std::fs::create_dir_all(dir.join(n)).unwrap();
                std::fs::write(dir.join(n).join("carrier"), "1\n").unwrap();
            }
            assert_eq!(carrier_interface(&dir).as_deref(), Some(name));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn the_carrier_is_read_again_on_every_call() {
        let dir = std::env::temp_dir().join(format!("tvb-net-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("end0")).unwrap();
        let readings: Vec<bool> = ["0\n", "0\n", "1\n", "0\n"]
            .iter()
            .map(|v| {
                std::fs::write(dir.join("end0/carrier"), v).unwrap();
                carrier_on(&dir)
            })
            .collect();
        assert_eq!(readings, [false, false, true, false]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ethernet_is_read_from_the_carrier_file_of_wired_interfaces() {
        let dir = std::env::temp_dir().join(format!("tvb-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("wlan0")).unwrap();
        std::fs::create_dir_all(dir.join("eth0")).unwrap();
        std::fs::write(dir.join("wlan0/carrier"), "1\n").unwrap();
        std::fs::write(dir.join("eth0/carrier"), "0\n").unwrap();
        assert!(!carrier_on(&dir));
        std::fs::write(dir.join("eth0/carrier"), "1\n").unwrap();
        assert!(carrier_on(&dir));
        let _ = std::fs::remove_dir_all(dir);
    }
}
