//! Background thread that owns the headset. The tray never touches HID directly.

use cleanshark::device::{Error, Headset};
use cleanshark::protocol::{self, Query, Set};
use hidapi::HidApi;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const POLL_ONLINE: Duration = Duration::from_secs(30);
const POLL_OFFLINE: Duration = Duration::from_secs(10);
const RECONNECT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// The receiver (or cable) is plugged in and opened.
    pub receiver: bool,
    /// The headset answered the last poll.
    pub online: bool,
    /// Last known battery level; kept while the headset is off so the tray can show it greyed.
    pub battery: Option<u8>,
    pub charging: bool,
    pub preset: Option<u8>,
    /// Razer Synapse is running (it disables the headset EQ while open).
    pub synapse: bool,
}

pub enum Cmd {
    SetPreset(u8),
    Quit,
}

pub type Shared = Arc<Mutex<Status>>;

pub fn spawn(on_change: Box<dyn Fn() + Send>) -> (Sender<Cmd>, Shared) {
    let (tx, rx) = mpsc::channel();
    let shared: Shared = Arc::new(Mutex::new(Status::default()));
    let s2 = shared.clone();
    std::thread::Builder::new()
        .name("headset".into())
        .spawn(move || run(rx, s2, on_change))
        .expect("spawn worker");
    (tx, shared)
}

fn query(cmd: u8) -> &'static Query {
    protocol::HEADSET_QUERIES.iter().find(|q| q.cmd == cmd).expect("known query")
}

/// A HID error means the receiver is gone; a timeout or bad status means the headset is off.
fn receiver_gone(e: &Error) -> bool {
    matches!(e, Error::Hid(_))
}

fn run(rx: Receiver<Cmd>, shared: Shared, on_change: Box<dyn Fn() + Send>) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            crate::log::line(&format!("hid init failed: {e}"));
            return;
        }
    };
    let mut st = Status::default();
    let mut headset: Option<Headset> = None;
    let mut next_poll = Instant::now();
    // When to check that the headset still holds the Custom curve (after connecting, and after Synapse
    // exits, since Synapse rewrites the curve 5 dB too low).
    let mut repair_at: Option<Instant> = None;
    let mut prev_synapse = false;
    let publish = |st: &Status| {
        let mut cur = shared.lock().unwrap();
        if *cur != *st {
            *cur = st.clone();
            drop(cur);
            on_change();
        }
    };

    loop {
        // Commands from the tray.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Quit => return,
                Cmd::SetPreset(p) => {
                    if let Some(h) = headset.as_mut() {
                        let r = h.set(Set::Preset(p)).and_then(|_| h.set(Set::EqEnabled(true)));
                        match r {
                            Ok(()) => {
                                st.preset = Some(p);
                                publish(&st);
                            }
                            Err(e) => crate::log::line(&format!("set preset 0x{p:02x} failed: {e}")),
                        }
                    }
                }
            }
        }

        // (Re)connect.
        if headset.is_none() {
            let _ = api.refresh_devices();
            match Headset::open(&api) {
                Ok(h) => {
                    crate::log::line(&format!("opened {}", if h.wired { "cable" } else { "receiver" }));
                    headset = Some(h);
                    st.receiver = true;
                    next_poll = Instant::now();
                    repair_at = Some(Instant::now() + Duration::from_secs(2));
                }
                Err(_) => {
                    st.receiver = false;
                    st.online = false;
                    publish(&st);
                    wait_for_cmd(&rx, RECONNECT);
                    continue;
                }
            }
        }
        let h = headset.as_mut().unwrap();

        // Periodic poll, or right away after a button event.
        if Instant::now() >= next_poll || h.saw_event {
            h.saw_event = false;
            match poll(h, &mut st) {
                Ok(()) => {}
                Err(e) if receiver_gone(&e) => {
                    crate::log::line(&format!("receiver lost: {e}"));
                    headset = None;
                    st.receiver = false;
                    st.online = false;
                    publish(&st);
                    continue;
                }
                Err(_) => {}
            }
            st.synapse = crate::synapse::running();
            if prev_synapse && !st.synapse {
                crate::log::line("Synapse exited; will check the Custom EQ");
                repair_at = Some(Instant::now() + Duration::from_secs(3));
            }
            prev_synapse = st.synapse;
            if let Some(b) = crate::synapse::fake_battery() {
                st.battery = Some(b);
            }
            publish(&st);
            next_poll = Instant::now() + if st.online { POLL_ONLINE } else { POLL_OFFLINE };
            // The receiver stops answering for the headset while the USB-C cable is in.
            // If the headset went quiet and a cable connection exists, switch to it.
            if !st.online && !h.wired {
                let _ = api.refresh_devices();
                let cable = api.device_list().any(|d| {
                    cleanshark::device::is_control_interface(d) && d.product_id() == cleanshark::protocol::PID_WIRED
                });
                if cable {
                    crate::log::line("switching to the USB-C cable");
                    headset = None;
                    continue;
                }
            }
        }

        // Repair the Custom curve if something (Synapse) overwrote it. Never while Synapse is running.
        if repair_at.is_some_and(|t| Instant::now() >= t) && st.online && !st.synapse {
            repair_at = None;
            if let Some(mine) = crate::config::my_eq() {
                repair_my_eq(h, mine, &mut st);
                publish(&st);
            }
        }

        // Idle: listen for the EQ button for a short while, then loop to check commands.
        match h.wait_event(Duration::from_millis(250)) {
            Ok(Some(ev)) if ev.cmd == 0x13 => {
                st.preset = ev.payload.first().copied();
                st.online = true;
                publish(&st);
            }
            Ok(_) => {}
            Err(e) => {
                crate::log::line(&format!("receiver lost: {e}"));
                headset = None;
                st.receiver = false;
                st.online = false;
                publish(&st);
            }
        }
    }
}

fn poll(h: &mut Headset, st: &mut Status) -> Result<(), Error> {
    match h.get(query(0x21)) {
        Ok(r) => match r.payload.first() {
            Some(&b) if b <= 100 => {
                st.battery = Some(b);
                st.online = true;
            }
            _ => st.online = false,
        },
        Err(e) if receiver_gone(&e) => return Err(e),
        Err(_) => {
            st.online = false;
            return Ok(());
        }
    }
    if let Ok(r) = h.get(query(0x2A)) {
        st.charging = r.payload.first().is_some_and(|&c| c > 0);
    }
    if let Ok(r) = h.get(query(0x13)) {
        st.preset = r.payload.first().copied();
    }
    Ok(())
}

/// Rewrites the Custom slot if it no longer holds `mine`, keeping whichever preset is selected.
fn repair_my_eq(h: &mut Headset, mine: [i8; 10], st: &mut Status) {
    let Ok(r) = h.get(query(0x15)) else { return };
    let stored: Vec<i8> = r.payload.iter().map(|&b| b as i8).collect();
    if stored == mine {
        return;
    }
    let preset = h.get(query(0x13)).ok().and_then(|r| r.payload.first().copied());
    crate::log::line(&format!("Custom EQ was overwritten ({stored:?}); restoring {mine:?}"));
    match h.write_curve(mine) {
        Ok(()) => {
            // write_curve selects Custom; put back what the user had selected.
            if let Some(p) = preset.filter(|&p| p != 0xFF) {
                let _ = h.set(Set::Preset(p));
            }
            st.preset = preset.or(Some(0xFF));
        }
        Err(e) => crate::log::line(&format!("Custom EQ repair failed: {e}")),
    }
}

/// Sleeps up to `d`, waking early to handle a quit.
fn wait_for_cmd(rx: &Receiver<Cmd>, d: Duration) {
    if let Ok(Cmd::Quit) = rx.recv_timeout(d) {
        std::process::exit(0);
    }
}
