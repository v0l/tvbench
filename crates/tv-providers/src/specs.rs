use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tv_core::provider::{Ctx, Provider, ProviderError};
use tv_core::registry::ProviderEntry;
use tv_core::setup::{ApiError, QuickConnectState, ServerApi, Ticket};
#[cfg(feature = "tuner")]
use tv_core::sources::Action;
use tv_core::sources::manage::entry_of;
use tv_core::sources::{
    Account, ConfigSpec, Connector, Field, FieldKind, Found, Library, Report, SignIn, Store, Sweep,
    Values,
};

pub type Build =
    Arc<dyn Fn(&ProviderEntry) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync>;

pub fn error_text(e: &ProviderError) -> String {
    match e {
        ProviderError::Unauthorised => "The server refused the sign in".into(),
        ProviderError::Offline => "Cannot reach it".into(),
        ProviderError::Timeout => "It did not answer in time".into(),
        ProviderError::NameNotFound => "The server name was not found".into(),
        ProviderError::Refused => "The server refused the connection".into(),
        ProviderError::NotFound => "Nothing was found at that address".into(),
        ProviderError::Unsupported => "That source type is not available in this build".into(),
        other => tv_core::redact::hide_urls(&other.to_string()),
    }
}

pub struct Generic {
    pub spec: ConfigSpec,
    pub build: Build,
    pub scan_label: &'static str,
    pub finder: Option<Finder>,
    pub sweeper: Option<Sweeper>,
    pub prober: Option<Prober>,
}

pub type Finder = Arc<dyn Fn() -> Result<Vec<Found>, String> + Send + Sync>;
pub type Sweeper = Arc<dyn Fn() -> Result<Sweep, String> + Send + Sync>;
pub type Prober = Arc<dyn Fn(&str) -> Result<Sweep, String> + Send + Sync>;

#[cfg(feature = "dlna")]
static SSDP_OVERRIDE: std::sync::Mutex<Option<(String, Duration)>> = std::sync::Mutex::new(None);

#[cfg(feature = "dlna")]
pub fn set_ssdp_target(target: Option<(String, Duration)>) {
    *SSDP_OVERRIDE.lock().unwrap() = target;
}

#[cfg(feature = "dlna")]
pub fn sweep_dlna() -> Result<Sweep, String> {
    let (target, wait) = SSDP_OVERRIDE.lock().unwrap().clone().unwrap_or_else(|| {
        (
            std::env::var("TVBENCH_SSDP_TARGET")
                .unwrap_or_else(|_| crate::dlna::SSDP_ADDR.to_string()),
            Duration::from_secs(4),
        )
    });
    Ok(crate::dlna_scan::survey(&target, wait).into_sweep())
}

#[cfg(feature = "dlna")]
pub fn probe_dlna(host: &str) -> Result<Sweep, String> {
    Ok(crate::probe::sweep_for(host, "dlna"))
}

#[cfg(feature = "dlna")]
pub fn find_dlna() -> Result<Vec<Found>, String> {
    sweep_dlna().map(|s| s.found)
}

impl Generic {
    fn open(&self, values: &Values) -> Result<Arc<dyn Provider>, String> {
        let entry = entry_of(&self.spec, values, "test", None)?;
        (self.build)(&entry).map_err(|e| error_text(&e))
    }

    fn survey(&self, values: &Values) -> Result<Report, String> {
        let p = self.open(values)?;
        let mut ctx = Ctx::new(0);
        ctx.timeout = Duration::from_secs(10);
        pollster::block_on(p.health(&ctx)).map_err(|e| error_text(&e))?;
        let mut lines = vec![format!("Reached {}", p.display_name())];
        if let Some(b) = p.browse() {
            match pollster::block_on(b.sections(&ctx)) {
                Ok(s) => {
                    let titles: Vec<String> = s.iter().take(6).map(|x| x.title.clone()).collect();
                    lines.push(format!("{} {} found", s.len(), self.scan_label));
                    if !titles.is_empty() {
                        lines.push(titles.join(", "));
                    }
                }
                Err(e) => lines.push(error_text(&e)),
            }
        }
        Ok(Report {
            lines,
            user: None,
            signed_out: false,
        })
    }
}

impl Connector for Generic {
    fn discover(&self) -> Result<Vec<Found>, String> {
        match &self.finder {
            Some(f) => f(),
            None => Ok(Vec::new()),
        }
    }

    fn sweep(&self) -> Result<Sweep, String> {
        match &self.sweeper {
            Some(s) => s(),
            None => {
                let found = self.discover()?;
                Ok(Sweep {
                    answered: found.len(),
                    found,
                    ..Sweep::default()
                })
            }
        }
    }

    fn probe(&self, host: &str) -> Result<Sweep, String> {
        match &self.prober {
            Some(p) => p(host),
            None => Ok(Sweep::default()),
        }
    }

    fn test(&self, values: &Values, _credential: Option<&str>) -> Result<Report, String> {
        self.survey(values)
    }

    fn folders(&self, path: &str) -> Result<Vec<String>, String> {
        tv_core::sources::connect::list_folders(path)
    }

    fn action(
        &self,
        key: &str,
        values: &Values,
        _credential: Option<&str>,
        _input: &Values,
    ) -> Result<String, String> {
        match key {
            "scan" => {
                let r = self.survey(values)?;
                Ok(r.lines.get(1).cloned().unwrap_or_else(|| "Scanned".into()))
            }
            "add_station" => add_station(values),
            "restart" => Ok(restart_report(values)),
            other => Err(format!("Unknown action {other}")),
        }
    }
}

fn restart_report(values: &Values) -> String {
    let id = values.get("id").map(String::as_str).unwrap_or("");
    #[cfg(all(feature = "remote", unix))]
    let lines = crate::remote::stderr_tail(id, 3);
    #[cfg(not(all(feature = "remote", unix)))]
    let lines: Vec<String> = {
        let _ = id;
        Vec::new()
    };
    if lines.is_empty() {
        "Restarted. The stopped run printed nothing to stderr".into()
    } else {
        format!(
            "Restarted. Last stderr lines of the stopped run:\n{}",
            lines.join("\n")
        )
    }
}

fn add_station(values: &Values) -> Result<String, String> {
    let path = values
        .get("path")
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .ok_or("Set the station list file first")?;
    let name = values.get("station_name").map(|s| s.trim()).unwrap_or("");
    let url = values.get("station_url").map(|s| s.trim()).unwrap_or("");
    if name.is_empty() {
        return Err("Enter a station name".into());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains('|') {
        return Err("Enter the stream address, starting with http or https".into());
    }
    if name.contains('|') {
        return Err("The name cannot contain a bar".into());
    }
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("{name} | {url}\n"));
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(format!("Added {name}"))
}

pub struct JellyfinConnector {
    pub flavor: crate::jellyfin::Flavor,
    pub spec: ConfigSpec,
    pub device_id: String,
}

fn found_server(name: &str, address: &str, route: &str) -> Found {
    let address = address.trim_end_matches('/').to_string();
    let mut values = Values::new();
    values.insert("url".into(), address.clone());
    values.insert("name".into(), name.to_string());
    Found {
        label: name.to_string(),
        detail: format!("{address} via {route}"),
        values,
    }
}

fn classify(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401) | ureq::Error::StatusCode(403) => {
            "The server refused the sign in".into()
        }
        ureq::Error::StatusCode(c) => format!("The server answered {c}"),
        ureq::Error::Timeout(_) => "The server did not answer in time".into(),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            "Cannot reach the server".into()
        }
        other => other.to_string(),
    }
}

impl JellyfinConnector {
    fn base(&self, values: &Values) -> Result<String, String> {
        let raw = values.get("url").map(String::as_str).unwrap_or("");
        let f = self
            .spec
            .get("url")
            .ok_or_else(|| "No address field".to_string())?;
        let mut base = f.normalise(raw)?;
        if base.is_empty() {
            return Err("Server address is needed".into());
        }
        if self.flavor == crate::jellyfin::Flavor::Emby && !base.ends_with("/emby") {
            base.push_str("/emby");
        }
        Ok(base)
    }

    fn header(&self, token: Option<&str>) -> String {
        let mut h = format!(
            "MediaBrowser Client=\"tvbench\", Device=\"tvbench\", DeviceId=\"{}\", Version=\"0.1\"",
            self.device_id
        );
        if let Some(t) = token {
            h.push_str(&format!(", Token=\"{t}\""));
        }
        h
    }

    fn auth_name(&self) -> &'static str {
        match self.flavor {
            crate::jellyfin::Flavor::Jellyfin => "Authorization",
            crate::jellyfin::Flavor::Emby => "X-Emby-Authorization",
        }
    }

    fn get(&self, base: &str, path: &str, credential: Option<&str>) -> Result<Value, String> {
        let token = credential.and_then(|c| c.split_once(':')).map(|(_, t)| t);
        let mut req = crate::http::agent().get(&format!("{base}{path}"));
        req = req.header(self.auth_name(), &self.header(token));
        let mut resp = req.call().map_err(classify)?;
        resp.body_mut()
            .read_json()
            .map_err(|_| "That address did not answer like this kind of server".to_string())
    }

    fn setup_api(
        &self,
        values: &Values,
    ) -> Result<(crate::jellyfin_setup::JellyfinSetup, String), ApiError> {
        let base = self.base(values).map_err(ApiError::Rejected)?;
        let api = match std::env::var("TVBENCH_DISCOVERY_TARGET")
            .ok()
            .and_then(|t| t.parse().ok())
        {
            Some(t) => crate::jellyfin_setup::JellyfinSetup::with_broadcast(&self.device_id, t),
            None => crate::jellyfin_setup::JellyfinSetup::new(&self.device_id),
        };
        Ok((api, base))
    }
}

pub fn sweep_with(
    flavor: crate::jellyfin::Flavor,
    target: std::net::SocketAddr,
    mdns_routes: Option<Vec<crate::lan::Route>>,
) -> Result<Sweep, String> {
    let (message, kind): (&[u8], &str) = match flavor {
        crate::jellyfin::Flavor::Jellyfin => (crate::discovery::DISCOVERY_MESSAGE, "jellyfin"),
        crate::jellyfin::Flavor::Emby => (crate::discovery::EMBY_DISCOVERY_MESSAGE, "emby"),
    };
    let mut sweep = Sweep::default();
    let udp = crate::discovery::discover_with(target, message, crate::discovery::DISCOVERY_WINDOW)
        .map_err(|e| e.to_string())?;
    let mut seen: Vec<String> = Vec::new();
    for s in udp {
        seen.push(s.address.trim_end_matches('/').to_string());
        sweep
            .found
            .push(found_server(&s.name, &s.address, "UDP 7359"));
        sweep.found_by.push("UDP 7359".into());
    }
    if let Some(routes) = mdns_routes {
        let payloads: Vec<Vec<u8>> = crate::mdns::SERVICES
            .iter()
            .map(|s| crate::mdns::question(s))
            .collect();
        for m in crate::mdns::exchange_services(&routes, &payloads, Duration::from_millis(1500)) {
            if m.kind != kind {
                continue;
            }
            let url = format!("http://{}:{}", m.host, m.port);
            if !seen.contains(&url) {
                seen.push(url.clone());
                sweep.found.push(found_server(&m.name, &url, "mDNS"));
                sweep.found_by.push("mDNS".into());
            }
        }
    }
    sweep.answered = sweep.found.len();
    sweep.routes = vec!["UDP 7359".into(), "mDNS".into()];
    Ok(sweep)
}

impl Connector for JellyfinConnector {
    fn discover(&self) -> Result<Vec<Found>, String> {
        self.sweep().map(|s| s.found)
    }

    fn probe(&self, host: &str) -> Result<Sweep, String> {
        let kind = match self.flavor {
            crate::jellyfin::Flavor::Jellyfin => "jellyfin",
            crate::jellyfin::Flavor::Emby => "emby",
        };
        #[cfg(feature = "dlna")]
        {
            Ok(crate::probe::sweep_for(host, kind))
        }
        #[cfg(not(feature = "dlna"))]
        {
            let _ = (host, kind);
            Ok(Sweep::default())
        }
    }

    fn sweep(&self) -> Result<Sweep, String> {
        let target = std::env::var("TVBENCH_DISCOVERY_TARGET")
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or_else(crate::discovery::broadcast_target);
        let routes = if std::env::var("TVBENCH_DISCOVERY_TARGET").is_err() {
            let target = std::net::SocketAddr::from((crate::mdns::GROUP, crate::mdns::PORT));
            Some(crate::lan::routes_on(target, &crate::lan::interfaces()))
        } else {
            None
        };
        sweep_with(self.flavor, target, routes)
    }

    fn test(&self, values: &Values, credential: Option<&str>) -> Result<Report, String> {
        let base = self.base(values)?;
        let info = self.get(&base, "/System/Info/Public", None)?;
        let name = info["ServerName"].as_str().unwrap_or("Server");
        let version = info["Version"].as_str().unwrap_or("unknown");
        let mut lines = vec![format!("Reached {name}, version {version}")];
        let mut user = None;
        let mut signed_out = false;
        match credential.and_then(|c| c.split_once(':')) {
            Some((uid, _)) => match self.get(&base, &format!("/Users/{uid}"), credential) {
                Ok(u) => {
                    let n = u["Name"].as_str().unwrap_or("unknown").to_string();
                    lines.push(format!("Signed in as {n}"));
                    user = Some(n);
                }
                Err(e) => {
                    lines.push(format!("Sign in failed: {e}"));
                    signed_out = true;
                }
            },
            None => {
                lines.push("Not signed in".into());
                signed_out = true;
            }
        }
        if user.is_some()
            && let Ok(libs) = self.libraries(values, credential)
        {
            let names: Vec<String> = libs.iter().map(|l| l.name.clone()).collect();
            lines.push(format!(
                "{}: {}",
                tv_core::count::counted_as(names.len(), "library", "libraries"),
                names.join(", ")
            ));
        }
        Ok(Report {
            lines,
            user,
            signed_out,
        })
    }

    fn sign_in(&self, values: &Values, user: &str, password: &str) -> Result<Account, ApiError> {
        let (api, _) = self.setup_api(values)?;
        let base = self.base(values).map_err(ApiError::Rejected)?;
        let resp = crate::http::agent()
            .post(&format!("{base}/Users/AuthenticateByName"))
            .header(self.auth_name(), &self.header(None))
            .send_json(json!({ "Username": user, "Pw": password }));
        let _ = api;
        let mut resp = resp.map_err(|e| match e {
            ureq::Error::StatusCode(401) | ureq::Error::StatusCode(400) => {
                ApiError::Rejected("Wrong user name or password".into())
            }
            other => ApiError::Unreachable(classify(other)),
        })?;
        let v: Value = resp.body_mut().read_json().map_err(|_| {
            ApiError::Unreachable("That address did not answer like this server".into())
        })?;
        Ok(Account {
            user_name: v["User"]["Name"].as_str().unwrap_or(user).to_string(),
            credential: format!(
                "{}:{}",
                v["User"]["Id"].as_str().unwrap_or(""),
                v["AccessToken"].as_str().unwrap_or("")
            ),
        })
    }

    fn quick_connect_start(&self, values: &Values) -> Result<Ticket, ApiError> {
        let (api, base) = self.setup_api(values)?;
        api.quick_connect_start(&base)
    }

    fn quick_connect_poll(
        &self,
        values: &Values,
        secret: &str,
    ) -> Result<QuickConnectState, ApiError> {
        let (api, base) = self.setup_api(values)?;
        api.quick_connect_poll(&base, secret)
    }

    fn quick_connect_finish(&self, values: &Values, secret: &str) -> Result<Account, ApiError> {
        let (api, base) = self.setup_api(values)?;
        let s = api.quick_connect_session(&base, secret)?;
        Ok(Account {
            user_name: s.user_name,
            credential: format!("{}:{}", s.user_id, s.token),
        })
    }

    fn libraries(&self, values: &Values, credential: Option<&str>) -> Result<Vec<Library>, String> {
        let base = self.base(values)?;
        let (uid, _) = credential
            .and_then(|c| c.split_once(':'))
            .ok_or("Sign in first")?;
        let v = self.get(&base, &format!("/Users/{uid}/Views"), credential)?;
        Ok(v["Items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|i| {
                matches!(
                    i["CollectionType"].as_str(),
                    Some("movies") | Some("tvshows") | Some("music")
                )
            })
            .map(|i| Library {
                id: i["Id"].as_str().unwrap_or("").to_string(),
                name: i["Name"].as_str().unwrap_or("").to_string(),
            })
            .collect())
    }
}

fn media_server_fields(spec: ConfigSpec) -> ConfigSpec {
    spec.field(
        Field::new("url", "Server address", FieldKind::Url, Store::Url)
            .required()
            .port(8096)
            .help("The address of the server, such as 192.168.1.10 or http://nas.local:8096"),
    )
    .field(
        Field::transient("username", "User name", FieldKind::Text)
            .help("The account to sign in with"),
    )
    .field(
        Field::transient("password", "Password", FieldKind::Secret)
            .help("The password of that account. It is used once and never saved"),
    )
    .field(
        Field::new(
            "credential",
            "Saved sign in",
            FieldKind::Secret,
            Store::Credential,
        )
        .internal()
        .help("The sign in token, kept in the credential store and never shown"),
    )
    .field(
        Field::option("user", "Signed in as", FieldKind::Text)
            .internal()
            .help("The name of the signed in user, shown in the source list"),
    )
    .field(
        Field::option("hidden_libraries", "Hidden libraries", FieldKind::Text)
            .internal()
            .help("Libraries left off the Home screen, separated by commas"),
    )
    .field(
        Field::option("quality_cap", "Default quality cap", FieldKind::Choice)
            .choices(&[
                ("auto", "No cap"),
                ("120", "1080p 120 Mbps"),
                ("60", "1080p 60 Mbps"),
                ("20", "1080p 20 Mbps"),
                ("8", "720p 8 Mbps"),
                ("4", "480p 4 Mbps"),
            ])
            .default("auto")
            .help("The quality picked first when a video starts"),
    )
    .field(
        Field::option(
            "audio_language",
            "Preferred audio language",
            FieldKind::Text,
        )
        .help("A language code such as eng or jpn. Empty keeps the server default"),
    )
    .field(
        Field::option(
            "subtitle_language",
            "Preferred subtitle language",
            FieldKind::Text,
        )
        .help("A language code such as eng. Empty keeps the server default"),
    )
    .field(
        Field::option("direct_play", "Direct play", FieldKind::Toggle)
            .default("true")
            .help("Play files as they are when the box can. Off always asks the server to convert"),
    )
    .field(
        Field::option(
            "allow_transcode",
            "Allow transcoded playback",
            FieldKind::Toggle,
        )
        .default("false")
        .help("Offer to play a video the server converts when this box cannot decode it in hardware. Never starts by itself"),
    )
    .with_libraries()
}

pub fn jellyfin_spec() -> ConfigSpec {
    media_server_fields(
        ConfigSpec::new(
            "jellyfin",
            "Jellyfin",
            "Movies, shows and music from a Jellyfin server you own",
            "jellyfin",
        )
        .sign_in(&[SignIn::QuickConnect, SignIn::UserPassword])
        .discoverable(),
    )
}

pub fn emby_spec() -> ConfigSpec {
    media_server_fields(
        ConfigSpec::new(
            "emby",
            "Emby",
            "Movies, shows and music from an Emby server you own",
            "emby",
        )
        .sign_in(&[SignIn::UserPassword])
        .discoverable(),
    )
}

pub fn local_folder_spec() -> ConfigSpec {
    ConfigSpec::new(
        "local_folder",
        "Folder",
        "Videos in a folder on this box or a drive plugged into it",
        "folder",
    )
    .field(
        Field::new("path", "Folder", FieldKind::Folder, Store::Path)
            .required()
            .must_exist()
            .help("The folder that holds your videos. Pick it from the list"),
    )
    .field(
        Field::option("recurse", "Include sub folders", FieldKind::Toggle)
            .default("true")
            .help("Look inside the folders below this one for videos"),
    )
    .field(
        Field::option("sidecar", "Sidecar files", FieldKind::Choice)
            .choices(&[
                ("both", "Json and nfo"),
                ("json", "Json only"),
                ("nfo", "Nfo only"),
                ("none", "Ignore sidecars"),
            ])
            .default("both")
            .help("Which files beside a video carry its title and details"),
    )
    .action(
        "scan",
        "Scan now",
        "Look through the folder and count what is there",
    )
}

pub fn radio_spec() -> ConfigSpec {
    ConfigSpec::new(
        "radio",
        "Radio",
        "Free internet radio from a station list or a radio-browser server",
        "radio",
    )
    .field(
        Field::new("path", "Station list file", FieldKind::Path, Store::Path)
            .help("An m3u file, or lines of name | stream address. Leave empty to use a server"),
    )
    .field(
        Field::new("url", "Radio-browser server", FieldKind::Url, Store::Url)
            .help("The address of a radio-browser server. Used when there is no station list file"),
    )
    .field(
        Field::option("country", "Country filter", FieldKind::Text)
            .help("A two letter country code such as IE, used with a radio-browser server"),
    )
    .field(
        Field::option("language", "Language filter", FieldKind::Text)
            .help("A language name such as english, used with a radio-browser server"),
    )
    .field(
        Field::transient("station_name", "New station name", FieldKind::Text)
            .help("The name of a station to add to the list file"),
    )
    .field(
        Field::transient("station_url", "New station stream address", FieldKind::Url)
            .help("The stream address of the station, starting with http or https"),
    )
    .action(
        "add_station",
        "Add the station to the list",
        "Append the station above to the station list file",
    )
    .require_any(&["path", "url"])
}

pub fn dlna_spec() -> ConfigSpec {
    ConfigSpec::new(
        "dlna",
        "DLNA server",
        "Media from a DLNA or UPnP server such as a NAS or a router",
        "dlna",
    )
    .discoverable()
    .field(
        Field::new(
            "url",
            "Device description address",
            FieldKind::Url,
            Store::Url,
        )
        .help("The address of the device description. Leave empty to find the device each time"),
    )
    .field(
        Field::option("container", "Start container", FieldKind::Text)
            .default("0")
            .help("The id of the container to start at. 0 is the top of the server"),
    )
}

pub const NOSTR_DEFAULT_RELAYS: &str =
    "wss://relay.primal.net wss://relay.snort.social wss://nos.lol wss://relay.zap.stream";

pub fn nostr_live_spec() -> ConfigSpec {
    ConfigSpec::new(
        "nostr_live",
        "Nostr live streams",
        "Streams that are live now, announced on Nostr relays. No account needed",
        "live",
    )
    .field(
        Field::option("relays", "Relays", FieldKind::Text)
            .default(NOSTR_DEFAULT_RELAYS)
            .required()
            .help("Relay addresses starting with wss://, with a space between them"),
    )
    .field(
        Field::option(
            "show_sensitive",
            "Show sensitive streams",
            FieldKind::Toggle,
        )
        .default("false")
        .help("Also list streams their host marked with a content warning"),
    )
}

pub fn iptv_spec() -> ConfigSpec {
    ConfigSpec::new(
        "iptv",
        "IPTV playlist",
        "Live channels from an M3U playlist address or file, with an optional XMLTV guide",
        "live",
    )
    .url_secrets()
    .field(
        Field::new("url", "Playlist", FieldKind::Url, Store::Url)
            .required()
            .help("The address or full path of an M3U playlist"),
    )
    .field(
        Field::new("path", "Guide", FieldKind::Path, Store::Path)
            .help("The address or full path of an XMLTV guide. Leave empty for no guide"),
    )
}

#[cfg(feature = "tuner")]
pub const TUNER_PLANS: &[(&str, &str)] = &[
    ("astra-19.2e", "Astra 19.2E"),
    ("astra-28.2e", "Astra 28.2E"),
    ("hotbird-13e", "Hotbird 13E"),
    ("uhf-8mhz-dvbt", "Terrestrial UHF 8 MHz, DVB-T"),
    ("uhf-8mhz-dvbt2", "Terrestrial UHF 8 MHz, DVB-T2"),
    ("cable-eu-64qam", "Cable Europe, 64 QAM"),
    ("cable-eu-256qam", "Cable Europe, 256 QAM"),
];

#[cfg(feature = "tuner")]
const SATELLITE_PLANS: &[&str] = &["astra-19.2e", "astra-28.2e", "hotbird-13e"];

#[cfg(feature = "tuner")]
pub fn tuner_spec() -> ConfigSpec {
    ConfigSpec::new(
        "tuner",
        "Tuner (SAT>IP, HDHomeRun, DVB)",
        "Watch live TV from a SAT>IP server, an HDHomeRun or a DVB card, with a channel scan and the guide from the air",
        "live",
    )
    .discoverable()
    .field(
        Field::option("backend", "Tuner type", FieldKind::Choice)
            .choices(&[
                ("satip", "SAT>IP server"),
                ("hdhomerun", "HDHomeRun"),
                ("dvb", "DVB card in this box"),
            ])
            .default("satip")
            .help("What kind of tuner this is"),
    )
    .field(
        Field::new("url", "Tuner address", FieldKind::Text, Store::Url)
            .when("backend", &["satip", "hdhomerun"])
            .help("The address of the SAT>IP server or HDHomeRun"),
    )
    .field(
        Field::option("plan", "Network to scan", FieldKind::Choice)
            .choices(TUNER_PLANS)
            .when("backend", &["satip", "dvb"])
            .help("The satellite, or the cable or terrestrial frequency plan, to scan for channels"),
    )
    .field(
        Field::option("lnb", "LNB type", FieldKind::Choice)
            .choices(&[
                ("universal", "Universal, 9750 and 10600 MHz"),
                ("single", "Single band, 9750 MHz"),
            ])
            .default("universal")
            .when("backend", &["satip", "dvb"])
            .when("plan", SATELLITE_PLANS)
            .help("The LNB on the dish. A single band LNB only covers the low band, so the scan skips the high band"),
    )
    .field(
        Field::option("source", "DiSEqC input", FieldKind::Number)
            .range(1, 4)
            .default("1")
            .when("backend", &["satip"])
            .when("plan", SATELLITE_PLANS)
            .help("The satellite input of the SAT>IP server, 1 to 4, sent as src in the tuning request"),
    )
    .field(
        Field::option("adapter", "DVB adapter", FieldKind::Number)
            .range(0, 15)
            .default("0")
            .when("backend", &["dvb"])
            .help("The number of the DVB adapter in this box"),
    )
    .field(
        Field::new("path", "Guide override", FieldKind::Path, Store::Path)
            .help("An XMLTV guide address or file that replaces the guide from the air. Leave empty to use the air"),
    )
    .with_action(
        Action::new(
            "scan",
            "Scan for channels",
            "Save the tuner and open the scan, with progress, stop and carry on later",
        )
        .when("backend", &["satip", "dvb"])
        .needs(&["url", "plan"])
        .opens_scan(),
    )
    .with_action(
        Action::new(
            "device_rescan",
            "Rescan on the device",
            "Ask the HDHomeRun to scan its own channels",
        )
        .when("backend", &["hdhomerun"])
        .needs(&["url"]),
    )
}

pub fn remote_spec() -> ConfigSpec {
    ConfigSpec::new(
        "remote",
        "Provider program",
        "A separate program that speaks the tvbench provider protocol",
        "plugin",
    )
    .field(
        Field::new("path", "Program", FieldKind::Path, Store::Path)
            .required()
            .must_exist()
            .executable()
            .help("The full path of the program to run"),
    )
    .field(
        Field::option("args", "Arguments", FieldKind::Text)
            .help("Arguments passed to the program, separated by spaces"),
    )
    .action(
        "restart",
        "Restart the program",
        "Stop it, start it again and show the last stderr lines",
    )
}
