//! Writes assets/cleanshark.ico from the same drawing code the app uses.
//! `cargo run --example make_icon` (run after changing the icon design).

#[path = "../src/icon.rs"]
mod icon;

const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&s| bmp_entry(&icon::Renderer::app_icon(s), s)).collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]); // reserved, type 1 = icon
    ico.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len();
    for (&s, img) in SIZES.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in &images {
        ico.extend_from_slice(img);
    }
    std::fs::write("assets/cleanshark.ico", &ico).expect("write icon");
    println!("assets/cleanshark.ico: {} bytes, sizes {SIZES:?}", ico.len());
}

/// One 32-bit icon image: BITMAPINFOHEADER (double height), bottom-up BGRA, empty AND mask.
fn bmp_entry(bgra: &[u8], s: usize) -> Vec<u8> {
    let mask_row = s.div_ceil(32) * 4;
    let mut v = Vec::new();
    v.extend_from_slice(&40u32.to_le_bytes());
    v.extend_from_slice(&(s as i32).to_le_bytes());
    v.extend_from_slice(&((s * 2) as i32).to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(&[0; 4]); // BI_RGB
    v.extend_from_slice(&((s * s * 4 + mask_row * s) as u32).to_le_bytes());
    v.extend_from_slice(&[0; 16]); // resolution + palette fields
    for row in (0..s).rev() {
        v.extend_from_slice(&bgra[row * s * 4..(row + 1) * s * 4]);
    }
    v.extend(std::iter::repeat_n(0u8, mask_row * s));
    v
}
