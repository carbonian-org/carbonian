# carbonian-home: notes for whoever picks it up

What the first session (27/10/2026, on the Dell) found and decided while building carbonian-home. The code is
`branding/carbonian-home` (the package: `usr/bin/carbonian-home`, `etc/carbonian/home.conf`, the man pages
`carbonian-home(1)` and `home.conf(5)`), the tests are `tests/carbonian-home/test_home.py`
(`python3 -m unittest tests/carbonian-home/test_home.py`, about 85 runs in 5 s, no network). The callback page
for sign-ins is in the website repository, `home/callback/` (published 27/10 by the PC). This file is the context
that is not in the code: why it is so, what each maker offers, what was tried and failed, what is open.

## Rules the user set

- **Each maker through its own API or SDK**, never an aggregator. LG through ThinQ Connect, Samsung through
  SmartThings (Samsung's own API; not used for other brands), Midea, Tapo, Elgin, Verisure each through theirs.
  When a maker has no official API, the protocol its own app speaks, said to be unofficial; never a third-party hub.
- **Standard library only.** The SDKs are read for their contract and reimplemented with urllib: no pip, so it
  runs where Carbonian runs (the Pi 2 included). A maker whose protocol needs crypto (AES) would take Debian's
  `python3-pycryptodome`, never a pip package.
- **A package of its own**, carbonian-home, not part of carbonian-theme (the user's call: "an app of Carbonian").
- **Configuration** follows docs/configuration.md: `/etc/carbonian/home.conf`, the user's file winning key by key.
  Tokens are not in it: each alone in its file, mode 600, refused otherwise.
- **Scenes belong to the house**: `scene NAME KIND WHICH SETTINGS`, one line per kind of device (`aircon`, `tv`
  today), so one scene can set devices of several makers.
- **Every command can be cancelled at any moment** (Ctrl+C, SIGTERM, SIGHUP): clean exit, 128 + signal.
- **A progress line while a cloud answers**, on a terminal only (`-q` turns it off); scripts see results alone.
- **Work on main** (control/CLAUDE.md): the first session wrongly used branches; they were merged and deleted.

## The house (27/10)

| Maker | Devices | Way in | State |
|---|---|---|---|
| LG | 5 air conditioners RAC_056905_WW: Suíte, Sala, Quarto, Escritório, Sala de Jantar | ThinQ Connect (cloud), PAT | done |
| Samsung | TV UN50KU6000 (2016) "[TV] Bichones Living Room"; SmartTag; phone "Ragnar" (presence) | SmartThings (cloud), OAuth | TV done; the user signed in |
| Samsung | washer (2026) | SmartThings | not in the SmartThings account yet: the user has to add it in the app |
| Midea | fridge | M-Smart LAN protocol (unofficial) | not started |
| Elgin | a light | Tuya local (likely; unconfirmed) | not started |
| TP-Link | 2 Tapo cameras | RTSP/ONVIF (official) + the app's protocol | not started |
| Verisure | alarm | the app's API (unofficial) | not started; a decision pending (below) |

**Network:** a ping sweep of the Dell's 192.168.15.0/24 on 27/10 (evening) found 11 hosts: four with **Ohsung** Wi-Fi
modules (`1c:39:29`, .4 .11 .13 .14: LG's appliance module maker, so four of the five air conditioners; they answer
ping, no TCP port open), an Amazon device (.5), ASUS (.2, the router's mesh?), Intel and MSI machines, a phone with
a random MAC, the Pi (.6). No Tapo (554/2020), no Tuya (6668), no Midea (6444; the UDP discovery below got no
answer). The local makers (Midea, Tuya, Tapo) need the Dell to reach them: ask the user where they are.

## LG ThinQ Connect (done)

- Contract from LG's `thinqconnect` 1.0.14 (Apache-2.0; its deps aiohttp, awsiotsdk, cryptography are why it is
  reimplemented). Base `https://api-{kic|aic|eic}.lgthinq.com/` by country (BR is `aic`; the country lists are
  copied from its country.py). Headers: `Authorization: Bearer PAT`, `x-country`, `x-message-id` (urlsafe base64 of a
  uuid4 without padding), `x-client-id` (one uuid per machine, kept in `~/.local/state/carbonian/thinq-client-id`),
  `x-api-key: v6GFvkweNo7DK7yD3ylIZ9w52aKBU0eJ7wLXkSR3` (the key every client sends), `x-service-phase: OP`;
  control adds `x-conditional-control: true`. Endpoints: `GET devices`, `devices/{id}/profile`, `devices/{id}/state`,
  `POST devices/{id}/control`. Answers are `{"response": ...}` or `{"error": {"code", "message"}}`.
- PAT from https://connect-pat.lgthinq.com, in `~/.config/carbonian/thinq-token`.
- **On the RAC_056905_WW `targetTemperature` is read-only.** The writable target is per mode:
  `coolTargetTemperature` (18-30, step 0.5), `heatTargetTemperature` (16-30), `autoTargetTemperature` (18-30);
  FAN has none. The code reads the profile (`temperatureInUnits` list per unit, or `temperature`) for which key is
  writable in the current mode, its range and step. The first version wrote `targetTemperature` and would have
  been refused: found only by reading a real profile.
- State shapes: `operation.airConOperationMode` POWER_ON/OFF, `airConJobMode.currentJobMode`
  (HEAT FAN COOL AUTO AIR_DRY), `airFlow.windStrength` (LOW MID HIGH AUTO), `temperatureInUnits` (C and F entries).
- Sequential calls were slow (17.6 s for five units); the units are read in parallel and profiles fetched once,
  when first needed (3.9 s).
- Not used yet: MQTT push events (they need awsiotsdk); energy endpoints.

## Samsung SmartThings (done for the TV)

- API `https://api.smartthings.com/v1/`: `devices` (paged: follow `_links.next.href`, only on SmartThings's own
  host, so the token goes nowhere else), `devices/{id}/status`, `/health`, `POST /commands`
  `{"commands": [{component, capability, command, arguments}]}` (several in one request, run in order).
- **Personal tokens made since 30/12/2024 last 24 h.** Continuous use needs OAuth: `carbonian-home login samsung`.
  - First time it registers carbonian-home in the account as the OAuth-In app `smartthings apps:create` makes
    (read in smartthings-cli `src/lib/command/util/apps-user-input-create.ts`): `POST /v1/apps` with
    `appType API_ONLY`, `classifications [CONNECTED_SERVICE]`, `singleInstance true`, `principalType LOCATION`,
    `oauth {clientName, scope, redirectUris}`; the answer's `oauthClientId`/`oauthClientSecret` are shown only once
    and kept in `~/.config/carbonian/smartthings-app` (600). The PAT needs the **Apps** scope for this.
  - Authorize `GET /v1/oauth/authorize` (client_id, response_type=code, redirect_uri, scope, state); token
    `POST /v1/oauth/token`, HTTP Basic client auth, form `grant_type=authorization_code|refresh_token`.
    Access lasts ~24 h; **a refresh token works once** and a new pair comes back; refresh ends after ~29 days unused.
  - The session (`~/.local/state/carbonian/smartthings-session`, 600) is renewed 5 min before it ends or once on a
    401, **under a file lock, reading the file again first**: the widget and a command renewing together would
    otherwise spend the same refresh token twice and lose the session.
  - **SmartThings refuses localhost callbacks.** Tried on the user's account: its gate answers **403** at
    `/oauth/authorize` to any request whose address has `localhost` or `127.0.0.1` in it, registered or not
    (`http://localhost`, `http://127.0.0.1`, `https://localhost`); `http://[::1]` (not registered) passed to the
    login page, so it is a gate on the text, not the OAuth check. Registration allows plain http only for "local
    host domains" and refuses `[::1]` (422). SmartThings staff answered the same 403 elsewhere (forum, June 2026).
  - So the sign-in comes back to **https://carbonian.org/home/callback/samsung/** (home.conf `samsung-callback`;
    the sign-in adds a missing callback to the app itself). The page (website `home/callback/`, one copy per
    maker, the maker read from the path) says maker -> Carbonian, what happens next, and shows `CODE:STATE` to
    copy into the terminal. It loads nothing, sends nothing, uses textContent only; makers are named in a badge,
    never drawn with their logos (it must not look like the maker's own page). The terminal also takes the
    address the browser ends at, or the code alone (then the state cannot be checked, and it says so).
- The TV: capabilities `switch`, `audioVolume`, `audioMute`, `samsungvd.mediaInputSource` (map dtv=TV, HDMI1 named
  "Desconhecido (HDMI 1/DVI)", shown as HDMI1), `custom.soundmode` (Padrão, Música, Filme, Voz Destacada,
  Amplificar), `samsungvd.remoteControl send(keyValue)` (UP DOWN OK HOME BACK MENU SOURCE 0-9 CHUP...),
  `custom.launchapp`, `tvChannel`, `mediaPlayback`. **`samsungvd.supportsPowerOnByOcf` is false: it turns off over
  the network but not on**; "tv on" says so before sending.
- The phone's `presenceSensor` (home/away) is there and unused: a trigger for scenes ("arriving home") later.

## Tapo cameras (researched, not started)

- No SDK from TP-Link. Official: **RTSP** `rtsp://USER:PASS@IP/stream1` (high) or `stream2`, port 554, and
  **ONVIF** Profile S on 2020 (PTZ, presets), with the "camera account" made in the Tapo app (Advanced settings).
  ONVIF is SOAP with WS-UsernameToken: standard library is enough. Video in a widget pane: mpv (installed) docks.
- Privacy mode, motion detection, siren, light: only through the app's protocol. Reference: **pytapo 3.4.30**
  (MIT, JurajNyiri). Read 27/10: it talks only to the camera (no other host), skips TLS checks (self-signed) and
  protects the session itself; `setPrivacyMode` is `setLensMaskConfig {"lens_mask": {"lens_mask_info":
  {"enabled": "on"}}}` through `executeFunction`. It picks one of three logins by firmware: the old one (HTTPS
  `/stok=.../ds`, AES-CBC with a key from the password and nonces, a SHA-256 tag per request), KLAP (imported from
  **python-kasa, GPL-3.0-or-later, at import time, always**), and on newer firmware **SPAKE2+**, whose
  `spake2p.py` is standard library only. **Newer firmware needs the TP-Link cloud account password** (user `admin`),
  not only the camera account. A `media_stream/convert.py` runs ffmpeg through `os.system` with paths: not needed.
- Plan agreed: RTSP/ONVIF first; privacy and motion by adapting pytapo's old and SPAKE2+ transports (MIT, keep the
  notice; AES from python3-pycryptodome), never importing pytapo (it drags the GPL kasa in). Ask the user the
  cameras' model and firmware first: it decides whether the cloud password is needed.

## Elgin light (researched, not started)

- Elgin's "Elgin Smart" app is very likely Tuya underneath (not confirmed). Local control is Tuya's LAN protocol
  (port 6668, versions 3.3/3.4/3.5) with the device's **local key**, got once from Tuya's cloud (the Smart Life
  account, sometimes after pairing the bulb again there). References: tinytuya, tuya-local, localtuya.
- Need from the user: the bulb's model; whether it shows in Smart Life.
- 27/10: a 20 s listen on UDP 6666/6667/7000 (Tuya devices announce themselves there) heard nothing: the bulb is
  not on the Dell's network. Shops and buyers say Elgin's bulbs are Tuya white label and pair in Smart Life too.
  Plan: pair it in **Smart Life** (2.4 GHz), not Elgin Smart: a white-label app's account usually cannot be linked
  to Tuya's developer platform (iot.tuya.com), where Tuya's own OpenAPI gives the device's `local_key` once; then
  only the LAN protocol, keys kept 600.
- 27/10, later (the user: the bulb is on the same network): found at **192.168.15.16** (MAC `10:d5:61`, Tuya's
  module), TCP 6668 open, announcing on UDP 6667 every few seconds. The announcement is AES-128-ECB with the
  public key md5(`yGAdlopoPVldABfn`), payload from byte 20 to -8: `{"gwId": "ebbd68b06b59602596mu7k", "productKey":
  "keytg5kq8gvkv9dh", "version": "3.3", "encrypt": true}`. A 3.5 announcement (`6699`, UDP 7000, AES-GCM with the
  same key, header bytes 4-18 as AAD) came once from .3, a random MAC: likely a phone with the app open, not a device.
  Debian's `python3-cryptography` (43, installed) has AES-ECB and AES-GCM: no pycryptodome needed for Tuya.

## Midea fridge (researched, not started)

- No usable official API: the "MideaSDK" repository (midea-sdk.github.io) is an old static site (2017).
- The app's protocol is M-Smart over the LAN (port 6444); "V3" devices need a token and key from Midea's cloud
  once. `msmart-ng` (MIT) covers only air conditioners (0xAC). **`midea-local` 14.0.0 (MIT)** covers the fridge,
  type **0xCA**: actual and set temperatures of fridge, freezer and flex zones, doors and "door open too long"
  (fridge, freezer, bar), variable modes (soft_freezing, zero_fresh, cold_drink...), humidity, ice, energy;
  `set_attribute` for what the model allows. Its deps (aiohttp, pycryptodome...) mean reimplementing the part needed.
- A door left open is the obvious alert for the widget.
- **Discovery** (`discover.py`): a 72-byte packet (`5a5a 0111 4800 92`, zeros, a fixed 32-byte tail) by UDP broadcast
  to ports 6445 and 20086; a device answers with `5a5a` (V2) or `8370` + `5a5a` at offset 8 (V3), the body after
  byte 40 AES-128-ECB with a fixed key (`LocalSecurity`), holding port, serial, model, the `midea_XX_YYYY` SSID (XX
  the type, `ca` for a fridge). Sent on 27/10 from the Dell: no answer.
- **Keys**: a V3 device needs a token and key per device from the cloud of the app it was paired with (Brazil is
  most likely **MSmartHome**, `SmartHomeCloud` in `cloud.py`; also NetHome Plus, Midea Air). The user signs in
  (`carbonian-home login midea`, the user typing the password, like Samsung); the keys are fetched once and kept 600.
- **Crypto**: AES-ECB/CBC and an MD5/SHA-256 handshake: Debian's `python3-pycryptodome` (not installed on the Dell yet).

## Verisure alarm (researched, not started)

- No official API. **securitas-direct-new-api** (Apache-2.0, HACS "Verisure OWA") lists Brazil: the app's GraphQL
  API, password once plus an **SMS code**, then a long-lived saved sign-in (keep the token, not the password).
  Modes: home, away, night, vacation; disarm; force-arm; Sentinel sensors; on-demand camera pictures (up to 30 s);
  individual door contacts are not exposed. **Verisure's firewall answers 403 to frequent polling: 120 s between
  updates, 2 s between requests.**
- **Pending decision (asked twice, no answer yet):** the proposal is status and arm only, with disarm off by
  default (anyone with the user's shell could open the house).

## Rejected and why

- **SmartThings as an aggregator** (asked 27/10): a good API, but new PATs last 24 h, it gives only basic control
  of Tapo/Tuya, LG through the Home Connectivity Alliance covered washers/dryers/dishwashers (no confirmed AC, no
  Brazil), nothing for Verisure. The user then set the rule "each maker through its own API".
- **Home Assistant / Homebridge**: aggregators, against the rule.
- **The thinqconnect / pytapo / msmart packages themselves**: pip dependencies (and the GPL kasa for pytapo).
- **Matter** is the open, local standard to watch: a device with Matter could replace its maker's API.

## What is installed on the Dell (27/10)

- carbonian-home from a local `dpkg-deb` of the repository tree (the factory publishes it from main):
  `cp -a branding/carbonian-home /tmp/x/root; chmod -R go-w /tmp/x/root; dpkg-deb --root-owner-group --build
  /tmp/x/root /tmp/x/h.deb; sudo dpkg -i /tmp/x/h.deb` (the clone's umask is 002: without chmod the files are
  group-writable; a conffile keeps its first mode, so fix /etc/carbonian/home.conf by hand if needed).
- The user's `~/.config/carbonian/widgets.conf` runs `carbonian-home widget` where cbonsai was (its line commented
  under it). The user's `~/.config/carbonian/home.conf`: `samsung-callback
  https://carbonian.org/home/callback/samsung/` and the scenes `inverno` (aircon all heat 23°C fan low) and `verao`
  (aircon all cool 19°C fan mid); the user ran `inverno` for real.
- Tokens: `thinq-token`, `smartthings-token` (24 h PAT, no longer needed now that the user is signed in: the sign-in
  says `rm` it), `smartthings-app`, and the session in `~/.local/state/carbonian/`.

## Open

- Samsung washer: add it in the SmartThings app, then a `washer` kind (state, time left, end of cycle; remote start
  only when enabled on the machine).
- Verisure: the disarm decision; then status/arm, kind `alarm`, scene lines (`scene sair alarm casa arm away`).
- Midea: the fridge is not paired with any app yet (the user, 27/10). The keys of a V3 device are made by the
  cloud at pairing, so the user pairs it in **MSmartHome** on the Dell's Wi-Fi (2.4 GHz) first; then discovery,
  `login midea`, a `fridge` kind.
- Tapo, Elgin, Midea: where they are on the network; Tapo camera account and the cameras' model/firmware;
  Elgin's model.
- Not built: the widget does not show the phone's presence or the tag; no `washer`, `alarm`, `camera`, `light`,
  `fridge` kinds yet; MQTT push for LG instead of polling.

## Traps met

- `pkill -f PATTERN` from a shell whose command line contains PATTERN kills that shell (exit 144): find the pid
  another way (`ss -ltnp` for a port, `pgrep` with a `[c]haracter` class).
- In a test, `self.assertTrue(x, "..." + proc.stderr.read())` reads stderr every time, blocking until the child
  ends: build such messages only on failure.
- `select()` needs a real file: tests feeding stdin use `os.pipe()` (or a pty for Ctrl+D), not a mock.
- urllib capitalises header names on the wire (`X-conditional-control`): compare case-insensitively in fakes.
