#!/bin/sh
# build-monado.sh: carbonian-vr (docs/vr.md). Builds Carbonian's Monado (carbonian-org/monado, main: upstream
# gitlab.freedesktop.org/monado/monado plus Carbonian's commits, CARBONIAN.md there) from the clone
# ${MONADO_SRC:-~/dev/carbonian/monado}, with the Rift CV1 driver (rift + rift_sensor, constellation tracking through
# Ceres), without X11, XCB, SDL2 or OpenCV, into /var/tmp/monado-install (nothing goes into /usr), then restarts
# carbonian-vr on it. Debian's monado 25.0 has the Rift S driver only. The factory packages the same fork
# (packaging/build-monado.sh: monado-service, libopenxr1-monado, monado-cli); this is the quick loop for working on it
# (vr.conf names the binary).
set -e
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
	cmake ninja-build pkg-config libeigen3-dev libvulkan-dev glslang-tools libwayland-dev wayland-protocols \
	libdrm-dev libusb-1.0-0-dev libhidapi-dev libudev-dev libsystemd-dev libcjson-dev libbsd-dev libceres-dev \
	libjpeg-dev libv4l-dev zlib1g-dev libgl-dev libegl-dev
cd "${MONADO_SRC:-$HOME/dev/carbonian/monado}"
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo -DCMAKE_INSTALL_PREFIX=/var/tmp/monado-install \
	-DXRT_HAVE_SDL2=OFF -DXRT_HAVE_XLIB=OFF -DXRT_HAVE_XCB=OFF -DXRT_HAVE_OPENCV=OFF \
	-DXRT_FEATURE_WINDOW_PEEK=OFF -DXRT_HAVE_OPENGL_GLX=OFF > /var/tmp/carbonian-vr/cmake.log 2>&1
grep -E '#    (RIFT|RIFT_SENSOR|WAYLAND|WAYLAND_DIRECT|VULKAN|SDL2|XLIB|XCB|OPENCV|LIBUSB|SYSTEMD)' /var/tmp/carbonian-vr/cmake.log
ninja -C build > /var/tmp/carbonian-vr/ninja.log 2>&1 || { tail -20 /var/tmp/carbonian-vr/ninja.log; exit 1; }
ninja -C build install > /dev/null
echo "Monado in /var/tmp/monado-install: $(ls /var/tmp/monado-install/bin | tr '\n' ' ')"
ldd /var/tmp/monado-install/bin/monado-service | grep -i -E 'libx|sdl|opencv' || echo "no X, SDL or OpenCV linked"
# The app's client library and the service must be the same build (Monado refuses a client of another git
# tag: "client library version ... does not match service version"): restart the running service.
if systemctl --user is-active -q carbonian-vr.service 2>/dev/null; then
	systemctl --user restart carbonian-vr.service && echo "carbonian-vr.service restarted on the new build"
fi
