use std::net::SocketAddr;
use std::time::Duration;

use serde::Deserialize;
use tv_core::setup::Server;

pub const DISCOVERY_PORT: u16 = 7359;
pub const DISCOVERY_MESSAGE: &[u8] = b"Who is JellyfinServer?";
pub const EMBY_DISCOVERY_MESSAGE: &[u8] = b"who is EmbyServer?";
pub const DISCOVERY_WINDOW: Duration = Duration::from_millis(1500);

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Reply {
    address: String,
    id: String,
    name: String,
}

pub fn parse_reply(bytes: &[u8]) -> Option<Server> {
    let reply: Reply = serde_json::from_slice(bytes).ok()?;
    let address = reply.address.trim().trim_end_matches('/').to_string();
    if address.is_empty() || reply.id.is_empty() {
        return None;
    }
    Some(Server {
        id: reply.id,
        name: reply.name,
        address,
    })
}

pub fn broadcast_target() -> SocketAddr {
    SocketAddr::from(([255, 255, 255, 255], DISCOVERY_PORT))
}

pub fn discover(target: SocketAddr, window: Duration) -> std::io::Result<Vec<Server>> {
    discover_with(target, DISCOVERY_MESSAGE, window)
}

pub fn discover_with(
    target: SocketAddr,
    message: &[u8],
    window: Duration,
) -> std::io::Result<Vec<Server>> {
    let socket_routes = crate::lan::routes(target);
    let replies = crate::lan::exchange(
        &socket_routes,
        &[message.to_vec()],
        window,
        Duration::from_millis(300),
        3,
    );
    let mut found: Vec<Server> = Vec::new();
    let reply_count = replies.len();
    for r in replies {
        if let Some(server) = parse_reply(&r.bytes)
            && !found.iter().any(|s| s.id == server.id)
        {
            found.push(server);
        }
    }
    found.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    log::info!(
        "discovery to {target} over {} routes: {reply_count} replies, {}",
        socket_routes.len(),
        tv_core::count::counted(found.len(), "server")
    );
    for s in &found {
        log::debug!(
            "discovered {} at {}",
            s.name,
            tv_core::redact::host_only(&s.address)
        );
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::net::UdpSocket;

    use super::*;

    fn responder(replies: Vec<String>) -> (SocketAddr, std::thread::JoinHandle<Vec<u8>>) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 256];
            let (n, from) = socket.recv_from(&mut buf).unwrap();
            for r in replies {
                socket.send_to(r.as_bytes(), from).unwrap();
            }
            buf[..n].to_vec()
        });
        (addr, handle)
    }

    fn reply(id: &str, name: &str, addr: &str) -> String {
        format!(r#"{{"Address":"{addr}","Id":"{id}","Name":"{name}","EndpointAddress":null}}"#)
    }

    #[test]
    fn servers_answering_on_a_loopback_socket_are_found_once_each() {
        let (addr, handle) = responder(vec![
            reply("a", "Den", "http://10.0.0.5:8096/"),
            reply("b", "Garage", "http://10.0.0.6:8096"),
            reply("a", "Den", "http://10.0.0.5:8096"),
            "garbage".into(),
        ]);
        let found = discover(addr, Duration::from_millis(400)).unwrap();
        assert_eq!(handle.join().unwrap(), DISCOVERY_MESSAGE);
        let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Den", "Garage"]);
        assert_eq!(found[0].address, "http://10.0.0.5:8096");
    }

    #[test]
    fn servers_are_listed_by_name_whatever_order_they_answer_in() {
        let (addr, handle) = responder(vec![
            reply("b", "Garage", "http://10.0.0.6:8096"),
            reply("a", "Den", "http://10.0.0.5:8096"),
        ]);
        let found = discover(addr, Duration::from_millis(400)).unwrap();
        handle.join().unwrap();
        let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Den", "Garage"]);
    }

    #[test]
    fn the_emby_question_is_sent_and_its_answers_are_read() {
        let (addr, handle) = responder(vec![reply("e", "Study", "http://10.0.0.9:8096")]);
        let found =
            discover_with(addr, EMBY_DISCOVERY_MESSAGE, Duration::from_millis(400)).unwrap();
        assert_eq!(handle.join().unwrap(), EMBY_DISCOVERY_MESSAGE);
        assert_eq!(found[0].name, "Study");
    }

    #[test]
    fn silence_gives_an_empty_list_after_the_window() {
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let found = discover(silent.local_addr().unwrap(), Duration::from_millis(200)).unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn replies_without_an_id_or_address_are_dropped() {
        assert!(parse_reply(br#"{"Address":"","Id":"x","Name":"n"}"#).is_none());
        assert!(parse_reply(br#"{"Address":"http://a","Id":"","Name":"n"}"#).is_none());
        assert!(parse_reply(b"{}").is_none());
    }
}
