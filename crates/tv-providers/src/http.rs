use std::time::Duration;

use tv_core::provider::ProviderError;

pub fn agent() -> ureq::Agent {
    agent_with_deadline(Duration::from_secs(15))
}

pub fn agent_with_deadline(deadline: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(deadline))
        .timeout_connect(Some(Duration::from_secs(5)))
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
        ureq::Error::HostNotFound => ProviderError::NameNotFound,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            ProviderError::Refused
        }
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed => ProviderError::Offline,
        other => ProviderError::Other(tv_core::redact::hide_urls(&other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_uri_error_never_carries_the_credentials() {
        let e = map_err(ureq::Error::BadUri(
            "bad http://bob:pw1@h.example/x?password=pw1 here".into(),
        ));
        assert_eq!(e.to_string(), "bad uri: bad http://h.example here");
    }
}
