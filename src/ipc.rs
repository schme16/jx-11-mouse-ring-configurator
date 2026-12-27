//! The line the settings window and the command line use to talk to the background service:
//! one JSON message per line over a Unix socket.

use crate::bluez::RingInfo;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Status {
    pub version: String,
    /// The ring is connected and being read.
    pub attached: bool,
    pub ring_name: String,
    pub address: String,
    pub hidraw: String,
    /// "evdev", "x11", "failed" or "off".
    pub takeover: String,
    pub takeover_detail: String,
    /// Why the ring or the virtual input device could not be opened, if either could not.
    pub problem: Option<String>,
    /// The profile chosen by hand.
    pub base_profile: String,
    /// The profile in force now, which the focused program may have changed.
    pub profile: String,
    pub focused_app: String,
    pub paused: bool,
    /// Controls the ring has been seen to produce.
    pub seen: Vec<String>,
    pub ring: Option<RingInfo>,
    pub config_error: Option<String>,
    /// The ring's raw HID report descriptor, in hex.
    pub descriptor: String,
}

/// Service to window.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Msg {
    Status(Status),
    /// A ring control was used. phase is "down", "up" or "once".
    Fired { trigger: String, phase: String, did: String, acted: bool },
    Report { hex: String },
}

/// Window to service.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Cmd {
    /// Read the config file again.
    Reload,
    Profile { name: String },
    Pause { on: bool },
    Quit,
}

pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from(format!("/tmp/jx11-control-{}", unsafe { libc::getuid() })))
}

pub fn socket_path() -> PathBuf {
    runtime_dir().join("jx11-control.sock")
}

/// Where an open settings window listens, so a second start raises it instead of opening
/// another. JX11_WINDOW_SOCKET names a different place, for screenshots on a hidden display
/// while a real window is open.
pub fn window_socket_path() -> PathBuf {
    match std::env::var_os("JX11_WINDOW_SOCKET") {
        Some(p) => PathBuf::from(p),
        None => runtime_dir().join("jx11-control-window.sock"),
    }
}

pub fn connect() -> Option<UnixStream> {
    UnixStream::connect(socket_path()).ok()
}

pub fn send(stream: &mut UnixStream, cmd: &Cmd) -> bool {
    let mut line = serde_json::to_string(cmd).unwrap_or_default();
    line.push('\n');
    stream.write_all(line.as_bytes()).is_ok()
}

/// Sends one command to the service, if it is running.
pub fn tell(cmd: &Cmd) -> bool {
    tell_all(std::slice::from_ref(cmd))
}

/// Sends several commands down one connection, so the service handles them in order.
pub fn tell_all(cmds: &[Cmd]) -> bool {
    match connect() {
        Some(mut s) => cmds.iter().all(|c| send(&mut s, c)),
        None => false,
    }
}
