use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use super::machine::{Action, Effect, Event, Reply};
use super::{Network, WiredLink};
use crate::sources::Connector;
use crate::sources::editor::run_effect;

pub type MarkFn = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;
pub type Connectors = Vec<(&'static str, Arc<dyn Connector>)>;

pub struct Runner {
    net: Arc<dyn Network>,
    connectors: Arc<Connectors>,
    mark: MarkFn,
    tx: Sender<(u64, Reply)>,
    rx: Receiver<(u64, Reply)>,
    link_tx: Sender<Option<WiredLink>>,
    link_rx: Receiver<Option<WiredLink>>,
    link_busy: Arc<AtomicBool>,
    link_logged: AtomicBool,
    started: Instant,
}

impl Runner {
    pub fn new(net: Arc<dyn Network>, connectors: Connectors, mark: MarkFn) -> Runner {
        let (tx, rx) = channel();
        let (link_tx, link_rx) = channel();
        Runner {
            net,
            connectors: Arc::new(connectors),
            mark,
            tx,
            rx,
            link_tx,
            link_rx,
            link_busy: Arc::new(AtomicBool::new(false)),
            link_logged: AtomicBool::new(false),
            started: Instant::now(),
        }
    }

    pub fn check_link(&self) {
        if self.link_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let net = self.net.clone();
        let tx = self.link_tx.clone();
        let busy = self.link_busy.clone();
        std::thread::spawn(move || {
            let _ = tx.send(net.wired_link());
            busy.store(false, Ordering::SeqCst);
        });
    }

    pub fn has_ethernet(&self) -> bool {
        let link = self.net.wired_link();
        if let Some(link) = &link {
            self.log_link_up(link);
        }
        link.is_some()
    }

    fn log_link_up(&self, link: &WiredLink) {
        if !self.link_logged.swap(true, Ordering::SeqCst) {
            log::info!(
                "setup: wired link up {:.1} s after launcher start, source {}, interface {}",
                self.started.elapsed().as_secs_f32(),
                link.source,
                link.interface
            );
        }
    }

    pub fn run(&self, effects: Vec<Effect>) {
        for effect in effects {
            let net = self.net.clone();
            let connectors = self.connectors.clone();
            let mark = self.mark.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let reply = execute(&*net, &connectors, &mark, effect.action);
                let _ = tx.send((effect.id, reply));
            });
        }
    }

    pub fn poll(&self) -> Vec<Event> {
        let mut events: Vec<Event> = Vec::new();
        for link in self.link_rx.try_iter() {
            if let Some(link) = &link {
                self.log_link_up(link);
            }
            events.push(Event::LinkChanged {
                has_ethernet: link.is_some(),
            });
        }
        events.extend(
            self.rx
                .try_iter()
                .map(|(id, reply)| Event::Reply { id, reply }),
        );
        events
    }
}

fn execute(
    #[cfg_attr(not(feature = "os"), allow(unused_variables))] net: &dyn Network,
    connectors: &Connectors,
    mark: &MarkFn,
    action: Action,
) -> Reply {
    match action {
        Action::CheckLink => Reply::Linked(net.wired_link().is_some()),
        #[cfg(feature = "os")]
        Action::ScanWifi => Reply::Scanned(net.scan()),
        #[cfg(feature = "os")]
        Action::ConnectWifi { ssid, password } => {
            Reply::WifiConnected(net.connect(&ssid, password.as_deref()))
        }
        Action::Source(generation, effect) => {
            Reply::Source(generation, run_effect(connectors, &effect))
        }
        Action::MarkDone => {
            let _ = mark();
            Reply::Marked
        }
    }
}
