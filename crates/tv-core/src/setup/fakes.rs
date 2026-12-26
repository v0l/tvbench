use std::sync::{Arc, Mutex};

use super::{ApiError, Network, QuickConnectState, Ticket, WifiNetwork};
use crate::sources::{
    Account, ConfigSpec, Connector, Field, FieldKind, Found, Report, SignIn, Store, Sweep, Values,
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

pub const FAKE_TOKEN: &str = "good-token";

pub fn fake_found(name: &str, url: &str) -> Found {
    let mut values = Values::new();
    values.insert("url".into(), url.into());
    values.insert("name".into(), name.into());
    Found {
        label: name.into(),
        detail: url.into(),
        values,
    }
}

pub fn jelly_spec() -> ConfigSpec {
    ConfigSpec::new(
        "fakejelly",
        "Fake Jellyfin",
        "A server with Quick Connect",
        "jellyfin",
    )
    .sign_in(&[SignIn::QuickConnect, SignIn::UserPassword])
    .discoverable()
    .field(
        Field::new("url", "Server address", FieldKind::Url, Store::Url)
            .required()
            .port(8096)
            .help("Where the server listens"),
    )
    .field(Field::transient("username", "User name", FieldKind::Text).help("Account name"))
    .field(Field::transient("password", "Password", FieldKind::Secret).help("Account password"))
    .field(
        Field::new(
            "credential",
            "Saved sign in",
            FieldKind::Secret,
            Store::Credential,
        )
        .internal()
        .help("Kept in the credential store"),
    )
}

pub fn token_spec() -> ConfigSpec {
    ConfigSpec::new(
        "faketoken",
        "Fake token server",
        "A server that wants an API key",
        "generic",
    )
    .sign_in(&[SignIn::Token])
    .field(
        Field::new("url", "Server address", FieldKind::Url, Store::Url)
            .required()
            .port(9000)
            .help("Where the server listens"),
    )
    .field(
        Field::new(
            "credential",
            "API key",
            FieldKind::Secret,
            Store::Credential,
        )
        .required()
        .help("Made in the server settings"),
    )
}

pub fn plain_spec() -> ConfigSpec {
    ConfigSpec::new("fakeplain", "Fake folder", "A folder of files", "folder").field(
        Field::new("path", "Folder", FieldKind::Path, Store::Path)
            .required()
            .help("Where the files are"),
    )
}

pub fn fake_specs() -> Vec<ConfigSpec> {
    vec![jelly_spec(), token_spec(), plain_spec()]
}

#[derive(Default)]
pub struct FakeBackend {
    pub delay_ms: u64,
    pub found: Vec<Found>,
    pub rejected: Vec<String>,
    pub quick_connect: bool,
    pub approve_after_polls: Mutex<u32>,
    pub user: String,
    pub password: String,
    pub calls: Mutex<Vec<String>>,
}

impl FakeBackend {
    pub fn new() -> FakeBackend {
        FakeBackend {
            quick_connect: true,
            approve_after_polls: Mutex::new(1),
            user: "ada".into(),
            password: "pw".into(),
            ..FakeBackend::default()
        }
    }

    pub fn with_found(mut self, found: Vec<Found>) -> FakeBackend {
        self.found = found;
        self
    }

    pub fn with_rejected(mut self, rejected: Vec<String>) -> FakeBackend {
        self.rejected = rejected;
        self
    }

    fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_string());
    }

    fn account(&self) -> Account {
        Account {
            user_name: self.user.clone(),
            credential: "uid-1:token-1".into(),
        }
    }
}

impl Connector for FakeBackend {
    fn discover(&self) -> Result<Vec<Found>, String> {
        pause(self.delay_ms);
        self.note("discover");
        Ok(self.found.clone())
    }

    fn sweep(&self) -> Result<Sweep, String> {
        let found = self.discover()?;
        Ok(Sweep {
            answered: found.len() + self.rejected.len(),
            found,
            rejected: self.rejected.clone(),
            ..Sweep::default()
        })
    }

    fn test(&self, values: &Values, credential: Option<&str>) -> Result<Report, String> {
        pause(self.delay_ms);
        self.note("test");
        if values.get("url").map(String::as_str) == Some("http://down:9000") {
            return Err("Cannot reach the server".into());
        }
        if values.get("url").is_some_and(|u| u.ends_with(":9000")) && credential != Some(FAKE_TOKEN)
        {
            return Err("The server did not accept that key".into());
        }
        Ok(Report {
            lines: vec!["Reached the fake server".into()],
            user: credential.map(|_| self.user.clone()),
            signed_out: credential.is_none(),
        })
    }

    fn sign_in(&self, _values: &Values, user: &str, password: &str) -> Result<Account, ApiError> {
        self.note("login");
        if user == self.user && password == self.password {
            Ok(self.account())
        } else {
            Err(ApiError::Rejected("rejected".into()))
        }
    }

    fn quick_connect_start(&self, _values: &Values) -> Result<Ticket, ApiError> {
        self.note("qc_start");
        if !self.quick_connect {
            return Err(ApiError::Rejected("Quick Connect is switched off".into()));
        }
        Ok(Ticket {
            code: "482913".into(),
            secret: "s3cret".into(),
        })
    }

    fn quick_connect_poll(
        &self,
        _values: &Values,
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

    fn quick_connect_finish(&self, _values: &Values, _secret: &str) -> Result<Account, ApiError> {
        self.note("qc_finish");
        Ok(self.account())
    }
}

pub fn fake_connectors(
    jelly: Arc<FakeBackend>,
    token: Arc<FakeBackend>,
    plain: Arc<FakeBackend>,
) -> Vec<(&'static str, Arc<dyn Connector>)> {
    vec![
        ("fakejelly", jelly as Arc<dyn Connector>),
        ("faketoken", token as Arc<dyn Connector>),
        ("fakeplain", plain as Arc<dyn Connector>),
    ]
}
