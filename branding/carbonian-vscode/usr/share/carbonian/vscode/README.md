# Carbonian for VS Code

Colour themes generated from the Carbonian palettes, and a "terminal app" settings preset, so VS Code docked
in a tmux pane looks like the terminal beside it. Full description: `docs/vscode.md`.

- `themes/carbonian-NAME-color-theme.json`: one theme per palette ("Carbonian Amber", "Carbonian Forest"...).
  Generated, do not edit: `python3 gen-vscode-theme.py` (all palettes) rewrites them; `--package` rewrites the
  theme list of `package.json`, `--report` rewrites `contrast-report.md`.
- `settings.terminal.json`: the preset (fonts, block cursor, no activity bar, minimap, breadcrumbs, menu bar,
  title bar; telemetry off). Every key is commented.
- `apply.sh`: merges the theme and the preset into your settings. Dry run by default, `--apply` writes (with a
  backup), `--palette current` follows `/etc/carbonian/palette`.
- `preview.py`: renders mock-ups (not screenshots) of the editor from a generated theme into `docs/vscode/`.
- `contrast-report.md`: WCAG ratios of the key pairs per palette and what was lifted.

The folder is also a VS Code extension (`package.json` + `themes/`, no code): copy it to
`~/.vscode/extensions/carbonian.carbonian-theme-0.1.0/` (`apply.sh --with-extension` does it) and restart.

Licence: not decided yet, see the repository (`LICENSE.md`).
