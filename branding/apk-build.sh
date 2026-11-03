#!/bin/sh
# Build the Android app of a branding package into its staged tree (stage.sh calls this for a package with a file "android"):
#   branding/<package>/android      one "key value" per line:
#     app <name>       the app, a directory phone-build finds (carbonian-vr-phone: hmd-native, Rust and the NDK only)
#     apk <dest>       where its APK goes in the package, relative to / (usr/share/carbonian-vr-phone/hmd-native.apk)
#     appdir <path>    optional: the directory holding the app's source, relative to the repository (carbonian-screen: devtools/screen/android);
#                      without it the app ships in the package (carbonian-vr-phone), and is built with the package's own phone-build
# The APK is arch-independent (the phone's arm64 is inside it), so the package is Architecture: all and is built once. Needs on the host: the
# Android SDK and NDK of Debian's google-android-platform-34-installer, google-android-build-tools-34.0.0-installer and
# google-android-ndk-r27c-installer (they download from Google), a JDK, rustup with the aarch64-linux-android target, and the release key:
#   $APK_KEYSTORE (default $BUILD_ROOT/carbonian/apk/carbonian-release.keystore) and $APK_KS_PASS_FILE (default keystore.pass beside it).
# A release is never signed with a key made on the way. Until the host is ready (the key, the SDK and NDK, the Rust target) the package is
# built WITHOUT the APK and says so loudly (carbonian-vr-phone install then builds from the sources): one package that cannot get its
# prerequisites must not stop build.sh's loop (set -e) and with it every package after it. APK_REQUIRED=1 makes a missing prerequisite an
# error: the factory sets it once the host is ready. A build that fails with everything in place is an error either way.
# The version code is the package's carbonian revision.
# Usage: apk-build.sh <package> <staged dir>
set -e
D=$(cd "$(dirname "$0")" && pwd)
P=$1 root=$2
spec=$D/$P/android
[ -f "$spec" ] && [ -n "$root" ] || { echo "usage: apk-build.sh <package> <staged dir> (the package needs a file android)" >&2; exit 2; }
get() { sed -n "s/^[[:space:]]*$1[[:space:]][[:space:]]*\(.*[^[:space:]]\)[[:space:]]*$/\1/p" "$spec" | tail -n 1; }
app=$(get app) dest=$(get apk) appdir=$(get appdir)
[ -n "$app" ] && [ -n "$dest" ] || { echo "apk-build: $P/android needs app and apk" >&2; exit 2; }
if [ -z "${APK_KEYSTORE:-}" ]; then
  [ -f "$D/../factory/host.sh" ] && . "$D/../factory/host.sh"
  APK_KEYSTORE=${BUILD_ROOT:-/srv/build}/carbonian/apk/carbonian-release.keystore
fi
APK_KS_PASS_FILE=${APK_KS_PASS_FILE:-$(dirname "$APK_KEYSTORE")/keystore.pass}
sdk=${ANDROID_HOME:-/usr/lib/android-sdk}
missing() {   # a prerequisite is not there: skip (or fail with APK_REQUIRED=1)
  echo "apk-build: *** $P WITHOUT its APK: $* ***" >&2
  [ -z "${APK_REQUIRED:-}" ] || exit 1
  rm -f "$root/android"
  exit 0
}
[ -f "$APK_KEYSTORE" ] || missing "no release keystore $APK_KEYSTORE"
[ -f "$APK_KS_PASS_FILE" ] || missing "no keystore password file $APK_KS_PASS_FILE"
ls "$sdk"/build-tools/*/apksigner >/dev/null 2>&1 || missing "no Android SDK build-tools in $sdk (google-android-build-tools-34.0.0-installer)"
ls "$sdk"/platforms/android-*/android.jar >/dev/null 2>&1 || missing "no Android platform in $sdk (google-android-platform-34-installer)"
ls "$sdk"/ndk/*/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android30-clang >/dev/null 2>&1 || missing "no Android NDK in $sdk/ndk (google-android-ndk-r27c-installer)"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
rustup target list --installed 2>/dev/null | grep -q '^aarch64-linux-android$' || missing "the Rust target aarch64-linux-android is not installed (rustup target add aarch64-linux-android)"
ver=$(awk '/^Version:/ {print $2}' "$D/$P/DEBIAN/control")
rev=${ver##*carbonian}
case $rev in ''|*[!0-9]*) echo "apk-build: the version $ver has no carbonian revision to make a version code of" >&2; exit 1 ;; esac
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
builder=$root/usr/lib/carbonian/vr-phone/phone-build
[ -z "$appdir" ] || builder=$D/carbonian-vr-phone/usr/lib/carbonian/vr-phone/phone-build   # an app of another package: the builder of the repository
XFER_APPDIR=${appdir:+$D/../$appdir} XFER_OUT=$out XFER_RELEASE=1 XFER_KEYSTORE=$APK_KEYSTORE XFER_KS_PASS=file:$APK_KS_PASS_FILE \
  XFER_VERSION_CODE=$rev XFER_VERSION_NAME=$ver sh "$builder" "$app" >&2
[ -f "$out/$app.apk" ] || { echo "apk-build: $app.apk was not built" >&2; exit 1; }
install -D -m644 "$out/$app.apk" "$root/$dest"
"$(ls -d "$sdk"/build-tools/*/apksigner | tail -1)" verify --print-certs "$root/$dest" | grep -E 'Signer #1 certificate (DN|SHA-256)' >&2
echo "apk-build: $dest (version code $rev)" >&2
