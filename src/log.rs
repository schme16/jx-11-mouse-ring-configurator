//! A short log of what the background service did, for working out afterwards why the ring
//! went away or the service stopped.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// A log longer than this is moved aside when the service starts.
const KEEP: u64 = 256 * 1024;

pub fn path() -> PathBuf {
    crate::config::dir().join("service.log")
}

/// Starts the log. Only the background service does: nothing else writes to it.
pub fn open() {
    let p = path();
    let _ = std::fs::create_dir_all(crate::config::dir());
    if std::fs::metadata(&p).map(|m| m.len() > KEEP).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_extension("log.old"));
    }
    if let Ok(mut f) = FILE.lock() {
        *f = std::fs::OpenOptions::new().create(true).append(true).open(&p).ok();
    }
}

fn now() -> String {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: both calls fill in a struct that lives through the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts);
        libc::localtime_r(&ts.tv_sec, &mut tm);
        tm
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, ts.tv_nsec / 1_000_000)
}

/// Adds a line with the time. Does nothing until open has been called.
pub fn line(text: &str) {
    if let Ok(mut f) = FILE.lock() {
        if let Some(f) = f.as_mut() {
            let _ = writeln!(f, "{} {}", now(), text);
        }
    }
}

/// The last lines of the log, oldest first.
pub fn tail(lines: usize) -> Vec<String> {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].iter().map(|l| l.to_string()).collect()
}
