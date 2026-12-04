//! Linux microphone volume for the headset's mic, through PipeWire/PulseAudio (`pactl`).
//! This is the same setting as System Settings > Sound > Input. The receiver and the cable each
//! appear as their own input, but it is one physical mic, so changes go to both.

use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Part of the PipeWire source name for the headset mic on either connection.
const NAME_HINT: &str = "BlackShark_V2_HS";

pub struct Mic {
    pub tx: Sender<u8>,
    /// Current volume in percent, None if the headset mic is not present.
    pub volume: Arc<Mutex<Option<u8>>>,
}

fn pactl(args: &[&str]) -> Option<String> {
    let out = Command::new("pactl").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The headset's mic inputs; the default input first if it is one of them, then the receiver.
fn sources() -> Vec<String> {
    let Some(list) = pactl(&["list", "short", "sources"]) else { return Vec::new() };
    let mut found: Vec<String> = list
        .lines()
        .filter_map(|l| l.split('\t').nth(1))
        .filter(|n| n.starts_with("alsa_input.") && n.contains(NAME_HINT))
        .map(String::from)
        .collect();
    let default = pactl(&["get-default-source"]).map(|s| s.trim().to_string()).unwrap_or_default();
    found.sort_by_key(|n| (n != &default, !n.contains("_2.4_")));
    found
}

/// "Volume: mono: 52429 /  80% / -5.81 dB" -> 80
fn read_percent(source: &str) -> Option<u8> {
    let text = pactl(&["get-source-volume", source])?;
    let pct = text.split('/').nth(1)?.trim().trim_end_matches('%');
    pct.parse::<u16>().ok().map(|v| v.min(100) as u8)
}

fn set_percent(sources: &[String], v: u8) {
    for s in sources {
        let _ = pactl(&["set-source-volume", s, &format!("{}%", v.min(100))]);
    }
}

pub fn start(ctx: egui::Context) -> Mic {
    let (tx, rx) = mpsc::channel::<u8>();
    let volume = Arc::new(Mutex::new(None));
    let v2 = volume.clone();
    std::thread::Builder::new()
        .name("mic".into())
        .spawn(move || {
            loop {
                let srcs = sources();
                // Apply the newest requested level (skip stale ones while a slider is dragged).
                let mut want = None;
                while let Ok(v) = rx.try_recv() {
                    want = Some(v);
                }
                if let Some(v) = want {
                    set_percent(&srcs, v);
                }
                let now = srcs.first().and_then(|s| read_percent(s));
                {
                    let mut cur = v2.lock().unwrap();
                    if *cur != now {
                        *cur = now;
                        ctx.request_repaint();
                    }
                }
                // Wake early when the slider moves; otherwise re-read about once a second
                // so changes made in System Settings show up too.
                let wait = Duration::from_millis(if srcs.is_empty() { 3000 } else { 1000 });
                if let Ok(v) = rx.recv_timeout(wait) {
                    let mut v = v;
                    while let Ok(n) = rx.try_recv() {
                        v = n;
                    }
                    set_percent(&srcs, v);
                }
            }
        })
        .expect("spawn mic thread");
    Mic { tx, volume }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_pactl_volume_line() {
        let line = "Volume: mono: 52429 /  80% / -5.81 dB\n        balance 0.00\n";
        let pct = line.split('/').nth(1).unwrap().trim().trim_end_matches('%');
        assert_eq!(pct.parse::<u16>().unwrap(), 80);
    }
}
