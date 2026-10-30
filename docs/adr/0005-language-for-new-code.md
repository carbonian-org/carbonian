# 0005: The language of new code is chosen by what the code is

- Status: proposed
- Date: 2026-10-29

## Context
New programs keep raising the same question: Python or Rust. Today the tree holds about 12,000
lines of Python (tools, generators, carbonian-home, hwcheck, netwatch, the notebook), about 19,000
of C (the shell and small helpers) and no Rust. The two languages trade different things:

- Rust checks types at compile time: a wrong field, an unhandled `None` (`Option`), an ignored error
  (`Result`), a case missing from a `match`, a broken signature after a refactor, and memory and
  thread misuse (ownership) are refused before the program runs. It gives native, small, fast
  binaries, which the Pi 2 needs for anything resident. The cost: slower to write, slow to compile,
  a build per port (pi2, x86, arm64, riscv64), and crates that must be packaged or vendored.
- Python runs at once, needs little ceremony and has the ecosystem for data, HTTP and automation.
  It ships as `Architecture: all`, one package for every port. The cost: type errors surface only
  when the line runs, so tests carry the correctness, and each resident process costs the Pi tens
  of milliseconds to start and 10 to 20 MB.
- Much of the code is written by Claude sessions. A compiler is a strict reviewer that answers
  before the user tests; in Python, type hints with a checker recover part of that.

## Decision
New code is written in:

- **Python, with type hints**, when it is a command-line tool, a generator, glue between programs,
  a client of a web API, exploratory, or short-lived. Every function signature is annotated, and
  the code passes `mypy --strict` (Debian's `python3-mypy`) in its tests.
- **Rust**, when it is a daemon that stays running, a parser of outside input (network, files from
  others), code with many states or cases that will grow, or anything resident on the Pi 2. Its
  crates must be packageable for every port (Debian's `librust-*` first, vendored otherwise).
- **C**, only inside the shell and its wlroots patches (0004), or for a small helper that must link
  a C library directly.

When a program fits both lists, the deciding question is whether it stays running: if it does, Rust.

## Consequences
The question is answered by this record, not argued per program. The factory must build Rust for
every port before the first Rust package lands (rustc, cargo, dh-cargo, the crates in the mirror;
the armhf build time to be measured). Existing Python is not rewritten; it gains type hints when it
is next changed. Revisit if Rust cannot be built in the factory for a port, or if mypy proves too
weak to catch the errors seen in practice.
