#![cfg(feature = "tuner")]
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

use tv_providers::tuner::book::Kind;
use tv_providers::tuner::connector::{control, scan_view};
use tv_providers::tuner::progress::{Board, FoundService, Row};
use tv_providers::tuner::{Polarisation, Reading, System as Sys};

struct Counting;

thread_local! {
    static COUNT: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn note(bytes: usize) {
    let _ = COUNT.try_with(|c| {
        let (n, b) = c.get();
        c.set((n + 1, b + bytes as u64));
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn counted<T>(f: impl FnOnce() -> T) -> (T, u64, u64) {
    let before = COUNT.with(|c| c.get());
    let out = f();
    let after = COUNT.with(|c| c.get());
    (out, after.0 - before.0, after.1 - before.1)
}

fn board_of(services: usize) -> (Board, Vec<(u32, String)>) {
    let transponders = services / 5;
    let mut b = Board::new(0, 2500);
    let mut lines = Vec::new();
    for i in 0..transponders {
        let freq_khz = 10_700_000 + i as u32 * 10_000;
        b.rows_mut().push(Row {
            freq_khz,
            pol: Some(Polarisation::Vertical),
            symbol_rate: 22_000,
            system: Sys::DvbS2,
            modulation: "8psk".into(),
            locked: true,
            no_signal: false,
            strength: 70,
            quality: 60,
            services_new: 5,
            took_ms: 3000,
        });
        lines.push((freq_khz, "5 new services, quality 60%".to_string()));
    }
    for i in 0..services {
        b.found_mut().push(FoundService {
            key: format!("2:{}:{}", i / 5, 1000 + i),
            name: format!("Channel number {i} HD"),
            number: i as u32 + 1,
            kind: if i % 4 == 0 { Kind::Radio } else { Kind::Tv },
            encrypted: i % 3 == 0,
            hd: i % 2 == 0,
            freq_khz: 10_700_000 + (i / 5) as u32 * 10_000,
            service_id: 1000 + i as u16,
            pids: vec![0, 256, 257, 258],
        });
    }
    (b, lines)
}

fn board_ready(
    ctl: &tv_providers::tuner::connector::ScanControl,
    mut board: Board,
    lines: Vec<(u32, String)>,
) {
    board.begin(
        &tv_providers::tuner::Tune::satellite(10_847_000, Polarisation::Vertical, 23_000, true),
        4_000,
    );
    *ctl.board.lock().unwrap() = board;
    *ctl.lines.lock().unwrap() = std::sync::Arc::new(lines);
    *ctl.label.lock().unwrap() = "10847 MHz".into();
}

#[test]
fn one_refresh_after_a_signal_change_costs_little_at_217_and_545_services() {
    let mut report = Vec::new();
    for services in [217usize, 545] {
        let (board, lines) = board_of(services);
        let ctl = control();
        board_ready(&ctl, board, lines);
        let mut view = scan_view();
        ctl.board.lock().unwrap().signal(
            Some(Reading {
                locked: true,
                strength: 50,
                quality: 40,
            }),
            5_000,
        );
        let t = Instant::now();
        let ((), n, bytes) = counted(|| view = scan_view());
        let took = t.elapsed();
        report.push(format!(
            "{services} services: {n} allocations, {bytes} bytes, {} us",
            took.as_micros()
        ));
    }
    println!("{}", report.join("; "));
    for line in &report {
        let n: u64 = line
            .split(": ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(n <= 8, "{}", report.join("; "));
    }
}
