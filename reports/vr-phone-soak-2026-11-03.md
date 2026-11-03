# VR phone soak, Galaxy S21+ as headset, 03/11/2026

Recorded for comparison with other devices (the user, 03/11: "registra os resultados do soak, vamos comparar depois com outros dispositivos").
Repeat with `devtools/vr/vr-soak start` ... `stop` ... `report --md` on another phone or tablet and put the table beside this one.

## Setup

- Headset: Samsung Galaxy S21+ (Exynos 2100, 8 cores), native app `org.carbonian.hmdnative`, **flat view** (one screen-sized eye), 60 Hz, 60 frames/s.
- Dell: i7-7700HQ, GTX 1050 Ti (NVENC, direct), kernel 7.3.1-carbonian, Monado carbonian-org/monado 3c127389b (local build), carbonian-vr-home, shell 0.24.86.
- Link: USB 2 tethering, a short cable, the phone charging at 100% the whole time (so no battery drain figure). The phone lay on the desk, not in a holder.
- Length: 55 min 36 s (10:43:32 to 11:39:08), 65 phone samples (every 60 s) and 340 machine samples (every 10 s).
- Data: `data/vr-soak-2026-11-03-s21plus-{phone,machine}.csv` (columns as `vr-soak` writes them). The first sampler was `phone-sample.sh`; the tool `devtools/vr/vr-soak` is its cleaned-up successor.

## Result: stable, nothing drifted

No connection drop, no service restart, no dropped unit, thermal status 0 (none) throughout, 60 frames/s drawn from the first minute to the last.

### Device

| | start | end | min | max | mean |
|---|---|---|---|---|---|
| battery C | 33.3 | 33.3 | 33.1 | 33.3 | 33.2 |
| processor C | 36.2 | 36.2 | 35.8 | 36.5 | 36.0 |
| amplifier C | 35.0 | 35.0 | 34.7 | 35.3 | 34.8 |
| skin C | 33.8 | 33.8 | 33.6 | 33.9 | 33.7 |
| USB C | 31.5 | 31.5 | 31.3 | 31.5 | 31.4 |
| battery % | 100.0 | 100.0 | 100.0 | 100.0 | 100.0 |
| app CPU % of one core | 78.0 | 75.0 | 54.0 | 81.0 | 76.3 |
| app PSS MB | 111.0 | 106.0 | 106.0 | 113.0 | 109.2 |
| CPU busy (of 800) | 262.0 | 232.0 | 198.0 | 321.0 | 244.9 |
| GPU load % | 19.0 | 19.0 | 17.0 | 29.0 | 20.2 |
| little core kHz | 1690000.0 | 1482000.0 | 1066000.0 | 1794000.0 | 1608400.0 |
| mid core kHz | 1248000.0 | 1560000.0 | 533000.0 | 2080000.0 | 1058200.0 |
| big core kHz | 533000.0 | 533000.0 | 533000.0 | 624000.0 | 534400.0 |
| frames drawn per second | 60.0 | 60.0 | 59.0 | 61.0 | 60.3 |
| units dropped | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
Thermal status values seen: ['0']; connection drops: 0; service restarts: 0
Dell wait for the GPU / encode ms: start gpu3.3_enc5.1, end gpu3.1_enc5.2

### Machine

| | start | end | min | max | mean |
|---|---|---|---|---|---|
| CPU % | 5.8 | 6.3 | 3.4 | 14.8 | 4.6 |
| memory used MB | 4463.8 | 4439.7 | 4139.9 | 4714.0 | 4240.7 |
| CPU C | 67.0 | 71.0 | 64.0 | 86.0 | 66.8 |
| package W | 12.0 | 11.9 | 10.2 | 19.9 | 11.4 |
| NVIDIA load % | 28.0 | 26.0 | 24.0 | 30.0 | 26.2 |
| NVIDIA memory MB | 718.0 | 718.0 | 718.0 | 718.0 | 718.0 |
| monado-service CPU % | 15.7 | 15.8 | 14.8 | 17.9 | 15.3 |
| monado-service PSS MB | 305.4 | 305.4 | 304.5 | 305.4 | 305.4 |
| vr-home CPU % | 3.4 | 3.1 | 2.3 | 4.1 | 2.7 |
| vr-home PSS MB | 137.6 | 145.1 | 137.2 | 145.7 | 143.6 |
| shell PSS MB | 124.3 | 122.2 | 121.6 | 127.2 | 122.4 |

## Reading it

- The phone barely warms: 33.3 to 33.3 C battery, processor 36.2 to 36.2 C (mean 36.0), skin 33.8 C. It is charging, so this is a floor; a long session unplugged may differ.
- The app uses 76% of one core and 109 MB; the GPU sits at ~20%. The big core idles at its lowest clock (533 MHz): the work fits the little and mid cores.
- The Dell: the headset path costs 15% of a core in monado-service, 3% in the Home, the NVENC wait ~3 ms and encode ~5 ms per frame. The package draws ~11 W.
- Growth: the Home's PSS went 137.6 to 145.1 MB (+7.5 MB in 56 min, ~8 MB/h; not chased). Monado, the shell and the phone's app are flat.
- The CPU temperature peak (86 C, max) is one sample of the machine, mean 66.8 C.

## Caveats

- One hour, one run, one device; the phone was powered by the cable. Not comparable with an unplugged battery test.
- "CPU busy (of 800)" is the phone's `top` idle subtracted from 800 (8 cores); the little/mid/big columns are the first core of each cluster (cpu0, cpu4, cpu7).
- GPU load and clock come from Mali's `/sys/kernel/gpu`; a device without it leaves the columns empty.
- Latency (about 40 ms motion to photon with NVENC direct) was measured separately: docs/vr.md, "A phone as the headset".
