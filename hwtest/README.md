# Hardware test plan (Raspberry Pi 2, Carbonian Lite and Micro)

Status: **planned, not run yet** (no physical access when written, 2026-10-14).
The scripts here are untested drafts; run `hwtest.py --dry-run` first.

## Electrical rules

- Pi GPIO is **3.3 V only, not 5 V tolerant**. Use 74HC/74LVC logic **powered from 3.3 V**
  (pin 1 or 17). 74LS, or 74HC powered from 5 V, needs a level shifter or it will damage the pin.
- Common ground with the Pi (pin 6, 9, 14, ...).
- Tie unused gate inputs to GND or 3.3 V; floating inputs make outputs oscillate.
- LEDs: 330 R - 1 k in series. Max ~16 mA per pin, ~50 mA total from GPIO.
- The Pi has **no analog input**: analog goes through an external ADC.

## Pin map (BCM), clear of I2C / SPI / UART

| Role | GPIO | Header pin |
|---|---|---|
| Gate inputs (Pi outputs) A0, B0, A1, B1 | 17, 27, 22, 23 | 11, 13, 15, 16 |
| Gate outputs (Pi inputs) Y0, Y1, Y2, Y3 | 24, 25, 5, 6 | 18, 22, 29, 31 |
| Digital loopback out -> in | 16 -> 20 | 36 -> 38 |
| PWM (analog loop) | 18 | 12 |
| I2C SDA / SCL (ADS1115, PCF8591) | 2 / 3 | 3 / 5 |
| SPI MOSI / MISO / SCLK / CE0 (MCP3008) | 10 / 9 / 11 / 8 | 19 / 21 / 23 / 24 |

## Tests

| # | Test | Wiring | Pass criteria |
|---|---|---|---|
| 1 | Digital loopback | wire GPIO16 -> GPIO20 | read == written for 0/1, 1000 toggles; pull-up/pull-down on open input read 1/0 |
| 2 | Logic gate truth table | 74HC08/00/32/86 at 3.3 V: inputs from A/B, output to Y | every input combination matches the gate's table |
| 3 | Edge / latency | gate output or button on an input | gpiod edge events seen for every toggle; latency histogram |
| 4 | SPI loopback | jumper MOSI (10) -> MISO (9) | `xfer2(bytes) == bytes` |
| 5 | ADC, I2C | ADS1115 at 0x48 (ADDR->GND), A0 on a pot or divider | reading within 2% of the expected voltage |
| 6 | ADC, SPI | MCP3008 on CE0, CH0 on a pot or divider, VREF 3.3 V | reading within 2% (10-bit) |
| 7 | Analog closed loop | GPIO18 PWM -> RC (10 k + 10 uF) -> ADC input | measured V ~= duty x 3.3 V at 0/25/50/75/100% |

## Running

Lite: `python3 hwtest/hwtest.py --gate and` (libs: python3-libgpiod, gpiozero, smbus2, spidev).
Micro: copy `hwtest.py` to `/data/scripts/` and run with `python3` (same libs are in the image).
Results are printed as a PASS/FAIL table and written to `hwtest-<date>.json`.
