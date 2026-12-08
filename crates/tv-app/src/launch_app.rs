use std::path::Path;
use std::process::{Command, Stdio};

use tv_core::apps::{AppEntry, AppKind};

pub const BROWSER_ENV: &str = "TVBENCH_BROWSER";
pub const DEFAULT_BROWSER: &str = "cog";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub data_home: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Browser(LaunchPlan),
    Settings,
    Blocked(String),
}

pub fn plan(app: &AppEntry, browser: &str, profile_dir: &Path) -> Launch {
    if !app.launchable() {
        return Launch::Blocked(format!("{} does not work here. {}", app.name, app.note));
    }
    match &app.kind {
        AppKind::Source { .. } => Launch::Settings,
        AppKind::Web { url } => Launch::Browser(LaunchPlan {
            program: browser.to_string(),
            args: vec![url.clone()],
            data_home: profile_dir.join(&app.id).to_string_lossy().into_owned(),
        }),
    }
}

pub fn browser_program() -> String {
    std::env::var(BROWSER_ENV)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_BROWSER.to_string())
}

pub fn load_catalogue() -> tv_core::apps::Catalogue {
    let base = tv_core::apps::Catalogue::builtin();
    let path = crate::config::config_dir().join("apps.toml");
    match std::fs::read_to_string(path) {
        Ok(text) => match tv_core::apps::Catalogue::parse(&text) {
            Ok(extra) => base.with_overrides(extra),
            Err(e) => {
                log::warn!("apps.toml ignored: {e}");
                base
            }
        },
        Err(_) => base,
    }
}

pub fn profile_dir() -> std::path::PathBuf {
    std::env::var("TVBENCH_BROWSER_PROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| crate::config::config_dir().join("browser"))
}

pub trait AppLauncher: Send {
    fn spawn(&mut self, plan: &LaunchPlan) -> Result<(), String>;
}

pub struct SystemLauncher;

impl AppLauncher for SystemLauncher {
    fn spawn(&mut self, plan: &LaunchPlan) -> Result<(), String> {
        std::fs::create_dir_all(&plan.data_home).map_err(|e| e.to_string())?;
        Command::new(&plan.program)
            .args(&plan.args)
            .env("XDG_DATA_HOME", &plan.data_home)
            .env("XDG_CACHE_HOME", &plan.data_home)
            .env("XDG_CONFIG_HOME", &plan.data_home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("{}: {e}", plan.program))
    }
}

#[derive(Default)]
pub struct FakeLauncher {
    pub log: std::sync::Arc<std::sync::Mutex<Vec<LaunchPlan>>>,
    pub fail: bool,
}

impl AppLauncher for FakeLauncher {
    fn spawn(&mut self, plan: &LaunchPlan) -> Result<(), String> {
        if self.fail {
            return Err("browser missing".into());
        }
        self.log.lock().unwrap().push(plan.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::apps::Catalogue;

    #[cfg(unix)]
    #[test]
    fn web_app_gets_its_own_profile_and_url() {
        let c = Catalogue::builtin();
        let l = plan(
            c.get("peertube").unwrap(),
            "cog",
            Path::new("/data/browser"),
        );
        let Launch::Browser(p) = l else {
            panic!("{l:?}")
        };
        assert_eq!(p.program, "cog");
        assert_eq!(
            p.args,
            vec!["https://joinpeertube.org/instances".to_string()]
        );
        assert_eq!(p.data_home, "/data/browser/peertube");
    }

    #[test]
    fn widevine_app_never_launches() {
        let c = Catalogue::builtin();
        let l = plan(c.get("netflix").unwrap(), "cog", Path::new("/x"));
        let Launch::Blocked(why) = l else {
            panic!("{l:?}")
        };
        assert!(why.contains("Widevine"), "{why}");
    }

    #[test]
    fn source_app_opens_settings() {
        let c = Catalogue::builtin();
        assert_eq!(
            plan(c.get("jellyfin").unwrap(), "cog", Path::new("/x")),
            Launch::Settings
        );
    }
}
