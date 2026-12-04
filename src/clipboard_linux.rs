//! Clipboard text via wl-clipboard on Wayland, falling back to xclip/xsel on X11.

use std::io::Write;
use std::process::{Command, Stdio};

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn read() -> Option<String> {
    let out = if wayland() {
        Command::new("wl-paste").args(["--no-newline", "--type", "text"]).output().ok()?
    } else {
        Command::new("xclip").args(["-selection", "clipboard", "-o"]).output().ok()
            .or_else(|| Command::new("xsel").args(["--clipboard", "--output"]).output().ok())?
    };
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn write(text: &str) -> bool {
    let child = if wayland() {
        Command::new("wl-copy").arg("--type").arg("text/plain;charset=utf-8").stdin(Stdio::piped()).spawn()
    } else {
        Command::new("xclip").args(["-selection", "clipboard"]).stdin(Stdio::piped()).spawn()
    };
    let Ok(mut child) = child else { return false };
    let ok = child.stdin.take().is_some_and(|mut s| s.write_all(text.as_bytes()).is_ok());
    // wl-copy forks a server process and exits; waiting reaps the parent only.
    ok && child.wait().is_ok_and(|s| s.success())
}
