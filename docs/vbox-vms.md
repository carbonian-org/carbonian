# The VirtualBox VMs (Windows host, no WSL needed)

Two VMs in `D:\VirtualBox VMs`, both Debian 13 amd64 with VMSVGA + 3D acceleration: the guest's
Mesa `svga` driver renders on the host GPU (RTX 3070 Ti: glgears ~730 FPS in a guest window).
VirtualBox runs on Hyper-V here (NEM mode), which WSL2 needs anyway.

| VM | ssh | Role |
|---|---|---|
| `carbonian-dev` | `127.0.0.1:2228` | development (32 GB, 12 cores): a clone of the repo from GitHub (gh logged in), meson builds, amd64 `.deb`s (`dpkg-buildpackage`) |
| `carbonian-boot` | `127.0.0.1:2229` | the user's view: Debian 13.7 from the **netinst** (base + standard + SSH server, no desktop), then the carbonian-x86 source and `carbonian-desktop` |
| `carbonian-ref` | `127.0.0.1:2231` | Debian with the default desktop, for study and reference |
| `carbonian-boot-old` | `127.0.0.1:2230` | the first one, from Debian's cloud image (to delete) |

carbonian-boot was installed by VirtualBox's unattended install with `host/vbox/make-preseed.py`'s
preseed (`D:\VirtualBox VMs\iso\carbonian_preseed.cfg`). Fixed by hand after it: sudo for `dev`
(the installer did not add sudo), the `br` keyboard (VirtualBox's own setting won), and the apt
timers that reach the mirrors by themselves turned off (timesyncd stays).

ssh: `ssh -i %USERPROFILE%\.ssh\carbonian-vm -p 2228 dev@127.0.0.1` (user `dev`, key only).
The test user is `obtest` (random password, root-only in `/root/obtest.pass`).

## carbonian-boot: updates are a full-upgrade and a reboot (full-upgrade also brings packages new to the curation)

    ssh -i %USERPROFILE%\.ssh\carbonian-vm -p 2229 dev@127.0.0.1 "sudo apt update && sudo apt full-upgrade -y && sudo reboot"

Snapshots: `carbonian-installed` (the layer installed) and `debian-clean` (before it), the latter
only for a first-install test: `host/vbox/boot-test.ps1` restores it, installs, reboots, logs in
and runs glgears, with screenshots.

## Notes

- On vmwgfx, wlroots' dmabuf import test fails while the buffers work; carbonian-shell skips the
  test for that driver only (0.6.1).
- Debian's cloud images have a kernel without KMS (the console greeter shows); these VMs use
  `linux-image-amd64`.
