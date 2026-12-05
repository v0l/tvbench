#[cfg(feature = "jellyfin")]
pub mod discovery;
#[cfg(feature = "dlna")]
pub mod dlna;
#[cfg(any(feature = "jellyfin", feature = "radio", feature = "dlna"))]
mod http;
#[cfg(feature = "jellyfin")]
pub mod jellyfin;
#[cfg(feature = "jellyfin")]
pub mod jellyfin_setup;
#[cfg(feature = "local-folder")]
pub mod local_folder;
#[cfg(any(feature = "local-folder", feature = "radio", feature = "dlna"))]
mod paging;
#[cfg(feature = "radio")]
pub mod radio;
#[cfg(all(feature = "remote", unix))]
pub mod remote;

use tv_core::registry::Registry;

pub fn register_all(r: &mut Registry) {
    #[cfg(feature = "jellyfin")]
    jellyfin_factory::register(r);
    #[cfg(feature = "local-folder")]
    local_folder::register(r);
    #[cfg(feature = "radio")]
    radio::register(r);
    #[cfg(feature = "dlna")]
    dlna::register(r);
    #[cfg(all(feature = "remote", unix))]
    remote_factory::register(r);
}

#[cfg(all(feature = "remote", unix))]
mod remote_factory {
    use std::sync::Arc;

    use tv_core::provider::{Provider, ProviderError};
    use tv_core::registry::{BuildContext, Registry};

    use crate::remote::RemoteProvider;

    pub fn register(r: &mut Registry) {
        r.register_type(
            "remote",
            Arc::new(|c: &BuildContext<'_>| {
                let e = c.entry;
                let program = e
                    .path
                    .clone()
                    .ok_or(ProviderError::Other("remote provider needs a path".into()))?;
                let config = serde_json::json!({
                    "id": e.id,
                    "name": e.name,
                    "url": e.url,
                });
                let p = RemoteProvider::spawn(&e.id, &program, &[], &config)?;
                Ok(Arc::new(p) as Arc<dyn Provider>)
            }),
        );
    }
}

#[cfg(feature = "jellyfin")]
mod jellyfin_factory {
    use std::sync::Arc;

    use tv_core::provider::{Provider, ProviderError};
    use tv_core::registry::{BuildContext, Registry};

    use crate::jellyfin::{Flavor, Jellyfin};

    pub fn register(r: &mut Registry) {
        register_flavor(r, "jellyfin", Flavor::Jellyfin, "Jellyfin");
        #[cfg(feature = "emby")]
        register_flavor(r, "emby", Flavor::Emby, "Emby");
    }

    fn register_flavor(
        r: &mut Registry,
        kind: &'static str,
        flavor: Flavor,
        default_name: &'static str,
    ) {
        r.register_type(
            kind,
            Arc::new(move |c: &BuildContext<'_>| {
                let e = c.entry;
                let url = e
                    .url
                    .clone()
                    .ok_or(ProviderError::Other(format!("{kind} needs a url")))?;
                let name = e.name.clone().unwrap_or_else(|| default_name.into());
                let mut j =
                    Jellyfin::with_flavor(flavor, &e.id, &name, &url, &format!("tvbench-{}", e.id));
                if let Some(reference) = &e.credentials
                    && let Some(secret) = c.credentials.get(reference)
                    && let Some((user_id, token)) = secret.split_once(':')
                {
                    j = j.with_token(token, user_id);
                }
                Ok(Arc::new(j) as Arc<dyn Provider>)
            }),
        );
    }
}
