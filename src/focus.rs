//! Watches which program has focus, so profiles can follow it. X11 only: Wayland does not let
//! one program ask about another's windows.

use crate::engine::Shared;
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask};
use x11rb::protocol::Event;

pub fn available() -> bool {
    std::env::var_os("DISPLAY").is_some() && std::env::var("XDG_SESSION_TYPE").map(|t| t != "wayland").unwrap_or(true)
}

fn class_of(conn: &impl Connection, window: u32) -> Option<String> {
    let r = conn.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
    // WM_CLASS is "instance\0class\0"; both are worth matching against.
    let parts: Vec<String> = r.value.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).to_lowercase()).collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// Runs until the X server goes away. Returns at once when there is none.
pub fn watch(shared: Arc<Shared>) {
    if !available() {
        return;
    }
    let Ok((conn, screen)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen].root;
    let Some(active) = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok().and_then(|c| c.reply().ok()).map(|r| r.atom) else { return };
    let _ = conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
    let _ = conn.flush();
    let read = |conn: &x11rb::rust_connection::RustConnection| {
        let window = conn
            .get_property(false, root, active, AtomEnum::WINDOW, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut v| v.next()))
            .unwrap_or(0);
        let class = if window == 0 { String::new() } else { class_of(conn, window).unwrap_or_default() };
        let changed = {
            let mut f = shared.focused.lock().unwrap();
            if *f == class {
                false
            } else {
                *f = class;
                true
            }
        };
        if changed {
            shared.update(|_| {});
        }
    };
    read(&conn);
    while let Ok(event) = conn.wait_for_event() {
        if let Event::PropertyNotify(p) = event {
            if p.atom == active {
                read(&conn);
            }
        }
    }
}
