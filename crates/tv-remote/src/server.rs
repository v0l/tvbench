use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::protocol::*;
use crate::service::{Request, Response, Service, os_rng};

pub struct Remote {
    pub service: Arc<Service>,
    pub port: u16,
}

impl Remote {
    pub fn start(bind: &str, store: Option<PathBuf>) -> std::io::Result<Remote> {
        let listener = TcpListener::bind(bind)?;
        let port = listener.local_addr()?.port();
        let service = Arc::new(Service::new(os_rng(), store));
        let svc = service.clone();
        let live = Arc::new(AtomicUsize::new(0));
        thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let svc = svc.clone();
                let live = live.clone();
                let free = live.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                    (n < MAX_CONNECTIONS).then_some(n + 1)
                });
                if free.is_err() {
                    refuse_busy(conn);
                    continue;
                }
                thread::spawn(move || {
                    struct Held(Arc<AtomicUsize>);
                    impl Drop for Held {
                        fn drop(&mut self) {
                            self.0.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    let _held = Held(live);
                    let _ = serve(conn, &svc);
                });
            }
        });
        Ok(Remote { service, port })
    }

    pub fn url(&self) -> String {
        match lan_ip() {
            Some(ip) => format!("http://{ip}:{}", self.port),
            None => format!("port {}", self.port),
        }
    }
}

pub fn lan_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

pub fn parse_request(r: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    r.take(2048).read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut length = 0usize;
    let mut bearer = None;
    for _ in 0..64 {
        let mut h = String::new();
        r.take(4096).read_line(&mut h).ok()?;
        let h = h.trim_end();
        if h.is_empty() {
            let mut body = vec![0u8; length];
            r.read_exact(&mut body).ok()?;
            return Some(Request {
                method,
                path,
                bearer,
                body,
            });
        }
        let (k, v) = h.split_once(':')?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => {
                length = v.parse().ok()?;
                if length > MAX_BODY {
                    return None;
                }
            }
            "authorization" => {
                bearer = v.strip_prefix("Bearer ").map(|t| t.trim().to_string());
            }
            _ => {}
        }
    }
    None
}

pub fn write_response(w: &mut impl Write, resp: &Response) -> std::io::Result<()> {
    let reason = match resp.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Error",
    };
    write!(
        w,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        resp.status,
        reason,
        resp.content_type,
        resp.body.len()
    )?;
    w.write_all(&resp.body)
}

fn refuse_busy(mut conn: TcpStream) {
    let busy = Response {
        status: 503,
        content_type: "application/json",
        body: br#"{"error":"busy"}"#.to_vec(),
    };
    let _ = conn.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 1024];
    let _ = conn.read(&mut sink);
    let _ = write_response(&mut conn, &busy);
    let _ = conn.shutdown(std::net::Shutdown::Write);
    let _ = conn.read(&mut sink);
}

fn serve(conn: TcpStream, svc: &Service) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    conn.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    let resp = match parse_request(&mut reader) {
        Some(req) => svc.handle(&req),
        None => Response {
            status: 400,
            content_type: "application/json",
            body: br#"{"error":"bad request"}"#.to_vec(),
        },
    };
    let mut w = conn;
    write_response(&mut w, &resp)
}
