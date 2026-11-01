#!/bin/bash
# Records a tracking session on PC Carbonian, inside the VR lab (carbonian/devtools/vr-lab), for offline replay:
#   constellation.bin   the constellation tracker's own dataset (camera calibrations, LED models, every camera
#                       sample's blobs, priors and found poses): CONSTELLATION_TRACKER_DATA_RECORDER_OUTPUT
#   imu_*.csv           raw IMU samples of the headset and each Touch, with the driver's fused orientation
#                       (RIFT_IMU_RECORD_DIR, a local Monado commit)
#   app_poses.csv       what the app sees, one line a frame (head, left and right aim)
#   markers.csv         the moments marked in the headset with B or Y (M on the keyboard): "this went wrong"
#   clock.txt, sensor_poses.json, monado.txt, journal.txt
# The service is restarted with the recording options, and again without them when the lab closes.
# Usage: vr-record.sh [note]     (close the lab window or Ctrl-C to stop)
set -u
note="${*:-}"
root=/var/tmp/carbonian-vr/recordings
dir="$root/$(date +%Y%m%d-%H%M%S)"
lab=~/dev/carbonian/carbonian/devtools/vr-lab
godot=/var/tmp/vr-apps/godot/Godot_v4.7.2-stable_linux.x86_64
runtime=/var/tmp/monado-install/share/openxr/1/openxr_monado.json
monado=${MONADO_SRC:-~/dev/carbonian/monado}
mkdir -p "$dir"

stop_recording() {
	# Finish even if the window closes meanwhile (that SIGHUP used to kill the cleanup halfway, leaving the
	# service recording and no journal).
	trap '' HUP INT TERM
	systemctl --user unset-environment CONSTELLATION_TRACKER_DATA_RECORDER_OUTPUT RIFT_IMU_RECORD_DIR
	systemctl --user restart carbonian-vr.service
	journalctl --user -u carbonian-vr.service --since "@$start" --no-pager > "$dir/journal.txt" 2>/dev/null
	cp ~/.config/monado/rift/sensor_poses.json "$dir/sensor_poses_after.json" 2>/dev/null
	echo
	echo "Recorded in $dir:"
	for f in "$dir"/*; do
		case "$f" in
		*.csv) printf '  %-22s %8d lines\n' "${f##*/}" "$(($(wc -l < "$f") - 1))" ;;
		*) printf '  %-22s %8s\n' "${f##*/}" "$(du -h "$f" | cut -f1)" ;;
		esac
	done
	echo "  markers: $(($(wc -l < "$dir/markers.csv" 2>/dev/null || echo 1) - 1))"
}

start=$(date +%s)
python3 -c 'import time; print("unix_ns", time.time_ns()); print("monotonic_ns", time.monotonic_ns())' > "$dir/clock.txt"
[ -n "$note" ] && echo "$note" > "$dir/note.txt"
cp ~/.config/monado/rift/sensor_poses.json "$dir/" 2>/dev/null
{ git -C "$monado" log --oneline -1; git -C "$monado" status --short | head -20; } > "$dir/monado.txt"

echo "Restarting carbonian-vr with the recorders on..."
systemctl --user set-environment \
	CONSTELLATION_TRACKER_DATA_RECORDER_OUTPUT="$dir/constellation.bin" RIFT_IMU_RECORD_DIR="$dir"
systemctl --user restart carbonian-vr.service
trap 'stop_recording; exit 0' INT TERM HUP
sock="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/monado_comp_ipc"
for _ in $(seq 60); do [ -S "$sock" ] && break; sleep 0.5; done
sleep 2

cat <<EOF

Recording in $dir
In the headset: left menu button recenters; B or Y marks a bad moment (say what it was afterwards).
Suggested: sit still 10 s, point and grab on the desk, twist the wrists, hands under the desk and back,
both hands together, look around. Stop: hold the left menu button 1.5 s, or q / Esc / Ctrl-C here.

EOF
# Godot in the background, so Ctrl-C here reaches the trap at once (bash runs traps only between commands):
# it is asked to quit (SIGTERM), then killed if it hangs (a lost GPU device can).
cd "$lab" || exit 1
VR_LAB_RECORD="$dir" XR_RUNTIME_JSON="$runtime" "$godot" --path . --display-driver wayland > "$dir/godot.txt" 2>&1 &
lab_pid=$!
stop_lab() {
	kill -TERM "$lab_pid" 2>/dev/null
	for _ in $(seq 20); do kill -0 "$lab_pid" 2>/dev/null || break; sleep 0.2; done
	kill -KILL "$lab_pid" 2>/dev/null
	wait "$lab_pid" 2>/dev/null
}
lab_end() {
	# How the lab ended, from its own log: a clean quit prints "[vr-lab] quit: <how>".
	local how
	how=$(grep -m1 '^\[vr-lab\] quit:' "$dir/godot.txt" | sed 's/^\[vr-lab\] quit: //')
	if [ -n "$how" ]; then
		echo "Lab: quit cleanly ($how)."
	elif grep -q 'VkResult error -4\|DEVICE_LOST' "$dir/godot.txt"; then
		echo "Lab: CRASHED, the GPU device was lost (see godot.txt)."
	elif [ -n "${1:-}" ]; then
		echo "Lab: stopped from here ($1)."
	else
		echo "Lab: ended without a quit line (see godot.txt)."
	fi
}
trap 'echo; echo "Stopping..."; stop_lab; lab_end "Ctrl-C or the window closed"; stop_recording; exit 0' INT TERM HUP
# q or Esc in this terminal stops too (the lab's window rarely has the keyboard while the headset is on).
while kill -0 "$lab_pid" 2>/dev/null; do
	if [ -t 0 ] && read -rsn1 -t 0.5 key; then
		case "$key" in
		q | Q | $'\e')
			echo "Stopping..."
			stop_lab
			lab_end "${key/$'\e'/Esc} here"
			trap - INT TERM HUP
			stop_recording
			exit 0
			;;
		esac
	elif [ ! -t 0 ]; then
		sleep 0.5
	fi
done
wait "$lab_pid" 2>/dev/null
trap - INT TERM HUP
lab_end
stop_recording
