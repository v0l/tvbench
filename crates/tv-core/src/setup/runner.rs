use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use super::machine::{Action, Effect, Event, Reply};
use super::{Network, Server, ServerApi, Session, WiredLink};

pub type SaveFn = Arc<dyn Fn(&Server, &Session) -> Result<(), String> + Send + Sync>;

pub struct Runner {
    net: Arc<dyn Network>,
    api: Arc<dyn ServerApi>,
    save: SaveFn,
    tx: Sender<(u64, Reply)>,
    rx: Receiver<(u64, Reply)>,
    link_tx: Sender<Option<WiredLink>>,
    link_rx: Receiver<Option<WiredLink>>,
    link_busy: Arc<AtomicBool>,
    link_logged: AtomicBool,
    started: Instant,
}

impl Runner {
    pub fn new(net: Arc<dyn Network>, api: Arc<dyn ServerApi>, save: SaveFn) -> Runner {
        let (tx, rx) = channel();
        let (link_tx, link_rx) = channel();
        Runner {
            net,
            api,
            save,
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
            eprintln!(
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
            let api = self.api.clone();
            let save = self.save.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let reply = execute(&*net, &*api, &save, effect.action);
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

fn execute(net: &dyn Network, api: &dyn ServerApi, save: &SaveFn, action: Action) -> Reply {
    match action {
        Action::ScanWifi => Reply::Scanned(net.scan()),
        Action::ConnectWifi { ssid, password } => {
            Reply::WifiConnected(net.connect(&ssid, password.as_deref()))
        }
        Action::Discover => Reply::Discovered(api.discover()),
        Action::Probe { address } => Reply::Probed(api.probe(&address)),
        Action::StartQuickConnect { address } => {
            Reply::QuickConnectStarted(api.quick_connect_start(&address))
        }
        Action::PollQuickConnect { address, secret } => {
            Reply::QuickConnectPolled(api.quick_connect_poll(&address, &secret))
        }
        Action::OpenQuickConnectSession { address, secret } => {
            Reply::SessionOpened(api.quick_connect_session(&address, &secret))
        }
        Action::Login {
            address,
            user,
            password,
        } => Reply::SessionOpened(api.login(&address, &user, &password)),
        Action::Save { server, session } => Reply::Saved(save(&server, &session)),
    }
}
