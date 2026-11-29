//! BlackShark V2 HyperSpeed (MediaTek) frame format. Pure code: no I/O.
//! See docs/PROTOCOL.md for sources and the full command table.

pub const VID: u16 = 0x1532;
pub const PID_RECEIVER: u16 = 0x0565;
pub const PID_WIRED: u16 = 0x056E;
pub const USAGE_PAGE: u16 = 0xFF14;
pub const USAGE: u16 = 0x0001;

pub const REPORT_ID: u8 = 0x02;
pub const REPORT_LEN: usize = 64;
pub const MAX_PAYLOAD: usize = 48;

/// Headset commands through the 2.4 GHz receiver.
pub const DOMAIN_RF: u8 = 0x80;
/// Receiver-local commands, and every command over the USB-C cable.
pub const DOMAIN_LOCAL: u8 = 0x00;

/// Device status byte (reply[1]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Busy,
    Ok,
    Timeout,
    Unsupported,
    /// Unsolicited notification, e.g. the EQ button was pressed (seen on fw v1.7).
    Event,
    Other(u8),
}

impl Status {
    fn from_byte(b: u8) -> Self {
        match b {
            0x01 => Status::Busy,
            0x02 => Status::Ok,
            0x04 => Status::Timeout,
            0x05 => Status::Unsupported,
            0x0A => Status::Event,
            x => Status::Other(x),
        }
    }
}

/// How a GET's payload is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ascii,
    Firmware,
    Bool,
    Percent,
    Preset,
    Bands,
    Level15,
    Minutes,
    Led,
}

/// A read-only query. Phase 1 has no write path at all: only these GETs exist.
#[derive(Debug, Clone, Copy)]
pub struct Query {
    pub cmd: u8,
    pub name: &'static str,
    pub kind: Kind,
    /// Receiver-local (always domain 0x00, receiver only).
    pub local: bool,
}

const fn q(cmd: u8, name: &'static str, kind: Kind, local: bool) -> Query {
    Query { cmd, name, kind, local }
}

/// Every GET documented in PROTOCOL.md that csdiag reads. 0x1D (audio enhancement) is deliberately absent.
pub const RECEIVER_QUERIES: &[Query] = &[
    q(0x00, "receiver serial", Kind::Ascii, true),
    q(0x02, "receiver firmware", Kind::Firmware, true),
    q(0x20, "wireless link", Kind::Bool, true),
    q(0x66, "receiver light", Kind::Led, true),
];

pub const HEADSET_QUERIES: &[Query] = &[
    q(0x00, "headset serial", Kind::Ascii, false),
    q(0x02, "headset firmware", Kind::Firmware, false),
    q(0x21, "battery", Kind::Percent, false),
    q(0x2A, "charging", Kind::Bool, false),
    q(0x55, "mic muted (switch)", Kind::Bool, false),
    q(0x13, "eq preset", Kind::Preset, false),
    q(0x1E, "eq enabled", Kind::Bool, false),
    q(0x15, "custom eq curve", Kind::Bands, false),
    q(0x18, "mic monitoring on", Kind::Bool, false),
    q(0x19, "mic monitoring level", Kind::Level15, false),
    q(0x2C, "sleep after", Kind::Minutes, false),
    q(0x27, "bt do-not-disturb", Kind::Bool, false),
];

pub const BAND_LABELS: [&str; 10] = ["31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |acc, b| acc ^ b)
}

fn frame(seq: u8, domain: u8, cmd: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
    assert!(payload.len() <= MAX_PAYLOAD);
    let mut r = [0u8; REPORT_LEN];
    r[0] = REPORT_ID;
    r[2] = 0x60 | (seq & 0x1F);
    r[6] = 4 + payload.len() as u8;
    r[9] = domain;
    r[10] = cmd;
    r[12] = payload.len() as u8;
    r[13..13 + payload.len()].copy_from_slice(payload);
    r[62] = checksum(&r[..62]);
    r
}

/// Builds a 64-byte GET request (report ID included).
pub fn get_frame(seq: u8, domain: u8, cmd: u8) -> [u8; REPORT_LEN] {
    assert!(cmd & 0x80 == 0, "get_frame only builds GET commands");
    frame(seq, domain, cmd, &[])
}

/// A validated write. The only way to build a SET frame: values are range-checked here,
/// and 0x9D (audio enhancement, rejected by fw v1.7) cannot be expressed at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    Preset(u8),
    EqEnabled(bool),
    /// Custom curve in dB, -9..=6 per band.
    Curve([i8; 10]),
    Sidetone(bool),
    SidetoneLevel(u8),
    SleepMinutes(u8),
    Dnd(bool),
    ReceiverLed(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidValue(pub String);

impl std::fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Set {
    /// The GET command that reads this setting back.
    pub fn get_cmd(&self) -> u8 {
        match self {
            Set::Preset(_) => 0x13,
            Set::EqEnabled(_) => 0x1E,
            Set::Curve(_) => 0x15,
            Set::Sidetone(_) => 0x18,
            Set::SidetoneLevel(_) => 0x19,
            Set::SleepMinutes(_) => 0x2C,
            Set::Dnd(_) => 0x27,
            Set::ReceiverLed(_) => 0x66,
        }
    }

    pub fn local(&self) -> bool {
        matches!(self, Set::ReceiverLed(_))
    }

    /// Payload as sent on the wire (curve gets the +5 offset), after range checks.
    pub fn payload(&self) -> Result<Vec<u8>, InvalidValue> {
        let bad = |m: String| Err(InvalidValue(m));
        match *self {
            Set::Preset(p) if matches!(p, 0x00 | 0x07 | 0x08 | 0x09 | 0xFF) => Ok(vec![p]),
            Set::Preset(p) => bad(format!("preset 0x{p:02X} is not one of Flat/Game/Music/Movie/Custom")),
            Set::EqEnabled(b) | Set::Sidetone(b) | Set::Dnd(b) => Ok(vec![b as u8]),
            Set::Curve(c) => {
                if let Some(v) = c.iter().find(|v| !(-9..=6).contains(*v)) {
                    return bad(format!("band value {v} dB is outside -9..+6"));
                }
                Ok(c.iter().map(|&db| (db + 5) as u8).collect())
            }
            Set::SidetoneLevel(l) if l <= 15 => Ok(vec![l]),
            Set::SidetoneLevel(l) => bad(format!("monitoring level {l} is outside 0..15")),
            Set::SleepMinutes(m) => Ok(vec![m]),
            Set::ReceiverLed(l) if l <= 3 => Ok(vec![l]),
            Set::ReceiverLed(l) => bad(format!("receiver light mode {l} is outside 0..3")),
        }
    }

    /// What a correct readback of this setting looks like.
    pub fn expected_readback(&self) -> Vec<u8> {
        match *self {
            Set::Curve(c) => c.iter().map(|&db| db as u8).collect(),
            _ => self.payload().unwrap_or_default(),
        }
    }

    pub fn frame(&self, seq: u8, domain: u8) -> Result<[u8; REPORT_LEN], InvalidValue> {
        Ok(frame(seq, domain, self.get_cmd() | 0x80, &self.payload()?))
    }
}

/// A SET worked only with status OK, ACK, one payload byte, and that byte zero.
pub fn set_succeeded(r: &Reply) -> bool {
    r.status == Status::Ok && r.ack && r.payload == [0]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: Status,
    pub seq: u8,
    pub domain: u8,
    pub cmd: u8,
    pub ack: bool,
    pub payload: Vec<u8>,
}

/// Parses an input report. Accepts it with or without the leading report ID (hidapi on
/// Windows keeps it). Returns None for anything that is not a well-formed reply.
pub fn parse_reply(buf: &[u8]) -> Option<Reply> {
    let r: Vec<u8> = if buf.len() == REPORT_LEN - 1 {
        let mut v = vec![REPORT_ID];
        v.extend_from_slice(buf);
        v
    } else {
        buf.to_vec()
    };
    if r.len() < REPORT_LEN || r[0] != REPORT_ID || r[8] != 0x80 {
        return None;
    }
    let count = r[12] as usize;
    if count > MAX_PAYLOAD || r[6] as usize != 4 + count {
        return None;
    }
    let sum = checksum(&r[1..62]);
    if r[62] != sum && r[62] != sum ^ REPORT_ID {
        return None;
    }
    Some(Reply {
        status: Status::from_byte(r[1]),
        seq: r[2] & 0x1F,
        domain: r[9],
        cmd: r[10],
        ack: r[11] == 0x01,
        payload: r[13..13 + count].to_vec(),
    })
}

impl Reply {
    /// Is this the answer to our request? The wired headset answers domain 0x00 requests as 0x80.
    pub fn answers(&self, seq: u8, domain: u8, cmd: u8, wired: bool) -> bool {
        self.seq == (seq & 0x1F)
            && self.cmd == cmd
            && (self.domain == domain || (wired && domain == DOMAIN_LOCAL && self.domain == DOMAIN_RF))
    }
}

pub fn preset_name(v: u8) -> &'static str {
    match v {
        0x00 => "Flat",
        0x07 => "Game",
        0x08 => "Music",
        0x09 => "Movie",
        0xFF => "Custom",
        _ => "unknown",
    }
}

pub fn led_name(v: u8) -> &'static str {
    match v {
        0 => "off",
        1 => "link",
        2 => "battery",
        3 => "low-battery warning",
        _ => "unknown",
    }
}

/// Human-readable value of a GET payload. Out-of-range values are flagged, never "fixed".
pub fn decode(kind: Kind, p: &[u8]) -> String {
    let first = p.first().copied();
    match (kind, first) {
        (_, None) => "(empty)".into(),
        (Kind::Ascii, _) => {
            let s: String = p.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
            if s.chars().all(|c| c.is_ascii_graphic() || c == ' ') { s } else { "(not text)".into() }
        }
        (Kind::Firmware, _) if p.len() >= 4 => format!("v{}.{}.{}.{}", p[0], p[1], p[2], p[3]),
        (Kind::Firmware, _) => "(too short)".into(),
        (Kind::Bool, Some(v)) => if v == 0 { "no".into() } else { "yes".into() },
        (Kind::Percent, Some(v)) if v <= 100 => format!("{v}%"),
        (Kind::Percent, Some(v)) => format!("out of range ({v})"),
        (Kind::Preset, Some(v)) => format!("{} (0x{v:02X})", preset_name(v)),
        (Kind::Bands, _) if p.len() == 10 => p
            .iter()
            .zip(BAND_LABELS)
            .map(|(&b, f)| format!("{f}:{:+}", b as i8))
            .collect::<Vec<_>>()
            .join(" "),
        (Kind::Bands, _) => format!("(expected 10 bands, got {})", p.len()),
        (Kind::Level15, Some(v)) if v <= 15 => format!("{v}/15"),
        (Kind::Level15, Some(v)) => format!("out of range ({v})"),
        (Kind::Minutes, Some(0)) => "never".into(),
        (Kind::Minutes, Some(v)) => format!("{v} min"),
        (Kind::Led, Some(v)) => format!("{} ({v})", led_name(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(seq: u8, domain: u8, cmd: u8, status: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
        let mut r = [0u8; REPORT_LEN];
        r[0] = REPORT_ID;
        r[1] = status;
        r[2] = 0x60 | seq;
        r[6] = 4 + payload.len() as u8;
        r[8] = 0x80;
        r[9] = domain;
        r[10] = cmd;
        r[11] = 1;
        r[12] = payload.len() as u8;
        r[13..13 + payload.len()].copy_from_slice(payload);
        r[62] = checksum(&r[1..62]);
        r
    }

    #[test]
    fn battery_frame_matches_reference() {
        // Same vector as HaloBattery's test: seq 3, domain 0x80, cmd 0x21.
        let f = get_frame(3, DOMAIN_RF, 0x21);
        assert_eq!(f[..7], [0x02, 0x00, 0x63, 0x00, 0x00, 0x00, 0x04]);
        assert_eq!(f[9..11], [0x80, 0x21]);
        assert_eq!(f[62], checksum(&f[..62]));
        assert_eq!(f[63], 0);
    }

    #[test]
    fn seq_wraps_to_five_bits() {
        assert_eq!(get_frame(0x21, DOMAIN_RF, 0x21)[2], 0x61);
    }

    #[test]
    #[should_panic]
    fn get_frame_refuses_set_commands() {
        get_frame(0, DOMAIN_RF, 0x93);
    }

    #[test]
    fn curve_is_sent_with_plus_five_offset() {
        let s = Set::Curve([0, 1, 1, 0, 0, 0, 1, 1, 0, 0]);
        assert_eq!(s.payload().unwrap(), vec![5, 6, 6, 5, 5, 5, 6, 6, 5, 5]);
        assert_eq!(s.expected_readback(), vec![0, 1, 1, 0, 0, 0, 1, 1, 0, 0]);
        let f = s.frame(2, DOMAIN_RF).unwrap();
        assert_eq!(f[6], 14);
        assert_eq!(f[10], 0x95);
        assert_eq!(f[12], 10);
        assert_eq!(f[13..23], [5, 6, 6, 5, 5, 5, 6, 6, 5, 5]);
        assert_eq!(f[62], checksum(&f[..62]));
    }

    #[test]
    fn negative_bands_wrap_like_the_driver() {
        // OpenRazer sends (gain + 5) as an unsigned byte: -9 dB -> -4 -> 0xFC.
        let s = Set::Curve([-9, -5, 0, 0, 0, 0, 0, 0, 0, 6]);
        assert_eq!(s.payload().unwrap()[..2], [0xFC, 0x00]);
        assert_eq!(s.payload().unwrap()[9], 11);
        assert_eq!(s.expected_readback()[0], 0xF7);
    }

    #[test]
    fn out_of_range_values_are_refused() {
        assert!(Set::Curve([7, 0, 0, 0, 0, 0, 0, 0, 0, 0]).payload().is_err());
        assert!(Set::Curve([-10, 0, 0, 0, 0, 0, 0, 0, 0, 0]).payload().is_err());
        assert!(Set::Preset(0x05).payload().is_err());
        assert!(Set::SidetoneLevel(16).payload().is_err());
        assert!(Set::ReceiverLed(4).payload().is_err());
    }

    #[test]
    fn set_frames_use_the_set_command() {
        let f = Set::Preset(0xFF).frame(1, DOMAIN_RF).unwrap();
        assert_eq!((f[6], f[10], f[12], f[13]), (5, 0x93, 1, 0xFF));
        let f = Set::ReceiverLed(1).frame(1, DOMAIN_LOCAL).unwrap();
        assert_eq!((f[9], f[10]), (0x00, 0xE6));
    }

    #[test]
    fn button_event_is_recognised() {
        // Captured on our unit: EQ button -> Movie.
        let mut r = reply(0, DOMAIN_RF, 0x13, 0x0A, &[0x09]);
        r[3] = 0x18;
        r[11] = 0x02;
        r[62] = checksum(&r[1..62]);
        let a = parse_reply(&r).unwrap();
        assert_eq!(a.status, Status::Event);
        assert_eq!(a.payload, vec![0x09]);
    }

    #[test]
    fn set_success_needs_zero_payload() {
        let ok = parse_reply(&reply(1, DOMAIN_RF, 0x93, 0x02, &[0])).unwrap();
        let fail = parse_reply(&reply(1, DOMAIN_RF, 0x93, 0x02, &[1])).unwrap();
        assert!(set_succeeded(&ok));
        assert!(!set_succeeded(&fail));
    }

    #[test]
    fn parses_good_reply_with_and_without_report_id() {
        let r = reply(3, DOMAIN_RF, 0x21, 0x02, &[47]);
        let a = parse_reply(&r).unwrap();
        assert_eq!(a.payload, vec![47]);
        assert_eq!(a.status, Status::Ok);
        assert!(a.ack && a.answers(3, DOMAIN_RF, 0x21, false));
        assert_eq!(parse_reply(&r[1..]).unwrap(), a);
    }

    #[test]
    fn checksum_with_report_id_folded_in_is_accepted() {
        let mut r = reply(3, DOMAIN_RF, 0x21, 0x02, &[47]);
        r[62] ^= REPORT_ID;
        assert!(parse_reply(&r).is_some());
    }

    #[test]
    fn bad_frames_are_refused() {
        let mut bad_sum = reply(3, DOMAIN_RF, 0x21, 0x02, &[47]);
        bad_sum[62] ^= 0xFF;
        assert!(parse_reply(&bad_sum).is_none());
        assert!(parse_reply(&[0x02, 0x00, 0x63]).is_none());
        let mut bad_len = reply(3, DOMAIN_RF, 0x21, 0x02, &[47]);
        bad_len[6] = 9;
        bad_len[62] = checksum(&bad_len[1..62]);
        assert!(parse_reply(&bad_len).is_none());
    }

    #[test]
    fn reply_must_match_seq_domain_and_cmd() {
        let a = parse_reply(&reply(3, DOMAIN_RF, 0x21, 0x02, &[47])).unwrap();
        assert!(!a.answers(4, DOMAIN_RF, 0x21, false));
        assert!(!a.answers(3, DOMAIN_LOCAL, 0x21, false));
        assert!(!a.answers(3, DOMAIN_RF, 0x2A, false));
        // The cable answers a local request as 0x80.
        assert!(a.answers(3, DOMAIN_LOCAL, 0x21, true));
    }

    #[test]
    fn unsupported_status_is_reported() {
        let a = parse_reply(&reply(1, DOMAIN_RF, 0x1D, 0x05, &[1])).unwrap();
        assert_eq!(a.status, Status::Unsupported);
    }

    #[test]
    fn decodes_values() {
        assert_eq!(decode(Kind::Firmware, &[1, 7, 0, 0]), "v1.7.0.0");
        assert_eq!(decode(Kind::Percent, &[72]), "72%");
        assert_eq!(decode(Kind::Percent, &[200]), "out of range (200)");
        assert_eq!(decode(Kind::Preset, &[0xFF]), "Custom (0xFF)");
        let bands = [0u8, 1, 1, 0, 0, 0, 1, 1, 0, 0];
        assert_eq!(decode(Kind::Bands, &bands), "31:+0 63:+1 125:+1 250:+0 500:+0 1k:+0 2k:+1 4k:+1 8k:+0 16k:+0");
        assert_eq!(decode(Kind::Bands, &[0xF7]), "(expected 10 bands, got 1)");
        assert_eq!(decode(Kind::Minutes, &[0]), "never");
        assert_eq!(decode(Kind::Ascii, b"ABC123\0\0"), "ABC123");
    }
}
