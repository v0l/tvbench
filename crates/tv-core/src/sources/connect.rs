use super::spec::Values;
use crate::setup::{ApiError, QuickConnectState, Ticket};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub label: String,
    pub detail: String,
    pub values: Values,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sweep {
    pub found: Vec<Found>,
    pub answered: usize,
    pub rejected: Vec<String>,
    pub routes: Vec<String>,
    pub found_by: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub user_name: String,
    pub credential: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("user_name", &self.user_name)
            .field("credential", &"redacted")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<String>,
    pub user: Option<String>,
    pub signed_out: bool,
}

pub trait Connector: Send + Sync {
    fn discover(&self) -> Result<Vec<Found>, String> {
        Ok(Vec::new())
    }

    fn sweep(&self) -> Result<Sweep, String> {
        let found = self.discover()?;
        Ok(Sweep {
            answered: found.len(),
            found,
            ..Sweep::default()
        })
    }

    fn probe(&self, _host: &str) -> Result<Sweep, String> {
        Ok(Sweep::default())
    }

    fn test(&self, values: &Values, credential: Option<&str>) -> Result<Report, String>;

    fn sign_in(&self, _values: &Values, _user: &str, _password: &str) -> Result<Account, ApiError> {
        Err(ApiError::Rejected("This source has no sign in".into()))
    }

    fn quick_connect_start(&self, _values: &Values) -> Result<Ticket, ApiError> {
        Err(ApiError::Rejected("Quick Connect is not available".into()))
    }

    fn quick_connect_poll(
        &self,
        _values: &Values,
        _secret: &str,
    ) -> Result<QuickConnectState, ApiError> {
        Err(ApiError::Rejected("Quick Connect is not available".into()))
    }

    fn quick_connect_finish(&self, _values: &Values, _secret: &str) -> Result<Account, ApiError> {
        Err(ApiError::Rejected("Quick Connect is not available".into()))
    }

    fn libraries(
        &self,
        _values: &Values,
        _credential: Option<&str>,
    ) -> Result<Vec<Library>, String> {
        Ok(Vec::new())
    }

    fn folders(&self, _path: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn action(
        &self,
        key: &str,
        _values: &Values,
        _credential: Option<&str>,
        _input: &Values,
    ) -> Result<String, String> {
        Err(format!("Unknown action {key}"))
    }
}

pub fn list_folders(path: &str) -> Result<Vec<String>, String> {
    let rd = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    let mut out: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    out.sort();
    Ok(out)
}
