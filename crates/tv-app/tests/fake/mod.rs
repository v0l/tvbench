#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub struct Request {
    pub method: String,
    pub path: String,
    pub body: String,
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

impl Response {
    pub fn json(body: &str) -> Response {
        Response {
            status: 200,
            content_type: "application/json",
            body: body.to_string(),
        }
    }

    pub fn xml(body: &str) -> Response {
        Response {
            status: 200,
            content_type: "text/xml",
            body: body.to_string(),
        }
    }

    pub fn status(status: u16) -> Response {
        Response {
            status,
            content_type: "text/plain",
            body: String::new(),
        }
    }
}

pub struct Fake {
    pub base: String,
    stop: Arc<AtomicBool>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

pub fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let len: usize = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some(Request {
        method,
        path,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}

pub fn serve<F>(handler: F) -> Fake
where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut stream) = stream else { continue };
            let handler = handler.clone();
            thread::spawn(move || {
                let Some(req) = read_request(&mut stream) else {
                    return;
                };
                let r = handler(&req);
                let out = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    r.status,
                    r.content_type,
                    r.body.len(),
                    r.body
                );
                let _ = stream.write_all(out.as_bytes());
            });
        }
    });
    Fake { base, stop }
}

pub fn jellyfin() -> Fake {
    serve(|req| {
        let p = req.path.as_str();
        match (req.method.as_str(), p) {
            ("GET", "/System/Info/Public") => {
                Response::json(r#"{"ServerName":"Fake Jellyfin","Version":"10.9.0","Id":"srv1"}"#)
            }
            ("POST", "/Users/AuthenticateByName") => {
                let compact: String = req.body.split_whitespace().collect();
                if compact.contains("\"Pw\":\"good\"") {
                    Response::json(r#"{"AccessToken":"tok","User":{"Id":"u1","Name":"ada"}}"#)
                } else {
                    Response::status(401)
                }
            }
            ("POST", "/QuickConnect/Initiate") => {
                Response::json(r#"{"Secret":"s1","Code":"123456"}"#)
            }
            ("GET", q) if q.starts_with("/QuickConnect/Connect") => {
                Response::json(r#"{"Authenticated":true}"#)
            }
            ("POST", "/Users/AuthenticateWithQuickConnect") => {
                Response::json(r#"{"AccessToken":"tok2","User":{"Id":"u2","Name":"grace"}}"#)
            }
            ("GET", "/Users/u1") => Response::json(r#"{"Name":"ada"}"#),
            ("GET", "/Users/u2") => Response::json(r#"{"Name":"grace"}"#),
            ("GET", q) if q.starts_with("/Users/u") && q.contains("/Views") => Response::json(
                r#"{"Items":[{"Id":"m","Name":"Movies","CollectionType":"movies"},{"Id":"s","Name":"Shows","CollectionType":"tvshows"}]}"#,
            ),
            _ => Response::status(404),
        }
    })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn dlna() -> Fake {
    serve(|req| {
        if req.method == "GET" && req.path == "/desc.xml" {
            return Response::xml(
                "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device><friendlyName>Attic</friendlyName><serviceList><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/ctl/cd</controlURL></service></serviceList></device></root>",
            );
        }
        if req.method == "POST" && req.path == "/ctl/cd" {
            let didl = "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><container id=\"2\" parentID=\"0\" childCount=\"0\" restricted=\"1\"><dc:title>Attic Videos</dc:title><upnp:class>object.container.storageFolder</upnp:class></container></DIDL-Lite>";
            return Response::xml(&format!(
                "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:BrowseResponse xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>{}</Result><NumberReturned>1</NumberReturned><TotalMatches>1</TotalMatches><UpdateID>1</UpdateID></u:BrowseResponse></s:Body></s:Envelope>",
                escape(didl)
            ));
        }
        Response::status(404)
    })
}
