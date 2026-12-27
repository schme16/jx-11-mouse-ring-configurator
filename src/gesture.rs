//! Turns the ring's touch reports into strokes and taps.
//!
//! The ring has no touch surface. Its firmware plays back a canned finger stroke on an imaginary
//! touchscreen each time the wheel turns or a button is pressed, which is what scrolls a phone.
//! The recogniser reads those strokes back into what was meant.

use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// So many taps in quick succession: the ring's "like" is two.
    Tap(u8),
    Up,
    Down,
    Left,
    Right,
}

impl Kind {
    pub fn id(self) -> String {
        match self {
            Kind::Tap(1) => "tap".into(),
            Kind::Tap(n) => format!("tap:{n}"),
            Kind::Up => "swipe:up".into(),
            Kind::Down => "swipe:down".into(),
            Kind::Left => "swipe:left".into(),
            Kind::Right => "swipe:right".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture {
    pub kind: Kind,
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub duration: Duration,
}

struct Track {
    start: (f32, f32),
    last: (f32, f32),
    began: Instant,
    seen: Instant,
    fired: bool,
    /// The stroke this was taken for when the finger landed, before it had moved.
    guess: Option<Kind>,
}

impl Track {
    fn moved(&self) -> bool {
        spot(self.last) != spot(self.start)
    }
}

/// A point on the touch area, to the ring's own precision.
fn spot(p: (f32, f32)) -> (i32, i32) {
    ((p.0 * 1000.0).round() as i32, (p.1 * 1000.0).round() as i32)
}

struct Known {
    kind: Kind,
    /// Times running that a stroke taken for this one never got going.
    misses: u8,
}

struct Taps {
    count: u8,
    at: (f32, f32),
    began: Instant,
    /// When the taps are reported, unless another lands first.
    due: Instant,
}

pub struct Recognizer {
    /// How far a stroke must travel, as a fraction of the touch area, to count as a swipe.
    pub threshold: f32,
    track: Option<Track>,
    taps: Option<Taps>,
    /// Where each stroke seen so far began. The ring plays every stroke back from the same
    /// spot, so the next finger to land there is reported at once, without waiting for it to
    /// travel: the ring can stall for most of a second mid-stroke when the wheel is spun fast,
    /// and can give a stroke up part-way to start the next.
    known: HashMap<(i32, i32), Known>,
}

/// A touch that stops reporting without lifting is dropped after this long. Strokes do pause
/// mid-way for up to half a second when the wheel is spun fast.
const STALE: Duration = Duration::from_millis(1500);

/// How long to wait after a tap for another before reporting it. The ring's double tap takes
/// about 45 ms in all, so this is generous without making a single tap feel late.
const TAP_SETTLE: Duration = Duration::from_millis(110);

impl Recognizer {
    pub fn new(threshold: f32) -> Self {
        Recognizer { threshold, track: None, taps: None, known: HashMap::new() }
    }

    fn classify(&self, t: &Track) -> Option<Kind> {
        let dx = t.last.0 - t.start.0;
        let dy = t.last.1 - t.start.1;
        if dx.abs().max(dy.abs()) < self.threshold {
            return None;
        }
        Some(if dx.abs() > dy.abs() {
            if dx > 0.0 { Kind::Right } else { Kind::Left }
        } else if dy > 0.0 {
            Kind::Down
        } else {
            Kind::Up
        })
    }

    /// Feeds one touch report. A stroke is reported when the finger lands, if a stroke has
    /// begun at that spot before, and otherwise as soon as it has travelled far enough. Taps
    /// are reported by poll, once it is clear no more are coming.
    pub fn feed(&mut self, tip: bool, x: f32, y: f32, now: Instant) -> Option<Gesture> {
        if !tip {
            let t = self.track.take()?;
            return self.lift(t, now);
        }
        let at = (x, y);
        // A finger back where its stroke began is the next stroke: the lift between them
        // never arrived.
        if self.track.as_ref().is_some_and(|t| t.moved() && spot(at) == spot(t.start)) {
            let t = self.track.take().unwrap();
            self.lift(t, now);
        }
        let Some(t) = self.track.as_mut() else {
            let guess = self.known.get(&spot(at)).map(|k| k.kind);
            self.track = Some(Track { start: at, last: at, began: now, seen: now, fired: guess.is_some(), guess });
            return guess.map(|kind| Gesture { kind, start: at, end: at, duration: Duration::ZERO });
        };
        t.last = at;
        t.seen = now;
        let (start, began, fired, guess) = (t.start, t.began, t.fired, t.guess);
        let kind = self.classify(self.track.as_ref().unwrap())?;
        if guess != Some(kind) {
            // New here, or not the stroke it was taken for: this is what begins at this spot.
            self.known.insert(spot(start), Known { kind, misses: 0 });
            self.track.as_mut().unwrap().guess = Some(kind);
        } else if let Some(k) = self.known.get_mut(&spot(start)) {
            k.misses = 0;
        }
        if fired {
            return None;
        }
        self.track.as_mut().unwrap().fired = true;
        Some(Gesture { kind, start, end: at, duration: now - began })
    }

    fn lift(&mut self, t: Track, now: Instant) -> Option<Gesture> {
        if t.fired {
            // Reported when it landed, and then went nowhere. Once is the ring giving a stroke
            // up; twice running means strokes do not begin here after all.
            if t.guess.is_some() && self.classify(&t).is_none() {
                if let Some(k) = self.known.get_mut(&spot(t.start)) {
                    k.misses += 1;
                    if k.misses >= 2 {
                        self.known.remove(&spot(t.start));
                    }
                }
            }
            return None;
        }
        if t.moved() {
            // A stroke given up before it had travelled far enough to tell. Not a tap.
            return None;
        }
        let taps = self.taps.get_or_insert(Taps { count: 0, at: t.start, began: t.began, due: now });
        taps.count = taps.count.saturating_add(1);
        taps.due = now + TAP_SETTLE;
        None
    }

    /// Call before each report and when idle: reports taps that have settled, and drops a
    /// touch the ring never finished.
    pub fn poll(&mut self, now: Instant) -> Option<Gesture> {
        if let Some(t) = &self.track {
            if now.duration_since(t.seen) > STALE {
                self.track = None;
            }
        }
        if self.taps.as_ref().is_some_and(|t| now >= t.due) {
            let t = self.taps.take().unwrap();
            return Some(Gesture { kind: Kind::Tap(t.count), start: t.at, end: t.at, duration: now.saturating_duration_since(t.began) });
        }
        None
    }

    /// How long until poll has something to say, if it will.
    pub fn due_in(&self, now: Instant) -> Option<Duration> {
        self.taps.as_ref().map(|t| t.due.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swipe_fires_once_and_early() {
        let mut r = Recognizer::new(0.08);
        let t = Instant::now();
        assert_eq!(r.feed(true, 0.5, 0.8, t), None);
        assert_eq!(r.feed(true, 0.5, 0.75, t), None);
        let g = r.feed(true, 0.5, 0.6, t).unwrap();
        assert_eq!(g.kind, Kind::Up);
        assert_eq!(r.feed(true, 0.5, 0.3, t), None);
        assert_eq!(r.feed(false, 0.5, 0.3, t), None);
        let g = r.feed(true, 0.2, 0.5, t);
        assert_eq!(g, None);
        assert_eq!(r.feed(true, 0.6, 0.5, t).unwrap().kind, Kind::Right);
        assert_eq!(r.poll(t + Duration::from_secs(1)), None);
    }

    #[test]
    fn taps_are_counted_once_they_settle() {
        let mut r = Recognizer::new(0.08);
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(r.feed(true, 0.5, 0.5, t), None);
        assert_eq!(r.feed(false, 0.5, 0.5, t + ms(10)), None);
        assert_eq!(r.poll(t + ms(20)), None);
        assert!(r.due_in(t + ms(20)).unwrap() <= TAP_SETTLE);
        assert_eq!(r.poll(t + ms(10) + TAP_SETTLE).unwrap().kind, Kind::Tap(1));
        assert_eq!(r.poll(t + ms(900)), None);
        assert_eq!(r.due_in(t), None);
    }

    #[test]
    fn a_stroke_seen_before_is_reported_as_the_finger_lands() {
        let mut r = Recognizer::new(0.06);
        let t = Instant::now();
        let ms = Duration::from_millis;
        // The first one has to travel.
        assert_eq!(r.feed(true, 0.5, 0.62, t), None);
        assert_eq!(r.feed(true, 0.5, 0.59, t), None);
        assert_eq!(r.feed(true, 0.5, 0.53, t).unwrap().kind, Kind::Up);
        assert_eq!(r.feed(false, 0.5, 0.47, t), None);
        // The second is known by where it begins, and stalling changes nothing.
        assert_eq!(r.feed(true, 0.5, 0.62, t + ms(300)).unwrap().kind, Kind::Up);
        assert_eq!(r.feed(true, 0.5, 0.59, t + ms(1200)), None);
        assert_eq!(r.feed(true, 0.5, 0.0, t + ms(2000)), None);
        // The lift is lost and the next stroke begins: still one each.
        assert_eq!(r.feed(true, 0.5, 0.62, t + ms(2100)).unwrap().kind, Kind::Up);
        // Given up part-way, then started again: both count, and neither is a tap.
        assert_eq!(r.feed(true, 0.5, 0.59, t + ms(2110)), None);
        assert_eq!(r.feed(false, 0.5, 0.62, t + ms(2120)), None);
        assert_eq!(r.feed(true, 0.5, 0.62, t + ms(2130)).unwrap().kind, Kind::Up);
        assert_eq!(r.feed(false, 0.5, 0.62, t + ms(2140)), None);
        assert_eq!(r.poll(t + ms(4000)), None);
    }

    #[test]
    fn a_spot_stops_meaning_a_stroke_when_strokes_stop_beginning_there() {
        let mut r = Recognizer::new(0.06);
        let t = Instant::now();
        assert_eq!(r.feed(true, 0.5, 0.4, t), None);
        assert_eq!(r.feed(true, 0.5, 0.8, t).unwrap().kind, Kind::Down);
        assert_eq!(r.feed(false, 0.5, 0.8, t), None);
        // Two touches there that go nowhere are each taken for the stroke, the third is not.
        for _ in 0..2 {
            assert_eq!(r.feed(true, 0.5, 0.4, t).unwrap().kind, Kind::Down);
            assert_eq!(r.feed(false, 0.5, 0.4, t), None);
        }
        assert_eq!(r.feed(true, 0.5, 0.4, t), None);
        assert_eq!(r.feed(false, 0.5, 0.4, t), None);
        assert_eq!(r.poll(t + Duration::from_secs(1)).unwrap().kind, Kind::Tap(1));
        // And a stroke that turns out to go the other way is learnt in its place.
        assert_eq!(r.feed(true, 0.5, 0.62, t), None);
        assert_eq!(r.feed(true, 0.5, 0.5, t).unwrap().kind, Kind::Up);
        assert_eq!(r.feed(false, 0.5, 0.5, t), None);
        assert_eq!(r.feed(true, 0.5, 0.62, t).unwrap().kind, Kind::Up);
        assert_eq!(r.feed(true, 0.5, 0.9, t), None);
        assert_eq!(r.feed(false, 0.5, 0.9, t), None);
        assert_eq!(r.feed(true, 0.5, 0.62, t).unwrap().kind, Kind::Down);
    }

    /// The JX-11's double tap as captured: down, up, down, up at one spot within 45 ms, each
    /// preceded by a hover report.
    #[test]
    fn the_rings_double_tap_is_one_gesture() {
        let mut r = Recognizer::new(0.06);
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(r.feed(true, 0.5, 0.4, t), None);
        assert_eq!(r.feed(false, 0.5, 0.4, t + ms(9)), None);
        assert_eq!(r.feed(true, 0.5, 0.4, t + ms(34)), None);
        assert_eq!(r.feed(false, 0.5, 0.4, t + ms(43)), None);
        assert_eq!(r.poll(t + ms(100)), None);
        let g = r.poll(t + ms(43) + TAP_SETTLE).unwrap();
        assert_eq!(g.kind, Kind::Tap(2));
        assert_eq!(g.kind.id(), "tap:2");
    }

    /// Reports captured from a real JX-11, run through the decoder and the recogniser.
    #[test]
    fn captured_reports_come_out_as_the_right_controls() {
        use crate::hid::{parse, Decoder, HidEvent};
        let desc = "050c0901a1018503150026800319002a8003751095018100c0050d0904a1018501050d0922a102094215002501750195018102093281020947810209517505950115002505810205010930750c9501550e653326e80381020931750c9501550e653326e8038102c0c0050c0901a101850209300940098209a009b509b609e909ea09e209cd0a83010a96010a23020a24020a2d020a2e021900290115002501750195108102c0";
        let unhex = |s: &str| -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() };
        let cases = [
            ("wheel one way", "0100f4c126 0107f4c126 0107f4e124 0107f40123 0107f42121 0107f4611d 0107f40100 0102f4611d 0100f4611d", vec!["swipe:up"]),
            ("wheel the other way", "0100f4e115 0107f4e115 0107f4c117 0107f4a119 0107f4811b 0107f4611d 0107f42121 0107f4014b 0100f42121", vec!["swipe:down"]),
            ("a side key", "01002c411f 01022c411f 01072c911f 010754411f 01077c911f 0107a4411f 010720931f 010220431f 010084431f", vec!["swipe:right"]),
            ("the other side key", "0100bc421f 0102bc421f 0107bc921f 010794421f 01076c921f 010744421f 0107c8901f 0102c8401f 010064401f", vec!["swipe:left"]),
            ("double tap", "0107f40119 0100f40119 0107f40119 0100f40119", vec!["tap:2"]),
            ("camera key twice", "03ea00 030000 03e900 030000", vec!["key:000c:00ea down", "key:000c:00ea up", "key:000c:00e9 down", "key:000c:00e9 up"]),
        ];
        for (what, reports, want) in cases {
            let mut dec = Decoder::new(parse(&unhex(desc)));
            let mut rec = Recognizer::new(0.06);
            let t = Instant::now();
            let mut got: Vec<String> = Vec::new();
            for r in reports.split(' ') {
                for ev in dec.feed(&unhex(r)) {
                    match ev {
                        HidEvent::Touch { tip, x, y, .. } => got.extend(rec.feed(tip, x, y, t).map(|g| g.kind.id())),
                        HidEvent::Key { usage, down } => got.push(format!("{} {}", crate::config::key_trigger(usage), if down { "down" } else { "up" })),
                        other => panic!("{what}: unexpected {other:?}"),
                    }
                }
            }
            got.extend(rec.poll(t + Duration::from_secs(1)).map(|g| g.kind.id()));
            assert_eq!(got, want, "{what}");
        }
    }

    /// A wheel notch as captured: hover at the start, six points up the screen, lift, hover.
    #[test]
    fn the_rings_wheel_notch_is_one_stroke() {
        let mut r = Recognizer::new(0.06);
        let t = Instant::now();
        let mut fired = Vec::new();
        fired.extend(r.feed(false, 0.5, 0.62, t));
        for y in [0.62, 0.59, 0.56, 0.53, 0.47, 0.0] {
            fired.extend(r.feed(true, 0.5, y, t));
        }
        fired.extend(r.feed(false, 0.5, 0.47, t));
        fired.extend(r.feed(false, 0.5, 0.47, t));
        fired.extend(r.poll(t + Duration::from_secs(1)));
        assert_eq!(fired.iter().map(|g| g.kind).collect::<Vec<_>>(), vec![Kind::Up]);
    }
}
