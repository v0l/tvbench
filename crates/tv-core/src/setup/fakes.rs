use std::sync::Mutex;

use super::{
    ApiError, Network, QuickConnectState, Server, ServerApi, Session, Ticket, WifiNetwork,
};

pub struct FakeNetwork {
    pub delay_ms: u64,
    pub ethernet: bool,
    pub networks: Vec<WifiNetwork>,
    pub password: Option<String>,
    pub joined: Mutex<Option<String>>,
    pub attempts: Mutex<Vec<(String, Option<String>)>>,
}

impl FakeNetwork {
    pub fn wired() -> FakeNetwork {
        FakeNetwork {
            delay_ms: 0,
            ethernet: true,
            networks: Vec::new(),
            password: None,
            joined: Mutex::new(None),
            attempts: Mutex::new(Vec::new()),
        }
    }

    pub fn wireless(password: &str) -> FakeNetwork {
        let net = |ssid: &str, signal: u8, secured: bool| WifiNetwork {
            ssid: ssid.into(),
            signal,
            secured,
        };
        FakeNetwork {
            delay_ms: 0,
            ethernet: false,
            networks: vec![
                net("Hollow Oak 5G", 82, true),
                net("Hollow Oak", 74, true),
                net("Cafe Guest", 58, false),
                net("PrintBox 2C71", 33, true),
                net("Hollow Oak 5G", 80, true),
            ],
            password: Some(password.into()),
            joined: Mutex::new(None),
            attempts: Mutex::new(Vec::new()),
        }
    }
}

impl Network for FakeNetwork {
    fn has_ethernet(&self) -> bool {
        self.ethernet
    }

    fn scan(&self) -> Result<Vec<WifiNetwork>, String> {
        pause(self.delay_ms);
        Ok(self.networks.clone())
    }

    fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
        pause(self.delay_ms);
        self.attempts
            .lock()
            .unwrap()
            .push((ssid.to_string(), password.map(str::to_string)));
        let known = self
            .networks
            .iter()
            .find(|n| n.ssid == ssid)
            .ok_or_else(|| "Network not found".to_string())?;
        if known.secured && password != self.password.as_deref() {
            return Err("The password was not accepted".into());
        }
        *self.joined.lock().unwrap() = Some(ssid.to_string());
        Ok(())
    }
}

fn pause(ms: u64) {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

pub struct FakeServer {
    pub delay_ms: u64,
    pub servers: Vec<Server>,
    pub quick_connect: bool,
    pub approve_after_polls: Mutex<u32>,
    pub user: String,
    pub password: String,
    pub calls: Mutex<Vec<String>>,
}

impl FakeServer {
    pub fn new(servers: Vec<Server>) -> FakeServer {
        FakeServer {
            delay_ms: 0,
            servers,
            quick_connect: true,
            approve_after_polls: Mutex::new(1),
            user: "ada".into(),
            password: "pw".into(),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn sample() -> Server {
        Server {
            id: "7f3c9a".into(),
            name: "Living room server".into(),
            address: "http://192.168.1.20:8096".into(),
        }
    }

    fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_string());
    }

    fn session(&self) -> Session {
        Session {
            user_id: "uid-1".into(),
            user_name: self.user.clone(),
            token: "token-1".into(),
        }
    }
}

impl ServerApi for FakeServer {
    fn discover(&self) -> Result<Vec<Server>, String> {
        pause(self.delay_ms);
        self.note("discover");
        Ok(self.servers.clone())
    }

    fn probe(&self, address: &str) -> Result<Server, ApiError> {
        pause(self.delay_ms);
        self.note("probe");
        self.servers
            .iter()
            .find(|s| s.address == address)
            .cloned()
            .ok_or_else(|| ApiError::Unreachable("No answer from that address".into()))
    }

    fn quick_connect_start(&self, _address: &str) -> Result<Ticket, ApiError> {
        self.note("qc_start");
        if !self.quick_connect {
            return Err(ApiError::Rejected("rejected".into()));
        }
        Ok(Ticket {
            code: "482913".into(),
            secret: "s3cret".into(),
        })
    }

    fn quick_connect_poll(
        &self,
        _address: &str,
        _secret: &str,
    ) -> Result<QuickConnectState, ApiError> {
        self.note("qc_poll");
        let mut left = self.approve_after_polls.lock().unwrap();
        if *left == 0 {
            Ok(QuickConnectState::Authorized)
        } else {
            *left -= 1;
            Ok(QuickConnectState::Pending)
        }
    }

    fn quick_connect_session(&self, _address: &str, _secret: &str) -> Result<Session, ApiError> {
        self.note("qc_session");
        Ok(self.session())
    }

    fn login(&self, _address: &str, user: &str, password: &str) -> Result<Session, ApiError> {
        self.note("login");
        if user == self.user && password == self.password {
            Ok(self.session())
        } else {
            Err(ApiError::Rejected("rejected".into()))
        }
    }
}
