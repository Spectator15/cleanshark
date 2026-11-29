//! Headset thread for the settings window: reads every setting and applies changes.

use cleanshark::device::{Error, Headset};
use cleanshark::protocol::{self, Set};
use hidapi::HidApi;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Full {
    pub receiver: bool,
    pub online: bool,
    pub wired: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub preset: Option<u8>,
    pub eq_on: bool,
    pub curve: Option<[i8; 10]>,
    pub sidetone: bool,
    pub sidetone_level: u8,
    pub sleep: Option<u8>,
    pub led: Option<u8>,
    pub synapse: bool,
    /// Last failed change, shown quietly in the window.
    pub error: Option<String>,
}

pub enum Cmd {
    Set(Set),
    Curve([i8; 10]),
}

pub struct Link {
    pub tx: Sender<Cmd>,
    pub state: Arc<Mutex<Full>>,
}

pub fn start(ctx: egui::Context) -> Link {
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(Mutex::new(Full::default()));
    let s2 = state.clone();
    std::thread::Builder::new().name("window-headset".into()).spawn(move || run(rx, s2, ctx)).expect("spawn");
    Link { tx, state }
}

fn get1(h: &mut Headset, cmd: u8, local: bool) -> Result<Vec<u8>, Error> {
    let q = protocol::HEADSET_QUERIES
        .iter()
        .chain(protocol::RECEIVER_QUERIES)
        .find(|q| q.cmd == cmd && q.local == local)
        .expect("known query");
    h.get(q).map(|r| r.payload)
}

fn read_all(h: &mut Headset, st: &mut Full) -> Result<(), Error> {
    let b = match get1(h, 0x21, false) {
        Ok(p) => p,
        Err(e @ Error::Hid(_)) => return Err(e),
        Err(_) => {
            st.online = false;
            return Ok(());
        }
    };
    st.online = true;
    st.battery = b.first().copied().filter(|&v| v <= 100);
    let first = |h: &mut Headset, cmd: u8, local: bool| get1(h, cmd, local).ok().and_then(|p| p.first().copied());
    st.charging = first(h, 0x2A, false).is_some_and(|v| v > 0);
    st.preset = first(h, 0x13, false);
    st.eq_on = first(h, 0x1E, false).is_some_and(|v| v > 0);
    if let Ok(p) = get1(h, 0x15, false) {
        if p.len() == 10 {
            let mut c = [0i8; 10];
            for (d, s) in c.iter_mut().zip(&p) {
                *d = *s as i8;
            }
            st.curve = Some(c);
        }
    }
    st.sidetone = first(h, 0x18, false).is_some_and(|v| v > 0);
    st.sidetone_level = first(h, 0x19, false).unwrap_or(0).min(15);
    st.sleep = first(h, 0x2C, false);
    st.led = if h.wired { None } else { first(h, 0x66, true) };
    st.synapse = crate::synapse::running();
    Ok(())
}

fn apply(st: &mut Full, s: Set) {
    match s {
        Set::Preset(p) => {
            st.preset = Some(p);
            st.eq_on = true;
        }
        Set::EqEnabled(b) => st.eq_on = b,
        Set::Curve(c) => st.curve = Some(c),
        Set::Sidetone(b) => st.sidetone = b,
        Set::SidetoneLevel(l) => st.sidetone_level = l,
        Set::SleepMinutes(m) => st.sleep = Some(m),
        Set::Dnd(_) => {}
        Set::ReceiverLed(l) => st.led = Some(l),
    }
}

fn run(rx: Receiver<Cmd>, state: Arc<Mutex<Full>>, ctx: egui::Context) {
    let Ok(mut api) = HidApi::new() else { return };
    let mut headset: Option<Headset> = None;
    let mut st = Full::default();
    let mut next_read = Instant::now();
    let publish = |st: &Full| {
        let mut cur = state.lock().unwrap();
        if *cur != *st {
            *cur = st.clone();
            ctx.request_repaint();
        }
    };
    loop {
        if headset.is_none() {
            let _ = api.refresh_devices();
            match Headset::open(&api) {
                Ok(h) => {
                    st.receiver = true;
                    st.wired = h.wired;
                    headset = Some(h);
                    next_read = Instant::now();
                }
                Err(_) => {
                    st = Full::default();
                    publish(&st);
                    // Drain commands so they do not pile up while unplugged.
                    if let Ok(_c) = rx.recv_timeout(Duration::from_secs(2)) {}
                    continue;
                }
            }
        }
        let h = headset.as_mut().unwrap();

        while let Ok(cmd) = rx.try_recv() {
            st.error = None;
            let r = match cmd {
                Cmd::Set(s) => {
                    let mut r = h.set(s);
                    if r.is_ok() {
                        if let Set::Preset(_) = s {
                            r = h.set(Set::EqEnabled(true));
                        }
                    }
                    r.map(|_| s)
                }
                Cmd::Curve(c) => h.write_curve(c).map(|_| {
                    // Edited in the window: this is now the curve cleanshark protects.
                    crate::config::set_my_eq(c);
                    Set::Curve(c)
                }),
            };
            match r {
                Ok(s) => {
                    apply(&mut st, s);
                    if let Set::Curve(_) = s {
                        st.preset = Some(0xFF);
                        st.eq_on = true;
                    }
                }
                Err(e) => st.error = Some(e.to_string()),
            }
            publish(&st);
        }

        if Instant::now() >= next_read || h.saw_event {
            h.saw_event = false;
            if let Err(e) = read_all(h, &mut st) {
                crate::log::line(&format!("window: receiver lost: {e}"));
                headset = None;
                st = Full::default();
                publish(&st);
                continue;
            }
            publish(&st);
            next_read = Instant::now() + if st.online { Duration::from_secs(20) } else { Duration::from_secs(5) };
        }

        match h.wait_event(Duration::from_millis(100)) {
            Ok(Some(ev)) if ev.cmd == 0x13 => {
                st.preset = ev.payload.first().copied();
                // A button press may switch to a curve we have not read yet; re-read everything soon.
                next_read = Instant::now();
                publish(&st);
            }
            Ok(_) => {}
            Err(_) => {
                headset = None;
                st = Full::default();
                publish(&st);
            }
        }
    }
}
