use std::time::Duration;

use tv_core::provider::ProviderError;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(true)
        .build()
        .into()
}

pub fn map_err(e: ureq::Error) -> ProviderError {
    match e {
        ureq::Error::StatusCode(401) | ureq::Error::StatusCode(403) => ProviderError::Unauthorised,
        ureq::Error::StatusCode(404) => ProviderError::NotFound,
        ureq::Error::StatusCode(429) => ProviderError::RateLimited {
            retry_after_secs: None,
        },
        ureq::Error::StatusCode(c) => ProviderError::Other(format!("server answered {c}")),
        ureq::Error::Timeout(_) => ProviderError::Timeout,
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            ProviderError::Offline
        }
        other => ProviderError::Other(other.to_string()),
    }
}
