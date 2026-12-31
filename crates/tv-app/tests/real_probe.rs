use std::time::Duration;

use tv_providers::tuner::book::ChannelBook;
use tv_providers::tuner::guide::{GuideBuilder, listen};
use tv_providers::tuner::provider::build_backend;

#[test]
#[ignore]
fn one_real_listen() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").unwrap();
    let book = ChannelBook::load(std::path::Path::new(&scan));
    let t = book.services[0].tune.clone().unwrap();
    println!("tune {}", t.describe());
    let backend = build_backend("satip", &addr, &Default::default()).unwrap();
    let mut b = GuideBuilder::new(&["eng"]);
    let r = listen(
        &*backend,
        &t,
        Duration::from_secs(40),
        &mut b,
        &tv_providers::tuner::scan::WallClock::new(),
    );
    println!("result {r:?}, entries {}, utc {:?}", b.len(), b.utc_now);
}
