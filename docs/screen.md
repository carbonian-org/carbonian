# carbonian-screen: phones and tablets as more screens

Started 03/11/2026 (the user: "no caso com fio, vamos? na prática nada limita de a gente ter um, dois, três celulares ou tablets que eu possuo de ser
uma tela a mais"). A wired second screen: a phone or a tablet on a USB cable shows an extra output of the desktop, and its touch comes back as the
pointer. Several at once. Built from what carbonian-vr-phone made (docs/vr.md, "A phone as the headset"), so read that first.

## What is reused as it is

| Piece | Where | Used for |
|---|---|---|
| NVENC called directly (CUDA and NVENC opened at run time, ffnvcodec headers only), one unit per frame, ~5 ms | monado `comp_phone_nvenc.c` | the encoder |
| the sender: a thread with a one-message mailbox (a stalled screen costs frames, never latency), reconnect, an IDR for a new viewer | monado `comp_window_phone.c` | the sender |
| finding the device: the neighbour of the USB tethering interface (rndis_host, cdc_ncm, cdc_ether), the route kept off the default | carbonian-vr-phone | one device per cable |
| the Android app, Rust and the NDK only: NativeActivity, hardware H.264 decoder into an AImageReader, EGLImage, immersive mode, input queue consumed | `hmd-native` | the app |
| the settings port, the clock synchronisation and the presentation timestamps | `phone-ctl`, the app | tuning and latency |
| the APK built by the factory, the release key, the user unit, `up`/`down`/`status` | carbonian-vr-phone | packaging |

## What is new

1. **An output of the desktop that is not a monitor** (carbonian-shell): a headless output (wlroots' `wlr_headless_backend`, added to the multi backend)
   of the device's size, placed in the layout (right of the laptop's screen, say), with windows that can be moved to it. One per device.
2. **Its frames to the encoder**: a client of ext-image-copy-capture-v1 (the shell has it, capture.c) in the daemon, or the shell itself; the daemon
   (`carbonian-screend`) takes the output's frames, encodes (NVENC) and sends them to that device.
3. **Touch back**: the app sends its touches (down, move, up, with the finger's id, in 0..1 of the screen); the daemon injects them through the shell's
   virtual pointer (wlr-virtual-pointer; real multi-touch needs a virtual touch: later). The continuity feature's injection is the base.
4. **Which device is which**: each cable makes a new `enx…` interface with a random MAC and a random subnet, so the address says nothing. The app has an id of its
   own (a UUID made at its first run) and answers `hello` with it, its model, its size in pixels and its density; `screens.conf` names the screens by that id.

## Protocol (the ports are the app's; the Dell connects, as with the headset)

- **7710 video**, a stream of messages: 4 bytes big endian (the rest's length), 40 bytes little endian (frame id u32, the Dell's monotonic time u64, 28 bytes
  unused: zero; the headset's header, so the decoder is the same), one H.264 access unit. The first unit after a connection is an IDR with the parameter sets.
- **7711 control and touch**, lines: `hello` answers `hello ID MODEL WxH DPI ORIENTATION`; `get`, `set KEY VALUE`, `save`, `clock`, `offset NS`, `stats`
  as the headset's (same port numbers shifted: 7703 there); after `touch on` the app sends `t ACTION ID X Y` (ACTION down|move|up|cancel; X, Y in 0..1).

## The size and the shape

The virtual output is made at the device's pixel size (what `hello` says) or smaller (`scale 0.75` renders less and the app scales up: a tablet's 2560x1600
at full size is 4 Mpixel, 60 frames/s: the NVENC of a GTX 1050 Ti does it, and a second device doubles it: measured, not guessed). The app shows the
picture over the whole screen when the shapes agree; with another shape it fits with bars (`fit contain|cover|stretch`). A device turned the other way
reports its new size and the output is made again.

## Milestones

1. **A mirror, no change in the shell**: `carbonian-screend` takes raw frames of an existing output (wf-recorder or grim on a region of the laptop's screen,
   scaled to the device), NVENC and the sender; the app `carbonian-screen` (a trimmed hmd-native: no sensors, no lens, a quad) shows them and sends touches.
   Tried on the tablet. This proves the app, the protocol, the multi-device discovery and the latency.
2. **The extended desktop**: the virtual output in the shell, `carbonian-ctl screen add|remove|list`, the daemon capturing it with ext-image-copy-capture
   (no wf-recorder), `screens.conf` (`screen NAME ID right-of eDP-1 scale 1.0`).
3. **Touch, then multi-touch**: a pointer through wlr-virtual-pointer first; a virtual touch device for gestures after.
4. **Packaging**: the package `carbonian-screen` (the app's APK built by the factory, the daemon, the user unit, `screens.conf(5)`, the man pages), the same
   steps as carbonian-vr-phone. Several screens at once: one encoder session each (the GPU's session limit is to be measured; a GTX 1050 Ti allows 3 for GeForce).

## Status (03/11/2026, built to the final shape in one go; the app and the cable not yet tried on a real device)

- **Shell** (carbonian-shell 0.24.87): `screens.c`, `carbonian-ctl screen add|remove|list`, `screens.conf(5)`; a headless backend in the multi backend,
  the output placed by screens.conf or `right-of`, never the main screen. Test: `case_screens`.
- **Daemon** `carbonian-screend` (shell repo, `screen/`, amd64, built where ffnvcodec is; in the carbonian-shell package): watches the tethering
  interfaces, one worker and one Wayland connection per device; hello, `carbonian-ctl screen add ID WxH`, ext-image-copy-capture (shared memory;
  XRGB/ARGB direct, ABGR swapped, BGR888 widened: the formats a renderer reads), NVENC, the one-message mailbox, an IDR for a new viewer (the newest
  picture again), touch through a virtual pointer tied to the output (the first finger; gestures are for later), the screen removed when the cable
  goes or the window changes shape. Test with a stand-in app: `tests/run.sh screend` (hello, the screen, 11 pictures, an IDR, size and touch seen).
- **App** `devtools/screen/android/screen-android` (Rust, NDK only), package **carbonian-screen** (`branding/carbonian-screen`: `up|down|status|list|log|install`,
  user unit, screens.conf, the tether route hook, man page); the APK is built by the factory through `apk-build.sh` (`appdir`), the same key as the headset's.
- Capture is in shared memory and costs a copy; a dmabuf path (to NVENC without the CPU) is the next gain. Encoder session limit and two devices at once: to measure.

## Codecs and encoders (03/11/2026)

The app lists what its hardware decodes in its hello (`hello ID MODEL WxH DPI ORIENTATION codecs=h264,hevc`: found by making a decoder of each); the daemon
(carbonian-screend, `screen/enc.h` in the shell repo) holds its encoders behind one interface (`struct enc_ops`: name, the codec it makes, create, encode, destroy),
tries them in order (`encoder auto|nvenc|v4l2` in screen.conf), keeps the first that opens and whose codec the app decodes, and says `codec h264` before the
picture. An app that does not say decodes H.264. HEVC is in the protocol and the app's decoder; no backend makes it yet (NVENC could, on cards that have it).

## On a Pi (the Pi 2 is the floor)

Today the daemon builds there (it needs wayland-client and libusb, no NVIDIA headers) but has no encoder: `screen/enc_v4l2.c` is a stub that says why. The Pi
session does it: the VideoCore's H.264 encoder through V4L2 (`/dev/video11`, bcm2835-codec; the stub's comment lists what it has to do), tested with
`shell/tests/fake-screen-app.py` over TCP (`carbonian-screend --host 127.0.0.1`, no phone needed; `tests/run.sh screend`) and under qemu-user if the real
device is not at hand; then with a phone on the Pi's USB 2 port (the AOA transport is the same). What to measure there: the cost of the capture, of the
conversion to the encoder's pixel format and of the encode, at 1280x720 and 30 frames/s (screen.conf `fps 30`; the virtual screen's size is the device's
window: `screens.conf` scale or a smaller `size` is the lever). The principle is the Pi's: if it is not smooth on a Cortex-A7 it is not done.

## Open

- The encoder on a machine without NVIDIA: VAAPI through the factory's ffmpeg without X11 (the fallback of the headset) or a Rust encoder later.
- Audio: none. A wired phone's speaker is not the desktop's sound.
- Charging: a screen app keeps the phone on the cable's power; the display never sleeps while it runs.
- The name: `carbonian-screen` (the user may prefer another).
