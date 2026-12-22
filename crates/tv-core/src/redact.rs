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

const XTREAM_KINDS: [&str; 4] = ["live", "movie", "series", "timeshift"];

fn is_secret_key(key: &str) -> bool {
    let k = key.to_lowercase();
    SECRET_KEYS.contains(&k.as_str())
        || k.ends_with("token")
        || k.ends_with("password")
        || k.ends_with("apikey")
        || k.ends_with("api_key")
}

fn mask_query(query: &str) -> String {
    query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((k, _)) if is_secret_key(k) => format!("{k}=*"),
            _ => pair.to_string(),
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn mask_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let mut out: Vec<String> = parts.iter().map(|s| s.to_string()).collect();
    for (i, seg) in parts.iter().enumerate() {
        if XTREAM_KINDS.contains(seg) && parts.len() > i + 3 {
            out[i + 1] = "*".into();
            out[i + 2] = "*".into();
            break;
        }
    }
    out.join("/")
}

pub fn redact_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..end];
    let host = match auth.rsplit_once('@') {
        Some((_, h)) => format!("*@{h}"),
        None => auth.to_string(),
    };
    let tail = &rest[end..];
    let (before_frag, frag) = match tail.split_once('#') {
        Some((a, f)) => (a, Some(f)),
        None => (tail, None),
    };
    let (path, query) = match before_frag.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (before_frag, None),
    };
    let mut out = format!("{scheme}://{host}{}", mask_path(path));
    if let Some(q) = query {
        out.push('?');
        out.push_str(&mask_query(q));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn mask_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let words = text.split_inclusive(char::is_whitespace);
    let mut hide_next = false;
    for w in words {
        let trimmed = w.trim_end();
        let space = &w[trimmed.len()..];
        if hide_next && !trimmed.is_empty() {
            out.push('*');
            out.push_str(space);
            hide_next = false;
            continue;
        }
        let lower = trimmed.to_lowercase();
        if lower == "bearer" || lower == "basic" || lower == "mediabrowser" {
            hide_next = true;
            out.push_str(w);
            continue;
        }
        match trimmed.split_once(['=', ':']) {
            Some((k, "")) if is_secret_key(k.trim_start_matches(['"', '(', '[', '{'])) => {
                hide_next = true;
                out.push_str(w);
            }
            Some((k, v))
                if !v.is_empty()
                    && !v.starts_with("//")
                    && is_secret_key(k.trim_start_matches(['"', '(', '[', '{'])) =>
            {
                let sep = &trimmed[k.len()..k.len() + 1];
                out.push_str(k);
                out.push_str(sep);
                out.push('*');
                out.push_str(space);
            }
            _ => out.push_str(w),
        }
    }
    out
}

pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let next = rest.match_indices("://").map(|(i, _)| i).find_map(|i| {
            let start = rest[..i]
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.'))
                .map(|s| s + 1)
                .unwrap_or(0);
            (start < i).then_some(start)
        });
        let Some(at) = next else { break };
        out.push_str(&mask_words(&rest[..at]));
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ','))
            .unwrap_or(tail.len());
        out.push_str(&redact_url(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(&mask_words(rest));
    out
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn place(url: &str) -> String {
    match url.split_once("://") {
        Some(("file", rest)) => format!("file {}", file_name(rest)),
        Some((scheme, rest)) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let auth = &rest[..end];
            format!("{scheme}://{}", auth.rsplit('@').next().unwrap_or(auth))
        }
        None => format!("file {}", file_name(url)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_table() {
        let cases = [
            ("https://host/path?token=abc", "https://host/path?token=*"),
            (
                "https://h/Items?api_key=k1&x=2",
                "https://h/Items?api_key=*&x=2",
            ),
            ("http://bob:pw@h:8080/a.m3u", "http://*@h:8080/a.m3u"),
            ("http://h/live/bob/pw1/123.ts", "http://h/live/*/*/123.ts"),
            (
                "http://h/get.php?username=bob&password=pw1&type=m3u",
                "http://h/get.php?username=*&password=*&type=m3u",
            ),
            (
                "rtsp://u:p@satip.lan:554/?freq=10847&pids=0",
                "rtsp://*@satip.lan:554/?freq=10847&pids=0",
            ),
            (
                "http://h:8875/?freq=10847&pids=0,17",
                "http://h:8875/?freq=10847&pids=0,17",
            ),
            (
                "fetch (https://api.example/3/movie?api_key=Z) failed",
                "fetch (https://api.example/3/movie?api_key=*) failed",
            ),
            (
                "header Authorization: Bearer eyJabc next",
                "header Authorization: Bearer * next",
            ),
            ("X-Emby-Token: abc123", "X-Emby-Token: *"),
            ("sign in password=hunter2 ok", "sign in password=* ok"),
            ("AccessToken=tok42", "AccessToken=*"),
            ("plain text with no secret", "plain text with no secret"),
            ("keyframe at 12s", "keyframe at 12s"),
        ];
        for (input, want) in cases {
            assert_eq!(redact(input), want, "{input}");
        }
    }

    #[test]
    fn a_place_is_a_host_or_a_file_name_never_a_folder() {
        assert_eq!(
            place("https://u:p@jf.lan:8096/Videos/1?api_key=k"),
            "https://jf.lan:8096"
        );
        assert_eq!(place("rtsp://box:554/?freq=10847"), "rtsp://box:554");
        assert_eq!(place("/home/a/Films/Up.mkv"), "file Up.mkv");
        assert_eq!(place("file:///srv/media/x.ts"), "file x.ts");
    }

    #[test]
    fn file_name_drops_the_folders() {
        assert_eq!(file_name("/home/a/Films/Up (2009).mkv"), "Up (2009).mkv");
        assert_eq!(file_name("Up.mkv"), "Up.mkv");
    }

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
