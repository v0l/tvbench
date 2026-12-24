use tv_core::setup::Network;

pub const USAGE: &str = "usage: tvbench wifi [scan [--json] | join SSID]\n       join reads the password from stdin, empty for an open network";

pub fn is_wifi(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "wifi")
}

pub fn run(
    args: &[String],
    net: &dyn Network,
    stdin: &mut dyn FnMut() -> String,
) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["wifi", "scan"] => Ok(net
            .scan()?
            .iter()
            .map(|n| {
                let lock = if n.secured { "secured" } else { "open" };
                format!("{:>3}  {lock:<7}  {}\n", n.signal, n.ssid)
            })
            .collect()),
        ["wifi", "scan", "--json"] => {
            let rows: Vec<serde_json::Value> = net
                .scan()?
                .iter()
                .map(|n| serde_json::json!({"ssid": n.ssid, "signal": n.signal, "secured": n.secured}))
                .collect();
            Ok(format!("{}\n", serde_json::Value::from(rows)))
        }
        ["wifi", "join", ssid] => {
            let typed = stdin();
            let password = typed.trim_end_matches(['\r', '\n']);
            net.connect(ssid, (!password.is_empty()).then_some(password))?;
            Ok(format!("joined {ssid}\n"))
        }
        _ => Err(USAGE.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::setup::fakes::FakeNetwork;

    fn go(net: &FakeNetwork, words: &[&str], typed: &str) -> Result<String, String> {
        let args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        run(&args, net, &mut || typed.to_string())
    }

    #[test]
    fn the_wizard_network_is_scanned_and_joined_without_a_window() {
        let net = FakeNetwork::wireless("hunter2");
        let listed = go(&net, &["wifi", "scan"], "").unwrap();
        assert!(listed.contains(" 58  open     Cafe Guest\n"), "{listed}");
        let json = go(&net, &["wifi", "scan", "--json"], "").unwrap();
        assert!(json.contains("\"ssid\":\"Hollow Oak\""), "{json}");
        let wrong = go(&net, &["wifi", "join", "Hollow Oak"], "nope\n");
        assert_eq!(wrong.unwrap_err(), "The password was not accepted");
        let joined = go(&net, &["wifi", "join", "Hollow Oak"], "hunter2\n");
        assert_eq!(joined.unwrap(), "joined Hollow Oak\n");
        assert!(go(&net, &["wifi", "banana"], "").is_err());
    }
}
