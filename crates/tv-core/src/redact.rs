const SECRET_KEYS: [&str; 12] = [
    "username",
    "user",
    "password",
    "pass",
    "pwd",
    "token",
    "key",
    "api_key",
    "apikey",
    "auth",
    "secret",
    "access_token",
];

fn authority(url: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some((scheme, &rest[..end], &rest[end..]))
}

pub fn host_only(url: &str) -> String {
    match authority(url) {
        Some((scheme, auth, _)) => {
            let host = auth.rsplit('@').next().unwrap_or(auth);
            format!("{scheme}://{host}")
        }
        None => url.to_string(),
    }
}

pub fn carries_secret(url: &str) -> bool {
    let Some((_, auth, rest)) = authority(url) else {
        return false;
    };
    if auth.contains('@') {
        return true;
    }
    let Some((_, query)) = rest.split_once('?') else {
        return false;
    };
    let query = query.split('#').next().unwrap_or("");
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or("").to_lowercase();
        SECRET_KEYS.contains(&key.as_str())
    })
}

pub fn hide_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = ["http://", "https://"]
        .iter()
        .filter_map(|p| rest.find(p))
        .min()
    {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ','))
            .unwrap_or(tail.len());
        out.push_str(&host_only(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_in_text_keep_only_the_host() {
        let t = "open http://bob:pw1@h.example:8080/get.php?username=bob&password=pw1 failed (https://x.org/a?token=t)";
        assert_eq!(
            hide_urls(t),
            "open http://h.example:8080 failed (https://x.org)"
        );
    }

    #[test]
    fn secrets_are_found_in_userinfo_and_query_only() {
        assert!(carries_secret("http://a:b@h/x.m3u"));
        assert!(carries_secret("http://h/get.php?type=m3u&Password=1"));
        assert!(!carries_secret("http://h:8875/?freq=10847&pids=0,17"));
        assert!(!carries_secret("/srv/list.m3u"));
    }
}
