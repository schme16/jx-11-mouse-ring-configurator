//! The background service: reads the ring, works out which control was used, and does what the
//! active profile says.

use crate::bluez::{self, Bluez};
use crate::config::{self, Action, Config};
use crate::gesture::Recognizer;
use crate::grab::{Grab, Mode};
use crate::hid::{self, Decoder, HidEvent};
use crate::ipc::{self, Cmd, Msg, Status};
use crate::ring::{self, Read1, Reader, RingDev};
use crate::uinput::Uinput;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub static QUIT: AtomicBool = AtomicBool::new(false);
/// The signal that asked the service to stop, if one did.
pub static SIGNAL: AtomicI32 = AtomicI32::new(0);
static WHY: Mutex<String> = Mutex::new(String::new());

/// Asks the service to stop, keeping the first reason given for the log.
pub fn quit(why: &str) {
    if let Ok(mut w) = WHY.lock() {
        if w.is_empty() {
            *w = why.to_string();
        }
    }
    QUIT.store(true, Ordering::Relaxed);
}

/// Why the service is stopping, for the log.
pub fn why_quit() -> String {
    let why = WHY.lock().map(|w| w.clone()).unwrap_or_default();
    match (why.is_empty(), SIGNAL.load(Ordering::Relaxed)) {
        (false, _) => why,
        (true, 0) => "no reason recorded".into(),
        (true, s) => format!("signal {s}"),
    }
}

/// Who is on the other end of a connection: its process id and command line.
fn peer(stream: &UnixStream) -> String {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: cred and len are valid for the call and len says how big cred is.
    let ok = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut libc::ucred as *mut libc::c_void, &mut len) } == 0;
    if !ok {
        return "an unknown program".into();
    }
    let cmd = std::fs::read(format!("/proc/{}/cmdline", cred.pid)).map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim().to_string()).unwrap_or_default();
    format!("pid {} ({cmd})", cred.pid)
}

/// What the service remembers between runs. The config file belongs to the settings window.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct State {
    pub profile: String,
    pub seen: Vec<String>,
}

fn state_path() -> std::path::PathBuf {
    config::dir().join("state.json")
}

type StatusHook = Box<dyn Fn(&Status, &Config) + Send>;

pub struct Shared {
    pub config: Mutex<Config>,
    pub state: Mutex<State>,
    status: Mutex<Status>,
    pub focused: Mutex<String>,
    pub paused: AtomicBool,
    /// Goes up whenever something changes that the ring session must react to.
    pub generation: AtomicU64,
    clients: Mutex<Vec<mpsc::Sender<String>>>,
    pub hook: Mutex<Option<StatusHook>>,
}

impl Shared {
    pub fn new() -> Arc<Shared> {
        let (config, config_error) = config::load();
        let mut state: State = std::fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if config.profile(&state.profile).is_none() {
            state.profile = config.profiles[0].name.clone();
        }
        let status = Status { version: env!("CARGO_PKG_VERSION").into(), takeover: "off".into(), config_error, ..Status::default() };
        Arc::new(Shared {
            config: Mutex::new(config),
            state: Mutex::new(state),
            status: Mutex::new(status),
            focused: Mutex::new(String::new()),
            paused: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            clients: Mutex::new(Vec::new()),
            hook: Mutex::new(None),
        })
    }

    fn save_state(&self) {
        let text = serde_json::to_string_pretty(&*self.state.lock().unwrap()).unwrap_or_default();
        let _ = config::write_atomic(&state_path(), &text);
    }

    /// The profile in force: the focused program's if one claims it, otherwise the one chosen by hand.
    pub fn effective_profile(&self) -> String {
        let config = self.config.lock().unwrap();
        let base = self.state.lock().unwrap().profile.clone();
        if config.settings.auto_switch {
            if let Some(p) = config.profile_for_app(&self.focused.lock().unwrap()) {
                return p.name.clone();
            }
        }
        base
    }

    pub fn broadcast(&self, msg: &Msg) {
        let mut clients = self.clients.lock().unwrap();
        if clients.is_empty() {
            return;
        }
        let line = serde_json::to_string(msg).unwrap_or_default();
        clients.retain(|c| c.send(line.clone()).is_ok());
    }

    /// Changes the status, then tells every listener if anything is different.
    pub fn update(&self, change: impl FnOnce(&mut Status)) {
        let profile = self.effective_profile();
        let snapshot = {
            let mut s = self.status.lock().unwrap();
            let before = s.clone();
            change(&mut s);
            s.profile = profile;
            s.base_profile = self.state.lock().unwrap().profile.clone();
            s.seen = self.state.lock().unwrap().seen.clone();
            s.focused_app = self.focused.lock().unwrap().clone();
            s.paused = self.paused.load(Ordering::Relaxed);
            if *s == before {
                return;
            }
            s.clone()
        };
        self.broadcast(&Msg::Status(snapshot.clone()));
        if let Some(hook) = &*self.hook.lock().unwrap() {
            hook(&snapshot, &self.config.lock().unwrap());
        }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn set_profile(&self, name: &str) {
        let exists = self.config.lock().unwrap().profile(name).is_some();
        if exists {
            self.state.lock().unwrap().profile = name.to_string();
            self.save_state();
            self.update(|_| {});
        }
    }

    pub fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.update(|_| {});
    }

    pub fn reload(&self) {
        let (config, error) = config::load();
        let first = config.profiles[0].name.clone();
        let keep = config.profile(&self.state.lock().unwrap().profile).is_some();
        *self.config.lock().unwrap() = config;
        if !keep {
            self.state.lock().unwrap().profile = first;
            self.save_state();
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.update(|s| s.config_error = error);
    }

    pub fn handle(&self, cmd: Cmd, who: &str) {
        match cmd {
            Cmd::Reload => self.reload(),
            Cmd::Profile { name } => self.set_profile(&name),
            Cmd::Pause { on } => {
                crate::log::line(&format!("{} by {who}", if on { "Paused" } else { "Resumed" }));
                self.set_paused(on)
            }
            Cmd::Quit => quit(&format!("asked to stop by {who}")),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Down,
    Up,
    Once,
}

struct Session<'a> {
    shared: &'a Arc<Shared>,
    uinput: &'a mut Option<Uinput>,
    grab: Option<Grab>,
    /// Keys held on the virtual device for each ring control that is still down.
    held: HashMap<String, Vec<u16>>,
}

/// Long enough for every program to notice a key before it is released.
const TAP: Duration = Duration::from_millis(12);

/// How long after the ring's devices are taken over to stir the pointer, so the cursor the
/// desktop hid when the ring appeared comes back. Twice, because the desktop can notice the
/// ring a moment after the takeover as well as before it.
const CURSOR_BACK: [Duration; 2] = [Duration::from_millis(150), Duration::from_millis(1000)];

impl Session<'_> {
    fn acting(&self) -> bool {
        self.uinput.is_some() && self.grab.as_ref().is_some_and(|g| g.active())
    }

    fn release(&mut self, trigger: &str) {
        if let (Some(codes), Some(u)) = (self.held.remove(trigger), self.uinput.as_mut()) {
            for c in codes.iter().rev() {
                u.key(*c, false);
            }
        }
    }

    fn release_all(&mut self) {
        let held: Vec<String> = self.held.keys().cloned().collect();
        for t in held {
            self.release(&t);
        }
    }

    fn trigger(&mut self, id: &str, phase: Phase) {
        let new = {
            let mut st = self.shared.state.lock().unwrap();
            if st.seen.iter().any(|s| s == id) {
                false
            } else {
                st.seen.push(id.to_string());
                true
            }
        };
        if new {
            self.shared.save_state();
            self.shared.update(|_| {});
        }
        let profile = self.shared.effective_profile();
        let action = self.shared.config.lock().unwrap().profile(&profile).and_then(|p| p.map.get(id).cloned());
        let acting = self.acting();
        let did = match &action {
            Some(a) => a.summary(),
            None => "Not set".into(),
        };
        let phase_name = match phase {
            Phase::Down => "down",
            Phase::Up => "up",
            Phase::Once => "once",
        };
        if phase != Phase::Up {
            crate::log::line(&format!("  {id}: {did}{}", if acting && action.is_some() { "" } else { " (not acted on)" }));
        }
        self.shared.broadcast(&Msg::Fired { trigger: id.to_string(), phase: phase_name.into(), did, acted: acting && action.is_some() });
        if phase == Phase::Up {
            self.release(id);
            return;
        }
        if !acting {
            return;
        }
        let Some(action) = action else { return };
        let Some(u) = self.uinput.as_mut() else { return };
        match action {
            Action::Nothing => {}
            Action::Keys { keys } => {
                let Ok(chords) = crate::keys::parse(&keys) else { return };
                if phase == Phase::Down && chords.len() == 1 {
                    // One chord follows the ring's button: held while it is held.
                    let codes: Vec<u16> = chords[0].iter().map(|d| d.code).collect();
                    for c in &codes {
                        u.key(*c, true);
                    }
                    self.held.insert(id.to_string(), codes);
                } else {
                    for chord in chords {
                        for d in &chord {
                            u.key(d.code, true);
                        }
                        std::thread::sleep(TAP);
                        for d in chord.iter().rev() {
                            u.key(d.code, false);
                        }
                        std::thread::sleep(TAP);
                    }
                }
            }
            Action::Mouse { button } => {
                if phase == Phase::Down && button.clicks() == 1 {
                    // Follows the ring's key: held while it is held.
                    u.key(button.code(), true);
                    self.held.insert(id.to_string(), vec![button.code()]);
                } else {
                    for n in 0..button.clicks() {
                        if n > 0 {
                            std::thread::sleep(TAP);
                        }
                        u.key(button.code(), true);
                        std::thread::sleep(TAP);
                        u.key(button.code(), false);
                    }
                }
            }
            Action::Scroll { dir, amount } => match dir {
                config::Dir::Up => u.scroll(amount, false),
                config::Dir::Down => u.scroll(-amount, false),
                config::Dir::Right => u.scroll(amount, true),
                config::Dir::Left => u.scroll(-amount, true),
            },
            Action::Command { command } => {
                if !command.trim().is_empty() {
                    let mut cmd = std::process::Command::new("sh");
                    cmd.arg("-c").arg(&command).stdin(std::process::Stdio::null());
                    crate::stand_alone(&mut cmd, false);
                    if let Ok(mut child) = cmd.spawn() {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                }
            }
            Action::Profile { name } => {
                let next = if name.is_empty() {
                    let config = self.shared.config.lock().unwrap();
                    let base = self.shared.state.lock().unwrap().profile.clone();
                    let i = config.profiles.iter().position(|p| p.name == base).unwrap_or(0);
                    config.profiles[(i + 1) % config.profiles.len()].name.clone()
                } else {
                    name
                };
                self.shared.set_profile(&next);
            }
        }
    }
}

fn explain_open(what: &str, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("No permission to open {what}. Install the device permissions from Settings."),
        std::io::ErrorKind::NotFound => format!("{what} does not exist on this system."),
        _ => format!("Could not open {what}: {e}"),
    }
}

/// One connection of the ring, from the moment it appears until it goes away.
fn session(shared: &Arc<Shared>, dev: RingDev, uinput: &mut Option<Uinput>) {
    let mut reader = match Reader::open(&dev) {
        Ok(r) => r,
        Err(e) => {
            let why = explain_open(&dev.hidraw.display().to_string(), &e);
            crate::log::line(&format!("Ring found but not opened: {why}"));
            shared.update(|s| s.problem = Some(why));
            return;
        }
    };
    let mut problem = None;
    if uinput.is_none() {
        match Uinput::open() {
            Ok(u) => *uinput = Some(u),
            Err(e) => problem = Some(explain_open("/dev/uinput, the virtual input device", &e)),
        }
    }
    let mut decoder = Decoder::new(hid::parse(&dev.descriptor));
    let mut recognizer = Recognizer::new(shared.config.lock().unwrap().settings.swipe_threshold);
    let mut sess = Session { shared, uinput, grab: None, held: HashMap::new() };
    shared.update(|s| {
        s.attached = true;
        s.ring_name = dev.name.clone();
        s.address = dev.address.clone();
        s.hidraw = dev.hidraw.display().to_string();
        s.descriptor = dev.descriptor.iter().map(|b| format!("{b:02x}")).collect();
        s.problem = problem;
    });
    crate::log::line(&format!("Ring connected: {} at {}, {} input devices{}", dev.name, dev.hidraw.display(), dev.inputs.len(), sess.shared.status().problem.map(|p| format!(". Problem: {p}")).unwrap_or_default()));
    let began = Instant::now();
    let (mut reports, mut last_report) = (0u32, began);
    let mut generation = u64::MAX;
    let mut held = 0;
    let mut stir: Vec<Instant> = Vec::new();
    while !QUIT.load(Ordering::Relaxed) {
        let g = shared.generation.load(Ordering::Relaxed);
        if g != generation {
            generation = g;
            let (take_over, threshold) = {
                let c = shared.config.lock().unwrap();
                (c.settings.take_over, c.settings.swipe_threshold)
            };
            recognizer.threshold = threshold;
            let want = take_over && !shared.paused.load(Ordering::Relaxed) && sess.uinput.is_some();
            if want && sess.grab.is_none() {
                sess.grab = Some(Grab::acquire(&dev));
            } else if !want && sess.grab.is_some() {
                sess.release_all();
                sess.grab = None;
            }
            publish_takeover(shared, &sess.grab, take_over);
        }
        // On every pass, not only the idle ones: a wheel kept spinning leaves none.
        if let Some(grab) = &mut sess.grab {
            let before = (grab.mode, grab.detail.clone());
            grab.ensure();
            if (grab.mode, grab.detail.clone()) != before {
                publish_takeover(shared, &sess.grab, true);
            }
        }
        let now = Instant::now();
        let now_held = sess.grab.as_ref().map_or(0, |g| g.held());
        if now_held > held {
            stir = CURSOR_BACK.iter().map(|d| now + *d).collect();
        }
        held = now_held;
        if stir.first().is_some_and(|t| now >= *t) {
            stir.retain(|t| now < *t);
            if sess.acting() && sess.held.is_empty() {
                if let Some(u) = sess.uinput.as_mut() {
                    u.stir();
                }
            }
        }
        if let Some(g) = recognizer.poll(now) {
            sess.trigger(&g.kind.id(), Phase::Once);
        }
        // Wake in time to report taps that are waiting to settle, and to stir the pointer.
        let due = [recognizer.due_in(now), stir.first().map(|t| t.saturating_duration_since(now))];
        let wait = due.iter().flatten().min().map(|d| d.as_millis() as i32 + 1).unwrap_or(250).min(250);
        match reader.read(wait) {
            Read1::Gone => break,
            Read1::Idle => {}
            Read1::Report(bytes) => {
                reports += 1;
                last_report = Instant::now();
                shared.broadcast(&Msg::Report { hex: ring::hex(&bytes) });
                for ev in decoder.feed(&bytes) {
                    match ev {
                        HidEvent::Key { usage, down } => {
                            let control = shared.config.lock().unwrap().key_control(usage);
                            sess.trigger(&control, if down { Phase::Down } else { Phase::Up });
                        }
                        HidEvent::Touch { tip, x, y, .. } => {
                            if let Some(g) = recognizer.feed(tip, x, y, Instant::now()) {
                                sess.trigger(&g.kind.id(), Phase::Once);
                            }
                        }
                        // Rings that are also real mice keep working as mice.
                        HidEvent::Rel { dx, dy } => {
                            if sess.acting() {
                                if let Some(u) = sess.uinput.as_mut() {
                                    u.motion(dx, dy);
                                }
                            }
                        }
                        HidEvent::Wheel { amount, horizontal } => {
                            if sess.acting() {
                                if let Some(u) = sess.uinput.as_mut() {
                                    u.scroll(amount as f32, horizontal);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for ev in decoder.release_all() {
        if let HidEvent::Key { usage, .. } = ev {
            let control = shared.config.lock().unwrap().key_control(usage);
            sess.trigger(&control, Phase::Up);
        }
    }
    sess.release_all();
    sess.grab = None;
    crate::log::line(&format!(
        "Ring {} after {:.1} s and {reports} reports, the last {:.1} s before",
        if QUIT.load(Ordering::Relaxed) { "let go of" } else { "gone" },
        began.elapsed().as_secs_f32(),
        last_report.elapsed().as_secs_f32()
    ));
    shared.update(|s| {
        s.attached = false;
        s.takeover = "off".into();
        s.takeover_detail.clear();
        s.problem = None;
    });
}

fn publish_takeover(shared: &Arc<Shared>, grab: &Option<Grab>, wanted: bool) {
    let (mode, detail) = match grab {
        Some(g) => (
            match g.mode {
                Mode::Evdev => "evdev",
                Mode::X11 => "x11",
                Mode::Failed => "failed",
            },
            g.detail.clone(),
        ),
        None if shared.paused.load(Ordering::Relaxed) => ("off", "Paused: the ring behaves as it does without this app.".to_string()),
        None if !wanted => ("off", "Taking over the ring is switched off in Settings, so it behaves as it does without this app.".to_string()),
        None => ("failed", "The virtual input device could not be made.".to_string()),
    };
    let before = shared.status();
    if (before.takeover.as_str(), &before.takeover_detail) != (mode, &detail) {
        crate::log::line(&format!("Takeover {mode}: {detail}"));
    }
    shared.update(|s| {
        s.takeover = mode.into();
        s.takeover_detail = detail;
    });
}

/// Waits for the ring and runs a session each time it connects. Returns when asked to quit.
pub fn device_loop(shared: &Arc<Shared>) {
    let mut uinput: Option<Uinput> = None;
    while !QUIT.load(Ordering::Relaxed) {
        let prefix = shared.config.lock().unwrap().settings.device.clone();
        if let Some(dev) = ring::find(&prefix) {
            // The kernel makes the input devices a moment after the hidraw node.
            let dev = if dev.inputs.is_empty() {
                std::thread::sleep(Duration::from_millis(300));
                ring::find(&prefix).unwrap_or(dev)
            } else {
                dev
            };
            session(shared, dev, &mut uinput);
        }
        // Short, because until the ring is found and taken over the desktop has it as a
        // touchscreen.
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Keeps the ring's Bluetooth state and battery in the status, and warns when the battery is low.
pub fn bluez_loop(shared: Arc<Shared>) {
    let mut warned = false;
    let mut bluez: Option<Bluez> = None;
    loop {
        if bluez.is_none() {
            bluez = Bluez::new().ok();
        }
        let (prefix, low) = {
            let c = shared.config.lock().unwrap();
            (c.settings.device.clone(), c.settings.low_battery)
        };
        let info = bluez.as_ref().and_then(|b| b.rings(&prefix).ok()).and_then(|r| {
            let address = shared.status().address;
            r.iter().find(|i| i.address == address).cloned().or_else(|| r.into_iter().next())
        });
        if let Some(i) = &info {
            match i.battery {
                Some(b) if i.connected && low > 0 && b <= low => {
                    if !warned {
                        warned = true;
                        bluez::notify(&format!("{} battery is at {b}%", i.name), "Charge the ring soon. It takes about an hour.");
                    }
                }
                Some(_) => warned = false,
                None => {}
            }
        }
        shared.update(|s| s.ring = info);
        // Quicker while the ring is in use, so the battery and state stay fresh without busy work.
        let wait = if shared.status().attached { 15 } else { 5 };
        std::thread::sleep(Duration::from_secs(wait));
    }
}

fn serve(shared: Arc<Shared>, stream: UnixStream) {
    let (tx, rx) = mpsc::channel::<String>();
    let first = serde_json::to_string(&Msg::Status(shared.status())).unwrap_or_default();
    let _ = tx.send(first);
    shared.clients.lock().unwrap().push(tx);
    let who = peer(&stream);
    let Ok(mut out) = stream.try_clone() else { return };
    std::thread::spawn(move || {
        for line in rx {
            if out.write_all(line.as_bytes()).is_err() || out.write_all(b"\n").is_err() {
                break;
            }
        }
    });
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if let Ok(cmd) = serde_json::from_str::<Cmd>(&line) {
            shared.handle(cmd, &who);
        }
    }
}

/// Claims the service socket. None means another service already has it.
pub fn listen() -> Option<UnixListener> {
    if ipc::connect().is_some() {
        return None;
    }
    let path = ipc::socket_path();
    let _ = std::fs::create_dir_all(ipc::runtime_dir());
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path).ok()
}

pub fn ipc_loop(shared: Arc<Shared>, listener: UnixListener) {
    for stream in listener.incoming().flatten() {
        let shared = shared.clone();
        std::thread::spawn(move || serve(shared, stream));
    }
}
