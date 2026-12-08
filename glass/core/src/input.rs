use crate::focus::{Jump, Key};
use crate::text_field::Edit;

pub const HIDE_AFTER: f32 = 3.0;
pub const LINE_PX: f32 = 80.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Remote,
    Keyboard,
    Pointer,
    Touch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyName {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Escape,
    Backspace,
    Delete,
    Tab,
    Home,
    End,
    PageUp,
    PageDown,
    F11,
    Info,
    Char(char),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ime {
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    Commit(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    PointerMoved(Point),
    PointerLeft,
    PointerButton {
        button: Button,
        down: bool,
    },
    Wheel {
        dx: f32,
        dy: f32,
        lines: bool,
        mods: Mods,
    },
    Key {
        key: KeyName,
        down: bool,
        mods: Mods,
        repeat: bool,
    },
    Text(String),
    Ime(Ime),
    Touch {
        id: u64,
        phase: TouchPhase,
        at: Point,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub text_field: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Key(Key, bool),
    Hover(Point),
    Press {
        at: Point,
        clicks: u8,
    },
    Drag(Point),
    Release {
        at: Point,
    },
    Click {
        at: Point,
        clicks: u8,
    },
    LongSelect {
        at: Point,
    },
    Back,
    Scroll {
        at: Point,
        dx: f32,
        dy: f32,
        touch: bool,
    },
    Tab(bool),
    Jump(Jump),
    TypeAhead(char),
    Edit(Edit),
    Submit,
    Copy,
    Cut,
    Paste,
    Fullscreen,
    Quit,
    OpenSearch,
    ToggleInfo,
    Seek {
        fraction: f32,
        released: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeekBar {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SeekBar {
    pub fn contains(&self, p: Point) -> bool {
        let pad = 14.0;
        p.x >= self.x - pad
            && p.x <= self.x + self.w + pad
            && p.y >= self.y - pad
            && p.y <= self.y + self.h + pad
    }

    pub fn fraction(&self, p: Point) -> f32 {
        ((p.x - self.x) / self.w.max(1.0)).clamp(0.0, 1.0)
    }
}

pub struct Input {
    seek_bar: Option<SeekBar>,
    seeking: bool,
    kiosk: bool,
    device: Device,
    now: f32,
    idle: f32,
    pos: Point,
    inside: bool,
    seen_pointer: bool,
    left_down: bool,
    press_at: Point,
    dragged: bool,
    last_click: Option<(f32, Point, u8)>,
    typing: bool,
    swallow: Option<String>,
    finger: Option<Finger>,
    inertia: Option<Inertia>,
}

struct Finger {
    id: u64,
    start: Point,
    last: Point,
    start_t: f32,
    dragging: bool,
    horizontal: bool,
    long_fired: bool,
    samples: Vec<(f32, Point)>,
}

struct Inertia {
    at: Point,
    vx: f32,
    vy: f32,
}

const CLICK_SLOP: f32 = 6.0;
const DOUBLE_SECS: f32 = 0.4;
const DOUBLE_DIST: f32 = 12.0;
const TOUCH_SLOP: f32 = 12.0;
const LONG_PRESS: f32 = 0.6;
const FLING_MIN: f32 = 120.0;
const COAST_STOP: f32 = 30.0;
const COAST_DECAY: f32 = 3.0;
const VELOCITY_WINDOW: f32 = 0.1;

fn dist(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

impl Input {
    pub fn new(kiosk: bool) -> Input {
        Input {
            seek_bar: None,
            seeking: false,
            kiosk,
            device: Device::Remote,
            now: 0.0,
            idle: 0.0,
            pos: Point::default(),
            inside: false,
            seen_pointer: false,
            left_down: false,
            press_at: Point::default(),
            dragged: false,
            last_click: None,
            typing: false,
            swallow: None,
            finger: None,
            inertia: None,
        }
    }

    pub fn set_seek_bar(&mut self, bar: Option<SeekBar>) {
        self.seek_bar = bar;
        if bar.is_none() {
            self.seeking = false;
        }
    }

    pub fn device(&self) -> Device {
        self.device
    }

    pub fn pointer(&self) -> Point {
        self.pos
    }

    pub fn pointer_visible(&self) -> bool {
        self.pointer_present() && self.idle < HIDE_AFTER
    }

    pub fn idle_secs(&self) -> f32 {
        self.idle
    }

    pub fn kiosk(&self) -> bool {
        self.kiosk
    }

    pub fn pointer_present(&self) -> bool {
        !self.kiosk && self.device == Device::Pointer && self.inside
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn set_typing(&mut self, on: bool) {
        self.typing = on;
    }

    fn wake_pointer(&mut self) {
        self.device = Device::Pointer;
        self.idle = 0.0;
        self.inside = true;
    }

    pub fn tick(&mut self, dt: f32) -> Vec<Command> {
        self.now += dt;
        self.idle += dt;
        let mut out = Vec::new();
        if let Some(f) = &mut self.finger
            && !f.dragging
            && !f.long_fired
            && self.now - f.start_t >= LONG_PRESS
        {
            f.long_fired = true;
            out.push(Command::LongSelect { at: f.start });
        }
        if let Some(c) = &mut self.inertia {
            let k = (-dt * COAST_DECAY).exp();
            c.vx *= k;
            c.vy *= k;
            if (c.vx * c.vx + c.vy * c.vy).sqrt() < COAST_STOP {
                self.inertia = None;
            } else {
                out.push(Command::Scroll {
                    at: c.at,
                    dx: c.vx * dt,
                    dy: c.vy * dt,
                    touch: true,
                });
            }
        }
        out
    }

    pub fn handle(&mut self, ev: Event, ctx: Context) -> Vec<Command> {
        if !ctx.text_field {
            self.typing = false;
        }
        match ev {
            Event::PointerMoved(p) => self.moved(p),
            Event::PointerLeft => {
                self.inside = false;
                Vec::new()
            }
            Event::PointerButton { button, down } => self.button(button, down),
            Event::Wheel {
                dx,
                dy,
                lines,
                mods,
            } => self.wheel(dx, dy, lines, mods),
            Event::Key {
                key,
                down,
                mods,
                repeat,
            } => self.key(key, down, mods, repeat, ctx),
            Event::Text(s) => self.text(s, ctx),
            Event::Ime(i) => self.ime(i, ctx),
            Event::Touch { id, phase, at } => self.touch(id, phase, at),
        }
    }

    fn moved(&mut self, p: Point) -> Vec<Command> {
        if self.seen_pointer && p == self.pos {
            self.inside = true;
            return Vec::new();
        }
        self.seen_pointer = true;
        self.pos = p;
        self.wake_pointer();
        if self.seeking
            && let Some(b) = self.seek_bar
        {
            return vec![Command::Seek {
                fraction: b.fraction(p),
                released: false,
            }];
        }
        if self.left_down {
            if dist(p, self.press_at) > CLICK_SLOP {
                self.dragged = true;
            }
            return vec![Command::Drag(p)];
        }
        vec![Command::Hover(p)]
    }

    fn button(&mut self, button: Button, down: bool) -> Vec<Command> {
        self.wake_pointer();
        let at = self.pos;
        match (button, down) {
            (Button::Left, true) => {
                if let Some(b) = self.seek_bar.filter(|b| b.contains(at)) {
                    self.seeking = true;
                    return vec![Command::Seek {
                        fraction: b.fraction(at),
                        released: false,
                    }];
                }
                self.left_down = true;
                self.dragged = false;
                self.press_at = at;
                let clicks = match self.last_click {
                    Some((t, p, n)) if self.now - t < DOUBLE_SECS && dist(p, at) < DOUBLE_DIST => {
                        (n + 1).min(3)
                    }
                    _ => 1,
                };
                self.last_click = Some((self.now, at, clicks));
                vec![Command::Press { at, clicks }]
            }
            (Button::Left, false) => {
                if self.seeking {
                    self.seeking = false;
                    let fraction = self.seek_bar.map(|b| b.fraction(at)).unwrap_or(0.0);
                    return vec![Command::Seek {
                        fraction,
                        released: true,
                    }];
                }
                if !self.left_down {
                    return Vec::new();
                }
                self.left_down = false;
                let mut out = Vec::new();
                if !self.dragged {
                    let clicks = self.last_click.map(|c| c.2).unwrap_or(1);
                    out.push(Command::Click { at, clicks });
                }
                out.push(Command::Release { at });
                out
            }
            (Button::Right | Button::Back, true) => vec![Command::Back],
            _ => Vec::new(),
        }
    }

    fn wheel(&mut self, dx: f32, dy: f32, lines: bool, mods: Mods) -> Vec<Command> {
        self.wake_pointer();
        let k = if lines { LINE_PX } else { 1.0 };
        let (mut dx, mut dy) = (-dx * k, -dy * k);
        if mods.shift && dx == 0.0 {
            dx = dy;
            dy = 0.0;
        }
        if mods.ctrl {
            return Vec::new();
        }
        vec![Command::Scroll {
            at: self.pos,
            dx,
            dy,
            touch: false,
        }]
    }

    fn keyboard_active(&mut self) {
        self.device = Device::Keyboard;
        self.inertia = None;
    }

    fn key(
        &mut self,
        key: KeyName,
        down: bool,
        mods: Mods,
        repeat: bool,
        ctx: Context,
    ) -> Vec<Command> {
        if !down {
            return match key {
                KeyName::Up => vec![Command::Key(Key::Up, false)],
                KeyName::Down => vec![Command::Key(Key::Down, false)],
                KeyName::Left => vec![Command::Key(Key::Left, false)],
                KeyName::Right => vec![Command::Key(Key::Right, false)],
                KeyName::Enter => vec![Command::Key(Key::Select, false)],
                KeyName::Space => vec![Command::Key(Key::Select, false)],
                KeyName::Escape | KeyName::Backspace => vec![Command::Key(Key::Back, false)],
                _ => Vec::new(),
            };
        }
        self.keyboard_active();
        let field = ctx.text_field;
        let edit = |s: &mut Self, e: Edit| {
            s.typing = true;
            vec![Command::Edit(e)]
        };
        match key {
            KeyName::F11 => once(repeat, Command::Fullscreen),
            KeyName::Info => once(repeat, Command::ToggleInfo),
            KeyName::Char('i') if !field && !mods.ctrl && !mods.alt => {
                once(repeat, Command::ToggleInfo)
            }
            KeyName::Enter if mods.alt => once(repeat, Command::Fullscreen),
            KeyName::Char('q') if mods.ctrl => {
                if self.kiosk {
                    Vec::new()
                } else {
                    once(repeat, Command::Quit)
                }
            }
            KeyName::Char('f') if mods.ctrl => once(repeat, Command::OpenSearch),
            KeyName::Char('/') if !field && !mods.ctrl => {
                self.swallow = Some("/".into());
                once(repeat, Command::OpenSearch)
            }
            KeyName::Char('a') if mods.ctrl && field => edit(self, Edit::SelectAll),
            KeyName::Char('c') if mods.ctrl && field => vec![Command::Copy],
            KeyName::Char('x') if mods.ctrl && field => {
                self.typing = true;
                vec![Command::Cut]
            }
            KeyName::Char('v') if mods.ctrl && field => {
                self.typing = true;
                vec![Command::Paste]
            }
            KeyName::Tab => {
                self.typing = false;
                vec![Command::Tab(!mods.shift)]
            }
            KeyName::Up => {
                self.typing = false;
                vec![Command::Key(Key::Up, true)]
            }
            KeyName::Down => {
                self.typing = false;
                vec![Command::Key(Key::Down, true)]
            }
            KeyName::Left | KeyName::Right if field && (self.typing || mods.ctrl || mods.shift) => {
                let (word, extend) = (mods.ctrl, mods.shift);
                if key == KeyName::Left {
                    edit(self, Edit::Left { word, extend })
                } else {
                    edit(self, Edit::Right { word, extend })
                }
            }
            KeyName::Left => vec![Command::Key(Key::Left, true)],
            KeyName::Right => vec![Command::Key(Key::Right, true)],
            KeyName::Enter if field && self.typing => vec![Command::Submit],
            KeyName::Enter => vec![Command::Key(Key::Select, true)],
            KeyName::Space if !field => {
                self.swallow = Some(" ".into());
                vec![Command::Key(Key::Select, true)]
            }
            KeyName::Escape => vec![Command::Key(Key::Back, true)],
            KeyName::Backspace if field => edit(self, Edit::Backspace { word: mods.ctrl }),
            KeyName::Backspace => vec![Command::Key(Key::Back, true)],
            KeyName::Delete if field => edit(self, Edit::Delete { word: mods.ctrl }),
            KeyName::Home if field && self.typing => edit(self, Edit::Home { extend: mods.shift }),
            KeyName::End if field && self.typing => edit(self, Edit::End { extend: mods.shift }),
            KeyName::Home => vec![Command::Jump(if mods.ctrl {
                Jump::First
            } else {
                Jump::RowStart
            })],
            KeyName::End => vec![Command::Jump(if mods.ctrl {
                Jump::Last
            } else {
                Jump::RowEnd
            })],
            KeyName::PageUp => vec![Command::Jump(Jump::PageUp)],
            KeyName::PageDown => vec![Command::Jump(Jump::PageDown)],
            _ => Vec::new(),
        }
    }

    fn text(&mut self, s: String, ctx: Context) -> Vec<Command> {
        if s.is_empty() {
            return Vec::new();
        }
        if self.swallow.take().as_deref() == Some(s.as_str()) {
            return Vec::new();
        }
        self.keyboard_active();
        if ctx.text_field {
            self.typing = true;
            return vec![Command::Edit(Edit::Insert(s))];
        }
        match s.chars().next() {
            Some(c) if c.is_alphanumeric() => {
                vec![Command::TypeAhead(c.to_lowercase().next().unwrap_or(c))]
            }
            _ => Vec::new(),
        }
    }

    fn ime(&mut self, i: Ime, ctx: Context) -> Vec<Command> {
        if !ctx.text_field {
            return Vec::new();
        }
        self.keyboard_active();
        self.typing = true;
        match i {
            Ime::Preedit { text, cursor } => vec![Command::Edit(Edit::Preedit { text, cursor })],
            Ime::Commit(s) => vec![Command::Edit(Edit::Insert(s))],
        }
    }

    fn touch(&mut self, id: u64, phase: TouchPhase, at: Point) -> Vec<Command> {
        if self.seeking && self.finger.as_ref().is_some_and(|f| f.id == id) {
            let fraction = self.seek_bar.map(|b| b.fraction(at)).unwrap_or(0.0);
            return match phase {
                TouchPhase::Moved => vec![Command::Seek {
                    fraction,
                    released: false,
                }],
                TouchPhase::Ended => {
                    self.seeking = false;
                    self.finger = None;
                    vec![Command::Seek {
                        fraction,
                        released: true,
                    }]
                }
                TouchPhase::Cancelled => {
                    self.seeking = false;
                    self.finger = None;
                    Vec::new()
                }
                TouchPhase::Started => Vec::new(),
            };
        }
        match phase {
            TouchPhase::Started => {
                if self.finger.is_some() {
                    return Vec::new();
                }
                self.device = Device::Touch;
                self.idle = 0.0;
                self.inertia = None;
                if let Some(b) = self.seek_bar.filter(|b| b.contains(at)) {
                    self.finger = Some(Finger {
                        id,
                        start: at,
                        last: at,
                        start_t: self.now,
                        dragging: false,
                        horizontal: false,
                        long_fired: true,
                        samples: Vec::new(),
                    });
                    self.seeking = true;
                    return vec![Command::Seek {
                        fraction: b.fraction(at),
                        released: false,
                    }];
                }
                self.finger = Some(Finger {
                    id,
                    start: at,
                    last: at,
                    start_t: self.now,
                    dragging: false,
                    horizontal: false,
                    long_fired: false,
                    samples: vec![(self.now, at)],
                });
                Vec::new()
            }
            TouchPhase::Moved => {
                let now = self.now;
                let Some(f) = self.finger.as_mut().filter(|f| f.id == id) else {
                    return Vec::new();
                };
                if !f.dragging {
                    if dist(at, f.start) < TOUCH_SLOP {
                        return Vec::new();
                    }
                    f.dragging = true;
                    f.horizontal = (at.x - f.start.x).abs() > (at.y - f.start.y).abs();
                    f.last = f.start;
                }
                let (mut dx, mut dy) = (f.last.x - at.x, f.last.y - at.y);
                if f.horizontal {
                    dy = 0.0;
                } else {
                    dx = 0.0;
                }
                f.last = at;
                f.samples.push((now, at));
                vec![Command::Scroll {
                    at,
                    dx,
                    dy,
                    touch: true,
                }]
            }
            TouchPhase::Ended => {
                let Some(f) = self.finger.take().filter(|f| f.id == id) else {
                    return Vec::new();
                };
                if f.dragging {
                    let recent: Vec<&(f32, Point)> = f
                        .samples
                        .iter()
                        .filter(|s| self.now - s.0 <= VELOCITY_WINDOW)
                        .collect();
                    if let (Some(first), Some(last)) = (recent.first(), recent.last()) {
                        let span = last.0 - first.0;
                        if span > 0.0 {
                            let (mut vx, mut vy) =
                                ((first.1.x - last.1.x) / span, (first.1.y - last.1.y) / span);
                            if f.horizontal {
                                vy = 0.0;
                            } else {
                                vx = 0.0;
                            }
                            if (vx * vx + vy * vy).sqrt() >= FLING_MIN {
                                self.inertia = Some(Inertia { at, vx, vy });
                            }
                        }
                    }
                    return Vec::new();
                }
                if f.long_fired {
                    return Vec::new();
                }
                vec![Command::Click { at, clicks: 1 }]
            }
            TouchPhase::Cancelled => {
                self.finger = None;
                Vec::new()
            }
        }
    }
}

fn once(repeat: bool, c: Command) -> Vec<Command> {
    if repeat { Vec::new() } else { vec![c] }
}
