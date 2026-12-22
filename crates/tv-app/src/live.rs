use tv_core::media::{MediaId, Programme, SignalReading};

use crate::data::LiveEntry;

pub fn is_encrypted(e: &LiveEntry) -> bool {
    e.item
        .overview
        .as_deref()
        .is_some_and(|o| o.starts_with("Encrypted"))
}

pub fn number_of(e: &LiveEntry, index: usize) -> String {
    e.number.clone().unwrap_or_else(|| (index + 1).to_string())
}

pub fn epg_channels(entries: &[LiveEntry]) -> Vec<tv_core::epg::EpgChannel> {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|i| (entries[*i].lcn.is_none(), entries[*i].lcn.unwrap_or(0)));
    order
        .into_iter()
        .map(|i| (i, &entries[i]))
        .map(|(i, e)| {
            let number = number_of(e, i).parse::<u32>().unwrap_or(i as u32 + 1);
            let mut c = tv_core::epg::EpgChannel::new(e.item.id.clone(), number, &e.item.title);
            c.encrypted = is_encrypted(e);
            c.radio = e.radio;
            c.lcn = e.lcn;
            c.bouquets = e.bouquets.clone();
            c.hd = e.hd || c.hd;
            c.favourite = e.item.favourite;
            c.transponder = e.tuned_to.clone().unwrap_or_default();
            if !e.guide.is_empty() {
                c.events = tv_core::epg::sanitise(epg_events(&e.guide));
                c.guide_loaded = true;
            }
            c
        })
        .collect()
}

pub fn epg_events(guide: &[Programme]) -> Vec<tv_core::epg::EpgEvent> {
    guide
        .iter()
        .map(|p| tv_core::epg::EpgEvent {
            start: p.start_secs,
            end: p.end_secs,
            title: p.title.clone(),
            description: p.description.clone(),
            genre: p.genre.clone(),
            rating: p.rating.clone(),
            crid_series: p.crid_series.clone(),
            crid_episode: p.crid_episode.clone(),
        })
        .collect()
}

pub fn local_hm(secs: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(secs, 0).single() {
        Some(t) => t.format("%H:%M").to_string(),
        None => crate::ui::clock_hm(secs),
    }
}

pub fn duration_text(secs: i64) -> String {
    let mins = (secs.max(0) + 30) / 60;
    match (mins / 60, mins % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub fn now_next(guide: &[Programme], now: i64) -> (Option<&Programme>, Option<&Programme>) {
    let current = guide
        .iter()
        .find(|p| now >= p.start_secs && now < p.end_secs);
    let after = current.map(|c| c.end_secs).unwrap_or(now);
    let next = guide
        .iter()
        .filter(|p| p.start_secs >= after)
        .min_by_key(|p| p.start_secs);
    (current, next)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideStatus {
    Ready,
    Reading,
    Missing,
}

#[derive(Clone, Debug)]
pub struct ProgrammeInfo {
    pub id: MediaId,
    pub number: String,
    pub name: String,
    pub now: Option<Programme>,
    pub next: Option<Programme>,
    pub after: Option<Programme>,
    pub fraction: Option<f32>,
    pub elapsed: i64,
    pub remaining: i64,
    pub status: GuideStatus,
    pub offset_minutes: Option<i32>,
}

pub fn programme_info(
    id: &MediaId,
    number: String,
    name: &str,
    guide: &[Programme],
    now: i64,
    offset_minutes: Option<i32>,
    loading: bool,
) -> ProgrammeInfo {
    let (current, next) = now_next(guide, now);
    let open_ended = if current.is_none() {
        guide
            .iter()
            .filter(|p| p.end_secs <= p.start_secs && p.start_secs <= now)
            .max_by_key(|p| p.start_secs)
    } else {
        None
    };
    let current = current.or(open_ended);
    let after = next.and_then(|n| {
        guide
            .iter()
            .filter(|p| p.start_secs > n.start_secs && p.start_secs >= n.end_secs)
            .min_by_key(|p| p.start_secs)
    });
    let (fraction, elapsed, remaining) = match current {
        Some(c) if c.end_secs > c.start_secs => (
            Some(
                ((now - c.start_secs) as f32 / (c.end_secs - c.start_secs) as f32).clamp(0.0, 1.0),
            ),
            (now - c.start_secs).max(0),
            (c.end_secs - now).max(0),
        ),
        Some(c) => (None, (now - c.start_secs).max(0), 0),
        None => (None, 0, 0),
    };
    let status = if current.is_some() || next.is_some() {
        GuideStatus::Ready
    } else if loading {
        GuideStatus::Reading
    } else {
        GuideStatus::Missing
    };
    ProgrammeInfo {
        id: id.clone(),
        number,
        name: name.to_string(),
        now: current.cloned(),
        next: next.cloned(),
        after: after.cloned(),
        fraction,
        elapsed,
        remaining,
        status,
        offset_minutes,
    }
}

impl ProgrammeInfo {
    pub fn hm(&self, secs: i64) -> String {
        match self.offset_minutes {
            Some(m) => crate::ui::clock_hm(secs + m as i64 * 60),
            None => local_hm(secs),
        }
    }

    pub fn channel_line(&self) -> String {
        if self.number.is_empty() {
            return self.name.clone();
        }
        format!("{}  {}", self.number, self.name)
    }

    pub fn status_text(&self) -> Option<&'static str> {
        match self.status {
            GuideStatus::Ready => None,
            GuideStatus::Reading => Some("Reading the guide..."),
            GuideStatus::Missing => Some("No guide data for this channel"),
        }
    }

    pub fn now_text(&self) -> String {
        match (&self.now, self.status_text()) {
            (Some(n), _) => format!("Now  {}", n.title),
            (None, Some(s)) => s.to_string(),
            (None, None) => "Nothing listed for now".to_string(),
        }
    }

    pub fn times_text(&self) -> Option<String> {
        let n = self.now.as_ref()?;
        if n.end_secs <= n.start_secs {
            return Some(format!("from {}", self.hm(n.start_secs)));
        }
        Some(format!(
            "{} to {}, {}",
            self.hm(n.start_secs),
            self.hm(n.end_secs),
            left_text(self.remaining)
        ))
    }

    pub fn next_text(&self) -> Option<String> {
        let n = self.next.as_ref()?;
        Some(format!("Next {}  {}", self.hm(n.start_secs), n.title))
    }

    pub fn after_text(&self) -> Option<String> {
        let n = self.after.as_ref()?;
        Some(format!("Then {}  {}", self.hm(n.start_secs), n.title))
    }
}

pub fn left_text(remaining: i64) -> String {
    if remaining < 60 {
        "under 1 min left".to_string()
    } else {
        format!("{} left", duration_text(remaining))
    }
}

pub fn neighbour(list: &[LiveEntry], current: &MediaId, step: i32) -> Option<usize> {
    let n = list.len() as i32;
    if n == 0 {
        return None;
    }
    let at = list.iter().position(|e| e.item.id == *current)? as i32;
    let radio = list[at as usize].radio;
    for k in 1..=n {
        let i = (at + step.signum() * k).rem_euclid(n) as usize;
        if !is_encrypted(&list[i]) && list[i].radio == radio && i as i32 != at {
            return Some(i);
        }
    }
    None
}

pub fn meter_bars(percent: u8) -> usize {
    glass_bench_widgets::tree::meter_lit(f32::from(percent) / 100.0)
}

pub fn reading_text(r: &SignalReading) -> String {
    format!(
        "{}, level {}%, quality {}%",
        if r.locked { "locked" } else { "no lock" },
        r.strength,
        r.quality
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::media::{MediaItem, MediaKind};

    fn entry(key: &str, number: &str, encrypted: bool) -> LiveEntry {
        let mut item = MediaItem::new(MediaId::new("t", key), MediaKind::Channel, key);
        if encrypted {
            item.overview = Some("Encrypted, needs a card".into());
        }
        LiveEntry {
            item,
            number: Some(number.into()),
            guide: Vec::new(),
            tuned_to: None,
            radio: false,
            offset_minutes: None,
            lcn: None,
            bouquets: Vec::new(),
            hd: false,
        }
    }

    fn prog(title: &str, a: i64, b: i64) -> Programme {
        Programme::new(MediaId::new("t", "a"), title, a, b)
    }

    #[test]
    fn the_list_sorts_by_lcn_and_keeps_scan_order_for_channels_without_one() {
        let mut a = entry("a", "1", false);
        let mut b = entry("b", "2", false);
        let c = entry("c", "3", false);
        let mut d = entry("d", "4", false);
        a.lcn = Some(102);
        b.lcn = Some(101);
        d.lcn = Some(105);
        let out = epg_channels(&[a, b, c, d]);
        let names: Vec<&str> = out.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["b", "a", "d", "c"]);
        assert_eq!(out[0].lcn, Some(101));
        let none = epg_channels(&[entry("x", "1", false), entry("y", "2", false)]);
        assert_eq!(none[0].name, "x");
    }

    #[test]
    fn now_and_next_come_from_the_guide() {
        let g = vec![prog("Late", 200, 300), prog("Now", 100, 200)];
        let (n, x) = now_next(&g, 150);
        assert_eq!(n.unwrap().title, "Now");
        assert_eq!(x.unwrap().title, "Late");
        let (n, x) = now_next(&g, 50);
        assert!(n.is_none());
        assert_eq!(x.unwrap().title, "Now");
        assert!(now_next(&g, 999).0.is_none());
    }

    fn info_at(guide: &[Programme], now: i64, offset: Option<i32>, loading: bool) -> ProgrammeInfo {
        programme_info(
            &MediaId::new("t", "a"),
            "1".into(),
            "One",
            guide,
            now,
            offset,
            loading,
        )
    }

    #[test]
    fn progress_follows_the_clock_through_a_programme() {
        let g = vec![prog("A", 1000, 2000), prog("B", 2000, 3000)];
        let at = |now: i64| info_at(&g, now, None, false);
        let i = at(1000);
        assert_eq!(i.fraction, Some(0.0));
        assert_eq!((i.elapsed, i.remaining), (0, 1000));
        let i = at(1500);
        assert_eq!(i.fraction, Some(0.5));
        assert_eq!((i.elapsed, i.remaining), (500, 500));
        assert_eq!(i.next.as_ref().unwrap().title, "B");
        let i = at(1999);
        assert!(i.fraction.unwrap() > 0.99);
        assert_eq!(i.remaining, 1);
        let i = at(2000);
        assert_eq!(i.now.as_ref().unwrap().title, "B");
        assert_eq!(i.fraction, Some(0.0));
    }

    #[test]
    fn before_the_first_and_after_the_last_programme_there_is_no_progress() {
        let g = vec![prog("A", 1000, 2000)];
        let before = info_at(&g, 500, None, false);
        assert!(before.now.is_none());
        assert_eq!(before.next.as_ref().unwrap().title, "A");
        assert_eq!(before.fraction, None);
        assert_eq!(before.status, GuideStatus::Ready);
        let after = info_at(&g, 5000, None, false);
        assert!(after.now.is_none() && after.next.is_none());
        assert_eq!(after.fraction, None);
        assert_eq!(after.status, GuideStatus::Missing);
    }

    #[test]
    fn a_missing_end_shows_only_the_start_and_no_bar() {
        let g = vec![prog("A", 1000, 1000), prog("B", 3000, 4000)];
        let i = info_at(&g, 1500, Some(0), false);
        assert_eq!(i.now.as_ref().unwrap().title, "A");
        assert_eq!(i.fraction, None);
        assert_eq!(i.times_text().unwrap(), "from 00:16");
        assert_eq!(i.next.as_ref().unwrap().title, "B");
    }

    #[test]
    fn a_programme_across_midnight_keeps_one_fraction() {
        let day = 86_400;
        let g = vec![
            prog("Late", day - 1800, day + 1800),
            prog("Early", day + 1800, day + 5400),
        ];
        let i = info_at(&g, day + 900, Some(0), false);
        assert_eq!(i.fraction, Some(0.75));
        assert_eq!(i.times_text().unwrap(), "23:30 to 00:30, 15 min left");
        assert_eq!(i.next_text().unwrap(), "Next 00:30  Early");
    }

    #[test]
    fn the_tot_offset_moves_the_shown_times_across_a_dst_change() {
        let g = vec![prog("A", 82_800, 86_400 + 3600)];
        let winter = info_at(&g, 83_000, Some(0), false);
        let summer = info_at(&g, 83_000, Some(60), false);
        assert_eq!(
            winter.times_text().unwrap(),
            "23:00 to 01:00, 1 h 57 min left"
        );
        assert_eq!(
            summer.times_text().unwrap(),
            "00:00 to 02:00, 1 h 57 min left"
        );
        assert_eq!(winter.fraction, summer.fraction);
        assert_eq!(info_at(&g, 83_000, Some(-90), false).hm(82_800), "21:30");
    }

    #[test]
    fn an_empty_guide_reads_until_it_is_known_to_be_empty() {
        let reading = info_at(&[], 100, None, true);
        assert_eq!(reading.now_text(), "Reading the guide...");
        let missing = info_at(&[], 100, None, false);
        assert_eq!(missing.now_text(), "No guide data for this channel");
        let loaded = info_at(&[prog("A", 0, 1000)], 100, None, true);
        assert_eq!(loaded.status, GuideStatus::Ready);
    }

    #[test]
    fn the_programme_after_next_is_found() {
        let g = vec![prog("A", 0, 100), prog("B", 100, 200), prog("C", 200, 300)];
        let i = info_at(&g, 50, Some(0), false);
        assert_eq!(i.after.as_ref().unwrap().title, "C");
        assert!(i.after_text().unwrap().starts_with("Then 00:03"));
        assert_eq!(left_text(30), "under 1 min left");
        assert_eq!(left_text(23 * 60), "23 min left");
    }

    #[test]
    fn channel_up_and_down_wrap_and_skip_encrypted_channels() {
        let l = vec![
            entry("a", "1", false),
            entry("b", "2", true),
            entry("c", "3", false),
        ];
        let a = MediaId::new("t", "a");
        let c = MediaId::new("t", "c");
        assert_eq!(neighbour(&l, &a, 1), Some(2));
        assert_eq!(neighbour(&l, &c, 1), Some(0));
        assert_eq!(neighbour(&l, &a, -1), Some(2));
        assert_eq!(neighbour(&l, &c, -1), Some(0));
        let only = vec![entry("a", "1", false)];
        assert_eq!(neighbour(&only, &a, 1), None);
        assert_eq!(neighbour(&[], &a, 1), None);
        assert_eq!(neighbour(&l, &MediaId::new("t", "zz"), 1), None);
    }

    #[test]
    fn durations_read_like_a_guide() {
        assert_eq!(duration_text(45 * 60), "45 min");
        assert_eq!(duration_text(3600), "1 h");
        assert_eq!(duration_text(4500), "1 h 15 min");
        assert_eq!(duration_text(-5), "0 min");
    }

    #[test]
    fn the_meter_has_four_steps() {
        let got: Vec<usize> = [0, 1, 25, 26, 50, 51, 75, 76, 100]
            .iter()
            .map(|p| meter_bars(*p))
            .collect();
        assert_eq!(got, vec![0, 1, 1, 2, 2, 3, 3, 4, 4]);
        assert_eq!(
            reading_text(&SignalReading {
                locked: true,
                strength: 80,
                quality: 46
            }),
            "locked, level 80%, quality 46%"
        );
    }
}
