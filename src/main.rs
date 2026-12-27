//! JX11 Control: customise and manage the JX-11 Bluetooth ring.
//!
//! One program in two roles. The background service reads the ring and presses keys for it; it
//! is small and stays running. The settings window is started when wanted and talks to the
//! service over a socket, so closing the window costs nothing and stops nothing.

mod bluez;
mod config;
mod engine;
mod focus;
mod gesture;
mod grab;
mod hid;
mod icon;
mod ipc;
mod keys;
mod log;
mod ring;
mod setup;
mod tray;
mod ui;
mod uinput;

use ipc::{Cmd, Msg};
use std::io::{BufRead, BufReader};
use std::sync::atomic::Ordering;

const HELP: &str = "JX11 Control: customise and manage the JX-11 Bluetooth ring

Usage: jx11-control [command]

  (no command)       Open the settings window, starting the background service if needed
  --background       Run only the background service (what starts at login)
  status             Say how the ring and the service are
  monitor            Print each ring control as it is used, with the raw reports
  log                Print the last things the background service did
  descriptor         Print the ring's HID report layout
  profile NAME       Switch to a profile
  pause | resume     Hand the ring back to its built-in behaviour, or take it over again
  reload             Read the config file again
  start | restart    Start the background service, or stop it and start it again
  quit               Stop the background service
  rules              Print the device permission rule
  rules install      Install it (asks for your password)
  --version          Print the version
";

extern "C" fn on_signal(signal: libc::c_int) {
    engine::SIGNAL.store(signal, Ordering::Relaxed);
    engine::QUIT.store(true, Ordering::Relaxed);
}

/// Makes a program about to be started stand on its own: nothing of ours left open in it, and
/// optionally a session of its own so it outlives whoever started it.
///
/// Closing what it inherits matters inside an AppImage, whose mount stays up for as long as any
/// program holds the pipe the AppImage runtime handed down.
pub fn stand_alone(cmd: &mut std::process::Command, own_session: bool) {
    use std::os::unix::process::CommandExt;
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if own_session {
                libc::setsid();
            }
            if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) != 0 {
                for fd in 3..1024 {
                    libc::close(fd);
                }
            }
            Ok(())
        });
    }
}

/// Opens the settings window as its own program.
pub fn open_window() {
    let mut cmd = std::process::Command::new(setup::launcher());
    cmd.arg("--window").stdin(std::process::Stdio::null());
    stand_alone(&mut cmd, false);
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Starts the background service detached from this program, unless one is already running.
pub fn start_service() -> bool {
    if ipc::connect().is_some() {
        return true;
    }
    let mut cmd = std::process::Command::new(setup::launcher());
    cmd.arg("--background").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // A session of its own, so closing the window or its terminal does not take the service along.
    stand_alone(&mut cmd, true);
    if cmd.spawn().is_err() {
        return false;
    }
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if ipc::connect().is_some() {
            return true;
        }
    }
    false
}

/// Stops the background service if it is running, then starts it.
pub fn restart_service() -> bool {
    if ipc::tell(&Cmd::Quit) {
        // Wait for the old service to let go of its socket.
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if ipc::connect().is_none() {
                break;
            }
        }
    }
    start_service()
}

fn run_service() -> i32 {
    let Some(listener) = engine::listen() else {
        eprintln!("The background service is already running.");
        return 0;
    };
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGHUP, handler);
    }
    log::open();
    // A panic would otherwise go unseen: the service has nowhere to print.
    std::panic::set_hook(Box::new(|info| log::line(&format!("Crashed: {info}"))));
    log::line(&format!("Service started, version {}, pid {}", env!("CARGO_PKG_VERSION"), std::process::id()));
    let shared = engine::Shared::new();
    {
        let s = shared.clone();
        std::thread::spawn(move || engine::ipc_loop(s, listener));
    }
    {
        let s = shared.clone();
        std::thread::spawn(move || engine::bluez_loop(s));
    }
    {
        let s = shared.clone();
        std::thread::spawn(move || focus::watch(s));
    }
    if shared.config.lock().unwrap().settings.tray_icon {
        tray::start(&shared);
    }
    engine::device_loop(&shared);
    log::line(&format!("Service stopping: {}", engine::why_quit()));
    let _ = std::fs::remove_file(ipc::socket_path());
    0
}

/// Reads messages from the service until the first status arrives.
fn first_status() -> Option<ipc::Status> {
    let stream = ipc::connect()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    for line in BufReader::new(stream).lines() {
        if let Ok(Msg::Status(s)) = serde_json::from_str::<Msg>(&line.ok()?) {
            return Some(s);
        }
    }
    None
}

fn print_status() -> i32 {
    let Some(s) = first_status() else {
        println!("The background service is not running. Start it with: jx11-control --background");
        return 1;
    };
    println!("{}", tray::headline(&s));
    if let Some(r) = &s.ring {
        println!("  Address:   {}{}", r.address, if r.paired { "" } else { " (not paired)" });
    }
    println!("  Profile:   {}{}", s.profile, if s.profile != s.base_profile { format!(" (for {}; otherwise {})", s.focused_app, s.base_profile) } else { String::new() });
    println!(
        "  Takeover:  {}",
        match s.takeover.as_str() {
            "evdev" => "on, in the kernel",
            "x11" => "on, in the X server",
            "failed" => "FAILED",
            _ => "off",
        }
    );
    if !s.takeover_detail.is_empty() {
        println!("             {}", s.takeover_detail);
    }
    if s.paused {
        println!("  Paused");
    }
    for p in s.problem.iter().chain(s.config_error.iter()) {
        println!("  Problem:   {p}");
    }
    0
}

fn monitor() -> i32 {
    if let Some(stream) = ipc::connect() {
        println!("Listening through the background service. Use the ring; Ctrl+C stops.");
        let config = config::load().0;
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            match serde_json::from_str::<Msg>(&line) {
                Ok(Msg::Report { hex }) => println!("    report  {hex}"),
                Ok(Msg::Fired { trigger, phase, did, acted }) => {
                    let note = if acted || phase == "up" { "" } else { "  (not acted on)" };
                    println!("{:<24} {:<5} {}{note}", config.label(&trigger), phase, if phase == "up" { "" } else { did.as_str() })
                }
                _ => {}
            }
        }
        return 0;
    }
    // No service: read the ring directly, without acting on anything.
    let config = config::load().0;
    let Some(dev) = ring::find(&config.settings.device) else {
        println!("No ring is connected. Press any button on it to wake it.");
        return 1;
    };
    let mut reader = match ring::Reader::open(&dev) {
        Ok(r) => r,
        Err(e) => {
            println!("Could not open {}: {e}", dev.hidraw.display());
            return 1;
        }
    };
    println!("Reading {} at {} directly. Use the ring; Ctrl+C stops.", dev.name, dev.hidraw.display());
    let mut decoder = hid::Decoder::new(hid::parse(&dev.descriptor));
    let mut recognizer = gesture::Recognizer::new(config.settings.swipe_threshold);
    loop {
        match reader.read(500) {
            ring::Read1::Gone => {
                println!("The ring disconnected.");
                return 0;
            }
            ring::Read1::Idle => {
                if let Some(g) = recognizer.poll(std::time::Instant::now()) {
                    println!("{:<24}", config.label(&g.kind.id()));
                }
            }
            ring::Read1::Report(bytes) => {
                println!("    report  {}", ring::hex(&bytes));
                for ev in decoder.feed(&bytes) {
                    match ev {
                        hid::HidEvent::Key { usage, down } => println!("{:<24} {}", config.label(&config.key_control(usage)), if down { "down" } else { "up" }),
                        hid::HidEvent::Touch { tip, x, y, .. } => {
                            if let Some(g) = recognizer.feed(tip, x, y, std::time::Instant::now()) {
                                println!("{:<24} from {:.2},{:.2} to {:.2},{:.2} in {} ms", config.label(&g.kind.id()), g.start.0, g.start.1, g.end.0, g.end.1, g.duration.as_millis());
                            }
                        }
                        other => println!("{other:?}"),
                    }
                }
            }
        }
    }
}

fn descriptor() -> i32 {
    let config = config::load().0;
    let Some(dev) = ring::find(&config.settings.device) else {
        println!("No ring is connected. Press any button on it to wake it.");
        return 1;
    };
    println!("{} ({}) at {}", dev.name, dev.address, dev.hidraw.display());
    for line in hid::describe(&hid::parse(&dev.descriptor)) {
        println!("{line}");
    }
    println!("Raw: {}", dev.descriptor.iter().map(|b| format!("{b:02x}")).collect::<String>());
    0
}

fn tell(cmd: Cmd) -> i32 {
    if ipc::tell(&cmd) {
        // Give the service a moment to read the line before this program's socket closes.
        std::thread::sleep(std::time::Duration::from_millis(100));
        0
    } else {
        println!("The background service is not running.");
        1
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None | Some("--window") => {
            let service = start_service();
            ui::run(service)
        }
        Some("--background") => run_service(),
        Some("status") => print_status(),
        Some("monitor") => monitor(),
        Some("log") => {
            println!("{}", log::path().display());
            for l in log::tail(60) {
                println!("{l}");
            }
            0
        }
        Some("descriptor") => descriptor(),
        Some("profile") => match args.get(1) {
            Some(name) => tell(Cmd::Profile { name: name.clone() }),
            None => {
                println!("Which profile? Usage: jx11-control profile NAME");
                2
            }
        },
        Some("pause") => tell(Cmd::Pause { on: true }),
        Some("resume") => tell(Cmd::Pause { on: false }),
        Some("reload") => tell(Cmd::Reload),
        Some("quit") => tell(Cmd::Quit),
        Some("start") => {
            if start_service() {
                0
            } else {
                println!("The background service did not start.");
                1
            }
        }
        Some("restart") => {
            if restart_service() {
                0
            } else {
                println!("The background service did not start.");
                1
            }
        }
        Some("rules") if args.get(1).map(String::as_str) == Some("install") => match setup::install_rules() {
            Ok(()) => {
                println!("Installed {}. It applies the next time the ring connects.", setup::RULES_PATH);
                0
            }
            Err(e) => {
                println!("{e}");
                1
            }
        },
        Some("rules") => {
            print!("{}", setup::RULES);
            0
        }
        Some("--version") | Some("-V") => {
            println!("jx11-control {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("--help") | Some("-h") | Some("help") => {
            print!("{HELP}");
            0
        }
        Some(other) => {
            eprintln!("Unknown command \"{other}\".\n\n{HELP}");
            2
        }
    };
    std::process::exit(code);
}
