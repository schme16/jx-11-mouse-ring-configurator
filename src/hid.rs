//! HID report descriptor parsing and input report decoding.
//!
//! The ring is read through hidraw, so the app sees the reports exactly as the ring sends them and does
//! not depend on which kernel driver claimed the device. The parser is generic rather than tied to one
//! firmware: rings sold under the same name ship with different report layouts.

use std::collections::{BTreeSet, HashMap};

pub const PAGE_DESKTOP: u32 = 0x01;
pub const PAGE_KEYBOARD: u32 = 0x07;
pub const PAGE_BUTTON: u32 = 0x09;
pub const PAGE_CONSUMER: u32 = 0x0c;
pub const PAGE_DIGITIZER: u32 = 0x0d;

#[derive(Clone, Debug, PartialEq)]
pub enum UsageSeg {
    One(u32),
    Range(u32, u32),
}

#[derive(Clone, Debug)]
pub struct Field {
    pub report_id: u8,
    /// Offset in bits from the start of the report payload (after the report id byte, if any).
    pub bit_offset: u32,
    pub bit_size: u32,
    pub count: u32,
    pub flags: u32,
    pub usages: Vec<UsageSeg>,
    pub logical_min: i32,
    pub logical_max: i32,
    /// Usage of the top-level application collection the field sits in.
    pub app: u32,
}

impl Field {
    pub fn is_variable(&self) -> bool {
        self.flags & 2 != 0
    }
    pub fn is_relative(&self) -> bool {
        self.flags & 4 != 0
    }
    /// Usage of the n-th item of a variable field. The last usage repeats, as the HID spec says.
    pub fn usage_var(&self, mut n: u32) -> Option<u32> {
        let mut last = None;
        for seg in &self.usages {
            match *seg {
                UsageSeg::One(u) => {
                    if n == 0 {
                        return Some(u);
                    }
                    n -= 1;
                    last = Some(u);
                }
                UsageSeg::Range(a, b) => {
                    let len = b.saturating_sub(a) + 1;
                    if n < len {
                        return Some(a + n);
                    }
                    n -= len;
                    last = Some(b);
                }
            }
        }
        last
    }
    /// Usage an array item's value selects, or None when the value is out of range.
    pub fn usage_arr(&self, value: i64) -> Option<u32> {
        let idx = value - self.logical_min as i64;
        if idx < 0 || value > self.logical_max as i64 {
            return None;
        }
        let mut n = idx as u32;
        for seg in &self.usages {
            match *seg {
                UsageSeg::One(u) => {
                    if n == 0 {
                        return Some(u);
                    }
                    n -= 1;
                }
                UsageSeg::Range(a, b) => {
                    let len = b.saturating_sub(a) + 1;
                    if n < len {
                        return Some(a + n);
                    }
                    n -= len;
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct Descriptor {
    pub fields: Vec<Field>,
    pub uses_report_ids: bool,
    /// Payload size in bits of each input report.
    pub report_bits: HashMap<u8, u32>,
    /// Top-level application collections, in order.
    pub apps: Vec<u32>,
}

#[derive(Clone, Default)]
struct Globals {
    page: u32,
    lmin: i32,
    lmax_signed: i32,
    lmax_unsigned: u32,
    size: u32,
    count: u32,
    id: u8,
}

enum Local {
    One(u32, bool),
    Min(u32, bool),
    Range(u32, u32, bool),
}

pub fn parse(desc: &[u8]) -> Descriptor {
    let mut out = Descriptor::default();
    let mut g = Globals::default();
    let mut stack: Vec<Globals> = Vec::new();
    let mut locals: Vec<Local> = Vec::new();
    let mut depth = 0u32;
    let mut app = 0u32;
    let mut i = 0usize;
    while i < desc.len() {
        let b = desc[i];
        if b == 0xfe {
            // Long item: skip it.
            let len = *desc.get(i + 1).unwrap_or(&0) as usize;
            i += 3 + len;
            continue;
        }
        let size = [0usize, 1, 2, 4][(b & 3) as usize];
        let kind = (b >> 2) & 3;
        let tag = b >> 4;
        if i + 1 + size > desc.len() {
            break;
        }
        let data = &desc[i + 1..i + 1 + size];
        let mut uval = 0u32;
        for (k, d) in data.iter().enumerate() {
            uval |= (*d as u32) << (8 * k);
        }
        let sval = match size {
            1 => uval as u8 as i8 as i32,
            2 => uval as u16 as i16 as i32,
            _ => uval as i32,
        };
        i += 1 + size;
        let full = |v: u32, ext: bool, page: u32| if ext { v } else { (page << 16) | (v & 0xffff) };
        match kind {
            0 => {
                match tag {
                    0x8 => {
                        let off = out.report_bits.entry(g.id).or_insert(0);
                        let bit_offset = *off;
                        *off += g.size * g.count;
                        if uval & 1 == 0 && g.size > 0 && g.count > 0 {
                            let usages = locals
                                .iter()
                                .filter_map(|l| match *l {
                                    Local::One(v, e) => Some(UsageSeg::One(full(v, e, g.page))),
                                    Local::Range(a, b, e) => Some(UsageSeg::Range(full(a, e, g.page), full(b, e, g.page))),
                                    Local::Min(..) => None,
                                })
                                .collect();
                            let lmax = if g.lmin >= 0 && g.lmax_signed < 0 { g.lmax_unsigned as i32 } else { g.lmax_signed };
                            out.fields.push(Field {
                                report_id: g.id,
                                bit_offset,
                                bit_size: g.size,
                                count: g.count,
                                flags: uval,
                                usages,
                                logical_min: g.lmin,
                                logical_max: lmax,
                                app,
                            });
                        }
                    }
                    0xa => {
                        if depth == 0 {
                            app = locals
                                .iter()
                                .find_map(|l| match *l {
                                    Local::One(v, e) => Some(full(v, e, g.page)),
                                    _ => None,
                                })
                                .unwrap_or(0);
                            out.apps.push(app);
                        }
                        depth += 1;
                    }
                    0xc => depth = depth.saturating_sub(1),
                    _ => {}
                }
                locals.clear();
            }
            1 => match tag {
                0x0 => g.page = uval,
                0x1 => g.lmin = sval,
                0x2 => {
                    g.lmax_signed = sval;
                    g.lmax_unsigned = uval;
                }
                0x7 => g.size = uval,
                0x8 => {
                    g.id = uval as u8;
                    out.uses_report_ids = true;
                }
                0x9 => g.count = uval,
                0xa => stack.push(g.clone()),
                0xb => {
                    if let Some(p) = stack.pop() {
                        g = p;
                    }
                }
                _ => {}
            },
            2 => {
                let ext = size == 4;
                match tag {
                    0x0 => locals.push(Local::One(uval, ext)),
                    0x1 => locals.push(Local::Min(uval, ext)),
                    0x2 => {
                        if let Some(pos) = locals.iter().rposition(|l| matches!(l, Local::Min(..))) {
                            if let Local::Min(a, e) = locals[pos] {
                                locals[pos] = Local::Range(a, uval.max(a), e || ext);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum HidEvent {
    /// A button, key or consumer control changed. usage is page << 16 | id.
    Key { usage: u32, down: bool },
    /// One touch contact. x and y run 0..1 from the top-left corner.
    Touch { contact: u8, tip: bool, x: f32, y: f32 },
    Rel { dx: i32, dy: i32 },
    Wheel { amount: i32, horizontal: bool },
}

pub struct Decoder {
    pub desc: Descriptor,
    pressed: HashMap<u8, BTreeSet<u32>>,
}

fn bits(data: &[u8], offset: u32, size: u32) -> Option<u64> {
    if size == 0 || size > 32 || ((offset + size + 7) / 8) as usize > data.len() {
        return None;
    }
    let mut v = 0u64;
    for k in 0..size {
        let bit = offset + k;
        if data[(bit / 8) as usize] >> (bit % 8) & 1 != 0 {
            v |= 1 << k;
        }
    }
    Some(v)
}

#[derive(Default)]
struct TouchAcc {
    seen: bool,
    tip: bool,
    contact: u8,
    x: f32,
    y: f32,
}

impl Decoder {
    pub fn new(desc: Descriptor) -> Self {
        Decoder { desc, pressed: HashMap::new() }
    }

    /// Decodes one input report as read from hidraw.
    pub fn feed(&mut self, report: &[u8]) -> Vec<HidEvent> {
        let mut out = Vec::new();
        if report.is_empty() {
            return out;
        }
        let (id, data) = if self.desc.uses_report_ids { (report[0], &report[1..]) } else { (0, report) };
        let mut now: BTreeSet<u32> = BTreeSet::new();
        let mut has_keys = false;
        let mut touch = TouchAcc::default();
        let (mut dx, mut dy) = (0i32, 0i32);
        for f in self.desc.fields.iter().filter(|f| f.report_id == id) {
            for n in 0..f.count {
                let Some(raw) = bits(data, f.bit_offset + n * f.bit_size, f.bit_size) else { continue };
                let value: i64 = if f.logical_min < 0 && f.bit_size < 64 && raw >> (f.bit_size - 1) & 1 != 0 {
                    raw as i64 - (1i64 << f.bit_size)
                } else {
                    raw as i64
                };
                if !f.is_variable() {
                    has_keys = true;
                    if let Some(u) = f.usage_arr(value) {
                        if u & 0xffff != 0 {
                            now.insert(u);
                        }
                    }
                    continue;
                }
                let Some(u) = f.usage_var(n) else { continue };
                let (page, uid) = (u >> 16, u & 0xffff);
                match page {
                    PAGE_KEYBOARD | PAGE_BUTTON | PAGE_CONSUMER if !f.is_relative() && f.logical_max == 1 && f.logical_min == 0 => {
                        has_keys = true;
                        if value != 0 {
                            now.insert(u);
                        }
                    }
                    PAGE_CONSUMER if uid == 0x238 && f.is_relative() => {
                        if value != 0 {
                            out.push(HidEvent::Wheel { amount: value as i32, horizontal: true });
                        }
                    }
                    PAGE_DIGITIZER => match uid {
                        0x42 => {
                            if touch.seen {
                                out.push(HidEvent::Touch { contact: touch.contact, tip: touch.tip, x: touch.x, y: touch.y });
                                touch = TouchAcc::default();
                            }
                            touch.seen = true;
                            touch.tip = value != 0;
                        }
                        0x51 => touch.contact = value as u8,
                        _ => {}
                    },
                    PAGE_DESKTOP => match uid {
                        0x30 | 0x31 if f.is_relative() => {
                            if uid == 0x30 {
                                dx += value as i32
                            } else {
                                dy += value as i32
                            }
                        }
                        0x30 | 0x31 => {
                            let span = (f.logical_max as i64 - f.logical_min as i64).max(1) as f32;
                            let norm = ((value - f.logical_min as i64) as f32 / span).clamp(0.0, 1.0);
                            touch.seen = true;
                            if uid == 0x30 {
                                touch.x = norm
                            } else {
                                touch.y = norm
                            }
                        }
                        0x38 if f.is_relative() => {
                            if value != 0 {
                                out.push(HidEvent::Wheel { amount: value as i32, horizontal: false });
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        if touch.seen {
            out.push(HidEvent::Touch { contact: touch.contact, tip: touch.tip, x: touch.x, y: touch.y });
        }
        if dx != 0 || dy != 0 {
            out.push(HidEvent::Rel { dx, dy });
        }
        if has_keys {
            let before = self.pressed.entry(id).or_default();
            for u in before.difference(&now) {
                out.push(HidEvent::Key { usage: *u, down: false });
            }
            for u in now.difference(before) {
                out.push(HidEvent::Key { usage: *u, down: true });
            }
            *before = now;
        }
        out
    }

    /// Releases everything still held, for when the ring disconnects mid-press.
    pub fn release_all(&mut self) -> Vec<HidEvent> {
        let mut out = Vec::new();
        for set in self.pressed.values_mut() {
            for u in std::mem::take(set) {
                out.push(HidEvent::Key { usage: u, down: false });
            }
        }
        out
    }
}

/// Plain name of a usage, for showing to people.
pub fn usage_name(usage: u32) -> String {
    let (page, id) = (usage >> 16, usage & 0xffff);
    let known = match (page, id) {
        (PAGE_CONSUMER, 0x30) => "Power",
        (PAGE_CONSUMER, 0x40) => "Menu",
        (PAGE_CONSUMER, 0x41) => "Menu Pick",
        (PAGE_CONSUMER, 0x42) => "Menu Up",
        (PAGE_CONSUMER, 0x43) => "Menu Down",
        (PAGE_CONSUMER, 0x44) => "Menu Left",
        (PAGE_CONSUMER, 0x45) => "Menu Right",
        (PAGE_CONSUMER, 0x46) => "Menu Escape",
        (PAGE_CONSUMER, 0x65) => "Snapshot",
        (PAGE_CONSUMER, 0x82) => "Mode Step",
        (PAGE_CONSUMER, 0xa0) => "VCR Plus",
        (PAGE_CONSUMER, 0xb0) => "Play",
        (PAGE_CONSUMER, 0xb1) => "Pause",
        (PAGE_CONSUMER, 0xb3) => "Fast Forward",
        (PAGE_CONSUMER, 0xb4) => "Rewind",
        (PAGE_CONSUMER, 0xb5) => "Next Track",
        (PAGE_CONSUMER, 0xb6) => "Previous Track",
        (PAGE_CONSUMER, 0xb7) => "Stop",
        (PAGE_CONSUMER, 0xcd) => "Play/Pause",
        (PAGE_CONSUMER, 0xe2) => "Mute",
        (PAGE_CONSUMER, 0xe9) => "Volume Up",
        (PAGE_CONSUMER, 0xea) => "Volume Down",
        (PAGE_CONSUMER, 0x183) => "Media Player",
        (PAGE_CONSUMER, 0x18a) => "Mail",
        (PAGE_CONSUMER, 0x192) => "Calculator",
        (PAGE_CONSUMER, 0x196) => "Browser",
        (PAGE_CONSUMER, 0x221) => "Search",
        (PAGE_CONSUMER, 0x223) => "Home",
        (PAGE_CONSUMER, 0x224) => "Back",
        (PAGE_CONSUMER, 0x225) => "Forward",
        (PAGE_CONSUMER, 0x227) => "Refresh",
        (PAGE_CONSUMER, 0x22d) => "Zoom In",
        (PAGE_CONSUMER, 0x22e) => "Zoom Out",
        (PAGE_KEYBOARD, 0x28) => "Enter",
        (PAGE_KEYBOARD, 0x29) => "Escape",
        (PAGE_KEYBOARD, 0x2c) => "Space",
        (PAGE_KEYBOARD, 0x4b) => "Page Up",
        (PAGE_KEYBOARD, 0x4e) => "Page Down",
        (PAGE_KEYBOARD, 0x4f) => "Right Arrow",
        (PAGE_KEYBOARD, 0x50) => "Left Arrow",
        (PAGE_KEYBOARD, 0x51) => "Down Arrow",
        (PAGE_KEYBOARD, 0x52) => "Up Arrow",
        (PAGE_BUTTON, 1) => "Left Button",
        (PAGE_BUTTON, 2) => "Right Button",
        (PAGE_BUTTON, 3) => "Middle Button",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    match page {
        PAGE_CONSUMER => format!("Consumer control 0x{id:x}"),
        PAGE_KEYBOARD => format!("Keyboard key 0x{id:x}"),
        PAGE_BUTTON => format!("Button {id}"),
        _ => format!("Usage {page:x}:{id:x}"),
    }
}

pub fn page_name(page: u32) -> &'static str {
    match page {
        PAGE_DESKTOP => "Generic Desktop",
        PAGE_KEYBOARD => "Keyboard",
        PAGE_BUTTON => "Button",
        PAGE_CONSUMER => "Consumer",
        PAGE_DIGITIZER => "Digitizer",
        _ => "Other",
    }
}

pub fn app_name(app: u32) -> String {
    match (app >> 16, app & 0xffff) {
        (PAGE_DESKTOP, 2) => "Mouse".into(),
        (PAGE_DESKTOP, 6) => "Keyboard".into(),
        (PAGE_CONSUMER, 1) => "Consumer Control".into(),
        (PAGE_DIGITIZER, 4) => "Touch Screen".into(),
        (PAGE_DIGITIZER, 5) => "Touch Pad".into(),
        (p, u) => format!("{} 0x{u:x}", page_name(p)),
    }
}

/// A readable summary of the descriptor, one line per field.
pub fn describe(desc: &Descriptor) -> Vec<String> {
    let mut lines = Vec::new();
    let mut ids: Vec<u8> = desc.report_bits.keys().copied().collect();
    ids.sort();
    for id in ids {
        let bits = desc.report_bits[&id];
        let app = desc.fields.iter().find(|f| f.report_id == id).map(|f| app_name(f.app)).unwrap_or_default();
        lines.push(format!("Report {id}: {app}, {} bytes", (bits + 7) / 8));
        for f in desc.fields.iter().filter(|f| f.report_id == id) {
            let what: Vec<String> = f
                .usages
                .iter()
                .take(20)
                .map(|s| match *s {
                    UsageSeg::One(u) => field_usage_name(u),
                    UsageSeg::Range(a, b) => format!("{} 0x{:x} to 0x{:x}", page_name(a >> 16), a & 0xffff, b & 0xffff),
                })
                .collect();
            lines.push(format!(
                "    bit {:>2}  {} x {} bit  {}  {}..{}  {}",
                f.bit_offset,
                f.count,
                f.bit_size,
                if f.is_variable() { if f.is_relative() { "relative" } else { "value" } } else { "array" },
                f.logical_min,
                f.logical_max,
                what.join(", ")
            ));
        }
    }
    lines
}

fn field_usage_name(u: u32) -> String {
    match (u >> 16, u & 0xffff) {
        (PAGE_DIGITIZER, 0x42) => "Tip Switch".into(),
        (PAGE_DIGITIZER, 0x32) => "In Range".into(),
        (PAGE_DIGITIZER, 0x47) => "Confidence".into(),
        (PAGE_DIGITIZER, 0x51) => "Contact Id".into(),
        (PAGE_DESKTOP, 0x30) => "X".into(),
        (PAGE_DESKTOP, 0x31) => "Y".into(),
        (PAGE_DESKTOP, 0x38) => "Wheel".into(),
        _ => usage_name(u),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The descriptor read from a JX-11 (JieLi firmware 0.0.1, sold 2026).
    pub const JX11: &str = "050c0901a1018503150026800319002a8003751095018100c0050d0904a1018501050d0922a102094215002501750195018102093281020947810209517505950115002505810205010930750c9501550e653326e80381020931750c9501550e653326e8038102c0c0050c0901a101850209300940098209a009b509b609e909ea09e209cd0a83010a96010a23020a24020a2d020a2e021900290115002501750195108102c0";

    pub fn unhex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn parses_the_jx11() {
        let d = parse(&unhex(JX11));
        assert!(d.uses_report_ids);
        assert_eq!(d.apps, vec![0x000c_0001, 0x000d_0004, 0x000c_0001]);
        assert_eq!(d.report_bits[&1], 32);
        assert_eq!(d.report_bits[&2], 16);
        assert_eq!(d.report_bits[&3], 16);
        let x = d.fields.iter().find(|f| f.usages == vec![UsageSeg::One(0x0001_0030)]).unwrap();
        assert_eq!((x.bit_offset, x.bit_size, x.logical_max), (8, 12, 1000));
    }

    #[test]
    fn decodes_touch_and_keys() {
        let mut dec = Decoder::new(parse(&unhex(JX11)));
        // Tip down, contact 0, x = 500, y = 250.
        let ev = dec.feed(&[1, 0x07, 0xf4, 0xa1, 0x0f]);
        assert_eq!(ev, vec![HidEvent::Touch { contact: 0, tip: true, x: 0.5, y: 0.25 }]);
        // Volume up is bit 6 of the report 2 bitmap.
        let ev = dec.feed(&[2, 0x40, 0x00]);
        assert_eq!(ev, vec![HidEvent::Key { usage: 0x000c_00e9, down: true }]);
        let ev = dec.feed(&[2, 0x00, 0x00]);
        assert_eq!(ev, vec![HidEvent::Key { usage: 0x000c_00e9, down: false }]);
        // Report 3 carries one 16-bit consumer usage.
        let ev = dec.feed(&[3, 0xcd, 0x00]);
        assert_eq!(ev, vec![HidEvent::Key { usage: 0x000c_00cd, down: true }]);
        assert_eq!(dec.release_all(), vec![HidEvent::Key { usage: 0x000c_00cd, down: false }]);
    }
}
