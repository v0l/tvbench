use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

pub const SNIFF_BYTES: usize = 64;
pub const RANGE_WINDOW: usize = 1 << 20;
const STREAM_KEEP: usize = 64 * 1024;

pub trait Source: Send {
    fn size(&self) -> Option<u64>;
    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String>;
}

pub struct MemSource(pub Vec<u8>);

impl Source for MemSource {
    fn size(&self) -> Option<u64> {
        Some(self.0.len() as u64)
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = start.saturating_add(len).min(self.0.len());
        Ok(self.0[start..end].to_vec())
    }
}

pub struct FileSource {
    file: std::fs::File,
    size: u64,
}

impl FileSource {
    pub fn open(path: &str) -> Result<FileSource, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("cannot open the file: {e}"))?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(FileSource { file, size })
    }
}

impl Source for FileSource {
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        let mut out = vec![0; len.min(self.size.saturating_sub(offset) as usize)];
        self.file.read_exact(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

pub struct StreamSource {
    reader: Box<dyn Read + Send>,
    window: Vec<u8>,
    window_start: u64,
    size: Option<u64>,
    eof: bool,
}

impl StreamSource {
    pub fn new(reader: Box<dyn Read + Send>, size: Option<u64>) -> StreamSource {
        StreamSource {
            reader,
            window: Vec::new(),
            window_start: 0,
            size,
            eof: false,
        }
    }
}

impl Source for StreamSource {
    fn size(&self) -> Option<u64> {
        self.size
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if offset < self.window_start {
            return Err("this stream cannot be read backwards, it is live".into());
        }
        let want_end = offset.saturating_add(len as u64);
        let mut chunk = [0u8; 16 * 1024];
        while !self.eof && self.window_start + (self.window.len() as u64) < want_end {
            let n = self.reader.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                self.eof = true;
            } else {
                self.window.extend_from_slice(&chunk[..n]);
                if self.window_start + (self.window.len() as u64) <= offset {
                    self.window_start += self.window.len() as u64;
                    self.window.clear();
                }
            }
        }
        let from = ((offset - self.window_start) as usize).min(self.window.len());
        let to = (from + len).min(self.window.len());
        let out = self.window[from..to].to_vec();
        if from > STREAM_KEEP {
            let drop = from - STREAM_KEEP;
            self.window.drain(..drop);
            self.window_start += drop as u64;
        }
        Ok(out)
    }
}

pub struct RangeSource {
    agent: ureq::Agent,
    url: String,
    size: u64,
    window: Vec<u8>,
    window_start: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct HttpLimits {
    pub connect: Duration,
    pub response: Duration,
    pub stall: Duration,
}

impl Default for HttpLimits {
    fn default() -> HttpLimits {
        HttpLimits {
            connect: Duration::from_secs(6),
            response: Duration::from_secs(12),
            stall: Duration::from_secs(20),
        }
    }
}

fn agent(limits: HttpLimits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(limits.connect))
        .timeout_recv_response(Some(limits.response))
        .timeout_per_read(Some(limits.stall))
        .http_status_as_error(false)
        .build()
        .into()
}

fn total_from_content_range(value: &str) -> Option<u64> {
    value.rsplit('/').next()?.trim().parse().ok()
}

pub fn open_http(url: &str) -> Result<Box<dyn Source>, String> {
    open_http_with(url, HttpLimits::default())
}

pub fn open_http_with(url: &str, limits: HttpLimits) -> Result<Box<dyn Source>, String> {
    let agent = agent(limits);
    let resp = agent
        .get(url)
        .header("Range", format!("bytes=0-{}", RANGE_WINDOW - 1))
        .call()
        .map_err(|e| format!("cannot reach the server: {e}"))?;
    let status = resp.status().as_u16();
    if status == 206 {
        let size = resp
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(total_from_content_range);
        let mut body = resp.into_body();
        let first = body
            .with_config()
            .limit(RANGE_WINDOW as u64)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        if let Some(size) = size {
            return Ok(Box::new(RangeSource {
                agent,
                url: url.to_string(),
                size,
                window: first,
                window_start: 0,
            }));
        }
    } else if status == 200 {
        let reader = resp
            .into_body()
            .into_with_config()
            .limit(u64::MAX)
            .reader();
        return Ok(Box::new(StreamSource::new(Box::new(reader), None)));
    } else {
        return Err(format!("the server answered {status}"));
    }
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("cannot reach the server: {e}"))?;
    let reader = resp
        .into_body()
        .into_with_config()
        .limit(u64::MAX)
        .reader();
    Ok(Box::new(StreamSource::new(Box::new(reader), None)))
}

impl Source for RangeSource {
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if offset >= self.size {
            return Ok(Vec::new());
        }
        let end = (offset + len as u64).min(self.size);
        let have_end = self.window_start + self.window.len() as u64;
        if offset < self.window_start || end > have_end {
            let fetch_len = (end - offset).max(RANGE_WINDOW as u64).min(self.size - offset);
            let last = offset + fetch_len - 1;
            let mut resp = self
                .agent
                .get(&self.url)
                .header("Range", format!("bytes={offset}-{last}"))
                .call()
                .map_err(|e| format!("range request failed: {e}"))?;
            if resp.status().as_u16() != 206 {
                return Err(format!("range request answered {}", resp.status().as_u16()));
            }
            self.window = resp
                .body_mut()
                .with_config()
                .limit(fetch_len)
                .read_to_vec()
                .map_err(|e| e.to_string())?;
            self.window_start = offset;
        }
        let from = (offset - self.window_start) as usize;
        let to = ((end - self.window_start) as usize).min(self.window.len());
        Ok(self.window[from.min(to)..to].to_vec())
    }
}

pub fn open_source(url: &str) -> Result<Box<dyn Source>, String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return open_http(url);
    }
    let path = url.strip_prefix("file://").unwrap_or(url);
    Ok(Box::new(FileSource::open(path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_source_serves_the_head_again_and_then_moves_on() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut s = StreamSource::new(Box::new(std::io::Cursor::new(data.clone())), None);
        assert_eq!(s.read_at(0, 16).unwrap(), data[..16]);
        assert_eq!(s.read_at(0, 24_000).unwrap(), data[..24_000]);
        assert_eq!(s.read_at(100_000, 5_000).unwrap(), data[100_000..105_000]);
        assert!(s.read_at(0, 16).is_err());
        assert_eq!(s.read_at(199_990, 100).unwrap().len(), 10);
    }

    #[test]
    fn a_memory_source_clamps_at_the_end() {
        let mut s = MemSource(vec![1, 2, 3]);
        assert_eq!(s.read_at(2, 10).unwrap(), vec![3]);
        assert!(s.read_at(9, 10).unwrap().is_empty());
    }

    fn trickle_server(packets: usize, gap: Duration, then_hang: bool) -> String {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut req = [0u8; 2048];
            let _ = conn.read(&mut req);
            let _ = conn.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: video/mp2t\r\n\r\n");
            let mut packet = [0xFFu8; 188];
            packet[0] = 0x47;
            for _ in 0..packets {
                if conn.write_all(&packet).is_err() {
                    return;
                }
                std::thread::sleep(gap);
            }
            if then_hang {
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        format!("http://{addr}/?src=1&freq=10773&pids=0")
    }

    fn limits(stall: Duration) -> HttpLimits {
        HttpLimits {
            connect: Duration::from_secs(2),
            response: Duration::from_secs(2),
            stall,
        }
    }

    #[test]
    fn a_slow_live_stream_keeps_playing_past_the_stall_limit() {
        let stall = Duration::from_millis(200);
        let url = trickle_server(40, Duration::from_millis(15), false);
        let mut s = open_http_with(&url, limits(stall)).unwrap();
        let start = std::time::Instant::now();
        let mut at = 0u64;
        while at < 40 * 188 {
            let got = s.read_at(at, 188).unwrap_or_else(|e| panic!("failed after {:?}: {e}", start.elapsed()));
            assert_eq!(got.len(), 188);
            at += 188;
        }
        assert!(start.elapsed() > stall * 2, "{:?}", start.elapsed());
    }

    #[test]
    fn a_live_stream_that_goes_silent_fails_after_the_stall_limit() {
        let stall = Duration::from_millis(200);
        let url = trickle_server(4, Duration::from_millis(10), true);
        let mut s = open_http_with(&url, limits(stall)).unwrap();
        let start = std::time::Instant::now();
        assert!(s.read_at(0, 188 * 40).is_err());
        assert!(start.elapsed() < stall * 4, "{:?}", start.elapsed());
    }
}
