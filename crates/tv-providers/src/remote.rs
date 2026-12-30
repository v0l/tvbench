use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tv_core::media::{Channel, MediaId, MediaItem, MediaKind, Programme, Stream};
use tv_core::provider::{
    AuthState, Browse, Capability, Ctx, Details, DetailsCap, Health, HomeRow, Live, Page,
    PageRequest, Playable, Progress, ProgressReport, Provider, ProviderError, ProviderResult,
    Search, Section,
};

pub const PROTOCOL_VERSION: u32 = 1;

const SOCKET_NAME: &str = "provider.sock";
const SUN_PATH_MAX: usize = 107;
const PREFIX: &str = "tvbench-provider-";
const SHORT_PREFIX: &str = "tvb-";

fn safe_id(id: &str) -> String {
    id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
}

fn work_dir_labelled(base: &Path, prefix: &str, id: &str) -> PathBuf {
    base.join(format!("{prefix}{}-{}", std::process::id(), safe_id(id)))
}

fn socket_fits(dir: &Path) -> bool {
    dir.join(SOCKET_NAME).as_os_str().len() <= SUN_PATH_MAX
}

fn base_fits(base: &Path, prefix: &str, id: &str) -> bool {
    socket_fits(&work_dir_labelled(base, prefix, id))
}

fn hash_text(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn fit_id(base: &Path, prefix: &str, id: &str) -> String {
    let full = safe_id(id);
    let prefix_len = prefix.len() + std::process::id().to_string().len() + 1;
    let room = SUN_PATH_MAX
        .saturating_sub(base.as_os_str().len() + 1 + prefix_len + 1 + SOCKET_NAME.len());
    if full.len() <= room {
        return full;
    }
    let digest = hash_text(id);
    if room <= digest.len() {
        return digest[..room.min(digest.len())].to_string();
    }
    let keep = room - digest.len() - 1;
    format!(
        "{}-{digest}",
        full[..keep.min(full.len())].trim_end_matches('_')
    )
}

fn choose_work_dir(long: &Path, short: &Path, id: &str) -> PathBuf {
    if base_fits(long, PREFIX, id) {
        return work_dir_labelled(long, PREFIX, id);
    }
    log::info!(
        "{id}: socket path under {} is too long, using {}",
        long.display(),
        short.display()
    );
    if base_fits(short, PREFIX, id) {
        return work_dir_labelled(short, PREFIX, id);
    }
    work_dir_labelled(short, SHORT_PREFIX, &fit_id(short, SHORT_PREFIX, id))
}

fn work_dir(id: &str) -> PathBuf {
    choose_work_dir(&std::env::temp_dir(), Path::new("/tmp"), id)
}

pub fn stderr_tail(id: &str, lines: usize) -> Vec<String> {
    let text = std::fs::read_to_string(work_dir(id).join("stderr.log")).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|l| l.to_string())
        .collect()
}

#[derive(Deserialize)]
struct Hello {
    version: u32,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    capabilities: Vec<Capability>,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    error: Option<Value>,
}

pub struct RemoteProvider {
    id: String,
    name: String,
    icon: String,
    caps: Vec<Capability>,
    socket: PathBuf,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
}

fn call_once(
    socket: &Path,
    id: u64,
    method: &str,
    mut params: Value,
    ctx: &Ctx,
) -> ProviderResult<Value> {
    ctx.cancel.check()?;
    let mut stream = UnixStream::connect(socket).map_err(|_| ProviderError::Offline)?;
    if let Some(o) = params.as_object_mut() {
        o.insert("timeout_ms".into(), json!(ctx.timeout.as_millis() as u64));
    }
    let req = json!({ "v": PROTOCOL_VERSION, "id": id, "method": method, "params": params });
    let mut line = req.to_string();
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .map_err(|_| ProviderError::Offline)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .map_err(|e| ProviderError::Other(e.to_string()))?;
    let started = Instant::now();
    let mut reader = BufReader::new(stream.try_clone().map_err(|_| ProviderError::Offline)?);
    let mut buf = String::new();
    let mut cancel_sent = false;
    loop {
        if ctx.cancel.is_cancelled() && !cancel_sent {
            cancel_sent = true;
            let cancel =
                json!({ "v": PROTOCOL_VERSION, "method": "cancel", "params": { "id": id } });
            let mut c = cancel.to_string();
            c.push('\n');
            if let Ok(mut s2) = UnixStream::connect(socket) {
                let _ = s2.write_all(c.as_bytes());
            }
        }
        if started.elapsed() > ctx.timeout + Duration::from_millis(500) {
            return Err(ProviderError::Timeout);
        }
        match reader.read_line(&mut buf) {
            Ok(0) => return Err(ProviderError::Offline),
            Ok(_) if buf.ends_with('\n') => break,
            Ok(_) => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err(ProviderError::Offline),
        }
    }
    let env: Envelope = serde_json::from_str(buf.trim())
        .map_err(|e| ProviderError::Other(format!("bad reply: {e}")))?;
    if let Some(err) = env.error {
        return Err(serde_json::from_value::<ProviderError>(err.clone())
            .unwrap_or_else(|_| ProviderError::Other(err.to_string())));
    }
    Ok(env.result.unwrap_or(Value::Null))
}

impl RemoteProvider {
    pub fn connect(id: &str, socket: &Path) -> ProviderResult<RemoteProvider> {
        let ctx = Ctx::default();
        let value = call_once(
            socket,
            1,
            "hello",
            json!({ "versions": [PROTOCOL_VERSION] }),
            &ctx,
        )?;
        let hello: Hello = serde_json::from_value(value)
            .map_err(|e| ProviderError::Other(format!("bad hello: {e}")))?;
        if hello.version != PROTOCOL_VERSION {
            return Err(ProviderError::Unsupported);
        }
        Ok(RemoteProvider {
            id: id.to_string(),
            name: hello.display_name.unwrap_or_else(|| id.to_string()),
            icon: hello.icon.unwrap_or_else(|| "source".into()),
            caps: hello.capabilities,
            socket: socket.to_path_buf(),
            next_id: AtomicU64::new(2),
            child: Mutex::new(None),
        })
    }

    pub fn spawn(
        id: &str,
        program: &str,
        args: &[String],
        config: &Value,
    ) -> ProviderResult<RemoteProvider> {
        RemoteProvider::spawn_with_env(id, program, args, config, &[])
    }

    pub fn spawn_with_env(
        id: &str,
        program: &str,
        args: &[String],
        config: &Value,
        env: &[(&str, &str)],
    ) -> ProviderResult<RemoteProvider> {
        let dir = work_dir(id);
        std::fs::create_dir_all(&dir).map_err(|e| ProviderError::Other(e.to_string()))?;
        let socket = dir.join(SOCKET_NAME);
        let _ = std::fs::remove_file(&socket);
        let stderr = std::fs::File::create(dir.join("stderr.log"))
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());
        let mut child = Command::new(program)
            .args(args)
            .env("TVBENCH_PROVIDER_SOCKET", &socket)
            .env("TVBENCH_PROVIDER_CONFIG", config.to_string())
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    ProviderError::Other(format!("provider program {program} not found"))
                } else {
                    ProviderError::Other(e.to_string())
                }
            })?;
        let started = Instant::now();
        let provider = loop {
            match RemoteProvider::connect(id, &socket) {
                Ok(p) => break p,
                Err(e) => {
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(ProviderError::Other(format!(
                            "provider exited early with {status}"
                        )));
                    }
                    if started.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(match e {
                            ProviderError::Offline => {
                                ProviderError::Other("provider did not start listening".into())
                            }
                            other => other,
                        });
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        };
        *provider.child.lock().unwrap() = Some(child);
        Ok(provider)
    }

    async fn rpc<T: DeserializeOwned + Send + 'static>(
        &self,
        ctx: &Ctx,
        method: &str,
        params: Value,
    ) -> ProviderResult<T> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let socket = self.socket.clone();
        let method = method.to_string();
        let ctx2 = ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(call_once(&socket, id, &method, params, &ctx2));
        });
        let value = loop {
            match rx.try_recv() {
                Ok(r) => break r?,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err(ProviderError::Offline);
                }
            }
        };
        serde_json::from_value(value).map_err(|e| ProviderError::Other(format!("bad result: {e}")))
    }

    pub fn kill_for_test(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_file(&self.socket);
    }

    fn has(&self, c: Capability) -> bool {
        self.caps.contains(&c)
    }
}

impl Drop for RemoteProvider {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
            if let Some(dir) = self.socket.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
}

fn namespace(id: &str, item: &mut MediaItem) {
    item.id.provider = id.to_string();
    if let Some(p) = item.parent.as_mut() {
        p.provider = id.to_string();
    }
}

fn namespace_page(id: &str, mut page: Page<MediaItem>) -> Page<MediaItem> {
    for it in &mut page.items {
        namespace(id, it);
    }
    page
}

#[async_trait]
impl Provider for RemoteProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        &self.icon
    }

    fn capabilities(&self) -> Vec<Capability> {
        self.caps.clone()
    }

    fn auth_state(&self) -> AuthState {
        AuthState::NotRequired
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        self.rpc(ctx, "health", json!({})).await
    }

    fn browse(&self) -> Option<&dyn Browse> {
        self.has(Capability::Browse).then_some(self as &dyn Browse)
    }

    fn search(&self) -> Option<&dyn Search> {
        self.has(Capability::Search).then_some(self as &dyn Search)
    }

    fn details(&self) -> Option<&dyn DetailsCap> {
        self.has(Capability::Details)
            .then_some(self as &dyn DetailsCap)
    }

    fn playable(&self) -> Option<&dyn Playable> {
        self.has(Capability::Playable)
            .then_some(self as &dyn Playable)
    }

    fn progress(&self) -> Option<&dyn Progress> {
        self.has(Capability::Progress)
            .then_some(self as &dyn Progress)
    }

    fn live(&self) -> Option<&dyn Live> {
        self.has(Capability::Live).then_some(self as &dyn Live)
    }

    fn tracks(&self) -> Option<&dyn tv_core::playback::Tracks> {
        self.has(Capability::Tracks)
            .then_some(self as &dyn tv_core::playback::Tracks)
    }

    fn chapters(&self) -> Option<&dyn tv_core::playback::Chapters> {
        self.has(Capability::Chapters)
            .then_some(self as &dyn tv_core::playback::Chapters)
    }

    fn quality(&self) -> Option<&dyn tv_core::playback::Quality> {
        self.has(Capability::Quality)
            .then_some(self as &dyn tv_core::playback::Quality)
    }

    fn segments(&self) -> Option<&dyn tv_core::playback::Segments> {
        self.has(Capability::Segments)
            .then_some(self as &dyn tv_core::playback::Segments)
    }

    fn trickplay(&self) -> Option<&dyn tv_core::playback::TrickplayCap> {
        self.has(Capability::Trickplay)
            .then_some(self as &dyn tv_core::playback::TrickplayCap)
    }

    fn play_session(&self) -> Option<&dyn tv_core::playback::PlaySession> {
        self.has(Capability::PlaySession)
            .then_some(self as &dyn tv_core::playback::PlaySession)
    }
}

#[async_trait]
impl Browse for RemoteProvider {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        self.rpc(ctx, "browse.sections", json!({})).await
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let p: Page<MediaItem> = self
            .rpc(
                ctx,
                "browse.section_items",
                json!({ "section": section, "page": page }),
            )
            .await?;
        Ok(namespace_page(&self.id, p))
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        self.rpc(ctx, "browse.home_rows", json!({})).await
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let p: Page<MediaItem> = self
            .rpc(ctx, "browse.row_items", json!({ "row": row, "page": page }))
            .await?;
        Ok(namespace_page(&self.id, p))
    }
}

#[async_trait]
impl Search for RemoteProvider {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let p: Page<MediaItem> = self
            .rpc(
                ctx,
                "search.search",
                json!({ "query": query, "page": page }),
            )
            .await?;
        Ok(namespace_page(&self.id, p))
    }
}

#[async_trait]
impl DetailsCap for RemoteProvider {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let mut d: Details = self
            .rpc(ctx, "details.details", json!({ "id": id }))
            .await?;
        namespace(&self.id, &mut d.item);
        for c in &mut d.children {
            namespace(&self.id, c);
        }
        for s in &mut d.similar {
            namespace(&self.id, s);
        }
        Ok(d)
    }
}

#[async_trait]
impl Playable for RemoteProvider {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        self.rpc(ctx, "playable.streams", json!({ "id": id })).await
    }
}

#[async_trait]
impl Progress for RemoteProvider {
    async fn report(&self, ctx: &Ctx, id: &MediaId, report: ProgressReport) -> ProviderResult<()> {
        self.rpc::<Value>(
            ctx,
            "progress.report",
            json!({ "id": id, "position_secs": report.position_secs, "finished": report.finished }),
        )
        .await
        .map(|_| ())
    }

    async fn set_watched(&self, ctx: &Ctx, id: &MediaId, watched: bool) -> ProviderResult<()> {
        self.rpc::<Value>(
            ctx,
            "progress.set_watched",
            json!({ "id": id, "watched": watched }),
        )
        .await
        .map(|_| ())
    }

    async fn set_favourite(&self, ctx: &Ctx, id: &MediaId, favourite: bool) -> ProviderResult<()> {
        self.rpc::<Value>(
            ctx,
            "progress.set_favourite",
            json!({ "id": id, "favourite": favourite }),
        )
        .await
        .map(|_| ())
    }
}

#[async_trait]
impl Live for RemoteProvider {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>> {
        self.rpc(ctx, "live.channels", json!({})).await
    }

    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>> {
        self.rpc(ctx, "live.guide", json!({ "channel": channel }))
            .await
    }
}

#[async_trait]
impl tv_core::playback::Tracks for RemoteProvider {
    async fn tracks(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<tv_core::playback::TrackList> {
        self.rpc(ctx, "tracks.tracks", json!({ "id": id })).await
    }
}

#[async_trait]
impl tv_core::playback::Chapters for RemoteProvider {
    async fn chapters(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Vec<tv_core::playback::ChapterInfo>> {
        self.rpc(ctx, "chapters.chapters", json!({ "id": id }))
            .await
    }
}

#[async_trait]
impl tv_core::playback::Quality for RemoteProvider {
    async fn quality(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<tv_core::playback::QualityOptions> {
        self.rpc(ctx, "quality.quality", json!({ "id": id })).await
    }

    async fn stream_with(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        option: &str,
        start_secs: u32,
    ) -> ProviderResult<(Stream, tv_core::playback::StreamInfo)> {
        self.rpc(
            ctx,
            "quality.stream_with",
            json!({ "id": id, "option": option, "start_secs": start_secs }),
        )
        .await
    }
}

#[async_trait]
impl tv_core::playback::Segments for RemoteProvider {
    async fn segments(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Vec<tv_core::playback::Segment>> {
        self.rpc(ctx, "segments.segments", json!({ "id": id }))
            .await
    }
}

#[async_trait]
impl tv_core::playback::TrickplayCap for RemoteProvider {
    async fn trickplay(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Option<tv_core::playback::Trickplay>> {
        self.rpc(ctx, "trickplay.trickplay", json!({ "id": id }))
            .await
    }
}

#[async_trait]
impl tv_core::playback::PlaySession for RemoteProvider {
    async fn started(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: tv_core::playback::SessionState,
    ) -> ProviderResult<()> {
        self.session_call(ctx, "session.started", id, state).await
    }

    async fn progressed(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: tv_core::playback::SessionState,
    ) -> ProviderResult<()> {
        self.session_call(ctx, "session.progressed", id, state)
            .await
    }

    async fn stopped(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: tv_core::playback::SessionState,
    ) -> ProviderResult<()> {
        self.session_call(ctx, "session.stopped", id, state).await
    }
}

impl RemoteProvider {
    async fn session_call(
        &self,
        ctx: &Ctx,
        method: &str,
        id: &MediaId,
        state: tv_core::playback::SessionState,
    ) -> ProviderResult<()> {
        self.rpc::<Value>(
            ctx,
            method,
            json!({ "id": id, "position_secs": state.position_secs, "paused": state.paused }),
        )
        .await
        .map(|_| ())
    }
}

pub fn kind_label(k: &MediaKind) -> String {
    format!("{k:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_temp_dir_falls_back_to_a_short_base() {
        let long = Path::new(
            "/tmp/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        let dir = choose_work_dir(long, Path::new("/tmp"), "demo");
        assert_eq!(dir.parent(), Some(Path::new("/tmp")));
        assert!(socket_fits(&dir), "{}", dir.display());
    }

    #[test]
    fn a_short_temp_dir_is_used_as_is() {
        let short = Path::new("/tmp/x");
        let dir = choose_work_dir(short, Path::new("/other"), "demo");
        assert_eq!(dir.parent(), Some(short));
    }

    #[test]
    fn a_long_temp_dir_and_id_still_fit_the_socket_path() {
        let id = "a-very-long-provider-identifier-for-the-socket-path-check-1234567890";
        let long = Path::new(
            "/tmp/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        let dir = choose_work_dir(long, Path::new("/tmp"), id);
        assert_eq!(dir.parent(), Some(Path::new("/tmp")));
        assert!(socket_fits(&dir), "{}", dir.display());
    }
}
