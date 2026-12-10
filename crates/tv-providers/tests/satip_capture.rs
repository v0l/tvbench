#![cfg(feature = "tuner")]

use tv_providers::tuner::guide::GuideBuilder;
use tv_providers::tuner::mpegts::{
    PACKET, SectionReader, parse_nit, parse_pat, parse_sdt, table_id,
};

const CAPTURE: &[u8] = include_bytes!("fixtures/satip/astra_10847_v_tables.ts");

struct Tables {
    pat_programs: usize,
    names: Vec<String>,
    network: String,
    transports: usize,
    guide_events: usize,
}

fn read(capture: &[u8]) -> Tables {
    let mut reader = SectionReader::new();
    let mut guide = GuideBuilder::new(&["eng"]);
    let mut t = Tables {
        pat_programs: 0,
        names: Vec::new(),
        network: String::new(),
        transports: 0,
        guide_events: 0,
    };
    for p in capture.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            match table_id(&sec) {
                Some(0x00) => {
                    if let Some(pat) = parse_pat(&sec) {
                        t.pat_programs = pat.programs.len();
                    }
                }
                Some(0x42) => {
                    if let Some(sdt) = parse_sdt(&sec) {
                        for s in sdt.services {
                            if !t.names.contains(&s.name) {
                                t.names.push(s.name);
                            }
                        }
                    }
                }
                Some(0x40) => {
                    if let Some(nit) = parse_nit(&sec)
                        && nit.transports.len() > t.transports
                    {
                        t.network = nit.name;
                        t.transports = nit.transports.len();
                    }
                }
                _ => guide.push_section(&sec),
            }
        }
    }
    t.guide_events = guide.len();
    t
}

#[test]
fn a_real_astra_28_2e_capture_parses_pat_sdt_nit_and_eit() {
    let t = read(CAPTURE);
    assert_eq!(t.pat_programs, 12);
    for name in ["BBC One NI HD", "CBBC HD", "BBC Two HD", "BBC R Scot"] {
        assert!(t.names.iter().any(|n| n == name), "missing {name}");
    }
    assert!(t.transports > 20, "{}", t.transports);
    assert!(!t.network.is_empty());
    assert!(t.guide_events > 10, "{}", t.guide_events);
}

#[test]
fn a_corrupted_capture_loses_the_table_it_damaged() {
    let mut bad = CAPTURE.to_vec();
    let first_pat = bad
        .chunks(PACKET)
        .position(|p| p[1] & 0x1F == 0 && p[2] == 0 && p[1] & 0x40 != 0)
        .unwrap();
    let at = first_pat * PACKET + 12;
    bad[at] ^= 0xFF;
    let mut sections = 0;
    let mut reader = SectionReader::new();
    for p in bad.chunks(PACKET).skip(first_pat).take(1) {
        for (_, s) in reader.push(p) {
            if parse_pat(&s).is_some() {
                sections += 1;
            }
        }
    }
    assert_eq!(sections, 0);
}

#[test]
fn the_real_capture_gives_bouquets_numbers_providers_and_hd_flags() {
    use tv_providers::tuner::mpegts::{is_hd, parse_bat};
    let mut reader = SectionReader::new();
    let mut bouquets = std::collections::BTreeSet::new();
    let mut numbered = 0;
    let mut listed = 0;
    let mut providers = std::collections::BTreeSet::new();
    let mut hd = Vec::new();
    for p in CAPTURE.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            if let Some(b) = parse_bat(&sec) {
                bouquets.insert(b.name.clone());
                for t in &b.transports {
                    numbered += t.numbers.len() + t.lcn.len();
                    listed += t.services.len();
                }
            }
            if let Some(sdt) = parse_sdt(&sec) {
                for s in sdt.services {
                    providers.insert(s.provider.clone());
                    if is_hd(s.service_type) {
                        hd.push(s.name);
                    }
                }
            }
        }
    }
    assert!(bouquets.iter().any(|n| n.starts_with("BSkyB Bouquet")), "{bouquets:?}");
    assert!(numbered > 50, "{numbered}");
    assert!(listed > 50, "{listed}");
    assert!(providers.iter().any(|p| !p.is_empty()), "{providers:?}");
    assert!(hd.iter().any(|n| n == "BBC Two HD"), "{hd:?}");
}

#[test]
fn the_real_present_following_capture_has_titles_but_no_extended_text_genre_or_crid() {
    use tv_providers::tuner::mpegts::parse_eit;
    let mut reader = SectionReader::new();
    let (mut long, mut genre, mut crid, mut titled) = (0, 0, 0, 0);
    for p in CAPTURE.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            if let Some(eit) = parse_eit(&sec) {
                for e in eit.events {
                    titled += !e.texts.is_empty() as usize;
                    long += e.extended.iter().filter(|(_, t)| t.len() > 40).count();
                    genre += e.content.is_some() as usize;
                    crid += (e.crid_episode.is_some() || e.crid_series.is_some()) as usize;
                }
            }
        }
    }
    println!("events {titled} long {long} genre {genre} crid {crid}");
    assert!(titled > 100, "{titled}");
    assert_eq!((long, genre, crid), (0, 0, 0));
}

#[test]
fn the_trimmed_sky_capture_gives_provider_bouquets_numbers_and_hd_flags() {
    use tv_providers::tuner::mpegts::{is_hd, parse_bat};
    let data = include_bytes!("fixtures/satip/sky_28e_sdt_bat.ts");
    let mut reader = SectionReader::new();
    let (mut bats, mut sdts) = (0, 0);
    let mut provider = String::new();
    let mut hd = 0;
    let mut numbered = std::collections::BTreeSet::new();
    for p in data.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            if let Some(b) = parse_bat(&sec) {
                bats += 1;
                assert!(b.name.starts_with("BSkyB Bouquet"), "{}", b.name);
                for t in &b.transports {
                    numbered.extend(t.numbers.iter().map(|(_, _, n)| *n));
                }
            }
            if let Some(s) = parse_sdt(&sec) {
                sdts += 1;
                for svc in s.services {
                    provider = svc.provider.clone();
                    hd += is_hd(svc.service_type) as usize;
                }
            }
        }
    }
    assert!(bats >= 10, "{bats}");
    assert!(sdts >= 1);
    assert_eq!(provider, "BSkyB");
    assert!(hd >= 3, "{hd}");
    assert!(numbered.iter().any(|n| (100..200).contains(n)), "{numbered:?}");
}

#[test]
fn the_trimmed_present_following_capture_parses_with_invented_text_and_no_genre() {
    use tv_providers::tuner::mpegts::parse_eit;
    let data = include_bytes!("fixtures/satip/sky_28e_eit_pf_invented_text.ts");
    let mut reader = SectionReader::new();
    let mut events = 0;
    for p in data.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            let Some(eit) = parse_eit(&sec) else { continue };
            assert!(eit.present_following());
            for e in eit.events {
                events += 1;
                assert!(e.texts.iter().any(|t| t.text.starts_with("Invented summary")), "{:?}", e.texts);
                assert_eq!(e.content, None);
            }
        }
    }
    assert!(events >= 4, "{events}");
}

#[test]
#[ignore]
fn print_the_first_channels_of_a_live_capture() {
    use tv_providers::tuner::mpegts::parse_bat;
    let Ok(path) = std::env::var("TVBENCH_CAPTURE") else {
        return;
    };
    let data = std::fs::read(path).unwrap();
    let mut reader = SectionReader::new();
    let mut names = std::collections::BTreeMap::new();
    let mut numbers: Vec<(u16, u16)> = Vec::new();
    let mut bouquets: std::collections::BTreeMap<u16, Vec<String>> = Default::default();
    let mut ts = 0;
    for p in data.chunks(PACKET) {
        for (_, sec) in reader.push(p) {
            if let Some(sdt) = parse_sdt(&sec) {
                ts = sdt.ts_id;
                for s in sdt.services {
                    names.insert(s.service_id, (s.name, s.provider));
                }
            }
            if let Some(b) = parse_bat(&sec) {
                for t in b.transports.iter().filter(|t| t.ts_id == ts) {
                    for (sid, _, n) in &t.numbers {
                        if !numbers.iter().any(|(s, _)| s == sid) {
                            numbers.push((*sid, *n));
                        }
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
    numbers.sort_by_key(|(_, n)| *n);
    for (sid, n) in numbers {
        if let Some((name, prov)) = names.get(&sid) {
            println!("LCN {n} {name} [{prov}] {:?}", bouquets.get(&sid));
        }
    }
}
