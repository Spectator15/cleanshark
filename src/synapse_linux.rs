//! Razer Synapse does not exist on Linux, so nothing can fight cleanshark over the EQ.

pub fn running() -> bool {
    false
}

/// For testing the low-battery look and alert: `CLEANSHARK_FAKE_BATTERY=14`.
pub fn fake_battery() -> Option<u8> {
    std::env::var("CLEANSHARK_FAKE_BATTERY").ok()?.parse().ok().filter(|&b: &u8| b <= 100)
}
