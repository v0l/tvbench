#[path = "common/demux_build.rs"]
mod demux_build;

use demux_build::{drain, mem, psi_section, pts_bytes, ts_packets};
use tv_app::demux::es;
use tv_app::demux::ts::TsDemuxer;
use tv_app::demux::{Demuxer, Packet};

struct Bits {
    bytes: Vec<u8>,
    used: u32,
}

impl Bits {
    fn new() -> Bits {
        Bits { bytes: Vec::new(), used: 0 }
    }

    fn bit(&mut self, b: u32) {
        if self.used.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if b != 0 {
            *self.bytes.last_mut().unwrap() |= 0x80 >> (self.used % 8);
        }
        self.used += 1;
    }

    fn bits(&mut self, n: u32, v: u32) {
        for i in (0..n).rev() {
            self.bit((v >> i) & 1);
        }
    }

    fn ue(&mut self, v: u32) {
        let x = v + 1;
        let len = 32 - x.leading_zeros();
        self.bits(len - 1, 0);
        self.bits(len, x);
    }

    fn finish(mut self) -> Vec<u8> {
        self.bit(1);
        while !self.used.is_multiple_of(8) {
            self.bit(0);
        }
        self.bytes
    }
}

fn nal(header: u8, body: Vec<u8>) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 1, header];
    out.extend(body);
    out
}

fn sps(frame_mbs_only: bool) -> Vec<u8> {
    let mut b = Bits::new();
    b.bits(8, 77);
    b.bits(8, 0);
    b.bits(8, 40);
    b.ue(0);
    b.ue(0);
    b.ue(0);
    b.ue(0);
    b.ue(1);
    b.bit(0);
    b.ue(3);
    b.ue(1);
    b.bit(frame_mbs_only as u32);
    if !frame_mbs_only {
        b.bit(0);
    }
    b.bit(1);
    b.bit(0);
    b.bit(0);
    nal(0x67, b.finish())
}

#[derive(Clone, Copy)]
struct Field {
    pts: i64,
    idr: bool,
    intra: bool,
    bottom: bool,
    frame_num: u32,
    with_headers: bool,
}

fn field_pes(f: Field) -> Vec<u8> {
    let mut out = nal(0x09, vec![0xF0]);
    if f.with_headers {
        out.extend(sps(false));
        out.extend(nal(0x68, vec![0xCE, 0x3C, 0x80]));
    }
    let mut b = Bits::new();
    b.ue(0);
    b.ue(if f.intra { 7 } else { 5 });
    b.ue(0);
    b.bits(4, f.frame_num);
    b.bit(1);
    b.bit(f.bottom as u32);
    b.bits(8, 0xAA);
    out.extend(nal(if f.idr { 0x65 } else { 0x41 }, b.finish()));
    out
}

fn ts_of(fields: &[Field]) -> Vec<u8> {
    let mut counters = std::collections::HashMap::<u16, u8>::new();
    let mut out = Vec::new();
    let mut put = |pid: u16, pusi: bool, payload: &[u8], out: &mut Vec<u8>| {
        ts_packets(pid, pusi, payload, counters.entry(pid).or_insert(0), out);
    };
    put(0, true, &psi_section(0, 1, &[0, 1, 0xE0, 0x20]), &mut out);
    let pmt = [0xE1, 0x00, 0xF0, 0x00, 0x1B, 0xE1, 0x00, 0xF0, 0x00];
    put(0x20, true, &psi_section(2, 1, &pmt), &mut out);
    for f in fields {
        let mut pes = vec![0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5];
        pes.extend(pts_bytes(2, f.pts + 90_000));
        pes.extend(field_pes(*f));
        put(0x100, true, &pes, &mut out);
    }
    out
}

fn pair(pts_first: i64, pts_second: i64, key: bool, frame_num: u32, bottom_first: bool) -> [Field; 2] {
    let first = Field {
        pts: pts_first,
        idr: key,
        intra: key,
        bottom: bottom_first,
        frame_num,
        with_headers: key,
    };
    let second = Field {
        pts: pts_second,
        idr: false,
        intra: false,
        bottom: !bottom_first,
        frame_num,
        with_headers: false,
    };
    [first, second]
}

fn gop() -> Vec<Field> {
    let order = [(0i64, true), (14_400, false), (7_200, false), (3_600, false), (10_800, false)];
    let mut fields = Vec::new();
    for (i, (pts, key)) in order.iter().enumerate() {
        fields.extend(pair(*pts, pts + 1_800, *key, i as u32, false));
    }
    fields
}

fn video(packets: Vec<Packet>) -> Vec<Packet> {
    packets
}

fn slices(p: &Packet) -> usize {
    es::split_annexb(&p.chunk.data).iter().filter(|n| matches!(es::h264_nal_type(n), 1 | 5)).count()
}

#[test]
fn field_coded_pairs_leave_the_demuxer_as_one_picture_each() {
    let mut d = TsDemuxer::open(mem(ts_of(&gop())), 0.0).unwrap();
    let out = video(drain(&mut d));
    assert_eq!(out.len(), 5, "one packet per frame");
    assert!(out.iter().all(|p| slices(p) == 2));
    assert!(out.iter().all(|p| es::split_annexb(&p.chunk.data).iter().filter(|n| es::h264_nal_type(n) == 9).count() == 1));
    assert!(out[0].chunk.key && out[1..].iter().all(|p| !p.chunk.key));
    let mut shown: Vec<i64> = out.iter().map(|p| p.chunk.pts_us).collect();
    assert_eq!(shown[0], 0);
    shown.sort();
    let steps: Vec<i64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(steps.iter().all(|s| *s == 40_000), "{steps:?}");
}

#[test]
fn a_pair_takes_its_time_from_the_first_field_even_when_the_bottom_comes_first() {
    let fields = pair(0, 1_800, true, 0, true);
    let mut d = TsDemuxer::open(mem(ts_of(&fields)), 0.0).unwrap();
    let out = drain(&mut d);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].chunk.pts_us, 0);
    assert!(out[0].chunk.key);
}

#[test]
fn an_unpaired_or_repeated_parity_field_is_sent_alone_and_nothing_stalls() {
    let mut fields = Vec::new();
    fields.extend(pair(0, 1_800, true, 0, false));
    fields.push(pair(3_600, 0, false, 1, false)[0]);
    fields.extend(pair(7_200, 9_000, false, 2, false));
    let again = pair(10_800, 12_600, false, 3, false);
    fields.push(again[0]);
    fields.push(Field { pts: 12_600, ..again[0] });
    fields.push(pair(14_400, 0, false, 4, true)[0]);
    let mut d = TsDemuxer::open(mem(ts_of(&fields)), 0.0).unwrap();
    let out = drain(&mut d);
    let counts: Vec<usize> = out.iter().map(slices).collect();
    assert_eq!(counts, vec![2, 1, 2, 1, 1, 1]);
}

#[test]
fn a_new_key_picture_is_never_glued_to_the_field_before_it() {
    let mut fields = Vec::new();
    fields.push(pair(0, 0, true, 0, false)[0]);
    fields.extend(pair(3_600, 5_400, true, 0, true));
    let mut d = TsDemuxer::open(mem(ts_of(&fields)), 0.0).unwrap();
    let out = drain(&mut d);
    let counts: Vec<usize> = out.iter().map(slices).collect();
    assert_eq!(counts, vec![1, 2]);
}

#[test]
fn progressive_streams_still_give_one_packet_per_chunk() {
    let mut fields = Vec::new();
    for (i, pts) in [0i64, 3_600, 7_200].iter().enumerate() {
        let mut pes = field_pes(Field {
            pts: *pts,
            idr: i == 0,
            intra: i == 0,
            bottom: false,
            frame_num: i as u32,
            with_headers: false,
        });
        if i == 0 {
            let mut with = nal(0x09, vec![0xF0]);
            with.extend(sps(true));
            with.extend(nal(0x68, vec![0xCE, 0x3C, 0x80]));
            with.extend(nal(0x65, vec![0x88, 0x80]));
            pes = with;
        }
        fields.push((*pts, pes));
    }
    let mut counters = 0u8;
    let mut out = Vec::new();
    let mut ctr = std::collections::HashMap::<u16, u8>::new();
    ts_packets(0, true, &psi_section(0, 1, &[0, 1, 0xE0, 0x20]), ctr.entry(0).or_insert(0), &mut out);
    let pmt = [0xE1, 0x00, 0xF0, 0x00, 0x1B, 0xE1, 0x00, 0xF0, 0x00];
    ts_packets(0x20, true, &psi_section(2, 1, &pmt), ctr.entry(0x20).or_insert(0), &mut out);
    for (pts, es) in fields {
        let mut pes = vec![0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5];
        pes.extend(pts_bytes(2, pts + 90_000));
        pes.extend(es);
        ts_packets(0x100, true, &pes, &mut counters, &mut out);
    }
    let mut d = TsDemuxer::open(mem(out), 0.0).unwrap();
    let got = drain(&mut d);
    assert_eq!(got.len(), 3);
    let times: Vec<i64> = got.iter().map(|p| p.chunk.pts_us).collect();
    assert_eq!(times, vec![0, 40_000, 80_000]);
}

#[test]
fn damaged_field_streams_never_panic_or_stall() {
    let original = ts_of(&gop());
    let mut seed = 0x2492_0001u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..400 {
        let mut b = original.clone();
        for _ in 0..1 + next() % 6 {
            let at = (next() % b.len() as u64) as usize;
            b[at] ^= 1 + (next() % 255) as u8;
        }
        if let Ok(mut d) = TsDemuxer::open(mem(b), 0.0) {
            for _ in 0..50 {
                match d.next() {
                    Ok(Some(_)) => {}
                    _ => break,
                }
            }
        }
    }
}
