//! Draws the tray icon: a small headphone symbol on top, the battery number below.
//! Output is a square BGRA image with straight alpha.

use fontdue::{Font, FontSettings};

static BOLD: &[u8] = include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf");

pub struct Renderer {
    font: Font,
}

fn put(out: &mut [u8], size: usize, x: i32, y: i32, cov: u8, (r, g, b): (u8, u8, u8)) {
    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
        return;
    }
    let i = (y as usize * size + x as usize) * 4;
    if cov > out[i + 3] {
        out[i] = b;
        out[i + 1] = g;
        out[i + 2] = r;
        out[i + 3] = cov;
    }
}

impl Renderer {
    pub fn new() -> Self {
        Renderer { font: Font::from_bytes(BOLD, FontSettings::default()).expect("embedded font") }
    }

    fn tracking(px: f32) -> f32 {
        -0.04 * px
    }

    /// Ink width and digit height of `text` at `px`.
    fn measure(&self, text: &str, px: f32) -> (f32, f32) {
        let mut w = 0.0;
        let mut h: f32 = 0.0;
        let n = text.chars().count();
        for (i, c) in text.chars().enumerate() {
            let m = self.font.metrics(c, px);
            w += if i + 1 == n { (m.xmin + m.width as i32) as f32 } else { m.advance_width + Self::tracking(px) };
            h = h.max(m.height as f32);
        }
        (w, h)
    }

    /// Draws `text` as large as fits inside the band [top, top + band_h), centred.
    fn text(&self, out: &mut [u8], size: usize, text: &str, top: f32, band_h: f32, colour: (u8, u8, u8)) {
        let s = size as f32;
        let mut px = band_h * 1.6;
        while px > 4.0 {
            let (w, h) = self.measure(text, px);
            if w <= s && h <= band_h {
                break;
            }
            px -= 0.25;
        }
        let (w, _) = self.measure(text, px);
        let mut x = ((s - w) / 2.0).max(0.0);
        // Digits sit on the bottom edge, so the gap above them is exactly what the caller asked for.
        let baseline = (top + band_h).floor() as i32;
        for c in text.chars() {
            let (m, bmp) = self.font.rasterize(c, px);
            let gx = (x + m.xmin as f32).round() as i32;
            let gy = baseline - m.height as i32 - m.ymin;
            for row in 0..m.height {
                for col in 0..m.width {
                    put(out, size, gx + col as i32, gy + row as i32, bmp[row * m.width + col], colour);
                }
            }
            x += m.advance_width + Self::tracking(px);
        }
    }

    /// A headphone symbol (headband arc + two ear cups) in the band [0, band_h), 4x4 supersampled.
    fn headphones(out: &mut [u8], size: usize, band_h: f32, colour: (u8, u8, u8)) {
        let s = size as f32;
        let cx = s / 2.0;
        let r = band_h * 0.62; // headband radius
        let t = (s * 0.085).max(1.15); // headband thickness
        let cy = band_h * 0.12 + r; // arc centre; the arc is the upper half
        let cup_w = (s * 0.17).max(2.0);
        let cup_top = cy - band_h * 0.12;
        let cup_bot = band_h;
        let inside = |x: f32, y: f32| -> bool {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            let arc = y <= cy && (d - r).abs() <= t / 2.0;
            let cup = |c: f32| (x - c).abs() <= cup_w / 2.0 && y >= cup_top && y <= cup_bot;
            arc || cup(cx - r + t / 2.0 - cup_w / 2.0 + cup_w / 2.0) || cup(cx + r - t / 2.0)
        };
        let n = 4;
        for py in 0..(band_h.ceil() as i32 + 1) {
            for px in 0..size as i32 {
                let mut hits = 0;
                for sy in 0..n {
                    for sx in 0..n {
                        let x = px as f32 + (sx as f32 + 0.5) / n as f32;
                        let y = py as f32 + (sy as f32 + 0.5) / n as f32;
                        if inside(x, y) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    put(out, size, px, py, (hits * 255 / (n * n)) as u8, colour);
                }
            }
        }
    }

    /// Just the headphone symbol, filling the square (window icon).
    pub fn glyph(size: usize, colour: (u8, u8, u8)) -> Vec<u8> {
        let mut out = vec![0u8; size * size * 4];
        Self::headphones(&mut out, size, size as f32 * 0.86, colour);
        out
    }

    /// The app icon: green headphones centred on a square dark-grey tile (exe, window, Explorer).
    pub fn app_icon(size: usize) -> Vec<u8> {
        const TILE: (u8, u8, u8) = (0x1B, 0x1B, 0x1F);
        const GREEN: (u8, u8, u8) = (0x44, 0xD6, 0x2C);
        let mut out = Vec::with_capacity(size * size * 4);
        for _ in 0..size * size {
            out.extend_from_slice(&[TILE.2, TILE.1, TILE.0, 255]);
        }
        let inner = ((size as f32 * 0.78).round() as usize).max(8);
        let glyph = Self::glyph(inner, GREEN);
        let ox = (size - inner) / 2;
        let oy = ((size as f32 - inner as f32 * 0.86) / 2.0).round() as usize;
        for y in 0..inner {
            for x in 0..inner {
                let g = &glyph[(y * inner + x) * 4..][..4];
                let a = g[3] as u32;
                if a == 0 || y + oy >= size {
                    continue;
                }
                let o = &mut out[((y + oy) * size + x + ox) * 4..][..4];
                for c in 0..3 {
                    o[c] = ((g[c] as u32 * a + o[c] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
        out
    }

    /// The full tray icon.
    pub fn render(&self, text: &str, size: usize, colour: (u8, u8, u8), headphone_colour: (u8, u8, u8)) -> Vec<u8> {
        let s = size as f32;
        let mut out = vec![0u8; size * size * 4];
        let hp_h = (s * 0.36).round();
        Self::headphones(&mut out, size, hp_h, headphone_colour);
        let gap = (s * 0.1).round().max(2.0);
        self.text(&mut out, size, text, hp_h + gap, s - hp_h - gap, colour);
        out
    }
}
