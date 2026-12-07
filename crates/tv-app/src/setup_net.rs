use std::path::Path;
use std::process::Command;

use tv_core::setup::{Network, WifiNetwork, WiredLink};

pub struct NmcliNetwork;

fn split_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    fields.last_mut().unwrap().push(n);
                }
            }
            ':' => fields.push(String::new()),
            _ => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

pub fn parse_scan(output: &str) -> Vec<WifiNetwork> {
    output
        .lines()
        .filter_map(|line| {
            let f = split_fields(line);
            let ssid = f.first()?.trim().to_string();
            if ssid.is_empty() {
                return None;
            }
            let signal = f.get(1)?.trim().parse::<u8>().ok()?.min(100);
            let security = f.get(2).map(|s| s.trim()).unwrap_or("");
            Some(WifiNetwork {
                ssid,
                signal,
                secured: !security.is_empty() && security != "--",
            })
        })
        .collect()
}

pub fn explain_failure(stderr: &str) -> String {
    let low = stderr.to_lowercase();
    if low.contains("secrets were required")
        || low.contains("password")
        || low.contains("802-11-wireless-security")
    {
        "The password was not accepted".into()
    } else if low.contains("no network with ssid") {
        "That network is no longer in range".into()
    } else if low.contains("timeout") || low.contains("timed out") {
        "The network did not answer in time".into()
    } else {
        "The box could not join that network".into()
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

pub fn wired_connected(nmcli_states: &str) -> bool {
    wired_connected_device(nmcli_states).is_some()
}

pub fn wired_connected_device(nmcli_states: &str) -> Option<String> {
    nmcli_states.lines().find_map(|line| {
        let f = split_fields(line);
        let wired = f.get(1).map(|t| t.trim()) == Some("ethernet");
        let up = f.get(2).map(|s| s.trim()) == Some("connected");
        (wired && up).then(|| f[0].clone())
    })
}

fn nmcli_wired_device() -> Option<String> {
    let out = Command::new("nmcli")
        .args(["--terse", "--fields", "DEVICE,TYPE,STATE", "device"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    wired_connected_device(&String::from_utf8_lossy(&out.stdout))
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
        nmcli_wired_device().map(|interface| WiredLink {
            source: "nmcli",
            interface,
        })
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, String> {
        let out = Command::new("nmcli")
            .args([
                "--terse",
                "--fields",
                "SSID,SIGNAL,SECURITY",
                "device",
                "wifi",
                "list",
                "--rescan",
                "yes",
            ])
            .output()
            .map_err(|_| "NetworkManager is not available".to_string())?;
        if !out.status.success() {
            return Err(explain_failure(&String::from_utf8_lossy(&out.stderr)));
        }
        Ok(parse_scan(&String::from_utf8_lossy(&out.stdout)))
    }

    fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
        let mut cmd = Command::new("nmcli");
        cmd.args(["device", "wifi", "connect", ssid]);
        if let Some(p) = password {
            cmd.args(["password", p]);
        }
        let out = cmd
            .output()
            .map_err(|_| "NetworkManager is not available".to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(explain_failure(&String::from_utf8_lossy(&out.stderr)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nmcli_terse_output_is_parsed_with_escaped_colons() {
        let out =
            "Hollow Oak 5G:82:WPA2\nCafe\\: Guest:58:\nHidden::WPA2\nOpen One:40:--\nBad:xx:WPA2\n";
        let nets = parse_scan(out);
        let names: Vec<_> = nets.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["Hollow Oak 5G", "Cafe: Guest", "Open One"]);
        assert!(nets[0].secured);
        assert!(!nets[1].secured);
        assert!(!nets[2].secured);
        assert_eq!(nets[0].signal, 82);
    }

    #[test]
    fn failures_get_plain_wording() {
        assert_eq!(
            explain_failure(
                "Error: Connection activation failed: Secrets were required, but not provided."
            ),
            "The password was not accepted"
        );
        assert_eq!(
            explain_failure("Error: No network with SSID 'x' found."),
            "That network is no longer in range"
        );
        assert_eq!(
            explain_failure("boom"),
            "The box could not join that network"
        );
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
        assert_eq!(wired_connected_device(pi_up).as_deref(), Some("end0"));
        assert_eq!(wired_connected_device(two).as_deref(), Some("eth0"));
        for no in [pi_down, negotiating, preparing, unmanaged, wifi_only, ""] {
            assert!(wired_connected_device(no).is_none(), "{no}");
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
    fn a_connected_wired_nmcli_device_counts_even_without_a_carrier_reading() {
        assert!(wired_connected(
            "end0:ethernet:connected\nwlan0:wifi:disconnected\n"
        ));
        assert!(!wired_connected(
            "eth0:ethernet:unavailable\nwlan0:wifi:connected\n"
        ));
        assert!(!wired_connected(""));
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
