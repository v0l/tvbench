use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn parse_pw_top(text: &str, name_contains: &str) -> Option<u64> {
    let block_start = text.rmatch_indices("ID  QUANT").next().map(|(i, _)| i)?;
    let block = &text[block_start..];
    block.lines().skip(1).find_map(|line| {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let name = tokens.last()?;
        if tokens.len() < 10 || !name.contains(name_contains) {
            return None;
        }
        tokens.get(8)?.parse().ok()
    })
}

pub fn read(name_contains: &str) -> Option<u64> {
    let out = Command::new("pw-top")
        .args(["-b", "-n", "2"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    parse_pw_top(&String::from_utf8_lossy(&out.stdout), name_contains)
}

struct Cache {
    at: Option<Instant>,
    value: Option<u64>,
    busy: bool,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    at: None,
    value: None,
    busy: false,
});

pub fn cached(name_contains: &'static str, max_age: Duration) -> Option<u64> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let stale = c.at.is_none_or(|t| t.elapsed() >= max_age);
    if stale && !c.busy {
        c.busy = true;
        std::thread::spawn(move || {
            let v = read(name_contains);
            let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            c.value = v;
            c.at = Some(Instant::now());
            c.busy = false;
        });
    }
    c.value
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "S   ID  QUANT   RATE    WAIT    BUSY   W/Q   B/Q  ERR FORMAT           NAME \nS   35      0      0    ---     ---   ---   ---     0                  alsa_output.usb-Focusrite\nS   35   2048  48000  10.0us   5.0us  0.00  0.00   14                  alsa_output.usb-Focusrite\nR   80   2048  48000   2.0us   1.0us  0.00  0.00    3  S16LE 2 48000    + tvbench\n";

    #[test]
    fn the_error_count_of_our_stream_is_read_from_the_last_block() {
        assert_eq!(parse_pw_top(SAMPLE, "tvbench"), Some(3));
    }

    #[test]
    fn a_stream_that_is_not_listed_reads_nothing() {
        assert_eq!(parse_pw_top(SAMPLE, "nothing"), None);
        assert_eq!(parse_pw_top("", "tvbench"), None);
    }
}
