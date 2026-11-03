# android-java

The first Android apps of carbonian-vr-phone, in Java (no Gradle: `phone-build` uses javac, d8, aapt2 and apksigner):

- `hmd`: the head tracking and picture app of the first tests (SurfaceView / GLSurfaceView, MediaCodec). Replaced by the native app
  (`branding/carbonian-vr-phone/usr/share/carbonian-vr-phone/app/hmd-native`, Rust and the NDK only), kept here as the reference.
- `xfer`: the USB transfer test (throughput and latency over adb reverse or USB tethering), with `xfer-server` on the Dell.

Not in the package. Build one from a checkout: `branding/carbonian-vr-phone/usr/lib/carbonian/vr-phone/phone-build hmd install` (needs the Android SDK
of Debian's google-android-platform-34-installer and google-android-build-tools-34.0.0-installer, and a JDK).
