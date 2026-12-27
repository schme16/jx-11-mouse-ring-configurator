//! Settings and profiles, kept in ~/.config/jx11-control/config.toml. Only the settings window
//! writes this file; the background service reads it and keeps its own small state file.

use crate::{hid, keys};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Up, Dir::Down, Dir::Left, Dir::Right];
    pub fn label(self) -> &'static str {
        match self {
            Dir::Up => "up",
            Dir::Down => "down",
            Dir::Left => "left",
            Dir::Right => "right",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Back,
    Forward,
    /// Two left clicks, as one action.
    Double,
}

impl MouseButton {
    pub const ALL: [MouseButton; 6] = [MouseButton::Left, MouseButton::Double, MouseButton::Middle, MouseButton::Right, MouseButton::Back, MouseButton::Forward];
    pub fn label(self) -> &'static str {
        match self {
            MouseButton::Left => "Left click",
            MouseButton::Middle => "Middle click",
            MouseButton::Right => "Right click",
            MouseButton::Back => "Mouse back button",
            MouseButton::Forward => "Mouse forward button",
            MouseButton::Double => "Double click",
        }
    }
    /// How many presses one use makes.
    pub fn clicks(self) -> u8 {
        if self == MouseButton::Double { 2 } else { 1 }
    }
    pub fn code(self) -> u16 {
        match self {
            MouseButton::Left => keys::BTN_LEFT,
            MouseButton::Middle => keys::BTN_MIDDLE,
            MouseButton::Right => keys::BTN_RIGHT,
            MouseButton::Back => keys::BTN_SIDE,
            MouseButton::Forward => keys::BTN_EXTRA,
            MouseButton::Double => keys::BTN_LEFT,
        }
    }
}

/// What a ring control does.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Swallow the control: nothing happens.
    Nothing,
    /// Press a key combination, or several one after another.
    Keys { keys: String },
    Mouse { button: MouseButton },
    /// Turn the scroll wheel by this many notches.
    Scroll { dir: Dir, amount: f32 },
    /// Run a shell command.
    Command { command: String },
    /// Switch to the named profile, or to the next one when the name is empty.
    Profile { name: String },
}

impl Action {
    pub const KINDS: [&'static str; 6] = ["Do nothing", "Press keys", "Mouse button", "Scroll", "Run a command", "Switch profile"];

    pub fn kind(&self) -> usize {
        match self {
            Action::Nothing => 0,
            Action::Keys { .. } => 1,
            Action::Mouse { .. } => 2,
            Action::Scroll { .. } => 3,
            Action::Command { .. } => 4,
            Action::Profile { .. } => 5,
        }
    }

    /// A fresh action of the given kind, with settings a person would most likely want first.
    pub fn of_kind(kind: usize) -> Action {
        match kind {
            1 => Action::Keys { keys: String::new() },
            2 => Action::Mouse { button: MouseButton::Left },
            3 => Action::Scroll { dir: Dir::Down, amount: 3.0 },
            4 => Action::Command { command: String::new() },
            5 => Action::Profile { name: String::new() },
            _ => Action::Nothing,
        }
    }

    /// One line saying what the action does.
    pub fn summary(&self) -> String {
        match self {
            Action::Nothing => "Does nothing".into(),
            Action::Keys { keys } if keys.trim().is_empty() => "Press keys: none chosen yet".into(),
            Action::Keys { keys } => format!("Press {}", keys::pretty(keys)),
            Action::Mouse { button } => button.label().into(),
            Action::Scroll { dir, amount } => {
                let n = if (amount - amount.round()).abs() < 0.01 { format!("{}", amount.round() as i32) } else { format!("{amount:.1}") };
                format!("Scroll {} {} notch{}", dir.label(), n, if *amount == 1.0 { "" } else { "es" })
            }
            Action::Command { command } if command.trim().is_empty() => "Run a command: none typed yet".into(),
            Action::Command { command } => format!("Run {command}"),
            Action::Profile { name } if name.is_empty() => "Switch to the next profile".into(),
            Action::Profile { name } => format!("Switch to profile {name}"),
        }
    }

    /// Why the action cannot work as written, if it cannot.
    pub fn problem(&self, profiles: &[Profile]) -> Option<String> {
        match self {
            Action::Keys { keys } => keys::parse(keys).err(),
            Action::Command { command } if command.trim().is_empty() => Some("Type the command to run".into()),
            Action::Profile { name } if !name.is_empty() && !profiles.iter().any(|p| &p.name == name) => Some(format!("There is no profile called {name}")),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Programs that switch to this profile while they have focus, matched against the window class.
    pub apps: Vec<String>,
    pub map: BTreeMap<String, Action>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Rings are found by the start of their Bluetooth name.
    pub device: String,
    /// Take the ring away from the desktop so only the mappings here apply.
    pub take_over: bool,
    /// Switch profile with the focused program.
    pub auto_switch: bool,
    /// Warn when the battery falls to this percentage. 0 turns the warning off.
    pub low_battery: u8,
    /// How far a stroke travels before it counts as a swipe, as a fraction of the touch area.
    pub swipe_threshold: f32,
    pub tray_icon: bool,
    /// Treat Volume Up and Volume Down as one control. The ring's camera key sends them in
    /// turn, so that a phone's volume does not drift.
    pub merge_volume: bool,
    /// The window's colours: system, dark or light.
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { device: "JX-".into(), take_over: true, auto_switch: true, low_battery: 15, swipe_threshold: 0.06, tray_icon: true, merge_volume: true, theme: "system".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Which layout of this file it was written in. A file without one is from before
    /// double taps were a control of their own.
    #[serde(default)]
    pub version: u32,
    pub settings: Settings,
    /// Names people gave to ring controls.
    pub labels: BTreeMap<String, String>,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Config { version: VERSION, settings: Settings::default(), labels: BTreeMap::new(), profiles: vec![default_profile()] }
    }
}

pub const VERSION: u32 = 2;

pub const DEFAULT_PROFILE: &str = "Desktop";

fn keys_action(k: &str) -> Action {
    Action::Keys { keys: k.into() }
}

pub const VOLUME_UP: u32 = hid::PAGE_CONSUMER << 16 | 0xe9;
pub const VOLUME_DOWN: u32 = hid::PAGE_CONSUMER << 16 | 0xea;

/// What the ring does out of the box: a small mouse. The wheel scrolls, the side keys click,
/// and the keys the ring's layout allows but has not been seen to send stay what they are.
pub fn default_profile() -> Profile {
    let mut map = BTreeMap::new();
    // A finger stroke up the screen moves the page up, which is scrolling down.
    map.insert("swipe:up".into(), Action::Scroll { dir: Dir::Down, amount: 1.0 });
    map.insert("swipe:down".into(), Action::Scroll { dir: Dir::Up, amount: 1.0 });
    map.insert("swipe:right".into(), Action::Mouse { button: MouseButton::Left });
    map.insert("swipe:left".into(), Action::Mouse { button: MouseButton::Right });
    map.insert("tap".into(), Action::Mouse { button: MouseButton::Left });
    map.insert("tap:2".into(), Action::Mouse { button: MouseButton::Double });
    // The camera key, which sends Volume Up and Volume Down in turn.
    map.insert(key_trigger(VOLUME_UP), Action::Mouse { button: MouseButton::Middle });
    map.insert(key_trigger(VOLUME_DOWN), Action::Mouse { button: MouseButton::Middle });
    for (usage, keys) in [
        (0xe2u32, "mute"),
        (0xcd, "playpause"),
        (0xb5, "nexttrack"),
        (0xb6, "previoustrack"),
        (0x223, "super"),
        (0x224, "back"),
        (0x22d, "ctrl+plus"),
        (0x22e, "ctrl+minus"),
    ] {
        map.insert(key_trigger(hid::PAGE_CONSUMER << 16 | usage), keys_action(keys));
    }
    // The ring's power key would otherwise suspend the computer.
    map.insert(key_trigger(hid::PAGE_CONSUMER << 16 | 0x30), Action::Nothing);
    Profile { name: DEFAULT_PROFILE.into(), apps: Vec::new(), map }
}

/// A second starting point: one page per stroke, for slides and documents.
pub fn reading_profile() -> Profile {
    let mut p = default_profile();
    p.name = "Slides and reading".into();
    p.map.insert("swipe:up".into(), keys_action("pagedown"));
    p.map.insert("swipe:down".into(), keys_action("pageup"));
    p.map.insert("swipe:left".into(), keys_action("right"));
    p.map.insert("swipe:right".into(), keys_action("left"));
    p.map.insert("tap".into(), keys_action("space"));
    p.map.insert("tap:2".into(), keys_action("space"));
    p.map.insert(key_trigger(VOLUME_UP), keys_action("f5"));
    p
}

pub fn key_trigger(usage: u32) -> String {
    format!("key:{:04x}:{:04x}", usage >> 16, usage & 0xffff)
}

pub fn trigger_usage(id: &str) -> Option<u32> {
    let mut parts = id.strip_prefix("key:")?.split(':');
    let page = u32::from_str_radix(parts.next()?, 16).ok()?;
    let usage = u32::from_str_radix(parts.next()?, 16).ok()?;
    Some(page << 16 | usage)
}

/// True for controls that report both press and release, so a mapped key can be held down.
pub fn can_hold(id: &str) -> bool {
    id.starts_with("key:")
}

/// What the ring calls a control, before anybody renames it.
pub fn builtin_label(id: &str) -> String {
    if let Some(u) = trigger_usage(id) {
        return format!("{} key", hid::usage_name(u));
    }
    if let Some(n) = id.strip_prefix("tap:") {
        return match n {
            "2" => "Double tap".into(),
            "3" => "Triple tap".into(),
            n => format!("{n} taps"),
        };
    }
    match id {
        "tap" => "Tap".into(),
        "swipe:up" => "Stroke up".into(),
        "swipe:down" => "Stroke down".into(),
        "swipe:left" => "Stroke left".into(),
        "swipe:right" => "Stroke right".into(),
        other => other.to_string(),
    }
}

impl Config {
    pub fn label(&self, id: &str) -> String {
        match self.labels.get(id) {
            Some(l) if !l.trim().is_empty() => l.clone(),
            _ => self.plain_label(id),
        }
    }

    /// The name a control has before anybody renames it.
    pub fn plain_label(&self, id: &str) -> String {
        if self.settings.merge_volume && trigger_usage(id) == Some(VOLUME_UP) {
            return "Camera key".into();
        }
        builtin_label(id)
    }

    /// The control a key counts as: itself, or Volume Up for Volume Down while the two are
    /// treated as one.
    pub fn key_control(&self, usage: u32) -> String {
        key_trigger(if self.settings.merge_volume && usage == VOLUME_DOWN { VOLUME_UP } else { usage })
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    /// The profile whose program list matches the focused window, if any.
    pub fn profile_for_app(&self, class: &str) -> Option<&Profile> {
        let class = class.to_lowercase();
        if class.is_empty() {
            return None;
        }
        self.profiles.iter().find(|p| p.apps.iter().any(|a| !a.trim().is_empty() && class.contains(&a.trim().to_lowercase())))
    }

    /// Makes a loaded file safe to use: at least one profile, unique names, sane numbers.
    pub fn repair(&mut self) {
        if self.profiles.is_empty() {
            self.profiles.push(default_profile());
        }
        if self.version < 2 {
            // Two taps in a row used to count as Tap twice. Keep what that did: two left
            // clicks are a double click, and anything else is done once.
            for p in &mut self.profiles {
                if let (Some(tap), false) = (p.map.get("tap").cloned(), p.map.contains_key("tap:2")) {
                    let double = match tap {
                        Action::Mouse { button: MouseButton::Left } => Action::Mouse { button: MouseButton::Double },
                        other => other,
                    };
                    p.map.insert("tap:2".into(), double);
                }
            }
        }
        self.version = VERSION;
        let mut seen: Vec<String> = Vec::new();
        for p in &mut self.profiles {
            if p.name.trim().is_empty() {
                p.name = "Profile".into();
            }
            let base = p.name.clone();
            let mut n = 2;
            while seen.contains(&p.name) {
                p.name = format!("{base} {n}");
                n += 1;
            }
            seen.push(p.name.clone());
        }
        let s = &mut self.settings;
        if !(0.01..=0.5).contains(&s.swipe_threshold) {
            s.swipe_threshold = Settings::default().swipe_threshold;
        }
        s.low_battery = s.low_battery.min(90);
        if s.device.trim().is_empty() {
            s.device = Settings::default().device;
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("jx11-control")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

/// Loads the config. A missing file gives the defaults; a broken one gives the defaults and the reason.
pub fn load() -> (Config, Option<String>) {
    let text = match std::fs::read_to_string(path()) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), None),
        Err(e) => return (Config::default(), Some(format!("Could not read {}: {e}", path().display()))),
    };
    match toml::from_str::<Config>(&text) {
        Ok(mut c) => {
            c.repair();
            (c, None)
        }
        Err(e) => (Config::default(), Some(format!("{} has a mistake in it, so the defaults are in use: {e}", path().display()))),
    }
}

pub fn save(config: &Config) -> Result<(), String> {
    let text = toml::to_string_pretty(config).map_err(|e| e.to_string())?;
    write_atomic(&path(), &text)
}

pub fn write_atomic(path: &std::path::Path, text: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("No folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        let mut c = Config::default();
        c.profiles.push(reading_profile());
        c.labels.insert("swipe:up".into(), "Wheel forward".into());
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn default_actions_all_work() {
        let c = Config { profiles: vec![default_profile(), reading_profile()], ..Config::default() };
        for p in &c.profiles {
            for (id, a) in &p.map {
                assert_eq!(a.problem(&c.profiles), None, "{id} in {}", p.name);
            }
        }
    }

    #[test]
    fn repairs_a_bad_file() {
        let mut c: Config = toml::from_str("[[profiles]]\nname = \"A\"\n[[profiles]]\nname = \"A\"\n[settings]\nswipe_threshold = 9.0\n").unwrap();
        c.repair();
        assert_eq!(c.profiles[1].name, "A 2");
        assert_eq!(c.settings.swipe_threshold, Settings::default().swipe_threshold);
        assert_eq!(trigger_usage(&key_trigger(0x000c_00e9)), Some(0x000c_00e9));
    }

    #[test]
    fn an_older_file_keeps_what_two_taps_did() {
        let old = "[[profiles]]\nname = \"A\"\n[profiles.map.tap]\ntype = \"mouse\"\nbutton = \"left\"\n[[profiles]]\nname = \"B\"\n[profiles.map.tap]\ntype = \"keys\"\nkeys = \"space\"\n[profiles.map.\"tap:2\"]\ntype = \"nothing\"\n";
        let mut c: Config = toml::from_str(old).unwrap();
        assert_eq!(c.version, 0);
        c.repair();
        assert_eq!(c.version, VERSION);
        assert_eq!(c.profiles[0].map["tap:2"], Action::Mouse { button: MouseButton::Double });
        assert_eq!(c.profiles[1].map["tap:2"], Action::Nothing);
        let again: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(again, c);
        assert_eq!(Config::default().version, VERSION);
    }

    #[test]
    fn picks_a_profile_by_program() {
        let mut c = Config::default();
        let mut p = reading_profile();
        p.apps = vec!["Evince".into(), " ".into()];
        c.profiles.push(p);
        assert_eq!(c.profile_for_app("evince").map(|p| p.name.as_str()), Some("Slides and reading"));
        assert!(c.profile_for_app("firefox").is_none());
        assert!(c.profile_for_app("").is_none());
    }
}
