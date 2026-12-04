//! Prints the Windows volume of every active playback and recording device (read-only).

#[cfg(windows)]
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
#[cfg(windows)]
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
#[cfg(windows)]
use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender};
#[cfg(windows)]
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ};

#[cfg(not(windows))]
fn main() {
    eprintln!("volumes: Windows only (on Linux use `pactl list short sources`)");
}

#[cfg(windows)]
fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        for (flow, label) in [(eRender, "playback"), (eCapture, "recording")] {
            let flow: EDataFlow = flow;
            let all = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE).unwrap();
            for i in 0..all.GetCount().unwrap() {
                let dev = all.Item(i).unwrap();
                let name = dev.OpenPropertyStore(STGM_READ).unwrap().GetValue(&PKEY_Device_FriendlyName).unwrap().to_string();
                let v: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).unwrap();
                let s = v.GetMasterVolumeLevelScalar().unwrap();
                let db = v.GetMasterVolumeLevel().unwrap();
                let mute = v.GetMute().unwrap().as_bool();
                println!("{label:<9} {:>3}%  {db:>6.1} dB  {}  {name}", (s * 100.0).round(), if mute { "MUTED" } else { "     " });
            }
        }
    }
}
