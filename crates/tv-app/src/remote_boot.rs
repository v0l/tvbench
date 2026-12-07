use tv_remote::Remote;

use crate::app::{App, RemoteLink};

pub fn bind_address(remote: Option<&str>, bind: Option<&str>) -> Option<String> {
    if remote == Some("0") {
        return None;
    }
    Some(
        bind.map(String::from)
            .unwrap_or_else(|| format!("0.0.0.0:{}", tv_remote::protocol::PORT)),
    )
}

pub fn start(bind: Option<String>, store: Option<std::path::PathBuf>) -> Option<RemoteLink> {
    let bind = bind?;
    match Remote::start(&bind, store) {
        Ok(r) => Some(RemoteLink {
            url: r.url(),
            service: r.service,
        }),
        Err(e) => {
            log::warn!("phone remote not started: {e}");
            None
        }
    }
}

pub fn attach_from_env(app: &mut App) {
    let bind = bind_address(
        std::env::var("TVBENCH_REMOTE").ok().as_deref(),
        std::env::var("TVBENCH_REMOTE_BIND").ok().as_deref(),
    );
    let store = crate::config::config_dir().join("remote.json");
    if let Some(link) = start(bind, Some(store)) {
        app.attach_remote(link);
    }
}
