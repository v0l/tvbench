pub mod background;
pub mod book;
pub mod claim;
pub mod connector;
pub mod dvb;
pub mod guide;
pub mod hdhomerun;
pub mod mpegts;
pub mod plan;
pub mod progress;
pub mod provider;
pub mod satip;
pub mod scan;
pub mod scan_state;
pub mod status;

use std::time::Duration;

pub use mpegts::Polarisation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lnb {
    #[default]
    Universal,
    Single,
}

impl Lnb {
    pub fn from_key(key: &str) -> Lnb {
        match key {
            "single" => Lnb::Single,
            _ => Lnb::Universal,
        }
    }

    pub fn local_oscillator_khz(self, freq_khz: u32) -> u32 {
        match self {
            Lnb::Universal if freq_khz >= 11_700_000 => 10_600_000,
            Lnb::Universal => 9_750_000,
            Lnb::Single => 9_750_000,
        }
    }

    pub fn covers(self, freq_khz: u32) -> bool {
        match self {
            Lnb::Universal => (10_700_000..=12_750_000).contains(&freq_khz),
            Lnb::Single => (10_700_000..11_700_000).contains(&freq_khz),
        }
    }

    pub fn tone_22khz(self, freq_khz: u32) -> bool {
        self == Lnb::Universal && freq_khz >= 11_700_000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum System {
    DvbS,
    DvbS2,
    DvbT,
    DvbT2,
    DvbC,
}

impl System {
    pub fn label(self) -> &'static str {
        match self {
            System::DvbS => "DVB-S",
            System::DvbS2 => "DVB-S2",
            System::DvbT => "DVB-T",
            System::DvbT2 => "DVB-T2",
            System::DvbC => "DVB-C",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            System::DvbS => "dvbs",
            System::DvbS2 => "dvbs2",
            System::DvbT => "dvbt",
            System::DvbT2 => "dvbt2",
            System::DvbC => "dvbc",
        }
    }

    pub fn from_key(key: &str) -> Option<System> {
        [
            System::DvbS,
            System::DvbS2,
            System::DvbT,
            System::DvbT2,
            System::DvbC,
        ]
        .into_iter()
        .find(|s| s.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tune {
    pub system: System,
    pub freq_khz: u32,
    pub pol: Option<Polarisation>,
    pub symbol_rate: u32,
    pub modulation: String,
    pub fec: String,
    pub bandwidth_khz: u32,
    pub source: u8,
}

impl Tune {
    pub fn describe(&self) -> String {
        let pol = match self.pol {
            Some(Polarisation::Horizontal) => " H",
            Some(Polarisation::Vertical) => " V",
            Some(Polarisation::Left) => " L",
            Some(Polarisation::Right) => " R",
            None => "",
        };
        let sr = if self.symbol_rate > 0 {
            format!(" {}", self.symbol_rate)
        } else {
            String::new()
        };
        format!("{} MHz{pol}{sr}", self.freq_khz / 1000)
    }

    pub fn satellite(freq_khz: u32, pol: Polarisation, symbol_rate: u32, dvbs2: bool) -> Tune {
        Tune {
            system: if dvbs2 { System::DvbS2 } else { System::DvbS },
            freq_khz,
            pol: Some(pol),
            symbol_rate,
            modulation: if dvbs2 { "8psk" } else { "qpsk" }.into(),
            fec: String::new(),
            bandwidth_khz: 0,
            source: 1,
        }
    }

    pub fn terrestrial(freq_khz: u32, bandwidth_khz: u32, t2: bool) -> Tune {
        Tune {
            system: if t2 { System::DvbT2 } else { System::DvbT },
            freq_khz,
            pol: None,
            symbol_rate: 0,
            modulation: String::new(),
            fec: String::new(),
            bandwidth_khz,
            source: 1,
        }
    }

    pub fn cable(freq_khz: u32, symbol_rate: u32, modulation: &str) -> Tune {
        Tune {
            system: System::DvbC,
            freq_khz,
            pol: None,
            symbol_rate,
            modulation: modulation.into(),
            fec: String::new(),
            bandwidth_khz: 0,
            source: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunerError {
    Busy,
    Unreachable(String),
    Refused(String),
    Timeout,
    Protocol(String),
    NoLock,
    Store(String),
    Rejected { reason: String, status: String },
}

impl TunerError {
    pub fn plain(&self) -> String {
        match self {
            TunerError::Unreachable(_) => "Cannot reach the tuner".into(),
            TunerError::Refused(w) => w.clone(),
            TunerError::Protocol(_) => "The tuner answered something unexpected".into(),
            TunerError::Store(_) => "The channel list could not be saved on this box".into(),
            TunerError::Rejected { reason, .. } => reason.clone(),
            TunerError::Busy | TunerError::Timeout | TunerError::NoLock => self.to_string(),
        }
    }

    pub fn technical(&self) -> Option<String> {
        match self {
            TunerError::Unreachable(w) | TunerError::Protocol(w) | TunerError::Store(w) => {
                Some(w.clone())
            }
            TunerError::Rejected { status, .. } => Some(status.clone()),
            _ => None,
        }
    }
}

impl std::fmt::Display for TunerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TunerError::Busy => write!(f, "No free tuner. Every frontend is in use by another client. Stop the other stream or wait for it to end, then try again"),
            TunerError::Unreachable(w) => write!(f, "Cannot reach the tuner: {w}"),
            TunerError::Refused(w) => write!(f, "The tuner refused the request: {w}"),
            TunerError::Timeout => write!(f, "The tuner did not answer in time"),
            TunerError::Protocol(w) => write!(f, "The tuner answered something unexpected: {w}"),
            TunerError::NoLock => write!(f, "The tuner found no signal on that frequency"),
            TunerError::Store(w) => write!(f, "The channel list could not be saved: {w}"),
            TunerError::Rejected { reason, status } => write!(f, "{reason} ({status})"),
        }
    }
}

impl std::error::Error for TunerError {}

impl From<TunerError> for tv_core::provider::ProviderError {
    fn from(e: TunerError) -> Self {
        use tv_core::provider::ProviderError;
        match e {
            TunerError::Timeout => ProviderError::Timeout,
            TunerError::Unreachable(_) => ProviderError::Offline,
            other => ProviderError::Other(other.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub locked: bool,
    pub strength: u8,
    pub quality: u8,
}

pub trait TsStream: Send {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError>;
    fn signal(&self) -> Option<Reading>;

    fn add_pids(&mut self, _pids: &[u16]) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontendCaps {
    pub systems: Vec<(System, u32)>,
}

impl FrontendCaps {
    pub fn count(&self, system: System) -> u32 {
        self.systems
            .iter()
            .filter(|(s, _)| *s == system)
            .map(|(_, n)| *n)
            .sum()
    }

    pub fn total(&self) -> u32 {
        self.systems.iter().map(|(_, n)| *n).sum()
    }

    pub fn label(&self) -> String {
        self.systems
            .iter()
            .map(|(s, n)| format!("{} x{}", s.label(), n))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub trait TunerBackend: Send + Sync {
    fn kind(&self) -> &'static str;
    fn describe(&self) -> Result<FrontendCaps, TunerError>;
    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError>;
    fn stream_url(&self, tune: &Tune, pids: &[u16]) -> String;

    fn lineup(&self) -> Result<Option<Vec<book::Service>>, TunerError> {
        Ok(None)
    }

    fn frontends(&self) -> Result<Vec<status::FrontendStatus>, TunerError> {
        Ok(Vec::new())
    }

    fn channel_url(&self, service: &book::Service) -> Option<String> {
        if let Some(u) = &service.url {
            return Some(u.clone());
        }
        service
            .tune
            .as_ref()
            .map(|t| self.stream_url(t, &service.pids))
    }

    fn rescan(&self) -> Result<String, TunerError> {
        Err(TunerError::Refused(
            "this tuner has no scan of its own".into(),
        ))
    }
}
