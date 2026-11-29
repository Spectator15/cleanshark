//! csdiag: read-only diagnostic for the BlackShark V2 HyperSpeed.
//! It only ever sends GET commands from protocol.rs; there is no write path.

use cleanshark::device::{self, Headset};
use cleanshark::protocol::{self, Query, Set};
use hidapi::HidApi;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SNAP_DIR: &str = "snapshots";

/// Every writable setting, as read from the headset.
#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    preset: u8,
    eq_enabled: bool,
    curve: [i8; 10],
    sidetone: bool,
    sidetone_level: u8,
    sleep: u8,
    dnd: bool,
    led: Option<u8>,
}

fn byte(h: &mut Headset, cmd: u8) -> Result<u8, String> {
    let q = protocol::HEADSET_QUERIES
        .iter()
        .chain(protocol::RECEIVER_QUERIES)
        .find(|q| q.cmd == cmd && (cmd != 0x66 || q.local))
        .ok_or("unknown query")?;
    let r = h.get(q).map_err(|e| format!("{} -> {e}", q.name))?;
    r.payload.first().copied().ok_or(format!("{}: empty reply", q.name))
}

fn take_snapshot(h: &mut Headset) -> Result<Snapshot, String> {
    let curve_q = protocol::HEADSET_QUERIES.iter().find(|q| q.cmd == 0x15).unwrap();
    let c = h.get(curve_q).map_err(|e| format!("curve -> {e}"))?.payload;
    if c.len() != 10 {
        return Err(format!("curve has {} bands", c.len()));
    }
    let mut curve = [0i8; 10];
    for (d, s) in curve.iter_mut().zip(&c) {
        *d = *s as i8;
    }
    Ok(Snapshot {
        preset: byte(h, 0x13)?,
        eq_enabled: byte(h, 0x1E)? != 0,
        curve,
        sidetone: byte(h, 0x18)? != 0,
        sidetone_level: byte(h, 0x19)?,
        sleep: byte(h, 0x2C)?,
        dnd: byte(h, 0x27)? != 0,
        led: if h.wired { None } else { Some(byte(h, 0x66)?) },
    })
}

impl Snapshot {
    fn to_text(&self) -> String {
        let curve: Vec<String> = self.curve.iter().map(|v| v.to_string()).collect();
        let mut s = format!(
            "preset={}\neq_enabled={}\ncurve={}\nsidetone={}\nsidetone_level={}\nsleep={}\ndnd={}\n",
            self.preset, self.eq_enabled as u8, curve.join(" "), self.sidetone as u8, self.sidetone_level, self.sleep, self.dnd as u8
        );
        if let Some(l) = self.led {
            s += &format!("led={l}\n");
        }
        s
    }

    fn from_text(t: &str) -> Result<Snapshot, String> {
        let get = |k: &str| -> Result<&str, String> {
            t.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(str::trim).ok_or(format!("missing {k}"))
        };
        let num = |k: &str| -> Result<u8, String> { get(k)?.parse().map_err(|_| format!("bad {k}")) };
        let bands: Vec<i8> = get("curve")?.split_whitespace().map(|v| v.parse().map_err(|_| "bad curve".to_string())).collect::<Result<_, _>>()?;
        let curve: [i8; 10] = bands.try_into().map_err(|_| "curve needs 10 bands".to_string())?;
        Ok(Snapshot {
            preset: num("preset")?,
            eq_enabled: num("eq_enabled")? != 0,
            curve,
            sidetone: num("sidetone")? != 0,
            sidetone_level: num("sidetone_level")?,
            sleep: num("sleep")?,
            dnd: num("dnd")? != 0,
            led: get("led").ok().and_then(|v| v.parse().ok()),
        })
    }
}

fn snapshot(api: &HidApi) -> i32 {
    let Some(mut h) = open(api) else { return 1 };
    let snap = match take_snapshot(&mut h) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("snapshot failed, nothing saved: {e}");
            return 1;
        }
    };
    let _ = std::fs::create_dir_all(SNAP_DIR);
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let path = Path::new(SNAP_DIR).join(format!("snapshot-{secs}.txt"));
    if let Err(e) = std::fs::write(&path, snap.to_text()) {
        eprintln!("could not write {}: {e}", path.display());
        return 1;
    }
    print!("{}", snap.to_text());
    println!("\nsaved {}", path.display());
    0
}

fn newest_snapshot() -> Option<PathBuf> {
    std::fs::read_dir(SNAP_DIR)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn report(label: &str, r: Result<(), device::SetError>) -> bool {
    match r {
        Ok(()) => {
            println!("  ok    {label}");
            true
        }
        Err(e) => {
            println!("  FAIL  {label}: {e}");
            false
        }
    }
}

fn restore(api: &HidApi, file: Option<&str>) -> i32 {
    let path = match file.map(PathBuf::from).or_else(newest_snapshot) {
        Some(p) => p,
        None => {
            eprintln!("no snapshot found in {SNAP_DIR}/");
            return 1;
        }
    };
    let snap = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Snapshot::from_text(&t)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {}: {e}", path.display());
            return 1;
        }
    };
    let Some(mut h) = open(api) else { return 1 };
    println!("restoring {}", path.display());
    let mut ok = true;
    // The curve sequence turns EQ on and selects Custom, so preset and EQ state are restored after it.
    ok &= report("custom curve", h.write_curve(snap.curve));
    ok &= report("preset", h.set(Set::Preset(snap.preset)));
    ok &= report("eq enabled", h.set(Set::EqEnabled(snap.eq_enabled)));
    ok &= report("mic monitoring", h.set(Set::Sidetone(snap.sidetone)));
    ok &= report("mic monitoring level", h.set(Set::SidetoneLevel(snap.sidetone_level)));
    ok &= report("sleep after", h.set(Set::SleepMinutes(snap.sleep)));
    ok &= report("bt do-not-disturb", h.set(Set::Dnd(snap.dnd)));
    if let (Some(l), false) = (snap.led, h.wired) {
        ok &= report("receiver light", h.set(Set::ReceiverLed(l)));
    }
    match take_snapshot(&mut h) {
        Ok(now) if now == snap => println!("\nverified: headset matches the snapshot exactly"),
        Ok(now) => {
            println!("\nWARNING: headset differs from the snapshot\nnow:\n{}", now.to_text());
            ok = false;
        }
        Err(e) => {
            println!("\ncould not verify: {e}");
            ok = false;
        }
    }
    if ok { 0 } else { 1 }
}

fn write_eq(api: &HidApi, vals: &[String]) -> i32 {
    let bands: Result<Vec<i8>, _> = vals.iter().flat_map(|v| v.split_whitespace()).map(str::parse::<i8>).collect();
    let bands: [i8; 10] = match bands.ok().and_then(|b| b.try_into().ok()) {
        Some(b) => b,
        None => {
            eprintln!("give exactly 10 whole numbers between -9 and 6");
            return 1;
        }
    };
    let Some(mut h) = open(api) else { return 1 };
    if report("custom curve written, EQ on, Custom selected", h.write_curve(bands)) { 0 } else { 1 }
}

fn set_preset(api: &HidApi, name: Option<&str>) -> i32 {
    let p = match name {
        Some("flat") => 0x00,
        Some("game") => 0x07,
        Some("music") => 0x08,
        Some("movie") => 0x09,
        Some("custom") => 0xFF,
        _ => {
            eprintln!("preset must be flat, game, music, movie or custom");
            return 1;
        }
    };
    one_set(api, Set::Preset(p))
}

fn one_set(api: &HidApi, s: Set) -> i32 {
    sets(api, &[s])
}

fn sets(api: &HidApi, list: &[Set]) -> i32 {
    let Some(mut h) = open(api) else { return 1 };
    let mut ok = true;
    for s in list {
        ok &= report(&format!("{s:?}"), h.set(*s));
    }
    if ok { 0 } else { 1 }
}

fn usage_err(msg: &str) -> i32 {
    eprintln!("usage: csdiag {msg}");
    1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("read");
    let raw = args.iter().any(|a| a == "--raw");
    let api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("could not start HID: {e}");
            std::process::exit(1);
        }
    };
    let code = match cmd {
        "scan" => scan(&api),
        "read" => read(&api, raw),
        "watch" => watch(&api, args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60)),
        "listen" => listen(&api, args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60)),
        "snapshot" => snapshot(&api),
        "restore" => restore(&api, args.get(1).map(String::as_str)),
        "eq" => write_eq(&api, &args[1..]),
        "preset" => set_preset(&api, args.get(1).map(String::as_str)),
        "monitor" => match (args.get(1).map(String::as_str), args.get(2).and_then(|v| v.parse().ok())) {
            (Some("on"), Some(level)) => sets(&api, &[Set::SidetoneLevel(level), Set::Sidetone(true)]),
            (Some("on"), None) => one_set(&api, Set::Sidetone(true)),
            (Some("off"), _) => one_set(&api, Set::Sidetone(false)),
            _ => usage_err("monitor on [0-15] | monitor off"),
        },
        "sleep" => match args.get(1).and_then(|v| v.parse().ok()) {
            Some(m) => one_set(&api, Set::SleepMinutes(m)),
            None => usage_err("sleep <minutes 0-255, 0 = never>"),
        },
        "led" => match args.get(1).and_then(|v| v.parse().ok()) {
            Some(l) => one_set(&api, Set::ReceiverLed(l)),
            None => usage_err("led <0 off | 1 link | 2 battery | 3 low-battery warning>"),
        },
        "dnd" => match args.get(1).map(String::as_str) {
            Some("1") | Some("on") => one_set(&api, Set::Dnd(true)),
            Some("0") | Some("off") => one_set(&api, Set::Dnd(false)),
            _ => usage_err("dnd on|off"),
        },
        "eq-on" => one_set(&api, Set::EqEnabled(true)),
        "eq-off" => one_set(&api, Set::EqEnabled(false)),
        _ => {
            println!("csdiag scan            list Razer HID collections and the one cleanshark uses");
            println!("csdiag read [--raw]   read every setting (read-only)");
            println!("csdiag watch [secs]   show battery and EQ preset changes (press the EQ button)");
            println!("csdiag listen [secs]  sends nothing; prints every frame the headset sends on any Razer collection");
            println!("csdiag snapshot       save every writable setting to snapshots/ (do this before any change)");
            println!("csdiag restore [file] put a snapshot back (default: the newest)");
            println!("csdiag eq 0 1 1 0 0 0 1 1 0 0   write the custom curve (dB, -9..6) and turn the headset EQ on");
            println!("csdiag preset flat|game|music|movie|custom");
            println!("csdiag eq-on | eq-off");
            0
        }
    };
    std::process::exit(code);
}

fn scan(api: &HidApi) -> i32 {
    let mut any = false;
    for d in api.device_list().filter(|d| d.vendor_id() == protocol::VID) {
        any = true;
        let mark = if device::is_control_interface(d) { "  <- control interface" } else { "" };
        println!(
            "{:04x}:{:04x} if={} usage={:04x}:{:04x} {}{}",
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
            d.usage(),
            d.product_string().unwrap_or("?"),
            mark
        );
    }
    if !any {
        println!("no Razer HID devices found");
        return 1;
    }
    0
}

fn open(api: &HidApi) -> Option<Headset> {
    match Headset::open(api) {
        Ok(h) => {
            println!("opened {} ({})\n", if h.wired { "USB-C cable 1532:056e" } else { "receiver 1532:0565" }, h.path);
            Some(h)
        }
        Err(e) => {
            eprintln!("{e}");
            None
        }
    }
}

fn show(h: &mut Headset, q: &Query, raw: bool) -> bool {
    let res = h.get(q);
    let ok = res.is_ok();
    match res {
        Ok(r) => println!("  {:<22} {}", q.name, protocol::decode(q.kind, &r.payload)),
        Err(e) => println!("  {:<22} -- {e}", q.name),
    }
    if raw {
        for f in &h.last_raw {
            println!("      raw: {}", device::hex(f));
        }
    }
    ok
}

fn read(api: &HidApi, raw: bool) -> i32 {
    let Some(mut h) = open(api) else { return 1 };
    if !h.wired {
        println!("receiver");
        for q in protocol::RECEIVER_QUERIES {
            show(&mut h, q, raw);
        }
        println!();
    }
    println!("headset");
    let mut answered = 0;
    for q in protocol::HEADSET_QUERIES {
        if show(&mut h, q, raw) {
            answered += 1;
        }
    }
    if answered == 0 {
        println!("\nThe headset did not answer. Is it switched on? If Synapse is running, try quitting it and run again.");
        return 2;
    }
    0
}

/// Passive: opens every HID collection of the receiver/cable and prints whatever arrives.
/// Sends nothing at all. Replies to Synapse's own requests also show up here.
fn listen(api: &HidApi, secs: u64) -> i32 {
    let mut devs = Vec::new();
    for d in api.device_list().filter(|d| {
        d.vendor_id() == protocol::VID && (d.product_id() == protocol::PID_RECEIVER || d.product_id() == protocol::PID_WIRED)
    }) {
        let label = format!("{:04x}:{:04x}", d.usage_page(), d.usage());
        match d.open_device(api) {
            Ok(dev) => {
                let _ = dev.set_blocking_mode(false);
                println!("listening on {label}");
                devs.push((label, dev));
            }
            Err(e) => println!("cannot open {label}: {e}"),
        }
    }
    if devs.is_empty() {
        return 1;
    }
    println!("\nlistening for {secs} s (sending nothing); press the EQ button now\n");
    let start = Instant::now();
    let end = start + Duration::from_secs(secs);
    let mut buf = [0u8; 64];
    while Instant::now() < end {
        let mut got = false;
        for (label, dev) in &devs {
            if let Ok(n) = dev.read(&mut buf) {
                if n > 0 {
                    got = true;
                    let t = start.elapsed().as_secs_f32();
                    let parsed = protocol::parse_reply(&buf[..n])
                        .map(|r| format!("  [cmd 0x{:02x} {:?} payload {}]", r.cmd, r.status, device::hex(&r.payload)))
                        .unwrap_or_default();
                    println!("{t:7.2}s {label}  {}{parsed}", device::hex(&buf[..n.min(24)]));
                }
            }
        }
        if !got {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    0
}

fn watch(api: &HidApi, secs: u64) -> i32 {
    let Some(mut h) = open(api) else { return 1 };
    let preset = protocol::HEADSET_QUERIES.iter().find(|q| q.cmd == 0x13).unwrap();
    let battery = protocol::HEADSET_QUERIES.iter().find(|q| q.cmd == 0x21).unwrap();
    println!("watching for {secs} s; press the EQ button on the headset\n");
    let end = Instant::now() + Duration::from_secs(secs);
    let (mut last_p, mut last_b) = (String::new(), String::new());
    while Instant::now() < end {
        let p = h.get(preset).map(|r| protocol::decode(preset.kind, &r.payload)).unwrap_or_else(|e| e.to_string());
        let b = h.get(battery).map(|r| protocol::decode(battery.kind, &r.payload)).unwrap_or_else(|e| e.to_string());
        if p != last_p || b != last_b {
            println!("  preset {p:<16} battery {b}");
            last_p = p;
            last_b = b;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    0
}
