# VS Code in Carbonian's colours, and as a terminal app

`carbonian/vscode/` makes VS Code look like the terminal it sits next to: one colour theme per palette,
generated from the palette file, and a settings preset that removes most of the chrome.

**Status: written and checked offline only.** It was never loaded in a real VS Code (see "Not verified").
The images in `docs/vscode/` are **mock-ups drawn by `vscode/preview.py` from the generated theme, not VS Code
screenshots**: they show the colour decisions, not VS Code's layout or fonts rendering.

## How it works

`vscode/gen-vscode-theme.py` reads `branding/palette/palettes/*.toml` (or `--palettes /usr/share/carbonian/palettes`,
or single files) and writes `themes/carbonian-NAME-color-theme.json`: workbench `colors` (about 400 keys:
editor, tabs, side bar, panel, status bar, lists, inputs, menus, notifications, peek view, diff/merge, git
decorations, debug, testing, notebook, terminal with the palette's own 16 ANSI colours), `tokenColors` and
`semanticTokenColors`. It uses `contrast.py`'s WCAG function to check and fix text pairs.

Mapping:

| Role | Palette |
|---|---|
| editor and terminal background | ansi black (what the terminal has) |
| text | ansi white; strong text (active tab, selected list row) bright_white |
| side bar, panel widgets, current line, status bar | tones.surface; hover tones.surface_2; borders tones.line |
| selection | tones.line (mixed toward the background if text on it would drop under 4.5:1) |
| cursor, active line number, functions, headings | bright_magenta |
| keywords, storage, accent (focus ring, badge, button, tab top bar) | magenta, the accent |
| strings | green; regexp and escapes bright_green |
| numbers, constants, `True/None`, attribute names | yellow |
| types, classes, namespaces, links | cyan |
| properties, JSON keys, decorators, macros | bright_blue |
| tags, errors | red (warnings yellow, info cyan) |
| parameters | bright_white, italic |
| comments, line numbers, quiet UI text | bright_black **lifted** to 4.5:1 (see below) |
| diff, git decorations | green added, yellow modified, red deleted, bright_green untracked, bright_red conflict |

Only palette colours are used, plus alpha on a palette colour for overlays, plus one derived value: the comment
colour (and the quiet status-bar text, and the find-match wash) is moved toward the text colour just far enough to
reach 4.5:1. The palettes' bright_black measures 2.4 to 3.8 on their background (docs/contrast.md), too weak for
code that is read all day. `vscode/contrast-report.md` has every ratio and each adjustment.

Palettes that are tonal (Amber, Grey) tell syntax roles apart by lightness only, since their hues are the same;
italics (parameters, comments, attribute names) and bold (headings) help there. In Solarized the accent and red
are under 4.5:1 on the background (3.4 and 3.2): left as the palette has them.

## What the preset removes (`settings.terminal.json`)

Every key is commented in the file. To get a piece back, set the key to its default:

| Gone | Key | Back |
|---|---|---|
| Activity bar | `workbench.activityBar.location: hidden` | `default` |
| Minimap | `editor.minimap.enabled false` | `true` |
| Breadcrumbs | `breadcrumbs.enabled false` | `true` |
| Menu bar | `window.menuBarVisibility hidden` | `classic`/`toggle` |
| Title bar, command center, layout controls, window buttons | `window.titleBarStyle custom` + `window.customTitleBarVisibility never`, `window.commandCenter false`, `workbench.layoutControl.enabled false`, `window.controlsStyle hidden` | remove the keys |
| Tabs (one tab only) | `workbench.editor.showTabs single` (`none` removes it too) | `multiple` |
| Gutter noise: glyph margin, folding, diff stripes, lightbulb, indent guides, code lens, inlay hints | `editor.glyphMargin`, `editor.folding`, `scm.diffDecorations`, `editor.lightbulb.enabled`, `editor.guides.*`, `editor.codeLens`, `editor.inlayHints.enabled` | true/defaults |
| Scrollbars | `editor.scrollbar.* hidden` | `auto` |
| File icons | `workbench.iconTheme null` | `vs-seti` |
| Cursor blink, smooth caret | `editor.cursorBlinking solid` etc. | `blink` |
| Terminal tabs, command decorations, sticky scroll, contrast fix | `terminal.integrated.*` | defaults |
| Telemetry, update checks, recommendations | `telemetry.telemetryLevel off`, `update.mode none`, `extensions.*` | defaults |

Kept: the status bar (the terminal's status line; quiet colours), line numbers, the side bar (open with
ctrl+b), all keybindings. Zen mode (ctrl+k z) goes further: no status bar, no tabs, no activity bar.

Title bar on Wayland: with `titleBarStyle native` VS Code asks the compositor for a frame, and carbonian-shell
docks guests without one, so the result would depend on the shell; `custom` with
`customTitleBarVisibility never` removes VS Code's own bar and controls whatever the compositor does. That is
the choice made, reasoned and not tried.

Fonts: the editor and the integrated terminal use `'JetBrains Mono', 'Symbols Nerd Font Mono', monospace` (foot.ini's
stack), ligatures off. VS Code's own interface (side bar, menus, tabs) keeps the system UI font: there is no
setting for it, only a CSS-injection extension, and that is deliberately not done. If the font study
(docs/fonts.md) settles on Cascadia Mono, change the two `fontFamily` keys.

## Using it

```
python3 vscode/gen-vscode-theme.py            # regenerate the themes (after a palette change)
vscode/apply.sh --palette current             # dry run: the diff against your settings.json
vscode/apply.sh --palette current --apply --with-extension
```

`apply.sh` never runs by itself. It backs up the settings file, merges (the preset's keys win, yours stay),
reads your file with comments tolerated and writes plain JSON back: the comments of your file survive only in the
backup. `--no-preset` only sets the colour theme. The theme extension has to be installed for the name to resolve;
`--with-extension` copies it to `~/.vscode/extensions/carbonian.carbonian-theme-VERSION` (restart VS Code).

## Palette change flow

A new palette is a new theme: run the generator again (or `apply.sh --palette current`, which picks the theme
for `/etc/carbonian/palette`; it must already exist in `themes/`) and VS Code live-reloads a changed
`workbench.colorTheme`. **Not implemented, proposed:** a hook in `carbonian-palette set NAME`, run as the user,
that calls `gen-vscode-theme.py --palettes /var/lib/carbonian/palette-source` into
`~/.vscode/extensions/carbonian.carbonian-theme-*/themes/` and sets `workbench.colorTheme` when a
`~/.config/carbonian/vscode.conf` says `follow-palette yes` (the setting belongs in that file under
docs/configuration.md's convention). It must stay opt-in: it writes in the user's VS Code.

## Not covered

- Extension UIs that bring their own colours or icons, and webviews (Markdown preview, Settings editor, Welcome
  page, Copilot/chat panels): they follow some theme keys only, and use VS Code's fonts.
- VS Code's own UI font (above), and the native dialogs and context menus when `window.dialogStyle` is native.
- Semantic colouring depends on the language extension; plain TextMate scopes cover the rest.
- Other editors of this family (VSCodium, Cursor) read the same theme but have their own settings paths
  (`apply.sh --settings`).

## Not verified

The theme and preset were never loaded in VS Code (1.143 is installed on the dev machine, not touched). Checked:
JSON validity of every theme, contrast ratios, the merge in a throw-away HOME, mock-ups. Not checked: that every
colour key is still current in 1.143 (unknown keys are ignored by VS Code), how the title bar settings behave
under carbonian-shell, how the docked window looks.

## Screenshot plan

When VS Code runs docked on the Dell: one screenshot per palette of a Python file open next to the integrated
terminal (`carbonian-ctl` screenshot or grim) at the same size as the mock-ups, replacing them in this
document: Amber, Grey, Ocean first; one with zen mode; one of the quick-open list and the find bar (the widgets
the mock-up does not draw); one of a diff.

![Amber mock-up](vscode/preview-amber.png)
![Grey mock-up](vscode/preview-grey.png)
![Ocean mock-up](vscode/preview-ocean.png)

## Packaging (26/10)

`branding/carbonian-vscode` (13.0+carbonian1): the themes, the extension manifest and the preset in `/usr/share/carbonian/vscode`, `carbonian-vscode`
(apply.sh) in `/usr/bin`, the palette hook as the conffile `/etc/carbonian/palette.d/50-vscode`, a man page. The package holds copies of `vscode/themes`
and the other files of this folder (refresh them when the generator runs again: `vscode/gen-vscode-theme.py`, then copy `themes/`). The hook follows only
profiles that already name a Carbonian theme, and installs the extension in them (VS Code's, VSCodium's, portable ~/.vscode-<name> profiles).
`branding/carbonian-dbeaver` is the same idea for DBeaver (devtools/dbeaver/README.md).
