#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    RowStart,
    RowEnd,
    First,
    Last,
    PageUp,
    PageDown,
}

pub const PAGE_ROWS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Tab(bool),
    Jump(Jump),
    Point(usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Moved,
    Blocked(Key),
    Select,
    LongSelect,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Stop,
    Wrap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Strip,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Remembered,
    Column,
}

#[derive(Clone, Debug)]
pub struct RowSpec {
    pub len: usize,
    pub wrap: Wrap,
    pub kind: RowKind,
    pub spans: Vec<(f32, f32)>,
}

impl RowSpec {
    pub fn strip(len: usize) -> Self {
        Self {
            len,
            wrap: Wrap::Stop,
            kind: RowKind::Strip,
            spans: Vec::new(),
        }
    }

    pub fn bar(len: usize) -> Self {
        Self {
            len,
            wrap: Wrap::Wrap,
            kind: RowKind::Bar,
            spans: Vec::new(),
        }
    }

    pub fn with_spans(mut self, spans: Vec<(f32, f32)>) -> Self {
        self.spans = spans;
        self
    }

    fn span(&self, col: usize) -> (f32, f32) {
        match self.spans.get(col) {
            Some(s) => *s,
            None => (
                col as f32 / self.len as f32,
                (col + 1) as f32 / self.len as f32,
            ),
        }
    }

    fn centre(&self, col: usize) -> f32 {
        let s = self.span(col);
        (s.0 + s.1) / 2.0
    }

    fn col_at(&self, x: f32) -> usize {
        let gap = |c: usize| {
            let s = self.span(c);
            if x < s.0 {
                s.0 - x
            } else if x > s.1 {
                x - s.1
            } else {
                0.0
            }
        };
        (0..self.len)
            .min_by(|a, b| {
                gap(*a)
                    .partial_cmp(&gap(*b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Focus {
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Debug)]
pub struct FocusGrid {
    rows: Vec<RowSpec>,
    remembered: Vec<usize>,
    focus: Focus,
    align: Align,
    goal: Option<f32>,
}

impl FocusGrid {
    pub fn new(rows: Vec<RowSpec>) -> Self {
        let remembered = vec![0; rows.len()];
        let mut g = Self {
            rows,
            remembered,
            focus: Focus { row: 0, col: 0 },
            align: Align::Remembered,
            goal: None,
        };
        g.focus.row = g.first_non_empty().unwrap_or(0);
        g
    }

    pub fn aligned(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    fn first_non_empty(&self) -> Option<usize> {
        self.rows.iter().position(|r| r.len > 0)
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    pub fn rows(&self) -> &[RowSpec] {
        &self.rows
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn remembered(&self, row: usize) -> usize {
        self.remembered.get(row).copied().unwrap_or(0)
    }

    pub fn set_focus(&mut self, row: usize, col: usize) {
        if row >= self.rows.len() || self.rows[row].len == 0 {
            return;
        }
        let col = col.min(self.rows[row].len - 1);
        self.focus = Focus { row, col };
        self.remembered[row] = col;
        self.goal = None;
    }

    pub fn set_row_len(&mut self, row: usize, len: usize) {
        if row >= self.rows.len() {
            return;
        }
        self.rows[row].len = len;
        if self.remembered[row] >= len {
            self.remembered[row] = len.saturating_sub(1);
        }
        if self.focus.row == row {
            if len == 0 {
                self.relocate();
            } else if self.focus.col >= len {
                self.focus.col = len - 1;
            }
        }
    }

    fn relocate(&mut self) {
        let n = self.rows.len();
        for d in 1..n {
            for r in [self.focus.row.checked_sub(d), Some(self.focus.row + d)]
                .into_iter()
                .flatten()
            {
                if r < n && self.rows[r].len > 0 {
                    let c = self.remembered[r].min(self.rows[r].len - 1);
                    self.focus = Focus { row: r, col: c };
                    return;
                }
            }
        }
    }

    pub fn press(&mut self, key: Key) -> Action {
        match key {
            Key::Select => Action::Select,
            Key::Back => Action::Back,
            Key::Left | Key::Right => self.horizontal(key),
            Key::Up | Key::Down => self.vertical(key),
        }
    }

    pub fn navigate(&mut self, n: Nav) -> bool {
        match n {
            Nav::Tab(forward) => self.tab(forward),
            Nav::Jump(j) => self.jump(j),
            Nav::Point(r, c) => self.focus_at(r, c),
        }
    }

    pub fn set_remembered(&mut self, row: usize, col: usize) {
        if row < self.rows.len() && self.rows[row].len > 0 {
            self.remembered[row] = col.min(self.rows[row].len - 1);
        }
    }

    pub fn focus_at(&mut self, row: usize, col: usize) -> bool {
        let before = self.focus;
        self.set_focus(row, col);
        self.focus != before
    }

    pub fn tab(&mut self, forward: bool) -> bool {
        let f = self.focus;
        let to = if forward {
            if f.col + 1 < self.rows[f.row].len {
                Some((f.row, f.col + 1))
            } else {
                (f.row + 1..self.rows.len())
                    .find(|r| self.rows[*r].len > 0)
                    .map(|r| (r, 0))
            }
        } else if f.col > 0 {
            Some((f.row, f.col - 1))
        } else {
            (0..f.row)
                .rev()
                .find(|r| self.rows[*r].len > 0)
                .map(|r| (r, self.rows[r].len - 1))
        };
        match to {
            Some((r, c)) => self.focus_at(r, c),
            None => false,
        }
    }

    pub fn jump(&mut self, j: Jump) -> bool {
        let before = self.focus;
        match j {
            Jump::RowStart => self.set_focus(before.row, 0),
            Jump::RowEnd => {
                let len = self.rows[before.row].len;
                if len > 0 {
                    self.set_focus(before.row, len - 1);
                }
            }
            Jump::First => {
                if let Some(r) = self.first_non_empty() {
                    self.set_focus(r, 0);
                }
            }
            Jump::Last => {
                if let Some(r) = (0..self.rows.len()).rev().find(|r| self.rows[*r].len > 0) {
                    self.set_focus(r, self.rows[r].len - 1);
                }
            }
            Jump::PageUp | Jump::PageDown => {
                let key = if j == Jump::PageDown {
                    Key::Down
                } else {
                    Key::Up
                };
                for _ in 0..PAGE_ROWS {
                    if self.vertical(key) != Action::Moved {
                        break;
                    }
                }
            }
        }
        self.focus != before
    }

    fn horizontal(&mut self, key: Key) -> Action {
        let row = &self.rows[self.focus.row];
        if row.len == 0 {
            return Action::Blocked(key);
        }
        let col = self.focus.col;
        let next = match key {
            Key::Left => {
                if col > 0 {
                    col - 1
                } else if row.wrap == Wrap::Wrap {
                    row.len - 1
                } else {
                    return Action::Blocked(key);
                }
            }
            _ => {
                if col + 1 < row.len {
                    col + 1
                } else if row.wrap == Wrap::Wrap {
                    0
                } else {
                    return Action::Blocked(key);
                }
            }
        };
        if next == col {
            return Action::Blocked(key);
        }
        self.focus.col = next;
        self.remembered[self.focus.row] = next;
        self.goal = None;
        Action::Moved
    }

    fn vertical(&mut self, key: Key) -> Action {
        let n = self.rows.len();
        let mut r = self.focus.row;
        loop {
            r = match key {
                Key::Up => match r.checked_sub(1) {
                    Some(v) => v,
                    None => return Action::Blocked(key),
                },
                _ => {
                    if r + 1 < n {
                        r + 1
                    } else {
                        return Action::Blocked(key);
                    }
                }
            };
            if self.rows[r].len > 0 {
                break;
            }
        }
        let col = match self.align {
            Align::Remembered => self.remembered[r].min(self.rows[r].len - 1),
            Align::Column => {
                let from = self.rows[self.focus.row].centre(self.focus.col);
                let x = *self.goal.get_or_insert(from);
                self.rows[r].col_at(x)
            }
        };
        self.focus = Focus { row: r, col };
        Action::Moved
    }
}

#[derive(Clone, Copy, Debug)]
pub struct InputConfig {
    pub repeat_delay: f32,
    pub repeat_interval: f32,
    pub long_press: f32,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            repeat_delay: 0.35,
            repeat_interval: 0.09,
            long_press: 0.6,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct KeyState {
    held: Option<(Key, f32, f32)>,
    long_fired: bool,
    cfg: InputConfig,
}

impl KeyState {
    pub fn new(cfg: InputConfig) -> Self {
        Self {
            held: None,
            long_fired: false,
            cfg,
        }
    }

    pub fn down(&mut self, key: Key, now: f32) -> Vec<KeyEvent> {
        if let Some((k, _, _)) = self.held
            && k == key
        {
            return Vec::new();
        }
        self.held = Some((key, now, now));
        self.long_fired = false;
        match key {
            Key::Select => Vec::new(),
            _ => vec![KeyEvent::Press(key)],
        }
    }

    pub fn up(&mut self, key: Key) -> Vec<KeyEvent> {
        let Some((k, _, _)) = self.held else {
            return Vec::new();
        };
        if k != key {
            return Vec::new();
        }
        self.held = None;
        if key == Key::Select && !self.long_fired {
            return vec![KeyEvent::Press(Key::Select)];
        }
        Vec::new()
    }

    pub fn tick(&mut self, now: f32) -> Vec<KeyEvent> {
        let Some((key, since, last)) = self.held else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match key {
            Key::Select => {
                if !self.long_fired && now - since >= self.cfg.long_press {
                    self.long_fired = true;
                    out.push(KeyEvent::LongSelect);
                }
            }
            Key::Back => {}
            _ => {
                let mut last = last;
                if now - since >= self.cfg.repeat_delay {
                    let mut next = if last <= since {
                        since + self.cfg.repeat_delay
                    } else {
                        last + self.cfg.repeat_interval
                    };
                    while next <= now {
                        out.push(KeyEvent::Press(key));
                        last = next;
                        next += self.cfg.repeat_interval;
                    }
                    self.held = Some((key, since, last));
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    Press(Key),
    LongSelect,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> FocusGrid {
        FocusGrid::new(vec![
            RowSpec::bar(5),
            RowSpec::strip(1),
            RowSpec::strip(10),
            RowSpec::strip(0),
            RowSpec::strip(6),
        ])
    }

    #[test]
    fn tab_order_reads_across_rows_and_stops_at_the_ends() {
        let mut g = FocusGrid::new(vec![RowSpec::bar(2), RowSpec::strip(0), RowSpec::strip(2)]);
        assert!(g.tab(true));
        assert_eq!(g.focus(), Focus { row: 0, col: 1 });
        assert!(g.tab(true));
        assert_eq!(g.focus(), Focus { row: 2, col: 0 });
        g.tab(true);
        assert!(!g.tab(true));
        assert!(g.tab(false));
        assert!(g.tab(false));
        assert_eq!(g.focus(), Focus { row: 0, col: 1 });
    }

    #[test]
    fn row_start_and_end_jump_within_the_row() {
        let mut g = grid();
        g.set_focus(2, 4);
        assert!(g.jump(Jump::RowEnd));
        assert_eq!(g.focus().col, 9);
        assert!(!g.jump(Jump::RowEnd));
        assert!(g.jump(Jump::RowStart));
        assert_eq!(g.focus().col, 0);
    }

    #[test]
    fn pages_move_several_rows_and_stop_at_the_ends() {
        let mut g = FocusGrid::new((0..9).map(|_| RowSpec::strip(3)).collect());
        assert!(g.jump(Jump::PageDown));
        assert_eq!(g.focus().row, PAGE_ROWS);
        g.jump(Jump::PageDown);
        g.jump(Jump::PageDown);
        assert_eq!(g.focus().row, 8);
        assert!(!g.jump(Jump::PageDown));
        g.jump(Jump::PageUp);
        assert_eq!(g.focus().row, 5);
    }

    #[test]
    fn first_and_last_go_to_the_ends_of_the_grid() {
        let mut g = grid();
        g.set_focus(2, 4);
        assert!(g.jump(Jump::Last));
        assert_eq!(g.focus(), Focus { row: 4, col: 5 });
        assert!(g.jump(Jump::First));
        assert_eq!(g.focus(), Focus { row: 0, col: 0 });
    }

    #[test]
    fn focus_at_moves_only_when_the_target_differs() {
        let mut g = grid();
        assert!(g.focus_at(2, 3));
        assert!(!g.focus_at(2, 3));
        assert!(!g.focus_at(3, 0));
    }

    #[test]
    fn starts_on_first_non_empty_row() {
        let g = FocusGrid::new(vec![RowSpec::strip(0), RowSpec::strip(3)]);
        assert_eq!(g.focus(), Focus { row: 1, col: 0 });
    }

    #[test]
    fn horizontal_stops_at_edges_on_strips() {
        let mut g = grid();
        g.set_focus(2, 0);
        assert_eq!(g.press(Key::Left), Action::Blocked(Key::Left));
        g.set_focus(2, 9);
        assert_eq!(g.press(Key::Right), Action::Blocked(Key::Right));
        assert_eq!(g.focus().col, 9);
    }

    #[test]
    fn bar_wraps() {
        let mut g = grid();
        g.set_focus(0, 4);
        assert_eq!(g.press(Key::Right), Action::Moved);
        assert_eq!(g.focus().col, 0);
        assert_eq!(g.press(Key::Left), Action::Moved);
        assert_eq!(g.focus().col, 4);
    }

    #[test]
    fn single_item_bar_does_not_wrap_onto_itself() {
        let mut g = FocusGrid::new(vec![RowSpec::bar(1)]);
        assert_eq!(g.press(Key::Right), Action::Blocked(Key::Right));
    }

    #[test]
    fn rows_remember_their_column() {
        let mut g = grid();
        g.set_focus(2, 0);
        for _ in 0..6 {
            g.press(Key::Right);
        }
        assert_eq!(g.focus(), Focus { row: 2, col: 6 });
        g.press(Key::Down);
        assert_eq!(g.focus(), Focus { row: 4, col: 0 });
        for _ in 0..3 {
            g.press(Key::Right);
        }
        g.press(Key::Up);
        assert_eq!(g.focus(), Focus { row: 2, col: 6 });
        g.press(Key::Down);
        assert_eq!(g.focus(), Focus { row: 4, col: 3 });
    }

    #[test]
    fn vertical_skips_empty_rows_and_clamps() {
        let mut g = grid();
        g.set_focus(2, 8);
        assert_eq!(g.press(Key::Down), Action::Moved);
        assert_eq!(g.focus().row, 4);
        g.set_focus(2, 8);
        g.press(Key::Up);
        assert_eq!(g.focus(), Focus { row: 1, col: 0 });
    }

    #[test]
    fn vertical_blocks_at_ends() {
        let mut g = grid();
        g.set_focus(0, 2);
        assert_eq!(g.press(Key::Up), Action::Blocked(Key::Up));
        g.set_focus(4, 0);
        assert_eq!(g.press(Key::Down), Action::Blocked(Key::Down));
    }

    #[test]
    fn shrinking_the_focused_row_clamps_and_emptying_it_relocates() {
        let mut g = grid();
        g.set_focus(2, 9);
        g.set_row_len(2, 4);
        assert_eq!(g.focus(), Focus { row: 2, col: 3 });
        g.set_row_len(2, 0);
        assert_ne!(g.focus().row, 2);
        assert!(g.rows()[g.focus().row].len > 0);
    }

    #[test]
    fn select_and_back_are_actions() {
        let mut g = grid();
        assert_eq!(g.press(Key::Select), Action::Select);
        assert_eq!(g.press(Key::Back), Action::Back);
    }

    #[test]
    fn held_arrow_repeats_after_delay_at_interval() {
        let mut k = KeyState::new(InputConfig::default());
        assert_eq!(k.down(Key::Right, 0.0), vec![KeyEvent::Press(Key::Right)]);
        assert!(k.tick(0.2).is_empty());
        assert_eq!(k.tick(0.36).len(), 1);
        let n = k.tick(0.36 + 0.09 * 3.0 + 0.001).len();
        assert_eq!(n, 3);
        assert!(k.up(Key::Right).is_empty());
        assert!(k.tick(5.0).is_empty());
    }

    #[test]
    fn repeat_count_does_not_depend_on_tick_rate() {
        let count = |step: f32| {
            let mut k = KeyState::new(InputConfig::default());
            let mut n = k.down(Key::Down, 0.0).len();
            let mut t = 0.0;
            while t < 1.5 {
                t += step;
                n += k.tick(t).len();
            }
            n
        };
        let a = count(1.0 / 30.0);
        let b = count(1.0 / 144.0);
        assert!((a as i32 - b as i32).abs() <= 1, "{a} {b}");
    }

    #[test]
    fn select_is_short_on_release_and_long_when_held() {
        let mut k = KeyState::new(InputConfig::default());
        assert!(k.down(Key::Select, 0.0).is_empty());
        assert_eq!(k.up(Key::Select), vec![KeyEvent::Press(Key::Select)]);
        k.down(Key::Select, 1.0);
        assert!(k.tick(1.3).is_empty());
        assert_eq!(k.tick(1.7), vec![KeyEvent::LongSelect]);
        assert!(k.tick(2.5).is_empty());
        assert!(k.up(Key::Select).is_empty());
    }

    #[test]
    fn os_key_repeat_of_same_key_is_ignored() {
        let mut k = KeyState::new(InputConfig::default());
        k.down(Key::Left, 0.0);
        assert!(k.down(Key::Left, 0.05).is_empty());
    }
}
