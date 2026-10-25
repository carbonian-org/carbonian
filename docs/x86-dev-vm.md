# The x86 development VM

A QEMU/KVM virtual machine in WSL that runs Carbonian's portable graphics code (carbonian-shell,
its login screen, window frames, carbonian-gears/glinfo) on stock Debian trixie amd64, so the
compositor can be built and tested in seconds without the Pi. It is the "first use" of
*Beyond the Pi: x86 as an overlay* in [vision.md](vision.md): Debian underneath, Carbonian
built from the working tree on top.

It is independent of the armhf factory: nothing here touches `/srv/build`, the NAS or the Pi.

## Layout

Everything lives in WSL under `/srv/x86/` (copies of the scripts are in `host/x86-vm/`):

| Path | What |
|---|---|
| `run-vm.sh`, `stop-vm.sh` | start (daemonized) / stop (ACPI powerdown, then kill) |
| `sync-build.sh [SRC]` | rsync `shell/ gears/ branding/` into the guest, meson build there, install to `/usr` |
| `session.sh [VT] [USER]`, `session.sh stop [VT]` | an `carbonian-session` (shell + foot) as a user on a VT |
| `shot.sh NAME [DIR]` | screenshot of the active VT: grim in the guest and QEMU `screendump` |
| `vnc-click.py X Y ...` | left clicks at screen pixels, through QEMU's VNC (virtio tablet) |
| `images/carbonian-x86.qcow2` | the disk: 24 GB overlay over `debian-13-genericcloud-amd64.qcow2` (Debian's cloud image, checked against `SHA512SUMS`) |
| `images/seed.img`, `seed/` | cloud-init NoCloud seed (`cloud-localds`): user `dev`, ssh key, no password |
| `ssh/` | `config`, the VM's key pair, known_hosts |
| `serial.log`, `monitor.sock`, `vm.pid` | serial console, QEMU HMP monitor, pid |

The VM: q35, KVM, `-cpu host`, 8 vCPUs, 4 GB, virtio disk/net/keyboard/tablet/rng,
`virtio-vga` at 1920x1080, no window (`-display none`), VNC on `127.0.0.1:5926` (display :26),
ssh forwarded to `127.0.0.1:2226`. Keep it at 8 vCPUs or fewer: the factory shares the PC.

## Start, stop, ssh

    /srv/x86/run-vm.sh                 # CPUS=, MEM=, RES_W=, RES_H= override; GPU=virgl: see below
    /srv/x86/stop-vm.sh                # -f: kill at once
    ssh -F /srv/x86/ssh/config carbonian-x86

From Windows Git Bash, wrap commands for WSL in a quoted heredoc (`bash -c '...'` loses
`$VARS` through wsl.exe):

    wsl -d Debian -- bash -s <<'WSL'
    /srv/x86/sync-build.sh
    WSL

Inside such scripts call ssh with `-n` (or `</dev/null`), or it eats the rest of the script.

## Sync, build, install

    /srv/x86/sync-build.sh                       # from ~/src/carbonian (the main working tree, WIP included)
    /srv/x86/sync-build.sh ~/src/carbonian-x86      # or any tree with shell/ gears/ branding/

It copies `shell/ gears/ branding/` to `~/carbonian/` in the guest, builds with meson in
`~/carbonian/build-{shell,gears}` (ninja reconfigures by itself when a meson.build changes),
installs to `/usr` (carbonian-greeter starts `/usr/bin/carbonian-session` by path) and copies
`usr/share/carbonian/` of the staged theme (`branding/stage.sh carbonian-theme`: foot.ini, terminal palettes) to
`/usr/share/carbonian/`. A rebuild after a small change takes a few seconds. To start over:
`ssh -F /srv/x86/ssh/config carbonian-x86 'rm -rf ~/carbonian/build-*'`.

Installed: `carbonian-shell`, `carbonian-session`, `carbonian-greeter`, `carbonian-gears` (+ `glgears`),
`carbonian-glinfo`. A running session keeps the old binary: restart it (`session.sh`) or
greetd (`sudo systemctl restart greetd`) to pick up the new one.

## The guest

Debian trixie amd64 (`linux-image-amd64` for DRM), Mesa 25.0 from Debian, wlroots 0.18.2,
fcft 3.3, foot 1.21, greetd 0.10, grim, wtype, fastfetch, `fonts-jetbrains-mono`, meson;
plus `kbd` (chvt), `libinput-tools`, rsync.

- `dev`: the admin user (sudo without password, ssh key only).
- `obtest`: the test user (groups video, render, input). Its password is random and stored
  root-only in `/root/obtest.pass`; it exists only for greeter tests.
- greetd: a drop-in (`/etc/systemd/system/greetd.service.d/carbonian-x86.conf`, copy in
  `host/x86-vm/guest/`) runs `/usr/bin/carbonian-greeter` (= `carbonian-shell -g`) as `_greetd`
  on VT 7 with `/etc/greetd/carbonian-test.toml`, and writes `/run/carbonian/console-banner`
  (`fastfetch --pipe false`) and `/run/carbonian/console-prompt` (`24 53`) before it starts.
  Undo: remove the drop-in, `systemctl daemon-reload`, `systemctl restart greetd` (agreety again).
- seatd is installed but disabled: sessions use logind, as on a stock Debian desktop
  (with both running, libseat picked seatd and sessions raced with getty).

## Graphics: llvmpipe, not virgl

The guest has `/dev/dri/card0` (virtio-gpu KMS) and `renderD128`, but no 3D: virtio-gpu
without virgl, so Mesa falls back to `kms_swrast`/llvmpipe (`libEGL warning: DRI2: failed
to create screen` is expected). carbonian-shell gets its GLES2 renderer on llvmpipe; GL clients
(glgears) render with llvmpipe too and hand over dmabufs.

`GPU=virgl /srv/x86/run-vm.sh` would use `virtio-vga-gl` + `egl-headless`, but in WSL
`egl-headless` fails (`egl: no drm render node available`: WSL has `/dev/dxg`, no
`/dev/dri`), and the host GL that WSLg offers is itself llvmpipe, so a `-display sdl,gl=on`
window would gain nothing. Keep the default.

Measured (1920x1080, 8 vCPUs, Ryzen 9 3900X), glgears in its 1353x723 guest window:
~148 FPS with the GLES2 renderer, ~58 FPS with `WLR_RENDERER=pixman`.

## Sessions

    /srv/x86/session.sh            # carbonian-session as obtest on VT 2, then shows VT 2
    /srv/x86/session.sh 3 obtest   # another VT
    /srv/x86/session.sh stop 2

It masks getty on that VT for the run (`--runtime`), starts a transient unit `carbonian-vtN`
with `PAMName=login` (a real logind seat0 session) and prints the session's
`XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY`. Start a compositor only on the active VT: on an
inactive one libseat fails and carbonian-session falls back to the plain shell.

Run clients in a session as its user:

    ssh -F /srv/x86/ssh/config carbonian-x86
    E="sudo -u obtest env XDG_RUNTIME_DIR=/run/user/1001 HOME=/home/obtest WAYLAND_DISPLAY=wayland-0"
    $E timeout -s INT 17 glgears           # FPS lines every 5 s
    $E carbonian-glinfo -w                    # EGL/GLES on the Wayland platform
    $E foot &                              # a second terminal: a floating guest window
    $E wtype -M logo f -m logo             # Super+F maximize/restore (Super+Q closes)
    sudo chvt 7                            # back to the login screen

Keys and clicks from outside: `echo "sendkey ctrl-alt-f2" | socat - UNIX-CONNECT:/srv/x86/monitor.sock`;
`/srv/x86/vnc-click.py 1581 178` (left click at a pixel; it asks QEMU for absolute pointer
events: HMP `mouse_move` is relative and does nothing on the tablet).

## Screenshots

    /srv/x86/shot.sh 01-session            # -> NAME.png (grim) and NAME-qemu.png (screendump)
    /srv/x86/shot.sh 01-session /some/dir  # default dir: $CARBONIAN_SHOTS or


grim runs in the guest as the user of the active VT's session (the greeter's `_greetd`
too), over wlr-screencopy; the QEMU screendump is the scanout as a monitor would show it,
cursor included. Screendumps taken while a GL client animates can show tearing (QEMU
copies the scanout while the guest flips); grim's are clean.

## The login screen

    G="sudo -u _greetd env XDG_RUNTIME_DIR=/run/user/103 WAYLAND_DISPLAY=wayland-0"
    $G wtype obtest; $G wtype -k Return            # login name
    $G wtype wrong-password; $G wtype -k Return    # ACCESS DENIED, back to the password
    sudo cat /root/obtest.pass | tr -d '\n' | $G wtype -; $G wtype -k Return   # ACCESS GRANTED
    sudo loginctl terminate-user obtest            # log out: greetd shows the greeter again

After a login the session runs on VT 7 as obtest with `WAYLAND_DISPLAY=wayland-N`
(the next free socket in `/run/user/1001`).
