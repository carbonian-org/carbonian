#!/bin/bash
# Stop the VM: ACPI powerdown via ssh, then QEMU monitor, then kill.
D=/srv/x86
[ -f $D/vm.pid ] || { echo "not running"; exit 0; }
PID=$(cat $D/vm.pid)
kill -0 $PID 2>/dev/null || { rm -f $D/vm.pid; echo "not running"; exit 0; }
if [ "${1:-}" = "-f" ]; then kill $PID; else
  ssh -F $D/ssh/config -o ConnectTimeout=5 carbonian-x86 sudo systemctl poweroff 2>/dev/null \
    || echo system_powerdown | socat - UNIX-CONNECT:$D/monitor.sock 2>/dev/null
fi
for i in $(seq 60); do kill -0 $PID 2>/dev/null || { rm -f $D/vm.pid; echo stopped; exit 0; }; sleep 1; done
echo "still running after 60 s; forcing"; kill $PID; rm -f $D/vm.pid
