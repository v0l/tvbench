use crate::media::MediaId;

pub const STEP_SECS: i64 = 1800;
pub const HISTORY_SECS: i64 = 3600;
pub const HORIZON_SECS: i64 = 7 * 86400;

pub fn floor_step(t: i64) -> i64 {
    t.div_euclid(STEP_SECS) * STEP_SECS
}

pub fn ceil_step(t: i64) -> i64 {
    -floor_step(-t)
}

#[derive(Clone, Debug, PartialEq)]
pub struct EpgEvent {
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub description: String,
    pub genre: String,
    pub rating: String,
    pub crid_series: String,
    pub crid_episode: String,
}

impl EpgEvent {
    pub fn new(start: i64, end: i64, title: &str) -> EpgEvent {
        EpgEvent {
            start,
            end,
            title: title.to_string(),
            description: String::new(),
            genre: String::new(),
            rating: String::new(),
            crid_series: String::new(),
            crid_episode: String::new(),
        }
    }

    pub fn progress_at(&self, now: i64) -> Option<f32> {
        (now >= self.start && now < self.end && self.end > self.start)
            .then(|| (now - self.start) as f32 / (self.end - self.start) as f32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EpgChannel {
    pub id: MediaId,
    pub number: u32,
    pub name: String,
    pub encrypted: bool,
    pub hd: bool,
    pub radio: bool,
    pub favourite: bool,
    pub transponder: String,
    pub events: Vec<EpgEvent>,
    pub guide_loaded: bool,
    pub lcn: Option<u32>,
    pub bouquets: Vec<String>,
    pub logo: Option<String>,
}

impl EpgChannel {
    pub fn new(id: MediaId, number: u32, name: &str) -> EpgChannel {
        EpgChannel {
            id,
            number,
            name: name.to_string(),
            encrypted: false,
            hd: name.contains("HD"),
            radio: false,
            favourite: false,
            transponder: String::new(),
            events: Vec::new(),
            guide_loaded: false,
            lcn: None,
            bouquets: Vec::new(),
            logo: None,
        }
    }

    pub fn genre_group(&self) -> Option<Group> {
        let text = self.bouquets.join(" ").to_lowercase();
        for (key, g) in [
            ("entertainment", Group::Entertainment),
            ("movie", Group::Movies),
            ("film", Group::Movies),
            ("sport", Group::Sport),
            ("news", Group::News),
            ("kid", Group::Kids),
            ("child", Group::Kids),
            ("music", Group::Music),
        ] {
            if text.contains(key) {
                return Some(g);
            }
        }
        let mut counts: Vec<(Group, usize)> = Vec::new();
        for e in &self.events {
            let Some(g) = Group::from_genre(&e.genre) else {
                continue;
            };
            match counts.iter_mut().find(|(x, _)| *x == g) {
                Some((_, n)) => *n += 1,
                None => counts.push((g, 1)),
            }
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map(|(g, _)| g)
    }

    pub fn initials(&self) -> String {
        let mut out = String::new();
        for w in self.name.split_whitespace() {
            if w.eq_ignore_ascii_case("hd") {
                continue;
            }
            if let Some(c) = w.chars().next().filter(|c| c.is_alphanumeric()) {
                out.extend(c.to_uppercase());
            }
            if out.chars().count() >= 3 {
                break;
            }
        }
        if out.is_empty() {
            out = self.number.to_string();
        }
        out
    }

    fn first_ending_after(&self, t: i64) -> usize {
        self.events.partition_point(|e| e.end <= t)
    }

    fn first_starting_at_or_after(&self, t: i64) -> usize {
        self.events.partition_point(|e| e.start < t)
    }

    pub fn at(&self, t: i64) -> Option<&EpgEvent> {
        let i = self.first_ending_after(t);
        self.events.get(i).filter(|e| e.start <= t)
    }

    pub fn now_next(&self, now: i64) -> (Option<&EpgEvent>, Option<&EpgEvent>) {
        let i = self.first_ending_after(now);
        match self.events.get(i) {
            Some(e) if e.start <= now => (Some(e), self.events.get(i + 1)),
            other => (None, other),
        }
    }
}

pub fn sanitise(mut events: Vec<EpgEvent>) -> Vec<EpgEvent> {
    events.retain(|e| e.end > e.start);
    events.sort_by_key(|e| (e.start, e.end));
    events.dedup_by_key(|e| e.start);
    for i in 1..events.len() {
        let next_start = events[i].start;
        if events[i - 1].end > next_start {
            events[i - 1].end = next_start;
        }
    }
    events.retain(|e| e.end > e.start);
    events
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    All,
    Favourites,
    Tv,
    Radio,
    Hd,
    FreeToAir,
    Encrypted,
    Entertainment,
    Movies,
    Sport,
    News,
    Kids,
    Music,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::All,
        Group::Favourites,
        Group::Tv,
        Group::Radio,
        Group::Hd,
        Group::FreeToAir,
        Group::Encrypted,
    ];

    pub const GENRES: [Group; 6] = [
        Group::Entertainment,
        Group::Movies,
        Group::Sport,
        Group::News,
        Group::Kids,
        Group::Music,
    ];

    pub fn from_genre(label: &str) -> Option<Group> {
        match label {
            "Entertainment" => Some(Group::Entertainment),
            "Movie" => Some(Group::Movies),
            "Sport" => Some(Group::Sport),
            "News" => Some(Group::News),
            "Children" => Some(Group::Kids),
            "Music" => Some(Group::Music),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Group::All => "All",
            Group::Favourites => "Favourites",
            Group::Tv => "TV",
            Group::Radio => "Radio",
            Group::Hd => "HD",
            Group::FreeToAir => "Free to air",
            Group::Encrypted => "Encrypted",
            Group::Entertainment => "Entertainment",
            Group::Movies => "Movies",
            Group::Sport => "Sport",
            Group::News => "News",
            Group::Kids => "Kids",
            Group::Music => "Music",
        }
    }

    pub fn matches(self, c: &EpgChannel) -> bool {
        match self {
            Group::All => true,
            Group::Favourites => c.favourite,
            Group::Tv => !c.radio,
            Group::Radio => c.radio,
            Group::Hd => c.hd,
            Group::FreeToAir => !c.encrypted,
            Group::Encrypted => c.encrypted,
            g => c.genre_group() == Some(g),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Event(usize),
    NoGuide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub start: i64,
    pub end: i64,
    pub clipped_left: bool,
    pub clipped_right: bool,
}

#[derive(Clone, Debug)]
pub struct EpgModel {
    channels: Vec<EpgChannel>,
    visible: Vec<usize>,
    group: Group,
    window_start: i64,
    window_secs: i64,
    focus_row: usize,
    focus_time: i64,
    now: i64,
    following: bool,
    genres: Vec<Group>,
}

impl EpgModel {
    pub fn new(channels: Vec<EpgChannel>, now: i64, window_secs: i64) -> EpgModel {
        let mut m = EpgModel {
            channels,
            visible: Vec::new(),
            group: Group::All,
            window_start: floor_step(now),
            window_secs: window_secs.max(STEP_SECS),
            focus_row: 0,
            focus_time: now,
            now,
            following: true,
            genres: Vec::new(),
        };
        for i in 0..m.channels.len() {
            m.note_genre(i);
        }
        m.rebuild_visible();
        m.normalise();
        m
    }

    fn rebuild_visible(&mut self) {
        let g = self.group;
        self.visible = self
            .channels
            .iter()
            .enumerate()
            .filter(|(_, c)| g.matches(c))
            .map(|(i, _)| i)
            .collect();
    }

    pub fn now(&self) -> i64 {
        self.now
    }

    pub fn set_now(&mut self, now: i64) {
        self.now = now;
        if self.following {
            self.reanchor();
        }
    }

    pub fn following(&self) -> bool {
        self.following
    }

    pub fn follow_now(&mut self) {
        self.following = true;
        self.reanchor();
    }

    fn reanchor(&mut self) {
        if self.now < self.window_start || self.now >= self.window_end() {
            self.window_start = self.clamp_window_start(floor_step(self.now));
        }
        self.focus_time = self.now;
        self.normalise();
    }

    fn resume_following_if_on_now(&mut self) {
        self.following = self
            .focused_block()
            .is_some_and(|b| b.start <= self.now && self.now < b.end);
    }

    pub fn group(&self) -> Group {
        self.group
    }

    pub fn groups_present(&self) -> Vec<Group> {
        let mut out = Group::ALL.to_vec();
        out.extend(Group::GENRES.iter().filter(|g| self.genres.contains(g)));
        out
    }

    fn note_genre(&mut self, idx: usize) {
        if let Some(g) = self.channels[idx].genre_group()
            && !self.genres.contains(&g)
        {
            self.genres.push(g);
        }
    }

    pub fn window_start(&self) -> i64 {
        self.window_start
    }

    pub fn window_secs(&self) -> i64 {
        self.window_secs
    }

    pub fn window_end(&self) -> i64 {
        self.window_start + self.window_secs
    }

    pub fn focus_row(&self) -> usize {
        self.focus_row
    }

    pub fn focus_time(&self) -> i64 {
        self.focus_time
    }

    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    pub fn count(&self) -> usize {
        self.visible.len()
    }

    pub fn channel(&self, row: usize) -> Option<&EpgChannel> {
        self.visible.get(row).map(|i| &self.channels[*i])
    }

    pub fn channels(&self) -> &[EpgChannel] {
        &self.channels
    }

    pub fn focused_channel(&self) -> Option<&EpgChannel> {
        self.channel(self.focus_row)
    }

    pub fn row_of(&self, id: &MediaId) -> Option<usize> {
        self.visible
            .iter()
            .position(|i| self.channels[*i].id == *id)
    }

    pub fn min_window_start(&self) -> i64 {
        floor_step(self.now - HISTORY_SECS)
    }

    pub fn max_window_start(&self) -> i64 {
        (floor_step(self.now) + HORIZON_SECS - self.window_secs).max(self.min_window_start())
    }

    fn clamp_window_start(&self, t: i64) -> i64 {
        t.clamp(self.min_window_start(), self.max_window_start())
    }

    pub fn set_window_secs(&mut self, secs: i64) {
        let secs = secs.max(STEP_SECS);
        if secs != self.window_secs {
            self.window_secs = secs;
            self.window_start = self.clamp_window_start(self.window_start);
            self.normalise();
        }
    }

    pub fn set_group(&mut self, g: Group) {
        let keep = self.focused_channel().map(|c| c.id.clone());
        self.group = g;
        self.rebuild_visible();
        self.focus_row = keep.and_then(|id| self.row_of(&id)).unwrap_or(0);
        self.normalise();
    }

    pub fn set_logos(&mut self, logos: &[(MediaId, String)]) {
        for (id, url) in logos {
            if let Some(c) = self.channels.iter_mut().find(|c| c.id == *id) {
                c.logo = Some(url.clone());
            }
        }
    }

    pub fn set_events(&mut self, id: &MediaId, events: Vec<EpgEvent>) {
        let keep = self.focused_channel().map(|c| c.id.clone());
        if let Some(i) = self.channels.iter().position(|c| c.id == *id) {
            self.channels[i].events = sanitise(events);
            self.channels[i].guide_loaded = true;
            self.note_genre(i);
        }
        if let Some(id) = keep {
            self.focus_row = self.row_of(&id).unwrap_or(self.focus_row);
        }
        self.normalise();
    }

    pub fn invalidate_guides(&mut self) {
        for c in &mut self.channels {
            c.guide_loaded = false;
        }
    }

    pub fn rows_missing_guide(&self, from: usize, to: usize, max: usize) -> Vec<MediaId> {
        let to = to.min(self.visible.len());
        (from.min(to)..to)
            .map(|r| &self.channels[self.visible[r]])
            .filter(|c| !c.guide_loaded)
            .take(max)
            .map(|c| c.id.clone())
            .collect()
    }

    pub fn row_ids(&self, from: usize, to: usize) -> Vec<MediaId> {
        let to = to.min(self.visible.len());
        (from.min(to)..to)
            .map(|r| self.channels[self.visible[r]].id.clone())
            .collect()
    }

    pub fn blocks(&self, row: usize) -> Vec<Block> {
        let Some(c) = self.channel(row) else {
            return Vec::new();
        };
        let (a, b) = (self.window_start, self.window_end());
        let from = c.first_ending_after(a);
        let to = c.first_starting_at_or_after(b);
        if from >= to {
            return vec![Block {
                kind: BlockKind::NoGuide,
                start: a,
                end: b,
                clipped_left: false,
                clipped_right: false,
            }];
        }
        (from..to)
            .map(|i| {
                let e = &c.events[i];
                Block {
                    kind: BlockKind::Event(i),
                    start: e.start.max(a),
                    end: e.end.min(b),
                    clipped_left: e.start < a,
                    clipped_right: e.end > b,
                }
            })
            .collect()
    }

    pub fn focused_block(&self) -> Option<Block> {
        self.blocks(self.focus_row)
            .into_iter()
            .find(|b| self.focus_time >= b.start && self.focus_time < b.end)
    }

    pub fn focused_event(&self) -> Option<&EpgEvent> {
        let b = self.focused_block()?;
        match b.kind {
            BlockKind::Event(i) => self.focused_channel()?.events.get(i),
            BlockKind::NoGuide => None,
        }
    }

    pub fn fraction(&self, t: i64) -> f32 {
        (t - self.window_start) as f32 / self.window_secs as f32
    }

    pub fn now_fraction(&self) -> Option<f32> {
        let f = self.fraction(self.now);
        (0.0..1.0).contains(&f).then_some(f)
    }

    fn normalise(&mut self) {
        self.focus_row = self.focus_row.min(self.visible.len().saturating_sub(1));
        self.focus_time = self
            .focus_time
            .clamp(self.window_start, self.window_end() - 1);
        let blocks = self.blocks(self.focus_row);
        if blocks.is_empty()
            || blocks
                .iter()
                .any(|b| self.focus_time >= b.start && self.focus_time < b.end)
        {
            return;
        }
        let next = blocks.iter().find(|b| b.start >= self.focus_time);
        self.focus_time = match next {
            Some(b) => b.start,
            None => blocks.last().map(|b| b.end - 1).unwrap_or(self.focus_time),
        };
    }

    pub fn up(&mut self) -> bool {
        if self.focus_row == 0 {
            return false;
        }
        self.focus_row -= 1;
        self.normalise();
        true
    }

    pub fn down(&mut self) -> bool {
        if self.focus_row + 1 >= self.visible.len() {
            return false;
        }
        self.focus_row += 1;
        self.normalise();
        true
    }

    pub fn page(&mut self, forward: bool, rows: usize) -> bool {
        let before = self.focus_row;
        let rows = rows.max(1);
        self.focus_row = if forward {
            (self.focus_row + rows).min(self.visible.len().saturating_sub(1))
        } else {
            self.focus_row.saturating_sub(rows)
        };
        self.normalise();
        self.focus_row != before
    }

    pub fn jump_to_number(&mut self, number: u32) -> bool {
        let row = self
            .visible
            .iter()
            .position(|i| self.channels[*i].number == number)
            .or_else(|| {
                self.visible
                    .iter()
                    .position(|i| self.channels[*i].number > number)
            })
            .or(self.visible.len().checked_sub(1));
        match row {
            Some(r) => {
                self.focus_row = r;
                self.normalise();
                true
            }
            None => false,
        }
    }

    pub fn jump_to_row(&mut self, row: usize) {
        self.focus_row = row;
        self.normalise();
    }

    pub fn toggle_favourite(&mut self, row: usize) -> Option<(MediaId, bool)> {
        let idx = *self.visible.get(row)?;
        let keep = self.focused_channel().map(|c| c.id.clone());
        let c = &mut self.channels[idx];
        c.favourite = !c.favourite;
        let out = (c.id.clone(), c.favourite);
        self.rebuild_visible();
        self.focus_row = keep
            .and_then(|id| self.row_of(&id))
            .unwrap_or_else(|| row.min(self.visible.len().saturating_sub(1)));
        self.normalise();
        Some(out)
    }

    pub fn focus_block_index(&mut self, row: usize, index: usize) {
        let start = self.blocks(row).get(index).map(|b| b.start);
        if let Some(t) = start {
            self.focus_block_at(row, t);
        } else {
            self.jump_to_row(row);
        }
    }

    pub fn focus_block_at(&mut self, row: usize, t: i64) {
        self.focus_row = row;
        self.focus_time = t;
        self.normalise();
        self.resume_following_if_on_now();
    }

    fn focused_index(&self) -> Option<usize> {
        match self.focused_block()?.kind {
            BlockKind::Event(i) => Some(i),
            BlockKind::NoGuide => None,
        }
    }

    pub fn left(&mut self) -> bool {
        let moved = self.step_left();
        if moved {
            self.following = false;
        }
        moved
    }

    pub fn right(&mut self) -> bool {
        let moved = self.step_right();
        if moved {
            self.following = false;
        }
        moved
    }

    fn step_left(&mut self) -> bool {
        let blocks = self.blocks(self.focus_row);
        let Some(at) = blocks
            .iter()
            .position(|b| self.focus_time >= b.start && self.focus_time < b.end)
        else {
            return false;
        };
        if at > 0 {
            self.focus_time = blocks[at - 1].start;
            return true;
        }
        let previous = match (self.focused_index(), self.focused_channel()) {
            (Some(i), Some(c)) if i > 0 => Some(c.events[i - 1].start),
            _ => None,
        };
        match previous {
            Some(start) => {
                self.window_start = self.clamp_window_start(floor_step(start));
                self.focus_time = start.max(self.window_start);
                self.normalise();
                true
            }
            None => {
                let before = self.window_start;
                self.window_start = self.clamp_window_start(self.window_start - STEP_SECS);
                self.normalise();
                self.window_start != before
            }
        }
    }

    fn step_right(&mut self) -> bool {
        let blocks = self.blocks(self.focus_row);
        let Some(at) = blocks
            .iter()
            .position(|b| self.focus_time >= b.start && self.focus_time < b.end)
        else {
            return false;
        };
        if at + 1 < blocks.len() {
            self.focus_time = blocks[at + 1].start;
            return true;
        }
        let next = match (self.focused_index(), self.focused_channel()) {
            (Some(i), Some(c)) => c.events.get(i + 1).map(|e| (e.start, e.end - e.start)),
            _ => None,
        };
        match next {
            Some((start, len)) => {
                let need = ceil_step(start + len.min(STEP_SECS) - self.window_secs);
                if need > self.window_start {
                    self.window_start = self.clamp_window_start(need);
                }
                self.focus_time = start;
                self.normalise();
                true
            }
            None => {
                let before = self.window_start;
                self.window_start = self.clamp_window_start(self.window_start + STEP_SECS);
                self.normalise();
                self.window_start != before
            }
        }
    }

    pub fn with_window_start(&mut self, start: i64) {
        self.window_start = self.clamp_window_start(floor_step(start));
        self.following = false;
        self.normalise();
    }

    pub fn window_to_now(&mut self) {
        self.window_start = self.clamp_window_start(floor_step(self.now));
        self.follow_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000;
    const HOUR: i64 = 3600;

    fn ev(a: i64, b: i64, t: &str) -> EpgEvent {
        EpgEvent::new(T0 + a, T0 + b, t)
    }

    fn chan(n: u32, name: &str, events: Vec<EpgEvent>) -> EpgChannel {
        let mut c = EpgChannel::new(MediaId::new("t", format!("c{n}")), n, name);
        c.events = sanitise(events);
        c.guide_loaded = true;
        c
    }

    fn model() -> EpgModel {
        let a = chan(
            1,
            "One HD",
            vec![
                ev(-1800, 1200, "Early"),
                ev(1200, 5400, "Long"),
                ev(5400, 7200, "Short"),
            ],
        );
        let b = chan(2, "Two", vec![ev(0, 1800, "A"), ev(2700, 3600, "B")]);
        let c = chan(3, "Three", Vec::new());
        EpgModel::new(vec![a, b, c], T0 + 600, 3 * HOUR)
    }

    #[test]
    fn events_are_placed_by_time_and_clipped_at_the_window_edges() {
        let m = model();
        let b = m.blocks(0);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].start, b[0].end), (T0, T0 + 1200));
        assert!(b[0].clipped_left && !b[0].clipped_right);
        assert_eq!((b[1].start, b[1].end), (T0 + 1200, T0 + 5400));
        assert_eq!((b[2].start, b[2].end), (T0 + 5400, T0 + 7200));
        assert!((m.fraction(T0 + 5400) - 0.5).abs() < 1e-6);
        let mut m = model();
        m.set_window_secs(HOUR);
        let b = m.blocks(0);
        assert_eq!(b.len(), 2);
        assert!(b[1].clipped_right);
        assert_eq!(b[1].end, T0 + HOUR);
    }

    #[test]
    fn gaps_are_blank_and_a_channel_without_guide_is_one_no_guide_block() {
        let m = model();
        let b = m.blocks(1);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].end, T0 + 1800);
        assert_eq!(b[1].start, T0 + 2700);
        let none = m.blocks(2);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].kind, BlockKind::NoGuide);
        assert_eq!(
            (none[0].start, none[0].end),
            (m.window_start(), m.window_end())
        );
    }

    #[test]
    fn the_now_line_sits_at_its_fraction_and_leaves_with_the_window() {
        let mut m = model();
        let f = m.now_fraction().unwrap();
        assert!((f - 600.0 / (3.0 * HOUR as f32)).abs() < 1e-6);
        m.set_window_secs(HOUR);
        m.window_start = T0 + 2 * HOUR;
        m.normalise();
        assert_eq!(m.now_fraction(), None);
    }

    #[test]
    fn moving_between_channels_picks_the_block_overlapping_the_focus_time() {
        let mut m = model();
        m.focus_block_at(0, T0 + 3000);
        assert_eq!(m.focused_event().unwrap().title, "Long");
        assert!(m.down());
        assert_eq!(m.focused_event().unwrap().title, "B");
        assert_eq!(m.focus_time(), T0 + 3000);
        assert!(m.up());
        assert_eq!(m.focused_event().unwrap().title, "Long");
        m.focus_block_at(1, T0 + 2000);
        assert_eq!(m.focused_event().unwrap().title, "B");
        assert_eq!(m.focus_time(), T0 + 2700, "a gap snaps to the next block");
    }

    #[test]
    fn moving_onto_a_channel_without_guide_focuses_its_no_guide_block() {
        let mut m = model();
        m.jump_to_row(1);
        assert!(m.down());
        assert!(m.focused_event().is_none());
        assert_eq!(m.focused_block().unwrap().kind, BlockKind::NoGuide);
        assert!(!m.down());
    }

    #[test]
    fn left_and_right_walk_the_programmes_of_the_focused_channel() {
        let mut m = model();
        m.focus_block_at(0, T0 + 600);
        assert_eq!(m.focused_event().unwrap().title, "Early");
        assert!(m.right());
        assert_eq!(m.focused_event().unwrap().title, "Long");
        assert!(m.right());
        assert_eq!(m.focused_event().unwrap().title, "Short");
        assert!(m.left());
        assert_eq!(m.focused_event().unwrap().title, "Long");
    }

    #[test]
    fn right_at_the_edge_scrolls_time_to_show_the_next_programme() {
        let mut m = model();
        m.set_window_secs(HOUR);
        m.focus_block_at(0, T0 + 1500);
        assert_eq!(m.focused_event().unwrap().title, "Long");
        let ws = m.window_start();
        assert!(m.right());
        assert_eq!(m.focused_event().unwrap().title, "Short");
        assert!(m.window_start() > ws);
        assert!(m.focus_time() < m.window_end());
        let b = m.focused_block().unwrap();
        assert!(b.end - b.start >= 1800.min(m.window_secs()), "{b:?}");
    }

    #[test]
    fn left_at_the_edge_scrolls_back_to_an_earlier_programme() {
        let mut m = model();
        m.set_window_secs(HOUR);
        m.focus_block_at(0, T0 + 5500);
        m.window_start = T0 + 5400;
        m.set_window_secs(HOUR);
        m.focus_block_at(0, T0 + 5500);
        assert_eq!(m.focused_event().unwrap().title, "Short");
        assert!(m.left());
        assert_eq!(m.focused_event().unwrap().title, "Long");
        assert!(m.window_start() <= T0 + 1200 || m.focus_time() >= m.window_start());
    }

    #[test]
    fn right_past_the_last_programme_keeps_scrolling_time_and_focus_stays_valid() {
        let mut m = model();
        m.jump_to_row(1);
        let mut n = 0;
        while m.right() && n < 40 {
            n += 1;
            assert!(m.focused_block().is_some());
        }
        assert!(n > 3);
        assert!(m.window_start() <= m.max_window_start());
    }

    #[test]
    fn groups_filter_the_visible_rows_and_keep_the_focused_channel_when_it_stays() {
        let mut m = model();
        m.channels[1].favourite = true;
        m.channels[1].encrypted = true;
        m.jump_to_row(1);
        m.set_group(Group::Favourites);
        assert_eq!(m.count(), 1);
        assert_eq!(m.focused_channel().unwrap().number, 2);
        m.set_group(Group::Hd);
        assert_eq!(m.count(), 1);
        assert_eq!(m.focused_channel().unwrap().number, 1);
        m.set_group(Group::Encrypted);
        assert_eq!(m.count(), 1);
        m.set_group(Group::FreeToAir);
        assert_eq!(m.count(), 2);
        m.set_group(Group::Radio);
        assert_eq!(m.count(), 0);
        assert!(m.focused_block().is_none());
        m.set_group(Group::All);
        assert_eq!(m.count(), 3);
    }

    #[test]
    fn genre_groups_come_from_bouquets_first_then_from_the_guide_and_only_show_when_present() {
        let mut m = model();
        assert_eq!(m.groups_present(), Group::ALL.to_vec());
        m.channels[0].bouquets = vec!["Freesat Sports".into()];
        m.channels[1].events[0].genre = "Movie".into();
        m.channels[1].events[1].genre = "Movie".into();
        m.channels[1].events[0].genre = "Movie".into();
        let id = m.channels[1].id.clone();
        let evs = m.channels[1].events.clone();
        m.set_events(&id, evs);
        let id = m.channels[0].id.clone();
        let evs = m.channels[0].events.clone();
        m.set_events(&id, evs);
        assert_eq!(m.channels[0].genre_group(), Some(Group::Sport));
        assert_eq!(m.channels[1].genre_group(), Some(Group::Movies));
        assert_eq!(m.channels[2].genre_group(), None);
        let present = m.groups_present();
        assert_eq!(&present[7..], &[Group::Movies, Group::Sport]);
        m.set_group(Group::Sport);
        assert_eq!(m.count(), 1);
        assert_eq!(m.focused_channel().unwrap().number, 1);
        m.set_group(Group::Movies);
        assert_eq!(m.focused_channel().unwrap().number, 2);
    }

    #[test]
    fn number_entry_jumps_to_the_channel_or_the_next_higher_one() {
        let chans: Vec<EpgChannel> = [1u32, 2, 3, 100, 101, 105, 200]
            .iter()
            .map(|n| chan(*n, &format!("C{n}"), Vec::new()))
            .collect();
        let mut m = EpgModel::new(chans, T0, 3 * HOUR);
        assert!(m.jump_to_number(101));
        assert_eq!(m.focused_channel().unwrap().number, 101);
        assert!(m.jump_to_number(102));
        assert_eq!(m.focused_channel().unwrap().number, 105);
        assert!(m.jump_to_number(999));
        assert_eq!(m.focused_channel().unwrap().number, 200);
        assert!(m.jump_to_number(1));
        assert_eq!(m.focus_row(), 0);
    }

    #[test]
    fn paging_moves_a_page_of_channels_and_stops_at_the_ends() {
        let chans: Vec<EpgChannel> = (1..=50).map(|n| chan(n, "x", Vec::new())).collect();
        let mut m = EpgModel::new(chans, T0, 3 * HOUR);
        assert!(m.page(true, 9));
        assert_eq!(m.focus_row(), 9);
        m.page(true, 100);
        assert_eq!(m.focus_row(), 49);
        assert!(!m.page(true, 9));
        m.page(false, 9);
        assert_eq!(m.focus_row(), 40);
    }

    #[test]
    fn late_events_fill_in_without_losing_the_focused_channel() {
        let mut m = model();
        m.jump_to_row(2);
        assert!(m.focused_event().is_none());
        m.set_events(
            &MediaId::new("t", "c3"),
            vec![ev(0, 3600, "Arrived"), ev(0, 3600, "Duplicate")],
        );
        assert_eq!(m.focus_row(), 2);
        assert_eq!(m.focused_event().unwrap().title, "Arrived");
    }

    #[test]
    fn toggling_a_favourite_updates_the_group_and_keeps_the_focus_on_a_valid_row() {
        let mut m = model();
        let (id, on) = m.toggle_favourite(1).unwrap();
        assert!(on && id == MediaId::new("t", "c2"));
        m.set_group(Group::Favourites);
        assert_eq!(m.count(), 1);
        let (_, on) = m.toggle_favourite(0).unwrap();
        assert!(!on);
        assert_eq!(m.count(), 0);
        assert!(m.focused_block().is_none());
        assert!(m.toggle_favourite(0).is_none());
    }

    #[test]
    fn sanitise_removes_overlaps_and_empty_events() {
        let got = sanitise(vec![ev(0, 100, "a"), ev(50, 200, "b"), ev(300, 300, "z")]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].end, T0 + 50);
    }

    #[test]
    fn now_and_next_come_from_the_sorted_events() {
        let m = model();
        let c = m.channel(0).unwrap();
        let (n, x) = c.now_next(T0 + 2000);
        assert_eq!(n.unwrap().title, "Long");
        assert_eq!(x.unwrap().title, "Short");
        let (n, x) = m.channel(1).unwrap().now_next(T0 + 2000);
        assert!(n.is_none());
        assert_eq!(x.unwrap().title, "B");
        assert!((n.map(|e| e.progress_at(T0)).unwrap_or(None)).is_none());
        assert_eq!(c.events[1].progress_at(T0 + 1200 + 2100), Some(0.5));
    }

    #[test]
    fn initials_skip_the_hd_marker() {
        let c = EpgChannel::new(MediaId::new("t", "x"), 7, "BBC One NI HD");
        assert_eq!(c.initials(), "BON");
        let c = EpgChannel::new(MediaId::new("t", "x"), 7, "");
        assert_eq!(c.initials(), "7");
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn random_channels(rng: &mut Rng) -> Vec<EpgChannel> {
        let n = 1 + rng.below(12) as u32;
        (1..=n)
            .map(|k| {
                let mut events = Vec::new();
                if rng.below(4) != 0 {
                    let mut t = -(rng.below(5000) as i64) - 2000;
                    for _ in 0..rng.below(14) {
                        let len = 300 + rng.below(9000) as i64;
                        let gap = if rng.below(3) == 0 {
                            rng.below(3000) as i64
                        } else {
                            0
                        };
                        events.push(ev(t + gap, t + gap + len, "e"));
                        t += gap + len - rng.below(400) as i64;
                    }
                }
                let mut c = chan(k, "c", events);
                c.hd = rng.below(2) == 0;
                c.favourite = rng.below(3) == 0;
                c
            })
            .collect()
    }

    #[test]
    fn focus_follows_now_until_the_user_moves_in_time() {
        let mut m = model();
        m.focus_block_at(0, T0 + 600);
        assert!(m.following());
        m.set_now(T0 + 1300);
        assert_eq!(m.focused_event().unwrap().title, "Long");
        assert!(m.left());
        assert!(!m.following());
        m.set_now(T0 + 1400);
        assert_eq!(m.focused_event().unwrap().title, "Early");
        m.window_to_now();
        assert!(m.following());
        assert_eq!(m.focused_event().unwrap().title, "Long");
    }

    #[test]
    fn a_programme_ending_exactly_at_now_is_past_and_the_next_is_on_now() {
        let mut m = model();
        m.set_now(T0 + 1200);
        assert_eq!(m.focused_event().unwrap().title, "Long");
        m.set_now(T0 + 1199);
        assert_eq!(m.focused_event().unwrap().title, "Early");
    }

    #[test]
    fn property_blocks_never_overlap_and_focus_is_always_on_a_block() {
        let mut rng = Rng(0x9E3779B97F4A7C15);
        for round in 0..300 {
            let mut m = EpgModel::new(
                random_channels(&mut rng),
                T0 + rng.below(4000) as i64,
                3 * HOUR,
            );
            for step in 0..60 {
                match rng.below(10) {
                    0 => {
                        m.up();
                    }
                    1 => {
                        m.down();
                    }
                    2 | 3 => {
                        m.left();
                    }
                    4 | 5 => {
                        m.right();
                    }
                    6 => {
                        m.page(rng.below(2) == 0, 1 + rng.below(5) as usize);
                    }
                    7 => m.set_window_secs(
                        [HOUR, 2 * HOUR, 3 * HOUR, 5 * HOUR][rng.below(4) as usize],
                    ),
                    8 => m.set_now(m.now() + 60 * rng.below(40) as i64),
                    _ => m.set_group(Group::ALL[rng.below(7) as usize]),
                }
                for row in 0..m.count() {
                    let blocks = m.blocks(row);
                    assert!(!blocks.is_empty(), "round {round} step {step}");
                    for w in blocks.windows(2) {
                        assert!(
                            w[0].end <= w[1].start,
                            "round {round} step {step} row {row}: {w:?}"
                        );
                    }
                    for b in &blocks {
                        assert!(b.start >= m.window_start() && b.end <= m.window_end());
                        assert!(b.end > b.start);
                    }
                }
                if m.count() > 0 {
                    assert!(m.focus_time() >= m.window_start() && m.focus_time() < m.window_end());
                    assert!(
                        m.focused_block().is_some(),
                        "round {round} step {step}: focus {} row {} window {}..{}",
                        m.focus_time(),
                        m.focus_row(),
                        m.window_start(),
                        m.window_end()
                    );
                }
            }
        }
    }
}
