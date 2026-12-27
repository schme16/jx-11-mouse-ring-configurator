//! The five pages of the settings window.

use super::widgets::{self, card, mix, note, section};
use super::theme::{self, pal};
use super::{App, BtCmd, Confirm, Page};
use crate::bluez::{self, RingInfo};
use crate::config::{self, Action};
use crate::ipc::Cmd;
use crate::{focus, gesture, hid, setup};
use eframe::egui;

fn result_line(ui: &mut egui::Ui, r: &Option<Result<String, String>>) {
    match r {
        Some(Ok(m)) => {
            ui.colored_label(pal().ok, m);
        }
        Some(Err(e)) => {
            ui.colored_label(pal().danger, e);
        }
        None => {}
    }
}

impl App {
    /// Saves at once and tells the service to read the file and then use the given profile,
    /// in that order.
    fn save_and_switch(&mut self, profile: &str) {
        let mut clean = self.config.clone();
        clean.repair();
        self.save_error = config::save(&clean).err();
        self.saved = self.config.clone();
        self.status.base_profile = profile.to_string();
        crate::ipc::tell_all(&[Cmd::Reload, Cmd::Profile { name: profile.to_string() }]);
    }

    // ---------------------------------------------------------------- Ring

    fn ring_card(&mut self, ui: &mut egui::Ui, r: &RingInfo, busy: &Option<String>) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&r.name).font(theme::font(800, 19.0)));
                if r.connected {
                    widgets::chip(ui, "Connected", pal().ok);
                } else {
                    widgets::chip(ui, "Asleep or out of range", pal().muted);
                }
            });
            egui::Grid::new(("ring-grid", &r.address)).num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                ui.weak("Battery");
                match r.battery {
                    Some(b) => {
                        ui.horizontal(|ui| {
                            let color = if b <= self.config.settings.low_battery.max(10) { pal().danger } else { pal().ok };
                            ui.add(egui::ProgressBar::new(b as f32 / 100.0).desired_width(120.0).desired_height(10.0).corner_radius(5).fill(color));
                            ui.label(theme::weight(format!("{b}%"), 700));
                        });
                    }
                    None => {
                        ui.weak(if r.connected { "The ring has not said yet" } else { "Known once it connects" });
                    }
                }
                ui.end_row();
                ui.weak("Address");
                ui.monospace(&r.address);
                ui.end_row();
            });
            if !r.trusted {
                ui.colored_label(pal().warn, "This ring is not marked as trusted, so it cannot reconnect by itself. Pair it again from below to fix that.");
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let idle = busy.is_none();
                let why_busy = busy.clone().unwrap_or_default();
                if ui
                    .add_enabled(idle && !r.connected, egui::Button::new("Connect"))
                    .on_disabled_hover_text(if r.connected { "Already connected.".to_string() } else { format!("{why_busy}.") })
                    .on_hover_text("The ring must be awake: press any button on it first.")
                    .clicked()
                {
                    self.bt.send(BtCmd::Connect(r.path.clone()));
                }
                if ui
                    .add_enabled(idle && r.connected, egui::Button::new("Disconnect"))
                    .on_disabled_hover_text(if r.connected { format!("{why_busy}.") } else { "Not connected.".to_string() })
                    .clicked()
                {
                    self.bt.send(BtCmd::Disconnect(r.path.clone()));
                }
                if ui.add_enabled(idle, egui::Button::new("Forget")).on_disabled_hover_text(format!("{why_busy}.")).on_hover_text("Remove the pairing. You will be asked to confirm.").clicked() {
                    self.confirm = Some(Confirm::Forget(r.path.clone(), r.name.clone()));
                }
            });
            if !r.connected {
                note(ui, "The ring sleeps after about ten minutes without use. Press any button on it and it reconnects by itself in a second or two.");
            }
        });
    }

    pub fn page_ring(&mut self, ui: &mut egui::Ui) {
        ui.heading("Ring");
        let bt = self.bt.state.lock().unwrap().clone();
        if let Some(e) = &bt.error {
            ui.colored_label(pal().danger, e);
        }
        let powered = bt.adapter.as_ref().map(|a| a.powered).unwrap_or(false);
        if bt.adapter.is_some() && !powered {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(pal().warn, "Bluetooth is switched off.");
                    if ui.button("Switch it on").clicked() {
                        self.bt.send(BtCmd::Power(true));
                    }
                });
            });
        }
        let known: Vec<RingInfo> = bt.rings.iter().filter(|r| r.paired).cloned().collect();
        let found: Vec<RingInfo> = bt.rings.iter().filter(|r| !r.paired).cloned().collect();
        for r in &known {
            self.ring_card(ui, r, &bt.busy);
        }
        if let Some(b) = &bt.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{b}…"));
            });
        } else {
            result_line(ui, &bt.result);
        }

        section(ui, "Your mappings");
        card(ui, |ui| {
            if !self.service_up {
                ui.horizontal(|ui| {
                    ui.colored_label(pal().danger, "The background service is not running, so the ring behaves as it does without this app.");
                    if ui.button("Start it").clicked() {
                        crate::start_service();
                    }
                });
            } else if self.status.paused {
                ui.horizontal(|ui| {
                    ui.colored_label(pal().warn, "Paused. The ring behaves as it does without this app.");
                    if ui.button("Resume").clicked() {
                        self.tell(Cmd::Pause { on: false });
                    }
                });
            } else if !self.status.attached {
                ui.label("Waiting for the ring. Your mappings apply the moment it connects.");
            } else {
                match self.status.takeover.as_str() {
                    "evdev" | "x11" => {
                        ui.horizontal(|ui| {
                            ui.colored_label(pal().ok, format!("In force, with the profile {}.", self.status.profile));
                            if ui.link("See what each control does").clicked() {
                                self.page = Page::Buttons;
                            }
                        });
                    }
                    "failed" => {
                        ui.colored_label(pal().danger, "Not applied: the ring could not be taken over.");
                    }
                    _ => {
                        ui.colored_label(pal().warn, "Not applied.");
                    }
                }
                note(ui, self.status.takeover_detail.clone());
            }
        });

        section(ui, if known.is_empty() { "Pair your ring" } else { "Add another ring" });
        card(ui, |ui| {
            if known.is_empty() {
                ui.label("No ring is paired with this computer yet.");
            }
            ui.label("Hold the ring's button until its blue light flashes, then search.");
            ui.horizontal(|ui| {
                let reason = if !powered {
                    "Bluetooth is switched off."
                } else if bt.busy.is_some() {
                    "Busy with the last thing you asked for."
                } else {
                    ""
                };
                if bt.scanning {
                    ui.spinner();
                    ui.label("Searching…");
                    if ui.button("Stop").clicked() {
                        self.bt.send(BtCmd::Scan(false));
                    }
                } else if ui.add_enabled(reason.is_empty(), egui::Button::new("Search for rings")).on_disabled_hover_text(reason).clicked() {
                    self.bt.send(BtCmd::Scan(true));
                }
            });
            for r in &found {
                ui.horizontal(|ui| {
                    ui.label(theme::weight(&r.name, 700));
                    ui.monospace(&r.address);
                    if ui.add_enabled(bt.busy.is_none(), egui::Button::new("Pair")).on_disabled_hover_text("Busy with the last thing you asked for.").clicked() {
                        self.bt.send(BtCmd::Pair(r.path.clone()));
                    }
                });
            }
            if bt.scanning && found.is_empty() {
                note(ui, format!("Nothing whose name starts with {} yet. A ring already paired with a phone will not show: switch that phone's Bluetooth off first.", self.config.settings.device));
            }
        });

        if let Some(ring) = known.iter().find(|r| r.connected) {
            section(ui, "About this ring");
            card(ui, |ui| match &bt.gatt {
                None => {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(bt.busy.is_none(), egui::Button::new("Read its details")).on_disabled_hover_text("Busy with the last thing you asked for.").clicked() {
                            self.bt.send(BtCmd::Gatt(ring.path.clone()));
                        }
                        ui.weak("Maker, model and firmware, as the ring reports them.");
                    });
                }
                Some(items) => {
                    let value = |short: &str| items.iter().find(|i| bluez::short_uuid(&i.characteristic) == short).and_then(|i| i.value.as_ref().map(|v| bluez::show_value(&i.characteristic, v)));
                    egui::Grid::new("about-grid").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                        for (short, name) in [("2a29", "Maker"), ("2a24", "Model"), ("2a26", "Firmware"), ("2a27", "Hardware"), ("2a50", "Identifies as")] {
                            if let Some(v) = value(short) {
                                ui.weak(name);
                                ui.label(v);
                                ui.end_row();
                            }
                        }
                    });
                    if value("2a29").is_some_and(|m| m.to_lowercase().contains("jieli")) {
                        note(ui, "Built on a JieLi Bluetooth chip. It borrows an Apple keyboard's id, which is why some systems list it as a keyboard.");
                    }
                }
            });
        }
    }

    // ---------------------------------------------------------------- Buttons

    fn profile_bar(&mut self, ui: &mut egui::Ui, pname: &str, names: &[String]) {
        ui.horizontal(|ui| {
            ui.label("Profile");
            if let Some(buf) = &mut self.renaming_profile {
                let r = ui.add(egui::TextEdit::singleline(buf).desired_width(200.0));
                r.request_focus();
                let new = buf.trim().to_string();
                let taken = new != pname && names.iter().any(|n| *n == new);
                let ok = !new.is_empty() && !taken;
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let save = ui.add_enabled(ok, egui::Button::new("Save name")).on_disabled_hover_text(if taken { "Another profile already has that name." } else { "Type a name." }).clicked();
                let cancel = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                if (save || enter) && ok {
                    for p in &mut self.config.profiles {
                        for a in p.map.values_mut() {
                            if let Action::Profile { name } = a {
                                if name == pname {
                                    *name = new.clone();
                                }
                            }
                        }
                        if p.name == pname {
                            p.name = new.clone();
                        }
                    }
                    self.renaming_profile = None;
                    self.save_and_switch(&new);
                } else if cancel {
                    self.renaming_profile = None;
                }
                return;
            }
            egui::ComboBox::from_id_salt("profile").width(210.0).selected_text(pname).show_ui(ui, |ui| {
                for n in names {
                    if ui.selectable_label(n == pname, n).clicked() && n != pname {
                        self.status.base_profile = n.clone();
                        self.tell(Cmd::Profile { name: n.clone() });
                        self.editing = None;
                    }
                }
            });
            let mut made: Option<config::Profile> = None;
            ui.menu_button("New", |ui| {
                if ui.button("A copy of this profile").clicked() {
                    made = self.config.profile(pname).cloned();
                    ui.close();
                }
                if ui.button("Desktop: strokes scroll").clicked() {
                    made = Some(config::default_profile());
                    ui.close();
                }
                if ui.button("Slides and reading: strokes turn pages").clicked() {
                    made = Some(config::reading_profile());
                    ui.close();
                }
            });
            if let Some(mut p) = made {
                p.apps.clear();
                let base = p.name.clone();
                let mut n = 2;
                while names.contains(&p.name) {
                    p.name = format!("{base} {n}");
                    n += 1;
                }
                let name = p.name.clone();
                self.config.profiles.push(p);
                self.editing = None;
                self.save_and_switch(&name);
            }
            if ui.button("Rename").clicked() {
                self.renaming_profile = Some(pname.to_string());
            }
            if ui.add_enabled(names.len() > 1, egui::Button::new("Delete")).on_disabled_hover_text("The only profile cannot be deleted.").on_hover_text("You will be asked to confirm.").clicked() {
                self.confirm = Some(Confirm::DeleteProfile(pname.to_string()));
            }
        });
    }

    fn apps_row(&mut self, ui: &mut egui::Ui, pname: &str) {
        let reason = if !focus::available() {
            Some("Profiles can follow the focused program on X11 only: Wayland does not tell one program which other has focus.")
        } else if !self.config.settings.auto_switch {
            Some("Following the focused program is switched off in Settings.")
        } else {
            None
        };
        let apps: Vec<String> = self.config.profile(pname).map(|p| p.apps.clone()).unwrap_or_default();
        let mut remove: Option<String> = None;
        let mut add: Option<String> = None;
        ui.add_enabled_ui(reason.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Used while these programs have focus:");
                if apps.is_empty() {
                    ui.weak("none");
                }
                for a in &apps {
                    if ui.button(format!("{a}  ×")).on_hover_text("Remove").clicked() {
                        remove = Some(a.clone());
                    }
                }
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_app).hint_text("program name").desired_width(150.0));
                let typed = self.new_app.trim().to_string();
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!typed.is_empty(), egui::Button::new("Add")).on_disabled_hover_text("Type part of the program's name first.").clicked() || enter) && !typed.is_empty() {
                    add = Some(typed);
                }
                // The class is the last word of what the service reports.
                if let Some(last) = self.last_other_app.split(' ').next_back().filter(|l| !l.is_empty() && !apps.iter().any(|a| a.eq_ignore_ascii_case(l))) {
                    if ui.button(format!("Add {last}")).on_hover_text("The program that had focus before this window.").clicked() {
                        add = Some(last.to_string());
                    }
                }
            });
        });
        if let Some(r) = reason {
            ui.small(r);
        }
        if let Some(p) = self.config.profiles.iter_mut().find(|p| p.name == pname) {
            if let Some(a) = remove {
                p.apps.retain(|x| *x != a);
            }
            if let Some(a) = add {
                if !p.apps.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                    p.apps.push(a);
                }
                self.new_app.clear();
            }
        }
    }

    fn control_row(&mut self, ui: &mut egui::Ui, pname: &str, id: &str, names: &[String]) {
        let lit = self.flash.get(id).map(|t| t.elapsed().as_secs_f32()).filter(|e| *e < 0.7);
        let open = self.editing.as_deref() == Some(id);
        let action = self.config.profile(pname).and_then(|p| p.map.get(id).cloned());
        let p = pal();
        let mut fill = p.panel;
        let mut stroke = egui::Stroke::new(1.0, if open { p.focus } else { p.line_soft });
        if let Some(e) = lit {
            // Lights up in the chosen colour when the control is used, then settles.
            let glow = 1.0 - e / 0.7;
            fill = mix(fill, p.chosen_bg, glow * 0.35);
            stroke.color = mix(stroke.color, p.chosen_edge, glow);
        }
        egui::Frame::new().fill(fill).stroke(stroke).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(200.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(200.0);
                    ui.add(egui::Label::new(theme::weight(self.config.label(id), 700)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(if open { widgets::primary("Done") } else { egui::Button::new("Change") }).clicked() {
                        self.editing = if open { None } else { Some(id.to_string()) };
                        self.ed = widgets::EditorState::default();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| match &action {
                        Some(a) => widgets::action_summary(ui, a, a.problem(&self.config.profiles).is_some()),
                        None => {
                            ui.add(egui::Label::new(egui::RichText::new("Not set: does nothing").weak()).truncate());
                        }
                    });
                });
            });
            if !open {
                return;
            }
            widgets::row_line(ui);
            let mut a = action.clone().unwrap_or(Action::Nothing);
            widgets::action_editor(ui, &mut a, names, &mut self.ed, config::can_hold(id));
            if Some(&a) != action.as_ref() {
                if let Some(p) = self.config.profiles.iter_mut().find(|p| p.name == pname) {
                    p.map.insert(id.to_string(), a);
                }
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label("Name");
                let mut label = self.config.labels.get(id).cloned().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut label).hint_text(self.config.plain_label(id)).desired_width(200.0)).on_hover_text("What you call this control. It applies in every profile.").changed() {
                    if label.trim().is_empty() {
                        self.config.labels.remove(id);
                    } else {
                        self.config.labels.insert(id.to_string(), label);
                    }
                }
                let default = config::default_profile().map.get(id).cloned();
                let same = action == default;
                if ui.add_enabled(!same, egui::Button::new("Back to default")).on_disabled_hover_text("Already what a new profile starts with.").clicked() {
                    if let Some(p) = self.config.profiles.iter_mut().find(|p| p.name == pname) {
                        match default {
                            Some(d) => p.map.insert(id.to_string(), d),
                            None => p.map.remove(id),
                        };
                    }
                }
            });
        });
    }

    pub fn page_buttons(&mut self, ui: &mut egui::Ui) {
        ui.heading("Buttons");
        let pname = self.profile_name();
        let names: Vec<String> = self.config.profiles.iter().map(|p| p.name.clone()).collect();
        card(ui, |ui| {
            self.profile_bar(ui, &pname, &names);
            self.apps_row(ui, &pname);
        });
        ui.add_space(4.0);
        if self.status.attached {
            note(ui, "Use a control on the ring and its row lights up.");
        } else {
            note(ui, "The ring is not connected. You can still set things up; press any button on it to wake it and try them.");
        }
        use gesture::Kind::*;
        // While the two volume keys count as one control, Volume Down has no row of its own.
        let folded = config::key_trigger(config::VOLUME_DOWN);
        let hidden = |id: &String| self.config.settings.merge_volume && *id == folded;
        let mut main: Vec<String> = [Up, Down, Left, Right].iter().map(|k| k.id()).collect();
        for s in &self.status.seen {
            if !main.contains(s) && !hidden(s) {
                main.push(s.clone());
            }
        }
        let unseen: Vec<String> = self.config.profile(&pname).map(|p| p.map.keys().filter(|k| !main.contains(k) && !hidden(k)).cloned().collect()).unwrap_or_default();
        for id in &main {
            self.control_row(ui, &pname, id, &names);
        }
        if !unseen.is_empty() {
            ui.add_space(6.0);
            let listed: Vec<String> = unseen.iter().map(|id| self.config.plain_label(id).trim_end_matches(" key").to_string()).collect();
            let title = format!("{} more this ring has not sent yet: {}", unseen.len(), listed.join(", "));
            egui::CollapsingHeader::new(egui::RichText::new(title).weak()).id_salt("unseen").show(ui, |ui| {
                note(ui, "The ring's report layout allows these keys, so they are mapped in case it sends them. Each moves up into the list the first time it is used.");
                for id in &unseen {
                    self.control_row(ui, &pname, id, &names);
                }
            });
        }
    }

    // ---------------------------------------------------------------- Settings

    pub fn page_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");

        section(ui, "Looks");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::weight("Mode", 600));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mode = &mut self.config.settings.theme;
                    let mut at = theme::MODES.iter().position(|m| m.0 == mode.as_str()).unwrap_or(0);
                    let labels: Vec<&str> = theme::MODES.iter().map(|m| m.1).collect();
                    if widgets::segmented(ui, "mode", &mut at, &labels) {
                        *mode = theme::MODES[at].0.to_string();
                    }
                });
            });
            note(ui, "System follows the desktop's light or dark setting where the desktop tells programs about it, and is dark where it does not.");
        });

        section(ui, "Starting up");
        card(ui, |ui| {
            if widgets::switch(ui, &mut self.autostart, "Start with the computer").on_hover_text("Runs the background service when you log in, so the ring is mapped without opening this window.").changed() {
                self.setup_msg = setup::set_autostart(self.autostart).err().map(Err);
                self.autostart = setup::autostart_on();
            }
            widgets::row_line(ui);
            if widgets::switch(ui, &mut self.in_menu, "Show in the applications menu").changed() {
                self.setup_msg = setup::set_menu(self.in_menu).err().map(Err);
                self.in_menu = setup::menu_on();
            }
            let before = self.config.settings.tray_icon;
            widgets::row_line(ui);
            widgets::switch(ui, &mut self.config.settings.tray_icon, "Show a tray icon").on_hover_text("The ring's state, profiles and Pause, from the panel.");
            if before != self.config.settings.tray_icon && self.service_up {
                // The tray is set up when the service starts.
                let _ = config::save(&self.config);
                self.saved = self.config.clone();
                crate::restart_service();
            }
            note(ui, format!("Both entries start {}", setup::launcher().display()));
        });

        section(ui, "The ring");
        card(ui, |ui| {
            let s = &mut self.config.settings;
            widgets::switch(ui, &mut s.take_over, "Take over the ring");
            note(
                ui,
                if self.rules_ok {
                    "On: only your mappings apply. Off: only the ring's own volume and media keys work. Its strokes and taps do nothing, because the permissions rule tells the desktop the ring is not a touchscreen."
                } else {
                    "On: only your mappings apply. Off: the ring behaves as it does without this app, tapping and stroking the screen like a finger."
                },
            );
            widgets::row_line(ui);
            ui.add_enabled_ui(focus::available(), |ui| widgets::switch(ui, &mut s.auto_switch, "Change profile with the focused program"));
            if focus::available() {
                note(ui, "Each profile lists its programs on the Buttons page.");
            } else {
                widgets::reason(ui, "Needs an X11 session: Wayland does not tell one program which other has focus.");
            }
            widgets::row_line(ui);
            widgets::switch(ui, &mut s.merge_volume, "Treat Volume Up and Volume Down as one key");
            note(ui, "The ring's camera key sends them in turn, so that a phone's volume does not drift. On: it is one control, the Camera key. Off: two controls that take turns.");
            widgets::row_line(ui);
            ui.horizontal(|ui| {
                ui.label(theme::weight("Warn when the battery falls to", 600));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut v = s.low_battery as f32;
                    widgets::slider(ui, &mut v, 0.0..=50.0, 1.0, "Warn when the battery falls to", |n| if n == 0.0 { "never".into() } else { format!("{n:.0}%") });
                    s.low_battery = v as u8;
                });
            });
            widgets::row_line(ui);
            ui.horizontal(|ui| {
                ui.label(theme::weight("A new stroke counts once it has travelled", 600));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut pct = (s.swipe_threshold * 100.0).round();
                    widgets::slider(ui, &mut pct, 2.0..=30.0, 1.0, "A new stroke counts once it has travelled", |n| format!("{n:.0}%"));
                    s.swipe_threshold = pct / 100.0;
                });
            });
            note(ui, "Of the ring's imaginary touch area. Only for a stroke the app has not seen before: one it knows is acted on the moment it begins.");
            widgets::row_line(ui);
            ui.horizontal(|ui| {
                ui.label(theme::weight("Ring names start with", 600));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut s.device).desired_width(90.0));
                });
            });
            note(ui, "Rings sold as JX-11, JX-11PRO and their siblings all start with JX-.");
        });

        section(ui, "Device permissions");
        card(ui, |ui| {
            let uinput = setup::uinput_ok();
            let kernel = self.status.takeover == "evdev";
            let x11 = self.status.takeover == "x11";
            ui.horizontal(|ui| {
                ui.colored_label(if uinput { pal().ok } else { pal().danger }, if uinput { "Pressing keys: allowed" } else { "Pressing keys: not allowed" });
            });
            if kernel {
                ui.colored_label(pal().ok, "Holding back the ring's own input: in the kernel, which works everywhere");
            } else if x11 {
                ui.label("Holding back the ring's own input: in the X server");
                note(ui, "That works on X11 only, and the desktop still sees a touchscreen appear each time the ring connects, which hides the mouse cursor for a moment. Installing the permissions fixes both.");
            } else if self.status.attached && self.status.takeover == "failed" {
                ui.colored_label(pal().danger, "Holding back the ring's own input: not possible without the permissions");
            }
            ui.horizontal(|ui| {
                let running = self.rules_job.is_some();
                let label = if self.rules_ok { "Install again" } else { "Install permissions" };
                if ui
                    .add_enabled(!running, egui::Button::new(label))
                    .on_disabled_hover_text("Waiting for the password dialog.")
                    .on_hover_text("Asks for your password, then adds one rule file. It lets you, while logged in at this computer, read the ring and press keys for it, and tells the desktop the ring is not a touchscreen.")
                    .clicked()
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(setup::install_rules());
                        ctx.request_repaint();
                    });
                    self.rules_job = Some(rx);
                }
                if running {
                    ui.spinner();
                    ui.label("Waiting for the password dialog…");
                } else if self.rules_ok {
                    ui.weak("The rule is installed.");
                }
            });
            egui::CollapsingHeader::new("What it installs").id_salt("rules").show(ui, |ui| {
                ui.monospace(setup::RULES_PATH);
                ui.add(egui::Label::new(egui::RichText::new(setup::RULES).monospace().size(11.5)).wrap());
            });
        });
        result_line(ui, &self.setup_msg);

        section(ui, "Background service");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                if self.service_up {
                    ui.colored_label(pal().ok, "Running");
                    if ui.button("Stop").on_hover_text("The ring goes back to its built-in behaviour until the service starts again.").clicked() {
                        self.tell(Cmd::Quit);
                    }
                    if ui.button("Restart").clicked() {
                        crate::restart_service();
                    }
                } else {
                    ui.colored_label(pal().danger, "Not running");
                    if ui.button("Start").clicked() {
                        crate::start_service();
                    }
                }
            });
            note(ui, "It reads the ring and presses keys for it. Closing this window leaves it running.");
        });

        section(ui, "Files");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.monospace(config::path().display().to_string());
                if ui.button("Open folder").clicked() {
                    let _ = std::process::Command::new("xdg-open").arg(config::dir()).spawn();
                }
            });
            note(ui, "Plain text, safe to edit by hand or copy to another computer. Changes made here are saved as you go.");
            if ui.button("Reset everything").on_hover_text("Back to the defaults. You will be asked to confirm.").clicked() {
                self.confirm = Some(Confirm::ResetAll);
            }
        });
    }

    // ---------------------------------------------------------------- Diagnostics

    fn diagnostic_text(&self) -> String {
        let mut t = format!("JX11 Control {}\n\n", env!("CARGO_PKG_VERSION"));
        let mut status = self.status.clone();
        let descriptor = std::mem::take(&mut status.descriptor);
        t += &format!("Service running: {}\n{}\n\n", self.service_up, serde_json::to_string_pretty(&status).unwrap_or_default());
        if !descriptor.is_empty() {
            t += "Report layout\n";
            for l in hid::describe(&hid::parse(&unhex(&descriptor))) {
                t += &format!("{l}\n");
            }
            t += &format!("Raw: {descriptor}\n\n");
        }
        if let Some(items) = &self.bt.state.lock().unwrap().gatt {
            t += "Bluetooth services\n";
            for i in items {
                t += &format!(
                    "{} / {}  [{}]  {}\n",
                    bluez::short_uuid(&i.service),
                    bluez::short_uuid(&i.characteristic),
                    i.flags.join(", "),
                    i.value.as_ref().map(|v| bluez::show_value(&i.characteristic, v)).unwrap_or_default()
                );
            }
            t += "\n";
        }
        t += "Recent activity\n";
        for l in self.log.iter().rev().take(150).rev() {
            t += &format!("{:8.2}  {}\n", l.at, l.text);
        }
        t
    }

    pub fn page_diagnostics(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Diagnostics");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Copy everything").on_hover_text("The state, report layout, services and recent activity as text, for a bug report.").clicked() {
                    ui.ctx().copy_text(self.diagnostic_text());
                }
            });
        });

        section(ui, "Live");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(190.0, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    widgets::switch(ui, &mut self.show_raw, "Show raw reports").on_hover_text("The bytes the ring sends, before they are made sense of.");
                });
                if ui.add_enabled(!self.log.is_empty(), egui::Button::new("Clear")).on_disabled_hover_text("Nothing to clear.").clicked() {
                    self.log.clear();
                }
            });
            let lines: Vec<&super::LogLine> = self.log.iter().filter(|l| self.show_raw || !l.raw).collect();
            if lines.is_empty() {
                if !self.service_up {
                    note(ui, "The background service is not running, so there is nothing to show.");
                } else if !self.status.attached {
                    note(ui, "The ring is not connected. Press any button on it to wake it.");
                } else {
                    note(ui, "Nothing yet. Use any control on the ring.");
                }
            }
            egui::ScrollArea::vertical().id_salt("live").max_height(230.0).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
                for l in lines {
                    let text = egui::RichText::new(format!("{:8.2}  {}", l.at, l.text)).monospace();
                    ui.label(if l.raw { text.weak() } else { text });
                }
            });
        });

        section(ui, "Report layout");
        card(ui, |ui| {
            if self.status.descriptor.is_empty() {
                note(ui, "Shown once the ring has connected while the service is running.");
            } else {
                for l in hid::describe(&hid::parse(&unhex(&self.status.descriptor))) {
                    ui.add(egui::Label::new(egui::RichText::new(l).monospace().size(12.0)).wrap());
                }
            }
        });

        section(ui, "Bluetooth services");
        card(ui, |ui| {
            let bt = self.bt.state.lock().unwrap().clone();
            let ring = bt.rings.iter().find(|r| r.connected && r.paired).cloned();
            ui.horizontal(|ui| {
                let reason = if ring.is_none() {
                    "The ring is not connected."
                } else if bt.busy.is_some() {
                    "Busy with the last thing you asked for."
                } else {
                    ""
                };
                if ui.add_enabled(reason.is_empty(), egui::Button::new("Read from the ring")).on_disabled_hover_text(reason).clicked() {
                    if let Some(r) = &ring {
                        self.bt.send(BtCmd::Gatt(r.path.clone()));
                    }
                }
                ui.weak("Only reads. Nothing is written to the ring.");
            });
            if let Some(items) = &bt.gatt {
                egui::Grid::new("gatt").num_columns(4).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                    for h in ["Service", "Characteristic", "Access", "Value"] {
                        ui.small(h);
                    }
                    ui.end_row();
                    for i in items {
                        let name = |u: &str| {
                            let n = bluez::uuid_name(u);
                            if n.is_empty() { bluez::short_uuid(u) } else { format!("{n} ({})", bluez::short_uuid(u)) }
                        };
                        ui.label(name(&i.service));
                        ui.label(name(&i.characteristic));
                        ui.weak(i.flags.join(", "));
                        ui.label(i.value.as_ref().map(|v| bluez::show_value(&i.characteristic, v)).unwrap_or_default());
                        ui.end_row();
                    }
                });
                note(ui, "The two vendor channels are JieLi's own. The ring has no known settings behind them, so this app leaves them alone.");
            }
        });
    }

    // ---------------------------------------------------------------- Help

    pub fn page_help(&mut self, ui: &mut egui::Ui) {
        ui.heading("Help");
        let topics: [(&str, &[&str]); 6] = [
            (
                "How the ring works",
                &[
                    "The ring is made for phones. It has no pointer of its own: each turn of its wheel or press of a button plays back a canned finger stroke or tap on an imaginary touchscreen, which is what flicks to the next video. A few controls send media keys instead.",
                    "On a computer those strokes land wherever they happen to fall on the screen, which is rarely useful. This app reads what the ring sends, works out which control you used, and does what you chose instead.",
                ],
            ),
            (
                "Setting what a control does",
                &[
                    "Open Buttons, use the control on the ring to see which row lights up, then choose Change. A control can press keys, click, scroll, run a command, switch profile, or do nothing.",
                    "Profiles are whole sets of mappings. Switch between them from Buttons, the tray icon, a ring control, or automatically with the program that has focus.",
                ],
            ),
            (
                "The ring's own modes",
                &[
                    "The maker's manual describes two modes, switched by holding the left and right keys together for three seconds until the blue light stays on for five. One is for short videos and reading, the other for the camera and slow scrolling.",
                    "A one-second press of the main key swaps the wheel between up-and-down and left-and-right strokes. Batches differ, so use Diagnostics to see what yours really sends in each mode.",
                    "A mode changes which strokes and keys the ring sends, so one physical control can show up as different rows on Buttons.",
                    "The camera key sends Volume Down and Volume Up in turn, so that a phone's volume does not drift while it works as a shutter. This app treats the two as one control unless you turn that off in Settings.",
                ],
            ),
            (
                "Lights",
                &["Flashing blue: ready to pair. Blue for five seconds: mode switched. Blue for three seconds: wheel direction swapped. Red: charging. Blue or off on the charger: full."],
            ),
            (
                "Battery and sleep",
                &[
                    "The battery is small, about 40 mAh, and charges in an hour or so through USB-C. Expect around twelve hours of use.",
                    "The ring sleeps after about ten minutes without use and drops its connection. Press any button: it wakes, reconnects by itself, and your mappings apply again within a second or two. The first press only wakes it.",
                ],
            ),
            (
                "When something is wrong",
                &[
                    "Nothing happens when you use the ring: check the line at the top of the window. If the ring is asleep, press a button. If the service is not running, start it. If it is paused, resume.",
                    "The ring both scrolls and jumps the pointer about: it has not been taken over. Settings, under Device permissions, says why and offers the fix.",
                    "It will not pair: hold its button until the blue light flashes, switch Bluetooth off on any phone it was paired with, then search from the Ring page.",
                    "To see exactly what the ring sends, open Diagnostics. Copy everything puts the lot on the clipboard for a bug report.",
                ],
            ),
        ];
        for (title, paragraphs) in topics {
            section(ui, title);
            card(ui, |ui| {
                for p in paragraphs {
                    ui.label(*p);
                }
            });
        }
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}
