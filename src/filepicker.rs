//! The standard Windows "Open" dialog, for importing EQ curve files and Synapse profiles.

use std::path::PathBuf;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

/// Blocks until the user picks a file or cancels. `owner` is the window's HWND (0 if unknown).
pub fn open(owner: usize) -> Option<PathBuf> {
    let filter: Vec<u16> = "EQ curves and Synapse profiles\0*.txt;*.synapse3;*.synapse4\0All files\0*.*\0\0".encode_utf16().collect();
    let title = crate::tray::wide("Import EQ curve");
    // Start in Downloads, where shared curves usually land.
    let start = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")).filter(|p| p.is_dir());
    let start_w = start.map(|p| crate::tray::wide(&p.to_string_lossy()));
    let mut buf = vec![0u16; 4096];
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner as _;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        if let Some(s) = &start_w {
            ofn.lpstrInitialDir = s.as_ptr();
        }
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}
