use serde::{Deserialize, Serialize};

pub const PORT: u16 = 8095;
pub const CODE_DIGITS: usize = 6;
pub const PAIR_KEY: &str = "pair";

pub fn pair_link(url: &str, code: &str) -> String {
    format!("{}/#{PAIR_KEY}={code}", url.trim_end_matches('/'))
}
pub const MAX_FAILURES: u32 = 5;
pub const MAX_QUEUE: usize = 256;
pub const MAX_TEXT: usize = 256;
pub const MAX_BODY: usize = 4096;
pub const MAX_CONNECTIONS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Home,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Key { key: RemoteKey },
    Text { text: String },
    Backspace,
    PlayPause,
    Volume { delta: i32 },
    Mute,
    Power,
    Info,
    Stats,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    #[serde(default)]
    pub text_entry: bool,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub volume: u32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub stats: bool,
}

#[derive(Debug, Deserialize)]
pub struct PairRequest {
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairReply {
    pub token: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorReply {
    pub error: String,
}
