use std::sync::Mutex;
use std::time::{Duration, Instant};

use tv_core::metadata::{MetadataError, MetadataResult, TokenBucket};

pub const USER_AGENT: &str = concat!("tvbench/", env!("CARGO_PKG_VERSION"));
const LONGEST_WAIT: f64 = 5.0;

pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub struct Reply {
    pub body: String,
}

pub struct Http {
    agent: ureq::Agent,
    bucket: Mutex<TokenBucket>,
    start: Instant,
    secret: Mutex<String>,
}

fn map_transport(e: ureq::Error, secret: &str) -> MetadataError {
    match e {
        ureq::Error::Timeout(_) => MetadataError::Timeout,
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            MetadataError::Offline
        }
        other => MetadataError::Other(scrub(
            &tv_core::redact::hide_urls(&other.to_string()),
            secret,
        )),
    }
}

pub fn scrub(text: &str, secret: &str) -> String {
    let mut out = text.to_string();
    if !secret.is_empty() {
        out = out.replace(secret, "***");
        out = out.replace(&encode(secret), "***");
    }
    out
}

impl Http {
    pub fn new(deadline: Duration, burst: u32, per_sec: f64) -> Http {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(deadline))
            .timeout_connect(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .into();
        Http {
            agent,
            bucket: Mutex::new(TokenBucket::new(burst, per_sec)),
            start: Instant::now(),
            secret: Mutex::new(String::new()),
        }
    }

    pub fn hide(&self, secret: &str) {
        *self.secret.lock().unwrap_or_else(|e| e.into_inner()) = secret.to_string();
    }

    fn secret(&self) -> String {
        self.secret.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn pace(&self) -> MetadataResult<()> {
        let wait = {
            let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
            b.wait_needed(self.now())
        };
        if wait <= 0.0 {
            return Ok(());
        }
        if wait > LONGEST_WAIT {
            return Err(MetadataError::RateLimited {
                retry_after_secs: Some(wait.ceil() as u32),
            });
        }
        std::thread::sleep(Duration::from_secs_f64(wait));
        Ok(())
    }

    fn judge(&self, status: u16, retry_after: Option<u32>, body: String) -> MetadataResult<Reply> {
        match status {
            200..=299 => Ok(Reply { body }),
            401 | 403 => Err(MetadataError::Unauthorised),
            404 => Err(MetadataError::NotFound),
            429 => {
                let secs = retry_after.unwrap_or(10);
                self.bucket
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .penalise(self.now(), secs as f64);
                Err(MetadataError::RateLimited {
                    retry_after_secs: retry_after,
                })
            }
            500..=599 => Err(MetadataError::ServerError(status)),
            c => Err(MetadataError::Other(scrub(
                &format!("service answered {c}"),
                &self.secret(),
            ))),
        }
    }

    pub fn get(&self, url: &str, bearer: Option<&str>) -> MetadataResult<Reply> {
        self.pace()?;
        let mut req = self.agent.get(url);
        if let Some(t) = bearer {
            req = req.header("Authorization", &format!("Bearer {t}"));
        }
        req = req.header("Accept", "application/json");
        let sent = Instant::now();
        let resp = req
            .call()
            .inspect_err(|e| log::warn!("metadata GET {} failed: {}", tv_core::redact::host_only(url), scrub(&tv_core::redact::redact(&e.to_string()), &self.secret())))
            .map_err(|e| map_transport(e, &self.secret()))?;
        let status = resp.status().as_u16();
        log::debug!("metadata GET {} {status} in {} ms", tv_core::redact::host_only(url), sent.elapsed().as_millis());
        let retry = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let body = resp
            .into_body()
            .read_to_string()
            .map_err(|e| map_transport(e, &self.secret()))?;
        self.judge(status, retry, body)
    }

    pub fn get_bytes(&self, url: &str) -> MetadataResult<Vec<u8>> {
        self.pace()?;
        let sent = Instant::now();
        let resp = self.agent.get(url).call().map_err(|e| map_transport(e, &self.secret()))?;
        let status = resp.status().as_u16();
        log::debug!("image GET {} {status} in {} ms", tv_core::redact::host_only(url), sent.elapsed().as_millis());
        let retry = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        if !(200..300).contains(&status) {
            self.judge(status, retry, String::new())?;
        }
        resp.into_body()
            .with_config()
            .limit(20 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| map_transport(e, &self.secret()))
    }

    pub fn post_json(&self, url: &str, body: &str) -> MetadataResult<Reply> {
        self.pace()?;
        let resp = self
            .agent
            .post(url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(body)
            .map_err(|e| map_transport(e, &self.secret()))?;
        let status = resp.status().as_u16();
        let retry = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let text = resp.into_body().read_to_string().map_err(|e| map_transport(e, &self.secret()))?;
        self.judge(status, retry, text)
    }
}

pub fn json(body: &str) -> MetadataResult<serde_json::Value> {
    serde_json::from_str(body).map_err(|_| MetadataError::Malformed)
}

pub fn text(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn year_of(date: Option<&str>) -> Option<u16> {
    date?.get(..4)?.parse().ok()
}
