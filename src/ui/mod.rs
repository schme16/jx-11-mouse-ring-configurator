//! The settings window. It owns the config file; everything about the live ring comes from the
//! background service over its socket, and everything about Bluetooth straight from BlueZ.

mod pages;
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

pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(52, 178, 150);
pub const WARN: egui::Color32 = egui::Color32::from_rgb(226, 160, 40);
pub const BAD: egui::Color32 = egui::Color32::from_rgb(226, 84, 76);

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

fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(15.0, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(15.0, Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(23.0, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.5, Proportional));
        s.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace));
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.55);
        s.visuals.hyperlink_color = ACCENT;
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, page: Page) -> App {
        style(&cc.egui_ctx);
        let (config, error) = config::load();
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

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new("JX11 Control").size(18.0).strong());
        });
        ui.add_space(10.0);
        for (page, name, what) in Page::ALL {
            let selected = self.page == page;
            let button = egui::Button::new(egui::RichText::new(name).size(15.5)).selected(selected).frame_when_inactive(false).min_size(egui::vec2(ui.available_width(), 34.0));
            if ui.add(button).on_hover_text(what).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(10.0);
            ui.small(format!("Version {}", env!("CARGO_PKG_VERSION")));
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let tone = if !self.service_up {
                BAD
            } else {
                match crate::tray::tone(&self.status) {
                    icon::Tone::Live => ACCENT,
                    icon::Tone::Away => ui.visuals().weak_text_color(),
                    icon::Tone::Paused => WARN,
                    icon::Tone::Trouble => BAD,
                }
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, tone);
            if self.service_up {
                ui.label(crate::tray::headline(&self.status));
                ui.separator();
                let p = &self.status.profile;
                if *p != self.status.base_profile {
                    ui.label(format!("Profile: {p}")).on_hover_text(format!("{} has focus, and it uses this profile.", self.status.focused_app));
                } else {
                    ui.label(format!("Profile: {p}"));
                }
            } else {
                ui.label("The background service is not running, so the ring is not mapped.");
                if ui.button("Start it").clicked() {
                    crate::start_service();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.status.paused { "Resume" } else { "Pause" };
                let hint = if self.status.paused {
                    "Take the ring over again and apply your mappings."
                } else {
                    "Hand the ring back to its built-in behaviour until you resume."
                };
                let b = ui.add_enabled(self.service_up, egui::Button::new(label).selected(self.status.paused));
                if b.on_hover_text(hint).on_disabled_hover_text("The background service is not running.").clicked() {
                    self.tell(Cmd::Pause { on: !self.status.paused });
                }
            });
        });
        ui.add_space(2.0);
    }

    /// Things that are wrong and what to do about each, above whatever page is showing.
    fn banners(&mut self, ui: &mut egui::Ui) {
        let mut notes: Vec<(egui::Color32, String, Option<Page>)> = Vec::new();
        if let Some(e) = &self.save_error {
            notes.push((BAD, e.clone(), None));
        }
        if let Some(e) = &self.status.config_error {
            notes.push((BAD, e.clone(), None));
        }
        if let Some(p) = &self.status.problem {
            notes.push((BAD, p.clone(), Some(Page::Settings)));
        }
        if self.service_up && self.status.takeover == "failed" {
            notes.push((BAD, format!("The ring is not taken over, so your mappings are not applied. {}", self.status.takeover_detail), Some(Page::Settings)));
        }
        for (color, text, page) in notes {
            egui::Frame::new().fill(color.gamma_multiply(0.16)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(text).color(ui.visuals().strong_text_color()));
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
            ui.heading(title);
            ui.label(body);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
                if ui.add(egui::Button::new(egui::RichText::new(yes).color(egui::Color32::WHITE)).fill(BAD.gamma_multiply(0.85))).clicked() {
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
        egui::Panel::left("nav").resizable(false).exact_size(168.0).show(ui, |ui| self.sidebar(ui));
        egui::Panel::top("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(760.0);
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
