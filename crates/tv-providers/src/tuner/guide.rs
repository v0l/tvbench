use std::time::Duration;

use super::book::GuideEntry;
use super::mpegts::{self, SectionReader, parse_eit, parse_tdt, parse_tot};
use super::scan::Clock;
use super::{Tune, TunerBackend, TunerError};

#[derive(Default)]
pub struct GuideBuilder {
    pub languages: Vec<String>,
    entries: Vec<GuideEntry>,
    pub utc_now: Option<i64>,
    pub offset_minutes: Option<i32>,
}

impl GuideBuilder {
    pub fn new(languages: &[&str]) -> GuideBuilder {
        GuideBuilder {
            languages: languages.iter().map(|l| l.to_string()).collect(),
            ..GuideBuilder::default()
        }
    }

    pub fn push_section(&mut self, section: &[u8]) {
        match mpegts::table_id(section) {
            Some(mpegts::TABLE_TDT) => {
                if let Some(t) = parse_tdt(section) {
                    self.utc_now = Some(t);
                }
            }
            Some(mpegts::TABLE_TOT) => {
                if let Some(t) = parse_tot(section) {
                    self.utc_now = Some(t.utc);
                    if t.offset_minutes.is_some() {
                        self.offset_minutes = t.offset_minutes;
                    }
                }
            }
            _ => {
                let Some(eit) = parse_eit(section) else {
                    return;
                };
                let langs: Vec<&str> = self.languages.iter().map(String::as_str).collect();
                for e in eit.events {
                    let Some(text) = e.text_for(&langs) else {
                        continue;
                    };
                    if text.name.is_empty() || e.duration <= 0 {
                        continue;
                    }
                    let entry = GuideEntry {
                        service_id: eit.service_id,
                        start: e.start,
                        end: e.start + e.duration,
                        title: text.name.clone(),
                        text: e
                            .extended_for(&langs)
                            .filter(|x| !x.is_empty())
                            .unwrap_or(&text.text)
                            .to_string(),
                        genre: e
                            .content
                            .map(|n| mpegts::genre_label(n).to_string())
                            .unwrap_or_default(),
                        rating: e.min_age.map(|a| format!("{a}+")).unwrap_or_default(),
                        crid_series: e.crid_series.clone().unwrap_or_default(),
                        crid_episode: e.crid_episode.clone().unwrap_or_default(),
                        image_url: String::new(),
                    };
                    match self
                        .entries
                        .iter_mut()
                        .find(|x| x.service_id == entry.service_id && x.start == entry.start)
                    {
                        Some(x) => *x = entry,
                        None => self.entries.push(entry),
                    }
                }
            }
        }
    }

    pub fn finish(mut self) -> Vec<GuideEntry> {
        self.entries.sort_by_key(|e| (e.service_id, e.start));
        self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn listen(
    backend: &dyn TunerBackend,
    tune: &Tune,
    wait: Duration,
    builder: &mut GuideBuilder,
    clock: &dyn Clock,
) -> Result<(), TunerError> {
    listen_until(backend, tune, wait, builder, clock, &|| false)
}

pub const READ_SLICE_MS: u64 = 16;

#[derive(Default)]
pub struct Carousel {
    seen: std::collections::HashMap<(u8, u16, u8, u8), (Duration, u32)>,
    last_new: Duration,
    longest_repeat: Duration,
}

impl Carousel {
    pub fn push(&mut self, section: &[u8], at: Duration) {
        let Some(table) = mpegts::table_id(section) else {
            return;
        };
        if parse_eit(section).is_none() || section.len() < 8 {
            return;
        }
        let service = u16::from_be_bytes([section[3], section[4]]);
        let version = (section[5] >> 1) & 0x1F;
        match self.seen.entry((table, service, section[6], version)) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                let (last, times) = e.get_mut();
                self.longest_repeat = self.longest_repeat.max(at.saturating_sub(*last));
                *last = at;
                *times += 1;
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert((at, 1));
                self.last_new = at;
            }
        }
    }

    pub fn sections(&self) -> usize {
        self.seen.len()
    }

    pub fn came_round(&self, at: Duration) -> bool {
        !self.seen.is_empty()
            && self.seen.values().all(|(_, times)| *times > 1)
            && at.saturating_sub(self.last_new) >= self.longest_repeat
    }
}

pub fn listen_until(
    backend: &dyn TunerBackend,
    tune: &Tune,
    wait: Duration,
    builder: &mut GuideBuilder,
    clock: &dyn Clock,
    stop: &dyn Fn() -> bool,
) -> Result<(), TunerError> {
    let mut stream = backend.open(tune, &[mpegts::PID_EIT, mpegts::PID_TDT])?;
    let mut reader = SectionReader::new();
    let mut carousel = Carousel::default();
    let lock_wait = super::scan::Collect::default().lock_wait;
    let mut locked = false;
    let started = clock.now();
    let elapsed = || clock.now().saturating_sub(started);
    while let Some(left) = wait.checked_sub(elapsed()).filter(|left| !left.is_zero()) {
        if stop() {
            break;
        }
        if !locked && elapsed() >= lock_wait {
            log::debug!(
                "guide: {} kHz sent nothing in {} ms, the wait for a lock",
                tune.freq_khz,
                lock_wait.as_millis()
            );
            break;
        }
        if carousel.came_round(elapsed()) {
            log::debug!(
                "guide: {} kHz came round after {} ms of {} ms, {} sections",
                tune.freq_khz,
                elapsed().as_millis(),
                wait.as_millis(),
                carousel.sections()
            );
            break;
        }
        let chunk = match stream.read(left.min(Duration::from_millis(READ_SLICE_MS))) {
            Ok(c) => c,
            Err(TunerError::Timeout) => continue,
            Err(e) => return Err(e),
        };
        locked |= !chunk.is_empty();
        for p in chunk.chunks(mpegts::PACKET) {
            for (_, s) in reader.push(p) {
                carousel.push(&s, elapsed());
                builder.push_section(&s);
            }
        }
    }
    Ok(())
}

pub fn local_time(utc: i64, offset_minutes: Option<i32>) -> i64 {
    utc + offset_minutes.unwrap_or(0) as i64 * 60
}

#[cfg(test)]
mod tests {
    use super::super::mpegts::build::*;
    use super::*;

    const T0: i64 = 1_800_000_000;

    #[test]
    fn eit_sections_become_guide_entries_in_the_chosen_language() {
        let mut d = short_event_descriptor("eng", b"News", b"Headlines");
        d.extend(short_event_descriptor("gle", b"Nuacht", b"Ceannteidil"));
        let s = eit(
            0x50,
            100,
            7,
            2,
            &[
                event(1, T0, 1800, &d),
                event(
                    2,
                    T0 + 1800,
                    900,
                    &short_event_descriptor("eng", b"Weather", b""),
                ),
            ],
        );
        let mut b = GuideBuilder::new(&["gle"]);
        b.push_section(&s);
        b.push_section(&s);
        let e = b.finish();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].title, "Nuacht");
        assert_eq!(e[0].end - e[0].start, 1800);
        assert_eq!(e[1].title, "Weather");
    }

    #[test]
    fn a_carousel_has_come_round_once_every_section_repeated_and_a_repeat_period_brought_nothing_new()
     {
        let ms = Duration::from_millis;
        let text = short_event_descriptor("eng", b"News", b"");
        let now_next = |service: u16, number: u8| {
            numbered(
                &eit(0x4E, service, 7, 2, &[event(1, T0, 1800, &text)]),
                number,
                1,
            )
        };
        let mut c = Carousel::default();
        assert!(!c.came_round(ms(0)), "nothing read yet");
        c.push(&now_next(100, 0), ms(100));
        c.push(&now_next(100, 1), ms(200));
        c.push(&now_next(200, 0), ms(300));
        assert!(!c.came_round(ms(5_000)), "no section has repeated");
        c.push(&now_next(100, 0), ms(2_100));
        c.push(&now_next(100, 1), ms(2_200));
        assert!(!c.came_round(ms(9_000)), "one section was seen only once");
        c.push(&now_next(200, 0), ms(2_300));
        assert_eq!(c.sections(), 3);
        assert!(c.came_round(ms(2_300)));

        c.push(&now_next(300, 0), ms(2_400));
        assert!(
            !c.came_round(ms(2_400)),
            "a new section starts the wait again"
        );
        c.push(&now_next(300, 0), ms(4_400));
        assert!(c.came_round(ms(4_400)));

        let mut junk = Carousel::default();
        junk.push(&tdt(T0), ms(1));
        junk.push(&tdt(T0), ms(2));
        assert!(
            !junk.came_round(ms(60_000)),
            "the clock table is not the guide"
        );
    }

    #[test]
    fn tot_gives_the_local_offset_for_display() {
        let mut b = GuideBuilder::new(&["eng"]);
        b.push_section(&tdt(T0));
        assert_eq!(b.utc_now, Some(T0));
        assert_eq!(b.offset_minutes, None);
        b.push_section(&tot(T0, 60));
        assert_eq!(b.offset_minutes, Some(60));
        assert_eq!(local_time(T0, b.offset_minutes) - T0, 3600);
    }

    #[test]
    fn present_following_replaces_the_same_event_and_junk_is_ignored() {
        let a = eit(
            0x4E,
            100,
            7,
            2,
            &[event(
                1,
                T0,
                1800,
                &short_event_descriptor("eng", b"Old", b""),
            )],
        );
        let c = eit(
            0x4E,
            100,
            7,
            2,
            &[event(
                1,
                T0,
                1800,
                &short_event_descriptor("eng", b"New", b""),
            )],
        );
        let mut b = GuideBuilder::new(&["eng"]);
        b.push_section(&a);
        b.push_section(&c);
        b.push_section(&[1, 2, 3]);
        assert_eq!(b.finish()[0].title, "New");
    }
}
