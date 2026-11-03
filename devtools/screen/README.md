# devtools/screen

Prototype of carbonian-screen (docs/screen.md), milestone 1: a phone or tablet on a USB cable as a second screen.

- `carbonian-screend.c`: raw frames on the standard input -> NVENC (called directly, nvenc.c) -> the device's app. `--dump FILE` writes the H.264 stream.
  Build: `gcc -O2 -I/usr/include carbonian-screend.c nvenc.c -o carbonian-screend -ldl -lpthread` (needs libffmpeg-nvenc-dev for ffnvcodec's headers and the NVIDIA driver).
- `nvenc.[ch]`: a copy of monado's compositor/main/comp_phone_nvenc.[ch] with a pixel order choice (BGRA, what a Wayland capture gives).
- `android/screen-android`: the app (Rust and the NDK only, like carbonian-vr-phone's hmd-native).

Test without a device (03/11, the Dell, GTX 1050 Ti): `ffmpeg -f lavfi -i testsrc2=size=1920x1200:rate=60 -pix_fmt bgra -f rawvideo -frames:v 240 - | carbonian-screend --size 1920x1200 --dump out.h264`:
valid H.264, 240 frames, the colours right, 7.8 ms to encode a 1920x1200 frame (the copy included), 90 frames/s sustained.

Feeding it a real screen until the shell has virtual outputs: `wf-recorder -c rawvideo -x bgr0 -g "X,Y WxH" -f /dev/stdout | carbonian-screend --size WxH`.
