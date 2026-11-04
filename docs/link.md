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
