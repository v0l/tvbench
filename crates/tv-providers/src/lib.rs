macro_rules! named_source {
    ($icon:literal) => {
        fn id(&self) -> &str {
            &self.id
        }

        fn display_name(&self) -> &str {
            &self.name
        }

        fn icon(&self) -> &str {
            $icon
        }
    };
}

#[cfg(feature = "jellyfin")]
pub mod discovery;
pub mod lan_sweep;
#[cfg(feature = "dlna")]
pub mod dlna;
#[cfg(feature = "dlna")]
pub mod dlna_scan;
#[cfg(any(
    feature = "jellyfin",
    feature = "radio",
    feature = "dlna",
    feature = "iptv",
    feature = "tuner"
))]
mod http;
#[cfg(feature = "iptv")]
pub mod iptv;
#[cfg(feature = "jellyfin")]
pub mod jellyfin;
#[cfg(feature = "jellyfin")]
pub mod jellyfin_setup;
#[cfg(any(feature = "jellyfin", feature = "dlna", feature = "tuner"))]
pub mod lan;
#[cfg(feature = "local-folder")]
pub mod local_folder;
#[cfg(feature = "jellyfin")]
pub mod mdns;
#[cfg(feature = "nostr-live")]
pub mod nostr_live;
#[cfg(any(
    feature = "local-folder",
    feature = "radio",
    feature = "dlna",
    feature = "iptv",
    feature = "tuner",
    feature = "nostr-live"
))]
mod paging;
#[cfg(feature = "dlna")]
pub mod probe;
#[cfg(feature = "radio")]
pub mod radio;
#[cfg(all(feature = "remote", unix))]
pub mod remote;
pub mod specs;
#[cfg(feature = "metadata")]
mod metadata_http;
#[cfg(feature = "metadata")]
pub mod metadata_glue;
#[cfg(feature = "metadata")]
pub mod logos;
#[cfg(feature = "metadata")]
pub mod tmdb;
#[cfg(feature = "metadata")]
pub mod tvdb;
#[cfg(feature = "tuner")]
pub mod tuner;
use std::sync::Arc;

use tv_core::registry::{BuildContext, MemoryCredentials, Registry};
use tv_core::sources::{ConfigSpec, Connector};

#[cfg(feature = "jellyfin")]
fn device_id() -> String {
    let id = std::fs::read_to_string("/etc/machine-id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if id.is_empty() {
        "tvbench-box".into()
    } else {
        format!("tvbench-{}", &id[..id.len().min(12)])
    }
}

fn generic(
    r: &mut Registry,
    spec: ConfigSpec,
    scan_label: &'static str,
    finder: Option<specs::Finder>,
) {
    generic_with(r, spec, scan_label, finder, None, None);
}

fn generic_with(
    r: &mut Registry,
    spec: ConfigSpec,
    scan_label: &'static str,
    finder: Option<specs::Finder>,
    sweeper: Option<specs::Sweeper>,
    prober: Option<specs::Prober>,
) {
    let kind = spec.kind;
    let factory = r.factory_of(kind);
    let Some(factory) = factory else { return };
    let build: specs::Build = Arc::new(move |entry| {
        let creds = MemoryCredentials::default();
        factory(&BuildContext {
            entry,
            credentials: &creds,
        })
    });
    r.set_connector(
        kind,
        Arc::new(specs::Generic {
            spec,
            build,
            scan_label,
            finder,
            sweeper,
            prober,
        }) as Arc<dyn Connector>,
    );
}

pub fn register_all(r: &mut Registry) {
    #[cfg(feature = "jellyfin")]
    jellyfin_factory::register(r);
    #[cfg(feature = "local-folder")]
    {
        local_folder::register(r);
        generic(r, specs::local_folder_spec(), "videos", None);
    }
    #[cfg(feature = "radio")]
    {
        radio::register(r);
        generic(r, specs::radio_spec(), "station groups", None);
    }
    #[cfg(feature = "dlna")]
    {
        dlna::register(r);
        generic_with(
            r,
            specs::dlna_spec(),
            "containers",
            Some(Arc::new(specs::find_dlna)),
            Some(Arc::new(specs::sweep_dlna)),
            Some(Arc::new(specs::probe_dlna)),
        );
    }
    #[cfg(feature = "iptv")]
    {
        iptv::register(r);
        generic(r, specs::iptv_spec(), "channels", None);
    }
    #[cfg(feature = "nostr-live")]
    {
        nostr_live::register(r);
        generic(r, specs::nostr_live_spec(), "streams", None);
    }
    #[cfg(feature = "tuner")]
    {
        tuner::provider::register(r);
        let spec = specs::tuner_spec();
        r.set_connector(
            spec.kind,
            Arc::new(tuner::connector::TunerConnector) as Arc<dyn Connector>,
        );
    }
    #[cfg(all(feature = "remote", unix))]
    {
        remote_factory::register(r);
        generic(r, specs::remote_spec(), "sections", None);
    }
}

#[cfg(all(feature = "remote", unix))]
mod remote_factory {
    use std::sync::Arc;

    use tv_core::provider::{Provider, ProviderError};
    use tv_core::registry::{BuildContext, Registry};

    use crate::remote::RemoteProvider;

    pub fn register(r: &mut Registry) {
        r.register_type(
            crate::specs::remote_spec(),
            Arc::new(|c: &BuildContext<'_>| {
                let e = c.entry;
                let program = e
                    .path
                    .clone()
                    .ok_or(ProviderError::Other("remote provider needs a path".into()))?;
                let args: Vec<String> = e
                    .options
                    .get("args")
                    .map(|a| a.split_whitespace().map(str::to_string).collect())
                    .unwrap_or_default();
                let config = serde_json::json!({
                    "id": e.id,
                    "name": e.name,
                    "url": e.url,
                });
                let p = RemoteProvider::spawn(&e.id, &program, &args, &config)?;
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
    use tv_core::sources::Connector;

    use crate::jellyfin::{Flavor, Jellyfin, Options};
    use crate::specs::{self, JellyfinConnector};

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
        let spec = match flavor {
            Flavor::Jellyfin => specs::jellyfin_spec(),
            Flavor::Emby => specs::emby_spec(),
        };
        r.set_connector(
            kind,
            Arc::new(JellyfinConnector {
                flavor,
                spec: spec.clone(),
                device_id: super::device_id(),
            }) as Arc<dyn Connector>,
        );
        r.register_type(
            spec,
            Arc::new(move |c: &BuildContext<'_>| {
                let e = c.entry;
                let url = e
                    .url
                    .clone()
                    .ok_or(ProviderError::Other(format!("{kind} needs a url")))?;
                let name = e.name.clone().unwrap_or_else(|| default_name.into());
                let mut j =
                    Jellyfin::with_flavor(flavor, &e.id, &name, &url, &format!("tvbench-{}", e.id))
                        .with_options(Options::from_map(&e.options));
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
