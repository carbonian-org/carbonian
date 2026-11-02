# 0006: Rust is built with the current stable toolchain and current crates, for every port

- Status: accepted
- Date: 2026-10-30

## Context
The first Rust program (carbonian-netwatchd, by 0005) was started on Debian trixie's toolchain and crates,
which 0005 named first ("Debian's `librust-*` first"). On 29/10 they were far behind upstream:

| | trixie | current stable |
|---|---|---|
| rustc / cargo | 1.85.1 | 1.99.1 |
| aes / aes-gcm / hmac / sha2 | 0.8 / 0.10 / 0.12 / 0.10 | 0.9 / 0.11 / 0.13 / 0.11 |
| regex / libc | 1.11 / 0.2.169 | 1.13 / 0.2.191 |

The user asked that Rust work not repeat the errors of earlier phases (old versions that later had to be
backported by hand, as wlroots 0.20 was): the newest versions, language features and tooling, and the
Raspberry Pi 2 kept in mind from the start.

## Decision
- Carbonian's Rust programs pin the current stable toolchain in the repository's one `rust-toolchain.toml`
  (rustup), with edition 2024, and their crates at their current releases in a committed `Cargo.lock`;
  builds are `--locked`. The
  pin moves forward when a new stable is out and the program still passes its tests and lints.
- It is built and tested for every port of factory/ports.conf it is meant for. For the Pi 2 that is
  `armv7-unknown-linux-gnueabihf` with `-C target-cpu=cortex-a7`, linked by Debian's cross gcc, and its tests
  run under qemu-arm on the build machine; arm64 and riscv64 at least pass `cargo check`.
- No struct with a `time_t` or `timeval` crosses into libc where std or poll's milliseconds can do instead
  (Debian armhf moved to a 64-bit `time_t`; the libc crate's default there is 32-bit).
- clippy pedantic with no warning on x86-64 and on armv7 (a lint fix made on 64-bit can break 32-bit: it
  happened once, `tm_gmtoff`); every `unsafe` in one module, each with a SAFETY note.
- The programs are one Cargo workspace (`Cargo.toml` at the repository's root; 02/11, the user: the same
  versions of the same crates on every system): one `Cargo.lock` pins every crate for all of them and for
  every port, so a crate two programs use is the same version in both, on the Pi and on x86 alike. The
  release profiles are the workspace's (`release`; `release-unwind` for a program that catches its panics;
  `opt-level "s"` per package for the small resident tools); a member keeps no `[profile]`, lock or toolchain
  file of its own. Programs from upstream stay out, with their own lock.
- The lock pins the crates; nothing is vendored in the repository (02/11: a crate in
  several programs was copied once per program, and every update was a heap of files in the diff). The
  factory fetches what a lock pins, for the target being built only (`cargo fetch --locked --target`), into
  its one cargo cache, shared by every package, and builds offline and `--locked` from it; a program from
  upstream (`fetch`) is vendored into the factory's cache, never into git. This replaces 0005's "Debian's
  `librust-*` first".

## Consequences
The programs use what upstream supports now and their security fixes, and no Rust package waits for Debian.
The factory needs a rustup toolchain per pin and its cargo cache (fetched from the locks); the Debian rule of
building with Debian's own rustc and crates is not followed for now. Revisit when Carbonian packages go to
Debian or are built by a third party, or if keeping several pins becomes a burden.

How the factory does it (30/10, factory/README.md "Rust"): rustup on the factory host, outside the sbuild
chroots, with every pinned toolchain and one target per port (x86_64, armv7 with `-C target-cpu=cortex-a7`,
aarch64, riscv64gc), installed by factory/rebuild.sh and checked by factory/doctor.sh. Each port's binary is
cross-compiled there (`cargo build --release --locked --offline`), linked by the port's cross gcc against
Debian's cross libc, tested (under qemu-user for the foreign ports) and packaged with dpkg-deb by
branding/rust-deb.sh, as an architecture-dependent package per port, its Depends read from the binary
(`libc6 (>= 2.34)`, `libgcc-s1` for carbonian-sixel). The armhf binary links against Debian's armhf libc
and runs on the Pi's Raspbian, whose glibc is the same version. These packages have no Debian source
package in the archive: the source is the carbonian repository at the published commit.
