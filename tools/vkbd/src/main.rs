#[cfg(target_os = "linux")]
mod imp;

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    imp::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("vkbd needs Linux and Wayland");
    std::process::exit(1);
}
