"""Turn fbrec captures into one MP4 at real speed.

usage: fbrec2mp4.py out.mp4 capture.bin[:lead_ms] [capture2.bin[:lead_ms] ...]
lead_ms: time before that recorder started (kernel + early systemd); the segment's first
frame is held for that long, so a boot segment starts at power-on. Segments are joined in
order; one cut short (e.g. killed at shutdown) ends 300 ms after its last frame.
"""
import struct
import subprocess
import sys

FPS = 30


def load(path):
    frames, end = [], None
    W = H = 0
    with open(path, 'rb') as f:
        while True:
            hdr = f.read(16)
            if len(hdr) < 16:
                break
            t, w, h, n = struct.unpack('<4I', hdr)
            if w == 0:
                end = t
                break
            data = f.read(n)
            if len(data) < n:
                break
            out = bytearray(w * h * 3)
            o = 0
            for i in range(0, len(data), 4):
                c = data[i]
                out[o:o + 3 * c] = data[i + 1:i + 4] * c
                o += 3 * c
            frames.append((t, bytes(out)))
            W, H = w, h
    if end is None:
        end = frames[-1][0] + 300
    return frames, end, W, H


dst = sys.argv[1]
timeline, offset = [], 0  # (t_ms, image) on the joined clock
for arg in sys.argv[2:]:
    path, _, lead = arg.partition(':')
    lead = int(lead or 0)
    frames, end, W, H = load(path)
    timeline.append((offset, frames[0][1]))
    timeline += [(offset + lead + t, img) for t, img in frames]
    print(f'{path}: {len(frames)} frames, {(end + lead) / 1000:.1f} s')
    offset += lead + end
print(f'total {offset / 1000:.1f} s at {W}x{H}')

ff = subprocess.Popen(['ffmpeg', '-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24',
                       '-s', f'{W}x{H}', '-r', str(FPS), '-i', '-', '-c:v', 'libx264', '-preset', 'slow',
                       '-crf', '18', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', dst],
                      stdin=subprocess.PIPE)
k = 0
for n in range(int(offset * FPS / 1000)):
    t = n * 1000 / FPS
    while k + 1 < len(timeline) and timeline[k + 1][0] <= t:
        k += 1
    ff.stdin.write(timeline[k][1])
ff.stdin.close()
ff.wait()
print('wrote', dst)
