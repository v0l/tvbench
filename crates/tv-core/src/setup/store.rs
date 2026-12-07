use std::fs;
use std::path::Path;

use crate::registry::{Config, CredentialStore, ProviderEntry};

use super::{Server, Session};

pub const PROVIDER_ID: &str = "jellyfin";

pub fn is_configured(dir: &Path) -> bool {
    let text = fs::read_to_string(dir.join("providers.toml")).unwrap_or_default();
    Config::parse(&text)
        .map(|c| !c.providers.is_empty())
        .unwrap_or(false)
}

pub fn remember(
    dir: &Path,
    server: &Server,
    session: &Session,
    credentials: &dyn CredentialStore,
) -> Result<(), String> {
    let path = dir.join("providers.toml");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut config = Config::parse(&text).unwrap_or_default();
    config.providers.retain(|p| p.id != PROVIDER_ID);
    config.providers.insert(
        0,
        ProviderEntry {
            id: PROVIDER_ID.into(),
            kind: "jellyfin".into(),
            enabled: true,
            name: Some(server.name.clone()),
            url: Some(server.address.clone()),
            path: None,
            credentials: Some(PROVIDER_ID.into()),
            options: Default::default(),
        },
    );
    credentials.set(
        PROVIDER_ID,
        &format!("{}:{}", session.user_id, session.token),
    )?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, config.to_toml()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::MemoryCredentials;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tvb-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn sample() -> (Server, Session) {
        (
            Server {
                id: "abc".into(),
                name: "Den".into(),
                address: "http://10.0.0.5:8096".into(),
            },
            Session {
                user_id: "u1".into(),
                user_name: "ada".into(),
                token: "tok-123".into(),
            },
        )
    }

    #[test]
    fn the_server_is_remembered_and_the_token_stays_out_of_the_toml() {
        let dir = temp("round");
        let creds = MemoryCredentials::default();
        let (server, session) = sample();
        assert!(!is_configured(&dir));
        remember(&dir, &server, &session, &creds).unwrap();
        assert!(is_configured(&dir));
        let text = fs::read_to_string(dir.join("providers.toml")).unwrap();
        assert!(!text.contains("tok-123"));
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.providers.len(), 1);
        let p = &config.providers[0];
        assert_eq!(p.kind, "jellyfin");
        assert_eq!(p.url.as_deref(), Some("http://10.0.0.5:8096"));
        assert_eq!(p.name.as_deref(), Some("Den"));
        let reference = p.credentials.clone().unwrap();
        assert_eq!(creds.get(&reference).as_deref(), Some("u1:tok-123"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn remembering_again_replaces_the_entry_and_keeps_other_sources() {
        let dir = temp("again");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("providers.toml"),
            "[[provider]]\nid='local'\ntype='local-folder'\npath='/media'\n",
        )
        .unwrap();
        let creds = MemoryCredentials::default();
        let (server, session) = sample();
        remember(&dir, &server, &session, &creds).unwrap();
        let mut newer = session.clone();
        newer.token = "tok-456".into();
        remember(&dir, &server, &newer, &creds).unwrap();
        let text = fs::read_to_string(dir.join("providers.toml")).unwrap();
        let config = Config::parse(&text).unwrap();
        assert_eq!(config.providers.len(), 2);
        assert_eq!(config.providers[0].id, "jellyfin");
        assert_eq!(config.providers[1].id, "local");
        assert_eq!(creds.get("jellyfin").as_deref(), Some("u1:tok-456"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_empty_or_broken_config_counts_as_not_configured() {
        let dir = temp("empty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("providers.toml"), "not toml [[[").unwrap();
        assert!(!is_configured(&dir));
        fs::write(dir.join("providers.toml"), "").unwrap();
        assert!(!is_configured(&dir));
        let _ = fs::remove_dir_all(dir);
    }
}
