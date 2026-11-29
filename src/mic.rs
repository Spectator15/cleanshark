//! Windows microphone volume for the headset's mic (Core Audio), on its own COM thread.
//! This is the same setting as Windows Sound settings > Input > volume.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ};

/// Matches the capture endpoint Windows creates for the headset: "Microphone (Razer BlackShark V2 HS 2.4)".
const NAME_HINT: &str = "BlackShark V2 HS";

pub struct Mic {
    pub tx: Sender<u8>,
    /// Current volume in percent, None if the headset mic is not present.
    pub volume: Arc<Mutex<Option<u8>>>,
}

pub fn start(ctx: egui::Context) -> Mic {
    let (tx, rx) = mpsc::channel::<u8>();
    let volume = Arc::new(Mutex::new(None));
    let v2 = volume.clone();
    std::thread::Builder::new()
        .name("mic".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut ep: Option<IAudioEndpointVolume> = None;
            loop {
                if ep.is_none() {
                    ep = find();
                }
                // Apply the newest requested level (skip stale ones while a slider is dragged).
                let mut want = None;
                while let Ok(v) = rx.try_recv() {
                    want = Some(v);
                }
                let mut now = None;
                if let Some(e) = &ep {
                    if let Some(v) = want {
                        let _ = unsafe { e.SetMasterVolumeLevelScalar(v as f32 / 100.0, std::ptr::null()) };
                    }
                    match unsafe { e.GetMasterVolumeLevelScalar() } {
                        Ok(s) => now = Some((s * 100.0).round().clamp(0.0, 100.0) as u8),
                        Err(_) => ep = None, // device unplugged; look again next round
                    }
                }
                {
                    let mut cur = v2.lock().unwrap();
                    if *cur != now {
                        *cur = now;
                        ctx.request_repaint();
                    }
                }
                // Wake early when the slider moves; otherwise re-read about once a second
                // so changes made in Windows settings show up too.
                if let Ok(v) = rx.recv_timeout(Duration::from_millis(if ep.is_some() { 1000 } else { 3000 })) {
                    let _ = unsafe { ep.as_ref().map(|e| e.SetMasterVolumeLevelScalar(v as f32 / 100.0, std::ptr::null())) };
                }
            }
        })
        .expect("spawn mic thread");
    Mic { tx, volume }
}

fn find() -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let all = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).ok()?;
        for i in 0..all.GetCount().ok()? {
            let Ok(dev) = all.Item(i) else { continue };
            let Ok(store) = dev.OpenPropertyStore(STGM_READ) else { continue };
            let Ok(name) = store.GetValue(&PKEY_Device_FriendlyName) else { continue };
            if name.to_string().contains(NAME_HINT) {
                return dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
            }
        }
        None
    }
}
