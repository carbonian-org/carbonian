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

## On a Pi (the Pi 2 is the floor; measured 03/11/2026 on the Pi 2, kernel 6.18.50, shell 0.24.87)

The encoder is `screen/enc_v4l2.c`: the VideoCore's H.264 encoder through V4L2 (bcm2835-codec, found as the first `/dev/video*` that is a memory-to-memory
device with H264 on its capture side: `/dev/video11` on a Pi 2). What the hardware gives, and so what the backend does:
- **No conversion on the ARM.** The encoder takes the capture's 4-byte pixels as they are (`BGR4` = B,G,R,X and `AB24` = R,G,B,A, beside the YUV formats)
  and converts on the VideoCore. Measured: YUV in is 25.5 ms a 1280x720 frame, RGB in 29.9 ms; converting to YUV on a Cortex-A7 would cost far more than
  the 4 ms the RGB path costs the ARM (one `memcpy` of the frame into the encoder's buffer).
- **One frame in, one unit out**, synchronously (no B-frames). The driver marks no buffer `KEYFRAME`/`PFRAME`, so a picture is told by its NAL types (a
  slice, 1 or 5). The parameter sets come joined with the first frame and repeated before every IDR (`repeat_sequence_header`), so a forced key frame
  carries SPS and PPS. Profile main, level 4.2, a key frame every 2 s, VBR up to the VideoCore's 25 Mb/s. The stream decodes (300 frames: 6 IDR, each with SPS+PPS).
- **The VideoCore's speed**: 1280x720 about 30 ms a frame (33/s at most), 960x540 about 18 ms (55/s). 1920x1080 does not start with `gpu_mem=32`
  (`bcm2835_codec_start_streaming: Failed enabling i/p port, ret -2`): the encoder's memory is the firmware's, and the Pi runs with 32 MB of it.

Tested emulated (`carbonian-screend --host 127.0.0.1 --usb off` against `shell/tests/fake-screen-app.py`, the real shell and the real VideoCore): codec
negotiated (h264), screen added and removed, IDR with its header first, touches moving the pointer. Built natively on armhf (wayland-client, libusb; the
three wayland-protocols XML are needed at build time and `wayland-protocols` is not in carbonian-pi2).

Cost at 1280x720, `fps 30`, a terminal changing 30 times a second on the screen:
- **19 frames/s** (15 before the daemon asked for the next capture before encoding the current one: capture and encode now overlap);
- the compositor's capture is now the limit: **carbonian-shell about 70% of a core** (the shm capture: render, then read back from the VC4 into memory);
  the daemon 15% of a core (the copy, the wait), the whole Pi a third of its 4 cores;
- at rest (a static screen): daemon 0.5% of a core, 8 wake-ups/s over TCP (its 250 ms poll; over USB it is 1000 ms), shell 2.5%.

So: usable at 1280x720 for a terminal, a document, a slide (it sends only when something changes), not smooth for video or fast scrolling. What would make
it smooth, in order of what it buys:
1. **dma-buf capture into the encoder** (ext-image-copy-capture with a linear dma-buf the VC4 renders into, imported by the encoder as `V4L2_MEMORY_DMABUF`):
   no readback and no copy on the ARM; the capture's 70% of a core is the readback.
2. **A smaller screen**: 960x540 halves both the capture and the encode (`screens.conf` scale 2 on a 1080p phone gives it).
3. **15 frames/s** (`fps 15`) when the content is mostly still.
1080p on a Pi 2 needs both 1 and more firmware memory (`gpu_mem` above 32), which the rest of the system pays for.

## A real phone on the Pi (03/11/2026: Galaxy A70, SM-A705MN, Android 11, 1080x2400; Pi 2, kernel 6.18.50, through carbonian-linkd)

It works: the A70 is a second screen of the Pi, upright and turned, its touches moving the pointer. What the first real device found:
- **The phone first ignored the switch to accessory mode.** Every AOA request was taken (`GET_PROTOCOL` 2, the strings, `START` 0) and the phone never
  re-enumerated. Its logcat (adb from the Pi): `UsbDeviceManagerJNI: could not open /dev/usb_accessory`, then `mAccessoryStrings is null`. Android's
  accessory node opens exclusively, and the app was still running, holding the accessory of an earlier session. `am force-stop org.carbonian.screen` and
  the switch went through at once (18d1:2d01, accessory + adb), the app opening by itself. **Open (app):** close the accessory's descriptor when the link ends,
  and on onPause/onDestroy, so a stale session never blocks the next.
- **The phone's window is bigger than the Pi's encoder.** The VideoCore clamps a format past 1920 lines and will not stream past about 720p with `gpu_mem=32`.
  An encoder now says what it takes (`enc_ops.fits`; v4l2: the driver's own limit by `VIDIOC_TRY_FMT`, and 1280x720 pixels at most); screend tries the
  window, then a half, a third, a quarter of it before making the screen, and the app scales the picture up (shell 0e5bf57). The A70 gets 540x1200;
  touches are normalized, so they land right at any size.
- **Turning the phone made screend loop**: it made the screen again from the size of the daemon's `device` line, saw the turned size again at the next
  `hello`, and made and removed the screen every 3 s. It now keeps the turned size (shell b446cad): 540x1200, turned, 1200x540. Still: a screen made while
  the phone is already turned is first made upright, then again (one flicker); asking `hello` before `screen add` would avoid it.
- **A new screen is empty**: the session's tmux bar lives in the main terminal. A terminal of its own on it (`carbonian-foot -f -- tmux new-session -A -s
  phone`) gives the phone a bar; joining the main session instead shrinks the main terminal to the phone's size (the windows of a session have one size).
  Open: should screend open such a terminal when it makes a device's screen?
- **Soak, 26 minutes** (carbonian-gears on the phone's screen, 540x1200 and 1200x540): 28 frames/s steady (14 at the lowest), 17.9 ms to encode a frame,
  carbonian-shell about 66% of a core (the capture), screend 13%, the Pi 69% idle on average; 53 to 62 °C and still rising slowly; memory flat (612 to
  620 MB available); no kernel error until the sensors (docs/link.md) were added. 1.3 Mbit/s on the cable: USB 2.0 is nowhere near a limit.
- **Power**: the phone charges from the Pi's USB (it asks 500 mA). The Pi reported `Undervoltage detected` when the phone was plugged in and twice more
  under the soak (gears, screen and charging at once), each normal again within 6 s. The Pi 2's four ports share one power switch: charging cannot be cut
  without cutting the data. A stronger supply or a powered hub is the cure; the Pi's overclock (`over_voltage=2`) makes it worse.

## Open

- The encoder on a machine without NVIDIA: VAAPI through the factory's ffmpeg without X11 (the fallback of the headset) or a Rust encoder later.
- Audio: none. A wired phone's speaker is not the desktop's sound.
- Charging: a screen app keeps the phone on the cable's power; the display never sleeps while it runs.
- The name: `carbonian-screen` (the user may prefer another).
