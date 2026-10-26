# DBeaver in the palette's colours

DBeaver's dark look is Eclipse's e4 dark theme, with fixed greys and blues, and no place for a stylesheet of one's own. A theme is only an
extension of a bundle, so this makes a bundle and puts it in DBeaver's bundle list:

- `gen-dbeaver-theme.py [PALETTE] [--out DIR]` copies the installed dark CSS files of DBeaver, mapping every colour to the palette by its
  lightness (panels and fields to the background, the lighter greys to the palette's tones and text colours, the blues to the accent), and writes the
  bundle (MANIFEST, plugin.xml, theme `carbonian_dark`, label "Carbonian NAME") to `~/.local/share/carbonian/dbeaver-theme`.
- `dbeaver-carbonian` is the launcher, installed as `~/.local/bin/dbeaver` (it runs before `/usr/bin/dbeaver` in the PATH; copy
  `gen-dbeaver-theme.py` next to it). At each start it remakes the bundle if the palette changed, makes a private `bundles.info` (DBeaver's own
  plus the bundle: `-Dorg.eclipse.equinox.simpleconfigurator.configUrl`, in JAVA_TOOL_OPTIONS), and sets the theme. `CARBONIAN_DBEAVER=off` starts
  the stock DBeaver. A palette change shows at the next start.

Tried first and dropped: `e4_default` (the light theme: white panels), and changing the installed CSS (an update undoes it).
Checked 26/10 on the G15 (DBeaver 26.2.3, palette Forest) in an isolated headless carbonian-shell, without a connection: panels, tabs, menus,
fields and the chat view all take the palette. Not checked: the data grid and SQL editor with a connection open (their colours are DBeaver's
own preferences and may still need setting), dialogs, the ER diagram. The icons keep DBeaver's colours.

Two traps found on the way: the theme id has to say "dark" (DBeaver picks its dark colours, the connection types' included, by it), and the
bundle needs a new version at every run (Eclipse caches the extensions of a bundle and does not read a changed plugin.xml of the same version;
the stale cache silently falls back to the stock dark theme, grey panels). The stylesheets that DBeaver and Eclipse register for e4_dark (data
grid, SQL editor, ER diagram, preferences) are copied into the bundle with the same colour mapping.
