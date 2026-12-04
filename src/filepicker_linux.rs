//! The desktop's own "Open" dialog (kdialog on KDE, zenity elsewhere), for importing EQ curves
//! and Synapse profiles.

use std::path::PathBuf;
use std::process::Command;

/// Blocks until the user picks a file or cancels. `owner` is unused on Linux.
pub fn open(_owner: usize) -> Option<PathBuf> {
    // Start in Downloads, where shared curves usually land.
    let start = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Downloads"))
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    let out = if kde {
        Command::new("kdialog")
            .args(["--title", "Import EQ curve", "--getopenfilename", &start])
            .arg("EQ curves and Synapse profiles (*.txt *.synapse3 *.synapse4)\nAll files (*)")
            .output()
    } else {
        Command::new("zenity")
            .args(["--file-selection", "--title=Import EQ curve", &format!("--filename={start}/")])
            .args(["--file-filter=EQ curves and Synapse profiles | *.txt *.synapse3 *.synapse4", "--file-filter=All files | *"])
            .output()
    }
    .ok()?;
    if !out.status.success() {
        return None; // cancelled
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}
