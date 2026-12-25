use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};

pub fn local_ipv4() -> Option<Ipv4Addr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("192.0.2.1:9").ok()?;
    match probe.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn is_group_or_broadcast(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_multicast() || v4.is_broadcast(),
        IpAddr::V6(v6) => v6.is_multicast(),
    }
}

pub fn expand(target: SocketAddr, local: Option<Ipv4Addr>, sweep: bool) -> Vec<SocketAddr> {
    if !sweep || !is_group_or_broadcast(target.ip()) {
        return vec![target];
    }
    let Some(local) = local else {
        return vec![target];
    };
    let [a, b, c, me] = local.octets();
    (1..=254u8)
        .filter(|h| *h != me)
        .map(|h| SocketAddr::from((Ipv4Addr::new(a, b, c, h), target.port())))
        .collect()
}

static SANDBOXED: AtomicBool = AtomicBool::new(false);

pub fn provide_sandbox() {
    SANDBOXED.store(true, Ordering::Relaxed);
}

pub fn sandboxed() -> bool {
    SANDBOXED.load(Ordering::Relaxed)
}

pub struct RoutedProbe;

impl RoutedProbe {
    pub fn state_for(local: Option<Ipv4Addr>) -> tv_core::network::NetworkState {
        match local {
            Some(addr) => tv_core::network::NetworkState {
                addresses: vec![addr],
                ..tv_core::network::NetworkState::up()
            },
            None => tv_core::network::NetworkState::unplugged(),
        }
    }
}

impl tv_core::network::NetworkProbe for RoutedProbe {
    fn read(&mut self) -> tv_core::network::NetworkState {
        RoutedProbe::state_for(local_ipv4())
    }
}

pub fn targets(target: SocketAddr) -> Vec<SocketAddr> {
    let sweep = sandboxed();
    expand(target, if sweep { local_ipv4() } else { None }, sweep)
}

pub fn send_all(socket: &UdpSocket, payload: &[u8], target: SocketAddr) -> bool {
    let mut sent = false;
    for t in targets(target) {
        if socket.send_to(payload, t).is_ok() {
            sent = true;
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn a_sandboxed_device_is_online_exactly_when_the_kernel_routes_from_a_real_address() {
        use tv_core::network::NetworkStatus;
        let up = RoutedProbe::state_for(Some(Ipv4Addr::new(10, 0, 2, 15)));
        assert_eq!(up.status(), NetworkStatus::Up);
        assert_eq!(up.addresses, vec![Ipv4Addr::new(10, 0, 2, 15)]);
        assert!(!RoutedProbe::state_for(None).status().is_up());
    }

    #[test]
    fn a_multicast_target_becomes_every_other_host_on_the_subnet() {
        let t = expand(
            addr("239.255.255.250:1900"),
            Some(Ipv4Addr::new(192, 168, 1, 40)),
            true,
        );
        assert_eq!(t.len(), 253);
        assert!(t.contains(&addr("192.168.1.228:1900")));
        assert!(!t.contains(&addr("192.168.1.40:1900")));
        assert!(t.iter().all(|a| a.port() == 1900));
    }

    #[test]
    fn a_broadcast_target_is_swept_with_its_own_port() {
        let t = expand(
            addr("255.255.255.255:7359"),
            Some(Ipv4Addr::new(10, 100, 2, 7)),
            true,
        );
        assert!(t.contains(&addr("10.100.2.228:7359")));
    }

    #[test]
    fn a_unicast_target_is_left_alone() {
        let t = expand(
            addr("10.0.0.5:1900"),
            Some(Ipv4Addr::new(10, 0, 0, 9)),
            true,
        );
        assert_eq!(t, vec![addr("10.0.0.5:1900")]);
    }

    #[test]
    fn nothing_is_swept_when_sweeping_is_off_or_the_address_is_unknown() {
        let g = addr("239.255.255.250:1900");
        assert_eq!(expand(g, Some(Ipv4Addr::new(10, 0, 0, 9)), false), vec![g]);
        assert_eq!(expand(g, None, true), vec![g]);
    }
}
