// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod clipboard;
mod config;
mod filepicker;
mod icon;
mod link;
mod log;
mod mic;
mod synapse;
mod tray;
mod window;
mod worker;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};

/// True if another process already holds this named mutex.
fn already_running(name: &str) -> bool {
    let name = tray::wide(name);
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

fn main() {
    if std::env::args().any(|a| a == "--window") {
        // One settings window: a second open just brings the first to the front.
        if already_running("Local\\cleanshark-window") {
            let title = tray::wide("cleanshark");
            unsafe {
                let w = FindWindowW(std::ptr::null(), title.as_ptr());
                if !w.is_null() {
                    ShowWindow(w, SW_RESTORE);
                    SetForegroundWindow(w);
                }
            }
            return;
        }
        window::run();
        return;
    }
    // One tray icon only: a second launch just exits.
    if already_running("Local\\cleanshark-tray") {
        return;
    }
    log::line("started");
    tray::run();
    log::line("quit");
}
