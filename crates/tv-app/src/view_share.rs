use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use glass_bench_core::focus::Key;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use sharebench::discovery::{self, Found};
use tv_core::sources::Book;

use crate::app::Env;
use crate::panel::{Panel, PanelOutcome, PanelRow};
use crate::share_cli::{self, Terminal};
use crate::stage::Stage;

pub const TITLE: &str = "Share sources";
pub const YES: &str = "Yes";
pub const NO: &str = "No";
pub const LOOKING: &str = "Looking for your other devices";
const LINES_SHOWN: usize = 3;

struct Question {
    text: String,
    answer: mpsc::Sender<bool>,
}

#[derive(Default)]
struct Desk {
    lines: Vec<String>,
    question: Option<Question>,
    added: bool,
    found_as: Option<Found>,
    failed: Option<String>,
    peers: Vec<(Found, bool)>,
    sending: bool,
}

type Shared = Arc<Mutex<Desk>>;

fn desk(shared: &Shared) -> std::sync::MutexGuard<'_, Desk> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn terminal(shared: &Shared) -> Terminal {
    let (said, asked, took) = (shared.clone(), shared.clone(), shared.clone());
    Terminal {
        say: Arc::new(move |line| {
            log::info!("share: {line}");
            desk(&said).lines.push(line);
        }),
        ask: Arc::new(move |text| {
            let (answer, heard) = mpsc::channel();
            log::info!("share asks: {text}");
            desk(&asked).question = Some(Question { text, answer });
            let said = heard.recv().unwrap_or(false);
            log::info!("share answered: {}", if said { YES } else { NO });
            said
        }),
        taken: Arc::new(move |added| desk(&took).added |= !added.is_empty()),
    }
}

pub enum Discovery {
    Network,
    Known(Vec<Found>),
}

pub struct Setup {
    pub book: Book,
    pub data: PathBuf,
    pub name: String,
    pub discovery: Discovery,
}

async fn serve(
    setup: Setup,
    shared: Shared,
    mut wanted: tokio::sync::mpsc::UnboundedReceiver<Found>,
) -> Result<(), String> {
    let node = share_cli::node_for(
        &setup.data,
        setup.book.clone(),
        &setup.name,
        terminal(&shared),
    )?;
    let listen = SocketAddr::from(([0, 0, 0, 0], 0));
    let (node, listening) = share_cli::listen_on(node, &setup.data, listen).await?;
    let on_the_network = matches!(setup.discovery, Discovery::Network);
    let _advert = on_the_network
        .then(|| discovery::advertise(&node, listening.addr.port()))
        .and_then(|a| {
            a.inspect_err(|e| log::warn!("share: not announced on the network: {e}"))
                .ok()
        });
    let shown = tv_remote::server::lan_ip().map_or(listening.addr, |ip| {
        SocketAddr::new(ip, listening.addr.port())
    });
    log::info!("share: {:?} listening on {shown}", setup.name);
    {
        let mut d = desk(&shared);
        d.found_as = Some(Found {
            id: node.id().to_string(),
            name: setup.name.clone(),
            addrs: vec![shown],
        });
        if let Discovery::Known(peers) = &setup.discovery {
            let paired = node.peers().unwrap_or_default();
            d.peers = peers
                .iter()
                .map(|f| (f.clone(), paired.iter().any(|p| p.id == f.id)))
                .collect();
        }
    }
    loop {
        let look = async {
            if !on_the_network {
                return std::future::pending().await;
            }
            tokio::task::spawn_blocking(share_cli::look_on_the_network).await
        };
        tokio::select! {
            peer = wanted.recv() => {
                let Some(peer) = peer else { return Ok(()) };
                desk(&shared).sending = true;
                let paired = node.peers().map_err(|e| e.to_string())?;
                let mut outcome = Ok(String::new());
                if !paired.iter().any(|p| p.id == peer.id) {
                    outcome = share_cli::pair(&node, &peer.addrs).await;
                }
                if outcome.is_ok() {
                    outcome = share_cli::send_from(&node, &setup.book, &peer.addrs, Some(&peer.id)).await;
                }
                let line = match outcome {
                    Ok(_) => format!("The sources were added on {}", peer.name),
                    Err(why) => format!("Not sent to {}: {why}", peer.name),
                };
                log::info!("share: {line}");
                let mut d = desk(&shared);
                d.sending = false;
                d.lines.push(line);
            }
            found = look => {
                let paired = node.peers().unwrap_or_default();
                if let Ok(Ok(found)) = found {
                    desk(&shared).peers = found
                        .into_iter()
                        .filter(|f| f.id != node.id())
                        .map(|f| {
                            let known = paired.iter().any(|p| p.id == f.id);
                            (f, known)
                        })
                        .collect();
                }
            }
        }
    }
}

enum Line {
    Answer(bool),
    Here,
    Peer(Found),
    Note,
}

pub struct ShareView {
    shared: Shared,
    wanted: Option<tokio::sync::mpsc::UnboundedSender<Found>>,
    serving: Option<std::thread::JoinHandle<()>>,
    name: String,
    sel: usize,
    shown_question: Option<String>,
    hits: Hits,
    list: crate::panel_list::PanelList,
}

impl ShareView {
    pub fn new(setup: Setup) -> ShareView {
        let shared = Shared::default();
        let (wanted, orders) = tokio::sync::mpsc::unbounded_channel();
        let name = setup.name.clone();
        let theirs = shared.clone();
        log::info!("panel share sources opened as {name:?}");
        let started = std::thread::Builder::new()
            .name("share".into())
            .spawn(move || {
                let outcome = tokio::runtime::Runtime::new()
                    .map_err(|e| e.to_string())
                    .and_then(|rt| {
                        let outcome = rt.block_on(serve(setup, theirs.clone(), orders));
                        rt.shutdown_background();
                        outcome
                    });
                if let Err(why) = outcome {
                    log::warn!("share: stopped: {why}");
                    desk(&theirs).failed = Some(why);
                }
            });
        let serving = match started {
            Ok(thread) => Some(thread),
            Err(e) => {
                desk(&shared).failed = Some(e.to_string());
                None
            }
        };
        ShareView {
            shared,
            wanted: Some(wanted),
            serving,
            name,
            sel: 0,
            shown_question: None,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }

    pub fn found_as(&self) -> Option<Found> {
        desk(&self.shared).found_as.clone()
    }

    pub fn asked(&self) -> Option<String> {
        desk(&self.shared).question.as_ref().map(|q| q.text.clone())
    }

    fn unseen_question(&self) -> bool {
        let asked = self.asked();
        asked.is_some() && asked != self.shown_question
    }

    fn show_newest_question(&mut self) {
        let asked = self.asked();
        if asked != self.shown_question {
            self.sel = 0;
            self.shown_question = asked;
        }
    }

    fn answer(&mut self, yes: bool) {
        if let Some(q) = desk(&self.shared).question.take() {
            let _ = q.answer.send(yes);
        }
        self.sel = 0;
    }

    fn lines(&self) -> Vec<(Line, PanelRow)> {
        let d = desk(&self.shared);
        if d.question.is_some() {
            return [(true, YES), (false, NO)]
                .into_iter()
                .map(|(yes, title)| {
                    (
                        Line::Answer(yes),
                        PanelRow {
                            title: title.into(),
                            ..PanelRow::default()
                        },
                    )
                })
                .collect();
        }
        let mut out = Vec::new();
        let here = match (&d.failed, d.found_as.as_ref().and_then(|f| f.addrs.first())) {
            (Some(why), _) => PanelRow {
                title: "Sharing could not start".into(),
                detail: why.clone(),
                bad: true,
                ..PanelRow::default()
            },
            (None, Some(at)) => PanelRow {
                title: format!("This device is {}", self.name),
                detail: format!("Open for other devices at {at} while this page is shown"),
                ..PanelRow::default()
            },
            (None, None) => PanelRow {
                title: format!("This device is {}", self.name),
                detail: "Starting".into(),
                ..PanelRow::default()
            },
        };
        out.push((Line::Here, here));
        for (peer, known) in &d.peers {
            out.push((
                Line::Peer(peer.clone()),
                PanelRow {
                    title: format!("Send this device's sources to {}", peer.name),
                    detail: if *known {
                        "Paired. It asks before it adds them".into()
                    } else {
                        "Not paired yet. Both devices show a code to compare first".into()
                    },
                    value: if d.sending {
                        "Sending".into()
                    } else {
                        String::new()
                    },
                    ..PanelRow::default()
                },
            ));
        }
        if d.peers.is_empty() && d.failed.is_none() {
            out.push((
                Line::Note,
                PanelRow {
                    title: LOOKING.into(),
                    detail:
                        "Open Share sources on the other device, or run tvbench share send there"
                            .into(),
                    dim: true,
                    ..PanelRow::default()
                },
            ));
        }
        let from = d.lines.len().saturating_sub(LINES_SHOWN);
        for line in &d.lines[from..] {
            out.push((
                Line::Note,
                PanelRow {
                    title: line.trim().to_string(),
                    dim: true,
                    ..PanelRow::default()
                },
            ));
        }
        out
    }

    fn sub(&self) -> String {
        if let Some(q) = self.asked() {
            return q;
        }
        "Copy servers, folders and tuners, with their sign in, between your devices".into()
    }
}

impl Drop for ShareView {
    fn drop(&mut self) {
        self.answer(false);
        self.wanted = None;
        if let Some(thread) = self.serving.take() {
            let _ = thread.join();
        }
        log::info!("panel share sources closed");
    }
}

impl Panel for ShareView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        if self.unseen_question() {
            self.show_newest_question();
            return PanelOutcome::None;
        }
        let lines = self.lines();
        match key {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down if self.sel + 1 < lines.len() => self.sel += 1,
            Key::Select => match lines.into_iter().nth(self.sel).map(|l| l.0) {
                Some(Line::Answer(yes)) => self.answer(yes),
                Some(Line::Peer(peer)) if !desk(&self.shared).sending => {
                    if let Some(wanted) = &self.wanted {
                        let _ = wanted.send(peer);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        PanelOutcome::None
    }

    fn back(&mut self) -> PanelOutcome {
        if self.asked().is_some() {
            self.answer(false);
            return PanelOutcome::None;
        }
        PanelOutcome::Close
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.list.step(&self.hits, dt);
        self.show_newest_question();
        let rows = self.lines().len();
        self.sel = self.sel.min(rows.saturating_sub(1));
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        let (rows, sub, sel) = (self.rows(), self.sub(), self.selected());
        self.list
            .show(p, &mut self.hits, env, (TITLE, &sub), &rows, sel);
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row < self.lines().len() {
            self.sel = row;
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        self.lines().into_iter().map(|l| l.1).collect()
    }

    fn selected(&self) -> usize {
        if self.unseen_question() {
            0
        } else {
            self.sel
        }
    }

    fn sources_changed(&mut self) -> bool {
        std::mem::take(&mut desk(&self.shared).added)
    }

    fn found_as(&self) -> Option<Found> {
        ShareView::found_as(self)
    }

    fn question(&self) -> Option<String> {
        self.asked()
    }
}
