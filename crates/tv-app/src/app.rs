use tv_core::focus::{InputConfig, Key, KeyEvent, KeyState};
use tv_core::geom::Rect;
use tv_core::media::MediaId;
use tv_render::{Painter, Quality, TextStyle};

use crate::data::{Data, default_registry};
use crate::stage::Stage;
use crate::ui::{self, H, INK, W, paper};
use crate::view_details::DetailsView;
use crate::view_home::{HomeView, Outcome};
use crate::view_library::{Library, LibraryView};
use crate::view_search::SearchView;
use crate::view_settings::{Settings, SettingsView};

pub struct Env {
    pub data: Data,
    pub settings: Settings,
}

enum Screen {
    Home(Box<HomeView>),
    Search(Box<SearchView>),
    Settings(Box<SettingsView>),
    Library(Box<LibraryView>),
}

struct Toast {
    text: String,
    age: f32,
}

pub struct App {
    pub env: Env,
    screen: Screen,
    details: Vec<DetailsView>,
    underlay_hide: Option<(usize, usize)>,
    toast: Option<Toast>,
    keys: KeyState,
    now: f32,
    last_dt: f32,
    pub playing: Option<MediaId>,
    pub stats_overlay: bool,
    pub frame_ms: f32,
    late_frames: u32,
    ok_frames: u32,
    pub effective_quality: Quality,
    pub quit: bool,
}

impl App {
    pub fn new() -> App {
        App::with_data(Data::new(default_registry()))
    }

    pub fn from_config() -> App {
        let (registry, failures) = crate::data::registry_from_config_dir();
        let mut data = Data::new(registry);
        data.failures = failures;
        App::with_data(data)
    }

    pub fn with_data(data: Data) -> App {
        let env = Env {
            data,
            settings: Settings::default(),
        };
        let rows = env.data.home_rows();
        let home = HomeView::new(rows).expect("demo library has items");
        App {
            env,
            screen: Screen::Home(Box::new(home)),
            details: Vec::new(),
            underlay_hide: None,
            toast: None,
            keys: KeyState::new(InputConfig::default()),
            now: 0.0,
            last_dt: 0.0,
            playing: None,
            stats_overlay: std::env::var("TVBENCH_STATS").is_ok(),
            frame_ms: 0.0,
            late_frames: 0,
            ok_frames: 0,
            effective_quality: Quality::from_env().unwrap_or(Quality::High),
            quit: false,
        }
    }

    pub fn key_down(&mut self, key: Key) {
        for ev in self.keys.down(key, self.now) {
            self.dispatch(ev);
        }
    }

    pub fn key_up(&mut self, key: Key) {
        for ev in self.keys.up(key) {
            self.dispatch(ev);
        }
    }

    pub fn press(&mut self, key: Key) {
        self.key_down(key);
        self.key_up(key);
    }

    pub fn type_text(&mut self, text: &str) {
        if let Screen::Search(s) = &mut self.screen {
            s.type_text(text, &self.env.data);
        }
    }

    pub fn backspace(&mut self) {
        if let Screen::Search(s) = &mut self.screen {
            s.backspace(&self.env.data);
        }
    }

    pub fn in_search(&self) -> bool {
        matches!(self.screen, Screen::Search(_))
    }

    fn dispatch(&mut self, ev: KeyEvent) {
        let key = match ev {
            KeyEvent::Press(k) => k,
            KeyEvent::LongSelect => return,
        };
        let out = if let Some(d) = self.details.last_mut() {
            d.press(key, &mut self.env)
        } else {
            match &mut self.screen {
                Screen::Home(h) => h.press(key, &mut self.env),
                Screen::Search(s) => s.press(key, &mut self.env),
                Screen::Settings(s) => s.press(key, &mut self.env),
                Screen::Library(s) => s.press(key, &mut self.env),
            }
        };
        self.apply(out);
    }

    fn apply(&mut self, out: Outcome) {
        match out {
            Outcome::None => {}
            Outcome::OpenDetails { item, from, slot } => {
                let details = self.env.data.details(&item.id).map_err(|e| e.to_string());
                let from = if from.w <= 0.0 {
                    Rect::new(W * 0.5 - 100.0, H * 0.5 - 150.0, 200.0, 300.0)
                } else {
                    from
                };
                let view = DetailsView::new(*item, details, from, &self.env);
                if self.details.is_empty() {
                    self.underlay_hide = Some(slot);
                    self.set_hide(Some(slot));
                }
                self.details.push(view);
            }
            Outcome::SwitchTab(i) => self.switch_tab(i),
            Outcome::Back => {
                if !matches!(self.screen, Screen::Home(_)) {
                    self.switch_tab(1);
                }
            }
            Outcome::Toast(t) => self.toast = Some(Toast { text: t, age: 0.0 }),
            Outcome::Play(id) => {
                let url = self.env.data.first_stream_url(&id);
                self.toast = Some(Toast {
                    text: match url {
                        Ok(_) => "Starting playback".to_string(),
                        Err(e) => format!("Cannot play: {e}"),
                    },
                    age: 0.0,
                });
                self.playing = Some(id);
            }
            Outcome::ProvidersChanged => {
                let rows = self.env.data.home_rows();
                if let Some(h) = HomeView::new(rows) {
                    self.screen_home_replace(h);
                }
            }
        }
    }

    fn screen_home_replace(&mut self, h: HomeView) {
        if matches!(self.screen, Screen::Home(_)) {
            self.screen = Screen::Home(Box::new(h));
        }
    }

    fn set_hide(&mut self, slot: Option<(usize, usize)>) {
        match &mut self.screen {
            Screen::Home(h) => h.hide = slot,
            Screen::Search(s) => s.hide = slot.map(|s| s.1),
            Screen::Settings(_) => {}
            Screen::Library(s) => {
                s.hide = slot.map(|s| (s.0 - 1) * crate::view_library::COLS + s.1)
            }
        }
    }

    fn switch_tab(&mut self, i: usize) {
        let reduced = self.env.settings.reduced;
        match i {
            0 => {
                let mut s = SearchView::new();
                s.open(reduced);
                self.screen = Screen::Search(Box::new(s));
            }
            2..=4 => {
                let lib = match i {
                    2 => Library::Movies,
                    3 => Library::Shows,
                    _ => Library::All,
                };
                let mut v = LibraryView::new(lib, &self.env.data);
                v.open(reduced);
                self.screen = Screen::Library(Box::new(v));
            }
            5 => {
                let mut s = SettingsView::new(&self.env);
                s.open(reduced);
                self.screen = Screen::Settings(Box::new(s));
            }
            _ => {
                if !matches!(self.screen, Screen::Home(_)) {
                    let rows = self.env.data.home_rows();
                    if let Some(h) = HomeView::new(rows) {
                        self.screen = Screen::Home(Box::new(h));
                    }
                }
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.last_dt = dt;
        self.now += dt;
        for ev in self.keys.tick(self.now) {
            self.dispatch(ev);
        }
        match &mut self.screen {
            Screen::Home(h) => h.step(dt, &self.env),
            Screen::Search(s) => s.step(dt, &self.env),
            Screen::Settings(s) => s.step(dt, &self.env),
            Screen::Library(s) => s.step(dt, &self.env),
        }
        for d in &mut self.details {
            d.step(dt, &self.env);
        }
        if self.details.last().map(|d| d.is_closed()).unwrap_or(false) {
            self.details.pop();
            if self.details.is_empty() {
                self.underlay_hide = None;
                self.set_hide(None);
            }
        }
        if let Some(t) = &mut self.toast {
            t.age += dt;
            if t.age > 2.2 {
                self.toast = None;
            }
        }
    }

    pub fn note_frame(&mut self, ms: f32) {
        self.frame_ms = self.frame_ms * 0.9 + ms * 0.1;
        if self.env.settings.quality.is_some() {
            return;
        }
        if ms > 22.0 {
            self.late_frames += 1;
            self.ok_frames = 0;
        } else {
            self.ok_frames += 1;
            if self.ok_frames > 120 {
                self.late_frames = 0;
            }
        }
        if self.late_frames >= 20
            && let Some(q) = self.effective_quality.step_down()
        {
            self.effective_quality = q;
            self.late_frames = 0;
        }
    }

    pub fn quality(&self) -> Quality {
        self.env.settings.quality.unwrap_or(self.effective_quality)
    }

    pub fn paint(&mut self, st: &mut Stage, w: f32, h: f32) -> Painter {
        st.r.quality = self.quality();
        st.reduced = self.env.settings.reduced;
        st.begin_frame(self.last_dt);
        let mut p = Painter::new(w, h);
        p.push_scale_about(0.0, 0.0, w / W);
        let m = self.env.settings.overscan as f32 * 0.01;
        if m > 0.0 {
            p.push_scale_about(W * 0.5, H * 0.5, 1.0 - m * 2.0);
        }
        match &mut self.screen {
            Screen::Home(v) => v.paint(st, &mut p, &self.env),
            Screen::Search(v) => v.paint(st, &mut p, &self.env),
            Screen::Settings(v) => v.paint(st, &mut p, &self.env),
            Screen::Library(v) => v.paint(st, &mut p, &self.env),
        }
        for d in &mut self.details {
            d.paint(st, &mut p, &self.env);
        }
        if let Some(t) = &self.toast {
            let a = (1.0 - (t.age - 1.8).max(0.0) / 0.4).clamp(0.0, 1.0);
            let style = TextStyle::new(30.0, 700, paper(a));
            let tw = st.r.measure_text(&t.text, &style).width;
            let rect = Rect::new(W * 0.5 - tw * 0.5 - 40.0, H - 150.0, tw + 80.0, 72.0);
            p.shadow(
                rect,
                36.0,
                40.0,
                tv_core::geom::Color::BLACK.alpha(0.5 * a),
                0.0,
                10.0,
            );
            p.fill(rect, 36.0, INK.alpha(0.88 * a));
            p.ring(rect, 36.0, 1.5, paper(0.2 * a));
            p.text(rect.x + 40.0, rect.y + 17.0, &t.text, style.width(tw + 4.0));
        }
        if m > 0.0 {
            p.pop_transform();
        }
        if self.stats_overlay {
            let q = format!("{:?}", self.quality());
            let line = format!(
                "{:.1} ms  {}  q{} d{} img{}",
                self.frame_ms,
                q,
                st.r.stats.quads,
                st.r.stats.draws,
                st.tex.in_flight()
            );
            let r = Rect::new(W - 760.0, 100.0, 664.0, 44.0);
            p.fill(r, 12.0, tv_core::geom::Color::BLACK.alpha(0.55));
            p.text(
                r.x + 14.0,
                r.y + 7.0,
                &line,
                TextStyle::new(24.0, 500, paper(0.95)).width(640.0).lines(1),
            );
        }
        let _ = ui::H;
        p
    }

    pub fn reduced(&self) -> bool {
        self.env.settings.reduced
    }

    pub fn library_titles(&self) -> Vec<String> {
        match &self.screen {
            Screen::Library(v) => v.shown.iter().filter_map(|i| v.title_at(*i)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn focus_amount(&self, row: usize, col: usize) -> f32 {
        match &self.screen {
            Screen::Home(h) => h.anim.amt(row, col),
            _ => 0.0,
        }
    }

    pub fn details_open(&self) -> usize {
        self.details.len()
    }

    pub fn details_poster_rect(&self) -> Option<Rect> {
        self.details.last().map(|d| d.poster_rect())
    }

    pub fn screen_name(&self) -> &'static str {
        match &self.screen {
            Screen::Home(_) => "home",
            Screen::Search(_) => "search",
            Screen::Settings(_) => "settings",
            Screen::Library(v) => match v.lib {
                Library::Movies => "movies",
                Library::Shows => "shows",
                Library::All => "library",
            },
        }
    }

    pub fn search_results(&self) -> Vec<String> {
        match &self.screen {
            Screen::Search(s) => s.results.iter().map(|(i, _)| i.title.clone()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn settle(&mut self, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            self.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
