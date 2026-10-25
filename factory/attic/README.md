# factory/attic: scripts the factory no longer runs

Moved here on 25/10/2026 (H5). Each was checked first: no caller in the four carbonian-org
repositories, in the scheduled tasks, in `sync.sh`, in the control repository, or in a local
script of `/srv/build`; nothing in `logs/` shows a run since the first full rebuild (13-14/10).
They are kept for their history and because some still describe how the base was first built.
Nothing here is linked into `/srv/build` any more; `rebuild.sh --check` reports a link that
still points here as dangling.

| Script | What it did | Why it is unused |
|---|---|---|
| `run-queue.sh` | the first full armhf rebuild: `parallel -j10 queue-one.sh` over `/srv/build/queue.txt` | one-off (13/10, joblog ends 14/10); the sync builds one source at a time |
| `run-queue2.sh` | the second wave (`queue2.txt`, 8 at a time, through `retry.sh`) | one-off (14/10) |
| `retry.sh` | drop a package's lock and times.tsv lines, run `queue-one.sh` again | only `run-queue2.sh` called it; the sync clears locks itself (`stage_src`) |
| `phase.sh` | progress of the preparation (sources fetched, build-dep simulations, mirror) | the preparation is done; `deps/sim` is history |
| `progress-logger.sh` | logged the mirror download every 5 s | the mirror is filled per source by `mirror-add-bd.sh` now |
| `progress.py` | size-weighted progress of the full rebuild, for `monitor.sh` | reads `~/raspbian-lite/rb-main.srcs`, a one-off manifest |
| `monitor.sh` | live dashboard of the full rebuild (Portuguese, refresh 10 s) | the sync's status is `sync/status.txt` and deb.carbonian.org/status.txt |
| `status.sh` | the same as text, read by `live.sh` | as above |
| `live.sh` | `status.sh` every 5 s | as above |
| `publish-loop.sh` | `publish.sh` every 5 min while builds ran | the sync publishes after each build |
| `devchroot.sh` | a persistent armhf chroot (`/srv/build/chroots/dev`) for a quick meson loop on the shell | the shell is built on the Dell and in the sync; the 1.3 GB `chroots/dev` it made can go |
| `bootstrap.sh` (was at the repository root) | first version of the factory bootstrap | superseded by `factory/rebuild.sh`, which also checks a live factory |

Still in `factory/` although not called by the sync: `build-native.sh` (a native source through
`queue-one.sh`; the sync does this itself) is one of R5's build entry points and is left to R5.
`build-one-emu.sh` and `emu-only.txt` are live: `queue-one.sh` falls back to the emulated build
(last used 23/10). `mk-xgcc.sh`, `mk-baked.sh` and `raspbian-sequoia.config` are the armhf chroot
recipe (`mk-chroot.sh`).
