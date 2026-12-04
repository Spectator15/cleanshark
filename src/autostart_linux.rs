//! "Start on login" via a freedesktop autostart entry in ~/.config/autostart (KDE, GNOME and others).

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("autostart").join("cleanshark.desktop"))
}

pub fn enabled() -> bool {
    path().is_some_and(|p| p.is_file())
}

pub fn set(on: bool) {
    let Some(p) = path() else { return };
    if !on {
        let _ = std::fs::remove_file(p);
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=cleanshark\nComment=Headset battery and EQ in the tray\n\
         Exec=\"{}\"\nIcon=cleanshark\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    if let Err(e) = std::fs::write(&p, entry) {
        crate::log::line(&format!("autostart write failed: {e}"));
    }
}
