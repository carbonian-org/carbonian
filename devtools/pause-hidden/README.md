# carbonian-pause-hidden

```
carbonian-pause-hidden PANEL COMMAND [ARGS...]
```

Runs COMMAND in its pane (its own stdin, stdout and exit status) and stops it with SIGSTOP while the panel PANEL
(`widgets`, `hotspot`, `launcher`, ... as the compositor names them) is not on screen; SIGCONT when the panel comes back.
It is for programs that tick by themselves while nobody sees them: cbonsai in the widgets and the hot spot writes about
75 times a second, and the launcher's fzf wakes 50 times a second.

- The compositor's `watch` (carbonian-shell 0.24.64) sends a line only when a panel changes, so this sleeps until then.
  An older shell is asked `state` once a second; no answer counts as shown.
- The first three seconds run free, so that the panel has a picture the first time it opens.
- SIGTERM, SIGHUP and SIGINT are passed on (with a SIGCONT first if the command is stopped). If this process dies, even by
  SIGKILL, the command dies with it (PR_SET_PDEATHSIG): a stopped command left behind would stay stopped for good.

carbonian-theme's `/usr/lib/carbonian/pause-hidden` (the name widgets.conf and hotspot.conf use) points here.

## Why Rust

It replaced a Python script of 80 lines (carbonian-theme 113 to 122) that held 4.2 MB of PSS per instance on the Pi 2,
with three instances in a session (the bonsai, the hot spot, the launcher). Nobody customises it, unlike the widgets,
so it does not need to be a script. Its test is `test.py` here, against a fake compositor socket:
`python3 test.py ../../target/release/carbonian-pause-hidden` (add `legacy` for a shell without `watch`).
