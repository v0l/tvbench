use std::cell::Cell;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};

static ISOLATED: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicU64 = AtomicU64::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static OPEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static CLOSED: Condvar = Condvar::new();

const READ_SLICE: Duration = Duration::from_millis(40);
const HANDOVER: Duration = Duration::from_secs(1);

thread_local! {
    static CURRENT: Cell<Option<u64>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, Debug)]
pub struct Token(Option<u64>);

impl Token {
    pub fn current() -> Token {
        Token(CURRENT.with(Cell::get))
    }

    pub fn live(&self) -> bool {
        self.0
            .is_none_or(|g| GENERATION.load(Ordering::SeqCst) == g)
    }

    pub fn enter<T>(&self, f: impl FnOnce() -> T) -> T {
        let before = CURRENT.with(|c| c.replace(self.0));
        let out = f();
        CURRENT.with(|c| c.set(before));
        out
    }
}

pub struct Search {
    generation: u64,
}

pub fn begin_search() -> Search {
    Search {
        generation: GENERATION.fetch_add(1, Ordering::SeqCst) + 1,
    }
}

pub fn cancel_searches() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

impl Search {
    pub fn token(&self) -> Token {
        Token(Some(self.generation))
    }

    pub fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        self.token().enter(f)
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let _ = GENERATION.compare_exchange(
            self.generation,
            self.generation + 1,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}

struct Slot(Option<u64>);

impl Slot {
    fn take(token: Token) -> Slot {
        let Some(g) = token.0 else {
            return Slot(None);
        };
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + HANDOVER;
        while open.iter().any(|o| *o < g) {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            open = CLOSED
                .wait_timeout(open, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        open.push(g);
        Slot(Some(g))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(g) = self.0 {
            let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(at) = open.iter().position(|o| *o == g) {
                open.swap_remove(at);
            }
            CLOSED.notify_all();
        }
    }
}

pub fn sockets_opened() -> u64 {
    OPENED.load(Ordering::SeqCst)
}

pub fn isolate(on: bool) {
    ISOLATED.store(on, Ordering::SeqCst);
}

pub const ISOLATE_VAR: &str = "TVBENCH_ISOLATE_LAN";

fn env_isolated() -> bool {
    std::env::var_os(ISOLATE_VAR).is_some_and(|v| v != "0")
}

fn refuse_real_network(route: &Route) {
    if env_isolated() && !route.target.ip().is_loopback() {
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr(),
            "{ISOLATE_VAR} is set and a test reached the real network at {}",
            route.target
        );
        std::process::abort();
    }
}

fn isolated() -> bool {
    ISOLATED.load(Ordering::SeqCst) || env_isolated()
}

pub struct Reply {
    pub bytes: Vec<u8>,
    pub from: SocketAddr,
    pub via: Ipv4Addr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Iface {
    pub addr: Ipv4Addr,
    pub broadcast: Ipv4Addr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub bind: Ipv4Addr,
    pub target: SocketAddr,
}

fn mask_of(len: u32) -> u32 {
    if len == 0 { 0 } else { u32::MAX << (32 - len) }
}

pub fn parse_fib_trie(text: &str) -> Vec<Iface> {
    let mut nets: Vec<(u32, u32)> = Vec::new();
    let mut locals: Vec<Ipv4Addr> = Vec::new();
    let mut last: Option<Ipv4Addr> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("+--") {
            if let Some((net, len)) = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.split_once('/'))
                && let (Ok(n), Ok(l)) = (net.parse::<Ipv4Addr>(), len.parse::<u32>())
                && (1..32).contains(&l)
            {
                nets.push((u32::from(n), l));
            }
        } else if let Some(rest) = t.strip_prefix("|--") {
            last = rest.trim().parse().ok();
        } else if t.contains("/32 host LOCAL")
            && let Some(a) = last
            && !a.is_loopback()
            && !a.is_link_local()
            && !locals.contains(&a)
        {
            locals.push(a);
        }
    }
    locals
        .into_iter()
        .map(|addr| {
            let a = u32::from(addr);
            let best = nets
                .iter()
                .filter(|(n, l)| a & mask_of(*l) == *n)
                .max_by_key(|(_, l)| *l);
            let broadcast = match best {
                Some((n, l)) => Ipv4Addr::from(n | !mask_of(*l)),
                None => Ipv4Addr::BROADCAST,
            };
            Iface { addr, broadcast }
        })
        .collect()
}

pub fn interfaces() -> Vec<Iface> {
    if crate::lan_sweep::sandboxed() {
        return crate::lan_sweep::local_ipv4()
            .map(|addr| {
                let [a, b, c, _] = addr.octets();
                vec![Iface {
                    addr,
                    broadcast: Ipv4Addr::new(a, b, c, 255),
                }]
            })
            .unwrap_or_default();
    }
    std::fs::read_to_string("/proc/net/fib_trie")
        .map(|t| parse_fib_trie(&t))
        .unwrap_or_default()
}

pub fn routes_for(target: SocketAddr, ifaces: &[Iface]) -> Vec<Route> {
    let wide = match target.ip() {
        std::net::IpAddr::V4(a) => a.is_multicast() || a.is_broadcast(),
        std::net::IpAddr::V6(_) => false,
    };
    let single = vec![Route {
        bind: Ipv4Addr::UNSPECIFIED,
        target,
    }];
    if !wide || ifaces.is_empty() {
        return single;
    }
    if ISOLATED.load(Ordering::SeqCst) {
        return Vec::new();
    }
    ifaces
        .iter()
        .map(|i| Route {
            bind: i.addr,
            target: if target.ip() == std::net::IpAddr::V4(Ipv4Addr::BROADCAST) {
                SocketAddr::new(std::net::IpAddr::V4(i.broadcast), target.port())
            } else {
                target
            },
        })
        .collect()
}

pub fn routes_on(target: SocketAddr, ifaces: &[Iface]) -> Vec<Route> {
    if isolated() && !target.ip().is_loopback() {
        return Vec::new();
    }
    routes_for(target, ifaces)
}

pub fn routes(target: SocketAddr) -> Vec<Route> {
    routes_on(target, &interfaces())
}

fn open(route: &Route) -> Option<UdpSocket> {
    refuse_real_network(route);
    OPENED.fetch_add(1, Ordering::SeqCst);
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    sock.bind(&SockAddr::from(SocketAddrV4::new(route.bind, 0)))
        .ok()?;
    if let SocketAddr::V4(t) = route.target
        && t.ip().is_multicast()
    {
        if !route.bind.is_unspecified() {
            let _ = sock.set_multicast_if_v4(&route.bind);
        }
        let _ = sock.set_multicast_ttl_v4(2);
    }
    let _ = sock.set_broadcast(true);
    Some(sock.into())
}

pub fn exchange(
    routes: &[Route],
    payloads: &[Vec<u8>],
    wait: Duration,
    gap: Duration,
    times: u32,
) -> Vec<Reply> {
    let token = Token::current();
    thread::scope(|s| {
        let handles: Vec<_> = routes
            .iter()
            .map(|r| s.spawn(move || exchange_on(token, r, payloads, wait, gap, times)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

fn exchange_on(
    token: Token,
    route: &Route,
    payloads: &[Vec<u8>],
    wait: Duration,
    gap: Duration,
    times: u32,
) -> Vec<Reply> {
    if !token.live() {
        return Vec::new();
    }
    let _slot = Slot::take(token);
    if !token.live() {
        return Vec::new();
    }
    let Some(socket) = open(route) else {
        return Vec::new();
    };
    let start = Instant::now();
    let deadline = start + wait;
    let mut sent = 0;
    let mut next = start;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while token.live() {
        let now = Instant::now();
        if sent < times && now >= next {
            for p in payloads {
                crate::lan_sweep::send_all(&socket, p, route.target);
            }
            sent += 1;
            next = now + gap;
        }
        if now >= deadline {
            break;
        }
        let until = if sent < times {
            next.min(deadline)
        } else {
            deadline
        };
        let slice = until
            .saturating_duration_since(Instant::now())
            .clamp(Duration::from_millis(1), READ_SLICE);
        let _ = socket.set_read_timeout(Some(slice));
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => out.push(Reply {
                bytes: buf[..n].to_vec(),
                from,
                via: route.bind,
            }),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    out
}

pub fn listen(group: Ipv4Addr, port: u16, ifaces: &[Iface], wait: Duration) -> Vec<Reply> {
    let token = Token::current();
    if !token.live() || isolated() {
        return Vec::new();
    }
    OPENED.fetch_add(1, Ordering::SeqCst);
    let _slot = Slot::take(token);
    if !token.live() {
        return Vec::new();
    }
    let Ok(sock) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
        return Vec::new();
    };
    let _ = sock.set_reuse_address(true);
    #[cfg(unix)]
    let _ = sock.set_reuse_port(true);
    if sock
        .bind(&SockAddr::from(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            port,
        )))
        .is_err()
    {
        return Vec::new();
    }
    let mut joined = false;
    for i in ifaces {
        joined |= sock.join_multicast_v4(&group, &i.addr).is_ok();
    }
    if !joined
        && sock
            .join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)
            .is_err()
    {
        return Vec::new();
    }
    let socket: UdpSocket = sock.into();
    let deadline = Instant::now() + wait;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if !token.live() {
            break;
        }
        let _ = socket.set_read_timeout(Some(left.clamp(Duration::from_millis(1), READ_SLICE)));
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => out.push(Reply {
                bytes: buf[..n].to_vec(),
                from,
                via: Ipv4Addr::UNSPECIFIED,
            }),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIE: &str = "Main:\n  +-- 0.0.0.0/0 3 0 5\n     |-- 0.0.0.0\n        /0 universe UNICAST\n     +-- 192.0.2.0/24 2 0 2\n        |-- 192.0.2.0\n           /24 link UNICAST\n        |-- 192.0.2.5\n           /32 host LOCAL\n        |-- 192.0.2.255\n           /32 link BROADCAST\n     +-- 127.0.0.0/8 2 0 2\n        |-- 127.0.0.1\n           /32 host LOCAL\n     +-- 192.168.9.0/25 2 0 2\n        |-- 192.168.9.7\n           /32 host LOCAL\nLocal:\n        |-- 192.0.2.5\n           /32 host LOCAL\n";

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn local_addresses_come_once_each_with_their_broadcast() {
        assert_eq!(
            parse_fib_trie(TRIE),
            vec![
                Iface {
                    addr: ip("192.0.2.5"),
                    broadcast: ip("192.0.2.255")
                },
                Iface {
                    addr: ip("192.168.9.7"),
                    broadcast: ip("192.168.9.127")
                },
            ]
        );
    }

    #[test]
    fn a_unicast_target_uses_the_wildcard_only() {
        let t: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let ifaces = parse_fib_trie(TRIE);
        assert_eq!(
            routes_for(t, &ifaces),
            vec![Route {
                bind: Ipv4Addr::UNSPECIFIED,
                target: t
            }]
        );
    }

    #[test]
    fn multicast_is_sent_from_every_interface_and_broadcast_goes_to_each_subnet() {
        let ifaces = parse_fib_trie(TRIE);
        let m: SocketAddr = "239.255.255.250:1900".parse().unwrap();
        let r = routes_for(m, &ifaces);
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(|x| x.target == m));
        assert_eq!(r[0].bind, ip("192.0.2.5"));
        assert_eq!(r[1].bind, ip("192.168.9.7"));
        let b: SocketAddr = "255.255.255.255:7359".parse().unwrap();
        let r = routes_for(b, &ifaces);
        assert_eq!(r[0].target, "192.0.2.255:7359".parse().unwrap());
        assert_eq!(r[1].target, "192.168.9.127:7359".parse().unwrap());
    }

    #[test]
    fn no_interfaces_falls_back_to_the_wildcard() {
        let m: SocketAddr = "239.255.255.250:1900".parse().unwrap();
        assert_eq!(routes_for(m, &[]).len(), 1);
    }
}
