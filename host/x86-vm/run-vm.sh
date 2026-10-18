#!/bin/bash
# Start the Carbonian x86 dev VM (Debian trixie amd64) in the background.
#   ssh:  ssh -F /srv/x86/ssh/config carbonian-x86      (localhost:2226)
#   vnc:  localhost:5926 (display :26)
#   stop: /srv/x86/stop-vm.sh
# GPU=virgl tries virtio-vga-gl + egl-headless (needs a host DRM render node,
# which WSL does not have); the default is plain virtio-vga (KMS) and the guest
# renders with llvmpipe.
set -euo pipefail
D=/srv/x86
CPUS=${CPUS:-8}
MEM=${MEM:-4G}
SSH_PORT=${SSH_PORT:-2226}
VNC_DISPLAY=${VNC_DISPLAY:-26}
RES_W=${RES_W:-1920}
RES_H=${RES_H:-1080}
if [ -f "$D/vm.pid" ] && kill -0 "$(cat "$D/vm.pid")" 2>/dev/null; then
    echo "VM already running (pid $(cat "$D/vm.pid"))"; exit 0
fi
case "${GPU:-plain}" in
  virgl) GPUARGS=(-device virtio-vga-gl,xres=$RES_W,yres=$RES_H -display egl-headless) ;;
  *)     GPUARGS=(-device virtio-vga,xres=$RES_W,yres=$RES_H -display none) ;;
esac
qemu-system-x86_64 \
  -name carbonian-x86 -machine q35,accel=kvm -cpu host -smp "$CPUS" -m "$MEM" \
  -drive file=$D/images/carbonian-x86.qcow2,if=virtio,discard=unmap \
  -drive file=$D/images/seed.img,if=virtio,format=raw,readonly=on \
  -netdev user,id=n0,hostfwd=tcp:127.0.0.1:$SSH_PORT-:22 -device virtio-net-pci,netdev=n0 \
  "${GPUARGS[@]}" -vnc 127.0.0.1:$VNC_DISPLAY \
  -device virtio-keyboard-pci -device virtio-tablet-pci \
  -object rng-random,id=rng0,filename=/dev/urandom -device virtio-rng-pci,rng=rng0 \
  -serial file:$D/serial.log \
  -monitor unix:$D/monitor.sock,server,nowait \
  -pidfile $D/vm.pid -daemonize
echo "started pid $(cat $D/vm.pid); ssh -F $D/ssh/config carbonian-x86"
