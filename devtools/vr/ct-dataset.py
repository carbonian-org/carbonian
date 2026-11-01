#!/usr/bin/env python3
"""Reads a Monado constellation tracker dataset (CONSTELLATION_TRACKER_DATA_RECORDER_OUTPUT, the format of
src/xrt/tracking/constellation/t_constellation_tracker_dataset.cpp) and prints a summary, or the samples as CSV.

    ct-dataset.py constellation.bin             summary: cameras, devices, samples, found poses
    ct-dataset.py constellation.bin --csv       one line per (camera sample, device): prior and found poses
    ct-dataset.py constellation.bin --render out.webp [start_s] [seconds]
                                                what the cameras saw, side by side, 25 fps: each blob (white
                                                HMD, blue left, orange right, grey unmatched) and, as rings, the
                                                LED model drawn where the tracker found the device
"""
import math
import struct
import sys

MAGIC = 0x066A4C50
DISTORTION_MAX_DIM = 14


class Reader:
    def __init__(self, data):
        self.d = data
        self.o = 0

    def take(self, fmt):
        v = struct.unpack_from("<" + fmt, self.d, self.o)
        self.o += struct.calcsize("<" + fmt)
        return v

    def u8(self):
        return self.take("B")[0]

    def u32(self):
        return self.take("I")[0]

    def u64(self):
        return self.take("Q")[0]

    def pose(self):
        return self.take("7f")  # px py pz qx qy qz qw

    def opt(self, fn):
        return fn() if self.u8() else None

    def at_end(self):
        return self.o >= len(self.d)


def read_dataset(path):
    r = Reader(open(path, "rb").read())
    if struct.unpack_from(">I", r.d, 0)[0] != MAGIC:
        sys.exit("not a constellation tracker dataset")
    r.o = 4
    mosaics = []
    for _ in range(r.u32()):
        cams = []
        for _ in range(r.u32()):
            w, h = r.take("2I")
            k = r.take("9d")
            dist = r.take("%dd" % DISTORTION_MAX_DIM)
            model = r.u8()
            cams.append({"size": (w, h), "K": k, "dist": dist, "model": model})
        mosaics.append(cams)
    devices = {}
    samples = []
    while not r.at_end():
        try:
            kind = r.u8()
            if kind == 2:
                dev_id = r.u8()
                leds = [r.take("8fB") for _ in range(r.u32())]
                devices[dev_id] = leds
            elif kind == 1:
                sid, seq, ts, nblobs = r.take("QQQI")
                blobs = []
                for _ in range(nblobs):
                    b = r.take("IBB8f4I3f")
                    blobs.append({"dev": b[1], "led": b[2], "xy": (b[3], b[4]), "uxy": (b[5], b[6]),
                                  "size": (b[15], b[16])})
                world_cam = r.opt(r.pose)
                states = []
                for _ in range(r.u32()):
                    dev = r.u8()
                    prior = r.opt(r.pose)
                    found = r.opt(r.pose)
                    states.append({"dev": dev, "prior": prior, "found": found})
                mosaic, cam = r.take("2I")
                samples.append({"id": sid, "ts": ts, "blobs": blobs, "world_cam": world_cam,
                                "states": states, "cam": cam, "mosaic": mosaic})
            else:
                print("unknown packet %d at %d, stopping" % (kind, r.o - 1), file=sys.stderr)
                break
        except struct.error:
            break  # a truncated last packet (the service stopped mid-write)
    return mosaics, devices, samples


COLOURS = {0: (235, 235, 235), 1: (80, 150, 255), 2: (255, 150, 50)}


def qrot(q, v):
    x, y, z, w = q
    tx, ty, tz = 2 * (y * v[2] - z * v[1]), 2 * (z * v[0] - x * v[2]), 2 * (x * v[1] - y * v[0])
    return (v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx))


def render(mosaics, devices, samples, out, start=0.0, seconds=20.0, scale=0.5):
    from PIL import Image, ImageDraw
    cams = mosaics[0]
    w, h = cams[0]["size"]
    sw, sh = int(w * scale), int(h * scale)
    t0 = samples[0]["ts"] + int(start * 1e9)
    t1 = t0 + int(seconds * 1e9)
    last = {}
    frames = []
    next_t = t0
    for s in samples:
        if s["ts"] < t0:
            continue
        if s["ts"] > t1:
            break
        last[s["cam"]] = s
        if s["ts"] < next_t or len(last) < len(cams):
            continue
        next_t = s["ts"] + 40_000_000
        img = Image.new("RGB", (sw * len(cams), sh + 18), (12, 12, 16))
        d = ImageDraw.Draw(img)
        for ci in range(len(cams)):
            c = last[ci]
            ox = ci * sw
            d.rectangle([ox, 0, ox + sw - 1, sh - 1], outline=(40, 40, 50))
            K = cams[ci]["K"]
            for st in c["states"]:
                f = st["found"]
                if not f or st["dev"] not in devices:
                    continue
                for led in devices[st["dev"]]:
                    p = qrot(f[3:], led[:3])
                    p = (p[0] + f[0], p[1] + f[1], p[2] + f[2])
                    n = qrot(f[3:], led[3:6])
                    if p[2] <= 0.05 or (n[0] * p[0] + n[1] * p[1] + n[2] * p[2]) > 0:
                        continue  # behind the camera, or facing away
                    u = (K[0] * p[0] / p[2] + K[2]) * scale + ox
                    v = (K[4] * p[1] / p[2] + K[5]) * scale
                    d.ellipse([u - 4, v - 4, u + 4, v + 4], outline=COLOURS.get(st["dev"], (200, 0, 200)))
            for b in c["blobs"]:
                u, v = b["uxy"]
                u, v = u * scale + ox, v * scale
                col = COLOURS.get(b["dev"], (110, 110, 110))
                d.ellipse([u - 2, v - 2, u + 2, v + 2], fill=col)
            found = ",".join("hlr"[st["dev"]] for st in c["states"] if st["found"] and st["dev"] < 3)
            d.text((ox + 4, sh + 3), "camera %d  %d blobs  found: %s" % (ci, len(c["blobs"]), found or "-"),
                   fill=(200, 200, 200))
        d.text((sw * len(cams) - 70, sh + 3), "%6.2f s" % ((s["ts"] - samples[0]["ts"]) / 1e9),
               fill=(200, 200, 200))
        frames.append(img)
    if not frames:
        sys.exit("no frames in that window")
    frames[0].save(out, save_all=True, append_images=frames[1:], duration=40, loop=0, quality=70)
    print("%s: %d frames" % (out, len(frames)))


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    mosaics, devices, samples = read_dataset(sys.argv[1])
    if "--render" in sys.argv:
        i = sys.argv.index("--render")
        rest = sys.argv[i + 1:]
        render(mosaics, devices, samples, rest[0], float(rest[1]) if len(rest) > 1 else 0.0,
               float(rest[2]) if len(rest) > 2 else 20.0)
        return
    if "--csv" in sys.argv:
        print("ts_ns,cam,dev,blobs_matched,prior_px,prior_py,prior_pz,prior_qx,prior_qy,prior_qz,prior_qw,"
              "found_px,found_py,found_pz,found_qx,found_qy,found_qz,found_qw")
        for s in samples:
            for st in s["states"]:
                n = sum(1 for b in s["blobs"] if b["dev"] == st["dev"])
                pr = st["prior"] or ("",) * 7
                fo = st["found"] or ("",) * 7
                print(",".join(str(x) for x in (s["ts"], s["cam"], st["dev"], n, *pr, *fo)))
        return
    print("mosaics: %s" % [len(m) for m in mosaics])
    for i, m in enumerate(mosaics):
        for j, c in enumerate(m):
            print("  camera %d.%d %dx%d fx %.1f fy %.1f cx %.1f cy %.1f model %d" % (
                i, j, *c["size"], c["K"][0], c["K"][4], c["K"][2], c["K"][5], c["model"]))
    for d, leds in sorted(devices.items()):
        span = max(math.dist(a[:3], b[:3]) for a in leds for b in leds) if leds else 0
        print("device %d: %d LEDs, model span %.3f m" % (d, len(leds), span))
    if not samples:
        return
    print("samples: %d over %.1f s" % (len(samples), (samples[-1]["ts"] - samples[0]["ts"]) / 1e9))
    for d in sorted(devices):
        found = [st["found"] for s in samples for st in s["states"] if st["dev"] == d and st["found"]]
        prior = [st for s in samples for st in s["states"] if st["dev"] == d and st["prior"]]
        dist = sorted(math.sqrt(f[0] ** 2 + f[1] ** 2 + f[2] ** 2) for f in found)
        med = dist[len(dist) // 2] if dist else float("nan")
        print("device %d: found in %d samples (camera distance median %.2f m), prior in %d" % (
            d, len(found), med, len(prior)))


if __name__ == "__main__":
    main()
