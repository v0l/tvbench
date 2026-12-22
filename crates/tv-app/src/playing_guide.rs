use tv_core::media::{MediaId, Programme};

use crate::data::Data;
use crate::jobs::Job;
use crate::live::{ProgrammeInfo, programme_info};

type Loaded = (Vec<Programme>, Option<i32>);
type Key = (i64, u64, bool, usize);

#[derive(Default)]
pub struct PlayingGuide {
    id: Option<MediaId>,
    guide: Vec<Programme>,
    offset: Option<i32>,
    loaded: bool,
    job: Option<Job<Loaded>>,
    seen_generation: u64,
    revision: u64,
    shown: Option<(Key, ProgrammeInfo)>,
}

pub struct Lineup<'a> {
    pub number: String,
    pub name: &'a str,
    pub guide: &'a [Programme],
    pub offset: Option<i32>,
}

impl PlayingGuide {
    pub fn tune(&mut self, data: &Data, id: &MediaId, generation: u64) {
        self.id = Some(id.clone());
        self.guide.clear();
        self.offset = None;
        self.loaded = false;
        self.seen_generation = generation;
        self.revision += 1;
        self.shown = None;
        self.job = Some(data.playing_guide_job(id.clone()));
    }

    pub fn clear(&mut self) {
        if self.id.is_none() {
            return;
        }
        self.id = None;
        self.guide.clear();
        self.loaded = false;
        self.job = None;
        self.shown = None;
        self.revision += 1;
    }

    pub fn invalidate(&mut self) {
        self.revision += 1;
    }

    pub fn id(&self) -> Option<&MediaId> {
        self.id.as_ref()
    }

    pub fn step(&mut self, data: &Data, generation: u64) {
        let Some(id) = self.id.clone() else { return };
        if let Some(job) = &mut self.job {
            match job.poll() {
                Some((guide, offset)) => {
                    self.guide = guide;
                    self.offset = offset;
                    self.loaded = true;
                    self.job = None;
                    self.revision += 1;
                }
                None if !job.is_pending() => {
                    self.loaded = true;
                    self.job = None;
                    self.revision += 1;
                }
                None => {}
            }
        }
        if generation != self.seen_generation && self.job.is_none() {
            self.seen_generation = generation;
            self.job = Some(data.playing_guide_job(id));
        }
    }

    fn loading(&self, reading_now_next: bool) -> bool {
        !self.loaded || self.job.is_some() || reading_now_next
    }

    pub fn stale(&self, now: i64, lineup_len: usize, reading_now_next: bool) -> bool {
        let key = (
            now,
            self.revision,
            self.loading(reading_now_next),
            lineup_len,
        );
        self.id.is_some() && self.shown.as_ref().is_none_or(|(k, _)| *k != key)
    }

    pub fn refresh(&mut self, now: i64, lineup_len: usize, reading_now_next: bool, line: Lineup) {
        let Some(id) = self.id.clone() else {
            self.shown = None;
            return;
        };
        let loading = self.loading(reading_now_next);
        let own = !self.guide.is_empty();
        let guide = if own { &self.guide } else { line.guide };
        let offset = self.offset.or(line.offset);
        let info = programme_info(&id, line.number, line.name, guide, now, offset, loading);
        self.shown = Some(((now, self.revision, loading, lineup_len), info));
    }

    pub fn current(&self) -> Option<&ProgrammeInfo> {
        self.shown.as_ref().map(|(_, i)| i)
    }

    pub fn next_change(&self, now: i64) -> Option<i64> {
        let i = self.current()?;
        let end = i.now.as_ref().map(|n| n.end_secs).filter(|e| *e > now);
        let start = i.next.as_ref().map(|n| n.start_secs).filter(|s| *s > now);
        end.into_iter().chain(start).min()
    }
}
