//! HID transport: finds the headset's vendor collection and runs one GET at a time.

use crate::protocol::{self, Query, Reply, Status};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_millis(800);

#[derive(Debug)]
pub enum Error {
    Hid(hidapi::HidError),
    NotFound,
    Timeout,
    Status(Status),
    NoAck,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Hid(e) => write!(f, "HID error: {e}"),
            Error::NotFound => write!(f, "headset control interface not found"),
            Error::Timeout => write!(f, "no reply within {} ms", TIMEOUT.as_millis()),
            Error::Status(s) => write!(f, "device answered with status {s:?}"),
            Error::NoAck => write!(f, "reply without acknowledgement"),
        }
    }
}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e)
    }
}

/// Only the vendor control collection of the receiver or the cable. Never audio/consumer/telephony.
pub fn is_control_interface(d: &DeviceInfo) -> bool {
    d.vendor_id() == protocol::VID
        && (d.product_id() == protocol::PID_RECEIVER || d.product_id() == protocol::PID_WIRED)
        && d.usage_page() == protocol::USAGE_PAGE
        && d.usage() == protocol::USAGE
}

pub struct Headset {
    dev: HidDevice,
    pub wired: bool,
    pub path: String,
    seq: u8,
    /// Every raw frame seen during the last exchange, for diagnostics.
    pub last_raw: Vec<Vec<u8>>,
    /// Set when a button event arrived while we were waiting for a reply.
    pub saw_event: bool,
}

impl Headset {
    /// Opens the cable if present (the receiver goes quiet while the cable is in), else the receiver.
    pub fn open(api: &HidApi) -> Result<Headset, Error> {
        let mut found: Vec<&DeviceInfo> = api.device_list().filter(|d| is_control_interface(d)).collect();
        found.sort_by_key(|d| if d.product_id() == protocol::PID_WIRED { 0 } else { 1 });
        let info = found.first().ok_or(Error::NotFound)?;
        let dev = info.open_device(api)?;
        Ok(Headset {
            dev,
            wired: info.product_id() == protocol::PID_WIRED,
            path: info.path().to_string_lossy().into_owned(),
            seq: 0,
            last_raw: Vec::new(),
            saw_event: false,
        })
    }

    /// Waits up to `timeout` for an unsolicited event (the EQ button). Anything else is ignored.
    pub fn wait_event(&mut self, timeout: Duration) -> Result<Option<Reply>, Error> {
        let mut buf = [0u8; protocol::REPORT_LEN];
        let n = self.dev.read_timeout(&mut buf, timeout.as_millis().max(1) as i32)?;
        if n == 0 {
            return Ok(None);
        }
        Ok(protocol::parse_reply(&buf[..n]).filter(|r| r.status == Status::Event))
    }

    fn domain_for(&self, q: &Query) -> u8 {
        if q.local || self.wired { protocol::DOMAIN_LOCAL } else { protocol::DOMAIN_RF }
    }

    /// Sends one GET and waits for the matching reply.
    pub fn get(&mut self, q: &Query) -> Result<Reply, Error> {
        let domain = self.domain_for(q);
        self.get_cmd(q.cmd, domain)
    }

    fn get_cmd(&mut self, cmd: u8, domain: u8) -> Result<Reply, Error> {
        self.next_seq();
        let frame = protocol::get_frame(self.seq, domain, cmd);
        self.exchange(&frame, domain, cmd)
    }

    fn next_seq(&mut self) {
        self.seq = (self.seq + 1) & 0x1F;
        // 0 is the sequence the headset uses for its own button events; never use it.
        if self.seq == 0 {
            self.seq = 1;
        }
    }

    /// Writes one setting, checks the device accepted it, then reads it back.
    /// Returns Ok only if the readback matches.
    pub fn set(&mut self, s: protocol::Set) -> Result<(), SetError> {
        let domain = if s.local() || self.wired { protocol::DOMAIN_LOCAL } else { protocol::DOMAIN_RF };
        self.write_only(s, domain)?;
        let back = self.get_cmd(s.get_cmd(), domain).map_err(SetError::Io)?;
        if back.payload != s.expected_readback() {
            return Err(SetError::Readback { wanted: s.expected_readback(), got: back.payload });
        }
        Ok(())
    }

    fn write_only(&mut self, s: protocol::Set, domain: u8) -> Result<(), SetError> {
        self.next_seq();
        let frame = s.frame(self.seq, domain).map_err(SetError::Invalid)?;
        let reply = self.exchange(&frame, domain, s.get_cmd() | 0x80).map_err(SetError::Io)?;
        if !protocol::set_succeeded(&reply) {
            return Err(SetError::Rejected(reply.payload));
        }
        Ok(())
    }

    /// The custom-curve sequence from PROTOCOL.md (same order as the OpenRazer driver):
    /// EQ on, select Custom, write bands, wait 40 ms, select Custom again, read back.
    pub fn write_curve(&mut self, bands: [i8; 10]) -> Result<(), SetError> {
        use protocol::Set;
        Set::Curve(bands).payload().map_err(SetError::Invalid)?; // validate before touching anything
        let domain = if self.wired { protocol::DOMAIN_LOCAL } else { protocol::DOMAIN_RF };
        self.write_only(Set::EqEnabled(true), domain)?;
        self.write_only(Set::Preset(0xFF), domain)?;
        self.write_only(Set::Curve(bands), domain)?;
        std::thread::sleep(Duration::from_millis(40));
        self.write_only(Set::Preset(0xFF), domain)?;
        let back = self.get_cmd(0x15, domain).map_err(SetError::Io)?;
        let wanted = Set::Curve(bands).expected_readback();
        if back.payload != wanted {
            return Err(SetError::Readback { wanted, got: back.payload });
        }
        Ok(())
    }

    /// Sends one prepared frame and waits for the matching reply. Frames that are not ours
    /// (replies to Synapse, which shares the interface, or button events) are skipped.
    fn exchange(&mut self, frame: &[u8; protocol::REPORT_LEN], domain: u8, cmd: u8) -> Result<Reply, Error> {
        let seq = self.seq;
        let q_cmd = cmd;
        self.last_raw.clear();
        self.dev.write(frame)?;
        let deadline = Instant::now() + TIMEOUT;
        let mut buf = [0u8; protocol::REPORT_LEN];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            let n = self.dev.read_timeout(&mut buf, left.as_millis().max(1) as i32)?;
            if n == 0 {
                continue;
            }
            self.last_raw.push(buf[..n].to_vec());
            let Some(reply) = protocol::parse_reply(&buf[..n]) else { continue };
            if reply.status == Status::Event {
                self.saw_event = true;
                continue;
            }
            if !reply.answers(seq, domain, q_cmd, self.wired) {
                continue;
            }
            if reply.status != Status::Ok {
                return Err(Error::Status(reply.status));
            }
            if !reply.ack {
                return Err(Error::NoAck);
            }
            return Ok(reply);
        }
    }
}

#[derive(Debug)]
pub enum SetError {
    Invalid(protocol::InvalidValue),
    Io(Error),
    Rejected(Vec<u8>),
    Readback { wanted: Vec<u8>, got: Vec<u8> },
}

impl std::fmt::Display for SetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetError::Invalid(e) => write!(f, "refused before sending: {e}"),
            SetError::Io(e) => write!(f, "{e}"),
            SetError::Rejected(p) => write!(f, "headset rejected the change (reply {})", hex(p)),
            SetError::Readback { wanted, got } => {
                write!(f, "readback mismatch: wanted {}, got {}", hex(wanted), hex(got))
            }
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}
