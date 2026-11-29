# BlackShark V2 HyperSpeed protocol (MediaTek)

Working reference for cleanshark. Nothing here is guessed: every command below was taken from two
independent sources that both tested on real hardware, and cleanshark will re-verify each one on our
headset before relying on it (see "Verified on our unit" at the bottom).

## Sources

| Source | What it is | Licence | Trust |
|---|---|---|---|
| [justik13/razer-blackshark-v2-hyperspeed-webhid](https://github.com/justik13/razer-blackshark-v2-hyperspeed-webhid) | Original reverse engineering + browser (WebHID) controller | MIT | Verified on 0565 by the author |
| [openrazer PR #2974](https://github.com/openrazer/openrazer/pull/2974) (open, not merged) | Linux kernel driver, derived from justik13, cross-checked with bbesli/Synapse-for-Linux | GPL-2.0+ | Full read/write/readback validation on 0565 + 056E, firmware v1.7.0.0 (2026-10-27) |
| [HeyOkay/HaloBattery PR #437](https://github.com/HeyOkay/HaloBattery/pull/437) | Battery tray app, read-only 0x21/0x2A | see repo | Confirmed by an owner in issue #86 |
| [A1mAssist/OpenSynapse #27](https://github.com/A1mAssist/OpenSynapse/issues/27) | C# Synapse replacement; confirms "64-byte report ID 2 channel, transaction 0x60, dongle domain 0x80" | none stated | Confirmed by an owner on 0565 + 056E |
| [openrazer issue #2316](https://github.com/openrazer/openrazer/issues/2316) | Descriptors + raw USB captures of this headset (GegudeBR, 2025-05-15) | n/a | Backup if anything misbehaves |

cleanshark reimplements the protocol from these notes; it does not copy source files. The MIT notice for
justik13 goes in `THIRD_PARTY.md` when code lands.

**Not the V2 Pro protocol.** The BlackShark V2 Pro 2023 (1532:0555) uses a different ("PA"/MXIC) frame
format. URCA and blackshark-control are for that model and do not apply here.

## Device IDs

| PID | What | Domain for headset commands |
|---|---|---|
| `1532:0565` | 2.4 GHz receiver ("Razer BlackShark V2 HS 2.4", manufacturer MediaTek Inc) | `0x80` |
| `1532:056E` | Headset on USB-C cable | `0x00` (replies still say `0x80` on fw v1.7) |

When the cable is plugged in, the receiver stops answering for the headset; try the cable PID first.
The receiver can briefly enumerate as `0e8d:0003` during replug.

On our PC the receiver shows up on interface `MI_03` with several HID collections. Use only the one
with **usage page `0xFF14`, usage `0x0001`** (fallback `0xFF00`). Never open the audio, consumer-control
or telephony collections.

## Frame (64 bytes, offsets include the report ID, as hidapi sends/receives on Windows)

Request (host to device, HID **output** report):

```
[0]  0x02            report ID
[1]  0x00
[2]  0x60 | seq      seq = 5-bit rolling counter 0x00..0x1F
[6]  4 + count       length
[9]  domain          0x80 headset via receiver, 0x00 receiver-local or wired
[10] cmd             GET = cmd, SET = cmd | 0x80
[12] count           number of payload bytes (0, 1 or 10)
[13..] payload
[62] checksum        XOR of bytes [0..61]
[63] 0x00
```

Reply (device to host, HID **input** report):

```
[0]  0x02
[1]  status          0x02 OK, 0x01 busy, 0x04 timeout, 0x05 unsupported
[2]  & 0x1F = seq    must match the request
[6]  4 + count
[8]  0x80            headset address
[9]  domain          must match (wired PID may answer 0x80 to a 0x00 request)
[10] cmd             must match the request's cmd byte
[11] 0x01            ACK = "received", NOT "it worked"
[12] count           0..48
[13..] payload
[62] checksum        XOR of bytes [1..61]; accept it with or without 0x02 folded in
```

A SET succeeded only if: status `0x02`, ACK `0x01`, count `1`, payload `[0x00]`.
Timeout: 800 ms per exchange. One exchange at a time (mutex); never interleave.

## Commands

GET is the low code; SET is GET | 0x80. "Local" = always domain `0x00`, even through the receiver.

| GET | SET | What | Values | Notes |
|---|---|---|---|---|
| `0x00` | | Serial | 15 ASCII chars | local = receiver, 0x80 = headset |
| `0x02` | | Firmware | 4 bytes, vA.B.C.D | local = receiver, 0x80 = headset |
| `0x03` | | USB PID | | |
| `0x20` | | RF link up | 0/1 | local, receiver only |
| `0x21` | | Battery | 0..100 % | errors/timeouts if headset off; never invent a value |
| `0x2A` | | Charging | 0 / >0 | |
| `0x55` | | Mic mute switch | 0/1 | read only |
| `0x13` | `0x93` | EQ preset | `0x00` Flat, `0x07` Game, `0x08` Music, `0x09` Movie, `0xFF` Custom | after setting a preset, also SET `0x9E`=1 |
| `0x1E` | `0x9E` | EQ stage enabled | 0/1 | custom curves are ignored unless 1 |
| `0x15` | `0x95` | Custom 10-band curve | -9..+6 dB each | see EQ write below |
| `0x18` | `0x98` | Sidetone (mic monitoring) on | 0/1 | |
| `0x19` | `0x99` | Sidetone level | 0..15 | Synapse caps at 10 |
| `0x2C` | `0xAC` | Auto power-off | minutes 0..255, 0 = never | Synapse only offers 15/30/45/60 |
| `0x27` | `0xA7` | Bluetooth do-not-disturb | 0/1 | effect on BT calls untested |
| `0x66` | `0xE6` | Receiver LED | 0 off, 1 link, 2 battery, 3 low-battery warning | local, receiver only |

**Do not send `0x1D` / `0x9D`** ("audio enhancement"). justik13 lists it, but OpenRazer found that real
v1.7 hardware rejects it (status `0x05`). cleanshark never sends it.

EQ band frequencies: 31, 63, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz.

### Writing a custom EQ curve (exact order)

1. SET `0x9E` = 1 (EQ stage on)
2. SET `0x93` = `0xFF` (select Custom)
3. SET `0x95` = 10 bytes, each `dB + 5` (wire 0..15). Writing raw 0 would store -5 dB.
4. wait 40 ms
5. SET `0x93` = `0xFF` again (latches the new curve into the live audio path)
6. GET `0x15` and compare: readback is plain signed dB (no offset)

The curve is stored in the headset's flash. Debounce slider writes (at least 250 ms) so dragging a slider
does not hammer the flash. Game/Music/Movie curves live in ROM and cannot be overwritten.

## What lives where

On the headset (works without Synapse, also on phone/console): EQ presets and custom curve, sidetone,
sleep timer, mute switch, receiver LED.

In Synapse only (Windows software, lost if Synapse is uninstalled): THX Spatial Audio, mic noise gate,
voice clarity, mic EQ. (Per justik13; not independently tested.)

## Verified on our unit

Filled in by `csdiag`. Receiver and headset firmware: **v1.7.0.0** (same as the OpenRazer validation).
Control interface: `1532:0565`, MI_03, Col04, usage `ff14:0001`. Synapse was running during the reads and
did not interfere.

| Command | Read OK | Value on 2026-11-29 | Write + readback OK |
|---|---|---|---|
| 0x00 serial (local / headset) | yes / yes | both returned the same 15-char serial | n/a |
| 0x02 firmware (local / headset) | yes / yes | v1.7.0.0 / v1.7.0.0 | n/a |
| 0x20 link | yes | yes | n/a |
| 0x66 receiver LED | yes | 3 (low-battery warning) | |
| 0x21 battery | yes | 70 % (Synapse showed ~72 % earlier) | n/a |
| 0x2A charging | yes | no | n/a |
| 0x55 mic mute switch | yes | no | n/a |
| 0x13 EQ preset | yes | 0xFF Custom | |
| 0x1E EQ stage | yes | **0 (off)** | |
| 0x15 custom curve | yes | -5 -4 -4 -5 -5 -5 -4 -4 -5 -5 | |
| 0x18 sidetone on | yes | no | |
| 0x19 sidetone level | yes | 10 (Synapse slider showed 67/100, i.e. 10/15) | |
| 0x2C sleep | yes | 0 (never) | |
| 0x27 BT DND | yes | no | |

**Writes verified 2026-11-29 (Synapse app closed), each with readback, and confirmed by ear/eye:**
0x93 preset (Game audible), 0x9E EQ stage, 0x95 custom curve with +5 offset and latch sequence (tuned by
ear over several writes), 0x98/0x99 sidetone on + level 10 (own voice audible in the headset), 0xAC sleep 15 -> 0,
0xA7 DND on -> off, 0xE6 receiver LED 1 (dongle turned white). Full `csdiag restore` of a snapshot
put every value back and a fresh snapshot matched it exactly. 0x9D never sent.

**EQ button (2026-11-29, `csdiag listen` + `watch`, Synapse running):** the right-side button cycles the
onboard preset Custom (0xFF) -> Game (0x07) -> Movie (0x09) -> Music (0x08) -> Custom. Each press sends an
**unsolicited event** on the same `ff14` collection:

```
02 0a 60 NN 00 00 05 00 80 80 13 02 01 PP ...
   ^status 0x0A = event   ^NN event counter (0x18, 0x19, ...)   ^[11]=0x02 event, [12]=1 byte, PP = new preset
```

So cleanshark can listen for these instead of polling 0x13. Right after each event Synapse sends GET 0x1E
(three times, always reads 0) and a SET 0x93 (three times, replies `[00]` = success; 0x13 still reads the new
preset afterwards, so it re-applies the same preset). Synapse never enables 0x9E: the button acts as a
remote for Synapse's software EQ. Synapse's requests use the same 0x60|seq scheme and interleave with
ours; matching on seq + cmd + domain kept them apart.

**Finding:** the stored custom curve is exactly my Synapse curve (0 +1 +1 0 0 0 +1 +1 0 0) minus 5,
i.e. written without the +5 wire offset, and the onboard EQ stage is **off** while Synapse runs. So Synapse
applies the EQ in software and the headset's own EQ is bypassed; when Synapse exits it re-enables the EQ
stage with that 5 dB-low curve. cleanshark writes the curve with the +5 offset, enables 0x9E, and repairs
the curve if Synapse damages it again.
