pub mod fakes;
pub mod keyboard;
pub mod machine;
pub mod runner;
pub mod store;

#[cfg(test)]
mod machine_tests;

pub use keyboard::{Cell, Keyboard};
pub use machine::{Action, Effect, Event, Screen, Setup};
pub use runner::Runner;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    Unreachable(String),
    Rejected(String),
}

impl ApiError {
    pub fn message(&self) -> &str {
        match self {
            ApiError::Unreachable(m) | ApiError::Rejected(m) => m,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub address: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub user_id: String,
    pub user_name: String,
    pub token: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("user_id", &self.user_id)
            .field("user_name", &self.user_name)
            .field("token", &"redacted")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub code: String,
    pub secret: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickConnectState {
    Pending,
    Authorized,
    Expired,
}

pub struct WiredLink {
    pub source: &'static str,
    pub interface: String,
}

pub trait Network: Send + Sync {
    fn has_ethernet(&self) -> bool;
    fn wired_link(&self) -> Option<WiredLink> {
        self.has_ethernet().then(|| WiredLink {
            source: "fake",
            interface: "fake0".into(),
        })
    }
    fn scan(&self) -> Result<Vec<WifiNetwork>, String>;
    fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String>;
}

pub trait ServerApi: Send + Sync {
    fn discover(&self) -> Result<Vec<Server>, String>;
    fn probe(&self, address: &str) -> Result<Server, ApiError>;
    fn quick_connect_start(&self, address: &str) -> Result<Ticket, ApiError>;
    fn quick_connect_poll(
        &self,
        address: &str,
        secret: &str,
    ) -> Result<QuickConnectState, ApiError>;
    fn quick_connect_session(&self, address: &str, secret: &str) -> Result<Session, ApiError>;
    fn login(&self, address: &str, user: &str, password: &str) -> Result<Session, ApiError>;
}

pub const DEFAULT_PORT: u16 = 8096;

pub fn normalize_address(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches('/');
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match t.split_once("://") {
        Some((s, r)) if s == "http" || s == "https" => (s, r),
        Some(_) => return None,
        None => ("http", t),
    };
    let host_part = rest.split('/').next().unwrap_or("");
    if host_part.is_empty() {
        return None;
    }
    let has_port = match host_part.rsplit_once(':') {
        Some((_, p)) => p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty(),
        None => false,
    };
    if host_part.ends_with(':') {
        return None;
    }
    if has_port || t.contains("://") {
        Some(format!("{scheme}://{rest}"))
    } else {
        Some(format!(
            "{scheme}://{rest_host}:{DEFAULT_PORT}",
            rest_host = rest
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_a_scheme_and_the_default_port() {
        assert_eq!(
            normalize_address("192.168.1.5").as_deref(),
            Some("http://192.168.1.5:8096")
        );
        assert_eq!(
            normalize_address("nas.local:8920").as_deref(),
            Some("http://nas.local:8920")
        );
        assert_eq!(
            normalize_address("https://media.example.org/").as_deref(),
            Some("https://media.example.org")
        );
        assert_eq!(
            normalize_address("http://10.0.0.2:8096/jellyfin").as_deref(),
            Some("http://10.0.0.2:8096/jellyfin")
        );
        assert_eq!(normalize_address("  "), None);
        assert_eq!(normalize_address("ftp://x"), None);
        assert_eq!(normalize_address("a b"), None);
        assert_eq!(normalize_address("host:"), None);
    }

    #[test]
    fn a_session_never_prints_its_token() {
        let s = Session {
            user_id: "u".into(),
            user_name: "n".into(),
            token: "secret-token".into(),
        };
        assert!(!format!("{s:?}").contains("secret-token"));
    }
}
