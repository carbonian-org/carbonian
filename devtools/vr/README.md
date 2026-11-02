# VR dev tools

For working on Carbonian's VR (docs/vr.md) and its runtime, Carbonian's Monado (carbonian-org/monado). Not packaged:
run them from the clone. The scene they drive is the VR lab (devtools/vr-lab).

| Tool | What it does |
|---|---|
| `carbonian-vr-lab [--fg]` | starts the VR lab on the running runtime (in the background, its log in $XDG_RUNTIME_DIR/carbonian-vr-lab.log; `--fg` in the terminal); linked from /usr/local/bin on PC Carbonian. Godot from /var/tmp/vr-apps/godot or VR_LAB_GODOT |
| `build-monado.sh` | builds Carbonian's Monado without X/SDL/OpenCV into /var/tmp/monado-install and restarts carbonian-vr on it |
| `vr-record.sh [note]` | records a session inside the VR lab: the constellation tracker's dataset, raw IMU of each device, the Touch poses the driver gives out, the app's poses, B markers and shots; in /var/tmp/carbonian-vr/recordings |
| `ct-dataset.py` | reads a constellation dataset: summary, CSV of priors and found poses, `--render` both cameras as an animated WebP |
| `vr-monitor [--interval S] [--log FILE] [PROCESS ...]` | CPU, memory (PSS) and GPU (Intel through intel_gpu_top, NVIDIA through nvidia-smi) of the VR processes and of the whole machine, live in the terminal and in a CSV (`/var/tmp/vr-monitor-DATE.csv`); needs `intel-gpu-tools` and passwordless sudo for the Intel GPU |
| `vr-sim run [--gpu intel\|nvidia\|N] [--scale PCT] [--compute auto\|on\|off] [--window\|--null] [--duration S]` | the VR home on a simulated headset (no HMD) with the monitor, one command: Monado in a tmux window, the home, the CSV and a summary (settings, machine, averages and peaks) in `~/vr-sim/DATE-LABEL/`; to size the VR on any (older) machine and compare two with the same text. `vr-sim stop`, `vr-sim report [DIR]`. On NVIDIA `--compute auto` turns Monado's compute path off (its compute queue family cannot present to a Wayland window) |
| `xr-pose-probe/` | (Rust) a guided OpenXR session logging the head and both hands' grip and aim poses to a CSV, step by step |

A session's analysis (camera agreement, the guards' decisions, jitter per stage, aim error) is done with these
files; what was found and fixed is in carbonian-control `reports/monado-study.md`.
| `vr-sim run --phone [--monado PREFIX]` | the VR home on a phone as the headset (package `carbonian-vr-phone`: the app, the encoder, the settings): Monado's phone target, no window |
