# 0004: No rewrite of the compositor in Rust; Rust for new isolated parts

- Status: proposed
- Date: 2026-10-25

## Context
Memory-safety bugs have appeared in the shell (the double unlock; the listener assertion in
teardown). wlroots is C; its Rust bindings are poorly maintained. The alternative stack, Smithay,
would drop wlroots and with it the patches (colour filter, CRT, curve, user shaders), and ask the
factory to vendor Rust crates for offline Debian builds, including armhf for the Pi 2. The C code is
about 17,500 lines.

## Decision (proposed)
The shell stays in C. Safety comes from the test net with sanitizers (0003) and from the ownership
rules S1 to S3 in architecture.md. New components that are isolated, talk to the shell through a
socket and handle sensitive data may be written in Rust, when their dependencies can be packaged.

## Consequences
No rewrite cost; the C risk stays and is watched by tests. Rust in the archive needs the vendoring
question answered first. Revisit if the sanitizer net keeps finding the same class of bug, or if
wlroots Rust bindings become maintained.
