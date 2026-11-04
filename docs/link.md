# Carbonian Link: Android devices on a USB cable

Decided 03/11/2026 with the user ("gosto!"). What carbonian-screen started (docs/screen.md) becomes the first capability of a general link: a phone or a tablet
is a **device** of the machine, and what it has (screen, touch, sensors, camera, flash, microphone, buttons, battery) is read or used through one cable, with no adb,
no tethering, no network. Several devices at once (the user has more than one Android and wants them as a family).

## Principles it keeps

- **One app, one link.** Android lets one app hold the accessory, and an app reads the camera and the microphone while it is in front. The screen app is in front
  all the time, so it carries every capability. No Java: a NativeActivity in Rust and the NDK (no Service class can exist), JNI by hand where the NDK has no API.
- **Nothing runs unless asked.** A capability is off until a consumer on the machine asks for it (reference counted, off when the last leaves); the app shows an
  indicator while the camera, the microphone or a sensor stream is on; nothing leaves the machine (principle 10). Idle costs nothing: no polling, no timers; the
  daemon is woken by the USB bus (hotplug), the clients by their sockets.
- **One program per job.** The daemon that owns the cable moves frames and keeps the registry; the screen, the microphone, the camera, the sensors are clients.
- **The Pi 2 is the floor.** The daemon is small (Rust, no runtime); what is heavy (encoding, camera, audio) runs only while somebody uses it.

## The wire between the device and the daemon

The AOA stream (devtools/usb-aoa): frames of `[channel u8][length u32 BE][payload]`.

| channel | direction | what |
|---|---|---|
| 0 control | both | lines. The daemon asks, the app answers and ends the answer with a line `end`. The app also says things on its own: `t ACTION ID X Y` (touch), `k KEY down\|up` (a button), `s NAME T v1 v2 v3` (a sensor sample), `b LEVEL STATUS TEMP` |
| 1 picture | daemon to device | a message of the TCP transport: 4 bytes of length, the 40-byte header (frame id u32, time ns u64, zeros), one access unit |
| 2 camera | device to daemon | (later) H.264 units, the same message |
| 3 audio | device to daemon | (later) Opus packets |

Control lines the app understands: `hello`, `info`, `size WxH`, `fit ...`, `codec NAME`, `touch on|off`, `get`, `sensor NAME on RATE|off`, `keys on|off`, `torch on|off`,
`camera ID on|off`, `mic on|off`, `battery on|off`, `quit`. `hello` answers `hello ID MODEL WxH DPI ORIENTATION codecs=h264,hevc caps=screen,sensors,keys,battery`
(codecs as docs/screen.md; caps: what this app build and device can do now). `info` answers key value lines: `manufacturer`, `model`, `android`, `abi`, `ram_mb`,
`display WxH DPI`, `battery LEVEL STATUS TEMP`, one `sensor NAME VENDOR TYPE MIN_DELAY_US MAX_RANGE RESOLUTION` per sensor, one `camera ID FACING` per camera, `torch yes|no`.

## carbonian-linkd (Rust; devtools/link/linkd)

Owns the USB: hotplug (rusb, one thread waiting in libusb's event loop), the AOA switch (as screen/carbonian-screend.c did), the interface, one reader thread per
device, one writer. It keeps the registry (id, model, size, caps, codecs, state) and the unsolicited lines' subscribers. A device with no app answering is retried with
a growing wait. Its socket: `$XDG_RUNTIME_DIR/carbonian/link.sock` (mode 600). One line protocol; a connection is one thing:

- `list`: `device ID MODEL WxH caps=... codecs=...` per device, then `end`.
- `watch`: the devices now as `up ...`, then `up ...` / `down ID` as they come and go, until the client leaves.
- `ctl ID LINE`: sends LINE on channel 0 and returns the answer (to its `end`), or `error ...`. Requests to one device are taken in turn.
- `video ID`: answers `ok`, then the client writes picture messages and they go out on channel 1; the end of the connection ends it.
- `events ID [FIRSTWORD ...]`: answers `ok`, then the lines the device says on its own (`t`, `k`, `s`, `b`), only those whose first word is listed (all when none).
- `stream ID sensor NAME HZ` | `stream ID keys` | `stream ID battery` | `stream ID torch CAMERA`: switches the thing on on the device for as long as the connection lives and sends its lines. Reference counted
  in the daemon (`Dev::lease`): on for the first client (the highest rate asked), the rate follows who is left, off when the last lets go; a refusal (no such sensor) comes back as `error ...`.

## The clients

- `carbonian-screend` (shell repo): the screen. A client of the daemon: `watch` for devices with `caps=screen`, makes the virtual output, captures and encodes, sends
  `video`, reads `events ID t` for the touches. It no longer touches USB.
- `carbonian-device` (new): `list`, `info ID`, `watch`, `sensors ID`, `torch ID on|off`: the family of devices at a glance.
- Later: the device's microphone as a PipeWire source, its camera as a PipeWire video node (any program uses them), tools for carbonian-mcp (read a phone's sensor, the
  battery, flash), widgets (battery, light).

## Done (03/11/2026, on a Galaxy Tab S6 Lite)

The daemon, `carbonian-device list|info|watch|ctl|events|sensors|sensor|keys|battery`, `info` (identity, memory, display, battery, 27 sensors, 2 cameras), sensors live (an accelerometer at 20 Hz: lines
`s ICM42605M_Accelerometer TIMESTAMP_NS X Y Z`, off on the device when the last client leaves), buttons (`k volume_up down`), the battery by the sticky broadcast through JNI
(`b 74 2 289 2`: level, status, tenths of a degree, plugged), screend as a client. The device's JNI references are kept in frames (an attached thread never returns to Java).
At rest: the daemon 0 ticks, 1 wake-up a second.

## Torch (03/11/2026)

`torch CAMERA on|off` on the device (CameraManager.setTorchMode through JNI: the NDK has no torch API and the system asks for no permission); `caps` has `torch` when a camera has a flash
(`info`: `camera 0 back flash=yes`; the flash tag of the NDK's metadata is 0x50000). In the daemon the torch is leased like a sensor: `stream ID torch CAMERA` holds it, the flash goes
off when the connection ends, whatever ends it (`carbonian-device torch ID [CAMERA] [SECONDS]`). Tried on a Galaxy A70.

## Order

1. The daemon, `list`/`watch`/`ctl`/`video`/`events`; the screen app answers `info`; screend a client; `carbonian-device list|info`.
2. Sensors, buttons, battery (events).
3. Camera and torch. 4. Microphone.

Open: the app's name is **Carbonian Link** (the package stays org.carbonian.screen so the permissions given stay); a device used for the screen only needs no permission at all.

## Packaging (03/11/2026)

`carbonian-link` (carbonian-linkd, carbonian-device, the unit `carbonian-link.service`, the udev rule `70-carbonian-link.rules`, man pages) and `carbonian-arrange` are Rust packages of
rust-deb.sh, members of the root workspace (one Cargo.lock; rusb 0.9 and wayland-client 0.31 are new in it). The daemon is built with the `release-unwind` profile (a panic in a client's
thread must not end the cable's owner). rusb needs `libusb-1.0-0-dev` and `libudev-dev` of the port's architecture in the Rust build environment (libusb1-sys, pkg-config; a
sysroot with the armhf libraries, `-Wl,-rpath-link`, as the Pi session found); at run time libusb-1.0-0 and libudev1. `carbonian-screen` (arch all, the app's APK and the screen unit)
depends on carbonian-link and on carbonian-shell >= 0.24.88 (screend, `screen add ... replace`, `display place`). Tethering is gone: the NetworkManager hook went with it.

## The Pi 2 and a Galaxy A70 (03/11/2026)

The first device on the Pi (the Galaxy A70, SM-A705MN, Android 11; `caps=screen,info,sensors,keys,battery,camera,torch`). The screen side, the accessory
held open by a stale app session, the soak and the power are in docs/screen.md ("A real phone on the Pi").

**The accessory protocol has no data format.** AOA defines only the switch, as control requests on endpoint 0: 51 `GET_PROTOCOL`, 52 `SEND_STRING`
(manufacturer, model, description, version, URI, serial: Android picks the app by them), 53 `START`; AOA 2 adds 54 to 57 (the host registers a HID device
the phone uses: the host as the phone's keyboard or mouse) and 58 (USB audio to the host, gone since Android 8). After `START` there is one raw byte pipe,
a bulk endpoint each way (512-byte packets on USB 2.0). So: no messages (the bus joins and splits writes as it likes: the reader must frame them, hence the
`[channel][length]` frames), a write of a multiple of 512 bytes ends with a zero-length packet, the phone's accessory driver works in 16 KB requests (read
with a buffer that big), and one app at a time holds the node, exclusively.

**The Pi's USB, what the link goes through** (lsusb -t, /sys/module/dwc_otg/parameters, /sys/kernel/debug/usb/devices):
- The SoC's DWC OTG controller, one port, 480 Mbit/s, driven by the Raspberry Pi's `dwc_otg` (not mainline dwc2): FIQ on (`fiq_enable`, `fiq_fsm_enable`,
  `fiq_fsm_mask=15`: the split and periodic work in a fast interrupt), `microframe_schedule=Y`, `nak_holdoff=8`, the channels, DMA and FIFOs left to the
  hardware (-1), no LPM. It has no transfer queue of its own: the kernel programs every transfer, so many small ones cost the CPU.
- Behind it the SMSC LAN9514 hub (0424:9514, 5 ports): port 1 the Ethernet (smsc95xx), the other four the sockets. Everything shares the 480 Mbit/s and one
  power switch.
- The phone in accessory mode: interface 0 (the accessory, bulk 0x81 in, 0x01 out) and, with USB debugging on, interface 1 (adb, 0x82/0x02), both through
  `usbfs` (`/dev/bus/usb/001/00N`, opened by the udev rule's uaccess). usbcore: `usbfs_memory_mb=16`, `autosuspend=2` (the phone's `power/control` is on).

**Sensors.** 35 on the A70 (STMicro lsm6dsm accelerometer and gyroscope up to 208 and 416 Hz, AKM ak0991x magnetometer 100 Hz, AMS TCS3701 light and colour
temperature, Sensortek proximity, an ABOV grip sensor, a Hall sensor, Qualcomm's fused gravity, linear acceleration and rotation vectors, Samsung's
steps, tilt, pick-up, pocket and call gestures). Found:
- **The rate asked is a hint.** Asked 10 Hz, the accelerometer and the gyroscope come at about 47 a second: Android runs a shared sensor at the fastest rate
  anyone asks (the phone itself, for the screen's rotation), and the app forwards every event. Open (app): keep to the rate asked, dropping the rest.
- **`info` gives 5 fields a sensor**, not the 6 above: `NAME VENDOR TYPE MIN_DELAY_US RESOLUTION`, the maximum range missing. Open (app).
- **The daemon is too dear under many streams.** With all 35 streamed (carbonian-sensors, about 200 lines a second) carbonian-linkd took 50 to 83% of a core,
  the kernel logged `usb 1-1.3: usbfs: usb_submit_urb returned -121` about 20 times a second (2109 in two minutes; systemd-journald 25% of a core writing
  them), and the screen fell from 28 to 14 frames/s. Open (daemon): why its submits fail (-121, EREMOTEIO), and fewer, larger transfers: the app could put
  several lines in one frame, the daemon read in 16 KB transfers.

**`carbonian-sensors`** (a third program of carbonian-link, `devtools/link/src/bin/sensors.rs`): every sensor of a device, live, at once. It reads the
list from `ctl ID info` and opens one `stream ID sensor NAME HZ` for each, a thread each; the list groups them by nature from Android's type (motion and
orientation, light, proximity and touch, activity and gestures, the maker's own), each with its last values and unit, the samples a second it really gets
and the age of the last (sensors that report only on a change wait). On top, the touches: `touch on` and `events ID t`, the fingers down now (0 to 1 and
in the app's pixels, how long, how many moves), the events a second, the last downs and ups; leaving says `touch off` unless the device is a screen of the
shell then. Tried on the Pi with the A70: three fingers at once, about 87 events a second. Next: a view per nature (a level, a compass, a light meter).

**Touches, as they are and what a touch device would need.** The app sends every pointer with its id (`t down|move|up|cancel ID X Y`, a move for each
finger every frame), but no pressure, contact size, tool type (finger, stylus, eraser) or hover; Android's MotionEvent has all of them, so they are a few
words more on the line. On the A70 (no active pen) the pressure is an estimate from the contact's area; a tablet with an S Pen gives real pressure and hover.

**The device as an input device of the machine** (wanted: an external touch surface, even a drawing tablet). The ways there:
- AOA 2's HID is the other way round (the machine as the phone's keyboard or mouse).
- A real USB HID gadget on the phone needs root (the phone's USB configuration).
- Android 9's Bluetooth HID device profile needs no root, but the Pi 2 has no Bluetooth.
- **uinput on the machine** (the chosen way, not started): a client of the daemon makes `/dev/uinput` devices (a multitouch touchpad first, the shell's
  gestures working on it; then a tablet with pressure and tilt; the volume buttons as keys; a tilt gamepad or an air mouse from the motion sensors). To
  Linux and the shell they are hardware like any other (`/dev/input/event*`, libinput), as `carbonian-type` already is. It needs the touch line above to
  carry pressure, size, tool and hover first.
