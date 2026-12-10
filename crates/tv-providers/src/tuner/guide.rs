use std::time::{Duration, Instant};

use super::book::GuideEntry;
use super::mpegts::{self, SectionReader, parse_eit, parse_tdt, parse_tot};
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
) -> Result<(), TunerError> {
    listen_until(backend, tune, wait, builder, &|| false)
}

pub const READ_SLICE_MS: u64 = 16;

pub fn listen_until(
    backend: &dyn TunerBackend,
    tune: &Tune,
    wait: Duration,
    builder: &mut GuideBuilder,
    stop: &dyn Fn() -> bool,
) -> Result<(), TunerError> {
    let mut stream = backend.open(tune, &[mpegts::PID_EIT, mpegts::PID_TDT])?;
    let mut reader = SectionReader::new();
    let deadline = Instant::now() + wait;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if stop() {
            break;
        }
        let chunk = match stream.read(left.min(Duration::from_millis(READ_SLICE_MS))) {
            Ok(c) => c,
            Err(TunerError::Timeout) => continue,
            Err(e) => return Err(e),
        };
        for p in chunk.chunks(mpegts::PACKET) {
            for (_, s) in reader.push(p) {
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
