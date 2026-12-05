use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tv_core::setup::{
    ApiError, QuickConnectState, Server, ServerApi, Session, Ticket, normalize_address,
};

use crate::discovery;

pub struct JellyfinSetup {
    device_id: String,
    agent: ureq::Agent,
    broadcast: std::net::SocketAddr,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PublicInfo {
    id: String,
    server_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Initiated {
    secret: String,
    code: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Connected {
    authenticated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Auth {
    access_token: String,
    user: AuthUser,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthUser {
    id: String,
    name: String,
}

fn classify(e: ureq::Error) -> ApiError {
    match e {
        ureq::Error::StatusCode(c) => ApiError::Rejected(format!("The server answered {c}")),
        ureq::Error::Timeout(_) => {
            ApiError::Unreachable("The server did not answer in time".into())
        }
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            ApiError::Unreachable("Cannot reach the server".into())
        }
        other => ApiError::Unreachable(other.to_string()),
    }
}

fn parse<T: for<'de> Deserialize<'de>>(
    mut resp: ureq::http::Response<ureq::Body>,
) -> Result<T, ApiError> {
    resp.body_mut()
        .read_json()
        .map_err(|_| ApiError::Unreachable("That address did not answer like Jellyfin".into()))
}

impl JellyfinSetup {
    pub fn new(device_id: &str) -> JellyfinSetup {
        JellyfinSetup::with_broadcast(device_id, discovery::broadcast_target())
    }

    pub fn with_broadcast(device_id: &str, broadcast: std::net::SocketAddr) -> JellyfinSetup {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(true)
            .build()
            .into();
        JellyfinSetup {
            device_id: device_id.to_string(),
            agent,
            broadcast,
        }
    }

    fn header(&self) -> String {
        format!(
            "MediaBrowser Client=\"tvbench\", Device=\"tvbench\", DeviceId=\"{}\", Version=\"0.1\"",
            self.device_id
        )
    }

    fn base(address: &str) -> Result<String, ApiError> {
        normalize_address(address).ok_or_else(|| ApiError::Rejected("Not an address".into()))
    }

    fn session(auth: Auth) -> Session {
        Session {
            user_id: auth.user.id,
            user_name: auth.user.name,
            token: auth.access_token,
        }
    }
}

impl ServerApi for JellyfinSetup {
    fn discover(&self) -> Result<Vec<Server>, String> {
        discovery::discover(self.broadcast, discovery::DISCOVERY_WINDOW).map_err(|e| e.to_string())
    }

    fn probe(&self, address: &str) -> Result<Server, ApiError> {
        let base = Self::base(address)?;
        let resp = self
            .agent
            .get(&format!("{base}/System/Info/Public"))
            .call()
            .map_err(classify)?;
        let info: PublicInfo = parse(resp)?;
        Ok(Server {
            id: info.id,
            name: info.server_name,
            address: base,
        })
    }

    fn quick_connect_start(&self, address: &str) -> Result<Ticket, ApiError> {
        let base = Self::base(address)?;
        let resp = self
            .agent
            .post(&format!("{base}/QuickConnect/Initiate"))
            .header("Authorization", &self.header())
            .send_empty()
            .map_err(classify)?;
        let r: Initiated = parse(resp)?;
        Ok(Ticket {
            code: r.code,
            secret: r.secret,
        })
    }

    fn quick_connect_poll(
        &self,
        address: &str,
        secret: &str,
    ) -> Result<QuickConnectState, ApiError> {
        let base = Self::base(address)?;
        let result = self
            .agent
            .get(&format!("{base}/QuickConnect/Connect"))
            .query("secret", secret)
            .header("Authorization", &self.header())
            .call();
        match result {
            Ok(resp) => {
                let r: Connected = parse(resp)?;
                Ok(if r.authenticated {
                    QuickConnectState::Authorized
                } else {
                    QuickConnectState::Pending
                })
            }
            Err(ureq::Error::StatusCode(404)) => Ok(QuickConnectState::Expired),
            Err(e) => Err(classify(e)),
        }
    }

    fn quick_connect_session(&self, address: &str, secret: &str) -> Result<Session, ApiError> {
        let base = Self::base(address)?;
        let resp = self
            .agent
            .post(&format!("{base}/Users/AuthenticateWithQuickConnect"))
            .header("Authorization", &self.header())
            .send_json(json!({ "Secret": secret }))
            .map_err(classify)?;
        Ok(Self::session(parse(resp)?))
    }

    fn login(&self, address: &str, user: &str, password: &str) -> Result<Session, ApiError> {
        let base = Self::base(address)?;
        let resp = self
            .agent
            .post(&format!("{base}/Users/AuthenticateByName"))
            .header("Authorization", &self.header())
            .send_json(json!({ "Username": user, "Pw": password }))
            .map_err(classify)?;
        Ok(Self::session(parse(resp)?))
    }
}
