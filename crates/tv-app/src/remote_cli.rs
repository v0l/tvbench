use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use glass_bench_render::image_out::write_png;
use tv_remote::Remote;

use crate::app::{App, RemoteLink};
use crate::nav::Destination;
use crate::stage::Stage;
use crate::view_settings::Pref;

pub const USAGE: &str = "usage: tvbench remote check [--size WxH] [--stills DIR] [--json]";

const DEFAULT_SIZE: (u32, u32) = (1920, 1080);
const ANSWER_WAIT: Duration = Duration::from_secs(5);

pub fn is_remote(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "remote")
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub size: (u32, u32),
    pub stills: Option<PathBuf>,
    pub json: bool,
}

pub fn parse(args: &[String]) -> Result<Request, String> {
    let usage = || USAGE.to_string();
    let mut rest = args.iter().map(String::as_str);
    if (rest.next(), rest.next()) != (Some("remote"), Some("check")) {
        return Err(usage());
    }
    let mut request = Request {
        size: DEFAULT_SIZE,
        stills: None,
        json: false,
    };
    while let Some(word) = rest.next() {
        match word {
            "--json" => request.json = true,
            "--stills" => request.stills = Some(PathBuf::from(rest.next().ok_or_else(usage)?)),
            "--size" => {
                let (w, h) = rest
                    .next()
                    .and_then(|s| s.split_once('x'))
                    .ok_or_else(usage)?;
                request.size = (
                    w.parse().map_err(|_| usage())?,
                    h.parse().map_err(|_| usage())?,
                );
            }
            _ => return Err(usage()),
        }
    }
    Ok(request)
}

#[derive(Debug, serde::Serialize)]
pub struct Report {
    pub size: String,
    pub address: String,
    pub page_bytes: usize,
    pub row_opens_page: bool,
    pub code_shown: String,
    pub qr_link: String,
    pub qr_side_px: f32,
    pub paired_by_link: bool,
    pub code_changed_after_pairing: bool,
    pub phones_paired: usize,
    pub keys_sent: Vec<String>,
    pub tab_before: String,
    pub tab_after: String,
    pub keys_moved_the_app: bool,
    pub forgotten_after_select: bool,
    pub stills: Vec<String>,
    pub problems: Vec<String>,
}

struct Walk {
    st: Stage,
    app: App,
    size: (u32, u32),
    stills: Option<PathBuf>,
    saved: Vec<String>,
}

impl Walk {
    fn settle(&mut self) -> Result<(), String> {
        for _ in 0..6 {
            self.app.pump_remote();
            self.app.settle(0.2);
            self.st.begin_frame(1.0 / 60.0);
            let _ = self
                .app
                .paint(&mut self.st, self.size.0 as f32, self.size.1 as f32);
        }
        Ok(())
    }

    fn still(&mut self, name: &str) -> Result<(), String> {
        self.settle()?;
        let Some(dir) = self.stills.clone() else {
            return Ok(());
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let p = self
            .app
            .paint(&mut self.st, self.size.0 as f32, self.size.1 as f32);
        self.st.r.render(&p).map_err(|e| e.to_string())?;
        let (w, h, rgba) = self.st.r.read_rgba().map_err(|e| e.to_string())?;
        let path = dir.join(format!("{name}_{}x{}.png", self.size.0, self.size.1));
        write_png(&path, w, h, &rgba).map_err(|e| e.to_string())?;
        self.saved.push(path.display().to_string());
        Ok(())
    }

    fn texts(&mut self) -> Vec<String> {
        let p = self
            .app
            .paint(&mut self.st, self.size.0 as f32, self.size.1 as f32);
        self.st
            .r
            .measured_text_boxes(&p)
            .into_iter()
            .map(|b| b.0)
            .collect()
    }
}

fn http(
    base: &str,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: &str,
) -> Result<(u16, String), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(ANSWER_WAIT))
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{base}{path}");
    let with_auth = |b: Option<&str>| b.map(|t| format!("Bearer {t}"));
    let mut answer = match method {
        "GET" => {
            let mut r = agent.get(&url);
            if let Some(a) = with_auth(bearer) {
                r = r.header("authorization", &a);
            }
            r.call()
        }
        _ => {
            let mut r = agent.post(&url).header("content-type", "application/json");
            if let Some(a) = with_auth(bearer) {
                r = r.header("authorization", &a);
            }
            r.send(body)
        }
    }
    .map_err(|e| format!("{method} {url}: {e}"))?;
    let status = answer.status().as_u16();
    let text = answer
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("{method} {url}: {e}"))?;
    Ok((status, text))
}

pub fn check(request: &Request, config: &Path) -> Result<Report, String> {
    let started = Instant::now();
    let remote = Remote::start("127.0.0.1:0", Some(config.join("remote.json")))
        .map_err(|e| format!("the phone remote did not start: {e}"))?;
    let base = format!("http://127.0.0.1:{}", remote.port);
    log::info!("remote check: serving on {base}");
    let gpu = Arc::new(glass_bench_render::Gpu::headless().map_err(|e| e.to_string())?);
    let st = Stage::with_gpu(gpu).map_err(|e| e.to_string())?;
    let mut app = App::new();
    crate::stills::freeze(&mut app);
    app.wait_loaded();
    app.attach_remote(RemoteLink {
        service: remote.service.clone(),
        url: base.clone(),
    });
    let mut walk = Walk {
        st,
        app,
        size: request.size,
        stills: request.stills.clone(),
        saved: Vec::new(),
    };
    let mut problems = Vec::new();

    let (page_status, page) = http(&base, "GET", "/", None, "")?;
    if page_status != 200 {
        problems.push(format!("the page answered {page_status}"));
    }
    walk.app.open_tab(Destination::Settings.index());
    walk.app.go_to_settings_row(Pref::Remote);
    walk.still("remote_row")?;
    walk.app.press(Key::Select);
    let row_opens_page = walk.app.panel_open();
    walk.still("remote_page")?;
    let code_shown = walk
        .texts()
        .into_iter()
        .find_map(|t| t.strip_prefix("Code ").map(String::from))
        .unwrap_or_default();
    let qr_link = walk
        .app
        .panel_rows()
        .first()
        .map(|r| r.value.clone())
        .unwrap_or_default();
    let qr_side_px = walk.app.panel_scan_code_rect().map_or(0.0, |r| r.w);
    if qr_side_px == 0.0 {
        problems.push("no code to scan is drawn".to_string());
    }
    let scanned = qr_link
        .split_once(&format!("#{}=", tv_remote::protocol::PAIR_KEY))
        .map(|x| x.1.to_string())
        .unwrap_or_default();
    if scanned != code_shown || scanned.is_empty() {
        problems.push(format!(
            "the link in the code carries {scanned:?}, the page shows {code_shown:?}"
        ));
    }

    let (pair_status, pair_body) = http(
        &base,
        "POST",
        "/api/pair",
        None,
        &serde_json::json!({ "code": scanned }).to_string(),
    )?;
    let token = serde_json::from_str::<serde_json::Value>(&pair_body)
        .ok()
        .and_then(|v| v["token"].as_str().map(String::from));
    let paired_by_link = pair_status == 200 && token.is_some();
    if !paired_by_link {
        problems.push(format!("pairing answered {pair_status}: {pair_body}"));
    }
    walk.still("remote_page_paired")?;
    let code_changed_after_pairing = remote.service.code() != code_shown;
    let phones_paired = remote.service.paired_count();

    walk.app.press(Key::Back);
    walk.settle()?;
    let tab_before = format!("{:?}", walk.app.destination());
    let keys = ["home", "up", "right", "select"];
    let mut keys_sent = Vec::new();
    for key in keys {
        let (status, body) = http(
            &base,
            "POST",
            "/api/command",
            token.as_deref(),
            &serde_json::json!({ "cmd": "key", "key": key }).to_string(),
        )?;
        if status != 200 {
            problems.push(format!("key {key} answered {status}: {body}"));
        }
        keys_sent.push(key.to_string());
        walk.settle()?;
    }
    walk.still("after_phone_keys")?;
    let tab_after = format!("{:?}", walk.app.destination());
    let keys_moved_the_app = tab_after != tab_before;
    if !keys_moved_the_app {
        problems.push(format!("the app stayed on {tab_before} after {keys:?}"));
    }

    walk.app.open_tab(Destination::Settings.index());
    walk.app.go_to_settings_row(Pref::Remote);
    walk.app.press(Key::Select);
    walk.app.press(Key::Select);
    let forgotten_after_select = remote.service.paired_count() == 0;
    if !forgotten_after_select {
        problems.push("Select on the page did not forget the paired phone".to_string());
    }
    let (after_forget, _) = http(
        &base,
        "POST",
        "/api/command",
        token.as_deref(),
        &serde_json::json!({ "cmd": "key", "key": "up" }).to_string(),
    )?;
    if after_forget == 200 {
        problems.push("a forgotten phone can still send keys".to_string());
    }
    log::info!(
        "remote check: done in {} ms, {} problems",
        started.elapsed().as_millis(),
        problems.len()
    );
    Ok(Report {
        size: format!("{}x{}", request.size.0, request.size.1),
        address: base,
        page_bytes: page.len(),
        row_opens_page,
        code_shown,
        qr_link,
        qr_side_px,
        paired_by_link,
        code_changed_after_pairing,
        phones_paired,
        keys_sent,
        tab_before,
        tab_after,
        keys_moved_the_app,
        forgotten_after_select,
        stills: walk.saved,
        problems,
    })
}

pub fn run(args: &[String], config: &Path) -> Result<(String, bool), String> {
    let request = parse(args)?;
    let report = check(&request, config)?;
    let ok = report.problems.is_empty();
    let out = if request.json {
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n"
    } else {
        let mut lines = vec![
            format!("window                 {}", report.size),
            format!(
                "page                   {} bytes from {}",
                report.page_bytes, report.address
            ),
            format!("row opens the page     {}", report.row_opens_page),
            format!("code on screen         {}", report.code_shown),
            format!("link in the code       {}", report.qr_link),
            format!("code side              {:.0} px", report.qr_side_px),
            format!("paired by the link     {}", report.paired_by_link),
            format!(
                "code replaced after    {}",
                report.code_changed_after_pairing
            ),
            format!("phones paired          {}", report.phones_paired),
            format!("keys sent              {}", report.keys_sent.join(" ")),
            format!(
                "app moved              {} to {}",
                report.tab_before, report.tab_after
            ),
            format!("forgotten on Select    {}", report.forgotten_after_select),
        ];
        lines.extend(
            report
                .stills
                .iter()
                .map(|s| format!("still                  {s}")),
        );
        lines.extend(
            report
                .problems
                .iter()
                .map(|p| format!("PROBLEM                {p}")),
        );
        lines.push(if ok { "ok".into() } else { "failed".into() });
        lines.join("\n") + "\n"
    };
    Ok((out, ok))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn check_takes_a_size_a_stills_folder_and_json() {
        assert_eq!(
            parse(&a(&["remote", "check"])).unwrap(),
            Request {
                size: DEFAULT_SIZE,
                stills: None,
                json: false
            }
        );
        assert_eq!(
            parse(&a(&[
                "remote", "check", "--size", "390x844", "--stills", "/tmp/x", "--json"
            ]))
            .unwrap(),
            Request {
                size: (390, 844),
                stills: Some(PathBuf::from("/tmp/x")),
                json: true
            }
        );
    }

    #[test]
    fn unknown_words_are_refused_with_the_usage() {
        for bad in [
            vec!["remote"],
            vec!["remote", "start"],
            vec!["remote", "check", "--size"],
            vec!["remote", "check", "--size", "wide"],
            vec!["remote", "check", "--window"],
        ] {
            assert_eq!(parse(&a(&bad)), Err(USAGE.to_string()), "{bad:?}");
        }
    }
}
