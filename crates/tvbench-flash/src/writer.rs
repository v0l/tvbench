#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
use nix::fcntl::{PosixFadviseAdvice, posix_fadvise};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;

pub const CHUNK_BYTES: usize = 4 * 1024 * 1024;
const SYNC_EVERY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum FlashError {
    Io(io::Error),
    ImageTooLarge { image: u64, target: u64 },
    EmptyImage,
    Mismatch { written: String, read_back: String },
}

impl std::fmt::Display for FlashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FlashError::Io(err) => write!(f, "io error: {err}"),
            FlashError::ImageTooLarge { image, target } => {
                write!(f, "image is {image} bytes but the target holds {target}")
            }
            FlashError::EmptyImage => write!(f, "image is empty"),
            FlashError::Mismatch { written, read_back } => {
                write!(
                    f,
                    "verify failed: image sha256 {written}, read back {read_back}"
                )
            }
        }
    }
}

impl std::error::Error for FlashError {}

impl From<io::Error> for FlashError {
    fn from(err: io::Error) -> Self {
        FlashError::Io(err)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub bytes_per_second: f64,
}

#[derive(Debug, Clone)]
pub struct Written {
    pub length: u64,
    pub sha256: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn target_size(target: &File) -> io::Result<u64> {
    let mut handle = target.try_clone()?;
    handle.seek(SeekFrom::End(0))
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
fn drop_cache(file: &File) {
    let _ = posix_fadvise(file, 0, 0, PosixFadviseAdvice::POSIX_FADV_DONTNEED);
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd")))]
fn drop_cache(_file: &File) {}

pub fn write_image(
    image: &Path,
    target: &Path,
    mut on_progress: impl FnMut(Progress),
) -> Result<Written, FlashError> {
    let mut source = File::open(image)?;
    let total = source.metadata()?.len();
    if total == 0 {
        return Err(FlashError::EmptyImage);
    }
    let mut sink = OpenOptions::new().write(true).open(target)?;
    let capacity = target_size(&sink)?;
    if total > capacity {
        return Err(FlashError::ImageTooLarge {
            image: total,
            target: capacity,
        });
    }
    sink.seek(SeekFrom::Start(0))?;

    let started = Instant::now();
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK_BYTES];
    let mut done = 0u64;
    let mut since_sync = 0u64;
    while done < total {
        let want = ((total - done) as usize).min(CHUNK_BYTES);
        source.read_exact(&mut buffer[..want])?;
        hasher.update(&buffer[..want]);
        sink.write_all(&buffer[..want])?;
        done += want as u64;
        since_sync += want as u64;
        if since_sync >= SYNC_EVERY_BYTES {
            sink.sync_data()?;
            drop_cache(&sink);
            since_sync = 0;
        }
        let elapsed = started.elapsed().as_secs_f64().max(1e-6);
        on_progress(Progress {
            done,
            total,
            bytes_per_second: done as f64 / elapsed,
        });
    }
    sink.sync_all()?;
    drop_cache(&sink);
    Ok(Written {
        length: total,
        sha256: hex(&hasher.finalize()),
    })
}

pub fn verify(
    target: &Path,
    written: &Written,
    mut on_progress: impl FnMut(Progress),
) -> Result<(), FlashError> {
    let mut reader = File::open(target)?;
    drop_cache(&reader);
    let started = Instant::now();
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK_BYTES];
    let mut done = 0u64;
    while done < written.length {
        let want = ((written.length - done) as usize).min(CHUNK_BYTES);
        reader.read_exact(&mut buffer[..want])?;
        hasher.update(&buffer[..want]);
        done += want as u64;
        drop_cache(&reader);
        let elapsed = started.elapsed().as_secs_f64().max(1e-6);
        on_progress(Progress {
            done,
            total: written.length,
            bytes_per_second: done as f64 / elapsed,
        });
    }
    let read_back = hex(&hasher.finalize());
    if read_back == written.sha256 {
        Ok(())
    } else {
        Err(FlashError::Mismatch {
            written: written.sha256.clone(),
            read_back,
        })
    }
}
