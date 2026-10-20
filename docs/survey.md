# Hardware reports, without telemetry

## The principle

Carbonian collects nothing on its own. It has no telemetry, no background reports, no update
pings carrying identifiers, and no "anonymous usage statistics" switched on by default. A person
may choose to tell the project what their machine is and what worked on it. That is a report they
read before it leaves, sent once, and deletable afterwards.

Why bother at all: without reports the project only knows the machines its developers own. Steam's
hardware survey shows that a voluntary, visible, minimal report is enough to see which GPUs,
drivers and screens matter.

## carbonian-survey (the client)

`carbonian-survey` does nothing until it is run. It prints the whole report and asks before
sending. `--show` only prints it.

**It sends:**
- the Carbonian version, architecture and kernel series (6.12);
- the kind of machine (laptop, desktop, board) and its model as the maker names it (for example
  "Dell Inc. Inspiron 15 7000 Gaming");
- the CPU model and thread count, and the RAM rounded to a size (16 GB);
- each GPU's vendor, PCI ID and kernel driver (with the version for NVIDIA's);
- from carbonian-shell (`caps`): the renderer, explicit sync, and each screen's size, refresh,
  scale, gamma table, VRR and whether it is built in;
- whether there is a touchpad, a touchscreen or a pen.

**It never sends:**
- user, host name, IP or MAC address;
- serial numbers, machine-id, disk names or file names;
- time zone, locale or location;
- anything typed or open.

The kernel is sent as a series (6.12), not the exact build.

**After sending**, the person gets a code: `carbonian-survey --delete CODE` removes that report.

## The server (tools/survey-server)

A single Python program with SQLite and the standard library, behind TLS (a Cloudflare tunnel or
Caddy).

**What it keeps:**
- the report, rebuilt from the known fields only (anything else is refused);
- the month it arrived;
- a hash of the delete code.

**What it never keeps:**
- IP addresses, exact times or headers;
- an access log.

**Rate limit:** about 200 reports a minute, counted without addresses.

**`GET /v1/stats`** gives the aggregates, which can be published as they are:
- reports per month and per Carbonian version;
- machine kinds and models;
- CPU vendors and RAM sizes;
- GPU vendors with their drivers;
- renderers and screen sizes.

Deployment (not done yet): a `carbonian-survey` user, the database in `/var/lib/carbonian-survey`,
a systemd unit listening on 127.0.0.1:8765, and `survey.carbonian.org` routed to it through the
tunnel. While the project is private the name stays behind Access, like the site.

## The test drive (planned)

The fuller form of the same idea, as proposed on 2026-10-19:

1. **A persistent live stick** boots and configures itself for the machine: the GPU driver choice,
   the screens. It reboots once if that is needed.
2. **Unattended, a test compositor run:**
   - commands, screen modes, scales;
   - the moments (login, lock, logout);
   - slides and animations at each speed;
   - guests (a browser, an editor, GIMP), input methods and a pen if present.
   Each step is checked from the compositor's own state and pictures (`caps`, `display`, screenshots).
3. **At the end, the result next to the survey report**, both shown in full, sent only if the
   person says yes.
4. **A thank you, and a request:** if they liked what they saw, a star on GitHub.

`carbonian-hwcheck` is its core (below).

## carbonian-hwcheck

The battery run on the Dell during development, as a script (`carbonian-survey` package). Run
inside a Carbonian session, it drives the shell through `carbonian-ctl`, looks at the screens with
grim, and puts back every setting it touches. Nothing leaves the machine.

- **The machine (read only):** model, kernel, GPUs and their drivers (nvidia-smi, Vulkan and EGL
  devices when the tools are there), input devices, battery health, backlight, lid, Wi-Fi,
  Bluetooth, the audio output.
- **The session:** `caps`; a capture of each screen, which must show something; the clipboard
  round trip; whether an input method runs.
- **The full battery** (left out with `--quick`):
  - the sheets and the overview at each animation speed, each one seen on screen, closed, and the
    screen back as it was;
  - one scale step on each screen, and back;
  - with two screens, the four screen modes, checking which screens are on;
  - the screens off and on, as idle does;
  - night light: whether a screen has a gamma table or the renderer can do it (a capture cannot
    show it);
  - the idle switch;
  - the lock, undone with swaylock's own signal (no password typed). A lock it did not make is
    never undone: a locked session stops the battery.

The report goes to `~/.cache/carbonian/hwcheck/DATE/`: `report.txt`, `report.json` (for the test
drive and the survey) and the screenshots. The exit status is the number of failed checks.

On the Dell (NVIDIA 580, two screens), 2026-10-19: 18 passed, 0 failed, in 69 s.
