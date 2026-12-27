//! Taking the ring away from the desktop, so its built-in strokes and keys stop reaching programs
//! and only the mappings apply.
//!
//! Two ways, tried in order. Grabbing the kernel input devices works everywhere but needs read
//! access to them, which the permissions rule gives. Without that, on X11, the devices can be
//! switched off in the X server instead, which needs no special access.

use crate::ring::RingDev;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceType, XIChangePropertyAux};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::rust_connection::RustConnection;

const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Kernel input devices grabbed.
    Evdev,
    /// Devices switched off in the X server.
    X11,
    /// Not taken over; the reason is in the detail.
    Failed,
}

pub struct Grab {
    pub mode: Mode,
    pub detail: String,
    files: Vec<File>,
    x: Option<XOff>,
    nodes: Vec<PathBuf>,
    names: Vec<String>,
    since: Instant,
    checked: Instant,
}

struct XOff {
    conn: RustConnection,
    enabled_atom: u32,
    ids: Vec<u16>,
}

fn grab_nodes(dev: &RingDev) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    for (node, _) in &dev.inputs {
        let f = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(node).map_err(|e| format!("{}: {e}", node.display()))?;
        // SAFETY: EVIOCGRAB takes an int argument.
        if unsafe { libc::ioctl(f.as_raw_fd(), EVIOCGRAB, 1 as libc::c_ulong) } < 0 {
            return Err(format!("{}: {}", node.display(), std::io::Error::last_os_error()));
        }
        files.push(f);
    }
    if files.is_empty() {
        return Err("The ring has no input devices yet".into());
    }
    Ok(files)
}

impl XOff {
    fn connect() -> Result<XOff, String> {
        let (conn, _) = RustConnection::connect(None).map_err(|e| format!("no X server: {e}"))?;
        conn.xinput_xi_query_version(2, 0).map_err(|e| e.to_string())?.reply().map_err(|e| format!("no XInput 2: {e}"))?;
        let enabled_atom = conn.intern_atom(false, b"Device Enabled").map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom;
        Ok(XOff { conn, enabled_atom, ids: Vec::new() })
    }

    fn set(&self, id: u16, on: bool) -> Result<(), String> {
        self.conn
            .xinput_xi_change_property(id, PropMode::REPLACE, self.enabled_atom, AtomEnum::INTEGER.into(), 1, &XIChangePropertyAux::Data8(vec![on as u8]))
            .map_err(|e| e.to_string())?
            .check()
            .map_err(|e| e.to_string())
    }

    /// Switches off every X device that belongs to the ring and is still on. Returns how many are off.
    fn disable(&mut self, nodes: &[PathBuf], names: &[String]) -> Result<usize, String> {
        let node_atom = self.conn.intern_atom(false, b"Device Node").map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom;
        let reply = self.conn.xinput_xi_query_device(xinput::Device::ALL).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        for info in reply.infos {
            if !matches!(info.type_, DeviceType::SLAVE_POINTER | DeviceType::SLAVE_KEYBOARD | DeviceType::FLOATING_SLAVE) {
                continue;
            }
            let name = String::from_utf8_lossy(&info.name).trim_end_matches('\0').to_string();
            let node = self
                .conn
                .xinput_xi_get_property(info.deviceid, false, node_atom, AtomEnum::STRING.into(), 0, 256)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| match r.items {
                    xinput::XIGetPropertyItems::Data8(d) => Some(String::from_utf8_lossy(&d).trim_end_matches('\0').to_string()),
                    _ => None,
                });
            let ours = match node {
                Some(n) if !n.is_empty() => nodes.iter().any(|p| p.to_string_lossy() == n),
                _ => names.contains(&name),
            };
            if ours && !self.ids.contains(&info.deviceid) {
                self.set(info.deviceid, false)?;
                self.ids.push(info.deviceid);
            }
        }
        let _ = self.conn.flush();
        Ok(self.ids.len())
    }

    fn restore(&mut self) {
        for id in std::mem::take(&mut self.ids) {
            let _ = self.set(id, true);
        }
        let _ = self.conn.flush();
    }
}

impl Grab {
    pub fn acquire(dev: &RingDev) -> Grab {
        let nodes: Vec<PathBuf> = dev.inputs.iter().map(|i| i.0.clone()).collect();
        let names: Vec<String> = dev.inputs.iter().map(|i| i.1.clone()).collect();
        let mut g = Grab { mode: Mode::Failed, detail: String::new(), files: Vec::new(), x: None, nodes, names, since: Instant::now(), checked: Instant::now() };
        match grab_nodes(dev) {
            Ok(files) => {
                g.files = files;
                g.mode = Mode::Evdev;
                g.detail = "The ring's own input is held back in the kernel.".into();
            }
            Err(evdev_err) => match XOff::connect() {
                Ok(mut x) => match x.disable(&g.nodes, &g.names) {
                    Ok(_) => {
                        g.mode = Mode::X11;
                        g.detail = "The ring's own input is switched off in the X server.".into();
                        g.x = Some(x);
                    }
                    Err(e) => g.detail = format!("Could not switch the ring off in the X server: {e}"),
                },
                Err(x_err) => {
                    g.detail = format!("No access to the ring's input devices ({evdev_err}), and {x_err}. Install the device permissions from Settings.")
                }
            },
        }
        g
    }

    /// The X server learns about the ring's devices a moment after the kernel does, so keep looking
    /// until all of them are off.
    pub fn ensure(&mut self) {
        if let Some(x) = &mut self.x {
            // Often at first, then now and then in case the X server brings a device back.
            let every = if self.since.elapsed() < Duration::from_secs(5) { Duration::from_millis(250) } else { Duration::from_secs(5) };
            if self.checked.elapsed() >= every {
                self.checked = Instant::now();
                let _ = x.disable(&self.nodes, &self.names);
            }
            // An X server that never lists the ring is not the one showing the desktop: under
            // Wayland the X server is only there for old programs and has no input devices.
            if x.ids.is_empty() && self.since.elapsed() > Duration::from_secs(3) {
                self.mode = Mode::Failed;
                self.detail = "The X server does not know the ring, which is usual under Wayland. Install the device permissions from Settings.".into();
            } else if !x.ids.is_empty() && self.mode == Mode::Failed {
                self.mode = Mode::X11;
                self.detail = "The ring's own input is switched off in the X server.".into();
            }
        }
    }

    /// How many of the ring's devices are held back so far.
    pub fn held(&self) -> usize {
        match (&self.x, self.mode) {
            (_, Mode::Failed) => 0,
            (Some(x), _) => x.ids.len(),
            _ => self.files.len(),
        }
    }

    /// True once the ring's own input really is held back.
    pub fn active(&self) -> bool {
        match (&self.x, self.mode) {
            (_, Mode::Failed) => false,
            (Some(x), _) => !x.ids.is_empty(),
            _ => true,
        }
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        if let Some(x) = &mut self.x {
            x.restore();
        }
        // Closing the files lets go of the kernel grab.
        self.files.clear();
    }
}
