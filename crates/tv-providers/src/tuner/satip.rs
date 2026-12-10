use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use roxmltree::Document;

use super::{
    FrontendCaps, Polarisation, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

pub const SSDP_ADDR: &str = "239.255.255.250:1900";
pub const SSDP_TARGET: &str = "urn:ses-com:device:SatIPServer:1";
pub const DEFAULT_RTSP_PORT: u16 = 554;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SsdpReply {
    pub location: String,
    pub usn: String,
    pub server: String,
}

pub fn parse_ssdp_reply(text: &str) -> Option<SsdpReply> {
    let mut lines = text.lines();
    let first = lines.next()?;
    if !first.starts_with("HTTP/1.1 200") && !first.starts_with("NOTIFY") {
        return None;
    }
    let mut location = String::new();
    let mut usn = String::new();
    let mut server = String::new();
    let mut st = String::new();
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim().to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "location" => location = v,
            "usn" => usn = v,
            "server" => server = v,
            "st" | "nt" => st = v,
            _ => {}
        }
    }
    if location.is_empty() || !st.contains("SatIPServer") {
        return None;
    }
    Some(SsdpReply {
        location,
        usn,
        server,
    })
}

pub fn discover(target: &str, wait: Duration) -> Vec<SsdpReply> {
    let Some(addr) = target.to_socket_addrs().ok().and_then(|mut a| a.next()) else {
        return Vec::new();
    };
    let request = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_ADDR}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {SSDP_TARGET}\r\n\r\n"
    );
    let replies = crate::lan::exchange(
        &crate::lan::routes(addr),
        &[request.into_bytes()],
        wait,
        Duration::from_millis(300),
        3,
    );
    let mut found: Vec<SsdpReply> = Vec::new();
    for reply in replies {
        if let Some(r) = parse_ssdp_reply(&String::from_utf8_lossy(&reply.bytes))
            && !found.iter().any(|f| f.location == r.location)
        {
            found.push(r);
        }
    }
    found
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub friendly_name: String,
    pub model: String,
    pub udn: String,
    pub caps: FrontendCaps,
    pub presentation: Option<String>,
}

fn system_of(tag: &str) -> Option<System> {
    match tag.to_ascii_uppercase().as_str() {
        "DVBS" => Some(System::DvbS),
        "DVBS2" => Some(System::DvbS2),
        "DVBT" => Some(System::DvbT),
        "DVBT2" => Some(System::DvbT2),
        "DVBC" | "DVBC2" => Some(System::DvbC),
        _ => None,
    }
}

pub fn parse_caps(text: &str) -> FrontendCaps {
    let mut systems: Vec<(System, u32)> = Vec::new();
    for part in text.split(',') {
        let Some((tag, n)) = part.trim().rsplit_once('-') else {
            continue;
        };
        let (Some(system), Ok(n)) = (system_of(tag), n.trim().parse::<u32>()) else {
            continue;
        };
        match systems.iter_mut().find(|(s, _)| *s == system) {
            Some(e) => e.1 += n,
            None => systems.push((system, n)),
        }
    }
    FrontendCaps { systems }
}

pub fn parse_description(xml: &str) -> Option<Device> {
    let doc = Document::parse(xml).ok()?;
    let text_of = |name: &str| -> String {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == name)
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
            .unwrap_or_default()
    };
    let caps = parse_caps(&text_of("X_SATIPCAP"));
    if caps.systems.is_empty() {
        return None;
    }
    let presentation = Some(text_of("presentationURL")).filter(|p| !p.is_empty());
    Some(Device {
        friendly_name: text_of("friendlyName"),
        model: text_of("modelName"),
        udn: text_of("UDN"),
        caps,
        presentation,
    })
}

fn trim_number(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn query(tune: &Tune, pids: &[u16]) -> String {
    let mut q: Vec<String> = Vec::new();
    let mhz = trim_number(tune.freq_khz as f64 / 1000.0);
    let pid_list = if pids.is_empty() {
        "0".to_string()
    } else {
        pids.iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    match tune.system {
        System::DvbS | System::DvbS2 => {
            q.push(format!("src={}", tune.source.max(1)));
            q.push(format!("freq={mhz}"));
            let pol = match tune.pol.unwrap_or(Polarisation::Horizontal) {
                Polarisation::Horizontal => "h",
                Polarisation::Vertical => "v",
                Polarisation::Left => "l",
                Polarisation::Right => "r",
            };
            q.push(format!("pol={pol}"));
            if tune.system == System::DvbS2 {
                q.push("ro=0.35".into());
            }
            q.push(format!("msys={}", tune.system.key()));
            let mtype = if tune.modulation.is_empty() {
                if tune.system == System::DvbS2 {
                    "8psk"
                } else {
                    "qpsk"
                }
            } else {
                tune.modulation.as_str()
            };
            q.push(format!("mtype={mtype}"));
            if tune.system == System::DvbS2 {
                q.push("plts=on".into());
            }
            q.push(format!("sr={}", tune.symbol_rate));
            if !tune.fec.is_empty() {
                q.push(format!("fec={}", tune.fec.replace('/', "")));
            }
        }
        System::DvbT | System::DvbT2 => {
            q.push(format!("freq={mhz}"));
            if tune.bandwidth_khz > 0 {
                q.push(format!(
                    "bw={}",
                    trim_number(tune.bandwidth_khz as f64 / 1000.0)
                ));
            }
            q.push(format!("msys={}", tune.system.key()));
        }
        System::DvbC => {
            q.push(format!("freq={mhz}"));
            q.push("msys=dvbc".into());
            if !tune.modulation.is_empty() {
                q.push(format!("mtype={}", tune.modulation));
            }
            q.push(format!("sr={}", tune.symbol_rate));
        }
    }
    q.push(format!("pids={pid_list}"));
    format!("?{}", q.join("&"))
}

pub fn parse_tuner_status(text: &str) -> Option<Reading> {
    super::status::parse_tuner_status(text).map(|(_, r)| r)
}

#[derive(Debug)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

struct Rtsp {
    stream: TcpStream,
    base: String,
    cseq: u32,
    session: Option<String>,
}

fn io_at(e: std::io::Error, line: u32) -> TunerError {
    match io_err(e) {
        TunerError::Unreachable(m) => TunerError::Unreachable(format!("{m} (satip line {line})")),
        other => other,
    }
}

fn io_err(e: std::io::Error) -> TunerError {
    match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => TunerError::Timeout,
        _ => TunerError::Unreachable(e.to_string()),
    }
}

impl Rtsp {
    fn connect(addr: SocketAddr, base: String, timeout: Duration) -> Result<Rtsp, TunerError> {
        let stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| io_at(e, line!()))?;
        stream.set_read_timeout(Some(timeout)).map_err(|e| io_at(e, line!()))?;
        stream.set_write_timeout(Some(timeout)).map_err(|e| io_at(e, line!()))?;
        Ok(Rtsp {
            stream,
            base,
            cseq: 0,
            session: None,
        })
    }

    fn call(
        &mut self,
        method: &str,
        url: &str,
        extra: &[(&str, String)],
    ) -> Result<Reply, TunerError> {
        self.cseq += 1;
        let mut req = format!(
            "{method} {url} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: tvbench\r\n",
            self.cseq
        );
        if let Some(s) = &self.session {
            req.push_str(&format!("Session: {s}\r\n"));
        }
        for (k, v) in extra {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        self.stream.write_all(req.as_bytes()).map_err(|e| io_at(e, line!()))?;
        self.read_reply()
    }

    fn read_reply(&mut self) -> Result<Reply, TunerError> {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        let head_end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            if buf.len() > 16 * 1024 {
                return Err(TunerError::Protocol("reply head too long".into()));
            }
            let n = self.stream.read(&mut chunk).map_err(|e| io_at(e, line!()))?;
            if n == 0 {
                return Err(TunerError::Unreachable("connection closed".into()));
            }
            buf.extend_from_slice(&chunk[..n]);
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .ok_or_else(|| TunerError::Protocol("no status line".into()))?;
        let headers: Vec<(String, String)> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        let len: usize = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(0)
            .min(64 * 1024);
        let mut body = buf[head_end + 4..].to_vec();
        while body.len() < len {
            let n = self.stream.read(&mut chunk).map_err(|e| io_at(e, line!()))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        Ok(Reply {
            status,
            headers,
            body: String::from_utf8_lossy(&body).to_string(),
        })
    }
}

fn body_value<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.lines()
        .find_map(|l| l.trim().strip_prefix(key))
        .map(str::trim)
}

pub fn reply_error(proto: &str, status: u16, body: &str, query: &str) -> TunerError {
    let no_more = body_value(body, "No-More:");
    let out_of_range = body_value(body, "Out-of-Range:");
    let mut detail = format!("{proto} {status}");
    if let Some(b) = body.lines().map(str::trim).find(|l| !l.is_empty()) {
        detail.push_str(&format!(", {b}"));
    }
    if !query.is_empty() {
        detail.push_str(&format!(", {query}"));
    }
    let src = query
        .trim_start_matches('?')
        .split('&')
        .find_map(|p| p.strip_prefix("src="))
        .unwrap_or("1");
    let reason = match (status, no_more, out_of_range) {
        (503, Some("pids"), _) => "The box cannot filter that many streams at once".to_string(),
        (503 | 453, _, _) | (404, _, _) => return TunerError::Busy,
        (403, _, Some("src")) => format!("The box does not know satellite input {src}"),
        (403, _, Some("msys")) => "The box has no tuner for this kind of signal".to_string(),
        (403, _, Some("freq")) => "The box cannot tune that frequency".to_string(),
        (403, _, Some(_)) => "The box refused the tune parameters".to_string(),
        (401 | 403, _, None) => "The box denied access".to_string(),
        (454, _, _) => "The box lost the stream session".to_string(),
        (400, _, _) => "The box refused the tune parameters".to_string(),
        (500, _, _) => "The box could not tune its frontend".to_string(),
        _ => "The box refused the request".to_string(),
    };
    TunerError::Rejected {
        reason,
        status: detail,
    }
}

pub fn parse_rtp(packet: &[u8]) -> Option<&[u8]> {
    if packet.len() < 12 || packet[0] >> 6 != 2 {
        return None;
    }
    let csrc = (packet[0] & 0x0F) as usize;
    let mut at = 12 + 4 * csrc;
    if packet[0] & 0x10 != 0 {
        let words = u16::from_be_bytes([*packet.get(at + 2)?, *packet.get(at + 3)?]) as usize;
        at += 4 + 4 * words;
    }
    let mut end = packet.len();
    if packet[0] & 0x20 != 0 {
        end = end.checked_sub(*packet.last()? as usize)?;
    }
    let body = packet.get(at..end)?;
    let aligned = body.len() / 188 * 188;
    Some(&body[..aligned])
}

pub struct SatIpStream {
    rtsp: Rtsp,
    rtp: UdpSocket,
    rtcp: UdpSocket,
    stream_url: String,
    signal: Mutex<Option<Reading>>,
    last_keepalive: Instant,
    keepalive: Duration,
}

impl SatIpStream {
    fn poll_rtcp(&self) {
        let mut buf = [0u8; 1500];
        while let Ok(n) = self.rtcp.recv(&mut buf) {
            if let Some(s) = parse_tuner_status(&String::from_utf8_lossy(&buf[..n])) {
                *self.signal.lock().unwrap() = Some(s);
            }
        }
    }

    fn keep_alive(&mut self) {
        if self.last_keepalive.elapsed() >= self.keepalive {
            let _ = self.rtsp.call("OPTIONS", &self.stream_url.clone(), &[]);
            self.last_keepalive = Instant::now();
        }
    }
}

impl TsStream for SatIpStream {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        self.keep_alive();
        self.rtp
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .map_err(|e| io_at(e, line!()))?;
        let mut buf = [0u8; 2048];
        let deadline = Instant::now() + wait;
        loop {
            match self.rtp.recv(&mut buf) {
                Ok(n) => {
                    self.poll_rtcp();
                    if let Some(ts) = parse_rtp(&buf[..n])
                        && !ts.is_empty()
                    {
                        return Ok(ts.to_vec());
                    }
                    if Instant::now() >= deadline {
                        return Err(TunerError::Timeout);
                    }
                }
                Err(e) => {
                    self.poll_rtcp();
                    return Err(io_err(e));
                }
            }
        }
    }

    fn signal(&self) -> Option<Reading> {
        *self.signal.lock().unwrap()
    }

    fn add_pids(&mut self, pids: &[u16]) -> bool {
        let list: Vec<String> = pids.iter().map(|p| p.to_string()).collect();
        let url = format!("{}?addpids={}", self.stream_url, list.join(","));
        matches!(self.rtsp.call("PLAY", &url, &[]), Ok(r) if r.status == 200)
    }
}

impl Drop for SatIpStream {
    fn drop(&mut self) {
        let url = self.stream_url.clone();
        match self.rtsp.call("TEARDOWN", &url, &[]) {
            Ok(_) => log::info!("sat>ip session released"),
            Err(e) => log::warn!("sat>ip release failed: {e}"),
        }
    }
}

pub const DEFAULT_TIMEOUT_SECS: u64 = 5;

pub struct SatIp {
    host: String,
    port: u16,
    http_port: Option<u16>,
    timeout: Duration,
    frontends: Option<FrontendCaps>,
    source: u8,
}

impl SatIp {
    pub fn new(host: &str, port: u16) -> SatIp {
        SatIp {
            host: host.to_string(),
            port,
            http_port: None,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            frontends: None,
            source: 1,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> SatIp {
        self.timeout = timeout;
        self
    }

    pub fn with_frontends(mut self, caps: FrontendCaps) -> SatIp {
        self.frontends = Some(caps);
        self
    }

    pub fn with_source(mut self, source: u8) -> SatIp {
        self.source = source.max(1);
        self
    }

    pub fn with_http_port(mut self, port: u16) -> SatIp {
        self.http_port = Some(port);
        self
    }

    pub fn from_address(address: &str) -> Result<SatIp, TunerError> {
        let t = address.trim();
        let http = t.starts_with("http://") || t.starts_with("https://");
        let t = t
            .trim_start_matches("rtsp://")
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/');
        let t = t.split('/').next().unwrap_or("");
        if t.is_empty() {
            return Err(TunerError::Protocol("no address".into()));
        }
        match t.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => {
                let port = p.parse::<u16>().unwrap_or(DEFAULT_RTSP_PORT);
                if http {
                    Ok(SatIp::new(h, DEFAULT_RTSP_PORT).with_http_port(port))
                } else {
                    Ok(SatIp::new(h, port))
                }
            }
            _ => Ok(SatIp::new(t, DEFAULT_RTSP_PORT)),
        }
    }

    fn base(&self) -> String {
        format!("rtsp://{}:{}", self.host, self.port)
    }

    fn addr(&self) -> Result<SocketAddr, TunerError> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|e| TunerError::Unreachable(e.to_string()))?
            .next()
            .ok_or_else(|| TunerError::Unreachable("name not found".into()))
    }

    pub fn description_url(&self) -> String {
        format!(
            "http://{}:{}/desc.xml",
            self.host,
            self.http_port.unwrap_or(8000)
        )
    }

    fn fetch(&self, url: &str) -> Result<String, TunerError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .build()
            .into();
        let mut resp = agent
            .get(url)
            .call()
            .map_err(|e| TunerError::Unreachable(tv_core::redact::hide_urls(&e.to_string())))?;
        resp.body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| TunerError::Unreachable(e.to_string()))
    }

    pub fn state_url(&self) -> String {
        format!(
            "http://{}:{}/state.json",
            self.host,
            self.http_port.unwrap_or(8000)
        )
    }
}

fn client_ports() -> Result<(UdpSocket, UdpSocket), TunerError> {
    for _ in 0..50 {
        let rtp = UdpSocket::bind("0.0.0.0:0").map_err(|e| io_at(e, line!()))?;
        let port = rtp.local_addr().map_err(|e| io_at(e, line!()))?.port();
        if port % 2 != 0 || port == u16::MAX {
            continue;
        }
        if let Ok(rtcp) = UdpSocket::bind(("0.0.0.0", port + 1)) {
            rtcp.set_nonblocking(true).map_err(|e| io_at(e, line!()))?;
            return Ok((rtp, rtcp));
        }
    }
    Err(TunerError::Unreachable("no free UDP port pair".into()))
}

fn session_id(header: &str) -> (String, Duration) {
    let mut parts = header.split(';');
    let id = parts.next().unwrap_or("").trim().to_string();
    let timeout = parts
        .filter_map(|p| p.trim().strip_prefix("timeout="))
        .filter_map(|t| t.parse::<u64>().ok())
        .next()
        .unwrap_or(60);
    (id, Duration::from_secs(timeout))
}

impl TunerBackend for SatIp {
    fn kind(&self) -> &'static str {
        "satip"
    }

    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        if let Some(c) = &self.frontends {
            return Ok(c.clone());
        }
        let xml = self.fetch(&self.description_url())?;
        parse_description(&xml)
            .map(|d| d.caps)
            .ok_or_else(|| TunerError::Protocol("not a SAT>IP description".into()))
    }

    fn frontends(&self) -> Result<Vec<super::status::FrontendStatus>, TunerError> {
        let text = self.fetch(&self.state_url())?;
        super::status::parse_minisatip_state(&text)
            .ok_or_else(|| TunerError::Protocol("no frontend status page".into()))
    }

    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        let started = Instant::now();
        let opened = self.open_session(tune, pids);
        match &opened {
            Ok(s) => log::info!(
                "sat>ip {} tuned {} MHz in {} ms, signal {:?}",
                self.host,
                tune.freq_khz / 1000,
                started.elapsed().as_millis(),
                s.signal()
            ),
            Err(e) => log::warn!("sat>ip {} tune {} MHz failed: {e}", self.host, tune.freq_khz / 1000),
        }
        log::debug!("sat>ip tune {:?} pids {pids:?}", tune);
        opened
    }

    fn stream_url(&self, tune: &Tune, pids: &[u16]) -> String {
        let mut t = tune.clone();
        t.source = self.source;
        match self.http_port {
            Some(p) => format!("http://{}:{}/{}", self.host, p, query(&t, pids)),
            None => format!("{}/{}", self.base(), query(&t, pids)),
        }
    }
}

impl SatIp {
    fn open_session(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        if let Some(port) = self.http_port {
            return self.open_http(port, tune, pids);
        }
        let (rtp, rtcp) = client_ports()?;
        let port = rtp.local_addr().map_err(|e| io_at(e, line!()))?.port();
        let mut rtsp = Rtsp::connect(self.addr()?, self.base(), self.timeout)?;
        let mut t = tune.clone();
        t.source = self.source;
        let url = format!("{}/{}", rtsp.base, query(&t, pids));
        let setup = rtsp.call(
            "SETUP",
            &url,
            &[(
                "Transport",
                format!("RTP/AVP;unicast;client_port={}-{}", port, port + 1),
            )],
        )?;
        if setup.status != 200 {
            return Err(reply_error("RTSP", setup.status, &setup.body, &query(&t, pids)));
        }
        let (session, timeout) = setup
            .header("Session")
            .map(session_id)
            .ok_or_else(|| TunerError::Protocol("no Session header".into()))?;
        let stream_id = setup
            .header("com.ses.streamID")
            .ok_or_else(|| TunerError::Protocol("no stream id".into()))?
            .to_string();
        rtsp.session = Some(session);
        let stream_url = format!("{}/stream={}", rtsp.base, stream_id);
        let play = rtsp.call("PLAY", &stream_url, &[])?;
        if play.status != 200 {
            return Err(reply_error("RTSP", play.status, &play.body, &query(&t, pids)));
        }
        let initial = play.header("RTP-Info").and_then(parse_tuner_status);
        let _ = play.body;
        Ok(Box::new(SatIpStream {
            rtsp,
            rtp,
            rtcp,
            stream_url,
            signal: Mutex::new(initial),
            last_keepalive: Instant::now(),
            keepalive: (timeout / 2).max(Duration::from_secs(1)),
        }))
    }
}

pub struct HttpStream {
    conn: TcpStream,
    pending: Vec<u8>,
    state_url: String,
    freq_khz: u32,
    polled: Instant,
    reading: Mutex<Option<Reading>>,
}

impl TsStream for HttpStream {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        self.conn
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .map_err(|e| io_at(e, line!()))?;
        let mut buf = [0u8; 188 * 56];
        self.refresh();
        let n = self.conn.read(&mut buf).map_err(|e| io_at(e, line!()))?;
        if n == 0 {
            return Err(TunerError::Unreachable("stream closed".into()));
        }
        self.pending.extend_from_slice(&buf[..n]);
        let whole = self.pending.len() / 188 * 188;
        let out: Vec<u8> = self.pending.drain(..whole).collect();
        if out.is_empty() {
            return Err(TunerError::Timeout);
        }
        Ok(out)
    }

    fn signal(&self) -> Option<Reading> {
        *self.reading.lock().unwrap()
    }
}

impl HttpStream {
    fn refresh(&mut self) {
        if self.polled.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.polled = Instant::now();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(800)))
            .build()
            .into();
        let Ok(mut r) = agent.get(&self.state_url).call() else {
            return;
        };
        let Ok(text) = r
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_string()
        else {
            return;
        };
        let Some(fe) = super::status::parse_minisatip_state(&text) else {
            return;
        };
        if let Some(f) = fe
            .iter()
            .find(|f| f.in_use && f.freq_khz / 1000 == self.freq_khz / 1000)
        {
            *self.reading.lock().unwrap() = Some(f.reading);
        }
    }
}

impl SatIp {
    fn open_http(
        &self,
        port: u16,
        tune: &Tune,
        pids: &[u16],
    ) -> Result<Box<dyn TsStream>, TunerError> {
        let addr = (self.host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| TunerError::Unreachable(e.to_string()))?
            .next()
            .ok_or_else(|| TunerError::Unreachable("name not found".into()))?;
        let mut conn = TcpStream::connect_timeout(&addr, self.timeout).map_err(|e| io_at(e, line!()))?;
        conn.set_read_timeout(Some(self.timeout)).map_err(|e| io_at(e, line!()))?;
        let mut t = tune.clone();
        t.source = self.source;
        let req = format!(
            "GET /{} HTTP/1.0\r\nHost: {}:{}\r\nUser-Agent: tvbench\r\n\r\n",
            query(&t, pids),
            self.host,
            port
        );
        conn.write_all(req.as_bytes()).map_err(|e| io_at(e, line!()))?;
        let mut head = Vec::new();
        let mut chunk = [0u8; 1024];
        let end = loop {
            if let Some(i) = head.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            if head.len() > 16 * 1024 {
                return Err(TunerError::Protocol("reply head too long".into()));
            }
            let n = conn.read(&mut chunk).map_err(|e| io_at(e, line!()))?;
            if n == 0 {
                return Err(TunerError::Unreachable("connection closed".into()));
            }
            head.extend_from_slice(&chunk[..n]);
        };
        let text = String::from_utf8_lossy(&head[..end]).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .ok_or_else(|| TunerError::Protocol("no status line".into()))?;
        if status != 200 {
            let body = String::from_utf8_lossy(&head[end + 4..]).to_string();
            return Err(reply_error("HTTP", status, &body, &query(&t, pids)));
        }
        Ok(Box::new(HttpStream {
            conn,
            pending: head[end + 4..].to_vec(),
            state_url: self.state_url(),
            freq_khz: tune.freq_khz,
            polled: Instant::now() - Duration::from_secs(2),
            reading: Mutex::new(None),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &str = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: http://192.168.1.50:8000/desc.xml\r\nSERVER: Linux/1.0 UPnP/1.1 minisatip/1.3\r\nST: urn:ses-com:device:SatIPServer:1\r\nUSN: uuid:11223344-0000-0000-0000-aabbccddeeff::urn:ses-com:device:SatIPServer:1\r\nBOOTID.UPNP.ORG: 1\r\n\r\n";

    const DESC: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0" xmlns:satip="urn:ses-com:satip">
<device><deviceType>urn:ses-com:device:SatIPServer:1</deviceType>
<friendlyName>Living room SAT>IP</friendlyName><modelName>minisatip</modelName>
<UDN>uuid:11223344-0000-0000-0000-aabbccddeeff</UDN>
<satip:X_SATIPCAP xmlns:satip="urn:ses-com:satip">DVBS2-4,DVBT-2,DVBT2-2,DVBC-1</satip:X_SATIPCAP>
<presentationURL>http://192.168.1.50:8000/</presentationURL></device></root>"#;

    #[test]
    fn an_ssdp_reply_gives_the_description_address() {
        let r = parse_ssdp_reply(REPLY).unwrap();
        assert_eq!(r.location, "http://192.168.1.50:8000/desc.xml");
        assert!(r.server.contains("minisatip"));
        assert_eq!(
            parse_ssdp_reply("HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\nLOCATION: x\r\n\r\n"),
            None
        );
        assert_eq!(parse_ssdp_reply("garbage"), None);
    }

    #[test]
    fn the_real_minisatip_description_gives_two_dvbs2_frontends() {
        let d = parse_description(include_str!(
            "../../tests/fixtures/satip/minisatip_desc.xml"
        ))
        .unwrap();
        assert_eq!(d.friendly_name, "minisatip");
        assert_eq!(d.caps.count(System::DvbS2), 2);
        assert_eq!(d.caps.total(), 2);
        assert_eq!(d.presentation.as_deref(), Some("http://10.100.2.228:8875/"));
    }

    #[test]
    fn a_description_gives_frontend_counts_per_system() {
        let d = parse_description(DESC).unwrap();
        assert_eq!(d.friendly_name, "Living room SAT>IP");
        assert_eq!(d.caps.count(System::DvbS2), 4);
        assert_eq!(d.caps.count(System::DvbT), 2);
        assert_eq!(d.caps.count(System::DvbT2), 2);
        assert_eq!(d.caps.count(System::DvbC), 1);
        assert_eq!(d.caps.total(), 9);
        assert_eq!(parse_description("<root/>"), None);
        assert_eq!(parse_description("not xml"), None);
    }

    #[test]
    fn satellite_query_matches_the_satip_spec() {
        let mut t = Tune::satellite(10_847_000, Polarisation::Horizontal, 22_000, true);
        t.fec = "3/4".into();
        assert_eq!(
            query(&t, &[0, 17, 18, 5300]),
            "?src=1&freq=10847&pol=h&ro=0.35&msys=dvbs2&mtype=8psk&plts=on&sr=22000&fec=34&pids=0,17,18,5300"
        );
        let t = Tune::satellite(11_836_500, Polarisation::Vertical, 27_500, false);
        assert_eq!(
            query(&t, &[]),
            "?src=1&freq=11836.5&pol=v&msys=dvbs&mtype=qpsk&sr=27500&pids=0"
        );
    }

    #[test]
    fn terrestrial_and_cable_queries() {
        let t = Tune::terrestrial(562_000, 8000, false);
        assert_eq!(query(&t, &[0, 17]), "?freq=562&bw=8&msys=dvbt&pids=0,17");
        let t = Tune::terrestrial(474_000, 8000, true);
        assert_eq!(query(&t, &[0]), "?freq=474&bw=8&msys=dvbt2&pids=0");
        let t = Tune::cable(330_000, 6900, "64qam");
        assert_eq!(
            query(&t, &[0]),
            "?freq=330&msys=dvbc&mtype=64qam&sr=6900&pids=0"
        );
    }

    #[test]
    fn tuner_status_gives_strength_and_quality_percent() {
        let s = parse_tuner_status(
            "ver=1.0;src=1;tuner=1,240,1,15,10847.000,h,dvbs2,8psk,on,0.35,22000,34;pids=0",
        )
        .unwrap();
        assert!(s.locked);
        assert_eq!(s.strength, 94);
        assert_eq!(s.quality, 100);
        let s = parse_tuner_status("tuner=2,0,0,0,10847").unwrap();
        assert!(!s.locked);
        assert_eq!(parse_tuner_status("nothing"), None);
    }

    #[test]
    fn minisatip_error_replies_name_the_cause() {
        let q = "?src=2&freq=10714&pol=h&msys=dvbs&mtype=qpsk&sr=22000&pids=0,16,17";
        let e = reply_error("HTTP", 403, "Out-of-Range: src\r\n", q);
        assert_eq!(e.plain(), "The box does not know satellite input 2");
        assert_eq!(
            e.technical().unwrap(),
            format!("HTTP 403, Out-of-Range: src, {q}")
        );
        assert_eq!(
            reply_error("RTSP", 403, "Out-of-Range: msys", q).plain(),
            "The box has no tuner for this kind of signal"
        );
        assert_eq!(
            reply_error("RTSP", 503, "No-More: pids", q).plain(),
            "The box cannot filter that many streams at once"
        );
        assert_eq!(reply_error("HTTP", 503, "No-More: frontends", q), TunerError::Busy);
        assert_eq!(reply_error("RTSP", 453, "", q), TunerError::Busy);
        assert_eq!(reply_error("HTTP", 404, "", q), TunerError::Busy);
        let bad = reply_error("RTSP", 400, "", q);
        assert_eq!(bad.plain(), "The box refused the tune parameters");
        assert!(bad.to_string().contains(q), "{bad}");
        assert_eq!(reply_error("RTSP", 401, "", "").plain(), "The box denied access");
        assert_eq!(reply_error("RTSP", 454, "", "").plain(), "The box lost the stream session");
    }

    #[test]
    fn rtp_payload_is_the_whole_transport_packets() {
        let mut p = vec![0x80, 33, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        p.extend(std::iter::repeat_n(0x47, 188 * 2 + 5));
        assert_eq!(parse_rtp(&p).unwrap().len(), 376);
        assert_eq!(parse_rtp(&p[..8]), None);
        let mut x = vec![
            0x90, 33, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 3, 4,
        ];
        x.extend(std::iter::repeat_n(0x47, 188));
        assert_eq!(parse_rtp(&x).unwrap().len(), 188);
    }

    #[test]
    fn an_address_with_or_without_a_port_is_understood() {
        assert_eq!(SatIp::from_address("192.168.1.50").unwrap().port, 554);
        assert_eq!(SatIp::from_address("rtsp://box:8554/").unwrap().port, 8554);
        let m = SatIp::from_address("http://10.100.2.228:8875").unwrap();
        assert_eq!(m.port, 554);
        assert_eq!(m.description_url(), "http://10.100.2.228:8875/desc.xml");
        assert!(SatIp::from_address("").is_err());
    }
}
