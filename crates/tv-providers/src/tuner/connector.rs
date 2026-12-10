use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tv_core::sources::{Connector, Found, Report, Values, spec::auto_id};

use super::book::{ChannelBook, GuideCache, guide_path_for, path_for};
use super::guide::{GuideBuilder, listen};
use super::plan::{family_of, transponders};
use super::progress::{Board, FoundService};
use super::provider::build_backend;
use super::scan::{Clock, Collect, Scan, WallClock, Watch, collect_with};
use super::{Reading, TunerBackend, TunerError, hdhomerun, satip};

#[derive(Default)]
pub struct ScanControl {
    pub cancel: AtomicBool,
    pub done: AtomicU32,
    pub total: AtomicU32,
    pub found: AtomicU32,
    pub running: AtomicBool,
    pub label: Mutex<String>,
    pub lines: Mutex<Vec<(u32, String)>>,
    pub error: Mutex<Option<String>>,
    pub error_detail: Mutex<Option<String>>,
    pub board: Mutex<Board>,
    pub rev: AtomicU32,
    pub clock: Mutex<Option<Instant>>,
}

impl ScanControl {
    pub fn now_ms(&self) -> u64 {
        let mut c = self.clock.lock().unwrap();
        c.get_or_insert_with(Instant::now).elapsed().as_millis() as u64
    }

    fn bump(&self) {
        self.rev.fetch_add(1, Ordering::SeqCst);
    }

    pub fn reset_board(&self, lock_wait: Duration) {
        *self.clock.lock().unwrap() = Some(Instant::now());
        *self.board.lock().unwrap() = Board::new(0, lock_wait.as_millis() as u64);
        self.bump();
    }
}

struct BoardWatch<'a> {
    ctl: &'a ScanControl,
}

impl Watch for BoardWatch<'_> {
    fn signal(&mut self, reading: Option<Reading>) {
        let now = self.ctl.now_ms();
        if self.ctl.board.lock().unwrap().signal(reading, now) {
            self.ctl.bump();
        }
    }

    fn services(&mut self, list: Vec<FoundService>) {
        if self.ctl.board.lock().unwrap().services(list) {
            self.ctl.bump();
        }
    }
}

static CONTROL: Mutex<Option<Arc<ScanControl>>> = Mutex::new(None);

pub fn control() -> Arc<ScanControl> {
    let mut g = CONTROL.lock().unwrap();
    g.get_or_insert_with(|| Arc::new(ScanControl::default()))
        .clone()
}

pub fn cancel_scan() {
    control().cancel.store(true, Ordering::SeqCst);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanView {
    pub running: bool,
    pub done: u32,
    pub total: u32,
    pub found: u32,
    pub label: String,
    pub lines: Vec<(u32, String)>,
    pub error: Option<String>,
    pub error_detail: Option<String>,
    pub board: Board,
    pub rev: u32,
    pub now_ms: u64,
}

pub fn scan_view() -> ScanView {
    let c = control();
    ScanView {
        running: c.running.load(Ordering::SeqCst),
        done: c.done.load(Ordering::SeqCst),
        total: c.total.load(Ordering::SeqCst),
        found: c.found.load(Ordering::SeqCst),
        label: c.label.lock().unwrap().clone(),
        lines: c.lines.lock().unwrap().clone(),
        error: c.error.lock().unwrap().clone(),
        error_detail: c.error_detail.lock().unwrap().clone(),
        board: c.board.lock().unwrap().clone(),
        rev: c.rev.load(Ordering::SeqCst),
        now_ms: c.now_ms(),
    }
}

pub fn scan_rev() -> u32 {
    control().rev.load(Ordering::SeqCst)
}

pub fn run_scan(
    id: &str,
    backend: &dyn TunerBackend,
    plan_key: &str,
    timing: &Collect,
    fresh: bool,
) -> Result<String, TunerError> {
    let table = transponders(plan_key)
        .ok_or_else(|| TunerError::Refused("Pick a frequency plan first".into()))?;
    run_scan_with(id, backend, plan_key, table, timing, fresh)
}

pub fn start_scan(
    id: String,
    backend: Arc<dyn TunerBackend>,
    plan_key: String,
    table: Vec<super::Tune>,
    timing: Collect,
    fresh: bool,
) {
    let ctl = control();
    ctl.cancel.store(false, Ordering::SeqCst);
    ctl.running.store(true, Ordering::SeqCst);
    ctl.done.store(0, Ordering::SeqCst);
    ctl.found.store(0, Ordering::SeqCst);
    ctl.total.store(table.len() as u32, Ordering::SeqCst);
    *ctl.lines.lock().unwrap() = Vec::new();
    *ctl.error.lock().unwrap() = None;
    *ctl.error_detail.lock().unwrap() = None;
    *ctl.label.lock().unwrap() = String::new();
    ctl.reset_board(timing.lock_wait);
    std::thread::spawn(move || {
        let _ = run_scan_with(&id, &*backend, &plan_key, table, &timing, fresh);
    });
}

pub fn resume_hint(id: &str, plan_key: &str) -> Option<String> {
    let book = ChannelBook::load(&path_for(id));
    let p = &book.progress;
    if p.plan != plan_key || p.complete || p.queued.is_empty() {
        return None;
    }
    Some(format!(
        "{} of {} transponders done. Scan again to carry on",
        p.done.len(),
        p.done.len() + p.queued.len()
    ))
}

pub fn run_scan_with(
    id: &str,
    backend: &dyn TunerBackend,
    plan_key: &str,
    table: Vec<super::Tune>,
    timing: &Collect,
    fresh: bool,
) -> Result<String, TunerError> {
    let total = table.len();
    run_scan_limited(id, backend, plan_key, table, total, timing, fresh)
}

pub fn quick_table(book: &ChannelBook, plan_key: &str) -> Option<Vec<super::Tune>> {
    if book.progress.plan != plan_key || !book.progress.complete {
        return None;
    }
    let mut seen: HashSet<(u32, Option<super::Polarisation>)> = HashSet::new();
    let table: Vec<super::Tune> = book
        .services
        .iter()
        .filter_map(|s| s.tune.clone())
        .filter(|t| seen.insert((t.freq_khz, t.pol)))
        .collect();
    (!table.is_empty()).then_some(table)
}

pub fn run_scan_limited(
    id: &str,
    backend: &dyn TunerBackend,
    plan_key: &str,
    table: Vec<super::Tune>,
    plan_total: usize,
    timing: &Collect,
    fresh: bool,
) -> Result<String, TunerError> {
    run_scan_clocked(
        id,
        backend,
        plan_key,
        table,
        plan_total,
        timing,
        fresh,
        &|| Box::new(WallClock::new()),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_scan_clocked(
    id: &str,
    backend: &dyn TunerBackend,
    plan_key: &str,
    table: Vec<super::Tune>,
    plan_total: usize,
    timing: &Collect,
    fresh: bool,
    clock: &dyn Fn() -> Box<dyn Clock>,
) -> Result<String, TunerError> {
    let mut cut = plan_total.saturating_sub(table.len());
    let path = path_for(id);
    let mut book = ChannelBook::load(&path);
    let resumed = if fresh {
        None
    } else {
        Scan::resume(plan_key, &book.progress, book.services.clone())
    };
    let mut quick = false;
    let mut scan = resumed.unwrap_or_else(|| {
        let quick_table = if fresh { None } else { quick_table(&book, plan_key) };
        if let Some(known) = quick_table {
            quick = true;
            cut = 0;
            return Scan::new(plan_key, known);
        }
        let empty: HashSet<u32> = book
            .progress
            .done
            .iter()
            .filter(|d| d.1 == "no signal")
            .map(|d| d.0)
            .collect();
        Scan::ordered(plan_key, table, &empty).truncated(cut)
    });
    let ctl = control();
    if !ctl.running.load(Ordering::SeqCst) {
        ctl.reset_board(timing.lock_wait);
    }
    ctl.cancel.store(false, Ordering::SeqCst);
    ctl.running.store(true, Ordering::SeqCst);
    *ctl.error.lock().unwrap() = None;
    *ctl.error_detail.lock().unwrap() = None;
    *ctl.lines.lock().unwrap() = scan.progress().done;
    ctl.found.store(scan.found() as u32, Ordering::SeqCst);
    ctl.done
        .store(scan.progress().done.len() as u32, Ordering::SeqCst);
    ctl.total.store(
        (scan.remaining() + scan.progress().done.len()) as u32,
        Ordering::SeqCst,
    );
    let claim = super::claim::claim_for(id);
    let Some(_hold) = claim.background() else {
        log::warn!("scan on {id} refused: the tuner is in use");
        return Err(TunerError::Busy);
    };
    log::info!(
        "scan start on {id}, plan {plan_key}, {} transponders, {}",
        scan.remaining(),
        if quick { "quick" } else if fresh { "fresh" } else { "resuming" }
    );
    let outcome = scan_loop(&mut scan, backend, timing, &ctl, &mut book, &path, clock, &claim);
    let cancelled = ctl.cancel.load(Ordering::SeqCst);
    let finished = if outcome.is_ok() {
        if cancelled {
            book.progress = scan.cancel();
        } else {
            book.progress = scan.progress();
        }
        book.services = scan.finish();
        book.save(&path).map_err(TunerError::Store)
    } else {
        Ok(())
    };
    ctl.running.store(false, Ordering::SeqCst);
    if let Err(e) = &outcome {
        log::warn!("scan failed: {e}");
        *ctl.error.lock().unwrap() = Some(e.plain());
        *ctl.error_detail.lock().unwrap() = e.technical();
    }
    outcome?;
    if let Err(e) = &finished {
        log::warn!("scan failed: {e}");
        *ctl.error.lock().unwrap() = Some(e.plain());
        *ctl.error_detail.lock().unwrap() = e.technical();
    }
    finished?;
    let playable = book.playable().count();
    let n = book.services.len();
    log::info!(
        "scan finished on {id}: {n} channels, {playable} playable, {} tuned, {} never tuned{}",
        scan.tuned(),
        scan.never_tuned(),
        if cancelled { ", stopped by the user" } else { "" }
    );
    let kind = if quick { "Quick scan" } else { "Full scan" };
    Ok(if cancelled {
        format!("Stopped with {n} channels so far. Scan again to carry on")
    } else if scan.never_tuned() > 0 {
        format!(
            "{kind}, {} of {} transponders tuned. {n} channels found, {playable} can be watched",
            scan.tuned(),
            scan.planned()
        )
    } else {
        format!(
            "{kind}, {} transponders. {n} channels found, {playable} can be watched",
            scan.tuned()
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn scan_loop(
    scan: &mut Scan,
    backend: &dyn TunerBackend,
    timing: &Collect,
    ctl: &ScanControl,
    book: &mut ChannelBook,
    path: &std::path::Path,
    clock: &dyn Fn() -> Box<dyn Clock>,
    claim: &super::claim::Claim,
) -> Result<(), TunerError> {
    let mut known_nit: HashSet<(u16, u16)> = HashSet::new();
    let mut rejected: Vec<TunerError> = Vec::new();
    while !ctl.cancel.load(Ordering::SeqCst) {
        if claim.yield_requested() {
            ctl.cancel.store(true, Ordering::SeqCst);
            break;
        }
        let Some(t) = scan.next_tune() else { break };
        *ctl.label.lock().unwrap() = format!("{} MHz", t.freq_khz / 1000);
        known_nit.extend(scan.listed().iter().copied());
        ctl.board.lock().unwrap().begin(&t, ctl.now_ms());
        ctl.bump();
        let outcome = match collect_with(
            backend,
            &t,
            timing,
            &*clock(),
            &known_nit,
            &mut BoardWatch { ctl },
        ) {
            Ok(o) => o,
            Err(TunerError::Busy) => return Err(TunerError::Busy),
            Err(TunerError::Unreachable(e)) => return Err(TunerError::Unreachable(e)),
            Err(e @ TunerError::Rejected { .. }) => {
                if rejected.last().is_some_and(|r| r.plain() != e.plain()) {
                    rejected.clear();
                }
                rejected.push(e.clone());
                if rejected.len() >= 3 {
                    return Err(e);
                }
                super::scan::Outcome::NoLock
            }
            Err(_) => super::scan::Outcome::NoLock,
        };
        if !matches!(outcome, super::scan::Outcome::NoLock) {
            rejected.clear();
        }
        let no_lock = matches!(outcome, super::scan::Outcome::NoLock);
        let reading = match &outcome {
            super::scan::Outcome::Found(f) => f.reading,
            super::scan::Outcome::NoLock => None,
        };
        let added = scan.record(outcome);
        log::info!(
            "scan transponder {} MHz: {}, {added} new services, {} of {} done",
            t.freq_khz / 1000,
            if no_lock { "no lock" } else { "locked" },
            scan.progress().done.len(),
            scan.progress().done.len() + scan.remaining()
        );
        book.services = scan.finish();
        book.progress = scan.progress();
        book.save(path).map_err(TunerError::Store)?;
        ctl.board
            .lock()
            .unwrap()
            .finish(no_lock, added, reading, ctl.now_ms());
        ctl.bump();
        ctl.done
            .store(scan.progress().done.len() as u32, Ordering::SeqCst);
        ctl.total.store(
            (scan.progress().done.len() + scan.remaining()) as u32,
            Ordering::SeqCst,
        );
        ctl.found.store(scan.found() as u32, Ordering::SeqCst);
        *ctl.lines.lock().unwrap() = scan.progress().done;
    }
    Ok(())
}

pub fn run_guide(
    id: &str,
    backend: &dyn TunerBackend,
    wait: Duration,
) -> Result<String, TunerError> {
    let book = ChannelBook::load(&path_for(id));
    let mut seen: Vec<super::Tune> = Vec::new();
    for s in book.services.iter().filter(|s| s.playable()) {
        if let Some(t) = &s.tune
            && !seen
                .iter()
                .any(|x| x.freq_khz == t.freq_khz && x.pol == t.pol)
        {
            seen.push(t.clone());
        }
    }
    if seen.is_empty() {
        return Err(TunerError::Refused("Scan for channels first".into()));
    }
    let mut builder = GuideBuilder::new(&["eng"]);
    for t in &seen {
        listen(backend, t, wait, &mut builder)?;
    }
    let n = builder.len();
    let now = builder.utc_now.unwrap_or(0);
    let mut cache = GuideCache::load(&guide_path_for(id));
    cache.merge(builder.finish(), now);
    cache
        .save(&guide_path_for(id))
        .map_err(TunerError::Store)?;
    Ok(format!("{n} programmes read from the air"))
}

pub fn plan_for_lnb(plan: &str, lnb: super::Lnb) -> Vec<super::Tune> {
    let all = transponders(plan).unwrap_or_default();
    if family_of(plan) != Some(super::plan::Family::Satellite) {
        return all;
    }
    all.into_iter().filter(|t| lnb.covers(t.freq_khz)).collect()
}

pub struct TunerConnector {
    pub timing: Collect,
    pub guide_wait: Duration,
}

impl Default for TunerConnector {
    fn default() -> TunerConnector {
        TunerConnector {
            timing: Collect::default(),
            guide_wait: Duration::from_secs(60),
        }
    }
}

pub type ScanInputs = (Arc<dyn TunerBackend>, String, Vec<super::Tune>);

pub fn scan_inputs(
    url: &str,
    options: &std::collections::BTreeMap<String, String>,
) -> Result<ScanInputs, String> {
    let kind = options
        .get("backend")
        .map(String::as_str)
        .unwrap_or("satip");
    let backend = build_backend(kind, url, options).map_err(|e| e.to_string())?;
    let plan = options.get("plan").cloned().unwrap_or_default();
    if family_of(&plan).is_none() {
        return Err("Pick a frequency plan in the tuner settings first".into());
    }
    let lnb = super::Lnb::from_key(options.get("lnb").map(String::as_str).unwrap_or(""));
    Ok((backend, plan.clone(), plan_for_lnb(&plan, lnb)))
}

fn id_of(values: &Values) -> String {
    let id = values.get("id").map(|s| s.trim()).unwrap_or("");
    if !id.is_empty() {
        return id.to_string();
    }
    auto_id(
        values.get("name").map(String::as_str).unwrap_or(""),
        "tuner",
        &[],
    )
}

fn backend_of(values: &Values) -> Result<Arc<dyn TunerBackend>, String> {
    let kind = values.get("backend").map(String::as_str).unwrap_or("satip");
    let url = values.get("url").map(|s| s.trim()).unwrap_or("");
    let mut options = std::collections::BTreeMap::new();
    for k in ["source", "adapter", "lnb", "plan"] {
        if let Some(v) = values.get(k) {
            options.insert(k.to_string(), v.clone());
        }
    }
    if url.is_empty() && kind != "dvb" {
        return Err("Enter the tuner address first".into());
    }
    build_backend(kind, url, &options).map_err(|e| e.to_string())
}

impl Connector for TunerConnector {
    fn discover(&self) -> Result<Vec<Found>, String> {
        let target =
            std::env::var("TVBENCH_SATIP_TARGET").unwrap_or_else(|_| satip::SSDP_ADDR.into());
        let mut out = Vec::new();
        for r in satip::discover(&target, Duration::from_secs(3)) {
            let host = r
                .location
                .split("://")
                .nth(1)
                .and_then(|h| h.split('/').next())
                .unwrap_or("")
                .to_string();
            let host = format!("http://{host}");
            let mut values = Values::new();
            values.insert("url".into(), host.clone());
            values.insert("backend".into(), "satip".into());
            let label = if r.server.is_empty() {
                "SAT>IP server".to_string()
            } else {
                r.server.clone()
            };
            values.insert("name".into(), "SAT>IP".into());
            out.push(Found {
                label,
                detail: host,
                values,
            });
        }
        let hd_target = std::env::var("TVBENCH_HDHR_TARGET")
            .unwrap_or_else(|_| format!("255.255.255.255:{}", hdhomerun::DISCOVER_PORT));
        for b in hdhomerun::discover(&hd_target, Duration::from_secs(2)) {
            let base = b.base_url.clone().unwrap_or_default();
            let mut values = Values::new();
            values.insert("url".into(), base.clone());
            values.insert("backend".into(), "hdhomerun".into());
            values.insert("name".into(), "HDHomeRun".into());
            out.push(Found {
                label: format!("HDHomeRun {}", b.device_id),
                detail: base,
                values,
            });
        }
        if super::dvb::dvb_path_exists() {
            for a in super::dvb::adapters() {
                let mut values = Values::new();
                values.insert("backend".into(), "dvb".into());
                values.insert("adapter".into(), a.to_string());
                values.insert("name".into(), "DVB card".into());
                out.push(Found {
                    label: format!("DVB adapter {a}"),
                    detail: format!("/dev/dvb/adapter{a}"),
                    values,
                });
            }
        }
        Ok(out)
    }

    fn test(&self, values: &Values, _credential: Option<&str>) -> Result<Report, String> {
        let backend = backend_of(values)?;
        let caps = backend.describe().map_err(|e| e.to_string())?;
        let mut lines = vec![format!("Reached the tuner: {}", caps.label())];
        if let Ok(fe) = backend.frontends() {
            lines.extend(fe.iter().map(|f| f.line()));
        }
        let book = ChannelBook::load(&path_for(&id_of(values)));
        if book.services.is_empty() {
            match backend.lineup() {
                Ok(Some(l)) => lines.push(format!("{} channels in its lineup", l.len())),
                _ => lines.push("No channels yet. Use Scan for channels".into()),
            }
        } else {
            lines.push(format!("{} channels stored", book.services.len()));
        }
        Ok(Report {
            lines,
            user: None,
            signed_out: false,
        })
    }

    fn action(
        &self,
        key: &str,
        values: &Values,
        _credential: Option<&str>,
        _input: &Values,
    ) -> Result<String, String> {
        let id = id_of(values);
        let backend = backend_of(values)?;
        match key {
            "scan" | "scan_fresh" => {
                if let Some(lineup) = backend.lineup().map_err(|e| e.to_string())? {
                    let mut book = ChannelBook::load(&path_for(&id));
                    book.services = lineup;
                    book.progress.complete = true;
                    book.save(&path_for(&id))?;
                    return Ok(format!(
                        "{} channels from the device lineup",
                        book.services.len()
                    ));
                }
                let plan = values.get("plan").map(String::as_str).unwrap_or("");
                if family_of(plan).is_none() {
                    return Err("Pick a frequency plan first".into());
                }
                let lnb = super::Lnb::from_key(values.get("lnb").map(String::as_str).unwrap_or(""));
                let table = plan_for_lnb(plan, lnb);
                if table.is_empty() {
                    return Err("Pick a frequency plan first".into());
                }
                run_scan_with(
                    &id,
                    &*backend,
                    plan,
                    table,
                    &self.timing,
                    key == "scan_fresh",
                )
                .map_err(|e| e.to_string())
            }
            "device_rescan" => backend.rescan().map_err(|e| e.to_string()),
            "frontends" => {
                let fe = backend.frontends().map_err(|e| e.to_string())?;
                if fe.is_empty() {
                    return Ok("This tuner does not report its frontends".into());
                }
                Ok(fe.iter().map(|f| f.line()).collect::<Vec<_>>().join("\n"))
            }
            "guide" => run_guide(&id, &*backend, self.guide_wait).map_err(|e| e.to_string()),
            other => Err(format!("Unknown action {other}")),
        }
    }
}
