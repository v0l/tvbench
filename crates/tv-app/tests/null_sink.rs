use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub struct NullSink {
    cli: Child,
    pub name: String,
}

impl NullSink {
    pub fn create(role: &str) -> Option<NullSink> {
        let name = format!("tvb-proof-{role}-{}-sink", std::process::id());
        let cli = Command::new("pw-cli")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut sink = NullSink { cli, name };
        let line = format!(
            "create-node adapter {{ factory.name=support.null-audio-sink node.name={} media.class=Audio/Sink object.linger=false audio.position=[FL FR] }}\n",
            sink.name
        );
        sink.cli.stdin.as_mut()?.write_all(line.as_bytes()).ok()?;
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            let dump = Command::new("pw-dump").output().ok()?;
            if String::from_utf8_lossy(&dump.stdout).contains(&sink.name) {
                return Some(sink);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = self.cli.kill();
        let _ = self.cli.wait();
    }
}
