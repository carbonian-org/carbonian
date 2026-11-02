# carbonian-netwatch

A local network-egress monitor, to answer with proof the promise of docs/vision.md principle 10
("nothing is collected without you"): **what does the OS itself try to reach when no browser is running.**

It only observes and writes a local log. It sends nothing, opens no connection of its own, and changes no
network configuration, firewall or resolver. A development tool: no package ships it, it is in no package
list and not in `carbonian-desktop`; the PC decides what ships.

```
sh devtools/netwatch/install.sh     # installs under /usr/local; does not enable at boot, does not start
carbonian-netwatch start
carbonian-netwatch mark "baseline start"
carbonian-netwatch tail
carbonian-netwatch report --since "mark:baseline start"
```

How to run the real experiment (a session without the browser): [BASELINE.md](BASELINE.md).
Manuals: `carbonian-netwatch(1)`, `carbonian-netwatchd(8)`, `netwatch.conf(5)`.

## What it logs

JSON lines in `/var/log/carbonian-netwatch/YYYY-MM-DD.jsonl` (mode 640, `root:adm`; the first user is in
`adm`), one event each. Every event has `ts` (epoch) and `time` (local, with offset).

| `ev` | What | Main fields |
|---|---|---|
| `dns_query` | a DNS question seen leaving (UDP/TCP 53, mDNS, LLMNR) | `qname`, `qtype`, `resolver`, `transport` (udp53, tcp53, mdns, llmnr), `layer`, `client`, `proc` |
| `dns_answer` | the answer, matched to its query | `qname`, `qtype`, `rcode`, `answers[]` (`type`, `data`, `ttl`), `latency_ms`, `proc` |
| `conn` | a new outgoing connection: TCP SYN, first UDP packet to a new endpoint (QUIC too), first ICMP/other per destination | `proto`, `dst`, `dport`, `scope`, `name`, `name_src`, `flow`, `proc` |
| `tls` | the server name of a ClientHello, TCP or QUIC v1 | `flow`, `sni`, `alpn`, `ech`, `quic` |
| `http` | plain HTTP: the request line and Host | `flow`, `method`, `host`, `url` |
| `mark` | a marker from `carbonian-netwatch mark` | `text`, `user` |
| `start`, `stop`, `stats`, `error` | the monitor itself (stats every 5 min: packets, unresolved, drops) | |

`proc` is `{pid, name, cmd, uid, user, exe, ppid}` or `null` with `"attrib":"unresolved"` (and the `uid` when
the socket was found but its owner had gone). `cmd` is the full command line with passwords, tokens, keys
and `user:pass@` masked. `scope` is `loopback`, `lan`, `multicast` or `wan`. `flow` ties a `tls` or `http`
event to its `conn`. `name` on a `conn` is the name an earlier DNS answer gave that address (`name_src`
`dns`, kept for the answer's TTL plus 10 minutes, a guess when addresses are shared); the server name of a
`tls` event is exact, and `carbonian-netwatch report` prefers it.

The log holds **names and processes only**: never a packet payload, a cookie, a header other than `Host`, a
body. The only data read from a packet beyond addresses and ports are the DNS message, the TLS ClientHello's
server name and ALPN, the first line and `Host:` of a plain HTTP request, and a QUIC Initial's ClientHello.
A plain-HTTP request line can carry a query string; that is why the log is mode 640 and `export` writes mode 600.

## Design

```
 AF_PACKET (read only, every interface + lo; Ethernet, or raw IP on tun/WireGuard/Tailscale/PPP)
        |
 parse.rs: parse_packet | parse_raw_ip -> parse_dns / parse_client_hello / parse_http_request / parse_quic_initial
        |
 carbonian-netwatchd (Rust, netwatchd/): tables (pending DNS queries, flows, UDP endpoints, address-to-name)
        |  new TCP SYN / UDP endpoint / DNS query -> find the process at once:
        |  /proc/net/{tcp,udp}{,6} (source port -> socket inode, uid) -> /proc/*/fd (inode -> pid) -> /proc/PID
        v
 JSON lines  <-- carbonian-netwatch (report, tail, export) reads them;  mark goes through the control socket
```

### Why this method (checked on the Dell, kernel 6.12.113-carbonian)

- **eBPF: not available.** There is no `/sys/kernel/btf/vmlinux`, so bpftrace and CO-RE tools do not run, and
  the kernel config is not exposed. Not chosen.
- **conntrack / nftables log: not installed**, and both change the machine (kernel tables, a firewall
  table). The task rules forbid more than a table of its own; a raw capture needs nothing of the kind.
- **Polling `ss` / `/proc`: rejected as the source** because a short connection is missed between polls.
- **Chosen: the packet itself is the event.** The AF_PACKET socket sees the SYN (or the first UDP packet)
  while `connect()` / `sendto()` is still running in the process, so the socket still exists when the
  daemon looks it up. Nothing is lost between polls: a 50 ms `nc` connection is found and named. The
  process lookup is done at capture time, from the source port, and later `tls` / `http` events reuse
  it through the flow.
- The daemon is one native binary (Rust, below); it decrypts a QUIC v1 Initial itself (its keys derive from
  the packet, RFC 9001) to read the server name. The command `carbonian-netwatch` is Python 3, standard
  library only.
- tcpdump is not needed either, so nothing was installed for the capture.

### Loopback and the resolver stub

The daemon captures on `lo` too. With systemd-resolved's stub (127.0.0.53) the application's query shows as
`layer: app->stub` with the application's process, and the resolver's own query out on the network as
`layer: to-network` with the resolver's process. This machine uses NetworkManager writing `/etc/resolv.conf`
to the router directly (no resolved), so every query is `to-network` and carries the real asker. A query that
the application makes to resolved over D-Bus/varlink never touches the stub address (blind spot below).
Loopback connections are logged (`scope: loopback`) but the report hides them unless `--local`.

### Safety of the tool itself

- Unit: root, with `CapabilityBoundingSet` of `CAP_NET_RAW CAP_SYS_PTRACE CAP_DAC_READ_SEARCH CAP_CHOWN CAP_FOWNER`
  (other users' `/proc/PID/fd` needs the ptrace capability), `NoNewPrivileges`, `ProtectSystem=strict`,
  `RestrictAddressFamilies=AF_PACKET AF_UNIX` (it cannot even create an IP socket), `ProtectHome`, a syscall
  filter. Verified live: its open sockets are the capture socket, the control socket and the journal.
- It adds no nftables table, no rule, no interface, and does not touch the resolver. Stopping it leaves
  only the log (and `/run/carbonian-netwatch/` is removed by systemd).
- A malformed packet is dropped by the parser (they return `None`); an exception in the handler is counted,
  the daemon goes on and writes at most one `error` event a minute (the exception's class, never data).

## Blind spots

Printed at the end of every `report`; the list is `BLIND_SPOTS` in `netwatchlib.py`.

- HTTPS: only the server name, never the path or the query. Plain HTTP shows the request line.
- DNS over HTTPS and over TLS (853) hide the names asked: a connection to 443/853 with no name is flagged
  `encrypted, name unknown` / `DNS over TLS`, never guessed. Encrypted ClientHello: flagged `ECH: name hidden`.
- QUIC: the name only for v1; otherwise `QUIC, name unknown`. Only the CRYPTO frame at offset 0 of the first
  packet is read, so a ClientHello that Chromium splits into several frames or packets often gives no name.
- A name from DNS is a guess for shared addresses (marked `~`).
- A socket that lives for microseconds (connect and close at once) or a process that exits at once may be
  `unresolved` (seen in the self-test: the event is kept, with no process). Datagrams sent and closed at once
  likewise. No event source in this kernel would do better without BPF.
- Connections open before the start are one `preexisting` line each.
- Interfaces without a link header (tun: WireGuard, `tailscale0`; PPP) are read from the IP header. With
  Tailscale's DNS (100.100.100.100) the application's query is seen on `tailscale0` with its process, and
  tailscaled's own query out as `forwarded`. The Python reference daemon does not read them.
- Other network namespaces, VM and container stacks, or traffic that bypasses the host stack are not seen.
- Capture buffer overflow drops packets (counted in `stats`).
- IPv6 extension headers are skipped only in the usual cases; fragmented packets after the first are ignored.

## The daemon in Rust (`netwatchd/`)

The first Rust program of Carbonian, by docs/adr/0005 (a daemon that stays running and parses outside input)
and 0006 (the current stable toolchain). The Python daemon, `carbonian-netwatchd` in this directory, is kept
as the **reference**: it is not installed, and the differential test holds the Rust parsers to it.

| | Python (reference) | Rust |
|---|---|---|
| live self-test on the Dell (29/10, Tailscale DNS on) | 13 of 16 | 16 of 16 |
| live self-test on the Pi 2 (30/10, armv7 binary) | | 16 of 16 |
| resident memory during the self-test | 24.0 MB | 4.3 MB (Pi 2: 3.6 MB) |
| binary | script + python3 + python3-cryptography | 1.8 MB x86-64, 1.4 MB armv7, glibc 2.34 |

Toolchain: Rust 1.99.1, edition 2024 (the repository's `rust-toolchain.toml`; rustup installs it), crates at their current
releases pinned by the workspace's `Cargo.lock` (the repository's root): libc, regex, and RustCrypto's aes, aes-gcm, hmac, sha2 (the QUIC Initial).
Lints: clippy pedantic, no warning on x86-64 or armv7; every `unsafe` is in `src/sys.rs`.

```
cd devtools/netwatch/netwatchd
cargo build --release --locked                                   # x86-64
cargo build --release --locked --target armv7-unknown-linux-gnueabihf   # the Pi 2 (Cortex-A7)
cargo test                                                       # unit + differential tests
cargo test --target armv7-unknown-linux-gnueabihf                # the same, run under qemu-arm
```

- **The Pi 2** (port pi2): target `armv7-unknown-linux-gnueabihf` with `-C target-cpu=cortex-a7` (NEON,
  VFPv4), linked by Debian's `gcc-arm-linux-gnueabihf`; `.cargo/config.toml` sets the linker and the qemu
  runner (`qemu-user`, `libc6-dev-armhf-cross`). Nothing crosses the libc boundary with a `time_t` but
  `localtime_r`, whose 32-bit symbol matches the libc crate's 32-bit `time_t`; timeouts go through poll and
  std. The tests caught one 32-bit difference already (`tm_gmtoff` is i32 there). On the Pi 2 itself
  (30/10, the cross-built binary installed by `install.sh`): live self-test 16 of 16, RSS 3.6 MB flat, 3-4%
  of one core during the test, nothing in its journal. arm64 and riscv64 pass `cargo check`.
- **Differential test**: `tests/gen_vectors.py` makes about 22,000 inputs (the canned packets of
  `../tests/test_parsers.py`, every truncation, byte mutations, random bytes, QUIC Initials encrypted with
  python3-cryptography, addresses, command lines, durations, configurations) and asks `netwatchlib.py`;
  `cargo test` checks the Rust answer to each (skipped when python3 is missing). All agree, on x86-64 and
  under qemu-arm.
- **Offline builds** (the factory): `cargo vendor` puts the crates beside the source; the PC decides how
  the factory gets the toolchain (inbox/pc.md, 30/10).
- A panic in the packet path (none known: every read is checked, a fuzz test feeds 20,000 random frames) is
  caught, counted in `errors`, and written at most once a minute as `{"ev":"error","kind":"panic","at":FILE:LINE}`.
- Differences from the reference: raw-IP interfaces are read; `tailscaled` counts as a resolver; the
  `start` event says `"version":2,"impl":"rust"` and `status` answers `"impl":"rust"`. Every other event
  has the same fields in the same order (checked on the live log of both).

## Tests

```
python3 devtools/netwatch/tests/test_parsers.py     # the Python parsers: canned packets, malformed, fuzz
python3 devtools/netwatch/tests/selftest.py [--apt] # live, on this machine: needs install.sh and sudo
(cd devtools/netwatch/netwatchd && cargo test)      # the Rust daemon: unit tests and the differential test
```

`selftest.py` starts the service, runs `dig`, `curl` (http and https), `getent`, a 50 ms `nc` connection, a
connect-and-close, UDP 443 packets, malformed packets to port 53 and to a local listener, and checks each
in the log with its process; `--apt` also runs `sudo apt-get update` and prints what apt reached.
It uses `dnsutils` (dig), `curl` and `netcat-openbsd` (nc), not part of the monitor: a missing one skips its checks
(the Pi 2 has no dig: dnsutils comes from bind9). The service is stopped at the end, also after a failure,
unless it was running before.

## Files

`netwatchd/` (the daemon, Rust), `carbonian-netwatch` (command), `netwatchlib.py` (the command's config and
log reading; the reference parsers), `carbonian-netwatchd` (the Python reference daemon, not installed), `carbonian-netwatch.service`, `netwatch.conf`, `man/`, `tests/`, `install.sh`
(`--remove` to undo; the log is kept), `BASELINE.md`.

Not done: a `docs/configuration.md` row and `tweaks` schema (it is a dev tool, the PC decides); packaging;
reading the TLS version of connections; reassembling a QUIC ClientHello split into several CRYPTO frames.
