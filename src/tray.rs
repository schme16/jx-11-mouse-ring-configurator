//! The tray icon: the ring's state at a glance, and the few things worth doing without opening
//! the window.

use crate::config::Config;
use crate::engine::Shared;
use crate::icon::{self, Tone};
use crate::ipc::Status;
use ksni::blocking::TrayMethods;
use std::sync::Arc;

struct Tray {
    shared: Arc<Shared>,
    status: Status,
    profiles: Vec<String>,
}

/// One line saying how the ring is, shared by the tray and the window.
pub fn headline(s: &Status) -> String {
    let name = if s.ring_name.is_empty() { s.ring.as_ref().map(|r| r.name.clone()).unwrap_or_else(|| "Ring".into()) } else { s.ring_name.clone() };
    if !s.attached {
        return match &s.ring {
            Some(_) => format!("{name} is asleep or out of range"),
            None => "No ring paired yet".into(),
        };
    }
    let battery = s.ring.as_ref().and_then(|r| r.battery).map(|b| format!(", battery {b}%")).unwrap_or_default();
    format!("{name} connected{battery}")
}

pub fn tone(s: &Status) -> Tone {
    if !s.attached {
        Tone::Away
    } else if s.paused {
        Tone::Paused
    } else if s.problem.is_some() || s.takeover == "failed" {
        Tone::Trouble
    } else {
        Tone::Live
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "jx11-control".into()
    }
    fn title(&self) -> String {
        "JX11 Control".into()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let tone = tone(&self.status);
        [22, 32, 48, 64].iter().map(|&s| ksni::Icon { width: s, height: s, data: icon::argb(s as u32, tone) }).collect()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "JX11 Control".into(), description: format!("{}\nProfile: {}", headline(&self.status), self.status.profile), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        crate::open_window();
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem { label: headline(&self.status), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
            StandardItem { label: "Open JX11 Control".into(), activate: Box::new(|_| crate::open_window()), ..Default::default() }.into(),
        ];
        if self.profiles.len() > 1 {
            let selected = self.profiles.iter().position(|p| *p == self.status.base_profile).unwrap_or(0);
            items.push(
                SubMenu {
                    label: format!("Profile: {}", self.status.profile),
                    submenu: vec![RadioGroup {
                        selected,
                        select: Box::new(|t: &mut Self, i| {
                            if let Some(name) = t.profiles.get(i).cloned() {
                                t.shared.set_profile(&name);
                            }
                        }),
                        options: self.profiles.iter().map(|p| RadioItem { label: p.clone(), ..Default::default() }).collect(),
                    }
                    .into()],
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(
            CheckmarkItem {
                label: "Pause (ring behaves as without this app)".into(),
                checked: self.status.paused,
                activate: Box::new(|t: &mut Self| {
                    let on = !t.status.paused;
                    t.shared.set_paused(on);
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_| crate::engine::QUIT.store(true, std::sync::atomic::Ordering::Relaxed)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

/// Shows the tray icon and keeps it in step with the service. Without a tray to show it in,
/// the service carries on without one.
pub fn start(shared: &Arc<Shared>) {
    let tray = Tray {
        shared: shared.clone(),
        status: shared.status(),
        profiles: shared.config.lock().unwrap().profiles.iter().map(|p| p.name.clone()).collect(),
    };
    let Ok(handle) = tray.spawn() else { return };
    // The hook runs on whichever thread changed the status, sometimes from inside a menu
    // callback, so hand the update to a thread of its own rather than re-enter the tray.
    let (tx, rx) = std::sync::mpsc::channel::<(Status, Vec<String>)>();
    std::thread::spawn(move || {
        for (status, profiles) in rx {
            let _ = handle.update(|t: &mut Tray| {
                t.status = status;
                t.profiles = profiles;
            });
        }
    });
    *shared.hook.lock().unwrap() = Some(Box::new(move |s: &Status, c: &Config| {
        let _ = tx.send((s.clone(), c.profiles.iter().map(|p| p.name.clone()).collect()));
    }));
}
