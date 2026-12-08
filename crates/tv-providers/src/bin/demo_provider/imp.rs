use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tv_core::demo::Demo;
use tv_core::media::MediaId;
use tv_core::provider::{CancelToken, Ctx, PageRequest, ProgressReport, Provider, ProviderError};

type InFlight = Arc<Mutex<HashMap<u64, CancelToken>>>;

fn own_id(demo: &Demo, params: &Value, key: &str) -> MediaId {
    let raw = params.get(key).cloned().unwrap_or(Value::Null);
    let bare = match raw {
        Value::String(s) => s,
        other => other
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    };
    MediaId::new(demo.id(), &bare)
}

fn page(params: &Value) -> PageRequest {
    serde_json::from_value(params.get("page").cloned().unwrap_or(Value::Null))
        .unwrap_or_else(|_| PageRequest::first(50))
}

fn str_param<'a>(params: &'a Value, key: &str) -> &'a str {
    params.get(key).and_then(|v| v.as_str()).unwrap_or_default()
}

fn wait_slow(ctx: &Ctx) -> Result<(), ProviderError> {
    let slow = std::env::var("TVBENCH_TEST_SLOW_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let until = Instant::now() + Duration::from_millis(slow);
    while Instant::now() < until {
        ctx.cancel.check()?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn dispatch(demo: &Demo, method: &str, params: &Value, ctx: &Ctx) -> Result<Value, ProviderError> {
    match method {
        "health" => {
            let h = pollster::block_on(demo.health(ctx))?;
            Ok(serde_json::to_value(h).unwrap())
        }
        "auth_state" => Ok(json!("not_required")),
        "browse.sections" => {
            let b = demo.browse().ok_or(ProviderError::Unsupported)?;
            Ok(serde_json::to_value(pollster::block_on(b.sections(ctx))?).unwrap())
        }
        "browse.home_rows" => {
            wait_slow(ctx)?;
            let b = demo.browse().ok_or(ProviderError::Unsupported)?;
            Ok(serde_json::to_value(pollster::block_on(b.home_rows(ctx))?).unwrap())
        }
        "browse.section_items" => {
            let b = demo.browse().ok_or(ProviderError::Unsupported)?;
            let p = pollster::block_on(b.section_items(
                ctx,
                str_param(params, "section"),
                page(params),
            ))?;
            Ok(serde_json::to_value(p).unwrap())
        }
        "browse.row_items" => {
            let b = demo.browse().ok_or(ProviderError::Unsupported)?;
            let p = pollster::block_on(b.row_items(ctx, str_param(params, "row"), page(params)))?;
            Ok(serde_json::to_value(p).unwrap())
        }
        "search.search" => {
            let s = demo.search().ok_or(ProviderError::Unsupported)?;
            let p = pollster::block_on(s.search(ctx, str_param(params, "query"), page(params)))?;
            Ok(serde_json::to_value(p).unwrap())
        }
        "details.details" => {
            let d = demo.details().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(d.details(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "playable.streams" => {
            let p = demo.playable().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.streams(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "tracks.tracks" => {
            let p = demo.tracks().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.tracks(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "chapters.chapters" => {
            let p = demo.chapters().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.chapters(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "quality.quality" => {
            let p = demo.quality().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.quality(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "quality.stream_with" => {
            let p = demo.quality().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.stream_with(
                ctx,
                &own_id(demo, params, "id"),
                str_param(params, "option"),
                params["start_secs"].as_u64().unwrap_or(0) as u32,
            ))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "segments.segments" => {
            let p = demo.segments().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.segments(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "trickplay.trickplay" => {
            let p = demo.trickplay().ok_or(ProviderError::Unsupported)?;
            let r = pollster::block_on(p.trickplay(ctx, &own_id(demo, params, "id")))?;
            Ok(serde_json::to_value(r).unwrap())
        }
        "session.started" | "session.progressed" | "session.stopped" => {
            let p = demo.play_session().ok_or(ProviderError::Unsupported)?;
            let id = own_id(demo, params, "id");
            let state = tv_core::playback::SessionState {
                position_secs: params["position_secs"].as_f64().unwrap_or(0.0),
                paused: params["paused"].as_bool().unwrap_or(false),
            };
            match method {
                "session.started" => pollster::block_on(p.started(ctx, &id, state))?,
                "session.progressed" => pollster::block_on(p.progressed(ctx, &id, state))?,
                _ => pollster::block_on(p.stopped(ctx, &id, state))?,
            }
            Ok(Value::Null)
        }
        "progress.report" => {
            let p = demo.progress().ok_or(ProviderError::Unsupported)?;
            pollster::block_on(p.report(
                ctx,
                &own_id(demo, params, "id"),
                ProgressReport {
                    position_secs: params["position_secs"].as_u64().unwrap_or(0) as u32,
                    finished: params["finished"].as_bool().unwrap_or(false),
                },
            ))?;
            Ok(Value::Null)
        }
        "progress.set_watched" => {
            let p = demo.progress().ok_or(ProviderError::Unsupported)?;
            pollster::block_on(p.set_watched(
                ctx,
                &own_id(demo, params, "id"),
                params["watched"].as_bool().unwrap_or(false),
            ))?;
            Ok(Value::Null)
        }
        "progress.set_favourite" => {
            let p = demo.progress().ok_or(ProviderError::Unsupported)?;
            pollster::block_on(p.set_favourite(
                ctx,
                &own_id(demo, params, "id"),
                params["favourite"].as_bool().unwrap_or(false),
            ))?;
            Ok(Value::Null)
        }
        "live.channels" => {
            let l = demo.live().ok_or(ProviderError::Unsupported)?;
            let ch = pollster::block_on(l.channels(ctx))?;
            Ok(serde_json::to_value(ch).unwrap())
        }
        "live.guide" => {
            let l = demo.live().ok_or(ProviderError::Unsupported)?;
            let g = pollster::block_on(l.guide(ctx, &own_id(demo, params, "channel")))?;
            Ok(serde_json::to_value(g).unwrap())
        }
        _ => Err(ProviderError::Unsupported),
    }
}

fn serve(stream: UnixStream, demo: Arc<Demo>, inflight: InFlight) {
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut writer = stream;
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { return };
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = req["method"].as_str().unwrap_or_default().to_string();
        let id = req["id"].as_u64();
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        if method == "cancel" {
            if let Some(target) = params["id"].as_u64()
                && let Some(t) = inflight.lock().unwrap().get(&target)
            {
                t.cancel();
            }
            continue;
        }
        let reply = if method == "hello" {
            let offered = params["versions"].as_array().cloned().unwrap_or_default();
            if offered.iter().any(|v| v.as_u64() == Some(1)) {
                Ok(json!({
                    "version": 1,
                    "id": demo.id(),
                    "display_name": "Remote demo",
                    "icon": "source",
                    "capabilities": demo.capabilities(),
                }))
            } else {
                Err(ProviderError::Unsupported)
            }
        } else {
            let mut ctx = Ctx::new(id.unwrap_or(0));
            if let Some(ms) = params["timeout_ms"].as_u64() {
                ctx.timeout = Duration::from_millis(ms);
            }
            if let Some(i) = id {
                inflight.lock().unwrap().insert(i, ctx.cancel.clone());
            }
            let r = dispatch(&demo, &method, &params, &ctx);
            if let Some(i) = id {
                inflight.lock().unwrap().remove(&i);
            }
            r
        };
        let body = match reply {
            Ok(result) => json!({ "v": 1, "id": id, "result": result }),
            Err(e) => json!({ "v": 1, "id": id, "error": serde_json::to_value(e).unwrap() }),
        };
        let mut out = body.to_string();
        out.push('\n');
        if writer.write_all(out.as_bytes()).is_err() {
            return;
        }
    }
}

pub fn main() {
    let Ok(sock) = std::env::var("TVBENCH_PROVIDER_SOCKET") else {
        eprintln!("TVBENCH_PROVIDER_SOCKET is not set");
        std::process::exit(2);
    };
    let config: Value = std::env::var("TVBENCH_PROVIDER_CONFIG")
        .ok()
        .and_then(|c| serde_json::from_str(&c).ok())
        .unwrap_or(Value::Null);
    let provider_id = config["id"].as_str().unwrap_or("remote").to_string();
    let demo = Arc::new(Demo::with_id(&provider_id));
    let _ = std::fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {sock}: {e}");
            std::process::exit(1);
        }
    };
    let inflight: InFlight = Arc::new(Mutex::new(HashMap::new()));
    for conn in listener.incoming().flatten() {
        let demo = demo.clone();
        let inflight = inflight.clone();
        std::thread::spawn(move || serve(conn, demo, inflight));
    }
}
