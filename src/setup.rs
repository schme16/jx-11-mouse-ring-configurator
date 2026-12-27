//! Fitting the app into the system: device permissions, starting at login, the applications menu.

use std::path::PathBuf;

pub const RULES_PATH: &str = "/etc/udev/rules.d/70-jx11-control.rules";

/// Gives the person at the screen, and nobody else, access to the ring and to the virtual input
/// device. "uaccess" is what desktops use for the same job with game controllers.
///
/// The ring's name is fetched from its parent on a line of its own: within one line udev checks
/// every condition before it fetches anything, so a line that fetched the name and tested it
/// never matched.
///
/// The last line keeps desktops from treating the ring as a touchscreen. It has no touch
/// surface, and a desktop that sees a touchscreen appear hides the mouse cursor and takes the
/// ring's strokes for taps until the app has taken the ring over.
pub const RULES: &str = r#"# JX11 Control: lets the person at the screen read the ring and press keys for it.
# Remove this file to undo it.
KERNEL=="uinput", SUBSYSTEM=="misc", OPTIONS+="static_node=uinput", TAG+="uaccess"
KERNEL=="hidraw*", SUBSYSTEM=="hidraw", IMPORT{parent}="HID_NAME"
KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ENV{HID_NAME}=="JX-*", TAG+="uaccess"
SUBSYSTEM=="input", KERNEL=="event*", ATTRS{name}=="JX-*", TAG+="uaccess"
# The ring has no touch surface. Its "touchscreen" plays back canned strokes, which only JX11 Control reads.
SUBSYSTEM=="input", ATTRS{name}=="JX-*", ENV{ID_INPUT_TOUCHSCREEN}=="1", ENV{LIBINPUT_IGNORE_DEVICE}="1"
"#;

pub fn rules_installed() -> bool {
    std::fs::read_to_string(RULES_PATH).map(|t| t == RULES).unwrap_or(false)
}

fn can(path: &str, mode: libc::c_int) -> bool {
    let Ok(c) = std::ffi::CString::new(path) else { return false };
    // SAFETY: c is a valid NUL-terminated path.
    unsafe { libc::access(c.as_ptr(), mode) == 0 }
}

pub fn uinput_ok() -> bool {
    can("/dev/uinput", libc::W_OK)
}

/// What the administrator's shell runs to install the rules, with the rules as its first argument.
///
/// It writes the file, then applies it to the two devices the app needs at once: /dev/uinput and
/// the ring's raw device. It leaves every input device alone. An X server answers a udev event
/// for an input device by taking the device out and putting it back, and asking that of every
/// keyboard and mouse at once crashed the X server and logged the person out (Xorg 21.1.12,
/// 2026-12-27). The ring's own input devices pick the rules up the next time it connects.
fn install_script() -> String {
    format!(
        "set -e
printf '%s' \"$1\" > {RULES_PATH}
udevadm control --reload
udevadm trigger --subsystem-match=misc --sysname-match=uinput
for h in /sys/class/hidraw/hidraw*; do
    if grep -qs '^HID_NAME=JX-' \"$h/device/uevent\"; then udevadm trigger \"$h\"; fi
done
"
    )
}

/// Installs the rules, asking for the administrator password in the desktop's own dialog.
/// Blocks until that dialog is answered.
pub fn install_rules() -> Result<(), String> {
    let script = install_script();
    let out = std::process::Command::new("pkexec")
        .args(["sh", "-c", &script, "sh", RULES])
        .output()
        .map_err(|e| format!("Could not ask for permission (pkexec): {e}"))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err("Permission was not given.".into()),
        _ => Err(format!("Installing the rule failed: {}", String::from_utf8_lossy(&out.stderr).trim())),
    }
}

/// The program to start: the AppImage when running from one, since the unpacked copy inside
/// it goes away when the window closes.
pub fn launcher() -> PathBuf {
    if let Some(a) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        return a;
    }
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("jx11-control"))
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".config"))
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share"))
}

fn autostart_path() -> PathBuf {
    config_home().join("autostart/jx11-control.desktop")
}

fn menu_path() -> PathBuf {
    data_home().join("applications/jx11-control.desktop")
}

fn icon_path() -> PathBuf {
    data_home().join("icons/hicolor/scalable/apps/jx11-control.svg")
}

fn quoted(p: &std::path::Path) -> String {
    format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\""))
}

fn desktop_entry(background: bool) -> String {
    let exec = quoted(&launcher());
    if background {
        format!(
            "[Desktop Entry]\nType=Application\nName=JX11 Control\nComment=Keeps the JX-11 ring's buttons mapped\nExec={exec} --background\nIcon=jx11-control\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n"
        )
    } else {
        format!(
            "[Desktop Entry]\nType=Application\nName=JX11 Control\nComment=Customise and manage the JX-11 Bluetooth ring\nExec={exec}\nIcon=jx11-control\nCategories=Settings;HardwareSettings;\nKeywords=ring;remote;bluetooth;scroll;remap;buttons;\nStartupWMClass=jx11-control\n"
        )
    }
}

fn write(path: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

fn remove(path: &std::path::Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not remove {}: {e}", path.display())),
    }
}

/// True when the entry at the path starts this copy of the app. build.sh writes its own menu
/// entry, so the test is what the entry runs, not its exact text.
fn starts_this_copy(path: &std::path::Path) -> bool {
    let launcher = launcher().display().to_string();
    std::fs::read_to_string(path).map(|t| t.lines().any(|l| l.starts_with("Exec=") && l.contains(&launcher))).unwrap_or(false)
}

pub fn autostart_on() -> bool {
    starts_this_copy(&autostart_path())
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        write(&icon_path(), include_str!("../assets/icon.svg"))?;
        write(&autostart_path(), &desktop_entry(true))
    } else {
        remove(&autostart_path())
    }
}

pub fn menu_on() -> bool {
    starts_this_copy(&menu_path())
}

pub fn set_menu(on: bool) -> Result<(), String> {
    if on {
        write(&icon_path(), include_str!("../assets/icon.svg"))?;
        write(&menu_path(), &desktop_entry(false))
    } else {
        remove(&menu_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A udev event for every input device crashed the X server, so the installer may only
    /// name /dev/uinput and the ring's raw device.
    #[test]
    fn installer_leaves_input_devices_alone() {
        let script = install_script();
        assert!(!script.contains("subsystem-match=input"), "{script}");
        assert!(!script.contains("subsystem-match=hidraw"), "{script}");
        let triggers: Vec<&str> = script.lines().filter(|l| l.contains("udevadm trigger")).collect();
        assert_eq!(triggers.len(), 2, "{script}");
        assert!(triggers[0].ends_with("--subsystem-match=misc --sysname-match=uinput"), "{script}");
        assert!(triggers[1].contains("udevadm trigger \"$h\""), "{script}");
    }

    /// udev checks a line's conditions before it runs that line's IMPORT, whatever their order,
    /// so a line that imports a property cannot also test it.
    #[test]
    fn no_rule_tests_what_it_imports() {
        for line in RULES.lines().filter(|l| l.contains("IMPORT{")) {
            assert!(!line.contains("ENV{"), "{line}");
        }
    }

    #[test]
    fn installer_is_a_valid_shell_script() {
        let ok = std::process::Command::new("sh").args(["-n", "-c", &install_script()]).status();
        assert!(ok.map(|s| s.success()).unwrap_or(false));
    }
}
