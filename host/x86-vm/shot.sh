#!/bin/bash
# Screenshot of the VM's display, two ways:
#   NAME.png       grim inside the guest (wlr-screencopy), as the user of the active VT's session
#   NAME-qemu.png  QEMU screendump of the virtio-gpu scanout (what a monitor would show)
#   /srv/x86/shot.sh NAME [DIR]      DIR defaults to $CARBONIAN_SHOTS or ./shots
# Works for the greeter (user _greetd) and for user sessions alike; needs an carbonian-shell on the active VT.
set -euo pipefail
NAME=${1:?usage: shot.sh NAME [DIR]}
DIR=${2:-${CARBONIAN_SHOTS:-./shots}}
mkdir -p "$DIR"; DIR=$(realpath "$DIR")
D=/srv/x86
echo "screendump $DIR/$NAME-qemu.png -f png" | socat - UNIX-CONNECT:$D/monitor.sock >/dev/null
ssh -F $D/ssh/config -n carbonian-x86 "set -e
vt=\$(cat /sys/class/tty/tty0/active)
sid=\$(loginctl list-sessions --no-legend | awk -v t=\$vt '\$7==t {print \$1; exit}')
[ -n \"\$sid\" ] || { echo \"no session on \$vt\" >&2; exit 1; }
uid=\$(loginctl show-session \$sid -P User); user=\$(id -nu \$uid)
pid=''
for p in \$(cat /sys/fs/cgroup/user.slice/user-\$uid.slice/session-\$sid.scope/cgroup.procs 2>/dev/null) \$(pgrep -u \$uid -x carbonian-shell); do
  [ \"\$(cat /proc/\$p/comm 2>/dev/null)\" = carbonian-shell ] && { pid=\$p; break; }
done
[ -n \"\$pid\" ] || { echo \"no carbonian-shell for \$user on \$vt\" >&2; exit 1; }
sock=\$(sudo ss -xlpH | grep \"pid=\$pid,\" | grep -o 'wayland-[0-9]*' | head -1)
sudo -u \$user env XDG_RUNTIME_DIR=/run/user/\$uid WAYLAND_DISPLAY=\$sock grim /run/user/\$uid/carbonian-shot.png
sudo install -m 644 /run/user/\$uid/carbonian-shot.png /tmp/carbonian-shot-\$USER.png; sudo rm -f /run/user/\$uid/carbonian-shot.png
echo \"\$vt \$user \$sock\" >&2"
scp -F $D/ssh/config -q carbonian-x86:/tmp/carbonian-shot-dev.png "$DIR/$NAME.png"
echo "$DIR/$NAME.png $DIR/$NAME-qemu.png"
