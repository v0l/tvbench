use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgModel};
use tv_core::media::MediaId;
use tv_core::metadata::Mode;
use tv_providers::tuner::mpegts::{
    PACKET, SectionReader, is_hd, parse_bat, parse_sdt, service_kind,
};

#[test]
#[ignore]
fn first_twenty_channels_of_a_live_capture_with_real_logos() {
    let (Ok(capture), Ok(shots)) = (
        std::env::var("TVBENCH_CAPTURE"),
        std::env::var("TVBENCH_SHOTS"),
    ) else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("tvb-proof-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.clone()));
    let config = tv_core::store::config_store(&dir).unwrap();
    let library = tv_core::store::library_store(&dir).unwrap();
    tv_core::metadata::enricher::set_mode(&config, "sat", Mode::Tmdb).unwrap();

    let data = std::fs::read(capture).unwrap();
    let mut reader = SectionReader::new();
    let mut names = std::collections::BTreeMap::new();
    let mut numbers: std::collections::BTreeMap<u16, u16> = Default::default();
    let mut bouquets: std::collections::BTreeMap<u16, Vec<String>> = Default::default();
    let mut ts = 0;
    for p in data.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            if let Some(sdt) = parse_sdt(&sec) {
                ts = sdt.ts_id;
                for s in sdt.services {
                    names.insert(
                        s.service_id,
                        (
                            s.name,
                            is_hd(s.service_type),
                            s.scrambled,
                            service_kind(s.service_type),
                        ),
                    );
                }
            }
            if let Some(b) = parse_bat(&sec) {
                for t in b.transports.iter().filter(|t| t.ts_id == ts) {
                    for (sid, _, n) in &t.numbers {
                        numbers.entry(*sid).or_insert(*n);
                    }
                    for (sid, _) in &t.services {
                        let v = bouquets.entry(*sid).or_default();
                        if !v.contains(&b.name) {
                            v.push(b.name.clone());
                        }
                    }
                }
            }
        }
    }
    let mut rows: Vec<(u16, u16)> = numbers
        .into_iter()
        .filter(|(sid, _)| names.contains_key(sid))
        .collect();
    rows.sort_by_key(|(sid, n)| (*n, *sid));
    rows.dedup_by_key(|(_, n)| *n);
    rows.truncate(20);
    let channels: Vec<EpgChannel> = rows
        .iter()
        .map(|(sid, n)| {
            let (name, hd, enc, _) = &names[sid];
            let mut c = EpgChannel::new(MediaId::new("sat", format!("k{sid}")), *n as u32, name);
            c.lcn = Some(*n as u32);
            c.hd = *hd;
            c.encrypted = *enc;
            c.bouquets = bouquets.get(sid).cloned().unwrap_or_default();
            c
        })
        .collect();
    for c in &channels {
        println!(
            "PROOF {} {} hd={} bouquets={:?}",
            c.number, c.name, c.hd, c.bouquets
        );
    }
    let wanted: Vec<String> = channels.iter().map(|c| c.name.clone()).collect();
    let urls = tv_providers::logos::logo_urls(
        &config,
        &library,
        "sat",
        &wanted,
        tv_core::metadata::enricher::system_clock()(),
        &tv_providers::logos::fetch_logo_text,
    );
    let with: Vec<(MediaId, String)> = channels
        .iter()
        .zip(&urls)
        .filter_map(|(c, u)| u.clone().map(|u| (c.id.clone(), u)))
        .collect();
    println!("PROOF logos {} of {}", with.len(), channels.len());
    for (c, u) in channels.iter().zip(&urls) {
        println!("PROOF logo {} -> {:?}", c.name, u);
    }
    let now = 1_800_000_000;
    let mut model = EpgModel::new(channels, now, 3 * 3600);
    model.set_logos(&with);

    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(model);
    a.settle(0.3);
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for _ in 0..400 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if w > 500.0 {
            for down in [true, false] {
                a.input(Event::Key {
                    key: KeyName::Up,
                    down,
                    mods: Mods::default(),
                    repeat: false,
                });
            }
            a.settle(0.1);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&shots).join(format!("proof_first20_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}
