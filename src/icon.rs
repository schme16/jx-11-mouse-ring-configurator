//! The app's picture, drawn in code so the tray, the window and every size share one definition:
//! a ring seen from the front with its control on top.

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// Ring connected and mapped.
    Live,
    /// Ring asleep or away.
    Away,
    Paused,
    /// Something needs attention.
    Trouble,
}

fn colors(tone: Tone) -> ([f32; 3], [f32; 3]) {
    match tone {
        Tone::Live => ([0.957, 0.937, 0.902], [0.310, 0.820, 0.647]),
        Tone::Away => ([0.702, 0.667, 0.769], [0.482, 0.455, 0.561]),
        Tone::Paused => ([0.957, 0.937, 0.902], [1.0, 0.788, 0.290]),
        Tone::Trouble => ([0.957, 0.937, 0.902], [1.0, 0.482, 0.482]),
    }
}

/// Coverage of the band (0) or the control (1) at a point in the unit square.
fn shape(x: f32, y: f32) -> (bool, bool) {
    let (cx, cy) = (0.5, 0.58);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let band = d <= 0.36 && d >= 0.235;
    // The control: a rounded bar sitting on top of the band.
    let (bx, by, hw, hh, r) = (0.5, 0.2, 0.2, 0.085, 0.085);
    let qx = ((x - bx).abs() - (hw - r)).max(0.0);
    let qy = ((y - by).abs() - (hh - r)).max(0.0);
    let control = (qx * qx + qy * qy).sqrt() <= r;
    (band && !control, control)
}

/// Straight RGBA pixels, size by size.
pub fn rgba(size: u32, tone: Tone) -> Vec<u8> {
    let (band_c, control_c) = colors(tone);
    let n = 4;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut band, mut control) = (0u32, 0u32);
            for sy in 0..n {
                for sx in 0..n {
                    let x = (px as f32 + (sx as f32 + 0.5) / n as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / n as f32) / size as f32;
                    let (b, c) = shape(x, y);
                    band += b as u32;
                    control += c as u32;
                }
            }
            let total = (band + control) as f32;
            if total == 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            for i in 0..3 {
                let v = (band_c[i] * band as f32 + control_c[i] * control as f32) / total;
                out.push((v * 255.0).round() as u8);
            }
            out.push((total / (n * n) as f32 * 255.0).round() as u8);
        }
    }
    out
}

/// The same picture in the byte order tray icons use (ARGB).
pub fn argb(size: u32, tone: Tone) -> Vec<u8> {
    let mut px = rgba(size, tone);
    for p in px.chunks_exact_mut(4) {
        p.rotate_right(1);
    }
    px
}
