use std::fmt;

pub const MAX_REQUEST_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Check,
    Upgrade,
    Reboot,
    SecurityOn,
    SecurityOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLong,
    MissingNewline,
    Unknown,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Empty => "empty request",
            Refusal::TooLong => "request too long",
            Refusal::MissingNewline => "request has no newline at the end",
            Refusal::Unknown => "request is not one of the allowed words",
        })
    }
}

impl Request {
    pub const ALL: [Request; 5] = [
        Request::Check,
        Request::Upgrade,
        Request::Reboot,
        Request::SecurityOn,
        Request::SecurityOff,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Request::Check => "check",
            Request::Upgrade => "upgrade",
            Request::Reboot => "reboot",
            Request::SecurityOn => "security-on",
            Request::SecurityOff => "security-off",
        }
    }

    pub fn line(self) -> String {
        format!("{}\n", self.word())
    }

    pub fn parse(bytes: &[u8]) -> Result<Request, Refusal> {
        if bytes.is_empty() {
            return Err(Refusal::Empty);
        }
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(Refusal::TooLong);
        }
        let Some(word) = bytes.strip_suffix(b"\n") else {
            return Err(Refusal::MissingNewline);
        };
        Request::ALL
            .into_iter()
            .find(|r| r.word().as_bytes() == word)
            .ok_or(Refusal::Unknown)
    }
}
