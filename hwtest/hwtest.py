#!/usr/bin/env python3
"""Carbonian hardware tests for the Raspberry Pi 2 (DRAFT, not yet run on hardware).

Uses libgpiod v2 for GPIO, smbus2 for I2C ADCs, spidev for SPI. See README.md for wiring.
"""
import argparse, json, time, datetime, sys

CHIP = "/dev/gpiochip0"
GATE_IN = [(17, 27), (22, 23)]      # (A, B) pairs driven by the Pi
GATE_OUT = [24, 25]                 # gate outputs read by the Pi
LOOP_OUT, LOOP_IN = 16, 20
GATES = {
    "and": lambda a, b: a & b, "nand": lambda a, b: 1 - (a & b),
    "or": lambda a, b: a | b, "nor": lambda a, b: 1 - (a | b),
    "xor": lambda a, b: a ^ b, "xnor": lambda a, b: 1 - (a ^ b),
}

def request(outputs, inputs, bias=None):
    import gpiod
    from gpiod.line import Direction, Value, Bias
    cfg = {o: gpiod.LineSettings(direction=Direction.OUTPUT, output_value=Value.INACTIVE) for o in outputs}
    b = {"up": Bias.PULL_UP, "down": Bias.PULL_DOWN}.get(bias, Bias.AS_IS)
    cfg.update({i: gpiod.LineSettings(direction=Direction.INPUT, bias=b) for i in inputs})
    return gpiod.request_lines(CHIP, consumer="carbonian-hwtest", config=cfg)

def v(x):
    from gpiod.line import Value
    return Value.ACTIVE if x else Value.INACTIVE

def test_loopback(n=1000):
    with request([LOOP_OUT], [LOOP_IN]) as r:
        bad = 0
        for i in range(n):
            r.set_value(LOOP_OUT, v(i & 1)); time.sleep(0.0005)
            bad += (r.get_value(LOOP_IN).value != (i & 1))
    return {"test": "loopback", "pass": bad == 0, "errors": bad, "toggles": n}

def test_gate(name):
    fn, rows = GATES[name], []
    outs = [p for pair in GATE_IN for p in pair]
    with request(outs, GATE_OUT) as r:
        for (a_pin, b_pin), y_pin in zip(GATE_IN, GATE_OUT):
            for a in (0, 1):
                for b in (0, 1):
                    r.set_value(a_pin, v(a)); r.set_value(b_pin, v(b)); time.sleep(0.001)
                    y = r.get_value(y_pin).value
                    rows.append({"gate": f"{a_pin},{b_pin}->{y_pin}", "a": a, "b": b, "y": y, "expect": fn(a, b)})
    return {"test": f"gate:{name}", "pass": all(r["y"] == r["expect"] for r in rows), "rows": rows}

def test_spi_loopback():
    import spidev
    s = spidev.SpiDev(); s.open(0, 0); s.max_speed_hz = 500_000
    tx = [0xAA, 0x55, 0x00, 0xFF, 0x3C]; rx = s.xfer2(list(tx)); s.close()
    return {"test": "spi-loopback", "pass": rx == tx, "tx": tx, "rx": rx}

def read_ads1115(ch=0, addr=0x48):
    from smbus2 import SMBus
    cfg = 0x8000 | ((4 + ch) << 12) | (1 << 9) | (1 << 8) | (4 << 5) | 0x3   # single-shot, +-4.096 V, 128 SPS
    with SMBus(1) as bus:
        bus.write_i2c_block_data(addr, 1, [cfg >> 8, cfg & 0xFF]); time.sleep(0.01)
        hi, lo = bus.read_i2c_block_data(addr, 0, 2)
    raw = (hi << 8) | lo
    raw = raw - 65536 if raw > 32767 else raw
    return raw * 4.096 / 32768

def read_mcp3008(ch=0, vref=3.3):
    import spidev
    s = spidev.SpiDev(); s.open(0, 0); s.max_speed_hz = 1_000_000
    r = s.xfer2([1, (8 + ch) << 4, 0]); s.close()
    return (((r[1] & 3) << 8) | r[2]) * vref / 1023

def test_adc(kind, expect):
    volts = read_ads1115() if kind == "ads1115" else read_mcp3008()
    ok = expect is None or abs(volts - expect) <= 0.02 * max(expect, 0.1)
    return {"test": f"adc:{kind}", "pass": ok, "volts": round(volts, 4), "expect": expect}

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--gate", choices=GATES); ap.add_argument("--loopback", action="store_true")
    ap.add_argument("--spi-loopback", action="store_true")
    ap.add_argument("--adc", choices=["ads1115", "mcp3008"]); ap.add_argument("--expect", type=float)
    ap.add_argument("--dry-run", action="store_true", help="print the plan, touch no pins")
    a = ap.parse_args()
    plan = [n for n, on in (("loopback", a.loopback), (f"gate:{a.gate}", a.gate), ("spi-loopback", a.spi_loopback), (f"adc:{a.adc}", a.adc)) if on]
    if a.dry_run or not plan:
        print("plan:", plan or "nothing selected (see --help)"); return 0
    results = []
    if a.loopback: results.append(test_loopback())
    if a.gate: results.append(test_gate(a.gate))
    if a.spi_loopback: results.append(test_spi_loopback())
    if a.adc: results.append(test_adc(a.adc, a.expect))
    for r in results: print(f"{'PASS' if r['pass'] else 'FAIL'}  {r['test']}")
    out = f"hwtest-{datetime.datetime.now():%Y%m%d-%H%M%S}.json"
    json.dump(results, open(out, "w"), indent=2); print("->", out)
    return 0 if all(r["pass"] for r in results) else 1

if __name__ == "__main__":
    sys.exit(main())
