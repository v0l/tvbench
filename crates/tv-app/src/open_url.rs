pub type Opener = fn(&str) -> bool;

pub fn none(_url: &str) -> bool {
    false
}

#[cfg(all(feature = "desktop", target_os = "linux"))]
pub fn system(url: &str) -> bool {
    std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

#[cfg(all(feature = "desktop", target_os = "macos"))]
pub fn system(url: &str) -> bool {
    std::process::Command::new("open").arg(url).spawn().is_ok()
}

#[cfg(all(feature = "desktop", target_os = "windows"))]
pub fn system(url: &str) -> bool {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn()
        .is_ok()
}

#[cfg(not(all(
    feature = "desktop",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
)))]
pub fn system(_url: &str) -> bool {
    false
}
