# VR on Carbonian

Started 01/11/2026 on PC Carbonian, with an Oculus Rift CV1 (headset, two constellation sensors, Touch
controllers) on an RTX 3070 Ti (NVIDIA 615).

## The principle

**A headset is never a screen of the session.** The terminal is the desktop, and the headset is not a
place to mirror it: no floating copy of the monitors in a virtual room, as the headset makers' own desktops
do, no theme music. When Carbonian draws something in VR it is made for VR from the start.

## How it fits together

| Piece | Where | Role |
|---|---|---|
| carbonian-shell | shell repo | A connector whose EDID marks it non-desktop (a headset) is never made an output of the session: it is offered for lease (wp-drm-lease-v1, wlroots' `wlr_drm_lease_v1_manager`) and granted to the runtime that asks. The lease ends with the runtime, and the connector is offered again |
| the XR runtime | Monado (OpenXR) | Takes the lease and drives the headset directly (direct mode): its own mode, rate and timing, no compositor in the way, while the desktop goes on on the other screens |
| carbonian-vr | branding/carbonian-vr | vr.conf (which runtime, `start manual\|plug`), the user unit `carbonian-vr.service`, the command (`start`, `stop`, `status`, `headsets`); depends on xr-hardware (udev rules: the seat's user owns the headsets' USB devices) |

## The direction (the user, 01/11/2026)

- **Integrated with the shell**, more and more: VR is a part of the session (its spaces, its palette, its
  panels), not a separate world that takes over.
- **The least resources possible**: nothing runs, streams or lights while nobody uses it (today Monado keeps
  both cameras and the constellation tracker busy, ~120% CPU, with no app, and the headset's LEDs lit).
- **No transitions that flash**: starting the runtime or an app must not blank the desktop's screens (today
  the NVIDIA driver blanks DP-1 when the headset's head is lit, switched off, or presents again after idle).
- **Compatibility with the newest frameworks, and the right interaction profiles** (the user, 01/11): before
  relying on a device, look at how the newest drivers present it (its `xrt_device_name`, the interaction profile
  it answers, the rebinding rules from the classic profiles to it in Monado's bindings), and make Carbonian's
  apps (Godot scenes, the Home) suggest both the classic profile and the newest one. Found on the CV1: upstream
  Monado presents the Touch as `XRT_DEVICE_TOUCH_CONTROLLER_RIFT_CV1`, whose profile
  (`/interaction_profiles/meta/touch_controller_rift_cv1`) is OpenXR 1.1 only, and reaches 1.0 apps through a
  rebinding from `/interaction_profiles/oculus/touch_controller`: an app that suggests neither gets the simple
  controller's few inputs (the Godot XR Tools demo's "hold trigger" never fired).
- **Seated at the desk, 99% of the time** (the user, 01/11): VR on Carbonian is a desktop first, used sitting in
  front of the PC; games that need walking are rare. Tracking may assume it: a reach of about 1 m around the head,
  no hand faster than a few m/s, the headset nearly still (Monado: `RIFT_TOUCH_MAX_REACH`, `RIFT_TOUCH_MAX_SPEED`,
  `RIFT_HMD_MAX_SPEED`), and scenes place their workspace relative to the head, not to the sensors' origin.
- **The VR lab** (`devtools/vr-lab`, Godot 4): floor, horizon, a desk with things to point at and grab, a panel
  with fps, head and per-hand confidence, all in the system palette; left menu button (or R) recenters. With
  `VR_LAB_RECORD=<dir>` it writes the poses it sees each frame, the moments marked with B and each shot. X: dart
  guns, A: automatic, Y: the targets' distance. The VR dev tools are beside it (devtools/vr: vr-record.sh records a
  whole session with Monado's tracker and IMU data for offline replay, ct-dataset.py reads it).
- Monado is Carbonian's fork, carbonian-org/monado (private, as foot's): `main` is upstream plus Carbonian's
  commits, listed in its CARBONIAN.md; the clone keeps upstream as `upstream`, push off. What was measured and
  why each change: carbonian-control reports/monado-study.md. Changes worth proposing upstream go as merge requests
  on gitlab.freedesktop.org (the user's account).

## The runtime

Debian 13's Monado (25.0) has the Rift S driver, not the CV1's. Upstream Monado has it (`rift`: the
headset and the Touch controllers through its radio; `rift_sensor`: the cameras; constellation tracking
through Ceres). It builds without X11, XCB, SDL2 or OpenCV (Debian's package pulls libxss1 through SDL2,
against Carbonian's no-X goal). The plan: the factory builds upstream Monado that way (packaging), and
carbonian-vr names it. Until then PC Carbonian runs a local build (`devtools/vr/build-monado.sh`, into
/var/tmp/monado-install, named in the user's vr.conf).

## What the first run taught (01/11/2026, PC Carbonian, Rift CV1)

- The whole path works: Monado wakes the headset over USB (its HDMI only shows a connector then), the shell
  offers HDMI-A-2 for lease, Monado takes it and drives it in Vulkan direct mode (VK_EXT_acquire_drm_display,
  NVIDIA 615); the session stays on DP-1 and `carbonian-ctl caps` never lists the headset. hello_xr (OpenXR
  SDK) shows its scene, with rotation, position and both Touch controllers in hand.
- **Constellation tracking is off by default upstream** (`RIFT_PROBER_CONSTELLATION_TRACKING`): without it the
  sensors are found and their calibration read, but they never stream; the headset has its IMU alone and the
  controllers no position. carbonian-vr.service turns it on, with `XRT_NO_STDIN=1` (no terminal under systemd)
  and `IPC_EXIT_ON_DISCONNECT=OFF`.
- Monado builds its device list when it starts: the Touch controllers must be awake then (Oculus button), or
  they are left out until the next start. To fix in carbonian-vr (restart the runtime when a controller wakes,
  or Monado taking them late).
- Haptics on the left controller time out (`-110`); some camera frames arrive short at start (UVC). Open.
- Logs per part: `RIFT_LOG`, `RIFT_SENSOR_LOG`, `CONSTELLATION_TRACKER_LOG`, `UVC_LOG` (`debug`, `trace`).
- hello_xr quits when its stdin closes (it waits for Enter): feed it a pipe that stays open.

## The Home (the vision, 01/11/2026; not built)

**Our own, not Stardust XR** (the user, 01/11, after trying it): Stardust XR (server 0.53-rc, Flatland and its
separate wayland-service, built on PC Carbonian) is a compositor of its own beside carbonian-shell, with its own
Wayland socket: windows opened there are not the session's, the keyboard needs more of its pieces (manifold,
simular), and the result felt rough. The Home is Carbonian's own, built from what the session already is (tmux,
the shell's spaces, the palette), as below.

**The shell moves into VR** (the user, 01/11): no second compositor. On `carbonian-ctl vr on` carbonian-shell
itself opens an OpenXR session (Monado) and shows the windows it already manages, the foot with tmux, the spaces,
the panels, in front of the user: each window an OpenXR quad layer (the runtime composites it, crisp text and
per-layer reprojection; the shell copies a window's buffer into its swapchain only when the window changed). The
keyboard and the mouse are the shell's own seat: what is typed goes to the same tmux, seen on the monitor and in
the headset. The Touch controllers become pointers the shell routes like the mouse; the spaces (tmux windows)
stand in an arc, the overview in 3D. While it is in VR the monitor rests (the VR mode's desktop_rate, or off).
Built (01/11): `carbonian-ctl vr home on` (carbonian-shell 0.24.75) starts carbonian-vr-home (devtools/vr-home,
Rust, libc only), a process of its own (Vulkan inside the compositor took the desktop's EGL down on NVIDIA): the
shell hands it the terminal's picture through a memfd. A floor in the palette with a ruler (a tick every 10 cm,
the metres written, the seat as a cross), the terminal as a curved panel (a cylinder layer, radius 1.3 m: every
column at reading distance); grip holds the panel, the stick while holding sets its distance and width, the left
menu button recenters it and turns the floor with the head; it steps aside when another VR app has the focus.
Then (carbonian-shell 0.24.76, same day):

- The controllers: solids of our own (devtools/vr-home/src/solid.rs: a rounded handle, the thumb's face, a ring in
  its plane), lit, in the palette, rendered with Vulkan into a projection layer with alpha only while one shows;
  one still for 5 s is not drawn. A ray from each, a dot where it meets a panel; the mouse's arrow on the terminal
  while the mouse moves. The trigger clicks (and gives the keyboard to the panel), the stick scrolls.
- The shell's areas as panels on the arc (widgets and hot spot left, monitor and quick settings right), drawing
  while the home shows them: the state line says `vr_widgets=1` & co., and carbonian-pause-hidden (and the monitor,
  now through it) lets them run. Grip on one takes it off the arc; it then faces the head and curves about it.
- Panels of their own: the right B where no panel is opens a VR terminal there (foot, the font at 300%, the short
  banner); a window started from it (carbonian-gears) gets its own panel beside it. Neither shows on the desktop;
  they close with the home.
- The right A puts the panel pointed at away (it may stop drawing), the left X brings them back; a stick's click
  zooms the panel pointed at into a box ahead (88 by 62 degrees, at most 2.5 times its size), again: back.
- Panels composited far to near; the zoomed one, then the keyboard, over all. Sizing the main panel sizes only it.
- The arrangement is kept between sessions in the stage space ($XDG_STATE_HOME/carbonian/vr-home-layout); the
  recenter moves every panel with the main one.
- The keyboard (the left Y): the shell draws it (vkbd.c) with the session's layout (the labels change with Shift
  and AltGr) and types its keys through a wlr_keyboard of its own, handled as a physical one: the shortcuts, dead
  keys and the input method see them. Shift, Ctrl, Alt and AltGr hold for the next key, a double tap locks them.
  Not yet: repeat, F1 to F12.

Then (the same night, carbonian-shell 0.24.77, not yet released):

- The start: the main panel locked to the view (where it would be from the head kept in the layout) until the
  cameras have the head, then a dip to black and the world; a long fade in (the headset just put on).
- The mouse in the space (the home opens with the mouse on the screens; Super+Esc takes it into VR, or vr.conf `mouse_start vr`):
  while the home has the focus, its motion turns a direction around the head and the ray
  from the head points like a controller's (any panel, the keyboard too). For other VR apps it is their gaze
  (XR_EXT_eye_gaze_interaction, Carbonian's Monado `drivers/carbonian_pointer`, vr.conf `gaze mouse|head|off`).
- Idle tracking (vr.conf `idle_tracking 5Hz|off`): the cameras keep the headset while no app runs (~10% of a CPU).
- The video player (`carbonian-ctl vr home play [auto|flat|panel|360|360tb|180|180mono] FILE`, `stop`): libmpv,
  decoded on the GPU (NVDEC) and drawn with OpenGL into a Vulkan image shared through an fd, copied on the GPU
  (4K 360 at 30 fps: 3% of a CPU core); 360 and 180 as equirect layers around the head, flat as a cinema screen
  or a panel; a dip to black in and out; the mouse (left pause, wheel 10 s, right back) and the controllers
  (trigger, stick, B); nothing of it on the desktop, the sound where PipeWire's default is.
- Figures (carbonian-notebook 13.0+carbonian23): matplotlib (`plt.show()` with carbonian_mplsixel, `pnb`), R
  (ggplot through `carbonian_sixel`) and Julia (`jnb`) also send their plots to the home while it runs
  (`carbonian_vrfig`, `carbonian-vr-figure FILE.png`; a socket of the home's own, devtools/vr-home/src/figures.rs):
  panels with transparency, the plot floating. A 3D matplotlib plot stays live (a small process keeps it): dragging
  turns it, the wheel zooms, the right button closes a figure.
- The focus: the middle button (or the left stick's click) on a panel lights it over the others, dimmed behind a
  veil; again, off. The right stick's click zooms.
- 3D files (`carbonian-ctl vr home view [--real] FILE`: OBJ with its MTL's colours, STL, PLY; read on a thread):
  objects drawn in the same Vulkan layer as the controllers, lit, fitted into half a metre or at their real size.
  The mouse's drag turns one, the wheel sizes it, the right button takes it away; a grip holds it (both grips size
  it). Pinned (the middle button, `pin`) it is a decoration the mouse and grips leave alone (a grip held a second
  lets it loose). The scene is the user's file, ~/.config/carbonian/vr-scene.conf (scene.rs), written as models
  move and read at the start, and again when someone else changes it; a model whose file is missing keeps its line.
  Textures: an OBJ's `vt` and its MTL's `map_Kd` (PNG, JPEG; sRGB, mipmapped; an alpha under half cuts the surface).
  Animations (`carbonian-ctl vr home animate WORDS` on the last model touched, or the scene line): spin, bob, move,
  pulse, orbit (Kepler: ecc, peri, tilt, node, phase, `around NAME`), path (Catmull-Rom through points, bounce,
  face), from `since UNIX` so an orbit given in real time is right whenever the home starts; vr-home.conf's
  `animation_speed` runs them all. Light: the room's, `glow`, or `sunlit NAME [from X Y Z]` (one sun, the far side
  dark). Pinned models and `scenery` (no interaction at all: a ground, a planet) are drawn in a layer behind the
  panels; the controllers and a model in hand in one over them. A model far off (a sun at its real distance) is
  drawn at 200 m and as much smaller: the same in the eyes. A video around the head (180, 360): its controls are a bar (videobar.rs), shown by the
  trigger or the mouse's left button anywhere on the video (again: hidden; gone after 5 s unpointed, kept while
  paused): back 10 s, play / pause, ahead 10 s, the progress (a click goes there) and the time, smaller, bigger,
  less depth, more depth, recentre, close. No other button ends it. The wheel seeks; the left menu recentres (so
  do carbonian-ctl vr home recenter and the headset put on); Super + the wheel sizes it, + Shift its depth, + Ctrl
  its tilt. The same solids on the desktop, no headset: `carbonian-view3d FILE` (the home's
  binary, another entry: `carbonian-vr-home --view FILE`; window.rs) opens a Wayland window with its own Vulkan
  device and swapchain, solid.rs drawing into it (Solid::for_window, draw_view): drag turns, the wheel zooms, the
  right button moves, a spins, r resets, p writes a picture, q closes; carbonian_vrfig.view3d(fig) opens a
  matplotlib 3D figure there. Next: glTF/GLB, FBX through Blender when installed, the
  solar system generator (carbonian-vr-solar: the planets where they are now, an orrery or the real sky).

A Carbonian VR Home is **not a screen showing the desktop**. It is one more client of what the desktop is
made of, drawn for VR at the headset's resolution: crisp text, not a video of a monitor on a wall.

```
                 ┌──────────┐
     ┌───────┐   │   tmux   │   ┌───────┐
     │ space │   │  active  │   │ space │      the shell's spaces in an arc around you
     │   2   │   │   pane   │   │   3   │
     └───────┘   └──────────┘   └───────┘
        ◦ clock    ◦ sysmon    ◦ home        small widgets, floating low
   ─────────────────────────────────────────  a horizon in the accent, the palette's background
              [ the K68, seen in VR ]
```

| Piece | How | What exists already |
|---|---|---|
| Terminal panels | each tmux window or pane is a text panel: the Home is a tmux client in control mode, so what is typed in VR shows on the monitor and the other way round | the shell's tmux control mode (dock.c) |
| Spaces | the shell's spaces in an arc; turning round changes space: the overview, in 3D | `carbonian-ctl overview`, the spaces' state |
| Text | JetBrains Mono with the Nerd Font glyphs, drawn by the Home itself | carbonian-deck's label renderer |
| Palette | background, surfaces and accent from /var/lib/carbonian/palette/palette; a palette change recolours the Home at once, with the keyboard, the mouse and the deck | those three daemons do it already |
| Styles | scanlines, phosphor, CRT as optional shaders, from the same style.conf | the shell's styles |
| Widgets | clock, sysmon, carbonian-home (the house's scenes): terminal programs already, so panels | widgets.conf |
| Notifications | carbonian-notify's toasts in the field of view | carbonian-notify |

Hands and devices:

- The Touch controllers are pointers: focus a panel, drag it, change its distance and curve; the trigger
  clicks, the stick scrolls.
- The physical keyboard stays the keyboard (the CV1 has no passthrough): the Home draws a K68 whose keys light
  as they are pressed (the keys' bitmap), and carbonian-keyboard lights the home row on the real K68 (F and J
  brighter) while VR runs, so the hands find it (the per-key LED positions, reports/k68-rgb-protocol.md in the
  control repository).
- The Stream Deck gets a VR page in deck.conf: start and stop, recentre, change space.

Behaviour:

- The proximity sensor (`HEAD_DETECT`): the headset off the head pauses the Home, and the deck and the keyboard
  go back to normal.
- **Silence by default**, no theme music, and **the audio stays where it is** (the user, 01/11: on PC Carbonian,
  the Scarlett): starting VR does not move it. Sending it to the Rift's earphones is an option for later
  (`audio rift`), never the default; WirePlumber had picked the Rift by accident on this machine, and the
  Scarlett is set as the default sink and source.
- The desktop is untouched: DP-1 keeps the session; the lease keeps everything of the desktop off the headset.
- Later and optional: one chosen Wayland window (a browser) as a panel, its buffer shared by the compositor;
  a window picked by the user, never the whole monitor.

Architecture:

```
carbonian-vr start
  └─ Monado (OpenXR, no X)  ←── the HDMI lease ──  carbonian-shell
       └─ carbonian-vr-home (Rust: OpenXR + Vulkan, the openxr and ash crates; no SDL, no X)
            ├─ tmux (control mode)  → panels
            ├─ carbonian-ctl watch  → spaces, state, overview
            ├─ palette, style.conf  → colours and shaders
            └─ carbonian-notify     → toasts
```

vr.conf would grow, by the convention (when, what, how it looks): `home on`, `audio keep|rift` (keep, the default),
`distance 1.2m`, `curve 30°`, `floor grid|none`, `style off|scanlines|...`. A feature where the hardware
allows it; the Pi 2 stays the floor of Carbonian, not of VR.

An order: (1) close what is there (the lease, carbonian-vr, Monado packaged by the factory); (2) the smallest
Home: an empty space in the palette and **one tmux pane**, readable and typed into; (3) the spaces in an arc and
the Touch pointers; (4) widgets, notifications, the deck's VR page; (5) the keyboard seen in VR and the home row
lit on the K68.

## A phone as the headset (02/11/2026, the Dell; package carbonian-vr-phone)

An Android phone in a cardboard holder is a head-mounted display for the Home, no headset needed. Tried on a Galaxy S21+
(2400x1080, 120 Hz) with the Dell (HD 630 + GTX 1050 Ti).

- **Head tracking**: the app on the phone (`carbonian-vr-phone install`) reads the game rotation vector (100 Hz, the Samsung's
  fusion) and the gyroscope (500 Hz), fuses them (the gyro integrated, pulled towards the rotation vector so yaw does not drift)
  and sends 32-byte packets over TCP. The phone listens (:7701) and the Dell connects; the Dell finds the phone as the neighbour of
  the USB network interface (USB tethering: rndis_host, cdc_ncm, cdc_ether), so no address is typed and the phone is only
  a network device (no USB debugging needed at run time). `SIMULATED_PHONE=1` makes the simulated HMD of Carbonian's Monado fork follow it
  (driver in drivers/simulated: the Android world turned to OpenXR's, the phone worn in landscape, the yaw at the first packet straight
  ahead; the driver sends that yaw back, `RCTR`).
- **The picture**: `XRT_COMPOSITOR_FORCE_PHONE=1` selects the compositor target of the fork (compositor/main/comp_window_phone.c,
  modelled on the debug image target): no window, nothing presented, so it also runs on the NVIDIA GPU's graphics queue (the
  compute-only queue 2 that cannot present is no problem). After each frame the image is copied to host memory and handed to the
  encoder (`carbonian-vr-phone-encode`: pixels straight to ffmpeg's NVENC on descriptor 0, a header with the frame id and the head's
  pose at the display time on descriptor 3), H.264 without B-frames, constant bitrate, a key frame every 2 s, sent to :7702.
- **On the phone**: MediaCodec into a SurfaceTexture, a shader at every refresh with the lens's barrel pre-distortion and the timewarp
  (the picture's pose against the head's now, from the phone's own sensors; the yaw taken off by the driver cancels out in the
  difference). Settings live from the Dell (:7703): `carbonian-vr-phone tune`, `vr-phone.conf(5)`.
- **Measured (02/11)**: on the HD 630 the compositor waits 36-49 ms for the GPU for 2400x1080 in stereo (15-20 frames/s); on the GTX
  60 frames/s, 1.5 ms of waiting, 3.6 ms to write the frame, GPU 18%, NVENC 12%, 20-28 Mbit/s. Tethering over a USB 2 cable: latency
  p50 0.26 ms (adb reverse 1.26 ms), 270-320 Mbit/s of throughput; over USB 3 (adb) 1.4-1.6 Gbit/s. Head tracking 493 Hz, no losses.
- **NVENC in the compositor (03/11)**: with ffnvcodec's headers at build time (libffmpeg-nvenc-dev, optional) the target calls NVENC itself (CUDA and
  NVENC opened at run time): one unit per frame, so a frame's pose is paired with it exactly (the ffmpeg encoder paired by order and a stall left
  it 611 ms behind for good). Measured with the S21+ (native app): 60 frames/s, 1.5 ms waiting for the GPU, 5.0 ms to encode and hand over each
  frame (against ~41 ms through ffmpeg), 0 dropped on the phone, no ffmpeg process; a lost connection came back by itself in about a second.
  ffmpeg stays only as the fallback encoder (Intel/AMD GPUs): the factory's build without X11 (7:7.1.5-0+deb13u1+carbonian1).
- **Latency measured (03/11, S21+ at 60 Hz, native app; `carbonian-vr-phone latency`)**: the Dell's and the phone's clocks are synchronised (300
  round trips, the shortest: error under 120 us) and the app reads the display's own presentation times (EGL_ANDROID_get_frame_timestamps).
  Head rotation to photon = the gyroscope sample's age when the pose is read (3.4-3.7 ms mean, p99 ~10: the sensor events reach the app
  that late) + the frame from the pose being read to being on the display. That second part was **59 ms** with the system's own buffer queue
  (three frames queued for the display); with at most **2 frames in flight** (`inflight 2`, the default; `phone-ctl inflight N`) it is
  **27.8 ms** (p99 31) at the same 60 frames/s: rotation to photon **31.6 ms** (was 62.7). One frame in flight halves the drawing (31 frames/s)
  and is no better. The video's age on the display, counted from the end of its encoding on the Dell: 96 -> **50.9 ms** (p99 63). At 120 Hz
  the display part would halve; the phone chose 60 Hz (its refresh setting). The age of the video saws up and down by one vsync (the video's
  60 Hz and the display's drift apart): no growth.
- **Packaged (03/11)**: `carbonian-vr-phone up|down|status`. The phone is a kind of headset of carbonian-vr: the user unit `carbonian-vr-phone.service`
  (Conflicts=carbonian-vr.service; the runtime of vr.conf `program` through `vr-phone-run`, which reads vr-phone.conf: `gpu`, `bitrate`, `host`, `home`) and
  the packaged Monado, no environment typed and no local build; `up` waits until the runtime's socket answers (a file left by a killed runtime proves
  nothing), opens the home, and `down` gives a headset's runtime back if it was running. `devtools/vr/vr-sim` stays as the development and
  measuring tool (local Monado builds, runs with a duration and a summary). Tried 03/11 on the Dell with the factory's Monado 0440765cf.
- **The Android app is packaged (03/11)**: the package carries `hmd-native.apk` (225 KB: the Rust `.so` for arm64, no Java, no crates) and
  `carbonian-vr-phone install` is an `adb install -r` of it; `install --build` makes it from the sources (the SDK, the NDK, rustup). Built by the
  factory: `branding/carbonian-vr-phone/android` marks the package, `stage.sh` calls `branding/apk-build.sh`, which runs phone-build in release mode
  (the factory's key, `versionCode` = the package's carbonian revision, apksigner verify) and puts the APK in the staged tree. The host needs the
  Android SDK and NDK of Debian's google-android-*-installer packages, a JDK, rustup's aarch64-linux-android target and the release key
  (`$BUILD_ROOT/carbonian/apk/carbonian-release.keystore` + `keystore.pass`); until it has them the package is built without the APK and says so
  (`APK_REQUIRED=1` makes that an error). Android only updates an app signed with the same key: the debug-signed app of the tests must be
  uninstalled once when the release one goes on. The Java apps (`hmd`, `xfer`) are in `devtools/vr/android-java`, not in the package.
- **A flat view (03/11)**: `carbonian-vr-phone view flat|stereo`: one view over all 2400x1080 pixels of the phone, no lenses (the phone in the hand, its movement
  still turns the view through the timewarp). The home takes only OpenXR's PRIMARY_STEREO, so the runtime keeps rendering two eyes, each the size of
  the screen with the flat field of view (`flat_fov`, 90 deg), and the compositor target encodes the left one (Monado 'phone target: a flat view'); the
  app's shader has a flat branch (`view`, `flatfov`). Costs twice the pixels (waiting for the GPU 1.5 -> 3.1 ms on the GTX, encode unchanged at 5.1 ms, 60 frames/s).
  A real single view needs the home to take PRIMARY_MONO (main.rs asks for PRIMARY_STEREO in four places and loops over two eyes).
- **Recording (03/11)**: `carbonian-vr-phone record --eye left|right|both [SECONDS] [FILE]` on the Dell: Monado's phone target taps its encoded stream
  while a control file names a target (comp_window_phone.c), and one eye is cut out with ffmpeg: 1200x1080, 60 frames/s, no lens distortion, no
  phone needed (`both` is a remux); `--screen` records the phone's own screen instead (adb screenrecord, distortion and timewarp included).
- **Not done**: the Dell's part before the end of encoding (the compositor's render, ~a frame) in the same report; the app is Java with a GLSurfaceView (the next step is native: Rust with
  the NDK, to take the garbage collector and the extra buffer out of the path); the IPD and the FOV are fixed in the Monado driver; chromatic
  aberration; the packaged Monado does not carry the driver yet (the pin in packaging's build-monado.sh).

