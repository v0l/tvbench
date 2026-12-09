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
