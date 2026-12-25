fn main() {
    let r = tv_remote::Remote::start("127.0.0.1:0", None).unwrap();
    println!("port {}", r.port);
    println!("code {}", r.service.code());
    loop {
        for c in r.service.drain() {
            println!("{c:?}");
        }
        r.service.set_status(tv_remote::Status {
            text_entry: false,
            playing: true,
            volume: 35,
            muted: false,
            stats: false,
        });
        std::fs::write("/tmp/remote_code", r.service.code()).ok();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
