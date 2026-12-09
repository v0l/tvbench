use std::time::Duration;

fn main() {
    let url = std::env::args().nth(1).unwrap();
    let t = std::time::Instant::now();
    let r = tv_app::scan_probe::probe(&url, Duration::from_secs(8));
    println!("{:?} in {:?}", r.map(|r| r.facts), t.elapsed());
}
