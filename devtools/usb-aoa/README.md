# usb-aoa: a phone as a USB accessory (Android Open Accessory)

No adb, no USB debugging, no tethering, no network: the Dell (host) switches the phone into accessory mode with three kinds of control
transfer (protocol version, identification strings, start), the phone reappears as `18d1:2d00` (`2d01` with adb on) with two bulk endpoints, and
the app opens them. The phone asks the user once ("let this app use the accessory?", "always" can be ticked); with the manifest's
`USB_ACCESSORY_ATTACHED` filter (manufacturer `Carbonian`, model `Screen`) the app also opens by itself when the cable is plugged.

- `aoa-test.c` (libusb): `probe`, `ping [N]`, `tx SECONDS`, `rx SECONDS`; `-s SIZE_KB -q IN_FLIGHT`. Build:
  `cc -O2 -o aoa-test aoa-test.c $(pkg-config --cflags --libs libusb-1.0)`; needs access to the USB device (sudo, or a udev rule).
- `android/aoa-test-native`: the phone's side in Rust and the NDK only (no Java code, no crates): a NativeActivity whose worker thread calls
  UsbManager through JNI by hand (getAccessoryList, hasPermission, requestPermission, openAccessory, ParcelFileDescriptor.detachFd) and then
  reads and writes the fd. Build: `XFER_APPDIR=$PWD/android sh ../../branding/carbonian-vr-phone/usr/lib/carbonian/vr-phone/phone-build aoa-test-native`;
  results of the phone's side in logcat (`adb logcat -s aoa-test`).

## First measurements (03/11/2026, Dell, Galaxy S21+ SM-G996B, Android 15, USB 2 cable: link 480M)

| | |
|---|---|
| AOA protocol | version 2 |
| round trip, 64-byte packets, 300 | min 0.18 ms, p50 0.68, p90 1.77, p99 2.25, max 3.17; none lost |
| host to phone | 25 MB/s (205 Mbit/s), the same for 64 KB, 256 KB and 1 MB transfers: the phone reads 16 KB at a time (the kernel's f_accessory buffer) |
| phone to host | 44 MB/s (356 Mbit/s) with 256 KB transfers x 8 in flight |

Same phone, USB 3 cable (link 5000M, 04e8:6860 in normal mode, 18d1:2d01 as accessory):

| | |
|---|---|
| round trip, 64-byte packets, 300 | min 0.12 ms, p50 0.35, p90 1.22, p99 1.71, max 2.52; none lost |
| host to phone | 55-58 MB/s (about 450 Mbit/s): the 16 KB reads of the phone's f_accessory remain the ceiling, only higher |
| phone to host | 199 MB/s (1.6 Gbit/s) with 1 MB x 16 in flight, 226 MB/s (1.8 Gbit/s) with 64 KB x 32 |

So the link speed matters: USB 3 lifts phone to host about five times and host to phone about twice, and halves the latency; the 5 Gbit/s is not reached
(the accessory driver, not the cable). The first run after a `tx` can show 0 MB/s: the phone's previous send thread is still writing; wait a second.
The accessory must be opened by the app (running on the phone) before the switch is tried again after a replug.

A second device, USB 2 cable (link 480M), 03/11/2026: Galaxy Tab S6 Lite (SM-P615), Android 13, normal mode 04e8:686c / 6860:

| | |
|---|---|
| round trip, 64-byte packets, 300 | min 0.30 ms, p50 0.71, p90 0.99, p99 1.28, max 1.74; none lost |
| host to phone | 19-20 MB/s (about 160 Mbit/s), again 16 KB per read |
| phone to host | 43-45 MB/s (344-357 Mbit/s) |

The tablet behaves like the S21+ on the same link speed (a little slower host to device). On a replug the app has to be running before the switch.

The video of carbonian-screen and carbonian-vr-phone needs 25 to 50 Mbit/s: an order of magnitude below any of these.
