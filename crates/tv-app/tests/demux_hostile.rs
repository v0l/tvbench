#![allow(unsafe_code)]

#[path = "common/demux_build.rs"]
mod demux_build;

use std::alloc::{GlobalAlloc, Layout, System};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use demux_build::{data, el, make_mkv, make_ts, mem, mp4_packets, psi_section, pts_bytes, ts_packets, uint_el};
use tv_app::demux::open_container;
use tv_app::demux::source::StreamSource;

const SINGLE_ALLOCATION_LIMIT: usize = 1 << 30;
const TIME_BOUND: Duration = Duration::from_secs(20);
const RSS_SLACK: i64 = 16 << 20;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = CURRENT.fetch_add(by, Ordering::SeqCst) + by;
    PEAK.fetch_max(now, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > SINGLE_ALLOCATION_LIMIT {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if layout.size() > SINGLE_ALLOCATION_LIMIT {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > SINGLE_ALLOCATION_LIMIT {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size > layout.size() {
                grew(new_size - layout.size());
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

static SERIAL: Mutex<()> = Mutex::new(());

fn resident_bytes() -> i64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: i64 = statm.split_whitespace().nth(1).unwrap().parse().unwrap();
    pages * 4096
}

struct Measured {
    result: Result<usize, String>,
    peak: usize,
    rss_growth: i64,
    took: Duration,
}

fn measure(f: impl FnOnce() -> Result<usize, String> + Send + 'static) -> Measured {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let base = CURRENT.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let rss_before = resident_bytes();
    let started = Instant::now();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(AssertUnwindSafe(f));
        let _ = tx.send(r);
    });
    let outcome = rx
        .recv_timeout(TIME_BOUND)
        .unwrap_or_else(|_| panic!("the demuxer did not finish within {TIME_BOUND:?}"));
    let took = started.elapsed();
    let result = outcome.unwrap_or_else(|_| panic!("the demuxer panicked"));
    Measured {
        result,
        peak: PEAK.load(Ordering::SeqCst).saturating_sub(base),
        rss_growth: resident_bytes() - rss_before,
        took,
    }
}

fn exercise(d: &mut Box<dyn tv_app::demux::Demuxer>) -> Result<usize, String> {
    let mut n = 0;
    for _ in 0..3000 {
        match d.next()? {
            Some(_) => n += 1,
            None => break,
        }
    }
    d.seek(3.0)?;
    for _ in 0..50 {
        if d.next()?.is_none() {
            break;
        }
        n += 1;
    }
    if let Some(a) = d.info().audio.first() {
        let id = a.id;
        d.select_audio(id)?;
    }
    d.seek(0.0)?;
    for _ in 0..50 {
        if d.next()?.is_none() {
            break;
        }
        n += 1;
    }
    Ok(n)
}

fn play(bytes: Vec<u8>) -> Result<usize, String> {
    let mut d = open_container(mem(bytes), 0.0)?;
    exercise(&mut d)
}

#[derive(Clone, Copy)]
enum Expect {
    Refused(&'static str),
    Bounded,
}

struct Case {
    name: &'static str,
    bytes: Vec<u8>,
    budget: usize,
    expect: Expect,
}

fn check(case: Case) {
    let Case { name, bytes, budget, expect } = case;
    let m = measure(move || play(bytes));
    assert!(m.took < Duration::from_secs(15), "{name}: took {:?}", m.took);
    assert!(m.peak <= budget, "{name}: peak {} over the budget {budget}", m.peak);
    assert!(
        m.rss_growth <= budget as i64 + RSS_SLACK,
        "{name}: resident memory grew {} over the budget {budget}",
        m.rss_growth
    );
    match (&m.result, expect) {
        (Err(e), _) => assert!(!e.is_empty(), "{name}: an empty message"),
        (Ok(_), Expect::Refused(_)) => panic!("{name}: was accepted"),
        (Ok(_), Expect::Bounded) => {}
    }
    if let (Err(e), Expect::Refused(want)) = (&m.result, expect) {
        assert!(e.contains(want), "{name}: the message was {e:?}, wanted {want:?}");
    }
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

fn find(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len())
        .position(|w| w == needle)
        .unwrap_or_else(|| panic!("{needle:?} not in the fixture"))
}

fn clip() -> Vec<u8> {
    data("bench_clip.mp4")
}

fn mp4_budget() -> usize {
    tv_app::demux::mp4::MEMORY_BUDGET
}

fn mkv_budget() -> usize {
    tv_app::demux::mkv::MEMORY_BUDGET
}

fn ts_budget() -> usize {
    tv_app::demux::ts::MEMORY_BUDGET
}

fn mp4_case(name: &'static str, expect: Expect, patch: impl FnOnce(&mut Vec<u8>)) -> Case {
    let mut bytes = clip();
    patch(&mut bytes);
    Case { name, bytes, budget: mp4_budget(), expect }
}

fn mp4_sample_count_ffffffff_with_one_stts_entry() -> Case {
    mp4_case("sample count 0xFFFFFFFF with a one entry stts", Expect::Refused("more samples"), |b| {
        let z = find(b, b"stsz");
        put32(b, z + 8, 100);
        put32(b, z + 12, 0xFFFF_FFFF);
        let t = find(b, b"stts");
        put32(b, t + 8, 1);
        put32(b, t + 12, 0xFFFF_FFFF);
        put32(b, t + 16, 1);
    })
}

#[test]
fn an_mp4_with_sample_count_ffffffff_and_a_one_entry_stts_is_refused_not_allocated() {
    check(mp4_sample_count_ffffffff_with_one_stts_entry());
}

#[test]
fn hostile_mp4_files_are_refused_or_bounded() {
    let cases = vec![
        mp4_sample_count_ffffffff_with_one_stts_entry(),
        mp4_case("sample count 0xFFFFFFFF with per sample sizes", Expect::Refused("shorter"), |b| {
            let z = find(b, b"stsz");
            put32(b, z + 12, 0xFFFF_FFFF);
        }),
        mp4_case("sample count 1000 too high", Expect::Refused("shorter"), |b| {
            let z = find(b, b"stsz");
            let n = u32::from_be_bytes(b[z + 12..z + 16].try_into().unwrap());
            put32(b, z + 12, n + 1000);
        }),
        mp4_case("stts run 0xFFFFFFFF", Expect::Refused("time table"), |b| {
            let t = find(b, b"stts");
            put32(b, t + 12, 0xFFFF_FFFF);
        }),
        mp4_case("stts entry count 0xFFFFFFFF", Expect::Refused("shorter"), |b| {
            let t = find(b, b"stts");
            put32(b, t + 8, 0xFFFF_FFFF);
        }),
        mp4_case("ctts run 0xFFFFFFFF", Expect::Refused("offset table"), |b| {
            let t = find(b, b"ctts");
            put32(b, t + 12, 0xFFFF_FFFF);
        }),
        mp4_case("stco entry count 0xFFFFFFFF", Expect::Refused("shorter"), |b| {
            let t = find(b, b"stco");
            put32(b, t + 8, 0xFFFF_FFFF);
        }),
        mp4_case("stsc entry count 0xFFFFFFFF", Expect::Refused("shorter"), |b| {
            let t = find(b, b"stsc");
            put32(b, t + 8, 0xFFFF_FFFF);
        }),
        mp4_case("stss entry count 0xFFFFFFFF", Expect::Refused("shorter"), |b| {
            let t = find(b, b"stss");
            put32(b, t + 8, 0xFFFF_FFFF);
        }),
        mp4_case("stsc samples per chunk 0xFFFFFFFF", Expect::Bounded, |b| {
            let t = find(b, b"stsc");
            put32(b, t + 16, 0xFFFF_FFFF);
        }),
        mp4_case("moov larger than the limit", Expect::Refused("too large"), |b| {
            let m = find(b, b"moov");
            put32(b, m - 4, 0x7FFF_FFFF);
        }),
        mp4_case("moov larger than the file", Expect::Refused("cut short"), |b| {
            let m = find(b, b"moov");
            let left = (b.len() - (m - 4)) as u32;
            put32(b, m - 4, left + 1000);
        }),
        mp4_case("moov size 0", Expect::Bounded, |b| {
            let m = find(b, b"moov");
            put32(b, m - 4, 0);
        }),
        mp4_case("moov size 1 with a huge 64 bit size", Expect::Bounded, |b| {
            let m = find(b, b"moov");
            put32(b, m - 4, 1);
        }),
        mp4_case("moov size 4, smaller than its header", Expect::Refused("no movie index"), |b| {
            let m = find(b, b"moov");
            put32(b, m - 4, 4);
        }),
        mp4_case("moov size 7", Expect::Refused("no movie index"), |b| {
            let m = find(b, b"moov");
            put32(b, m - 4, 7);
        }),
        mp4_case("first box size 0", Expect::Refused("no movie index"), |b| {
            put32(b, 0, 0);
        }),
        mp4_case("first box size 1 with the largest 64 bit size", Expect::Refused("no movie index"), |b| {
            put32(b, 0, 1);
            b[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
        }),
        mp4_case("trak size 4, smaller than its header", Expect::Refused("no video track"), |b| {
            let mut from = 0;
            while let Some(i) = b[from..].windows(4).position(|w| w == b"trak") {
                put32(b, from + i - 4, 4);
                from += i + 4;
            }
        }),
        mp4_case("first sample size 0xFFFFFFFF", Expect::Refused("larger than this TV"), |b| {
            let z = find(b, b"stsz");
            put32(b, z + 16, 0xFFFF_FFFF);
        }),
        mp4_case("first chunk offset past the file", Expect::Bounded, |b| {
            let t = find(b, b"stco");
            put32(b, t + 12, 0xFFFF_FFF0);
        }),
        mp4_case("avcC sequence parameter set length 0xFFFF", Expect::Refused("unreadable"), |b| {
            let c = find(b, b"avcC");
            b[c + 10] = 0xFF;
            b[c + 11] = 0xFF;
        }),
        mp4_case("avcC sequence parameter set zeroed", Expect::Bounded, |b| {
            let c = find(b, b"avcC");
            for x in &mut b[c + 12..c + 20] {
                *x = 0;
            }
        }),
        mp4_case("mdhd timescale 0", Expect::Bounded, |b| {
            let t = find(b, b"mdhd");
            put32(b, t + 16, 0);
        }),
    ];
    for case in cases {
        check(case);
    }
}

fn mkv_clip() -> Vec<u8> {
    let (info, packets) = mp4_packets();
    make_mkv(&info, &packets)
}

fn mkv_case(name: &'static str, expect: Expect, patch: impl FnOnce(&mut Vec<u8>)) -> Case {
    let mut bytes = mkv_clip();
    patch(&mut bytes);
    Case { name, bytes, budget: mkv_budget(), expect }
}

const CLUSTER: [u8; 4] = [0x1F, 0x43, 0xB6, 0x75];
const TRACKS: [u8; 4] = [0x16, 0x54, 0xAE, 0x6B];
const INFO: [u8; 4] = [0x15, 0x49, 0xA9, 0x66];
const CUES: [u8; 4] = [0x1C, 0x53, 0xBB, 0x6B];
const SEGMENT: [u8; 4] = [0x18, 0x53, 0x80, 0x67];
const UNKNOWN_SIZE: [u8; 8] = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
const HUGE_SIZE: [u8; 8] = [0x01, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE];

fn set_size(b: &mut [u8], id_at: usize, id_len: usize, size: [u8; 8]) {
    b[id_at + id_len..id_at + id_len + 8].copy_from_slice(&size);
}

fn up_to_first_cluster(b: &mut Vec<u8>) {
    let c = find(b, &CLUSTER);
    b.truncate(c);
}

#[test]
fn hostile_matroska_files_are_refused_or_bounded() {
    let cases = vec![
        mkv_case("tracks of unknown size", Expect::Refused("unsized"), |b| {
            let t = find(b, &TRACKS);
            set_size(b, t, 4, UNKNOWN_SIZE);
        }),
        mkv_case("tracks of a huge size", Expect::Refused("too large"), |b| {
            let t = find(b, &TRACKS);
            set_size(b, t, 4, HUGE_SIZE);
        }),
        mkv_case("info of a huge size", Expect::Refused("too large"), |b| {
            let t = find(b, &INFO);
            set_size(b, t, 4, HUGE_SIZE);
        }),
        mkv_case("ebml header of a huge size", Expect::Refused("segment"), |b| {
            set_size(b, 0, 4, HUGE_SIZE);
        }),
        mkv_case("segment of unknown size", Expect::Bounded, |b| {
            let t = find(b, &SEGMENT);
            set_size(b, t, 4, UNKNOWN_SIZE);
        }),
        mkv_case("segment of a huge size", Expect::Bounded, |b| {
            let t = find(b, &SEGMENT);
            set_size(b, t, 4, HUGE_SIZE);
        }),
        mkv_case("first cluster of unknown size", Expect::Bounded, |b| {
            let t = find(b, &CLUSTER);
            set_size(b, t, 4, UNKNOWN_SIZE);
        }),
        mkv_case("first cluster of a huge size", Expect::Bounded, |b| {
            let t = find(b, &CLUSTER);
            set_size(b, t, 4, HUGE_SIZE);
        }),
        mkv_case("a block of a huge size", Expect::Refused("too large"), |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend_from_slice(&[0xA3]);
            b.extend_from_slice(&[0x01, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]);
        }),
        mkv_case("a group of a huge size", Expect::Refused("too large"), |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend_from_slice(&[0xA0]);
            b.extend_from_slice(&[0x01, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]);
        }),
        mkv_case("an element of unknown size inside a cluster", Expect::Refused("unsized"), |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend_from_slice(&[0xA3]);
            b.extend_from_slice(&UNKNOWN_SIZE);
        }),
        mkv_case("clusters nested 10000 deep", Expect::Bounded, |b| {
            up_to_first_cluster(b);
            for _ in 0..10_000 {
                b.extend_from_slice(&CLUSTER);
                b.extend_from_slice(&UNKNOWN_SIZE);
            }
        }),
        mkv_case("100000 empty track entries", Expect::Refused("more tracks"), |b| {
            let t = find(b, &TRACKS);
            let c = find(b, &CLUSTER);
            let tail = b[c..].to_vec();
            b.truncate(t);
            let entries: Vec<u8> = (0..100_000).flat_map(|_| [0xAEu8, 0x80]).collect();
            b.extend(el(&TRACKS, &entries));
            b.extend(tail);
        }),
        mkv_case("300000 cue points", Expect::Bounded, |b| {
            let c = find(b, &CUES);
            b.truncate(c);
            let point = [0xBB, 0x88, 0xB3, 0x81, 0x00, 0xB7, 0x83, 0xF1, 0x81, 0x00];
            let points: Vec<u8> = (0..300_000).flat_map(|_| point).collect();
            b.extend(el(&CUES, &points));
        }),
        mkv_case("cues of a huge size", Expect::Bounded, |b| {
            let c = find(b, &CUES);
            set_size(b, c, 4, HUGE_SIZE);
        }),
        mkv_case("a timecode of 40 bytes", Expect::Bounded, |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend_from_slice(&[0xE7, 0x80 | 40]);
            b.extend_from_slice(&[0xFF; 40]);
        }),
        mkv_case("laced audio blocks with lying lace sizes", Expect::Bounded, |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend(uint_el(&[0xE7], 0));
            let bad: [&[u8]; 7] = [
                &[0x82, 0, 0, 0x82, 0xFF],
                &[0x82, 0, 0, 0x82, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
                &[0x82, 0, 0, 0x82, 3, 200, 9, 9],
                &[0x82, 0, 0, 0x84, 6, 1, 2, 3],
                &[0x82, 0, 0, 0x86, 3, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 1],
                &[0x82, 0, 0, 0x86, 3, 0x81, 0x00, 0x00, 0x00],
                &[0x82, 0, 0, 0x86, 255, 0x81, 0xBF, 0xBF, 0x40],
            ];
            for _ in 0..2000 {
                for blk in bad {
                    b.extend(el(&[0xA3], blk));
                }
            }
        }),
        mkv_case("laced audio blocks of 255 empty frames", Expect::Bounded, |b| {
            up_to_first_cluster(b);
            b.extend_from_slice(&CLUSTER);
            b.extend_from_slice(&UNKNOWN_SIZE);
            b.extend(uint_el(&[0xE7], 0));
            let mut blk = vec![0x82, 0, 0, 0x82, 254];
            blk.extend(std::iter::repeat_n(0u8, 254));
            for _ in 0..20_000 {
                b.extend(el(&[0xA3], &blk));
            }
        }),
    ];
    for case in cases {
        check(case);
    }
}

fn ts_clip() -> Vec<u8> {
    let (info, packets) = mp4_packets();
    make_ts(&info, &packets)
}

fn null_packet() -> [u8; 188] {
    let mut p = [0xFFu8; 188];
    p[..4].copy_from_slice(&[0x47, 0x1F, 0xFF, 0x10]);
    p
}

fn ts_head() -> Vec<u8> {
    ts_clip()[..188 * 2].to_vec()
}

fn pmt_entry(stream_type: u8, pid: u16) -> Vec<u8> {
    vec![stream_type, 0xE0 | (pid >> 8) as u8, pid as u8, 0xF0, 0x00]
}

fn ts_case(name: &'static str, expect: Expect, bytes: Vec<u8>) -> Case {
    Case { name, bytes, budget: ts_budget(), expect }
}

fn endless_pes_without_a_next_start(packets: usize) -> Vec<u8> {
    let mut b = ts_head();
    let mut counter = 0u8;
    let mut pes = vec![0, 0, 1, 0xE0, 0xFF, 0xFF, 0x80, 0x80, 5];
    pes.extend(pts_bytes(2, 90_000));
    pes.extend(std::iter::repeat_n(0x55, 100));
    ts_packets(0x100, true, &pes, &mut counter, &mut b);
    let filler = vec![0x55u8; 184];
    for _ in 0..packets {
        ts_packets(0x100, false, &filler, &mut counter, &mut b);
    }
    b
}

#[test]
fn hostile_transport_streams_are_refused_or_bounded() {
    let past_the_packet: Vec<u8> = {
        let mut b = ts_clip();
        for p in b.as_chunks_mut::<188>().0.iter_mut().skip(2) {
            p[3] = 0x30 | (p[3] & 0xF);
            p[4] = 0xFF;
        }
        b
    };
    let every_adaptation_field_long: Vec<u8> = {
        let mut b = ts_clip();
        for p in b.as_chunks_mut::<188>().0.iter_mut() {
            p[3] = 0x30 | (p[3] & 0xF);
            p[4] = 0xFF;
        }
        b
    };
    let long_pmt: Vec<u8> = {
        let mut b = Vec::new();
        let mut counter = 0u8;
        ts_packets(0, true, &psi_section(0, 1, &[0, 1, 0xE0, 0x20]), &mut counter, &mut b);
        let mut body = vec![0xE1, 0x00, 0xF0, 0x00];
        body.extend(&[0x1B, 0xE1, 0x00, 0xFF, 0xFF]);
        ts_packets(0x20, true, &psi_section(2, 1, &body), &mut counter, &mut b);
        b
    };
    let big_section: Vec<u8> = {
        let mut b = Vec::new();
        let mut counter = 0u8;
        let mut section = psi_section(0, 1, &[0, 1, 0xE0, 0x20]);
        section[2] = 0xBF;
        section[3] = 0xFF;
        ts_packets(0, true, &section, &mut counter, &mut b);
        b.extend(std::iter::repeat_n(null_packet(), 3).flatten());
        b
    };
    let many_streams: Vec<u8> = {
        let mut b = Vec::new();
        let mut counter = 0u8;
        ts_packets(0, true, &psi_section(0, 1, &[0, 1, 0xE0, 0x20]), &mut counter, &mut b);
        let mut body = vec![0xE1, 0x00, 0xF0, 0x00];
        for i in 0..33u16 {
            body.extend(pmt_entry(0x0F, 0x100 + i));
        }
        ts_packets(0x20, true, &psi_section(2, 1, &body), &mut counter, &mut b);
        for i in 0..33u16 {
            let mut pes = vec![0, 0, 1, 0xC0, 0, 0, 0x80, 0x80, 5];
            pes.extend(pts_bytes(2, 90_000));
            pes.extend(std::iter::repeat_n(0x11, 100));
            ts_packets(0x100 + i, true, &pes, &mut counter, &mut b);
        }
        b
    };
    let pes_header_past_the_end: Vec<u8> = {
        let mut b = ts_head();
        let mut counter = 0u8;
        for _ in 0..50 {
            ts_packets(0x100, true, &[0, 0, 1, 0xE0, 0, 0, 0x80, 0xC0, 0xFF, 1, 2, 3], &mut counter, &mut b);
        }
        b
    };
    let all_sync_bytes: Vec<u8> = vec![0x47; 6 << 20];
    let cases = vec![
        ts_case("PES length 0xFFFF and no end", Expect::Bounded, endless_pes_without_a_next_start(300_000)),
        ts_case("adaptation field past the packet after the tables", Expect::Bounded, past_the_packet),
        ts_case("adaptation field past the packet everywhere", Expect::Refused("program table"), every_adaptation_field_long),
        ts_case("PMT with a descriptor length past the section", Expect::Refused("program table"), long_pmt),
        ts_case("PAT section length 0xFFF", Expect::Refused("program table"), big_section),
        ts_case("33 audio streams in one PMT", Expect::Bounded, many_streams),
        ts_case("PES header length past the payload", Expect::Bounded, pes_header_past_the_end),
        ts_case("nothing but sync bytes", Expect::Refused("program table"), all_sync_bytes),
    ];
    for case in cases {
        check(case);
    }
}

struct Endless {
    packet: [u8; 188],
    at: usize,
}

impl std::io::Read for Endless {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        for b in out.iter_mut() {
            *b = self.packet[self.at];
            self.at = (self.at + 1) % 188;
        }
        Ok(out.len())
    }
}

#[test]
fn an_endless_live_stream_of_null_packets_is_refused_without_growing() {
    let mut packet = [0xFFu8; 188];
    packet[0] = 0x47;
    packet[1] = 0x1F;
    packet[2] = 0xFF;
    packet[3] = 0x10;
    let m = measure(move || {
        let source = StreamSource::new(Box::new(Endless { packet, at: 0 }), None);
        open_container(Box::new(source), 0.0).map(|_| 0)
    });
    assert!(m.took < Duration::from_secs(15), "{:?}", m.took);
    assert!(m.peak <= ts_budget(), "peak {}", m.peak);
    let err = m.result.expect_err("an endless stream with no tables is refused");
    assert!(err.contains("program table"), "{err}");
}

struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn flip(rng: &mut Xorshift, original: &[u8], hot: &dyn Fn(&mut Xorshift) -> usize) -> Vec<u8> {
    let mut b = original.to_vec();
    for _ in 0..1 + rng.below(8) {
        let at = if rng.below(2) == 0 { hot(rng) } else { rng.below(b.len()) };
        let last = b.len() - 1;
        b[at.min(last)] ^= 1 + rng.below(255) as u8;
    }
    b
}

const FUZZ_INPUTS: usize = 2000;

fn fuzz(label: &str, original: Vec<u8>, budget: usize, seed: u64, hot: &dyn Fn(&mut Xorshift) -> usize) {
    let mut rng = Xorshift(seed);
    let (mut refused, mut accepted, mut worst) = (0, 0, 0usize);
    let started = Instant::now();
    for i in 0..FUZZ_INPUTS {
        let bytes = flip(&mut rng, &original, hot);
        let m = measure(move || play(bytes));
        assert!(m.took < Duration::from_secs(10), "{label} input {i}: took {:?}", m.took);
        assert!(m.peak <= budget, "{label} input {i}: peak {} over the budget {budget}", m.peak);
        assert!(
            m.rss_growth <= budget as i64 + RSS_SLACK,
            "{label} input {i}: resident memory grew {}",
            m.rss_growth
        );
        worst = worst.max(m.peak);
        match m.result {
            Ok(_) => accepted += 1,
            Err(e) => {
                assert!(!e.is_empty(), "{label} input {i}: an empty message");
                refused += 1;
            }
        }
    }
    eprintln!(
        "{label}: {FUZZ_INPUTS} inputs, {accepted} played, {refused} refused, worst peak {worst} of budget {budget}, {:?}",
        started.elapsed()
    );
    assert!(accepted > 0 && refused > 0, "{label}: the damage was never both survived and refused");
}

#[test]
fn two_thousand_damaged_mp4_files_never_panic_hang_or_exceed_the_budget() {
    let original = clip();
    let moov = find(&original, b"moov") - 4;
    let end = original.len();
    fuzz("mp4", original, mp4_budget(), 0x2349_0001, &move |r| moov + r.below(end - moov));
}

#[test]
fn two_thousand_damaged_matroska_files_never_panic_hang_or_exceed_the_budget() {
    let original = mkv_clip();
    let header = find(&original, &CLUSTER);
    let cues = find(&original, &CUES);
    let end = original.len();
    fuzz("mkv", original, mkv_budget(), 0x2349_0002, &move |r| {
        if r.below(2) == 0 { r.below(header) } else { cues + r.below(end - cues) }
    });
}

#[test]
fn two_thousand_damaged_transport_streams_never_panic_hang_or_exceed_the_budget() {
    let original = ts_clip();
    let packets = original.len() / 188;
    fuzz("ts", original, ts_budget(), 0x2349_0003, &move |r| r.below(packets) * 188 + r.below(24));
}
