//! Renders tray icon previews as raw BGRA files: `cargo run --example icon_preview -- <out_dir>`.

#[path = "../src/icon.rs"]
mod icon;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let r = icon::Renderer::new();
    let cases = [("72", (0xFF, 0xFF, 0xFF)), ("100", (0xFF, 0xFF, 0xFF)), ("14", (0xF5, 0xA5, 0x24)), ("72", (0x44, 0xD6, 0x2C)), ("--", (0x8A, 0x8A, 0x90))];
    for size in [16usize, 20, 24, 32] {
        for (i, (text, colour)) in cases.iter().enumerate() {
            let hp = if *colour == (0x8A, 0x8A, 0x90) { *colour } else { (0x44, 0xD6, 0x2C) };
            let px = r.render(text, size, *colour, hp);
            std::fs::write(format!("{out}/icon_{size}_{i}.raw"), px).unwrap();
        }
    }
}
