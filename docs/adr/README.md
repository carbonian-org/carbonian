# Architecture decision records

One file per decision, `NNNN-title.md`. Status is one of `proposed`, `accepted`, `rejected`,
`superseded by NNNN`. An accepted record is not edited, except its status. A change of mind is a new
record that supersedes the old one. Older, informal decisions are in [../decisions.md](../decisions.md).

## Template

```
# NNNN: title

- Status: proposed
- Date: YYYY-MM-DD

## Context
What forces the decision: the problem, the constraints, what was tried.

## Decision
What we do, in the present tense.

## Consequences
What gets easier, what gets harder, what must now be true; what would make us revisit it.
```

## Index

| # | Title | Status |
|---|---|---|
| [0001](0001-palette-hooks.md) | Programs that cannot follow the palette are followed by hooks | accepted |
| [0002](0002-no-app-code-keys-rule.md) | An app keeps a key through a window rule, not through code | accepted |
| [0003](0003-test-net-before-refactor.md) | The test net comes before splitting the shell | accepted |
| [0004](0004-no-rust-rewrite.md) | No rewrite of the compositor in Rust; Rust for new isolated parts | proposed |
| [0005](0005-language-for-new-code.md) | The language of new code is chosen by what the code is | accepted |
| [0006](0006-rust-current-toolchain.md) | Rust is built with the current stable toolchain and current crates, for every port | accepted |
