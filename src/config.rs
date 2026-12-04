//! App settings in config.txt (plain key=value lines): %APPDATA%\cleanshark on Windows,
//! $XDG_CONFIG_HOME/cleanshark (~/.config/cleanshark) on Linux.
//! Only app preferences live here; headset settings are read from the headset.

use std::path::PathBuf;

#[cfg(windows)]
fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("cleanshark"))
}

#[cfg(not(windows))]
fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("cleanshark"))
}

fn path() -> Option<PathBuf> {
    let dir = dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("config.txt"))
}

fn read_key(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path()?).ok()?;
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).map(|v| v.trim().to_string())
}

fn write_key(key: &str, value: &str) {
    let Some(p) = path() else { return };
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().filter(|l| !l.starts_with(&format!("{key}="))).map(String::from).collect();
    lines.push(format!("{key}={value}"));
    let _ = std::fs::write(p, lines.join("\n") + "\n");
}

/// The Custom EQ curve, kept so it can be repaired if something overwrites it.
pub fn my_eq() -> Option<[i8; 10]> {
    let v: Vec<i8> = read_key("my_eq")?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let c: [i8; 10] = v.try_into().ok()?;
    c.iter().all(|b| (-9..=6).contains(b)).then_some(c)
}

pub fn set_my_eq(c: [i8; 10]) {
    let v: Vec<String> = c.iter().map(|b| b.to_string()).collect();
    write_key("my_eq", &v.join(" "));
}
