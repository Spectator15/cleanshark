//! System tray: battery number icon, tooltip, right-click menu, low-battery alert. Raw Win32, no framework.

use crate::icon::Renderer;
use crate::worker::{self, Cmd, Shared, Status};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, HMENU, MF_BYCOMMAND, MF_ENABLED, MF_UNCHECKED, ModifyMenuW,
    CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMessageW, HICON, ICONINFO, WS_EX_TOOLWINDOW, WS_POPUP, MF_CHECKED, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_STATUS: u32 = WM_APP + 2;
const LOW_BATTERY: u8 = 15;
const LOW_RESET: u8 = 20;

const ID_PRESETS: [(usize, u8, &str); 5] =
    [(10, 0xFF, "Custom"), (11, 0x07, "Game"), (12, 0x08, "Music"), (13, 0x09, "Movie"), (14, 0x00, "Flat")];
const ID_AUTOSTART: usize = 20;
const ID_OPEN: usize = 25;
const ID_QUIT: usize = 30;

fn open_window() {
    if let Ok(exe) = std::env::current_exe() {
        if let Err(e) = std::process::Command::new(exe).arg("--window").spawn() {
            crate::log::line(&format!("could not open window: {e}"));
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

pub fn preset_label(p: Option<u8>) -> &'static str {
    ID_PRESETS.iter().find(|(_, v, _)| Some(*v) == p).map(|(_, _, n)| *n).unwrap_or("unknown EQ")
}

struct App {
    hwnd: HWND,
    icon: HICON,
    renderer: Renderer,
    shown: Option<Status>,
    shared: Shared,
    tx: Sender<Cmd>,
    warned_low: bool,
    warned_synapse: bool,
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// The popup menu while it is open, so status changes can update it live.
    static OPEN_MENU: std::cell::Cell<HMENU> = const { std::cell::Cell::new(null_mut()) };
}

/// Moves the tick and refreshes the status line of an open menu.
fn refresh_open_menu(st: &Status) {
    let m = OPEN_MENU.with(|c| c.get());
    if m.is_null() {
        return;
    }
    unsafe {
        // ModifyMenuW (not CheckMenuItem) because only a modified item gets repainted while the menu is open.
        let usable = st.receiver && st.online;
        for (id, v, name) in ID_PRESETS {
            let f = MF_BYCOMMAND
                | MF_STRING
                | if st.preset == Some(v) { MF_CHECKED } else { MF_UNCHECKED }
                | if usable { MF_ENABLED } else { MF_GRAYED };
            let label = wide(name);
            ModifyMenuW(m, id as u32, f, id, label.as_ptr());
        }
        let line = wide(tooltip(st).lines().nth(1).unwrap_or(""));
        ModifyMenuW(m, 2, MF_BYCOMMAND | MF_STRING | MF_GRAYED, 2, line.as_ptr());
    }
}

fn light_taskbar() -> bool {
    let (k, n) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("SystemUsesLightTheme"));
    let mut v = 0u32;
    let mut len = 4u32;
    let ok = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&mut v as *mut u32).cast(), &mut len)
    };
    ok == 0 && v == 1
}

fn icon_size() -> usize {
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).clamp(16, 64) as usize }
}

type Rgb = (u8, u8, u8);
const GREY: Rgb = (0x8A, 0x8A, 0x90);

/// Text, number colour and headphone colour. Number: white normal, green charging, amber low.
/// Headphones: Razer green while connected. Everything grey when the headset is off.
fn look(st: &Status) -> (String, Rgb, Rgb) {
    let light = light_taskbar();
    let green = if light { (0x1E, 0x8E, 0x12) } else { (0x44, 0xD6, 0x2C) };
    let (text, number) = number_look(st, light);
    let headphones = if st.receiver && st.online { green } else { GREY };
    (text, number, headphones)
}

fn number_look(st: &Status, light: bool) -> (String, Rgb) {
    let text = match st.battery {
        Some(b) if st.receiver => b.to_string(),
        _ => "--".into(),
    };
    let colour = if !st.receiver || !st.online {
        GREY
    } else if st.charging {
        if light { (0x1E, 0x8E, 0x12) } else { (0x44, 0xD6, 0x2C) }
    } else if st.battery.is_some_and(|b| b <= LOW_BATTERY) {
        if light { (0xB8, 0x6E, 0x00) } else { (0xF5, 0xA5, 0x24) }
    } else if light {
        (0x1A, 0x1A, 0x1A)
    } else {
        (0xFF, 0xFF, 0xFF)
    };
    (text, colour)
}

fn tooltip(st: &Status) -> String {
    let name = "BlackShark V2 HyperSpeed";
    if !st.receiver {
        return format!("{name}\nReceiver not plugged in");
    }
    if !st.online {
        return match st.battery {
            Some(b) => format!("{name}\nHeadset off (last seen {b}%)"),
            None => format!("{name}\nHeadset off"),
        };
    }
    let batt = st.battery.map(|b| format!("{b}%")).unwrap_or_else(|| "?".into());
    let charging = if st.charging { ", charging" } else { "" };
    let warn = if st.synapse { "\nSynapse is running and overrides the EQ" } else { "" };
    format!("{name}\n{batt}{charging}, {}{warn}", preset_label(st.preset))
}

unsafe fn make_icon(pixels: &[u8], size: usize) -> HICON {
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), size * size * 4);
        let mask_bytes = vec![0u8; size.div_ceil(16) * 2 * size];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, mask_bytes.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

impl App {
    fn nid(&self) -> NOTIFYICONDATAW {
        let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = self.hwnd;
        n.uID = 1;
        n
    }

    fn add(&mut self) {
        let st = self.shown.clone().unwrap_or_default();
        self.refresh_icon(&st);
        let mut n = self.nid();
        n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = self.icon;
        copy_wide(&mut n.szTip, &tooltip(&st));
        unsafe { Shell_NotifyIconW(NIM_ADD, &n) };
    }

    fn refresh_icon(&mut self, st: &Status) {
        let size = icon_size();
        let (text, colour, headphones) = look(st);
        let px = self.renderer.render(&text, size, colour, headphones);
        let icon = unsafe { make_icon(&px, size) };
        if !icon.is_null() {
            if !self.icon.is_null() {
                unsafe { DestroyIcon(self.icon) };
            }
            self.icon = icon;
        }
    }

    fn update(&mut self, force: bool) {
        let st = self.shared.lock().unwrap().clone();
        if !force && self.shown.as_ref() == Some(&st) {
            return;
        }
        self.refresh_icon(&st);
        let mut n = self.nid();
        n.uFlags = NIF_ICON | NIF_TIP;
        n.hIcon = self.icon;
        copy_wide(&mut n.szTip, &tooltip(&st));

        // Low battery: once per discharge.
        if st.charging || st.battery.is_some_and(|b| b >= LOW_RESET) {
            self.warned_low = false;
        }
        if st.online && !st.charging && st.battery.is_some_and(|b| b <= LOW_BATTERY) && !self.warned_low {
            self.warned_low = true;
            n.uFlags |= NIF_INFO;
            n.dwInfoFlags = NIIF_WARNING;
            copy_wide(&mut n.szInfoTitle, &format!("Headset battery at {}%", st.battery.unwrap_or(0)));
            copy_wide(&mut n.szInfo, "Plug in the USB-C cable to charge.");
        }

        // Synapse started: tell the user once per launch (only one notification per update).
        if !st.synapse {
            self.warned_synapse = false;
        } else if !self.warned_synapse && n.uFlags & NIF_INFO == 0 {
            self.warned_synapse = true;
            n.uFlags |= NIF_INFO;
            n.dwInfoFlags = NIIF_WARNING;
            copy_wide(&mut n.szInfoTitle, "Razer Synapse is running");
            copy_wide(&mut n.szInfo, "It turns the headset EQ off while open. Quit it from the tray to use cleanshark.");
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
        self.shown = Some(st);
    }

    fn remove(&mut self) {
        let n = self.nid();
        unsafe { Shell_NotifyIconW(NIM_DELETE, &n) };
    }
}

/// Builds and shows the menu. Must be called without holding the APP borrow (the menu runs a modal loop).
fn show_menu(hwnd: HWND, st: &Status) -> usize {
    unsafe {
        let m = CreatePopupMenu();
        let head = wide("BlackShark V2 HyperSpeed");
        AppendMenuW(m, MF_STRING | MF_GRAYED, 1, head.as_ptr());
        let line = tooltip(st).lines().nth(1).unwrap_or("").to_string();
        let sub = wide(&line);
        AppendMenuW(m, MF_STRING | MF_GRAYED, 2, sub.as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        let usable = st.receiver && st.online;
        let labels: Vec<Vec<u16>> = ID_PRESETS.iter().map(|(_, _, n)| wide(n)).collect();
        for ((id, v, _), label) in ID_PRESETS.iter().zip(&labels) {
            let mut f = MF_STRING;
            if st.preset == Some(*v) {
                f |= MF_CHECKED;
            }
            if !usable {
                f |= MF_GRAYED;
            }
            AppendMenuW(m, f, *id, label.as_ptr());
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        let open = wide("Open cleanshark");
        AppendMenuW(m, MF_STRING, ID_OPEN, open.as_ptr());
        let auto = wide("Start with Windows");
        AppendMenuW(m, MF_STRING | if crate::autostart::enabled() { MF_CHECKED } else { 0 }, ID_AUTOSTART, auto.as_ptr());
        let quit = wide("Quit");
        AppendMenuW(m, MF_STRING, ID_QUIT, quit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        OPEN_MENU.with(|c| c.set(m));
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null()) as usize;
        OPEN_MENU.with(|c| c.set(null_mut()));
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        id
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let taskbar_created = APP.with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().map(|a| a.taskbar_created)));
    if Some(msg) == taskbar_created && msg != 0 {
        APP.with(|a| {
            if let Ok(mut a) = a.try_borrow_mut() {
                if let Some(app) = a.as_mut() {
                    app.add();
                }
            }
        });
        return 0;
    }
    match msg {
        WM_STATUS => {
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(app) = a.as_mut() {
                        app.update(false);
                        let st = app.shared.lock().unwrap().clone();
                        refresh_open_menu(&st);
                    }
                }
            });
            0
        }
        WM_SETTINGCHANGE => {
            // Light/dark taskbar switch: redraw the number in the right colour.
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(app) = a.as_mut() {
                        app.update(true);
                    }
                }
            });
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_TRAY => {
            let ev = (lp as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP {
                open_window();
            } else if ev == WM_RBUTTONUP {
                let st = APP.with(|a| a.borrow().as_ref().map(|a| a.shared.lock().unwrap().clone())).unwrap_or_default();
                let id = show_menu(hwnd, &st);
                APP.with(|a| {
                    let mut a = a.borrow_mut();
                    let Some(app) = a.as_mut() else { return };
                    if let Some((_, v, _)) = ID_PRESETS.iter().find(|(i, _, _)| *i == id) {
                        let _ = app.tx.send(Cmd::SetPreset(*v));
                    } else if id == ID_OPEN {
                        open_window();
                    } else if id == ID_AUTOSTART {
                        crate::autostart::set(!crate::autostart::enabled());
                    } else if id == ID_QUIT {
                        let _ = app.tx.send(Cmd::Quit);
                        app.remove();
                        unsafe { PostQuitMessage(0) };
                    }
                    app.update(false);
                });
            }
            0
        }
        WM_DESTROY => {
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(app) = a.as_mut() {
                        app.remove();
                    }
                }
            });
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Follow the system light/dark mode for the popup menu (uxtheme ordinals 135/136, as Explorer does).
fn allow_dark_menus() {
    unsafe {
        let ux = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if ux.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(ux, 135 as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_mode(1); // AllowDark
        }
        if let Some(f) = GetProcAddress(ux, 136 as *const u8) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        allow_dark_menus();
        let inst = GetModuleHandleW(null());
        let class = wide("cleanshark-tray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        // A hidden tool window, not HWND_MESSAGE: message-only windows never receive the
        // "TaskbarCreated" broadcast, so the icon would vanish for good after Explorer restarts.
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
        if hwnd.is_null() {
            crate::log::line("could not create tray window");
            return;
        }
        let hwnd_val = hwnd as usize;
        let (tx, shared) = worker::spawn(Box::new(move || {
            PostMessageW(hwnd_val as HWND, WM_STATUS, 0, 0);
        }));
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        APP.with(|a| {
            let mut app = App {
                hwnd,
                icon: null_mut(),
                renderer: Renderer::new(),
                shown: None,
                shared,
                tx,
                warned_low: false,
                warned_synapse: false,
                taskbar_created,
            };
            app.add();
            *a.borrow_mut() = Some(app);
        });

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
