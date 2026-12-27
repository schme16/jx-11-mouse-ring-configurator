//! Pieces the pages share: cards, section titles and the action editor.

use super::BAD;
use crate::config::{Action, Dir, MouseButton};
use crate::keys;
use eframe::egui;

#[derive(Default)]
pub struct EditorState {
    /// Waiting for a key combination to be pressed on the keyboard.
    pub recording: bool,
    pub key_search: String,
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(egui::RichText::new(title).size(17.0).strong());
}

/// A line of explanation under a control.
pub fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text.into()).weak());
}

fn append_key(keys: &mut String, name: &str) {
    if !keys.trim().is_empty() && !keys.ends_with(' ') {
        keys.push('+');
    }
    keys.push_str(name);
}

fn key_menu(ui: &mut egui::Ui, keys: &mut String, st: &mut EditorState) {
    ui.set_min_width(250.0);
    ui.add(egui::TextEdit::singleline(&mut st.key_search).hint_text("Search, for example louder").desired_width(f32::INFINITY));
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        let hits = keys::search(&st.key_search);
        if hits.is_empty() {
            ui.weak("No key goes by that name.");
        }
        let grouped = st.key_search.trim().is_empty();
        let mut group = "";
        for d in hits {
            if grouped && d.group != group {
                group = d.group;
                ui.add_space(4.0);
                ui.small(group);
            }
            if ui.add(egui::Button::new(d.label).frame_when_inactive(false).min_size(egui::vec2(ui.available_width(), 0.0))).clicked() {
                append_key(keys, d.name);
                ui.close();
            }
        }
    });
}

/// Edits one action in place. can_hold says whether the control reports its release, which
/// decides how a single key combination behaves.
pub fn action_editor(ui: &mut egui::Ui, action: &mut Action, profiles: &[String], st: &mut EditorState, can_hold: bool) {
    ui.horizontal(|ui| {
        ui.label("Does");
        let kind = action.kind();
        egui::ComboBox::from_id_salt("action-kind").width(170.0).selected_text(Action::KINDS[kind]).show_ui(ui, |ui| {
            for (i, name) in Action::KINDS.iter().enumerate() {
                if ui.selectable_label(i == kind, *name).clicked() && i != kind {
                    *action = Action::of_kind(i);
                    st.recording = false;
                }
            }
        });
    });
    match action {
        Action::Nothing => note(ui, "The control is swallowed: nothing reaches any program."),
        Action::Keys { keys } => {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(keys).hint_text("for example ctrl+shift+tab").desired_width(250.0));
                ui.menu_button("Add a key", |ui| key_menu(ui, keys, st));
                let label = if st.recording { "Press the keys now" } else { "Record" };
                if ui
                    .add(egui::Button::new(label).selected(st.recording))
                    .on_hover_text("Press a combination on the keyboard to use it. Media keys cannot be recorded this way: pick them from Add a key.")
                    .clicked()
                {
                    st.recording = !st.recording;
                }
                if ui.add_enabled(!keys.is_empty(), egui::Button::new("Clear")).on_disabled_hover_text("Nothing to clear.").clicked() {
                    keys.clear();
                }
            });
            if st.recording {
                let hit = ui.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                        _ => None,
                    })
                });
                if let Some((key, m)) = hit {
                    if let Some(d) = keys::find(&key.name().to_lowercase()) {
                        let mut parts: Vec<&str> = Vec::new();
                        if m.ctrl {
                            parts.push("ctrl");
                        }
                        if m.shift {
                            parts.push("shift");
                        }
                        if m.alt {
                            parts.push("alt");
                        }
                        if m.mac_cmd {
                            parts.push("super");
                        }
                        parts.push(d.name);
                        *keys = parts.join("+");
                        st.recording = false;
                    }
                }
            }
            match keys::parse(keys) {
                Ok(chords) => {
                    let how = if chords.len() > 1 {
                        "one after another"
                    } else if can_hold {
                        "held for as long as the ring's button is held"
                    } else {
                        "once each time"
                    };
                    note(ui, format!("Presses {}, {how}.", keys::pretty(keys)));
                }
                Err(e) if keys.trim().is_empty() => note(ui, e),
                Err(e) => {
                    ui.colored_label(BAD, e);
                }
            }
            ui.small("Join keys with +. Put a space between combinations to press them one after another.");
        }
        Action::Mouse { button } => {
            ui.horizontal(|ui| {
                ui.label("Button");
                egui::ComboBox::from_id_salt("mouse-button").width(190.0).selected_text(button.label()).show_ui(ui, |ui| {
                    for b in MouseButton::ALL {
                        ui.selectable_value(button, b, b.label());
                    }
                });
            });
            note(ui, "Clicks where the pointer is.");
        }
        Action::Scroll { dir, amount } => {
            ui.horizontal(|ui| {
                ui.label("Direction");
                egui::ComboBox::from_id_salt("scroll-dir").width(90.0).selected_text(dir.label()).show_ui(ui, |ui| {
                    for d in Dir::ALL {
                        ui.selectable_value(dir, d, d.label());
                    }
                });
                ui.label("by");
                ui.add(egui::Slider::new(amount, 0.25..=10.0).step_by(0.25).suffix(" notches"));
            });
            note(ui, "One notch is one click of a mouse wheel. Parts of a notch scroll smoothly in programs that support it.");
        }
        Action::Command { command } => {
            ui.add(egui::TextEdit::singleline(command).hint_text("for example xdg-open https://example.org").desired_width(f32::INFINITY));
            note(ui, "Runs through sh, as you, each time the control is used.");
        }
        Action::Profile { name } => {
            ui.horizontal(|ui| {
                ui.label("To");
                let shown = if name.is_empty() { "The next profile".to_string() } else { name.clone() };
                egui::ComboBox::from_id_salt("to-profile").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(name, String::new(), "The next profile");
                    for p in profiles {
                        ui.selectable_value(name, p.clone(), p);
                    }
                });
            });
            if profiles.len() < 2 {
                note(ui, "There is only one profile so far. Make another with New, above.");
            }
        }
    }
    if !matches!(action, Action::Keys { .. }) {
        let all: Vec<crate::config::Profile> = profiles.iter().map(|n| crate::config::Profile { name: n.clone(), ..Default::default() }).collect();
        if let Some(p) = action.problem(&all) {
            ui.colored_label(BAD, p);
        }
    }
}

/// Blends b over a.
pub fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
