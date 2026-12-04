// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Platform parts keep one module name each; Linux versions live in *_linux.rs with the same API.
#[cfg_attr(target_os = "linux", path = "autostart_linux.rs")]
mod autostart;
#[cfg_attr(target_os = "linux", path = "clipboard_linux.rs")]
mod clipboard;
mod config;
#[cfg_attr(target_os = "linux", path = "filepicker_linux.rs")]
mod filepicker;
mod icon;
mod link;
mod log;
#[cfg_attr(target_os = "linux", path = "mic_linux.rs")]
mod mic;
#[cfg_attr(target_os = "linux", path = "synapse_linux.rs")]
mod synapse;
#[cfg_attr(target_os = "linux", path = "tray_linux.rs")]
mod tray;
mod window;
mod worker;

#[cfg(windows)]
mod instance {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};

    /// True if another process already holds this named mutex.
    pub fn already_running(name: &str) -> bool {
        let name = crate::tray::wide(&format!("Local\\{name}"));
        unsafe {
            CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            GetLastError() == ERROR_ALREADY_EXISTS
        }
    }

    pub fn raise_window() {
        let title = crate::tray::wide("cleanshark");
        unsafe {
            let w = FindWindowW(std::ptr::null(), title.as_ptr());
            if !w.is_null() {
                ShowWindow(w, SW_RESTORE);
                SetForegroundWindow(w);
            }
        }
    }
}

#[cfg(not(windows))]
mod instance {
    use std::fs::File;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// Lock files stay open (and locked) for the life of the process; the kernel drops the lock on exit.
    static HELD: OnceLock<std::sync::Mutex<Vec<File>>> = OnceLock::new();

    fn lock_dir() -> PathBuf {
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
    }

    /// True if another process already holds this lock.
    pub fn already_running(name: &str) -> bool {
        let Ok(f) = File::create(lock_dir().join(format!("{name}.lock"))) else { return false };
        match f.try_lock() {
            Ok(()) => {
                HELD.get_or_init(Default::default).lock().unwrap().push(f);
                false
            }
            Err(_) => true,
        }
    }

    /// Wayland does not let one app raise another's window; the open one stays where it is.
    pub fn raise_window() {}
}

fn main() {
    if std::env::args().any(|a| a == "--window") {
        // One settings window: a second open just brings the first to the front.
        if instance::already_running("cleanshark-window") {
            instance::raise_window();
            return;
        }
        window::run();
        return;
    }
    // One tray icon only: a second launch just exits.
    if instance::already_running("cleanshark-tray") {
        return;
    }
    log::line("started");
    tray::run();
    log::line("quit");
}
