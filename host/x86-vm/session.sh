#!/bin/bash
# Start (or restart) an Carbonian user session in the VM: carbonian-session on a VT, as a test user.
#   /srv/x86/session.sh [VT] [USER]        default: VT 2, user obtest
#   /srv/x86/session.sh stop [VT]
# The session is a transient unit carbonian-vtN with PAM (logind seat0 session on that VT).
# getty is masked on that VT for the run (--runtime: back after reboot), then the VT is shown.
set -euo pipefail
SSH=(ssh -F /srv/x86/ssh/config -n carbonian-x86)
if [ "${1:-}" = stop ]; then
  VT=${2:-2}
  "${SSH[@]}" "sudo systemctl stop carbonian-vt$VT 2>/dev/null; sudo systemctl reset-failed carbonian-vt$VT 2>/dev/null; sudo systemctl unmask --runtime getty@tty$VT -q; true"
  exit 0
fi
VT=${1:-2}; U=${2:-obtest}
"${SSH[@]}" "set -e
sudo systemctl stop carbonian-vt$VT 2>/dev/null || true
sudo systemctl reset-failed carbonian-vt$VT 2>/dev/null || true
sudo systemctl mask --runtime -q getty@tty$VT
sudo systemctl stop getty@tty$VT autovt@tty$VT 2>/dev/null || true
sudo chvt $VT
sudo systemd-run -q --unit carbonian-vt$VT -p PAMName=login -p TTYPath=/dev/tty$VT -p User=$U \
  -p StandardInput=tty-force -p TTYVTDisallocate=yes /bin/sh -c 'cd && exec /usr/bin/carbonian-session'
uid=\$(id -u $U)
for i in \$(seq 50); do
  pid=\$(pgrep -u $U -n -x carbonian-shell || true)
  s=\$([ -n \"\$pid\" ] && sudo ss -xlpH | grep \"pid=\$pid,\" | grep -o 'wayland-[0-9]*' | head -1 || true)
  [ -n \"\$s\" ] && break; sleep 0.2
done
echo \"session on tty$VT as $U: XDG_RUNTIME_DIR=/run/user/\$uid WAYLAND_DISPLAY=\${s##*/}\""
