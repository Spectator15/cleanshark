//! Settings window (egui). Matches the approved mockup: one page, EQ / MIC / POWER cards.

use crate::link::{self, Cmd, Full, Link};
use cleanshark::protocol::Set;
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Pos2, Rect,
    Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1F);
const CARD: Color32 = Color32::from_rgb(0x24, 0x24, 0x29);
const BORDER: Color32 = Color32::from_rgb(0x33, 0x33, 0x3A);
const CONTROL: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x34);
const HOVER: Color32 = Color32::from_rgb(0x38, 0x38, 0x3F);
const TRACK: Color32 = Color32::from_rgb(0x40, 0x40, 0x48);
const TEXT: Color32 = Color32::from_rgb(0xEE, 0xEE, 0xF0);
const TEXT2: Color32 = Color32::from_rgb(0xA6, 0xA6, 0xAE);
const TEXT3: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xD2);
const MUTED: Color32 = Color32::from_rgb(0x74, 0x74, 0x7C);
const ACCENT: Color32 = Color32::from_rgb(0x44, 0xD6, 0x2C);
/// Text and knobs on top of the green accent.
const INK: Color32 = Color32::from_rgb(0x10, 0x10, 0x12);
const AMBER: Color32 = Color32::from_rgb(0xF5, 0xA5, 0x24);
const ZERO_LINE: Color32 = Color32::from_rgb(0x56, 0x56, 0x60);
const COL_LINE: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x32);
const GRID: Color32 = Color32::from_rgb(0x38, 0x38, 0x40);

/// Highest onboard EQ boost that stays clean; above this the headset adds static.
const SAFE_BOOST_DB: i8 = 1;

const PRESETS: [(u8, &str); 5] = [(0xFF, "Custom"), (0x07, "Game"), (0x08, "Music"), (0x09, "Movie"), (0x00, "Flat")];
const BANDS: [&str; 10] = ["31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const BANDS_LONG: [&str; 10] = ["31 Hz", "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz"];
const SLEEP: [(u8, &str); 8] =
    [(0, "Never"), (5, "5 min"), (10, "10 min"), (15, "15 min"), (30, "30 min"), (45, "45 min"), (60, "1 hour"), (120, "2 hours")];
const LEDS: [&str; 4] = ["Off", "Link", "Battery", "Low only"];

/// Wording that depends on the system cleanshark runs on.
#[cfg(windows)]
const AUTOSTART_LABEL: &str = "Start with Windows";
#[cfg(not(windows))]
const AUTOSTART_LABEL: &str = "Start on login";
#[cfg(windows)]
const MIC_MISSING: &str = "Headset microphone not found in Windows";
#[cfg(not(windows))]
const MIC_MISSING: &str = "Headset microphone not found in Sound settings";

/// Factory curves for display only (from justik13's notes; the headset uses its own ROM values).
fn rom_curve(p: u8) -> [i8; 10] {
    match p {
        0x07 => [-8, -6, -4, -4, 3, 4, -3, -4, -4, -4],
        0x08 => [3, 2, 1, 0, 0, 0, 1, 2, 3, 2],
        0x09 => [4, 2, 0, -2, 0, 2, 4, 3, 2, 1],
        _ => [0; 10],
    }
}

/// Centre of a pixel: a 1 px line drawn here covers exactly one pixel row/column.
fn px(v: f32) -> f32 {
    v.floor() + 0.5
}

/// A rect on whole pixels, so 1 px inside strokes and fills have crisp edges.
fn snap(r: Rect) -> Rect {
    Rect::from_min_max(r.min.round(), r.max.round())
}

fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        let tweak = egui::epaint::text::FontTweak { hinting_override: Some(false), ..Default::default() };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes).tweak(tweak)));
    };
    add(&mut fonts, "sg-regular", include_bytes!("../assets/fonts/SpaceGrotesk-Regular.ttf"));
    add(&mut fonts, "sg-medium", include_bytes!("../assets/fonts/SpaceGrotesk-Medium.ttf"));
    add(&mut fonts, "sg-bold", include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf"));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "sg-regular".into());
    fonts.families.insert(FontFamily::Name("medium".into()), vec!["sg-medium".into(), "sg-regular".into()]);
    fonts.families.insert(FontFamily::Name("bold".into()), vec!["sg-bold".into(), "sg-regular".into()]);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    // Unhinted outlines with linear coverage: hinting snapped Space Grotesk's strokes to the
    // pixel grid and the dark-mode alpha curve hardened the edges, which looked chopped.
    v.text_options.font_hinting = false;
    v.text_options.alpha_from_coverage = egui::epaint::AlphaFromCoverage::Linear;
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.extreme_bg_color = CONTROL;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0_f32, INK);
    for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
        w.bg_fill = CONTROL;
        w.weak_bg_fill = CONTROL;
        w.bg_stroke = Stroke::new(1.0_f32, HOVER);
        w.corner_radius = CornerRadius::ZERO;
        w.fg_stroke = Stroke::new(1.0_f32, TEXT);
    }
    for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = HOVER;
        w.weak_bg_fill = HOVER;
        w.bg_stroke = Stroke::new(1.0_f32, HOVER);
        w.corner_radius = CornerRadius::ZERO;
        w.fg_stroke = Stroke::new(1.0_f32, TEXT);
        w.expansion = 0.0;
    }
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = vec2(8.0, 12.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, regular(13.0));
        s.text_styles.insert(egui::TextStyle::Button, regular(12.0));
    });
}

pub struct App {
    titlebar_done: bool,
    /// This window's HWND (for owning the file dialog), 0 until found.
    hwnd: usize,
    link: Link,
    mic: crate::mic::Mic,
    /// Shown while dragging the mic slider, so the number follows the finger before Windows confirms.
    mic_drag: Option<u8>,
    curve: [i8; 10],
    /// Curve as first read when the window opened; Revert goes back to it.
    original: Option<[i8; 10]>,
    selected: Option<usize>,
    dragging: bool,
    pending_curve: Option<Instant>,
    last_sent_curve: Option<[i8; 10]>,
    autostart: bool,
    /// Short message under the EQ after Copy/Import: (text, is_error, show until).
    notice: Option<(String, bool, Instant)>,
    /// A dropped Synapse file with several curves: (file name, curves) awaiting a pick.
    choices: Option<(String, Vec<cleanshark::synapse_import::NamedCurve>)>,
}

impl App {
    fn new(ctx: egui::Context) -> Self {
        setup_style(&ctx);
        App {
            titlebar_done: false,
            hwnd: 0,
            link: link::start(ctx.clone()),
            mic: crate::mic::start(ctx.clone()),
            mic_drag: None,
            curve: [0; 10],
            original: None,
            selected: None,
            dragging: false,
            pending_curve: None,
            last_sent_curve: None,
            notice: None,
            choices: None,
            autostart: crate::autostart::enabled(),
        }
    }

    fn send(&self, s: Set) {
        let _ = self.link.tx.send(Cmd::Set(s));
    }

    fn say(&mut self, text: &str, error: bool) {
        self.notice = Some((text.to_string(), error, Instant::now() + Duration::from_secs(4)));
    }

    /// Writes an imported curve to the headset's Custom slot (selecting Custom).
    fn import_curve(&mut self, imp: &cleanshark::eqtext::Imported, from: &str) {
        self.curve = imp.curve;
        self.selected = None;
        self.pending_curve = Some(Instant::now());
        match imp.note() {
            // Limited values are worth a second look, so show them in amber.
            Some(note) => self.say(&format!("Imported {from} into Custom ({note})"), true),
            None => self.say(&format!("Imported {from} into Custom"), false),
        }
    }

    fn import(&mut self, text: &str, from: &str) {
        match cleanshark::eqtext::parse(text) {
            Ok(imp) => self.import_curve(&imp, &format!("from {from}")),
            Err(e) => self.say(&format!("Not imported: {e}"), true),
        }
    }

    /// Curve files dropped on the window.
    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(path) = dropped.first() {
            self.import_path(path);
        }
    }

    /// Imports a cleanshark text curve or a Synapse profile export from a file.
    fn import_path(&mut self, path: &std::path::Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let bytes = match std::fs::metadata(path) {
            Ok(m) if m.len() <= 4 * 1024 * 1024 => std::fs::read(path).ok(),
            _ => None,
        };
        let Some(bytes) = bytes else {
            self.say(&format!("{name} is not an EQ curve file"), true);
            return;
        };
        if cleanshark::synapse_import::is_zip(&bytes) {
            match cleanshark::synapse_import::read(&bytes) {
                Ok(list) if list.len() == 1 => self.import_curve(&list[0].imported, &format!("Synapse \"{}\"", list[0].name)),
                Ok(list) => self.choices = Some((name, list)),
                Err(e) => self.say(&format!("Not imported: {e}"), true),
            }
        } else {
            match String::from_utf8(bytes) {
                Ok(text) => self.import(&text, &name),
                Err(_) => self.say(&format!("{name} is not an EQ curve file"), true),
            }
        }
    }

    /// Picker for Synapse files that hold several curves.
    fn choices_modal(&mut self, ctx: &egui::Context) {
        let Some((file, list)) = self.choices.clone() else { return };
        let mut pick = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("synapse_pick"))
            .frame(Frame::new().fill(CARD).stroke(Stroke::new(1.0_f32, BORDER)).corner_radius(CornerRadius::ZERO).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("IMPORT FROM SYNAPSE").font(medium(11.0)).color(TEXT2).extra_letter_spacing(1.1));
                ui.label(RichText::new(format!("{} curves in {file}. Pick one for Custom.", list.len())).font(regular(12.0)).color(TEXT2));
                ui.add_space(4.0);
                for (i, c) in list.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                    let rect = snap(rect);
                    let p = ui.painter();
                    p.rect_filled(rect, CornerRadius::ZERO, if resp.hovered() { HOVER } else { CONTROL });
                    p.text(pos2(rect.left() + 12.0, rect.top() + 15.0), Align2::LEFT_CENTER, &c.name, medium(13.0), TEXT);
                    if c.active {
                        let w = p.layout_no_wrap(c.name.clone(), medium(13.0), TEXT).size().x;
                        p.text(pos2(rect.left() + 22.0 + w, rect.top() + 15.0), Align2::LEFT_CENTER, "in use", medium(11.0), ACCENT);
                    }
                    let values: Vec<String> = c.imported.curve.iter().map(|v| format!("{v:+}")).collect();
                    let line = match c.imported.note() {
                        Some(n) => format!("{}    {n}", values.join(" ")),
                        None => values.join(" "),
                    };
                    let colour = if c.imported.limited.is_empty() { TEXT2 } else { AMBER };
                    p.text(pos2(rect.left() + 12.0, rect.top() + 32.0), Align2::LEFT_CENTER, line, regular(11.0), colour);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        pick = Some(i);
                    }
                }
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = egui::Button::new(RichText::new("Cancel").font(medium(12.0)).color(TEXT))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, HOVER))
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(vec2(0.0, 30.0));
                    if ui.add(cancel).clicked() {
                        close = true;
                    }
                });
            });
        if modal.should_close() {
            close = true;
        }
        if let Some(i) = pick {
            let c = &list[i];
            self.import_curve(&c.imported, &format!("Synapse \"{}\"", c.name));
            close = true;
        }
        if close {
            self.choices = None;
        }
    }
}

fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin { left: 20, right: 20, top: 18, bottom: 18 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title.to_uppercase()).font(medium(11.0)).color(TEXT2).extra_letter_spacing(1.1));
            ui.add_space(2.0);
            add(ui);
        });
}

/// A row of equal buttons; the active one is solid green. Returns the clicked index.
fn segmented(ui: &mut Ui, labels: &[&str], active: Option<usize>, height: f32, gap: f32, size: f32) -> Option<usize> {
    let w = ui.available_width();
    let n = labels.len() as f32;
    let bw = (w - gap * (n - 1.0)) / n;
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let r = snap(Rect::from_min_size(pos2(rect.left() + i as f32 * (bw + gap), rect.top()), vec2(bw, height)));
        let resp = ui.interact(r, ui.id().with(("seg", label, i)), Sense::click());
        let on = active == Some(i);
        let fill = if on { ACCENT } else if resp.hovered() { HOVER } else { CONTROL };
        ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
        let (font, colour) = if on { (bold(size), INK) } else { (medium(size), TEXT) };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, font, colour);
        if resp.clicked() {
            clicked = Some(i);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

fn toggle(ui: &mut Ui, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let rect = snap(rect);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, if on { ACCENT } else { TRACK });
    let x = if on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    let knob = Rect::from_center_size(pos2(x, rect.center().y).round(), vec2(12.0, 12.0));
    p.rect_filled(knob, CornerRadius::ZERO, if on { INK } else { TEXT2 });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Thin slider: 4 px track, green fill, 14 px thumb. Returns (response, new value if changed).
fn slider(ui: &mut Ui, value: u8, max: u8, enabled: bool, width: f32) -> (Response, Option<u8>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let pad = 7.0;
    let (x0, x1) = (rect.left() + pad, rect.right() - pad);
    let mut new = None;
    if enabled {
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.dragged() || resp.clicked() {
                let t = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                let v = (t * max as f32).round() as u8;
                if v != value {
                    new = Some(v);
                }
            }
        }
    }
    let v = new.unwrap_or(value);
    let x = x0 + (x1 - x0) * v as f32 / max as f32;
    let cy = rect.center().y.round();
    let p = ui.painter();
    let track = snap(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x1, cy + 2.0)));
    p.rect_filled(track, CornerRadius::ZERO, if enabled { TRACK } else { Color32::from_rgb(0x22, 0x22, 0x25) });
    if enabled {
        p.rect_filled(snap(Rect::from_min_max(track.min, pos2(x, track.max.y))), CornerRadius::ZERO, ACCENT);
    }
    let thumb = Rect::from_center_size(pos2(x.round(), cy), vec2(12.0, 12.0));
    p.rect_filled(thumb, CornerRadius::ZERO, if enabled { TEXT } else { Color32::from_rgb(0x4A, 0x4A, 0x50) });
    (if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }, new)
}

fn catmull(points: &[Pos2]) -> Vec<Pos2> {
    let mut out = Vec::new();
    for i in 0..points.len() - 1 {
        let p0 = if i == 0 { points[0] } else { points[i - 1] };
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = if i + 2 < points.len() { points[i + 2] } else { p2 };
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        for s in 0..16 {
            let t = s as f32 / 16.0;
            let u = 1.0 - t;
            let p = p1.to_vec2() * (u * u * u)
                + c1.to_vec2() * (3.0 * u * u * t)
                + c2.to_vec2() * (3.0 * u * t * t)
                + p2.to_vec2() * (t * t * t);
            out.push(p.to_pos2());
        }
    }
    out.push(*points.last().unwrap());
    out
}

impl App {
    fn header(&self, ui: &mut Ui, st: &Full) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new("BlackShark V2 HyperSpeed").font(bold(16.0)));
                let conn = if !st.receiver {
                    "Receiver not plugged in"
                } else if !st.online {
                    "Headset off or out of range"
                } else if st.wired {
                    "USB-C cable"
                } else {
                    "2.4 GHz receiver"
                };
                ui.label(RichText::new(conn).font(regular(12.0)).color(TEXT2));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let off = !st.receiver || !st.online;
                let colour = if off {
                    TEXT2
                } else if st.battery.is_some_and(|b| b <= 15) && !st.charging {
                    AMBER
                } else {
                    ACCENT
                };
                let label = match (off, st.battery) {
                    (true, _) => "Off".to_string(),
                    (false, Some(b)) if st.charging => format!("{b}%  charging"),
                    (false, Some(b)) => format!("{b}%"),
                    (false, None) => "?".into(),
                };
                let galley = ui.painter().layout_no_wrap(label, bold(13.0), colour);
                let w = 12.0 + 18.0 + 8.0 + galley.size().x + 12.0;
                let (rect, _) = ui.allocate_exact_size(vec2(w.round(), 28.0), Sense::hover());
                let rect = snap(rect);
                let p = ui.painter();
                p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0_f32, colour), StrokeKind::Inside);
                // Battery glyph.
                let b = snap(Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 5.0), vec2(16.0, 10.0)));
                p.rect_stroke(b, CornerRadius::ZERO, Stroke::new(1.0_f32, colour), StrokeKind::Inside);
                p.rect_filled(Rect::from_min_size(pos2(b.right() + 1.0, b.center().y - 2.0), vec2(2.0, 4.0)), CornerRadius::ZERO, colour);
                if let (false, Some(level)) = (off, st.battery) {
                    let fw = (12.0 * level as f32 / 100.0).round().max(1.0);
                    p.rect_filled(Rect::from_min_size(b.min + vec2(2.0, 2.0), vec2(fw, 6.0)), CornerRadius::ZERO, colour);
                }
                p.galley(pos2(rect.left() + 12.0 + 18.0 + 8.0, rect.center().y - galley.size().y / 2.0).round(), galley, colour);
            });
        });
    }

    fn eq_card(&mut self, ui: &mut Ui, st: &Full) {
        let preset = st.preset;
        let editable = preset == Some(0xFF) && st.online;
        card(ui, "Equalizer", |ui| {
            ui.add_space(4.0);
            let labels: Vec<&str> = PRESETS.iter().map(|(_, n)| *n).collect();
            let active = PRESETS.iter().position(|(v, _)| Some(*v) == preset);
            if let Some(i) = segmented(ui, &labels, active, 34.0, 6.0, 13.0) {
                self.send(Set::Preset(PRESETS[i].0));
                self.selected = None;
            }
            ui.add_space(6.0);

            // The curve.
            let shown = if preset == Some(0xFF) { self.curve } else { preset.map(rom_curve).unwrap_or([0; 10]) };
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 176.0), if editable { Sense::click_and_drag() } else { Sense::hover() });
            let col_w = (w - 48.0) / 9.0;
            let x = |i: usize| (rect.left() + 24.0 + col_w * i as f32).round();
            let y = |db: f32| (rect.top() + 8.0 + (6.0 - db) * 10.4).round();
            let p = ui.painter().clone();
            for i in 0..10 {
                p.line_segment([pos2(px(x(i)), y(6.0)), pos2(px(x(i)), y(-9.0))], Stroke::new(1.0_f32, COL_LINE));
            }
            for (db, colour) in [(6.0, GRID), (-6.0, GRID), (0.0, ZERO_LINE)] {
                p.line_segment([pos2(rect.left() + 18.0, px(y(db))), pos2(rect.right() - 18.0, px(y(db)))], Stroke::new(1.0_f32, colour));
            }
            for (db, label) in [(6.0, "+6"), (0.0, "0"), (-6.0, "-6")] {
                p.text(pos2(rect.left() + 8.0, y(db)), Align2::CENTER_CENTER, label, regular(10.0), TEXT2);
            }

            // Editing: pick the nearest band on press, then follow the pointer vertically.
            if editable {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if resp.drag_started() || resp.clicked() || (resp.dragged() && self.selected.is_none()) {
                        let i = (((pos.x - rect.left() - 24.0) / col_w).round() as i32).clamp(0, 9) as usize;
                        self.selected = Some(i);
                    }
                    if let (Some(i), true) = (self.selected, resp.dragged() || resp.clicked()) {
                        let db = (6.0 - (pos.y - rect.top() - 8.0) / 10.4).round().clamp(-9.0, 6.0) as i8;
                        if db != self.curve[i] {
                            self.curve[i] = db;
                            self.pending_curve = Some(Instant::now() + Duration::from_millis(300));
                        }
                    }
                    self.dragging = resp.dragged();
                }
                if resp.drag_stopped() || resp.clicked() {
                    self.dragging = false;
                    if self.pending_curve.is_some() {
                        self.pending_curve = Some(Instant::now());
                    }
                }
                // Keyboard: arrows move between bands and nudge by 1 dB.
                if resp.has_focus() || resp.hovered() {
                    let (l, r, u, d) = ui.input(|i| {
                        (
                            i.key_pressed(egui::Key::ArrowLeft),
                            i.key_pressed(egui::Key::ArrowRight),
                            i.key_pressed(egui::Key::ArrowUp),
                            i.key_pressed(egui::Key::ArrowDown),
                        )
                    });
                    let i = self.selected.unwrap_or(0);
                    if l {
                        self.selected = Some(i.saturating_sub(1));
                    }
                    if r {
                        self.selected = Some((i + 1).min(9));
                    }
                    if u || d {
                        let nv = (self.curve[i] + if u { 1 } else { -1 }).clamp(-9, 6);
                        if nv != self.curve[i] {
                            self.curve[i] = nv;
                            self.selected = Some(i);
                            self.pending_curve = Some(Instant::now() + Duration::from_millis(400));
                        }
                    }
                }
            }

            let points: Vec<Pos2> = shown.iter().enumerate().map(|(i, &db)| pos2(x(i), y(db as f32))).collect();
            let line_colour = if preset == Some(0xFF) { ACCENT } else { TEXT2 };
            p.add(Shape::line(catmull(&points), Stroke::new(2.0_f32, line_colour)));
            if editable {
                for (i, pt) in points.iter().enumerate() {
                    let on = self.selected == Some(i);
                    // Filled disc + inner disc instead of a stroked ring: same 2 px ring width as the curve, no half-pixel blur.
                    p.rect_filled(Rect::from_center_size(*pt, vec2(10.0, 10.0)), CornerRadius::ZERO, ACCENT);
                    if !on {
                        p.rect_filled(Rect::from_center_size(*pt, vec2(6.0, 6.0)), CornerRadius::ZERO, CARD);
                    }
                }
                if let Some(i) = self.selected {
                    let v = self.curve[i];
                    let text = format!("{}   {}{} dB", BANDS_LONG[i], if v > 0 { "+" } else { "" }, v);
                    let pt = points[i];
                    let above = pt.y - rect.top() > 36.0;
                    let tip = Rect::from_center_size(
                        pos2(pt.x.clamp(rect.left() + 48.0, rect.right() - 48.0), if above { pt.y - 22.0 } else { pt.y + 26.0 }),
                        vec2(96.0, 22.0),
                    );
                    let tip = snap(tip);
                    p.rect_filled(tip, CornerRadius::ZERO, TEXT);
                    p.text(tip.center(), Align2::CENTER_CENTER, text, bold(11.0), INK);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
            }

            // Band labels.
            let (lrect, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
            for (i, b) in BANDS.iter().enumerate() {
                ui.painter().text(pos2(x(i), lrect.center().y), Align2::CENTER_CENTER, *b, regular(11.0), TEXT2);
            }
            ui.add_space(2.0);

            // Caption on its own full-width line, so long import messages never run under the buttons.
            let changed = self.original.is_some_and(|o| o != self.curve);
            let notice = self.notice.as_ref().filter(|(_, _, until)| Instant::now() < *until);
            let hot = self.curve.iter().any(|&db| db > SAFE_BOOST_DB);
            let (caption, colour) = match (notice, preset) {
                (Some((text, err, _)), _) => (text.clone(), if *err { AMBER } else { ACCENT }),
                (None, Some(0xFF)) if hot => ("Boosts above +1 dB can make this headset hiss. Use the volume for loudness.".into(), AMBER),
                (None, Some(0xFF)) if changed => ("Edited, saved to the headset as you go".into(), TEXT2),
                (None, Some(0xFF)) => ("Custom curve, stored on the headset".into(), TEXT2),
                (None, Some(0x00)) => ("No EQ applied".into(), TEXT2),
                (None, _) => ("Factory curve, built into the headset".into(), TEXT2),
            };
            ui.add(egui::Label::new(RichText::new(caption).font(regular(12.0)).color(colour)).wrap());
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = |label: &str, enabled: bool| {
                        egui::Button::new(RichText::new(label).font(medium(12.0)).color(if enabled { TEXT } else { MUTED }))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0_f32, HOVER))
                            .corner_radius(CornerRadius::ZERO)
                            .min_size(vec2(0.0, 30.0))
                    };
                    let can_revert = preset == Some(0xFF) && changed;
                    if ui.add_enabled(can_revert, button("Revert", can_revert)).on_hover_text("Undo edits made since the window opened").clicked() {
                        if let Some(o) = self.original {
                            self.curve = o;
                            self.selected = None;
                            self.pending_curve = Some(Instant::now());
                        }
                    }
                    let can_copy = preset == Some(0xFF);
                    if ui.add_enabled(can_copy, button("Copy", can_copy)).on_hover_text("Copy the Custom curve as text to share").clicked() {
                        let ok = crate::clipboard::write(&cleanshark::eqtext::format(&self.curve));
                        self.say(if ok { "Copied, paste it anywhere to share" } else { "Could not use the clipboard" }, !ok);
                    }
                    if ui.add(button("Paste", true)).on_hover_text("Import a curve copied as text").clicked() {
                        match crate::clipboard::read() {
                            Some(text) => self.import(&text, "clipboard"),
                            None => self.say("Clipboard is empty", true),
                        }
                    }
                    if ui.add(button("Import", true)).on_hover_text("Open a curve file or a Synapse profile (.synapse3). You can also drop one on this window.").clicked() {
                        if let Some(path) = crate::filepicker::open(self.hwnd) {
                            self.import_path(&path);
                        }
                    }
                });
            });
        });
    }

    fn mic_card(&mut self, ui: &mut Ui) {
        let vol = *self.mic.volume.lock().unwrap();
        card(ui, "Mic", |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                let (lr, _) = ui.allocate_exact_size(vec2(96.0, 20.0), Sense::hover());
                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, "Volume", regular(13.0), TEXT);
                let w = ui.available_width() - 36.0;
                let shown = self.mic_drag.or(vol).unwrap_or(0);
                let (resp, new) = slider(ui, shown, 100, vol.is_some(), w);
                if let Some(v) = new {
                    // Windows applies this instantly and locally, so it is safe to send while dragging.
                    self.mic_drag = Some(v);
                    let _ = self.mic.tx.send(v);
                }
                if resp.drag_stopped() || (resp.clicked() && new.is_none()) {
                    self.mic_drag = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if vol.is_some() { shown.to_string() } else { "--".into() };
                    ui.label(RichText::new(text).font(regular(13.0)).color(if vol.is_some() { TEXT3 } else { MUTED }));
                });
            });
            if vol.is_none() {
                ui.label(RichText::new(MIC_MISSING).font(regular(12.0)).color(TEXT2));
            }
        });
    }

    fn power_card(&mut self, ui: &mut Ui, st: &Full) {
        card(ui, "Power", |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.set_height(30.0);
                ui.label(RichText::new("Sleep after").font(regular(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cur = st.sleep.unwrap_or(0);
                    let label = SLEEP.iter().find(|(m, _)| *m == cur).map(|(_, l)| l.to_string()).unwrap_or(format!("{cur} min"));
                    egui::ComboBox::from_id_salt("sleep")
                        .selected_text(RichText::new(label).font(regular(12.0)))
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for (m, l) in SLEEP {
                                if ui.selectable_label(cur == m, RichText::new(l).font(regular(12.0))).clicked() && cur != m {
                                    self.send(Set::SleepMinutes(m));
                                }
                            }
                        });
                });
            });
            if !st.wired {
                ui.horizontal(|ui| {
                    ui.set_height(34.0);
                    ui.label(RichText::new("Receiver light").font(regular(13.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Frame::new().fill(CONTROL).corner_radius(CornerRadius::ZERO).inner_margin(Margin::same(2)).show(ui, |ui| {
                            ui.set_width(268.0);
                            let active = st.led.map(|l| l as usize);
                            if let Some(i) = segmented(ui, &LEDS, active, 28.0, 4.0, 12.0) {
                                self.send(Set::ReceiverLed(i as u8));
                            }
                        });
                    });
                });
            }
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.label(RichText::new(AUTOSTART_LABEL).font(regular(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toggle(ui, self.autostart).clicked() {
                        self.autostart = !self.autostart;
                        crate::autostart::set(self.autostart);
                    }
                });
            });
        });
    }
}

impl App {
    fn logic(&mut self, ctx: &egui::Context) {
        let st = self.link.state.lock().unwrap().clone();
        // Keep the local curve in sync with the headset unless the user is editing it.
        if let Some(c) = st.curve {
            if self.original.is_none() {
                self.original = Some(c);
            }
            if !self.dragging && self.pending_curve.is_none() && self.last_sent_curve.is_none_or(|s| s == c) {
                self.curve = c;
                self.last_sent_curve = None;
            }
        }
        if let Some(due) = self.pending_curve {
            if !self.dragging && Instant::now() >= due {
                let _ = self.link.tx.send(Cmd::Curve(self.curve));
                self.last_sent_curve = Some(self.curve);
                self.pending_curve = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }

}

impl egui_software_backend::App for App {
    fn ui(&mut self, ui: &mut Ui, _backend: &mut egui_software_backend::SoftwareBackend) {
        let ctx = ui.ctx().clone();
        self.handle_drops(&ctx);
        self.choices_modal(&ctx);
        if self.notice.as_ref().is_some_and(|(_, _, until)| Instant::now() < *until) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if !self.titlebar_done {
            if let Some(h) = match_titlebar() {
                self.hwnd = h;
                self.titlebar_done = true;
            }
        }
        self.logic(&ctx);
        let st = self.link.state.lock().unwrap().clone();
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 20, right: 20, top: 14, bottom: 20 }))
            .show_inside(ui, |ui| {
                self.header(ui, &st);
                if st.synapse {
                    ui.label(
                        RichText::new("Razer Synapse is running. It turns the headset EQ off and fights these settings; quit it from the tray.")
                            .font(regular(12.0))
                            .color(AMBER),
                    );
                }
                if let Some(e) = &st.error {
                    ui.label(RichText::new(format!("Could not apply that: {e}")).font(regular(12.0)).color(AMBER));
                }
                if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
                    ui.label(RichText::new("Drop an EQ curve or Synapse profile to import it into Custom").font(regular(12.0)).color(ACCENT));
                }
                let usable = st.receiver && st.online;
                ui.scope(|ui| {
                    if !usable {
                        ui.disable();
                        ui.set_opacity(0.4);
                    }
                    self.eq_card(ui, &st);
                    self.mic_card(ui);
                    self.power_card(ui, &st);
                });
            });
        // Battery and button changes arrive via the link thread, which requests repaints itself.
    }
}

/// On Linux the compositor (KWin, Mutter) draws the title bar from the desktop theme; nothing to do.
#[cfg(not(windows))]
fn match_titlebar() -> Option<usize> {
    Some(0)
}

/// Paints the Windows 11 title bar in the window's grey so it does not look like a black strip.
/// Returns the window's HWND once found (older Windows ignores the attribute; that is fine).
#[cfg(windows)]
fn match_titlebar() -> Option<usize> {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let title = crate::tray::wide("cleanshark");
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            return None;
        }
        let bgr = |c: Color32| (c.b() as u32) << 16 | (c.g() as u32) << 8 | c.r() as u32;
        let caption = bgr(BG);
        let text = bgr(TEXT2);
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, (&caption as *const u32).cast(), 4);
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, (&text as *const u32).cast(), 4);
        let square: u32 = 1; // DWMWCP_DONOTROUND
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&square as *const u32).cast(), 4);
        Some(hwnd as usize)
    }
}

pub fn run() {
    let px = crate::icon::Renderer::app_icon(64);
    // icon.rs draws BGRA; the window icon wants RGBA.
    let mut rgba = px;
    for c in rgba.chunks_exact_mut(4) {
        c.swap(0, 2);
    }
    let icon = egui::IconData { rgba, width: 64, height: 64 };
    let viewport = egui::ViewportBuilder::default()
        .with_title("cleanshark")
        // Wayland: lets the desktop match the window to cleanshark.desktop (icon, taskbar name).
        .with_app_id("cleanshark")
        .with_inner_size([560.0, 806.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_drag_and_drop(true)
        .with_icon(Arc::new(icon));
    let mut settings = egui_software_backend::SoftwareBackendAppConfiguration::new().viewport_builder(viewport);
    // The fast paths sample text without filtering and drop egui's anti-aliasing feather,
    // which made text jagged and round corners stair-stepped. Quality matters more here.
    settings.allow_raster_opt = false;
    settings.convert_tris_to_rects = false;
    if let Err(e) = egui_software_backend::run_app_with_software_backend(settings, App::new) {
        crate::log::line(&format!("window failed: {e:?}"));
    }
}
