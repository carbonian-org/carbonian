# Dell Inspiron 15 7000 Gaming (7567)

Tested 2026-10-18 with the live ISO 2026-10-18a (Carbonian 13, kernel 6.12.113+deb13-amd64), booted
from a USB stick written in DD mode, UEFI with Secure Boot off.

| Part | Hardware | Driver | State |
|---|---|---|---|
| CPU | Intel Core i7-7700HQ, 4 cores / 8 threads, 16 GB | | 8 shards at boot |
| Graphics | Intel HD Graphics 630 (KBL GT2), internal panel eDP 1920x1080 | i915 | the compositor; console grid 120x33; GL 60 FPS (vsync) |
| Graphics | NVIDIA GeForce GTX 1050 Ti Mobile (GP107M), the HDMI port | nouveau | PRIME offload works: `DRI_PRIME=1 carbonian-gears` renders on NV137, 60 FPS; the whole session drawn on it with `gpu other` (carbonian-shell 0.20.4) |
| Wi-Fi | Qualcomm Atheros QCA6174 802.11ac | ath10k_pci | works once wpasupplicant is installed (carbonian-desktop 10); "failed to load ath10k/cal-pci-*.bin" is normal |
| Bluetooth | Qualcomm Atheros (USB 0cf3:e007) | btusb | hci0 up, not blocked |
| Ethernet | Realtek RTL8111/8168 | r8169 | works |
| Sound | Intel CM238 HDA (PCH), NVIDIA HDMI audio | snd_hda_intel | PipeWire sink and source on the built-in codec |
| Touchpad | Synaptics I2C (DLL0798 06CB:7E92) | i2c_hid, hid_multitouch | pointer and gestures work; psmouse errors at boot are harmless |
| Keyboard | AT, Dell WMI hotkeys, Intel HID | | works |
| Webcam | Sunplus Integrated_Webcam_HD | uvcvideo | detected |
| Battery, backlight | BAT0, intel_backlight | | readable; brightness 937 max |
| Sleep | s2idle, deep (default) | | not tested yet |
| Sensors | coretemp, acpitz | | readable |

## Notes

- **Storage in RAID mode.** The BIOS ships the SATA controller in RAID mode: the kernel finds the
  NVMe drive remapped and hidden ("Switch your BIOS from RAID to AHCI mode to use them"). To install
  on it, set AHCI in the BIOS (a Windows on that drive has to be prepared for AHCI first).
- The live ISO lacked wpasupplicant (network-manager only recommends it): Wi-Fi stayed "unavailable"
  until it was installed. Fixed in carbonian-desktop 13.0+carbonian10.
- Firmware warnings at boot (TPM, DMAR RMRR, WMI) are the BIOS's, not Carbonian's.
- `i915: Failed to probe lspcon` at boot: the HDMI port is on the NVIDIA GPU here; harmless.

## Installed (19/10/2026)

On the NVMe (ADATA 256 GB), SATA set to AHCI first; Windows, BitLocker and Dell's recovery
partitions erased. The live system was copied to disk by a draft installer, which upgraded it
from the archive and installed Debian's signed shim and GRUB. Secure Boot works.

What the first install lacked, and was fixed on the machine (now going into the packages):
- carbonian-theme's quiet boot was not applied, because GRUB came after the theme was configured:
  the menu showed for 5 s and the kernel ran with `quiet` only.
- i915 was not in the initramfs: the display driver took over in the middle of the boot
  animation. carbonian-splash now adds the boot GPU's driver (an initramfs hook, carbonian-kms).
- The BIOS leaves 12 machine-check reports (`mce: [Hardware Error]`, KERN_EMERG) that passed
  `loglevel=3` onto the screen: `mce=nobootlog`.
- The compositor opened the NVIDIA GPU as well, and closing it at logout woke the GPU up: 2.3 s
  of empty screen. `gpu boot` (the default since carbonian-shell 0.20.4) leaves it asleep.

## NVIDIA's own driver (19/10/2026)

Debian 13's `nvidia-driver` 550.163.01 from non-free, built by DKMS (Secure Boot was off on this
machine, so no key to enrol), with `nvidia-drm modeset=1 fbdev=1`:

| What | Result |
|---|---|
| `nvidia-smi` | GTX 1050 Ti seen, P8 at idle |
| CUDA (`nvidia-cuda-toolkit` 12.4) | nvcc builds for sm_61; a vector add over 16 M floats runs, no error |
| PRIME offload, OpenGL/EGL | `carbonian-dgpu es2gears_wayland`: drawn on the NVIDIA, shown on the panel |
| PRIME offload, Vulkan | `carbonian-dgpu vkcube`: "Selected GPU 1: NVIDIA GeForce GTX 1050 Ti" |
| The session with `gpu boot` | clean: Intel draws, no errors |
| The HDMI port (wired to the NVIDIA), `gpu all` | dark: wlroots 0.18 cannot render into a buffer on the NVIDIA for a screen on it ("Failed to create FBO", "multi-GPU destination buffer"); `WLR_DRM_NO_MODIFIERS` does not help |
| `gpu other` (NVIDIA draws everything) | the panel fails instead (no swapchain for eDP-1) |
| `WLR_RENDERER=vulkan` | not built into Carbonian's lean wlroots: the compositor does not start (the text login takes over, as it should) |

So with this driver the machine can have CUDA or its HDMI port, not both. Tried again on wlroots
0.20 (carbonian-shell 0.24): GLES2 fails the same way, and the Vulkan renderer runs the session but
cannot import the Intel's buffers on the NVIDIA (`getMemoryFdPropertiesKHR`), so the HDMI port stays dark. `carbonian-gpu-driver
nouveau|nvidia` switches at the next boot: `nouveau` refuses NVIDIA's modules on the kernel command
line, loads nouveau past the blacklist the NVIDIA packages ship, and sets `gpu all`; `nvidia` undoes
that and sets `gpu boot`. Both directions tested. What may lift the limit: a driver of 555 or later
(explicit sync, newer GBM), or wlroots built with its Vulkan renderer.

Guests under the session, tried the same day: Chromium 155 and VS Code 1.142 pick Wayland on their
own (no flags, no XWayland) and dock in their pane; GIMP 3.0 docks with its menus, its splash and its
welcome window float centred. The welcome window's content sits about 24 px up and left of its
frame: GTK declares a shadow margin it does not draw there (open).

## NVIDIA 580, the last driver for Pascal (19/10/2026)

From 590 on NVIDIA's driver no longer supports Pascal (the GTX 1050 Ti), so 580 is the last for this
card. Debian has 550 at most, and NVIDIA's Debian 13 repository starts at 590. The driver came from
NVIDIA's **Debian 12** CUDA repository:
- `nvidia-driver-pinning-580` holds the branch;
- `cuda-drivers-580` brings 580.178.04 through DKMS;
- `cuda-toolkit-12-9`, because CUDA 13 dropped Pascal too.

Two exceptions, on this machine only (not Carbonian defaults):

- **apt's Sequoia policy.** Trixie's sqv refuses NVIDIA's repository key, whose binding
  signatures are SHA1. `/etc/crypto-policies/back-ends/apt-sequoia.config` moves
  `sha1.second_preimage_resistance` to 2027-12-31.
- **CUDA 12.9 against glibc 2.41.** `cospi`, `sinpi`, `cospif` and `sinpif` are declared with
  `noexcept(true)` in `crt/math_functions.h`; the original is kept as `.orig`.

| Test | Result |
|---|---|
| carbonian-gpu-driver nvidia (580: `gpu all`) | the session on both GPUs |
| **HDMI port (on the NVIDIA)** | **on**: the second screen's session drawn and captured; 550 left it dark |
| explicit sync | offered (`caps`: explicit-sync=yes) |
| CUDA 12.9 | the vector add runs on sm_61, no error |
| PRIME offload (EGL) | renderer: NVIDIA GeForce GTX 1050 Ti |
| screen modes, scaling on the HDMI, the lock | as on nouveau |
| night light on the HDMI | NVIDIA refuses the KMS gamma table (one failed commit, then the renderer's way, which GLES2 does not apply): no night light on that screen unless the renderer is Vulkan |

The Dell is left on NVIDIA 580: CUDA, the HDMI port and explicit sync, all at once.
`carbonian-gpu-driver nouveau` goes back.
