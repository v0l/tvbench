use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::protocol::*;
use crate::web;

#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub bearer: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    fn json<T: serde::Serialize>(status: u16, v: &T) -> Response {
        Response {
            status,
            content_type: "application/json",
            body: serde_json::to_vec(v).unwrap_or_default(),
        }
    }

    fn error(status: u16, msg: &str) -> Response {
        Response::json(status, &ErrorReply { error: msg.into() })
    }
}

pub type Rng = Box<dyn FnMut() -> u64 + Send>;

struct State {
    code: String,
    failures: u32,
    tokens: Vec<String>,
    queue: VecDeque<Command>,
    status: Status,
    rng: Rng,
}

pub struct Service {
    state: Mutex<State>,
    store: Option<PathBuf>,
    on_command: Mutex<Option<std::sync::Arc<dyn Fn() + Send + Sync>>>,
}

pub fn os_rng() -> Rng {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom").ok();
    Box::new(move || {
        let mut b = [0u8; 8];
        if let Some(f) = &mut f
            && f.read_exact(&mut b).is_ok()
        {
            return u64::from_le_bytes(b);
        }
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.finish()
    })
}

fn new_code(rng: &mut Rng) -> String {
    let n = rng() % 10u64.pow(CODE_DIGITS as u32);
    format!("{n:0width$}", width = CODE_DIGITS)
}

fn new_token(rng: &mut Rng) -> String {
    format!("{:016x}{:016x}", rng(), rng())
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

impl Service {
    pub fn new(mut rng: Rng, store: Option<PathBuf>) -> Service {
        let tokens = store
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let code = new_code(&mut rng);
        Service {
            state: Mutex::new(State {
                code,
                failures: 0,
                tokens,
                queue: VecDeque::new(),
                status: Status::default(),
                rng,
            }),
            store,
            on_command: Mutex::new(None),
        }
    }

    pub fn on_command(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self.on_command.lock().unwrap() = Some(std::sync::Arc::new(hook));
    }

    pub fn code(&self) -> String {
        self.state.lock().unwrap().code.clone()
    }

    pub fn paired_count(&self) -> usize {
        self.state.lock().unwrap().tokens.len()
    }

    pub fn forget_all(&self) {
        let mut s = self.state.lock().unwrap();
        s.tokens.clear();
        self.save(&s);
    }

    pub fn set_status(&self, status: Status) {
        self.state.lock().unwrap().status = status;
    }

    pub fn drain(&self) -> Vec<Command> {
        self.state.lock().unwrap().queue.drain(..).collect()
    }

    fn save(&self, s: &State) {
        let Some(path) = &self.store else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(text) = serde_json::to_string(&s.tokens) else {
            return;
        };
        write_private(path, text.as_bytes());
    }

    pub fn handle(&self, req: &Request) -> Response {
        let path = req.path.split('?').next().unwrap_or("");
        match (req.method.as_str(), path) {
            ("GET", p) if !p.starts_with("/api/") => match web::asset(p) {
                Some((ty, body)) => Response {
                    status: 200,
                    content_type: ty,
                    body: body.to_vec(),
                },
                None => Response::error(404, "not found"),
            },
            ("POST", "/api/pair") => self.pair(req),
            ("GET", "/api/state") => self.authed(req, |s| Response::json(200, &s.status)),
            ("POST", "/api/command") => {
                let r = self.authed(req, |s| command(s, req));
                if r.status == 200 {
                    let hook = self.on_command.lock().unwrap().clone();
                    if let Some(hook) = hook {
                        hook();
                    }
                }
                r
            }
            (_, "/api/pair" | "/api/state" | "/api/command") => {
                Response::error(405, "method not allowed")
            }
            _ => Response::error(404, "not found"),
        }
    }

    fn authed(&self, req: &Request, f: impl FnOnce(&mut State) -> Response) -> Response {
        let mut s = self.state.lock().unwrap();
        let ok = req
            .bearer
            .as_deref()
            .is_some_and(|t| s.tokens.iter().any(|k| same(k, t)));
        if !ok {
            return Response::error(401, "not paired");
        }
        f(&mut s)
    }

    fn pair(&self, req: &Request) -> Response {
        let Ok(body) = serde_json::from_slice::<PairRequest>(&req.body) else {
            return Response::error(400, "bad request");
        };
        let mut s = self.state.lock().unwrap();
        let given: String = body.code.chars().filter(|c| !c.is_whitespace()).collect();
        if !same(&s.code, &given) {
            s.failures += 1;
            if s.failures >= MAX_FAILURES {
                s.failures = 0;
                let c = new_code(&mut s.rng);
                s.code = c;
                return Response::error(429, "too many wrong codes, read the new code on the TV");
            }
            return Response::error(403, "wrong code");
        }
        let token = new_token(&mut s.rng);
        s.tokens.push(token.clone());
        let c = new_code(&mut s.rng);
        s.code = c;
        s.failures = 0;
        self.save(&s);
        Response::json(200, &PairReply { token })
    }
}

fn command(s: &mut State, req: &Request) -> Response {
    let Ok(cmd) = serde_json::from_slice::<Command>(&req.body) else {
        return Response::error(400, "bad command");
    };
    let cmd = match cmd {
        Command::Text { text } => {
            let text: String = text
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_TEXT)
                .collect();
            if text.is_empty() {
                return Response::error(400, "empty text");
            }
            Command::Text { text }
        }
        Command::Volume { delta } => Command::Volume {
            delta: delta.clamp(-100, 100),
        },
        other => other,
    };
    if s.queue.len() >= MAX_QUEUE {
        return Response::error(503, "busy");
    }
    s.queue.push_back(cmd);
    Response::json(200, &s.status)
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
    {
        let _ = f.write_all(bytes);
    }
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) {
    let _ = std::fs::write(path, bytes);
}
