# Carbonian live: a line in the first terminal while the system runs in RAM (nothing kept at reboot)
if [ -d /run/live ] && [ -z "$CARBONIAN_LIVE_TOLD" ] && [ -t 1 ] && \
   ! findmnt -rno SOURCE / 2>/dev/null | grep -q persistence && \
   ! grep -qs ' /run/live/persistence/' /proc/mounts; then
	export CARBONIAN_LIVE_TOLD=1
	printf '\033[35m◆\033[0m live: changes are in RAM and go at reboot. \033[1mcarbonian-persist\033[0m keeps them on this USB stick; \033[1mcarbonian-install\033[0m puts Carbonian on a disk.\n'
fi
