# The baseline test: what does the OS reach without a browser?

Goal: with no browser open, learn every name and address Carbonian itself tries to reach, and which
program does it. The result is a list the user can read and question. It is the proof behind
"nothing is collected without you" (docs/vision.md, principle 10).

The monitor only observes and writes `/var/log/carbonian-netwatch/`. It sends nothing.
How it works and what it cannot see: [README.md](README.md).

## 1. Install (once)

```
sh devtools/netwatch/install.sh
```

It installs under `/usr/local` and does **not** enable the service at boot and does not start it.
Whether it runs at every boot is the user's choice:

```
sudo systemctl enable carbonian-netwatch      # the monitor starts at boot, before the session
sudo systemctl disable carbonian-netwatch     # back to manual
```

For a baseline that includes the **login and the boot**, enable it first: the unit is ordered before
`network-pre.target`, so the first DNS query of the boot is seen. Without it, start it by hand before you
log in again (below); what ran earlier is not in the log.

## 2. Run the session

1. Close Chromium and Firefox (and anything else a browser: Electron apps, the Claude desktop app if any).
   In tmux: check with `ps -e | grep -E 'chrom|firefox'` that nothing is left.
2. Start the monitor and put a marker:
   ```
   carbonian-netwatch start
   carbonian-netwatch mark "baseline start"
   ```
3. Either **log out and in again** (`carbonian-logout`; the greeter, the autologin typer if on) or **reboot**.
   With a reboot the monitor must be enabled (step 1), and the marker is written after the boot instead:
   `carbonian-netwatch mark "baseline start (after reboot)"`.
4. Use the machine as usual, **without a browser**, for N minutes. An hour is a good first run; to see the
   timers (apt every 15 min with `carbonian-sync` on, weather, clock sync) take at least 40 minutes, and
   once overnight with the machine idle and unlocked.
   Keep the live view in a pane if you like: `carbonian-netwatch tail` (add `quiet` names to
   `~/.config/carbonian/netwatch.conf` to mute what you have already explained).
5. When done:
   ```
   carbonian-netwatch mark "baseline end"
   carbonian-netwatch report --since "mark:baseline start"
   carbonian-netwatch report --since "mark:baseline start" --by domain
   carbonian-netwatch export --since "mark:baseline start" -o ~/baseline.json
   carbonian-netwatch stop        # when you want it off
   ```
   `report` without `--until` goes to the end of the log; add `--until "mark:baseline end"` to cut it.
   Marks may also be used for events inside the run: `mark "opened spotatui"`, `mark "locked the screen"`.

## 3. Reading the report

Each block is a process (`name [user]`) with its command line, then what it asked and reached:

- `DNS name TYPE xN time [layer]`: names it looked up. `to-network` left the machine to the resolver.
- `CONN name (address) proto/port xN time`: new connections. A name without `~` was read in the TLS
  handshake or HTTP request (exact); with `~` it only comes from an earlier DNS answer (a guess for CDNs).
  `url:` is shown for plain HTTP only.
- `(process not resolved)`: the process had gone before the monitor could look. The time, address and
  name are still there; match them with the other blocks.
- The header says how long the monitor ran in the period and how many packets the capture dropped (should be 0).
  The end of the report lists the monitor's blind spots: read them once.

Flags (`<<`) are where to look first:

| Flag | Meaning | What to ask |
|---|---|---|
| `BARE IP` | a public address with no name ever seen | which program connects to a number? hard-coded server, or a name resolved before the monitor started? |
| `? not in expect` | a name outside the `expect` list of netwatch.conf | is it a service the user knows and chose? |
| `ECH: name hidden` | encrypted ClientHello | only browsers and some CDNs-aware clients do this; unexpected for system programs |
| `encrypted, name unknown` / `QUIC, name unknown` | 443 with no visible name | DoH or QUIC: which program? |
| `DNS over TLS: names hidden` | port 853 | a resolver the user did not set up? |

The default `expect` list is `debian.org carbonian.org pool.ntp.org`. Add what the user has accepted
(`expect github.com` and so on, one line each) and run the report again: only the new things stay flagged.

### What to expect on Carbonian

Do not assume; compare with the report. Things that are normal when they are on, and what they should look like:

| Source | Expected | Question if it differs |
|---|---|---|
| Time sync (systemd-timesyncd or chrony) | UDP 123 to a `*.pool.ntp.org` or the distribution's pool, now and then | a different server |
| apt timers (`apt-daily`, and `carbonian-sync` every 15 min when it is on) | `deb.debian.org`, `security.debian.org` (plain HTTP, URLs visible), `deb.carbonian.org` (HTTPS, basic auth) | any other repository (check `/etc/apt/sources.list.d`) |
| NetworkManager connectivity check | only if enabled (`/etc/NetworkManager/conf.d`): Debian's is `http://network-test.debian.org/nm` every 5 min, plain HTTP | none seen here when off; if it appears, it is NetworkManager (`nmcli networking connectivity`) |
| DHCP, mDNS, router discovery | `lan` or `multicast` scope: UDP 67/68, 5353, ICMPv6 | a program sending mDNS/LLMNR it should not |
| Spotatui, the hot spot | `api.spotify.com`, `accounts.spotify.com` and Spotify's CDN, only while it plays and only if the user logged in | anything at start-up without playing |
| carbonian-weather / widgets (when present) | the weather provider's host, on its refresh interval | a call per widget redraw, or any other host |
| notify, tray, gears, the shell, tmux, foot, zsh | **nothing** | any connection from these is a finding |
| carbonian-survey | nothing unless the user opted in and ran it | any |
| Claude Code, gh, git (the development sessions on the Dell) | `api.anthropic.com`, `github.com`, `api.github.com`, telemetry hosts of the tools | not the OS: note them and run the baseline without the dev tools if the question is the OS alone |

For a clean answer about the OS alone, run the baseline from a session where the development tools (Claude
Code, git hooks such as `control-pull`) are not running: their traffic is real, but it is not Carbonian's.

## 4. Example (not a baseline)

Shown only to illustrate the output. **Taken on the Dell on 25/10/2026, 3 minutes 5 seconds, with the user's own
Chromium already running in tmux window 2 and development sessions active.** It is not a real baseline: Chromium
and the Claude and git tools of the working session are in it, and nothing was logged out or rebooted.
The monitor was on for 3m 9s of that time.

```
gh [orian]            cmd: gh pr view main --json url
    DNS   api.github.com A / AAAA
    CONN  api.github.com (4.228.31.149) tcp/443        << ? not in expect
2.1.310 [orian]       cmd: .../claude/versions/2.1.310 --session-id ... --resume ...   (Claude Code)
    DNS   api.anthropic.com, http-intake.logs.us5.datadoghq.com
    CONN  api.anthropic.com (IPv6 and IPv4) tcp/443 x6   << ? not in expect
    CONN  http-intake.logs.us5.datadoghq.com tcp/443     << ? not in expect
git-remote-http [orian]   cmd: git-remote-https origin https://github.com/carbonian-org/shell.git
    DNS   github.com A / AAAA x6
    CONN  github.com (4.228.31.150) tcp/443 x6          << ? not in expect
```

What it showed: every connection in those three minutes came from the development tools (the Claude Code
session, `gh`, and a `git` run by the session's pull hook); **no connection from the OS itself** (nothing from
the shell, notify, tray, NetworkManager, systemd-timesyncd or apt: none of its timers fired in that window), no
bare IP, nothing on UDP 123, no connectivity check seen (NetworkManager's default interval is 5 minutes, so three minutes cannot prove it
is off; no check URI is set in `/etc/NetworkManager/conf.d` or `NetworkManager.conf` on this machine). Chromium made no new connection in the window (its sockets were already open;
the monitor lists those once as `preexisting` when it starts). Three minutes is too short to see anything periodic:
the first real baseline should run an hour at least.

In the monitor's first minutes the live view also showed other devices' mDNS questions on the Wi-Fi
(`_oculusal_sp._tcp.local` from 192.168.15.2): those are another host's multicast, not this machine's, and the
daemon ignores them since the first test run.
