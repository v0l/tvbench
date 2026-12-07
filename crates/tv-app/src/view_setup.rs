use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Spring, Tween, curve, spring_cfg, time};
use tv_core::setup::machine::{Event, Screen, Setup};
use tv_core::setup::{Keyboard, Runner};
use tv_render::{Painter, TextAlign, TextStyle};

use crate::app::Env;
use crate::layout::Layout;
use crate::osk;
use crate::pointer::Hits;
use crate::stage::Stage;
use crate::ui::{self, FocusAnim, INK, paper, txt};

const VISIBLE_ROWS: usize = 7;
const ROW_PITCH: f32 = 104.0;
const ROW_H: f32 = 92.0;
const PANEL_REL_X: f32 = 904.0;
const PANEL_W: f32 = 824.0;
const DONE_HOLD: f32 = 1.8;
const LINK_POLL_SECS: f32 = 1.0;
const KEY_H: f32 = 80.0;
const KEY_GAP: f32 = 12.0;
const KEY_W: f32 = 96.0;
const ACTION_W: [f32; 5] = [170.0, 170.0, 250.0, 170.0, 260.0];
const KEYS_REL_Y: f32 = 410.0;

#[derive(Clone, Copy)]
struct Geo {
    x: f32,
    dy: f32,
    col_w: f32,
    stacked: bool,
}

impl Geo {
    fn new(lay: &Layout) -> Geo {
        Geo {
            x: lay.col_x(),
            dy: lay.vshift(),
            col_w: lay.col_w(),
            stacked: lay.col_w() < 1728.0,
        }
    }

    fn panel_x(&self, stacked_x: f32) -> f32 {
        if self.stacked {
            stacked_x
        } else {
            self.x + PANEL_REL_X
        }
    }

    fn panel_w(&self) -> f32 {
        if self.stacked { self.col_w } else { PANEL_W }
    }

    fn keys_y(&self) -> f32 {
        KEYS_REL_Y + self.dy
    }
}

struct Row {
    title: String,
    detail: Option<String>,
    signal: Option<u8>,
}

impl Row {
    fn plain(title: &str) -> Row {
        Row {
            title: title.into(),
            detail: None,
            signal: None,
        }
    }
}

struct Copy {
    title: String,
    sub: String,
    rows: Vec<Row>,
    waiting: bool,
}

pub struct SetupView {
    pub setup: Setup,
    runner: Runner,
    appear: Tween,
    sel: Spring,
    scroll: Spring,
    keys: FocusAnim,
    last_kind: std::mem::Discriminant<Screen>,
    last_selected: usize,
    t: f32,
    link_clock: f32,
    last_step: std::time::Instant,
    done_age: f32,
    traced_code: Option<String>,
    geo: Geo,
    hits: Hits,
}

fn step_of(screen: &Screen) -> usize {
    match screen {
        Screen::Starting
        | Screen::WifiScanning
        | Screen::WifiList { .. }
        | Screen::WifiPassword { .. }
        | Screen::WifiConnecting { .. }
        | Screen::WifiFailed { .. } => 0,
        Screen::Discovering
        | Screen::ServerList { .. }
        | Screen::NoServers { .. }
        | Screen::Address { .. }
        | Screen::Probing { .. }
        | Screen::ServerUnreachable { .. } => 1,
        _ => 2,
    }
}

fn describe(setup: &Setup) -> Copy {
    let mut rows = Vec::new();
    let mut waiting = false;
    let (title, sub) = match &setup.screen {
        Screen::Starting => {
            waiting = true;
            (
                "Checking your network".to_string(),
                "Looking for a network cable. If there is none, the box will look for wifi."
                    .to_string(),
            )
        }
        Screen::WifiScanning => {
            waiting = true;
            (
                "Looking for wifi".to_string(),
                "No network cable found, so the box is scanning for wifi networks. Or plug in a network cable.".to_string(),
            )
        }
        Screen::WifiList { networks, .. } => {
            for n in networks {
                rows.push(Row {
                    title: n.ssid.clone(),
                    detail: Some(
                        if n.secured {
                            "Password needed"
                        } else {
                            "Open network"
                        }
                        .into(),
                    ),
                    signal: Some(n.signal),
                });
            }
            rows.push(Row::plain("Scan again"));
            (
                "Choose your wifi".to_string(),
                if networks.is_empty() {
                    "No networks were found. Move the box closer to your router and scan again. Or plug in a network cable."
                        .to_string()
                } else {
                    "No network cable found. Pick your home network to get online. Or plug in a network cable.".to_string()
                },
            )
        }
        Screen::WifiPassword { network, .. } => (
            format!("Password for {}", network.ssid),
            "Type the wifi password. It stays on this box.".to_string(),
        ),
        Screen::WifiConnecting { ssid } => {
            waiting = true;
            (
                format!("Joining {ssid}"),
                "This takes a few seconds.".to_string(),
            )
        }
        Screen::WifiFailed { ssid, reason, .. } => {
            rows.push(Row::plain("Try again"));
            rows.push(Row::plain("Choose another network"));
            (format!("Could not join {ssid}"), reason.clone())
        }
        Screen::Discovering => {
            waiting = true;
            (
                "Looking for your Jellyfin server".to_string(),
                "Asking the devices on your network. Nothing leaves your home.".to_string(),
            )
        }
        Screen::ServerList { servers, .. } => {
            for s in servers {
                rows.push(Row {
                    title: s.name.clone(),
                    detail: Some(s.address.clone()),
                    signal: None,
                });
            }
            rows.push(Row::plain("Enter an address"));
            rows.push(Row::plain("Search again"));
            (
                "Choose your server".to_string(),
                "More than one Jellyfin server answered.".to_string(),
            )
        }
        Screen::NoServers { .. } => {
            rows.push(Row::plain("Search again"));
            rows.push(Row::plain("Enter an address"));
            if !setup.has_ethernet {
                rows.push(Row::plain("Change wifi network"));
            }
            (
                "No server found".to_string(),
                "Check that your Jellyfin server is on and on this network, or type its address."
                    .to_string(),
            )
        }
        Screen::Address { notice, .. } => (
            "Server address".to_string(),
            notice.clone().unwrap_or_else(|| {
                "Type the address of your Jellyfin server, like 192.168.1.20 or media.example.org."
                    .to_string()
            }),
        ),
        Screen::Probing { address } => {
            waiting = true;
            (
                format!("Contacting {address}"),
                "Waiting for the server to answer.".to_string(),
            )
        }
        Screen::ServerUnreachable {
            address, reason, ..
        } => {
            rows.push(Row::plain("Try again"));
            rows.push(Row::plain("Enter another address"));
            rows.push(Row::plain("Search again"));
            (format!("Cannot reach {address}"), reason.clone())
        }
        Screen::SignInStarting { server } => {
            waiting = true;
            (
                format!("Contacting {}", server.name),
                "Getting a sign in code.".to_string(),
            )
        }
        Screen::QuickConnect { server, code, .. } => {
            rows.push(Row::plain("Use a user name and password"));
            rows.push(Row::plain("Choose another server"));
            (
                format!("Sign in to {}", server.name),
                if code.is_some() {
                    "On your phone or computer, open Jellyfin, go to Quick Connect in your user settings and enter this code."
                        .to_string()
                } else {
                    "That code ran out. Getting a new one.".to_string()
                },
            )
        }
        Screen::UserName { server, notice, .. } => (
            format!("User name for {}", server.name),
            notice
                .clone()
                .unwrap_or_else(|| "Type the name you use to sign in to Jellyfin.".to_string()),
        ),
        Screen::Password { user, .. } => (
            format!("Password for {user}"),
            "Type your Jellyfin password. The box keeps a sign in token, not the password."
                .to_string(),
        ),
        Screen::SigningIn { server } => {
            waiting = true;
            (
                format!("Signing in to {}", server.name),
                "One moment.".to_string(),
            )
        }
        Screen::SignInFailed { reason, .. } => {
            rows.push(Row::plain("Enter user name and password"));
            rows.push(Row::plain("Get a new Quick Connect code"));
            rows.push(Row::plain("Choose another server"));
            ("Sign in did not work".to_string(), reason.clone())
        }
        Screen::Saving { .. } => {
            waiting = true;
            (
                "Saving your sign in".to_string(),
                "Keeping the server and your sign in token on this box.".to_string(),
            )
        }
        Screen::Done { server } => (
            "You are all set".to_string(),
            format!("Opening {}.", server.name),
        ),
    };
    Copy {
        title,
        sub,
        rows,
        waiting,
    }
}

impl SetupView {
    pub fn new(runner: Runner) -> SetupView {
        let mut setup = Setup::new();
        let effects = setup.handle(Event::Boot {
            has_ethernet: runner.has_ethernet(),
        });
        runner.run(effects);
        let mut appear = Tween::new(0.0);
        appear.retarget(1.0, time::SCREEN, curve::SCREEN);
        SetupView {
            last_kind: std::mem::discriminant(&setup.screen),
            setup,
            runner,
            appear,
            sel: Spring::new(0.0, spring_cfg::FOCUS_SCALE),
            scroll: Spring::new(0.0, spring_cfg::CARD_LIFT),
            keys: FocusAnim::new(),
            last_selected: 0,
            t: 0.0,
            link_clock: 0.0,
            last_step: std::time::Instant::now(),
            done_age: 0.0,
            traced_code: None,
            geo: Geo::new(&Layout::design()),
            hits: Hits::default(),
        }
    }

    pub fn in_text_entry(&self) -> bool {
        self.setup.keyboard().is_some()
    }

    pub fn hits(&self) -> &Hits {
        &self.hits
    }

    pub fn field(&self) -> Option<&tv_core::text_field::TextField> {
        self.setup.keyboard().map(|k| &k.field)
    }

    pub fn handle(&mut self, event: Event) {
        self.feed(event);
    }

    pub fn sync_keys(&mut self) {
        if let Some(kb) = self.setup.keyboard() {
            self.keys.moved_to(tv_core::focus::Focus {
                row: kb.focus().0,
                col: kb.focus().1,
            });
            self.keys.sync(kb.grid(), false);
        }
    }

    pub fn is_complete(&self, reduced: bool) -> bool {
        self.setup.finished && self.done_age >= if reduced { 0.6 } else { DONE_HOLD }
    }

    fn feed(&mut self, event: Event) {
        let effects = self.setup.handle(event);
        self.runner.run(effects);
    }

    pub fn press(&mut self, key: Key) {
        let before = self.setup.keyboard().map(Keyboard::focus);
        self.feed(Event::Key(key));
        if let (Some(before), Some(kb)) = (before, self.setup.keyboard())
            && before != kb.focus()
        {
            self.keys.moved_to(tv_core::focus::Focus {
                row: kb.focus().0,
                col: kb.focus().1,
            });
            self.keys.sync(kb.grid(), false);
        }
    }

    pub fn type_char(&mut self, c: char) {
        self.feed(Event::Text(c));
    }

    pub fn backspace(&mut self) {
        self.feed(Event::Backspace);
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        let wall = self.last_step.elapsed().as_secs_f32();
        self.last_step = std::time::Instant::now();
        let dt_clock = dt.max(wall);
        self.link_clock += dt_clock;
        if self.link_clock >= LINK_POLL_SECS {
            self.link_clock = 0.0;
            if matches!(
                self.setup.screen,
                Screen::Starting | Screen::WifiScanning | Screen::WifiList { .. }
            ) {
                self.runner.check_link();
            }
        }
        for ev in self.runner.poll() {
            self.feed(ev);
        }
        self.feed(Event::Tick(dt_clock));
        self.t += dt;
        if std::env::var("TVBENCH_TRACE").is_ok()
            && let Screen::QuickConnect { code: Some(c), .. } = &self.setup.screen
            && self.traced_code.as_deref() != Some(c.as_str())
        {
            eprintln!("quick connect code {c}");
            self.traced_code = Some(c.clone());
        }
        self.appear.step(dt);
        if self.setup.finished {
            self.done_age += dt;
        }
        let kind = std::mem::discriminant(&self.setup.screen);
        if kind != self.last_kind {
            self.last_kind = kind;
            self.appear.snap(0.0);
            self.appear.retarget(
                1.0,
                if env.settings.reduced {
                    0.0
                } else {
                    time::SCREEN
                },
                curve::SCREEN,
            );
            self.sel.snap(0.0);
            self.scroll.snap(0.0);
            self.last_selected = 0;
            self.keys = FocusAnim::new();
            if let Some(kb) = self.setup.keyboard() {
                self.keys.sync(kb.grid(), true);
            }
        }
        let selected = self.setup.selected();
        self.sel.set_target(selected as f32);
        let max_first = selected.saturating_sub(VISIBLE_ROWS - 1);
        let first = (self.scroll.target as usize).clamp(max_first, selected);
        self.scroll.set_target(first as f32);
        if env.settings.reduced {
            let (s, c) = (self.sel.target, self.scroll.target);
            self.sel.snap(s);
            self.scroll.snap(c);
        } else {
            self.sel.step(dt);
            self.scroll.step(dt);
        }
        self.keys.step(dt, env.settings.reduced);
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.geo = Geo::new(&lay);
        p.gradient(lay.full, 0.0, INK, Color::hex(0x12261f), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x2f7a5f).alpha(0.26),
            Color::hex(0x2f7a5f).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 820.0, -300.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x3b4f8a).alpha(0.2),
            Color::hex(0x3b4f8a).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.paint_header(st, p, &lay);
        let copy = describe(&self.setup);
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        if self.setup.keyboard().is_some() {
            self.paint_entry(st, p, &copy, reduced);
        } else {
            self.paint_page(st, p, &copy, reduced);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    fn paint_header(&self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        p.text(96.0, 58.0, "tvbench", TextStyle::new(38.0, 700, txt(1.0)));
        let labels = ["Network", "Server", "Sign in"];
        let current = step_of(&self.setup.screen);
        let style = |c: Color, w: u16| TextStyle::new(28.0, w, c);
        let mut widths = Vec::new();
        for l in labels {
            widths.push(
                st.r.measure_text(&format!("{l} done"), &style(INK, 700))
                    .width
                    + 56.0,
            );
        }
        let total: f32 = widths.iter().sum::<f32>() + 12.0 * 2.0;
        let bar = Rect::new(lay.right() - total - 16.0, 44.0, total + 16.0, 88.0);
        ui::glass(p, bar, 44.0, 0.15);
        let mut x = bar.x + 8.0;
        for (i, l) in labels.iter().enumerate() {
            let pill = Rect::new(x, bar.y + 8.0, widths[i], 72.0);
            let active = i == current;
            let done = i < current || self.setup.finished;
            if active && !self.setup.finished {
                p.fill(pill, 36.0, paper(0.96));
            }
            let color = if active && !self.setup.finished {
                INK
            } else if done {
                paper(0.9)
            } else {
                txt(0.5)
            };
            let label = if done && !(active && !self.setup.finished) {
                format!("{l} done")
            } else {
                l.to_string()
            };
            let lw = st.r.measure_text(&label, &style(color, 700)).width;
            let scale = if lw + 40.0 > widths[i] {
                widths[i] / (lw + 40.0)
            } else {
                1.0
            };
            p.push_scale_about(pill.x + pill.w * 0.5, pill.y + 36.0, scale);
            p.text(
                pill.x,
                pill.y + (72.0 - 28.0 * 1.25) * 0.5,
                &label,
                style(color, if active { 700 } else { 500 })
                    .width(pill.w)
                    .align(TextAlign::Center),
            );
            p.pop_transform();
            x += widths[i] + 12.0;
        }
    }

    fn title_block(&self, st: &mut Stage, p: &mut Painter, copy: &Copy, y: f32, width: f32) -> f32 {
        let title = TextStyle::new(60.0, 700, txt(1.0))
            .width(width)
            .lines(3)
            .leading(1.08);
        let m = st.r.measure_text(&copy.title, &title);
        p.text(self.geo.x, y, &copy.title, title);
        let sub = TextStyle::new(30.0, 400, txt(0.72))
            .width(width.min(780.0))
            .lines(5)
            .leading(1.4);
        let sy = y + m.height + 28.0;
        let sm = st.r.measure_text(&copy.sub, &sub);
        p.text(self.geo.x, sy, &copy.sub, sub);
        sy + sm.height
    }

    fn paint_page(&mut self, st: &mut Stage, p: &mut Painter, copy: &Copy, reduced: bool) {
        let g = self.geo;
        let is_code = matches!(self.setup.screen, Screen::QuickConnect { .. });
        let title_w = if g.stacked { g.col_w } else { 820.0 };
        let end = self.title_block(st, p, copy, 200.0 + g.dy, title_w);
        let mut flow = end + 56.0;
        if copy.waiting {
            self.paint_waiting(p, flow, reduced);
            flow += 70.0;
        }
        let mut menu_top = if g.stacked { flow } else { 190.0 + g.dy };
        if is_code {
            let top = if g.stacked { flow } else { 190.0 + g.dy };
            self.paint_code(p, top, reduced);
            menu_top = if g.stacked { top + 400.0 } else { 600.0 + g.dy };
        }
        if matches!(self.setup.screen, Screen::Done { .. }) {
            let top = if g.stacked { flow } else { 330.0 + g.dy };
            self.paint_done(p, top);
        }
        if !copy.rows.is_empty() {
            self.paint_menu(p, &copy.rows, menu_top, reduced);
        }
    }

    fn paint_waiting(&self, p: &mut Painter, y: f32, reduced: bool) {
        let track = Rect::new(self.geo.x, y, 560.0, 10.0);
        p.fill(track, 5.0, paper(0.12));
        p.push_clip(track);
        if reduced {
            p.fill(
                Rect::new(track.x, track.y, track.w * 0.4, track.h),
                5.0,
                paper(0.8),
            );
        } else {
            let sweep = (self.t * 0.7).rem_euclid(1.6) / 1.6;
            let w = 180.0;
            let x = track.x - w + (track.w + w) * sweep;
            p.fill(Rect::new(x, track.y, w, track.h), 5.0, paper(0.85));
        }
        p.pop_clip();
    }

    fn paint_done(&self, p: &mut Painter, top: f32) {
        let g = self.geo;
        let cx = g.panel_x(g.x) + g.panel_w() * 0.5;
        let ring = Rect::new(if g.stacked { g.x } else { cx - 110.0 }, top, 220.0, 220.0);
        p.glow(ring, 110.0, 60.0, Color::hex(0x6fd3a5).alpha(0.35));
        p.fill(ring, 110.0, Color::hex(0x6fd3a5));
        let corner = (ring.x + 92.0, ring.y + 148.0);
        let dots = |p: &mut Painter, from: (f32, f32), to: (f32, f32), n: usize| {
            for i in 0..=n {
                let k = i as f32 / n as f32;
                let x = from.0 + (to.0 - from.0) * k;
                let y = from.1 + (to.1 - from.1) * k;
                p.fill(Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), 8.0, INK);
            }
        };
        dots(p, (ring.x + 58.0, ring.y + 112.0), corner, 8);
        dots(p, corner, (ring.x + 166.0, ring.y + 70.0), 14);
    }

    fn paint_code(&self, p: &mut Painter, top: f32, reduced: bool) {
        let g = self.geo;
        let panel = Rect::new(g.panel_x(g.x), top, g.panel_w(), 360.0);
        ui::glass(p, panel, 44.0, 0.25);
        let code = match &self.setup.screen {
            Screen::QuickConnect { code: Some(c), .. } => c.clone(),
            _ => String::new(),
        };
        if code.is_empty() {
            ui::message(
                p,
                panel.x + 56.0,
                panel.y + 130.0,
                "Getting a new code",
                "One moment.",
            );
            return;
        }
        let n = code.chars().count() as f32;
        let tw = 104.0;
        let gap = 14.0;
        let total = n * tw + (n - 1.0) * gap;
        let x0 = panel.x + (panel.w - total) * 0.5;
        for (i, ch) in code.chars().enumerate() {
            let tile = Rect::new(x0 + i as f32 * (tw + gap), panel.y + 56.0, tw, 176.0);
            p.fill(tile, 28.0, paper(0.96));
            p.text(
                tile.x,
                tile.y + (176.0 - 112.0 * 1.25) * 0.5,
                &ch.to_string(),
                TextStyle::new(112.0, 700, INK)
                    .width(tw)
                    .align(TextAlign::Center),
            );
        }
        let pulse = if reduced {
            0.8
        } else {
            0.55 + 0.45 * (self.t * 3.0).sin().abs()
        };
        let dot = Rect::new(panel.x + 56.0, panel.y + 276.0, 20.0, 20.0);
        p.glow(dot, 10.0, 20.0, Color::hex(0x6fd3a5).alpha(0.5 * pulse));
        p.fill(dot, 10.0, Color::hex(0x6fd3a5).alpha(pulse));
        p.text(
            panel.x + 96.0,
            panel.y + 268.0,
            "Waiting for you to approve it",
            TextStyle::new(30.0, 500, txt(0.85)).width(640.0).lines(1),
        );
    }

    fn paint_menu(&mut self, p: &mut Painter, rows: &[Row], top: f32, reduced: bool) {
        let shown = rows.len().min(VISIBLE_ROWS);
        let g = self.geo;
        let panel = Rect::new(
            g.panel_x(g.x),
            top,
            g.panel_w(),
            shown as f32 * ROW_PITCH + 12.0,
        );
        ui::glass(p, panel, 40.0, 0.25);
        p.push_clip(panel);
        let scroll = self.scroll.value;
        let sel = self.sel.value;
        let row_y = |i: f32| panel.y + 12.0 + (i - scroll) * ROW_PITCH;
        let pill = Rect::new(panel.x + 12.0, row_y(sel), panel.w - 24.0, ROW_H);
        if !reduced {
            p.glow(pill, 36.0, 40.0, paper(0.22));
        }
        p.fill(pill, 36.0, paper(0.96));
        if ui::high_contrast() {
            p.ring(pill.inflate(5.0), 40.0, 5.0, Color::WHITE);
        }
        for (i, row) in rows.iter().enumerate() {
            let y = row_y(i as f32);
            if y < panel.y - ROW_PITCH || y > panel.bottom() {
                continue;
            }
            self.hits.item(
                Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H),
                Some(panel),
                i,
                0,
            );
            let f = (1.0 - (i as f32 - sel).abs()).clamp(0.0, 1.0);
            let color = txt(0.92).mix(INK, f);
            let sub = txt(0.6).mix(INK.alpha(0.7), f);
            let two = row.detail.is_some();
            let ty = if two {
                y + 12.0
            } else {
                y + (ROW_H - 34.0 * 1.25) * 0.5
            };
            p.text(
                panel.x + 48.0,
                ty,
                &row.title,
                TextStyle::new(34.0, 700, color)
                    .width(panel.w - 280.0)
                    .lines(1),
            );
            if let Some(d) = &row.detail {
                p.text(
                    panel.x + 48.0,
                    y + 54.0,
                    d,
                    TextStyle::new(24.0, 400, sub)
                        .width(panel.w - 280.0)
                        .lines(1),
                );
            }
            if let Some(sig) = row.signal {
                let lit = (sig as usize).div_ceil(25).clamp(1, 4);
                for b in 0..4 {
                    let h = 12.0 + b as f32 * 8.0;
                    let bar = Rect::new(
                        panel.right() - 48.0 - 4.0 * 12.0 + b as f32 * 12.0,
                        y + ROW_H * 0.5 + 18.0 - h,
                        7.0,
                        h,
                    );
                    let c = if b < lit { color } else { color.alpha(0.25) };
                    p.fill(bar, 3.0, c);
                }
            }
        }
        p.pop_clip();
        if rows.len() > VISIBLE_ROWS {
            let track = Rect::new(panel.right() - 14.0, panel.y + 24.0, 5.0, panel.h - 48.0);
            p.fill(track, 2.5, paper(0.12));
            let frac = VISIBLE_ROWS as f32 / rows.len() as f32;
            let pos = scroll / (rows.len() - VISIBLE_ROWS).max(1) as f32;
            let knob_h = track.h * frac;
            p.fill(
                Rect::new(
                    track.x,
                    track.y + (track.h - knob_h) * pos.clamp(0.0, 1.0),
                    5.0,
                    knob_h,
                ),
                2.5,
                paper(0.6),
            );
        }
    }

    fn paint_entry(&mut self, st: &mut Stage, p: &mut Painter, copy: &Copy, reduced: bool) {
        let Some(kb) = self.setup.keyboard() else {
            return;
        };
        let g = self.geo;
        let title = TextStyle::new(52.0, 700, txt(1.0))
            .width(g.col_w.min(1080.0))
            .lines(1);
        p.text(g.x, 160.0 + g.dy, &copy.title, title);
        let lift = if g.stacked { 60.0 } else { 0.0 };
        if g.stacked {
            p.text(
                g.x,
                222.0 + g.dy,
                &copy.sub,
                TextStyle::new(28.0, 400, txt(0.72))
                    .width(g.col_w)
                    .lines(2)
                    .leading(1.3),
            );
        }
        let keys_x = g.x;
        let keys_y = g.keys_y() + lift;
        let field = Rect::new(g.x, 262.0 + g.dy + lift, 1068.0, 104.0);
        ui::glass(p, field, 52.0, 0.28);
        let geom = crate::text_widget::paint(
            st,
            p,
            field,
            &kb.field,
            &crate::text_widget::FieldLook {
                size: 44.0,
                pad: 44.0,
                focused: true,
                time: self.t,
                reduced,
                placeholder: "Start typing",
            },
        );
        self.hits.begin();
        self.hits.set_field(geom);

        let cols = tv_core::setup::keyboard::COLS;
        for r in 0..tv_core::setup::keyboard::ROWS.len() {
            for c in 0..cols {
                let Some(cell) = kb.cell(r, c) else { continue };
                let rect = Rect::new(
                    keys_x + c as f32 * (KEY_W + KEY_GAP),
                    keys_y + r as f32 * (KEY_H + KEY_GAP),
                    KEY_W,
                    KEY_H,
                );
                let f = self.keys.amt(r, c);
                self.hits.item(rect, None, r, c);
                osk::paint_key(p, rect, &kb.label(cell), f, 36.0, false);
            }
        }
        let ar = tv_core::setup::keyboard::ACTION_ROW;
        let mut x = keys_x;
        let y = keys_y + ar as f32 * (KEY_H + KEY_GAP) + 8.0;
        for (c, w) in ACTION_W.iter().enumerate() {
            let Some(cell) = kb.cell(ar, c) else { continue };
            let rect = Rect::new(x, y, *w, KEY_H);
            let f = self.keys.amt(ar, c);
            self.hits.item(rect, None, ar, c);
            let primary = matches!(cell, tv_core::setup::Cell::Done);
            let lit = matches!(cell, tv_core::setup::Cell::Shift) && kb.shift;
            osk::paint_key(
                p,
                rect,
                &kb.label(cell),
                f.max(if lit { 0.5 } else { 0.0 }),
                30.0,
                primary,
            );
            x += w + KEY_GAP;
        }

        if g.stacked {
            return;
        }
        let side = Rect::new(g.x + 1164.0, 262.0 + g.dy, 564.0, 440.0);
        ui::glass(p, side, 40.0, 0.2);
        let sub = TextStyle::new(30.0, 400, txt(0.78))
            .width(side.w - 80.0)
            .lines(8)
            .leading(1.45);
        p.text(side.x + 40.0, side.y + 40.0, &copy.sub, sub);
        let hint = "Arrows move, select types a key. A keyboard plugged into the box works too.";
        p.text(
            side.x + 40.0,
            side.bottom() - 150.0,
            hint,
            TextStyle::new(26.0, 400, txt(0.55))
                .width(side.w - 80.0)
                .lines(4)
                .leading(1.4),
        );
    }
}
