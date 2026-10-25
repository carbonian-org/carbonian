# 0002: An app keeps a key through a window rule, not through code

- Status: accepted
- Date: 2026-10-25

## Context
The shell hands Ctrl+B (the tmux prefix) and Alt+key to tmux even when a guest has the keyboard. VS
Code uses Ctrl+B for its side bar. A special case for VS Code in the shell would break principle 8.

## Decision
`rules.conf` has an action `keys`: `rule APP keys` makes the app keep Ctrl+B while it has the
keyboard (Alt+key stays tmux's). The shell reads the rule; it knows no app. The system file ships
`rule code keys` and `rule vscodium keys`. `keys` is a standing property checked at each key, not
a one-time action, and it does not stop another rule from matching the window.

## Consequences
Other apps with a clashing key are one line in the user's file. The prefix itself is the only key
covered; a general key map per app is not built. Revisit if a second key needs the same treatment.
