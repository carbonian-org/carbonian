# The magic SysRq key

Alt + SysRq (the Print Screen key) + a letter talks to the kernel directly, below the compositor
and every program: it works when the screen is frozen, when carbonian-shell hangs, and on a text
console. Checked on the Dell (kernel 6.12.113-carbonian, 24/10/2026); nothing was changed.

## What is on

- `CONFIG_MAGIC_SYSRQ=y`, and the mask is `kernel.sysrq = 438` (`0x1b6`), Debian's default.
- 438 allows: the console log level (0-9), the keyboard (`r` unraw, `k` secure attention key), sync
  (`s`), remount read-only (`u`), reboot (`b`) and power off (`o`), nice on real-time tasks (`n`).
- It does not allow signals (`e` terminate all, `i` kill all: bit 64), the debug dumps (`m`, `t`,
  `w`, `l`, `p`: bit 8) or the OOM killer (`f`: bit 64). `kernel.sysrq = 1` allows everything.
- The kernel sees the keys before the compositor does. With the `us` layout xkb turns Alt+Print into
  `Sys_Req`, not `Print`, so it should not start a screenshot (the shell binds plain `Print`); not
  tried with the real keys, because `b` reboots.

## The sequences

| Keys | What it does |
|---|---|
| Reboot, even busy (REISUB) | `r` `e` `i` `s` `u` `b`, a few seconds apart. Today `e` and `i` do nothing (mask), so it is R-S-U-B. |
| Power off | `s` `u` `o` |
| What is stuck (a hang) | `w` blocked tasks, `t` every task, `l` backtraces of the CPUs, `m` memory: all go to the kernel log (`dmesg`, `journalctl -k`) |
| Safe to try | `h` prints the help in the log. `echo h > /proc/sysrq-trigger` (root) does it without the keyboard; any letter can be sent that way. |

## Not decided

Whether the default becomes `kernel.sysrq = 1` (a file in `/etc/sysctl.d/`): a distribution for
development and recovery would want `e`, `i` and the dumps. The cost is that anyone at the keyboard
can kill every program, which they can already do by pulling the plug.

## In the test cycles (ideas)

- A soak or stress run that hangs leaves nothing to read. With the dump bits on, `w` and `l` from
  `/proc/sysrq-trigger` (over ssh, from a watchdog) put the stuck tasks in the journal.
- `carbonian-hwcheck` can report the mask, and a survey of a new machine can say whether its keyboard
  has a SysRq key at all (many laptops need Fn).
- A watchdog next to `carbonian-stress`: when the heartbeat stops for N seconds, send `w`, `l` and
  `s`, then save `journalctl -k` into the report, then `b` only if told to.
- `echo c` crashes the kernel on purpose, to check that pstore and the crash dump of a machine work.
  Destructive: never on a machine that is in use.
