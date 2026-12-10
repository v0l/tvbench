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
    match percent {
        0 => 0,
        1..=25 => 1,
        26..=50 => 2,
        51..=75 => 3,
        _ => 4,
    }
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
