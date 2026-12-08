#[cfg(any(target_os = "linux", target_os = "macos"))]
mod imp;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    imp::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {}
