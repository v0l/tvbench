use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sharebench::discovery::{self, Found};
use sharebench::{Arrival, Handler, Item, Listening, Node, Offer, Peer};
use tv_core::count::counted;
use tv_core::sources::Book;
use tv_core::sources::share::{Bundle, Incoming, KIND};
use tv_core::store::DbCredentials;

pub const USAGE: &str = "usage: tvbench share peers\n       tvbench share receive [--name NAME] [--listen ADDR:PORT]\n       tvbench share pair PEER [--name NAME]\n       tvbench share send PEER [--name NAME]\n       PEER is a name, an id or ADDR:PORT of a machine running share receive";

const BROWSE: Duration = Duration::from_secs(3);
const ID_PREFIX: usize = 6;

pub type Say = Arc<dyn Fn(String) + Send + Sync>;
pub type Ask = Arc<dyn Fn(String) -> bool + Send + Sync>;
pub type Taken = Arc<dyn Fn(&[String]) + Send + Sync>;

#[derive(Clone)]
pub struct Terminal {
    pub say: Say,
    pub ask: Ask,
    pub taken: Taken,
}

impl Terminal {
    pub fn new(say: Say, ask: Ask) -> Terminal {
        Terminal {
            say,
            ask,
            taken: Arc::new(|_| {}),
        }
    }
}

pub fn is_share(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "share")
}

#[derive(Debug, PartialEq)]
enum Command {
    Peers,
    Receive,
    Pair(String),
    Send(String),
}

#[derive(Debug, PartialEq)]
struct Args {
    command: Command,
    name: Option<String>,
    listen: SocketAddr,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let usage = || USAGE.to_string();
    let mut words = Vec::new();
    let mut name = None;
    let mut listen = None;
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--name" => name = Some(rest.next().ok_or_else(usage)?.clone()),
            "--listen" => {
                let value = rest.next().ok_or_else(usage)?;
                listen = Some(value.parse().map_err(|_| usage())?);
            }
            other if other.starts_with('-') => return Err(usage()),
            other => words.push(other),
        }
    }
    let command = match words.as_slice() {
        ["peers"] => Command::Peers,
        ["receive"] => Command::Receive,
        ["pair", peer] => Command::Pair(peer.to_string()),
        ["send", peer] => Command::Send(peer.to_string()),
        _ => return Err(usage()),
    };
    if listen.is_some() && command != Command::Receive {
        return Err(usage());
    }
    Ok(Args {
        command,
        name,
        listen: listen.unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0))),
    })
}

pub const DEVICE_NAME_ENV: &str = "TVBENCH_DEVICE_NAME";

pub fn machine_name() -> String {
    name_from(
        std::env::var(DEVICE_NAME_ENV).ok(),
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok(),
    )
}

fn name_from(given: Option<String>, hostname: Option<String>) -> String {
    [given, hostname]
        .into_iter()
        .flatten()
        .map(|n| n.trim().to_string())
        .find(|n| !n.is_empty() && n != "localhost")
        .unwrap_or_else(|| "tvbench".into())
}

fn book(dir: &Path) -> Result<Book, String> {
    Ok(Book::on_disk(
        dir.to_path_buf(),
        Arc::new(DbCredentials::open(dir)?),
    ))
}

fn row(incoming: &Incoming) -> String {
    let mut line = format!(
        "  {}  {}",
        incoming.kind,
        incoming.name.as_deref().unwrap_or(&incoming.id)
    );
    if let Some(address) = &incoming.address {
        line.push_str(&format!("  {address}"));
    }
    if incoming.has_secret {
        line.push_str("  with its sign in");
    }
    if incoming.already_here {
        line.push_str("  (already here)");
    }
    line
}

struct Sharing {
    book: Book,
    terminal: Terminal,
    one_at_a_time: Mutex<()>,
}

impl Sharing {
    fn take(&self, peer: &Peer, bytes: &[u8]) -> Result<(), String> {
        let bundle = Bundle::from_bytes(bytes)?;
        let mut book = self.book.clone();
        let rows = book.preview(&bundle)?;
        let new = rows.iter().filter(|r| !r.already_here).count();
        (self.terminal.say)(format!(
            "{:?} sent {}:",
            peer.name,
            counted(rows.len(), "source")
        ));
        for incoming in &rows {
            (self.terminal.say)(row(incoming));
        }
        if new == 0 {
            (self.terminal.say)("Nothing new to add".into());
            return Ok(());
        }
        if !(self.terminal.ask)(format!("Add {}?", counted(new, "new source"))) {
            return Err("declined".into());
        }
        let added = book.take(&bundle)?;
        (self.terminal.say)(format!("Added {}", added.join(", ")));
        (self.terminal.taken)(&added);
        Ok(())
    }
}

impl Handler for Sharing {
    fn confirm_pair(&self, peer: &Peer, code: &str) -> bool {
        (self.terminal.ask)(format!(
            "Pair with {:?}? Say yes only if it shows the code {code}",
            peer.name
        ))
    }

    fn accept(&self, _peer: &Peer, offer: &Offer) -> bool {
        offer.kind == KIND && offer.files.len() == 1
    }

    fn receive(&self, arrival: Arrival) -> io::Result<()> {
        let _one = self.one_at_a_time.lock().unwrap_or_else(|e| e.into_inner());
        let [(_, staged)] = arrival.files.as_slice() else {
            return Err(io::Error::other("expected one file of sources"));
        };
        let bytes = std::fs::read(staged);
        std::fs::remove_file(staged)?;
        self.take(&arrival.peer, &bytes?).map_err(|e| {
            log::warn!("shared sources not taken: {e}");
            (self.terminal.say)(format!("Not added: {e}"));
            io::Error::other(e)
        })
    }
}

fn node(config: &Path, name: &str, terminal: Terminal) -> Result<Node, String> {
    node_for(&config.join("share"), book(config)?, name, terminal)
}

pub(crate) fn node_for(
    data: &Path,
    book: Book,
    name: &str,
    terminal: Terminal,
) -> Result<Node, String> {
    let sharing = Sharing {
        book,
        terminal,
        one_at_a_time: Mutex::default(),
    };
    Node::open(data, name, Arc::new(sharing)).map_err(|e| e.to_string())
}

pub(crate) async fn receive(
    config: &Path,
    name: &str,
    listen: SocketAddr,
    terminal: Terminal,
) -> Result<(Node, Listening), String> {
    listen_on(node(config, name, terminal)?, &config.join("share"), listen).await
}

pub(crate) async fn listen_on(
    node: Node,
    data: &Path,
    listen: SocketAddr,
) -> Result<(Node, Listening), String> {
    match std::fs::remove_dir_all(data.join("partial")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let listening = node.listen(listen).await.map_err(|e| e.to_string())?;
    Ok((node, listening))
}

pub fn look_on_the_network() -> Result<Vec<Found>, String> {
    discovery::browse(BROWSE, |_| false).map_err(|e| e.to_string())
}

async fn visible() -> Result<Vec<Found>, String> {
    tokio::task::spawn_blocking(look_on_the_network)
        .await
        .map_err(|e| e.to_string())?
}

fn matches(wanted: &str, found: &Found) -> bool {
    found.name == wanted || (wanted.len() >= ID_PREFIX && found.id.starts_with(wanted))
}

async fn find(wanted: &str) -> Result<(Vec<SocketAddr>, Option<String>), String> {
    if let Ok(addr) = wanted.parse() {
        return Ok((vec![addr], None));
    }
    let mut found = visible().await?;
    found.retain(|f| matches(wanted, f));
    match found.as_slice() {
        [one] => Ok((one.addrs.clone(), Some(one.id.clone()))),
        [] => Err(format!("{wanted:?} is not visible on the network")),
        _ => Err(format!("{wanted:?} matches several machines, use its id")),
    }
}

pub(crate) async fn pair(node: &Node, addrs: &[SocketAddr]) -> Result<String, String> {
    let peer = node.pair(addrs).await.map_err(|e| e.to_string())?;
    Ok(format!("Paired with {:?}\n", peer.name))
}

pub(crate) async fn send(
    node: &Node,
    config: &Path,
    addrs: &[SocketAddr],
    expected: Option<&str>,
) -> Result<String, String> {
    send_from(node, &book(config)?, addrs, expected).await
}

pub(crate) async fn send_from(
    node: &Node,
    book: &Book,
    addrs: &[SocketAddr],
    expected: Option<&str>,
) -> Result<String, String> {
    let bundle = book.bundle()?;
    let item = Item::bytes(KIND, KIND, bundle.to_bytes()?);
    node.send(addrs, expected, &item)
        .await
        .map_err(|e| e.to_string())?;
    Ok("The sources were added there\n".into())
}

async fn execute(args: Args, config: &Path, terminal: Terminal) -> Result<String, String> {
    let name = args.name.unwrap_or_else(machine_name);
    match args.command {
        Command::Receive => {
            let say = terminal.say.clone();
            let (node, listening) = receive(config, &name, args.listen, terminal).await?;
            let _advert = discovery::advertise(&node, listening.addr.port())
                .inspect_err(|e| log::warn!("not announced on the network: {e}"))
                .ok();
            say(format!(
                "{name:?} listening on {}, Ctrl+C to stop",
                listening.addr
            ));
            listening.wait().await;
            Err("The listener stopped".into())
        }
        Command::Peers => {
            let node = node(config, &name, terminal)?;
            let paired = node.peers().map_err(|e| e.to_string())?;
            let mut out = String::new();
            for f in visible().await?.iter().filter(|f| f.id != node.id()) {
                let known = paired.iter().any(|p| p.id == f.id);
                let mark = if known { "  paired" } else { "" };
                out.push_str(&format!("{}  {}{mark}\n", f.id, f.name));
            }
            Ok(out)
        }
        Command::Pair(peer) => {
            let node = node(config, &name, terminal)?;
            pair(&node, &find(&peer).await?.0).await
        }
        Command::Send(peer) => {
            let node = node(config, &name, terminal)?;
            let (addrs, expected) = find(&peer).await?;
            send(&node, config, &addrs, expected.as_deref()).await
        }
    }
}

pub fn run(args: &[String], config: &Path, terminal: Terminal) -> Result<String, String> {
    let args = parse(args)?;
    tokio::runtime::Runtime::new()
        .map_err(|e| e.to_string())?
        .block_on(execute(args, config, terminal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tv_core::registry::{Config, CredentialStore, ProviderEntry};

    const CANARY: &str = "canary-s3cret";

    fn terminal(yes: bool) -> (Terminal, Arc<Mutex<Vec<String>>>) {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (said, asked) = (heard.clone(), heard.clone());
        let terminal = Terminal::new(
            Arc::new(move |line| said.lock().unwrap().push(line)),
            Arc::new(move |question: String| {
                let pairing = question.starts_with("Pair with");
                asked.lock().unwrap().push(question);
                pairing || yes
            }),
        );
        (terminal, heard)
    }

    fn configure(dir: &Path) {
        let creds = DbCredentials::open(dir).unwrap();
        creds.set("home", CANARY).unwrap();
        let entry = ProviderEntry {
            id: "home".into(),
            kind: "jellyfin".into(),
            enabled: true,
            name: None,
            url: Some("http://nas:8096".into()),
            path: None,
            credentials: Some("home".into()),
            options: Default::default(),
        };
        book(dir)
            .unwrap()
            .replace_all(Config {
                providers: vec![entry],
            })
            .unwrap();
    }

    fn files_with_canary(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files_with_canary(&path, found);
            } else if std::fs::read(&path)
                .is_ok_and(|b| b.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()))
            {
                found.push(path);
            }
        }
    }

    struct Exchange {
        sent: Result<String, String>,
        heard: Vec<String>,
        receiver: tempfile::TempDir,
        sender: tempfile::TempDir,
    }

    async fn exchange(yes: bool) -> Exchange {
        let sender = tempfile::tempdir().unwrap();
        let receiver = tempfile::tempdir().unwrap();
        configure(sender.path());
        let (theirs, heard) = terminal(yes);
        let local = SocketAddr::from(([127, 0, 0, 1], 0));
        let (_node, listening) = receive(receiver.path(), "tv", local, theirs).await.unwrap();
        let mine = node(sender.path(), "desk", terminal(yes).0).unwrap();
        pair(&mine, &[listening.addr]).await.unwrap();
        let sent = send(&mine, sender.path(), &[listening.addr], None).await;
        let heard = heard.lock().unwrap().clone();
        Exchange {
            sent,
            heard,
            receiver,
            sender,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_yes_adds_the_sources_and_leaves_no_copy_of_the_bundle() {
        let done = exchange(true).await;
        done.sent.unwrap();
        let dir = done.receiver.path();
        assert_eq!(book(dir).unwrap().config().unwrap().providers.len(), 1);
        let creds = DbCredentials::open(dir).unwrap();
        assert_eq!(creds.get("home").as_deref(), Some(CANARY));
        assert!(done.heard.iter().any(|l| l == "Add 1 new source?"));
        assert!(!done.heard.join("\n").contains(CANARY));
        for side in [dir, done.sender.path()] {
            let mut found = Vec::new();
            files_with_canary(&side.join("share"), &mut found);
            assert_eq!(found, Vec::<PathBuf>::new());
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_no_adds_nothing_and_leaves_no_copy_of_the_bundle() {
        let done = exchange(false).await;
        assert!(done.sent.is_err());
        let dir = done.receiver.path();
        assert!(book(dir).unwrap().config().unwrap().providers.is_empty());
        assert_eq!(DbCredentials::open(dir).unwrap().get("home"), None);
        let mut found = Vec::new();
        files_with_canary(&dir.join("share"), &mut found);
        assert_eq!(found, Vec::<PathBuf>::new());
    }

    #[test]
    fn a_device_is_named_by_what_its_system_calls_it_never_localhost() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(
            name_from(s("Pixel 9 Pro XL"), s("localhost")),
            "Pixel 9 Pro XL"
        );
        assert_eq!(name_from(None, s("ripper\n")), "ripper");
        assert_eq!(name_from(s("  "), s("LGwebOSTV")), "LGwebOSTV");
        assert_eq!(name_from(None, s("localhost")), "tvbench");
        assert_eq!(name_from(None, None), "tvbench");
    }

    #[test]
    fn unknown_words_are_refused_with_the_usage() {
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        for bad in [
            &["share"][..],
            &["share", "--help"],
            &["share", "send"],
            &["share", "peers", "--listen", "0.0.0.0:1"],
        ] {
            assert_eq!(parse(&args(bad)), Err(USAGE.to_string()));
        }
        let send = parse(&args(&["share", "send", "tv", "--name", "desk"])).unwrap();
        assert_eq!(send.command, Command::Send("tv".into()));
        assert_eq!(send.name.as_deref(), Some("desk"));
    }
}
