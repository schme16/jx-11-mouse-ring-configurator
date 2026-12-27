//! Pieces the pages share: cards, section titles and the action editor.

use super::theme::{self, pal};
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
    let p = pal();
    egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.line_soft))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A panel that floats on the window's background and fills the room it is given.
pub fn floating<R>(ui: &mut egui::Ui, margin: egui::Margin, tall: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = pal();
    egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0, p.line_soft))
        .corner_radius(theme::RADIUS)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if tall {
                ui.set_min_height(ui.available_height());
            }
            add(ui)
        })
        .inner
}

/// The small spaced capitals that head a group.
pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title.to_uppercase()).font(theme::font(800, 11.5)).extra_letter_spacing(1.3).color(pal().faint));
    });
}

/// A line of explanation under a control.
pub fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text.into()).size(13.0).color(pal().muted));
}

/// Why something is unavailable or off, in the slanted warm words used for that.
pub fn reason(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text.into()).size(13.0).italics().color(pal().warn));
}

/// The thin line between the rows of a card.
pub fn row_line(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0, pal().line_soft));
}

fn focus_ring(ui: &egui::Ui, rect: egui::Rect, radius: f32) {
    ui.painter().rect_stroke(rect.expand(2.0), radius + 2.0, egui::Stroke::new(1.5, pal().focus), egui::StrokeKind::Outside);
}

/// An on and off switch: its words at the left of the row and the switch at the right. Stands
/// in for a checkbox, and answers like one.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let p = pal();
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let enabled = ui.is_enabled();
    let (now, words) = (*on, label.to_string());
    resp.widget_info(move || egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, now, &words));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let fade = if enabled { 1.0 } else { 0.45 };
        let paint = ui.painter();
        paint.text(rect.left_center(), egui::Align2::LEFT_CENTER, label, theme::font(600, 14.5), p.text.gamma_multiply(fade));
        let sw = egui::Rect::from_min_size(egui::pos2(rect.right() - 44.0, rect.center().y - 12.0), egui::vec2(44.0, 24.0));
        let track = mix(if resp.hovered() { p.hover_bg } else { p.raised }, p.chosen_bg, t).gamma_multiply(fade);
        paint.rect(sw, 12.0, track, egui::Stroke::new(1.0, mix(p.line, p.chosen_edge, t).gamma_multiply(fade)), egui::StrokeKind::Inside);
        let x = egui::lerp(sw.left() + 12.0..=sw.right() - 12.0, t);
        paint.circle_filled(egui::pos2(x, sw.center().y), 8.0, mix(p.faint, p.chosen_fg, t).gamma_multiply(fade));
        if resp.has_focus() {
            focus_ring(ui, sw, 12.0);
        }
    }
    resp
}

/// A row of words where one is chosen, as one control. Says whether the choice changed.
pub fn segmented(ui: &mut egui::Ui, salt: &str, chosen: &mut usize, labels: &[&str]) -> bool {
    let p = pal();
    let f = theme::font(700, 13.5);
    let h = 28.0;
    let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), f.clone(), p.text).size().x + 30.0).collect();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(widths.iter().sum::<f32>() + 6.0, h + 6.0), egui::Sense::hover());
    ui.painter().rect(rect, (h + 6.0) / 2.0, p.bg, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    for (i, l) in labels.iter().enumerate() {
        let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 3.0), egui::vec2(widths[i], h));
        let resp = ui.interact(cell, ui.scope_id().with((salt, i)), egui::Sense::click());
        if resp.clicked() && *chosen != i {
            *chosen = i;
            changed = true;
        }
        let is = *chosen == i;
        let (enabled, words) = (ui.is_enabled(), l.to_string());
        resp.widget_info(move || egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, is, &words));
        if is {
            ui.painter().rect_filled(cell, h / 2.0, p.chosen_bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(cell, h / 2.0, p.hover_bg);
        }
        ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, *l, f.clone(), if is { p.chosen_fg } else { p.muted });
        if resp.has_focus() {
            focus_ring(ui, cell, h / 2.0);
        }
        x += widths[i];
    }
    changed
}

/// A slider with its value in words beside it.
pub fn slider(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32, name: &str, shown: impl Fn(f32) -> String) -> egui::Response {
    let p = pal();
    ui.horizontal(|ui| {
        let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(170.0, 26.0), egui::Sense::click_and_drag());
        let (lo, hi) = (*range.start(), *range.end());
        let (x0, x1) = (rect.left() + 9.0, rect.right() - 9.0);
        let mut v = *value;
        if let Some(pos) = resp.interact_pointer_pos() {
            v = lo + ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0) * (hi - lo);
            resp.request_focus();
        }
        if resp.has_focus() {
            let (up, down) = ui.input(|i| (i.num_presses(egui::Key::ArrowRight) + i.num_presses(egui::Key::ArrowUp), i.num_presses(egui::Key::ArrowLeft) + i.num_presses(egui::Key::ArrowDown)));
            v += (up as f32 - down as f32) * step;
        }
        v = ((v / step).round() * step).clamp(lo, hi);
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
        let (enabled, words) = (ui.is_enabled(), name.to_string());
        resp.widget_info(move || egui::WidgetInfo::slider(enabled, v as f64, &words));
        let x = egui::lerp(x0..=x1, (v - lo) / (hi - lo));
        let y = rect.center().y;
        let paint = ui.painter();
        paint.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - 3.0, y - 3.0), egui::pos2(x1 + 3.0, y + 3.0)), 3.0, p.line);
        paint.rect_filled(egui::Rect::from_min_max(egui::pos2(x0 - 3.0, y - 3.0), egui::pos2(x, y + 3.0)), 3.0, p.chosen_bg);
        paint.circle(egui::pos2(x, y), if resp.hovered() || resp.dragged() { 8.5 } else { 7.5 }, p.chosen_bg, egui::Stroke::new(1.0, p.chosen_edge));
        if resp.has_focus() {
            paint.circle_stroke(egui::pos2(x, y), 11.0, egui::Stroke::new(1.5, p.focus));
        }
        ui.label(egui::RichText::new(shown(v)).font(theme::font(700, 14.0)));
        resp
    })
    .inner
}

/// The one button on a card that carries its main action.
pub fn primary(text: &str) -> egui::Button<'static> {
    let p = pal();
    egui::Button::new(egui::RichText::new(text.to_string()).font(theme::font(700, 14.0)).color(p.chosen_fg)).fill(p.chosen_bg).stroke(egui::Stroke::new(1.0, p.chosen_edge))
}

/// A button for something that cannot be undone.
pub fn dangerous(text: &str) -> egui::Button<'static> {
    let p = pal();
    egui::Button::new(egui::RichText::new(text.to_string()).font(theme::font(700, 14.0)).color(p.chosen_fg)).fill(p.danger)
}

/// A key as a key cap.
pub fn cap(ui: &mut egui::Ui, key: &str) {
    let p = pal();
    let g = ui.painter().layout_no_wrap(key.to_string(), theme::font(700, 12.0), p.text);
    let (rect, _) = ui.allocate_exact_size(egui::vec2((g.size().x + 14.0).max(24.0), 22.0), egui::Sense::hover());
    ui.painter().rect(rect, 6.0, p.raised, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    // The thicker foot of a key.
    ui.painter().hline(rect.shrink2(egui::vec2(5.0, 0.0)).x_range(), rect.bottom() - 1.0, egui::Stroke::new(1.0, p.faint.gamma_multiply(0.6)));
    ui.painter().galley(rect.center() - g.size() / 2.0 - egui::vec2(0.0, 0.5), g, p.text);
}

/// A small rounded label: a state, or a thing that can be taken away.
pub fn chip(ui: &mut egui::Ui, text: &str, ink: egui::Color32) -> egui::Response {
    let p = pal();
    let g = ui.painter().layout_no_wrap(text.to_string(), theme::font(700, 12.5), ink);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 20.0, 24.0), egui::Sense::hover());
    ui.painter().rect(rect, 12.0, mix(p.panel, ink, 0.14), egui::Stroke::new(1.0, mix(p.panel, ink, 0.35)), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
    resp
}

/// What a control does, with its keys as key caps.
pub fn action_summary(ui: &mut egui::Ui, action: &Action, bad: bool) {
    let p = pal();
    if let (Action::Keys { keys }, false) = (action, bad) {
        if let Ok(chords) = keys::parse(keys) {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(egui::RichText::new("Press").color(p.muted));
            for (n, chord) in chords.iter().enumerate() {
                if n > 0 {
                    ui.label(egui::RichText::new("then").color(p.muted));
                }
                for d in chord {
                    cap(ui, d.label.split("  ").next().unwrap_or(d.label));
                }
            }
            return;
        }
    }
    let text = egui::RichText::new(action.summary());
    ui.add(egui::Label::new(if bad { text.color(p.danger) } else { text }).truncate());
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
                    ui.colored_label(pal().danger, e);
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
                slider(ui, amount, 0.25..=10.0, 0.25, "Notches", |v| if v == 1.0 { "1 notch".into() } else { format!("{v} notches") });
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
            ui.colored_label(pal().danger, p);
        }
    }
}

/// Blends b over a.
pub fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
