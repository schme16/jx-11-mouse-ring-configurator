//! Finding the ring among the HID devices and reading its reports.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct RingDev {
    /// /dev/hidrawN
    pub hidraw: PathBuf,
    pub name: String,
    /// Bluetooth address in capitals, as BlueZ writes it.
    pub address: String,
    pub descriptor: Vec<u8>,
    /// The input devices the kernel made for the ring: (device node, name).
    pub inputs: Vec<(PathBuf, String)>,
}

fn uevent_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')).map(|v| v.trim().to_string()))
}

/// Looks for a connected ring whose Bluetooth name starts with the given text.
pub fn find(name_prefix: &str) -> Option<RingDev> {
    let prefix = name_prefix.trim().to_lowercase();
    let mut entries: Vec<_> = fs::read_dir("/sys/class/hidraw").ok()?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let sys = e.path();
        let Ok(uevent) = fs::read_to_string(sys.join("device/uevent")) else { continue };
        let name = uevent_value(&uevent, "HID_NAME").unwrap_or_default();
        let id = uevent_value(&uevent, "HID_ID").unwrap_or_default();
        // Bus 0005 is Bluetooth.
        if !id.starts_with("0005:") || !name.to_lowercase().starts_with(&prefix) {
            continue;
        }
        let Ok(descriptor) = fs::read(sys.join("device/report_descriptor")) else { continue };
        let mut inputs = Vec::new();
        if let Ok(dir) = fs::read_dir(sys.join("device/input")) {
            for input in dir.flatten() {
                let iname = fs::read_to_string(input.path().join("name")).unwrap_or_default().trim().to_string();
                if let Ok(sub) = fs::read_dir(input.path()) {
                    for node in sub.flatten() {
                        let n = node.file_name().to_string_lossy().to_string();
                        if n.starts_with("event") {
                            inputs.push((PathBuf::from("/dev/input").join(n), iname.clone()));
                        }
                    }
                }
            }
        }
        inputs.sort();
        return Some(RingDev {
            hidraw: PathBuf::from("/dev").join(e.file_name()),
            name,
            address: uevent_value(&uevent, "HID_UNIQ").unwrap_or_default().to_uppercase(),
            descriptor,
            inputs,
        });
    }
    None
}

pub enum Read1 {
    Report(Vec<u8>),
    /// Nothing arrived within the wait.
    Idle,
    /// The ring went away.
    Gone,
}

pub struct Reader {
    file: File,
}

impl Reader {
    pub fn open(dev: &RingDev) -> io::Result<Reader> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&dev.hidraw)?;
        Ok(Reader { file })
    }

    /// Waits up to the given time for one report.
    pub fn read(&mut self, wait_ms: i32) -> Read1 {
        let mut pfd = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: pfd is one valid pollfd that lives through the call.
        let r = unsafe { libc::poll(&mut pfd, 1, wait_ms) };
        if r < 0 {
            return if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { Read1::Idle } else { Read1::Gone };
        }
        if r == 0 {
            return Read1::Idle;
        }
        if pfd.revents & libc::POLLIN != 0 {
            let mut buf = [0u8; 256];
            return match self.file.read(&mut buf) {
                Ok(0) => Read1::Gone,
                Ok(n) => Read1::Report(buf[..n].to_vec()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => Read1::Idle,
                Err(_) => Read1::Gone,
            };
        }
        Read1::Gone
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}
