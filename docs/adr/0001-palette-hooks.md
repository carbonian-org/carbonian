# 0001: Programs that cannot follow the palette are followed by hooks

- Status: accepted
- Date: 2026-10-25

## Context
`carbonian-palette` made the files of the programs it knows (console, shell, foot, tmux, btop, vim,
GTK) and refreshed what runs. Others (VS Code, Firefox) cannot read the palette files. Putting a
case for each in the shell or in `carbonian-palette` breaks principle 8 (no code for a particular
application) and grows the generator without end.

## Decision
`carbonian-palette` runs every executable in `/etc/carbonian/palette.d` and
`~/.config/carbonian/palette.d` after a palette is applied (the user's file of the same name wins),
in name order, as each user with a session, in a transient `systemd-run` unit (not in the palette
service's cgroup: a oneshot unit kills what is left in it when it ends), 30 s at most each. The
palette's name is the argument and `CARBONIAN_PALETTE`. Chromium is the exception that needs no
hook: its managed policy is written by `carbonian-palette` itself as a real file, because the
browser watches the directory and not what a link points to.

## Consequences
A new program follows the palette by adding one script. A hook runs with the user's rights and a
failure is ignored, so a broken hook is invisible: it is logged to nothing. The shipped hooks are
`40-firefox` (links `userChrome.css`; Firefox reads it at its next start). Revisit if hooks need
ordering across packages or a way to report failure.
