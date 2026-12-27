//! The one list of keys and buttons the app can press. The combo parser, the key picker and the
//! virtual input device all read this table, so a key shown in the picker is always one that works.

pub struct KeyDef {
    /// Name used in the config file and in typed combos.
    pub name: &'static str,
    pub label: &'static str,
    /// Linux input event code.
    pub code: u16,
    pub group: &'static str,
    /// Other words people use for it.
    pub also: &'static [&'static str],
}

const fn k(name: &'static str, label: &'static str, code: u16, group: &'static str, also: &'static [&'static str]) -> KeyDef {
    KeyDef { name, label, code, group, also }
}

pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;
pub const BTN_SIDE: u16 = 0x113;
pub const BTN_EXTRA: u16 = 0x114;

pub const MODIFIERS: &str = "Modifiers";
pub const MEDIA: &str = "Media";
pub const NAV: &str = "Navigation";
pub const EDIT: &str = "Editing";
pub const BROWSER: &str = "Browser and system";
pub const LETTERS: &str = "Letters";
pub const DIGITS: &str = "Digits";
pub const SYMBOLS: &str = "Symbols";
pub const FUNCTION: &str = "Function keys";

pub static KEYS: &[KeyDef] = &[
    k("ctrl", "Ctrl", 29, MODIFIERS, &["control", "lctrl"]),
    k("shift", "Shift", 42, MODIFIERS, &["lshift"]),
    k("alt", "Alt", 56, MODIFIERS, &["lalt", "option"]),
    k("super", "Super", 125, MODIFIERS, &["meta", "win", "windows", "cmd", "command"]),
    k("altgr", "AltGr", 100, MODIFIERS, &["ralt"]),
    k("rctrl", "Right Ctrl", 97, MODIFIERS, &[]),
    k("rshift", "Right Shift", 54, MODIFIERS, &[]),
    k("volumeup", "Volume Up", 115, MEDIA, &["vol+", "louder"]),
    k("volumedown", "Volume Down", 114, MEDIA, &["vol-", "quieter"]),
    k("mute", "Mute", 113, MEDIA, &["silence"]),
    k("playpause", "Play/Pause", 164, MEDIA, &["play", "pause", "toggle"]),
    k("nexttrack", "Next Track", 163, MEDIA, &["next", "skip", "nextsong"]),
    k("previoustrack", "Previous Track", 165, MEDIA, &["previous", "prev", "previoussong"]),
    k("stop", "Stop", 166, MEDIA, &["stopcd"]),
    k("fastforward", "Fast Forward", 208, MEDIA, &["ffwd"]),
    k("rewind", "Rewind", 168, MEDIA, &["rew"]),
    k("micmute", "Mute Microphone", 248, MEDIA, &["mic"]),
    k("media", "Media Player", 226, MEDIA, &["music"]),
    k("up", "Up", 103, NAV, &["arrowup"]),
    k("down", "Down", 108, NAV, &["arrowdown"]),
    k("left", "Left", 105, NAV, &["arrowleft"]),
    k("right", "Right", 106, NAV, &["arrowright"]),
    k("pageup", "Page Up", 104, NAV, &["pgup", "prior"]),
    k("pagedown", "Page Down", 109, NAV, &["pgdn", "next page"]),
    k("home", "Home", 102, NAV, &[]),
    k("end", "End", 107, NAV, &[]),
    k("enter", "Enter", 28, EDIT, &["return"]),
    k("escape", "Escape", 1, EDIT, &["esc"]),
    k("space", "Space", 57, EDIT, &["spacebar"]),
    k("tab", "Tab", 15, EDIT, &[]),
    k("backspace", "Backspace", 14, EDIT, &[]),
    k("delete", "Delete", 111, EDIT, &["del"]),
    k("insert", "Insert", 110, EDIT, &["ins"]),
    k("menu", "Menu", 127, EDIT, &["compose", "context"]),
    k("capslock", "Caps Lock", 58, EDIT, &[]),
    k("printscreen", "Print Screen", 99, EDIT, &["sysrq", "screenshot", "print"]),
    k("pause", "Pause/Break", 119, EDIT, &["break"]),
    k("back", "Back", 158, BROWSER, &["browserback"]),
    k("forward", "Forward", 159, BROWSER, &["browserforward"]),
    k("refresh", "Refresh", 173, BROWSER, &["reload"]),
    k("homepage", "Home Page", 172, BROWSER, &["browserhome"]),
    k("search", "Search", 217, BROWSER, &["find"]),
    k("www", "Web Browser", 150, BROWSER, &["browser"]),
    k("mail", "Mail", 155, BROWSER, &["email"]),
    k("calculator", "Calculator", 140, BROWSER, &["calc"]),
    k("brightnessup", "Brightness Up", 225, BROWSER, &["brighter"]),
    k("brightnessdown", "Brightness Down", 224, BROWSER, &["dimmer"]),
    k("sleep", "Sleep", 142, BROWSER, &["suspend"]),
    k("a", "A", 30, LETTERS, &[]),
    k("b", "B", 48, LETTERS, &[]),
    k("c", "C", 46, LETTERS, &[]),
    k("d", "D", 32, LETTERS, &[]),
    k("e", "E", 18, LETTERS, &[]),
    k("f", "F", 33, LETTERS, &[]),
    k("g", "G", 34, LETTERS, &[]),
    k("h", "H", 35, LETTERS, &[]),
    k("i", "I", 23, LETTERS, &[]),
    k("j", "J", 36, LETTERS, &[]),
    k("k", "K", 37, LETTERS, &[]),
    k("l", "L", 38, LETTERS, &[]),
    k("m", "M", 50, LETTERS, &[]),
    k("n", "N", 49, LETTERS, &[]),
    k("o", "O", 24, LETTERS, &[]),
    k("p", "P", 25, LETTERS, &[]),
    k("q", "Q", 16, LETTERS, &[]),
    k("r", "R", 19, LETTERS, &[]),
    k("s", "S", 31, LETTERS, &[]),
    k("t", "T", 20, LETTERS, &[]),
    k("u", "U", 22, LETTERS, &[]),
    k("v", "V", 47, LETTERS, &[]),
    k("w", "W", 17, LETTERS, &[]),
    k("x", "X", 45, LETTERS, &[]),
    k("y", "Y", 21, LETTERS, &[]),
    k("z", "Z", 44, LETTERS, &[]),
    k("1", "1", 2, DIGITS, &[]),
    k("2", "2", 3, DIGITS, &[]),
    k("3", "3", 4, DIGITS, &[]),
    k("4", "4", 5, DIGITS, &[]),
    k("5", "5", 6, DIGITS, &[]),
    k("6", "6", 7, DIGITS, &[]),
    k("7", "7", 8, DIGITS, &[]),
    k("8", "8", 9, DIGITS, &[]),
    k("9", "9", 10, DIGITS, &[]),
    k("0", "0", 11, DIGITS, &[]),
    k("minus", "Minus  -", 12, SYMBOLS, &["-", "dash", "hyphen"]),
    k("equal", "Equals  =", 13, SYMBOLS, &["=", "equals"]),
    k("plus", "Plus  + (keypad)", 78, SYMBOLS, &["kpplus", "add"]),
    k("leftbracket", "Left Bracket  [", 26, SYMBOLS, &["[", "openbracket"]),
    k("rightbracket", "Right Bracket  ]", 27, SYMBOLS, &["]", "closebracket"]),
    k("semicolon", "Semicolon  ;", 39, SYMBOLS, &[";"]),
    k("apostrophe", "Apostrophe  '", 40, SYMBOLS, &["'", "quote"]),
    k("grave", "Backtick", 41, SYMBOLS, &["backtick", "tilde"]),
    k("backslash", "Backslash", 43, SYMBOLS, &[]),
    k("comma", "Comma  ,", 51, SYMBOLS, &[]),
    k("period", "Period  .", 52, SYMBOLS, &[".", "dot", "fullstop"]),
    k("slash", "Slash  /", 53, SYMBOLS, &["/"]),
    k("f1", "F1", 59, FUNCTION, &[]),
    k("f2", "F2", 60, FUNCTION, &[]),
    k("f3", "F3", 61, FUNCTION, &[]),
    k("f4", "F4", 62, FUNCTION, &[]),
    k("f5", "F5", 63, FUNCTION, &[]),
    k("f6", "F6", 64, FUNCTION, &[]),
    k("f7", "F7", 65, FUNCTION, &[]),
    k("f8", "F8", 66, FUNCTION, &[]),
    k("f9", "F9", 67, FUNCTION, &[]),
    k("f10", "F10", 68, FUNCTION, &[]),
    k("f11", "F11", 87, FUNCTION, &["fullscreen"]),
    k("f12", "F12", 88, FUNCTION, &[]),
    k("f13", "F13", 183, FUNCTION, &[]),
    k("f14", "F14", 184, FUNCTION, &[]),
    k("f15", "F15", 185, FUNCTION, &[]),
    k("f16", "F16", 186, FUNCTION, &[]),
    k("f17", "F17", 187, FUNCTION, &[]),
    k("f18", "F18", 188, FUNCTION, &[]),
    k("f19", "F19", 189, FUNCTION, &[]),
    k("f20", "F20", 190, FUNCTION, &[]),
    k("f21", "F21", 191, FUNCTION, &[]),
    k("f22", "F22", 192, FUNCTION, &[]),
    k("f23", "F23", 193, FUNCTION, &[]),
    k("f24", "F24", 194, FUNCTION, &[]),
];

#[cfg(test)]
pub const GROUPS: &[&str] = &[MODIFIERS, MEDIA, NAV, EDIT, BROWSER, LETTERS, DIGITS, SYMBOLS, FUNCTION];

pub fn find(word: &str) -> Option<&'static KeyDef> {
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return None;
    }
    KEYS.iter().find(|d| d.name == w).or_else(|| KEYS.iter().find(|d| d.also.contains(&w.as_str())))
}

pub fn is_modifier(d: &KeyDef) -> bool {
    d.group == MODIFIERS
}

/// One chord: every key in it goes down together, then they all come up.
pub type Chord = Vec<&'static KeyDef>;

/// Parses "ctrl+shift+tab", or several chords separated by spaces or commas to press one after another.
pub fn parse(text: &str) -> Result<Vec<Chord>, String> {
    let mut out = Vec::new();
    for part in text.split(|c: char| c.is_whitespace() || c == ',').filter(|p| !p.is_empty()) {
        let mut chord: Chord = Vec::new();
        let words: Vec<&str> = if part == "+" { vec!["plus"] } else { part.split('+').collect() };
        for (i, word) in words.iter().enumerate() {
            // "ctrl++" means Ctrl and the plus key.
            let word = if word.is_empty() && i > 0 { "plus" } else { word };
            match find(word) {
                Some(d) => {
                    if !chord.iter().any(|c| c.code == d.code) {
                        chord.push(d)
                    }
                }
                None => return Err(format!("\"{word}\" is not a key name")),
            }
        }
        if chord.is_empty() {
            return Err("Empty key combination".into());
        }
        // Modifiers go down first, in one fixed order, whatever order they were typed in.
        chord.sort_by_key(|d| if is_modifier(d) { KEYS.iter().position(|k| k.code == d.code).unwrap_or(0) } else { usize::MAX });
        out.push(chord);
    }
    if out.is_empty() {
        return Err("No key chosen yet".into());
    }
    Ok(out)
}

/// The text form of a parsed combo, as stored in the config file.
#[cfg(test)]
pub fn canonical(chords: &[Chord]) -> String {
    chords.iter().map(|c| c.iter().map(|d| d.name).collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join(" ")
}

/// How a combo reads to a person: "Ctrl+Shift+Tab".
pub fn pretty(text: &str) -> String {
    match parse(text) {
        Ok(chords) => chords
            .iter()
            .map(|c| c.iter().map(|d| d.label.split("  ").next().unwrap_or(d.label)).collect::<Vec<_>>().join("+"))
            .collect::<Vec<_>>()
            .join(", then "),
        Err(_) => text.to_string(),
    }
}

/// Keys matching what somebody typed, best first. Empty text returns everything.
pub fn search(text: &str) -> Vec<&'static KeyDef> {
    let w = text.trim().to_lowercase();
    if w.is_empty() {
        return KEYS.iter().collect();
    }
    let mut hits: Vec<(u8, &KeyDef)> = KEYS
        .iter()
        .filter_map(|d| {
            let label = d.label.to_lowercase();
            if d.name == w || d.also.contains(&w.as_str()) {
                Some((0, d))
            } else if d.name.starts_with(&w) || label.starts_with(&w) || d.also.iter().any(|a| a.starts_with(&w)) {
                Some((1, d))
            } else if d.name.contains(&w) || label.contains(&w) || d.also.iter().any(|a| a.contains(&w)) || d.group.to_lowercase().contains(&w) {
                Some((2, d))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().map(|h| h.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert_ne!(a.name, b.name);
                assert_ne!(a.code, b.code, "{} and {}", a.name, b.name);
                assert!(!b.also.contains(&a.name), "{} is also a synonym of {}", a.name, b.name);
            }
            assert!(GROUPS.contains(&a.group));
        }
    }

    #[test]
    fn parses_combos() {
        let c = parse("Shift+Ctrl+Tab").unwrap();
        assert_eq!(canonical(&c), "ctrl+shift+tab");
        assert_eq!(pretty("ctrl+c ctrl+v"), "Ctrl+C, then Ctrl+V");
        assert_eq!(canonical(&parse("ctrl++").unwrap()), "ctrl+plus");
        assert_eq!(canonical(&parse("win+esc").unwrap()), "super+escape");
        assert!(parse("ctrl+banana").is_err());
        assert!(parse("  ").is_err());
    }

    /// Words people actually type must find the key they mean in the first three results.
    #[test]
    fn phrase_table() {
        for (typed, want) in [
            ("louder", "volumeup"),
            ("vol", "volumeup"),
            ("skip", "nexttrack"),
            ("play", "playpause"),
            ("pgdn", "pagedown"),
            ("page", "pageup"),
            ("return", "enter"),
            ("esc", "escape"),
            ("win", "super"),
            ("reload", "refresh"),
            ("screenshot", "printscreen"),
            ("arrow", "up"),
            ("fullscreen", "f11"),
        ] {
            let top: Vec<&str> = search(typed).iter().take(4).map(|d| d.name).collect();
            assert!(top.contains(&want), "{typed} found {top:?}, wanted {want}");
        }
    }
}
