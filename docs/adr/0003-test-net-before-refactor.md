# 0003: The test net comes before splitting the shell

- Status: accepted
- Date: 2026-10-25

## Context
`src/carbonian-shell.c` is about 7,900 lines holding one `struct shell`. A double unlock of a buffer
in `overview.c` crashed the session on 25/10/2026 and nothing but a person using the panels could
have found it. Splitting the file without a way to tell whether behaviour changed would trade one
risk for another.

## Decision
First build the test net (architecture.md, section 8, levels 1 and 2): a sanitizer build and a
smoke test that drives a second compositor through `carbonian-ctl`, with a proof that it fails on
the pre-fix code. Only then split the file, one module per commit, behaviour unchanged, the quick
level as the gate. Order: toasts, the screen's look, the control socket, the panels, gestures,
capture, rules and the small ones. The core stays whole.

## Consequences
The first days produce no feature. The net is useful even if the split is never finished. A test
that needs the real display or hardware stays out of the quick level (`carbonian-hwcheck` covers
it). Revisit the order if a module turns out to be less independent than its section suggests.
