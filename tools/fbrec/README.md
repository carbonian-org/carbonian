# fbrec: console demo videos

`fbrec` records `/dev/fb0` (half resolution, RLE, duplicate frames skipped) so the boot, the
login screen and a shell session can be turned into a video.

1. Cross-compile: `arm-linux-gnueabihf-gcc -O2 -mcpu=cortex-a7 -pthread -o fbrec fbrec.c`, install on
   the Pi as `/usr/local/sbin/fbrec`.
2. A unit with `DefaultDependencies=no`, `WantedBy=sysinit.target` runs
   `fbrec /run/fbrec.bin 90` from the start of systemd; a second unit after greetd types a
   scripted session into tty1 (TIOCSTI as root, throwaway user) and touches `/run/fbrec.stop`.
3. On the PC: `python fbrec2mp4.py fbrec.bin out.mp4 <lead_ms>`, where lead_ms is fbrec's
   `ExecMainStartTimestampMonotonic` / 1000 (kernel and early systemd are held on the first
   frame). Needs ffmpeg.

Remove the units, the throwaway user and its linger afterwards.

Recording a reboot: start the recorder as a transient unit that shutdown does not stop,
`systemd-run --unit fbrec-shutdown -p DefaultDependencies=no fbrec /var/tmp/fbrec2.bin 30`,
then reboot; the boot recorder takes the next segment. Join segments in order:
`python fbrec2mp4.py out.mp4 boot.bin:7427 shutdown.bin next-boot.bin:7427`.

Speed (Pi 2, 1080p): `fbrec OUT SECONDS [FPS] [THREADS]`, default 30 fps on 2 threads (22 ms
of work per frame, ~25 fps while the boot competes for the CPU); 60 fps needs 4 threads.
Reading whole rows with memcpy is what makes it fast; `fbbench.c` measures the options.
