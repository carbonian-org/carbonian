# compo: a demoparty's Linux compo machine in a container

Runs a demo or intro as a Linux compo would: Linux Mint 22.3 "Zena" with the default
Cinnamon package set and the proprietary NVIDIA driver (Revision 2026's Linux rules), on
this machine, without X11 on the host.

    podman build -t compo-mint22.3 devtools/compo      # once, ~3.8 GB
    devtools/compo/compo-run -t 25 -s DIR PROGRAM       # windowed, a shot every 5 s
    devtools/compo/compo-run -f DIR PROGRAM             # fullscreen, as on the projector
    devtools/compo/compo-run -i                         # a shell inside, DISPLAY set

- **Image** (`Containerfile`): `linuxmintd/mint22.3-amd64` + `mint-meta-cinnamon` with its
  recommends, plus Xwayland. `/etc/compo-packages.txt` lists the stock set (1508 packages);
  test tools (xwd, glxinfo, vulkaninfo) come after it.
- **X11**: a rootful Xwayland inside the container is the X server, a window on the host's
  compositor, with Metacity (in the stock set) as the window manager: intros intern EWMH atoms
  such as _NET_WM_STATE_FULLSCREEN and die with BadAtom when no manager made them. The program sees only
  `DISPLAY` and `XDG_SESSION_TYPE=x11`: a demo that also speaks Wayland (20+1, Free Pascal) took the host's compositor and hung when it could see it.
- **GPU**: the host's NVIDIA user-space libraries are mounted in (they must match the
  kernel module; nothing is installed on the host). GL and Vulkan go to the NVIDIA by PRIME
  render offload (`-g intel` leaves them on the integrated GPU).
- **Sound**: the host's PulseAudio/PipeWire sockets.
- **Isolation**: rootless podman; the demo's directory is mounted read-only and copied to
  a scratch tmpfs, so droppers that write to /tmp or next to themselves work.

## What the stock Mint 22.3 has (and an intro may use)

GL/GLX/EGL/GLES (libglvnd, Mesa 25.2), Vulkan loader 1.3.275, GTK 3, ALSA, PulseAudio,
PipeWire 1.0, libdecor, xz. **Not there**: SDL2, SDL3, GLFW, and any i386 library (no
foreign architecture): a 32-bit intro does not run on a stock install.

## Tried (07/11/2026, the Dell: GTX 1050 Ti, driver 580.196.07)

- glxinfo: NVIDIA GeForce GTX 1050 Ti, OpenGL 4.6.0 NVIDIA 580.196.07; vulkaninfo sees it.

| Production | Kind | Result |
|---|---|---|
| 20+1 (Very Important Pictures, Deadline 2026) | demo, ELF64 | runs |
| D-FASH-DDD-EER (Team210, Akiba 2026; linked by cold, Sointu) | 8k, static ELF32 | runs (compute shaders, ALSA) |
| Entanglement Theory (epoqe, Evoke 2026) | 4k gfx, static ELF32 | no picture in 60 s (too heavy for a 1050 Ti?) |
| Alyx (mothmoon & reia, Evoke 2026) | 16k, sh+xz dropper | precalc at 100% of one core, no picture in 60 s |
| Prompt Critical (seahorse, Deadline 2026) | 32k, sh+xz dropper | NVIDIA offload: glXChooseFBConfig fails; Intel: wants NotoColorEmoji.ttf, not in the image |
| Pinkes Federvieh (Deadline 2026) | demo | needs libglfw.so.3: not in stock Mint |
| Second Try (Evoke 2026) | demo | draws to /dev/fb0, not given to the container |

Open: the image follows mint-meta-cinnamon; the ISO may install more (compare with its
casper/filesystem.manifest, e.g. fonts-noto-color-emoji). GLX through PRIME offload on
Xwayland offers other FBConfigs than NVIDIA's own Xorg driver.

Differences from the real machine: the GPU (an RTX 5080 there), the driver version (the
newest at the party), and no Cinnamon session around the X server.
