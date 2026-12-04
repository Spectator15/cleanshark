//! Linux tray icon: a freedesktop StatusNotifierItem (KDE Plasma, and GNOME with the AppIndicator
//! extension). Same icon, tooltip and menu as the Windows tray; the worker thread does all HID work.

use crate::icon::Renderer;
use crate::worker::{self, Cmd, Shared, Status};
use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{Icon, MenuItem, ToolTip};
use std::sync::mpsc::{self, Sender};

const LOW_BATTERY: u8 = 15;
const LOW_RESET: u8 = 20;
/// Sizes handed to the panel; it picks the closest one, so the digits stay sharp at any scale.
const SIZES: [usize; 5] = [22, 24, 32, 48, 64];

const PRESETS: [(u8, &str); 5] = [(0xFF, "Custom"), (0x07, "Game"), (0x08, "Music"), (0x09, "Movie"), (0x00, "Flat")];

pub fn preset_label(p: Option<u8>) -> &'static str {
    PRESETS.iter().find(|(v, _)| Some(*v) == p).map(|(_, n)| *n).unwrap_or("unknown EQ")
}

fn open_window() {
    if let Ok(exe) = std::env::current_exe() {
        if let Err(e) = std::process::Command::new(exe).arg("--window").spawn() {
            crate::log::line(&format!("could not open window: {e}"));
        }
    }
}

/// Plasma's panel follows the colour scheme; read its window background to choose dark or light digits.
fn light_panel() -> bool {
    let Some(home) = std::env::var_os("HOME") else { return false };
    let path = std::path::Path::new(&home).join(".config/kdeglobals");
    let Ok(text) = std::fs::read_to_string(path) else { return false };
    let mut in_window = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_window = line == "[Colors:Window]";
        } else if in_window {
            if let Some(v) = line.strip_prefix("BackgroundNormal=") {
                let rgb: Vec<f32> = v.split(',').filter_map(|c| c.trim().parse().ok()).collect();
                if let [r, g, b, ..] = rgb[..] {
                    return 0.2126 * r + 0.7152 * g + 0.0722 * b > 140.0;
                }
            }
        }
    }
    false
}

type Rgb = (u8, u8, u8);
const GREY: Rgb = (0x8A, 0x8A, 0x90);

/// Text, number colour and headphone colour. Number: white normal, green charging, amber low.
fn look(st: &Status, light: bool) -> (String, Rgb, Rgb) {
    let green = if light { (0x1E, 0x8E, 0x12) } else { (0x44, 0xD6, 0x2C) };
    let text = match st.battery {
        Some(b) if st.receiver => b.to_string(),
        _ => "--".into(),
    };
    let number = if !st.receiver || !st.online {
        GREY
    } else if st.charging {
        green
    } else if st.battery.is_some_and(|b| b <= LOW_BATTERY) {
        if light { (0xB8, 0x6E, 0x00) } else { (0xF5, 0xA5, 0x24) }
    } else if light {
        (0x1A, 0x1A, 0x1A)
    } else {
        (0xFF, 0xFF, 0xFF)
    };
    let headphones = if st.receiver && st.online { green } else { GREY };
    (text, number, headphones)
}

fn status_line(st: &Status) -> String {
    if !st.receiver {
        return "Receiver not plugged in".into();
    }
    if !st.online {
        return match st.battery {
            Some(b) => format!("Headset off (last seen {b}%)"),
            None => "Headset off".into(),
        };
    }
    let batt = st.battery.map(|b| format!("{b}%")).unwrap_or_else(|| "?".into());
    let charging = if st.charging { ", charging" } else { "" };
    format!("{batt}{charging}, {}", preset_label(st.preset))
}

/// The renderer draws straight-alpha BGRA; StatusNotifierItem wants straight-alpha ARGB32, big-endian.
fn to_argb(bgra: &[u8]) -> Vec<u8> {
    bgra.chunks_exact(4).flat_map(|p| [p[3], p[2], p[1], p[0]]).collect()
}

fn notify(title: &str, body: &str) {
    let r = std::process::Command::new("notify-send")
        .args(["--app-name=cleanshark", "--icon=cleanshark", "--urgency=normal", title, body])
        .spawn();
    if let Err(e) = r {
        crate::log::line(&format!("notify-send failed: {e}"));
    }
}

struct Tray {
    st: Status,
    icons: Vec<Icon>,
    tx: Sender<Cmd>,
    quit: Sender<()>,
}

impl Tray {
    fn redraw(&mut self, renderer: &Renderer) {
        let (text, colour, headphones) = look(&self.st, light_panel());
        self.icons = SIZES
            .iter()
            .map(|&s| Icon { width: s as i32, height: s as i32, data: to_argb(&renderer.render(&text, s, colour, headphones)) })
            .collect();
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "cleanshark".into()
    }
    fn title(&self) -> String {
        "cleanshark".into()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "BlackShark V2 HyperSpeed".into(), description: status_line(&self.st), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let usable = self.st.receiver && self.st.online;
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem { label: "BlackShark V2 HyperSpeed".into(), enabled: false, ..Default::default() }.into(),
            StandardItem { label: status_line(&self.st), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
        ];
        for (v, name) in PRESETS {
            items.push(
                CheckmarkItem {
                    label: name.into(),
                    enabled: usable,
                    checked: self.st.preset == Some(v),
                    activate: Box::new(move |t: &mut Self| {
                        let _ = t.tx.send(Cmd::SetPreset(v));
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem { label: "Open cleanshark".into(), activate: Box::new(|_| open_window()), ..Default::default() }.into(),
        );
        items.push(
            CheckmarkItem {
                label: "Start on login".into(),
                checked: crate::autostart::enabled(),
                activate: Box::new(|_| crate::autostart::set(!crate::autostart::enabled())),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(Cmd::Quit);
                    let _ = t.quit.send(());
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

pub fn run() {
    let renderer = Renderer::new();
    let (changed_tx, changed_rx) = mpsc::channel::<()>();
    let (quit_tx, quit_rx) = mpsc::channel::<()>();
    let (tx, shared): (Sender<Cmd>, Shared) = worker::spawn(Box::new(move || {
        let _ = changed_tx.send(());
    }));

    let mut tray = Tray { st: Status::default(), icons: Vec::new(), tx: tx.clone(), quit: quit_tx.clone() };
    tray.redraw(&renderer);
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            crate::log::line(&format!("tray failed to start: {e}"));
            let _ = tx.send(Cmd::Quit);
            return;
        }
    };

    let mut warned_low = false;
    let mut shown: Option<Status> = None;
    let mut last_light = light_panel();
    loop {
        // Wake on a status change, a quit, or every few seconds to follow a colour-scheme switch.
        let _ = changed_rx.recv_timeout(std::time::Duration::from_secs(5));
        if quit_rx.try_recv().is_ok() || handle.is_closed() {
            break;
        }
        let st = shared.lock().unwrap().clone();
        let light = light_panel();
        if shown.as_ref() == Some(&st) && light == last_light {
            continue;
        }
        last_light = light;

        // Low battery: once per discharge.
        if st.charging || st.battery.is_some_and(|b| b >= LOW_RESET) {
            warned_low = false;
        }
        if st.online && !st.charging && st.battery.is_some_and(|b| b <= LOW_BATTERY) && !warned_low {
            warned_low = true;
            notify(&format!("Headset battery at {}%", st.battery.unwrap_or(0)), "Plug in the USB-C cable to charge.");
        }

        handle.update(|t| {
            t.st = st.clone();
            t.redraw(&renderer);
        });
        shown = Some(st);
    }
    handle.shutdown().wait();
}
