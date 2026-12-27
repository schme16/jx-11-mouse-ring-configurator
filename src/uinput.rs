//! The virtual keyboard and mouse the app presses keys on.

use crate::keys::{self, KEYS};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const REL_WHEEL_HI_RES: u16 = 11;
const REL_HWHEEL_HI_RES: u16 = 12;

const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_DEV_SETUP: libc::c_ulong = 0x405c_5503;
const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
const UI_SET_RELBIT: libc::c_ulong = 0x4004_5566;

pub const DEVICE_NAME: &str = "JX11 Control virtual input";

#[repr(C)]
struct UinputSetup {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; 80],
    ff_effects_max: u32,
}

pub struct Uinput {
    file: File,
    /// Wheel movement not yet sent as a whole notch, in 120ths, for vertical and horizontal.
    carry: [i32; 2],
}

fn ioctl(file: &File, req: libc::c_ulong, arg: libc::c_ulong) -> io::Result<()> {
    // SAFETY: the requests used here take an int or a pointer to a struct that outlives the call.
    let r = unsafe { libc::ioctl(file.as_raw_fd(), req, arg) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl Uinput {
    pub fn open() -> io::Result<Uinput> {
        let file = OpenOptions::new().write(true).open("/dev/uinput")?;
        ioctl(&file, UI_SET_EVBIT, EV_KEY as libc::c_ulong)?;
        ioctl(&file, UI_SET_EVBIT, EV_REL as libc::c_ulong)?;
        for d in KEYS {
            ioctl(&file, UI_SET_KEYBIT, d.code as libc::c_ulong)?;
        }
        for b in [keys::BTN_LEFT, keys::BTN_RIGHT, keys::BTN_MIDDLE, keys::BTN_SIDE, keys::BTN_EXTRA] {
            ioctl(&file, UI_SET_KEYBIT, b as libc::c_ulong)?;
        }
        // REL_X and REL_Y are declared so desktops treat the device as a mouse and honour its wheel.
        for r in [0u16, 1, REL_WHEEL, REL_HWHEEL, REL_WHEEL_HI_RES, REL_HWHEEL_HI_RES] {
            ioctl(&file, UI_SET_RELBIT, r as libc::c_ulong)?;
        }
        let mut setup = UinputSetup { bustype: 0x06, vendor: 0x1209, product: 0x1a11, version: 1, name: [0; 80], ff_effects_max: 0 };
        setup.name[..DEVICE_NAME.len()].copy_from_slice(DEVICE_NAME.as_bytes());
        ioctl(&file, UI_DEV_SETUP, &setup as *const UinputSetup as libc::c_ulong)?;
        ioctl(&file, UI_DEV_CREATE, 0)?;
        Ok(Uinput { file, carry: [0; 2] })
    }

    fn emit(&mut self, kind: u16, code: u16, value: i32) {
        let ev = libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_: kind, code, value };
        // SAFETY: input_event is plain data; the slice covers exactly the struct.
        let bytes = unsafe { std::slice::from_raw_parts(&ev as *const libc::input_event as *const u8, std::mem::size_of::<libc::input_event>()) };
        let _ = self.file.write_all(bytes);
    }

    fn sync(&mut self) {
        self.emit(EV_SYN, 0, 0);
    }

    pub fn key(&mut self, code: u16, down: bool) {
        self.emit(EV_KEY, code, down as i32);
        self.sync();
    }

    pub fn motion(&mut self, dx: i32, dy: i32) {
        if dx != 0 {
            self.emit(EV_REL, 0, dx);
        }
        if dy != 0 {
            self.emit(EV_REL, 1, dy);
        }
        self.sync();
    }

    /// Moves the pointer a hair and back. Desktops hide the cursor when a touchscreen is plugged
    /// in, which is what the ring looks like each time it connects, and show it again on the
    /// next movement of a mouse: this is that movement.
    pub fn stir(&mut self) {
        self.motion(2, 0);
        self.motion(-2, 0);
    }

    /// Scrolls by notches: positive is up or right. Fractions of a notch go out as smooth scrolling
    /// and add up to whole notches for programs that only understand those.
    pub fn scroll(&mut self, notches: f32, horizontal: bool) {
        let hi = (notches * 120.0).round() as i32;
        if hi == 0 {
            return;
        }
        let axis = horizontal as usize;
        let (lo_code, hi_code) = if horizontal { (REL_HWHEEL, REL_HWHEEL_HI_RES) } else { (REL_WHEEL, REL_WHEEL_HI_RES) };
        self.emit(EV_REL, hi_code, hi);
        self.carry[axis] += hi;
        let whole = self.carry[axis] / 120;
        if whole != 0 {
            self.carry[axis] -= whole * 120;
            self.emit(EV_REL, lo_code, whole);
        }
        self.sync();
    }
}

impl Drop for Uinput {
    fn drop(&mut self) {
        let _ = ioctl(&self.file, UI_DEV_DESTROY, 0);
    }
}
