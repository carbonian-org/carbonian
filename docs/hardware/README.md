# Hardware: what runs where

Carbonian is one build per architecture, not one per machine. What a machine can do is found when
the session starts, and features turn on or stay off accordingly. Nothing is compiled out for
small machines, and nothing assumes a big one. `carbonian-ctl caps` prints what the compositor found.

## Renderers

wlroots draws with one of three renderers. The choice is made **when the session starts**, not
when the shell is built.

| Renderer | What it gives | Where it exists |
|---|---|---|
| GLES2 | the default everywhere | Pi 2 (vc4), Intel, AMD, nouveau, NVIDIA |
| Vulkan | colour transforms in the shader (colour management, HDR); also draws across GPUs where the driver allows | Intel (anv), AMD (radv), NVIDIA (its driver, or NVK); **not on the Pi 2**, whose vc4 has no Vulkan |
| pixman | software; the fallback when there is no usable GPU | any machine, slowly |

Each platform's lean wlroots carries the renderers that make sense there: GLES2 and Vulkan on
x86, GLES2 only on the Pi. Nothing in the shell needs Vulkan. Features that depend on something a
machine lacks (explicit sync needs a renderer and display with timelines; colour management needs
Vulkan) stay off there, and `caps` says so.

## Features and what they need

| Feature | Needs | Without it |
|---|---|---|
| explicit sync (linux-drm-syncobj) | renderer and DRM with timelines | the implicit way (fine on Mesa) |
| night light | a gamma table on the screen (KMS), or the Vulkan renderer | off on that screen. NVIDIA's HDMI refuses the table, so night light there needs Vulkan |
| fractional scaling | any renderer | works everywhere; costs more on a weak GPU |
| screens on a second GPU | Mesa drivers, or NVIDIA's own 560+ | the screen stays dark (NVIDIA 550) |
| colour management / HDR | Vulkan (not yet turned on) | sRGB |
| tearing (games) | a driver with async page flips | vsync |
| CUDA | NVIDIA's own driver | none (nouveau) |

## The Raspberry Pi 2

The Pi stays a target. It is set aside for now, never dropped. It runs its own armhf archive, carbonian-pi2, and nothing done
on x86 reaches it until the factory rebuilds it for armhf.

On 2026-10-19 the factory built carbonian-shell 0.24.1 for the Pi with wlroots 0.20 (GLES2 only)
and the same newer libraries as x86 (factory/x86/wlroots-0.20/README.md). That is factory work,
not shell code: the shell runs on GLES2, and pixman when it must. Installed on the Pi the same day
(`apt full-upgrade`: 14 upgraded, libwlroots-0.20 new, nothing removed), it draws the login
screen after a reboot: `caps` says gles2, no explicit sync, no colour transform, HDMI with a
256-entry gamma table (so night light can work there). The session itself is still to be tried.

The new shell recommends swaylock and swayidle; the Pi takes packages only from Carbonian's
archive, so the factory built them too, with what swaylock needs (cairo, gdk-pixbuf; found with
`closure.sh swaylock`).

What will not work on the Pi 2: Vulkan, colour management and HDR, explicit sync, probably tearing.
Fractional scaling works but is expensive on its GPU. Everything else is meant to work, and the
hardware matrix marks what does not.


### The Pi 2's GPU memory (CMA)

The Pi 2's GPU (vc4) draws from CMA: memory set aside at boot, 256 MB by default
(`/boot/firmware/config.txt`, `dtoverlay=vc4-kms-v3d`). It is shared, not lost. While the GPU
does not need it, the kernel lends it to programs (page cache, movable pages), and moves them out
when the GPU asks. `grep Cma /proc/meminfo` shows its size and what is free.

- **256 MB, the default: enough for normal use.** The session, its panels and a handful of
  terminals and apps ran for days without trouble.
- **When it runs out, the compositor crashes.** Each 1080p window costs a few MB of GPU memory.
  A stress test with a dozen windows opening and closing (tools/carbonian-stress) used it up: Mesa
  logged `GL_OUT_OF_MEMORY` and then crashed the compositor (SIGSEGV in libgallium), so the session
  ends.
- **512 MB for heavier use.** Set `dtoverlay=vc4-kms-v3d,cma-512` in config.txt (the line is
  there, commented) and reboot. With it, the same stress test ran four times without a crash, and
  MemAvailable stayed at ~640 MB. The cost: the kernel cannot use that area for its own
  structures, and handing it back to the GPU takes a moment.
## Machine classes

| Class | Example | Default | Notes |
|---|---|---|---|
| Small ARM board | Raspberry Pi 2 (vc4) | GLES2 | the floor: what must work on the least |
| Intel or AMD, one GPU | the Core Ultra notebook | GLES2 (Vulkan available) | the cleanest case; new machines may want a newer kernel or firmware |
| Hybrid, Mesa on both | Intel + NVIDIA on nouveau | GLES2, `gpu all` | nouveau cannot raise the clocks of Pascal and older: the NVIDIA is slow |
| Hybrid, NVIDIA's driver | Dell 7567 on 580, the RTX 3050 notebook | GLES2, `gpu all` with 560+ | CUDA; explicit sync; `carbonian-gpu-driver` switches between nouveau and the NVIDIA driver at boot |
| Virtual machine | VirtualBox, QEMU, VMware | GLES2 or pixman | display drivers in the live initramfs (splash 23) |

Not covered by any machine at hand yet: AMD (integrated or dedicated), ARM laptops, and
NVIDIA's open kernel modules (Turing and later: the RTX 3050 notebook can test them).

## Machines

| Machine | CPU / GPU | Status |
|---|---|---|
| Dell Inspiron 15 7567 | i7-7700HQ, HD 630 + GTX 1050 Ti (Pascal) | installed; everything in this file tested here ([notes](dell-inspiron-7567.md)) |
| Notebook with an RTX 3050 | Intel or AMD + RTX 3050 (Ampere) | next: NVIDIA open modules or nouveau + NVK, HDMI + CUDA |
| Notebook with an Intel Core Ultra | Arc (i915 or xe) | next: one GPU, high-density panel, scaling, VRR |
| Raspberry Pi 2 | Cortex-A7, vc4 | 0.24.1 installed (19/10): the login screen runs on wlroots 0.20, GLES2; the session not tried yet |
| QEMU (UEFI), VirtualBox (UEFI) | virtio-gpu, vboxvideo | live ISO and installer tested 2026-10-19 |

## How a machine is tested

1. **The live system first**, then an install. On the same machine, a problem that appears only live is the live image's.
2. **`carbonian-hwcheck`**: the battery run on the Dell, as a script that writes a report
   (docs/survey.md has what it checks). Not in it yet: guests (a browser, an editor, GIMP),
   Print's picker and sharing, pens.
3. **The report into the matrix above**, and from there into the public list of machines (site/tested.html).
4. **The test drive** (planned, docs/survey.md): the same battery, unattended, from a persistent
   live stick. It ends with the report shown and sent only if the person says yes.
