//! The settings window. It owns the config file; everything about the live ring comes from the
//! background service over its socket, and everything about Bluetooth straight from BlueZ.

mod pages;
mod theme;
mod widgets;

use crate::bluez::{Adapter, Bluez, GattItem, RingInfo};
use crate::config::{self, Config};
use crate::icon;
use crate::ipc::{self, Cmd, Msg, Status};
use eframe::egui;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use theme::pal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Ring,
    Buttons,
    Settings,
    Diagnostics,
    Help,
}

impl Page {
    /// Every page, with its name in the sidebar and what it is for.
    pub const ALL: [(Page, &'static str, &'static str); 5] = [
        (Page::Ring, "Ring", "Connection, battery, pairing"),
        (Page::Buttons, "Buttons", "What each control does"),
        (Page::Settings, "Settings", "Startup, permissions, behaviour"),
        (Page::Diagnostics, "Diagnostics", "Live reports and ring details"),
        (Page::Help, "Help", "How the ring and this app work"),
    ];

    fn from_word(word: &str) -> Option<Page> {
        Page::ALL.iter().find(|p| p.1.eq_ignore_ascii_case(word)).map(|p| p.0)
    }
}

/// What has arrived from the background service since the window last looked.
#[derive(Default)]
struct Inbox {
    connected: bool,
    status: Option<Status>,
    msgs: Vec<Msg>,
}

fn service_link(ctx: egui::Context) -> Arc<Mutex<Inbox>> {
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let out = inbox.clone();
    std::thread::spawn(move || loop {
        if let Some(stream) = ipc::connect() {
            inbox.lock().unwrap().connected = true;
            ctx.request_repaint();
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if let Ok(msg) = serde_json::from_str::<Msg>(&line) {
                    let mut b = inbox.lock().unwrap();
                    match msg {
                        Msg::Status(s) => b.status = Some(s),
                        other => {
                            // A window left open and unwatched must not grow without limit.
                            if b.msgs.len() < 2000 {
                                b.msgs.push(other)
                            }
                        }
                    }
                    drop(b);
                    ctx.request_repaint();
                }
            }
            inbox.lock().unwrap().connected = false;
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(700));
    });
    out
}

pub enum BtCmd {
    Connect(String),
    Disconnect(String),
    Pair(String),
    Forget(String),
    Scan(bool),
    Power(bool),
    Gatt(String),
}

#[derive(Default, Clone)]
pub struct BtState {
    pub rings: Vec<RingInfo>,
    pub adapter: Option<Adapter>,
    /// Why Bluetooth cannot be reached at all.
    pub error: Option<String>,
    /// What is being done right now, for the spinner.
    pub busy: Option<String>,
    /// How the last thing asked for went.
    pub result: Option<Result<String, String>>,
    pub gatt: Option<Vec<GattItem>>,
    pub scanning: bool,
}

pub struct Bt {
    pub state: Arc<Mutex<BtState>>,
    tx: mpsc::Sender<BtCmd>,
    prefix: Arc<Mutex<String>>,
}

impl Bt {
    fn start(ctx: egui::Context, prefix: String) -> Bt {
        let state = Arc::new(Mutex::new(BtState::default()));
        let prefix = Arc::new(Mutex::new(prefix));
        let (tx, rx) = mpsc::channel::<BtCmd>();
        let (st, pf) = (state.clone(), prefix.clone());
        std::thread::spawn(move || {
            let mut bluez: Option<Bluez> = None;
            let mut scan_until: Option<Instant> = None;
            loop {
                let cmd = match rx.recv_timeout(Duration::from_millis(1500)) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if bluez.is_none() {
                    match Bluez::new() {
                        Ok(b) => bluez = Some(b),
                        Err(e) => {
                            st.lock().unwrap().error = Some(e);
                            ctx.request_repaint();
                            continue;
                        }
                    }
                }
                let b = bluez.as_ref().unwrap();
                let adapter_path = st.lock().unwrap().adapter.as_ref().map(|a| a.path.clone()).unwrap_or_else(|| "/org/bluez/hci0".into());
                if let Some(cmd) = cmd {
                    let (label, done): (&str, &str) = match &cmd {
                        BtCmd::Connect(_) => ("Connecting to the ring", "Connected."),
                        BtCmd::Disconnect(_) => ("Disconnecting", "Disconnected."),
                        BtCmd::Pair(_) => ("Pairing with the ring", "Paired and connected."),
                        BtCmd::Forget(_) => ("Forgetting the ring", "Forgotten. Pair it again to use it."),
                        BtCmd::Scan(true) => ("Starting the search", "Searching for rings for 30 seconds."),
                        BtCmd::Scan(false) => ("Stopping the search", "Search stopped."),
                        BtCmd::Power(_) => ("Switching Bluetooth", "Done."),
                        BtCmd::Gatt(_) => ("Reading the ring's services", "Read."),
                    };
                    st.lock().unwrap().busy = Some(label.into());
                    ctx.request_repaint();
                    let r = match cmd {
                        BtCmd::Connect(p) => b.connect(&p),
                        BtCmd::Disconnect(p) => b.disconnect(&p),
                        BtCmd::Pair(p) => b.pair(&p),
                        BtCmd::Forget(p) => b.forget(&p),
                        BtCmd::Scan(on) => {
                            scan_until = on.then(|| Instant::now() + Duration::from_secs(30));
                            b.scan(&adapter_path, on)
                        }
                        BtCmd::Power(on) => b.set_powered(&adapter_path, on),
                        BtCmd::Gatt(p) => b.gatt(&p).map(|g| st.lock().unwrap().gatt = Some(g)),
                    };
                    let mut s = st.lock().unwrap();
                    s.busy = None;
                    s.result = Some(r.map(|()| done.to_string()));
                }
                if scan_until.is_some_and(|t| Instant::now() > t) {
                    scan_until = None;
                    let _ = b.scan(&adapter_path, false);
                }
                let prefix = pf.lock().unwrap().clone();
                let (rings, adapter) = (b.rings(&prefix), b.adapter());
                let mut s = st.lock().unwrap();
                let before = (s.rings.clone(), s.adapter.clone(), s.error.clone(), s.scanning);
                match (rings, adapter) {
                    (Ok(r), Ok(a)) => {
                        s.error = if a.is_none() { Some("This computer has no Bluetooth adapter.".into()) } else { None };
                        s.rings = r;
                        s.adapter = a;
                    }
                    (Err(e), _) | (_, Err(e)) => s.error = Some(e),
                }
                s.scanning = scan_until.is_some();
                if before != (s.rings.clone(), s.adapter.clone(), s.error.clone(), s.scanning) {
                    ctx.request_repaint();
                }
                drop(s);
                ctx.request_repaint_after(Duration::from_millis(1600));
            }
        });
        Bt { state, tx, prefix }
    }

    pub fn send(&self, cmd: BtCmd) {
        let _ = self.tx.send(cmd);
    }
}

pub struct LogLine {
    pub at: f32,
    pub text: String,
    pub raw: bool,
}

pub struct App {
    pub page: Page,
    pub config: Config,
    saved: Config,
    last_frame: Config,
    last_edit: Instant,
    pub save_error: Option<String>,
    inbox: Arc<Mutex<Inbox>>,
    pub service_up: bool,
    pub status: Status,
    pub bt: Bt,
    pub log: VecDeque<LogLine>,
    pub started: Instant,
    /// When each ring control was last used, to light its row up.
    pub flash: HashMap<String, Instant>,
    /// The control whose action is open for editing.
    pub editing: Option<String>,
    pub ed: widgets::EditorState,
    pub renaming_profile: Option<String>,
    pub new_app: String,
    /// The last program that had focus other than this window.
    pub last_other_app: String,
    pub show_raw: bool,
    pub confirm: Option<Confirm>,
    pub setup_msg: Option<Result<String, String>>,
    pub autostart: bool,
    pub in_menu: bool,
    pub rules_ok: bool,
    /// The outcome of the permissions dialog, which runs on a thread of its own.
    pub rules_job: Option<mpsc::Receiver<Result<(), String>>>,
}

#[derive(Clone, PartialEq)]
pub enum Confirm {
    Forget(String, String),
    DeleteProfile(String),
    ResetAll,
}

/// The little pictures beside the page names, drawn about a centre.
fn nav_icon(paint: &egui::Painter, page: Page, c: egui::Pos2, ink: egui::Color32) {
    let line = egui::Stroke::new(1.7, ink);
    match page {
        Page::Ring => {
            paint.circle_stroke(c + egui::vec2(0.0, 1.5), 5.5, line);
            paint.rect_filled(egui::Rect::from_center_size(c + egui::vec2(0.0, -6.5), egui::vec2(8.0, 3.6)), 1.8, ink);
        }
        Page::Buttons => {
            paint.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(10.0, 15.0)), 5.0, line, egui::StrokeKind::Middle);
            paint.line_segment([c + egui::vec2(0.0, -4.5), c + egui::vec2(0.0, -1.0)], line);
        }
        Page::Settings => {
            for (y, x) in [(-4.0, 2.5), (4.0, -2.5)] {
                paint.line_segment([c + egui::vec2(-7.5, y), c + egui::vec2(7.5, y)], line);
                paint.circle_filled(c + egui::vec2(x, y), 3.2, ink);
            }
        }
        Page::Diagnostics => {
            let pts = [(-8.0, 1.0), (-4.0, 1.0), (-2.0, -5.0), (1.5, 6.0), (3.5, 1.0), (8.0, 1.0)];
            paint.add(egui::Shape::line(pts.iter().map(|(x, y)| c + egui::vec2(*x, *y)).collect(), line));
        }
        Page::Help => {
            paint.circle_stroke(c, 7.5, line);
            paint.text(c + egui::vec2(0.0, -0.5), egui::Align2::CENTER_CENTER, "?", theme::font(800, 11.5), ink);
        }
    }
}

/// One page in the sidebar: a filled pill when it is the page showing.
fn nav_item(ui: &mut egui::Ui, selected: bool, page: Page, name: &'static str) -> egui::Response {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    resp.widget_info(move || egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
    let (fill, ink, weight) = if selected {
        (Some(p.chosen_bg), p.chosen_fg, 800)
    } else if resp.hovered() {
        (Some(p.hover_bg), p.text, 600)
    } else {
        (None, p.text, 600)
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, theme::RADIUS_SMALL, fill);
    }
    nav_icon(ui.painter(), page, egui::pos2(rect.left() + 20.0, rect.center().y), ink);
    ui.painter().text(egui::pos2(rect.left() + 40.0, rect.center().y), egui::Align2::LEFT_CENTER, name, theme::font(weight, 14.5), ink);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, theme::RADIUS_SMALL, egui::Stroke::new(1.5, p.focus), egui::StrokeKind::Outside);
    }
    resp
}

/// The app's mark: a ring with its control bar, the bar in the colour of the ring's state.
fn logo(paint: &egui::Painter, rect: egui::Rect, bar: egui::Color32) {
    let p = pal();
    let k = rect.width() / 30.0;
    paint.rect(rect, 8.0 * k, p.panel_2, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let c = rect.center();
    paint.circle_stroke(c + egui::vec2(0.0, 2.6 * k), 7.4 * k, egui::Stroke::new(3.4 * k, p.text));
    let bar_rect = egui::Rect::from_center_size(c + egui::vec2(0.0, -7.6 * k), egui::vec2(12.0 * k, 5.4 * k));
    paint.rect_filled(bar_rect.expand(1.4 * k), 4.2 * k, p.panel_2);
    paint.rect_filled(bar_rect, 2.7 * k, bar);
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, page: Page) -> App {
        let (config, error) = config::load();
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, theme::wants_dark(&config.settings.theme, &cc.egui_ctx));
        // Raise this window when the app is started a second time.
        let _ = std::fs::remove_file(ipc::window_socket_path());
        if let Ok(listener) = UnixListener::bind(ipc::window_socket_path()) {
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                for _ in listener.incoming().flatten() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            });
        }
        let now = Instant::now();
        App {
            page,
            bt: Bt::start(cc.egui_ctx.clone(), config.settings.device.clone()),
            saved: config.clone(),
            last_frame: config.clone(),
            config,
            last_edit: now,
            save_error: error,
            inbox: service_link(cc.egui_ctx.clone()),
            service_up: false,
            status: Status::default(),
            log: VecDeque::new(),
            started: now,
            flash: HashMap::new(),
            editing: None,
            ed: widgets::EditorState::default(),
            renaming_profile: None,
            new_app: String::new(),
            last_other_app: String::new(),
            show_raw: false,
            confirm: None,
            setup_msg: None,
            autostart: crate::setup::autostart_on(),
            in_menu: crate::setup::menu_on(),
            rules_ok: crate::setup::rules_installed(),
            rules_job: None,
        }
    }

    /// The profile shown on the Buttons page: the one chosen by hand.
    pub fn profile_name(&self) -> String {
        if self.config.profile(&self.status.base_profile).is_some() {
            self.status.base_profile.clone()
        } else {
            self.config.profiles[0].name.clone()
        }
    }

    pub fn tell(&self, cmd: Cmd) {
        ipc::tell(&cmd);
    }

    /// Takes in what the service sent and saves the config once edits have settled.
    fn pump(&mut self, ctx: &egui::Context) {
        let (connected, status, msgs) = {
            let mut b = self.inbox.lock().unwrap();
            (b.connected, b.status.take(), std::mem::take(&mut b.msgs))
        };
        self.service_up = connected;
        if let Some(s) = status {
            if !s.focused_app.is_empty() && !s.focused_app.contains("jx11-control") {
                self.last_other_app = s.focused_app.clone();
            }
            self.status = s;
        }
        if !connected {
            self.status.attached = false;
        }
        let at = self.started.elapsed().as_secs_f32();
        for m in msgs {
            match m {
                Msg::Fired { trigger, phase, did, acted } => {
                    if phase != "up" {
                        self.flash.insert(trigger.clone(), Instant::now());
                    }
                    let what = match phase.as_str() {
                        "down" => "pressed",
                        "up" => "released",
                        _ => "used",
                    };
                    let note = if acted || phase == "up" { "" } else { "  (not acted on)" };
                    self.log.push_back(LogLine { at, text: format!("{} {what}: {did}{note}", self.config.label(&trigger)), raw: false });
                }
                Msg::Report { hex } => self.log.push_back(LogLine { at, text: hex, raw: true }),
                Msg::Status(_) => {}
            }
        }
        while self.log.len() > 600 {
            self.log.pop_front();
        }
        if self.flash.values().any(|t| t.elapsed() < Duration::from_millis(700)) {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        *self.bt.prefix.lock().unwrap() = self.config.settings.device.clone();

        if self.config != self.last_frame {
            self.last_frame = self.config.clone();
            self.last_edit = Instant::now();
        }
        if self.config != self.saved {
            if self.last_edit.elapsed() > Duration::from_millis(350) {
                let mut clean = self.config.clone();
                clean.repair();
                match config::save(&clean) {
                    Ok(()) => {
                        self.save_error = None;
                        self.tell(Cmd::Reload);
                    }
                    Err(e) => self.save_error = Some(e),
                }
                self.saved = self.config.clone();
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        if let Some(rx) = &self.rules_job {
            if let Ok(r) = rx.try_recv() {
                self.rules_job = None;
                self.rules_ok = crate::setup::rules_installed();
                self.setup_msg = Some(r.map(|()| "Permissions installed. Reconnect the ring (or wait for it to sleep and wake) for them to apply to it.".to_string()));
                self.tell(Cmd::Reload);
            }
        }
    }

    /// The colour of the ring's state: connected and mapped, away, paused, or in trouble.
    fn tone_color(&self) -> egui::Color32 {
        let p = pal();
        if !self.service_up {
            return p.danger;
        }
        match crate::tray::tone(&self.status) {
            icon::Tone::Live => p.ok,
            icon::Tone::Away => p.faint,
            icon::Tone::Paused => p.chosen_edge,
            icon::Tone::Trouble => p.danger,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
            logo(ui.painter(), rect, self.tone_color());
            ui.label(egui::RichText::new("JX11 Control").font(theme::font(800, 17.0)));
        });
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for (page, name, what) in Page::ALL {
            if nav_item(ui, self.page == page, page, name).on_hover_text(what).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(12.5).color(pal().faint));
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, self.tone_color());
            if self.service_up {
                ui.label(theme::weight(crate::tray::headline(&self.status), 700));
                let name = &self.status.profile;
                let chip = widgets::chip(ui, &format!("Profile: {name}"), p.muted);
                if *name != self.status.base_profile {
                    chip.on_hover_text(format!("{} has focus, and it uses this profile.", self.status.focused_app));
                }
            } else {
                ui.label(theme::weight("The background service is not running, so the ring is not mapped.", 700));
                if ui.add(widgets::primary("Start it")).clicked() {
                    crate::start_service();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hint = if self.status.paused {
                    "Take the ring over again and apply your mappings."
                } else {
                    "Hand the ring back to its built-in behaviour until you resume."
                };
                let button = if self.status.paused { widgets::primary("Resume") } else { egui::Button::new("Pause") };
                let b = ui.add_enabled(self.service_up, button);
                if b.on_hover_text(hint).on_disabled_hover_text("The background service is not running.").clicked() {
                    self.tell(Cmd::Pause { on: !self.status.paused });
                }
            });
        });
    }

    /// Things that are wrong and what to do about each, above whatever page is showing.
    fn banners(&mut self, ui: &mut egui::Ui) {
        let pal = pal();
        let mut notes: Vec<(egui::Color32, String, Option<Page>)> = Vec::new();
        if let Some(e) = &self.save_error {
            notes.push((pal.danger, e.clone(), None));
        }
        if let Some(e) = &self.status.config_error {
            notes.push((pal.danger, e.clone(), None));
        }
        if let Some(p) = &self.status.problem {
            notes.push((pal.danger, p.clone(), Some(Page::Settings)));
        }
        if self.service_up && self.status.takeover == "failed" {
            notes.push((pal.danger, format!("The ring is not taken over, so your mappings are not applied. {}", self.status.takeover_detail), Some(Page::Settings)));
        }
        for (color, text, page) in notes {
            egui::Frame::new().fill(widgets::mix(pal.panel, color, 0.16)).stroke(egui::Stroke::new(1.0, widgets::mix(pal.panel, color, 0.45))).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::weight(text, 600));
                    if let Some(p) = page {
                        if self.page != p && ui.link("Open Settings").clicked() {
                            self.page = p;
                        }
                    }
                });
            });
            ui.add_space(4.0);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(what) = self.confirm.clone() else { return };
        let (title, body, yes) = match &what {
            Confirm::Forget(_, name) => (
                format!("Forget {name}?"),
                "The computer will no longer know this ring. To use it again, hold its button until the light flashes and pair it from here.".to_string(),
                "Forget the ring",
            ),
            Confirm::DeleteProfile(name) => (format!("Delete the profile {name}?"), "Its mappings are removed. This cannot be undone.".to_string(), "Delete the profile"),
            Confirm::ResetAll => (
                "Put everything back to how it started?".to_string(),
                "All profiles, mappings, names and settings return to their defaults. This cannot be undone.".to_string(),
                "Reset everything",
            ),
        };
        let modal = egui::Modal::new(egui::Id::unique("jx11-confirm")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(egui::RichText::new(title).font(theme::font(800, 18.0)));
            ui.label(body);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
                if ui.add(widgets::dangerous(yes)).clicked() {
                    match &what {
                        Confirm::Forget(path, _) => self.bt.send(BtCmd::Forget(path.clone())),
                        Confirm::DeleteProfile(name) => {
                            self.config.profiles.retain(|p| &p.name != name);
                            self.config.repair();
                            let first = self.config.profiles[0].name.clone();
                            self.status.base_profile = first.clone();
                            self.tell(Cmd::Profile { name: first });
                        }
                        Confirm::ResetAll => {
                            self.config = Config::default();
                            self.editing = None;
                        }
                    }
                    self.confirm = None;
                }
            });
        });
        if modal.should_close() {
            self.confirm = None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        let dark = theme::wants_dark(&self.config.settings.theme, &ctx);
        if dark != theme::is_dark() {
            theme::apply(&ctx, dark);
        }
        // Panels float on the window's background with a gap between them.
        let bg = pal().bg;
        let bare = |left: i8, right: i8, top: i8, bottom: i8| egui::Frame::new().fill(bg).inner_margin(egui::Margin { left, right, top, bottom });
        egui::Panel::left("nav").resizable(false).show_separator_line(false).exact_size(204.0).frame(bare(8, 4, 8, 8)).show(ui, |ui| {
            widgets::floating(ui, egui::Margin::same(10), true, |ui| self.sidebar(ui));
        });
        egui::Panel::top("status").show_separator_line(false).frame(bare(4, 8, 8, 4)).show(ui, |ui| {
            widgets::floating(ui, egui::Margin::symmetric(14, 8), false, |ui| self.status_bar(ui));
        });
        egui::CentralPanel::default().frame(bare(4, 0, 4, 0)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Room at the right for the scroll bar and the window's edge.
                ui.set_max_width((ui.available_width() - 14.0).min(800.0));
                ui.add_space(4.0);
                self.banners(ui);
                match self.page {
                    Page::Ring => self.page_ring(ui),
                    Page::Buttons => self.page_buttons(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::Diagnostics => self.page_diagnostics(ui),
                    Page::Help => self.page_help(ui),
                }
                ui.add_space(16.0);
            });
        });
        self.confirm_dialog(&ctx);
    }
}

/// Opens the settings window, or raises the one already open. Returns the exit code.
pub fn run(_service_started: bool) -> i32 {
    if let Ok(mut s) = UnixStream::connect(ipc::window_socket_path()) {
        let _ = s.write_all(b"show\n");
        return 0;
    }
    let page = std::env::args().skip_while(|a| a != "--page").nth(1).and_then(|w| Page::from_word(&w)).unwrap_or(Page::Ring);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("JX11 Control")
            .with_app_id("jx11-control")
            .with_inner_size([940.0, 660.0])
            .with_min_inner_size([760.0, 480.0])
            .with_icon(egui::IconData { rgba: icon::rgba(128, icon::Tone::Live), width: 128, height: 128 }),
        ..Default::default()
    };
    let r = eframe::run_native("jx11-control", options, Box::new(move |cc| Ok(Box::new(App::new(cc, page)))));
    let _ = std::fs::remove_file(ipc::window_socket_path());
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Could not open the window: {e}");
            1
        }
    }
}
