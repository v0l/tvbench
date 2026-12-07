use std::path::Path;
use std::process::Command;

use tv_core::setup::{Network, WifiNetwork};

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

pub fn carrier_on(sys_class_net: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(sys_class_net) else {
        return false;
    };
    entries.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let wired = name.starts_with("eth") || name.starts_with("en");
        wired
            && std::fs::read_to_string(e.path().join("carrier"))
                .map(|c| c.trim() == "1")
                .unwrap_or(false)
    })
}

pub fn wired_connected(nmcli_states: &str) -> bool {
    nmcli_states.lines().any(|line| {
        let f = split_fields(line);
        f.get(1).map(|t| t.trim()) == Some("ethernet")
            && f.get(2).map(|s| s.trim()) == Some("connected")
    })
}

fn nmcli_wired_connected() -> bool {
    Command::new("nmcli")
        .args(["--terse", "--fields", "DEVICE,TYPE,STATE", "device"])
        .output()
        .map(|o| o.status.success() && wired_connected(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(false)
}

impl Network for NmcliNetwork {
    fn has_ethernet(&self) -> bool {
        carrier_on(Path::new("/sys/class/net")) || nmcli_wired_connected()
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
