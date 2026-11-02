# R2: one Python library, no copies

Backlog item R2 (control repo, `plans/engineering-backlog.md`): make the palette code a real Python
package, `python3-carbonian`, used by the generator, carbonian-palette, the quick settings, the
widgets and the hooks; add `panelstate` to it now and the configuration parser (R3) later.

**Done when** (from the backlog): no file is copied by a build into another package's tree, and
`palette/gen.py` writes no tracked file.

The migration follows section C of the backlog: three releases, so an installed machine is never
without what it imports, and every step is an ordinary `carbonian-sync` upgrade
(`apt-get upgrade --with-new-pkgs`).

1. The library arrives (nothing changes for users).
2. Its users switch to it.
3. The copies go.

## Step 1: the library arrives (branch `r2-python-library`)

What the step does:

- **New package `python3-carbonian`** (`branding/python3-carbonian`, a DEBIAN/ tree built with
  dpkg-deb like the other branding packages; Architecture: all; Depends: python3 (>= 3.11), for
  tomllib). It installs `/usr/lib/python3/dist-packages/carbonian/`:
  - `palette.py`: the palette code. It is the canonical source now (moved with git from
    `branding/palette/carbonianpalette.py`, content unchanged).
  - `panelstate.py`: moved from the theme's `usr/lib/carbonian/panelstate.py`, content unchanged.
  - `contrast.py`: the WCAG helpers (rgb, lin, lum, ratio, hex_ratio), which were private to
    `branding/palette/contrast.py`. That tool and `vscode/gen-vscode-theme.py` now import them
    from the library. Their output is byte-identical to main's.
  - `__init__.py`: a docstring only.
  - postinst/prerm run `py3compile -p` and `py3clean -p`, as dh_python3's packages do, so a root
    run (carbonian-palette apply, from step 2 on) leaves no `__pycache__` that dpkg does not know.
- **No build writes into the repository.**
  - `palette/gen.py` writes only where it is told: `--theme-root DIR` completes a staging copy of
    carbonian-theme, and `--shell-header FILE` writes the compositor's built-in palette. The header
    is tracked in the shell repository, so it is written only on request. Before, gen.py wrote it
    into `~/src/shell` by itself whenever that clone existed.
  - Without an option, gen.py writes nothing and says so. An old caller, such as the arm64
    publisher, keeps working.
  - `branding/stage.sh <package> <dir>` makes the staging copy: the tree, minus `src/` and
    `__pycache__`, plus gen.py's files for carbonian-theme.
  - `build.sh` builds every package from such a copy. `build-x86.sh` no longer runs gen.py: it
    publishes the arch-all packages from the pool and compiles C only.
  - The 19 generated files that were tracked are no longer tracked. They are removed from git,
    and `.gitignore` lists them in case an old tree still has them. The files are:
    - the palettes;
    - `carbonianpalette.py`;
    - `vtrgb` and `colors.sh`;
    - the five terminal schemes;
    - `gitconfig`, `foot/foot.ini` and the GTK `colors.css`.
  - The theme's `usr/lib/carbonian/carbonianpalette.py` and `panelstate.py` are still shipped,
    but now as copies the build makes from the library's source.
- **The theme package is unchanged.** carbonian-theme built on the branch (stage.sh plus dpkg-deb)
  was compared with the one built from main (the old gen.py writing into the tree):
  - the same 210 entries, and all 154 files have identical sha256 (DEBIAN/ included);
  - one intended difference: `usr/share/carbonian/theme/vtrgb` is now 0644 (it was 0755 by
    accident; it is a data file read by setvtrgb and carbonian-splash).
- **Tests**: `python3 -m unittest discover -s tests/python3-carbonian -v`. They need no display
  and no compositor. They cover:
  - palette loading: the shipped palettes, defaults, mixed tones, bad files;
  - the colour helpers and the renderers;
  - WCAG ratios, including that every palette's text reads at 4.5:1 or more;
  - panelstate against a fake control socket;
  - that gen.py and stage.sh leave `git status` unchanged.
- **Not in step 1**:
  - No package version is bumped except the new package's first version (13.0+carbonian1).
  - Nothing depends on python3-carbonian yet. `--with-new-pkgs` installs only new dependencies,
    so machines do not install it in this step. It only enters the archives.

Pending for step 1 (outside this branch):

- `branding/build-arm64.sh` is not in git yet: the factory clone has it untracked. When it lands,
  do two things:
  - add `python3-carbonian` to its arch-all list (next to carbonian-release, as in build-x86.sh);
  - drop its `python3 $D/palette/gen.py` line (harmless now, since it does nothing).

  **This must be done before step 2**, or carbonian-theme becomes uninstallable on arm64.

## Step 2: the users switch (one theme release)

Changes, all in `branding/carbonian-theme`:

- `DEBIAN/control`: `Depends: ..., python3-carbonian (>= 13.0+carbonian1)`; bump the version.
- `usr/bin/carbonian-palette`: `from carbonian import palette as op` instead of
  `sys.path.insert(0, '/usr/lib/carbonian')` plus `import carbonianpalette as op`. Check whether
  it needs `/usr/lib/carbonian` on the path for anything else; today it does not.
- The widgets that use panelstate (`widget-about`, `widget-calendar`, `widget-clock`,
  `widget-nowplaying`, `widget-todo`): `from carbonian import panelstate`. (02/11: about, calendar,
  nowplaying and todo, and the quick settings, are Rust now: carbonian-widget, its own panelstate.) Drop their
  `sys.path.insert(0, dirname(realpath(__file__)))` if nothing else in /usr/lib/carbonian is
  imported (check each widget).
- The quick settings and the palette hooks (`etc/carbonian/palette.d/*`): grep them again for
  colour or contrast code of their own that should become `carbonian.palette` or
  `carbonian.contrast`. Today none imports carbonianpalette.
- The shell repository has no Python importer of these modules (checked 25/10).
- Leave the copies in place: they are what a half-upgraded system, or a user's own script, still
  imports.

Order and safety:

- python3-carbonian must already be in all three archives (carbonian-x86, carbonian-pi2,
  carbonian-arm64; see the step 1 pending item).
- The theme's Depends makes `upgrade --with-new-pkgs` install python3-carbonian in the same run.
  dpkg configures it before the theme, so the theme's postinst (`carbonian-palette apply`) can
  already import it.
- Test it first:
  1. On the Dell, `apt install ./carbonian-theme_*.deb ./python3-carbonian_*.deb` from a local
     build.
  2. Run `carbonian-palette set` with two palettes, then open the widgets panel. This checks that
     panelstate pauses and resumes.
  3. Run `carbonian-hwcheck --quick`.
  4. Do the same on the Pi, which has the oldest Python of the ports. trixie has 3.13 everywhere,
     but check `python3 --version`.
- Run the unit tests in the sync before publishing (H2's gate, when it exists; until then, by hand).

## Step 3: the copies go (one more theme release)

- gen.py stops writing `usr/lib/carbonian/carbonianpalette.py` and `panelstate.py` into the theme.
  Section 1 of `theme()` keeps only the palettes. Also remove them from `.gitignore` and from
  `tests/python3-carbonian/test_gen.py`'s list.
- **Breaks/Replaces: none needed.** No file moves between packages: the library has its own path
  under dist-packages, and the theme's files disappear from the theme. dpkg removes them on the
  upgrade. A Breaks/Replaces is needed only if python3-carbonian ever ships a path that the theme
  (or a package split from it by R1) shipped.
- **A shim for one cycle** (recommended). User hooks in `~/.config/carbonian/palette.d` may import
  `carbonianpalette` from `/usr/lib/carbonian`. Ship a 3-line
  `usr/lib/carbonian/carbonianpalette.py` in the theme that does `from carbonian.palette import *`
  and prints a deprecation warning on stderr, and remove it a release later. Do the same for
  `panelstate.py` if any user script is known to use it.
- Docs:
  - architecture.md §4.2: the library is the only generator;
  - the control repo's CLAUDE.md "Known traps" palette entry: the trap is gone. The PC session
    owns that file.
- With R1 (the theme split), `carbonian-palette` (the generator and hooks package) depends on
  python3-carbonian instead of the theme. With R3, the Python configuration parser goes in as
  `carbonian.config`, with its tests next to these.

## Checks used in step 1

```sh
python3 -m unittest discover -s tests/python3-carbonian -v           # 34 tests, OK
shellcheck -s sh branding/stage.sh branding/python3-carbonian/DEBIAN/{postinst,prerm}   # clean
root=$(mktemp -d); sh branding/stage.sh carbonian-theme $root; dpkg-deb --root-owner-group --build $root theme.deb
# compare dpkg-deb -c and the sha256 of dpkg-deb -R with the same build from main (before: gen.py in place)
```
