use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use super::machine::{Action, Effect, Event, Reply};
use super::{Network, Server, ServerApi, Session};

pub type SaveFn = Arc<dyn Fn(&Server, &Session) -> Result<(), String> + Send + Sync>;

pub struct Runner {
    net: Arc<dyn Network>,
    api: Arc<dyn ServerApi>,
    save: SaveFn,
    tx: Sender<(u64, Reply)>,
    rx: Receiver<(u64, Reply)>,
}

impl Runner {
    pub fn new(net: Arc<dyn Network>, api: Arc<dyn ServerApi>, save: SaveFn) -> Runner {
        let (tx, rx) = channel();
        Runner {
            net,
            api,
            save,
            tx,
            rx,
        }
    }

    pub fn has_ethernet(&self) -> bool {
        self.net.has_ethernet()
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
        self.rx
            .try_iter()
            .map(|(id, reply)| Event::Reply { id, reply })
            .collect()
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
