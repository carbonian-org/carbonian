# carbonian-map: an offline map in the terminal

`carbonian-map` draws a map in the terminal in one of two **output modes**:

- **`braille`** (the default): Braille characters (2x4 dots per cell) in any terminal. It uses only the
  terminal's own 16 ANSI colours (SGR 30-37, 90-97, default), never 24-bit or 256 colours, so the map
  follows whatever `carbonian-palette` sets.
- **`pixel`**: a raster image in the palette's real colours, sent as **sixel** (foot 1.21 does it): crisp
  chunky pixels, thin streets, a built-in 5x7 pixel font for the labels. Same data, same view, same
  commands; only the rasteriser and the output change.

It is one Python 3 file with no dependencies (it runs on the Pi 2), it never touches the network, and it
can be **drawn on by other programs**: pins, routes, circles, GeoJSON, labels, moving and zooming the
view, through a unix socket.

Installed by the package `carbonian-map` (branding/carbonian-map: only its control file; branding/stage.sh takes the program, its data and
its manual pages from `map/`).

Source: `map/` in the carbonian repository (`map/carbonian-map`, `map/data/`, `map/etc/carbonian/map.conf`,
tests in `map/test_carbonian_map.py`).

## Running

```
carbonian-map                  the interactive map (also: carbonian-map tui)
carbonian-map pin home -23.55 -46.63 Home      draw on the running map (see "Control socket")
carbonian-map --once --size 120x40 --pin -23.55,-46.63,Home     one frame on stdout, no terminal needed
carbonian-map --mode pixel     the sixel mode (also `mode pixel` in map.conf, or the `m` key)
carbonian-map --once --mode pixel --png /tmp/map.png --size 1280x720 --zoom 15    the pixel raster as a PNG
```

`--once` options: `--size COLSxROWS` (default: the terminal, else 120x40), `--center LAT,LON`,
`--zoom Z`, `--pin LAT,LON,LABEL`, `--route LAT,LON:LAT,LON:...`, `--circle LAT,LON,KM,LABEL`,
`--geojson PATH` (each may be repeated), `--ansi` (colours; plain text by default). It is how the
tests and the screenshots are made. Options of both the TUI and `--once`: `--mode braille|pixel`,
`--pixel-scale 1..4`, `--palette NAME|FILE` (also `CARBONIAN_PALETTE_FILE`), `--passthrough`.
`--once --mode pixel` writes the sixel image (DCS ... ST, nothing else) to stdout; with `--png FILE` it writes
a PNG of the same raster instead, and `--size` is then **WIDTHxHEIGHT in pixels** (the image is that big:
`--size 1280x720` gives a 1280x720 PNG, drawn at a logical 640x360 with the default scale 2).

### Keys and mouse

| Key | Does |
|---|---|
| arrows, `h` `j` `k` `l` | pan |
| `+` `=` / `-` `_` | zoom in / out (half a step) |
| `0` | back to the start view (`start` in map.conf) |
| `f` | fit all overlays |
| `c` | clear all overlays |
| `m` | toggle `braille` / `pixel` (pixel needs a sixel terminal, see below) |
| `s` | pixel scale 1, 2, 3, 4 and round |
| `r` | repaint: read the palette again and measure the terminal's cells again |
| `?` | help (and the attribution); any key closes it |
| `q` | quit |
| mouse wheel | zoom around the pointer |
| left drag | pan |

The status line shows the centre, the zoom, the number of overlays and `? help`; the attribution sits at
its right edge when the terminal is wide enough. The terminal is always restored on exit (alternate screen,
cursor, mouse modes), also on an exception, SIGTERM or SIGHUP.

### Zoom

Web Mercator, continuous. At zoom 0 the world is 256 dots wide and every step doubles it: about 3 is a
continent, 7 a region, 11 a city (São Paulo fits a 120-column terminal), 15 a neighbourhood. Maximum 19.
A "dot" is a Braille dot, or a **logical pixel** in the pixel mode, so the same zoom means the same ground
per dot in both modes (the pixel mode simply has many more of them: 640x360 at 1280x720 screen pixels and
scale 2, against 2x4 per cell). At zoom 15 one logical pixel is 3 m.

## Output modes

The core (layers, Mercator view, overlays, label rules, input, control socket, all commands) does not know
which mode draws. A mode is an **output backend**: a small interface of five parts, so a third one (a GL
backend inside carbonian-shell, say) is another class and nothing else changes:

| Part | Braille | Pixel |
|---|---|---|
| `dims(map)`: the surface in logical units | 2 x 4 dots per cell | the map area in screen pixels / `pixel-scale` |
| `surface(map)`: what the layers draw on | `BrailleSurface` (a priority canvas of cells) | `PixelSurface` (an indexed-colour `bytearray`, one palette index per pixel) |
| surface calls the layers make | `liner(role, colour, zoom)` returns `line(x0, y0, x1, y1)`; `fill(polygons, ...)` | the same two |
| `finish(...)`: labels, status line, help | cells of text | rectangles of the 5x7 font, with a 1 px halo |
| `emit(frame, ui)`: the bytes for the terminal | only the rows that changed, in ANSI colours | a sixel image, then the status line as text |

A layer asks the surface for a **role** (`major`, `primary`, `secondary`, `tertiary`, `minor`, `rail`, `river`,
`stream`, `park`, `border`, and for overlays `overlay`, `route`), and each backend decides what the role looks
like. The core also hands the backend the labels, already in the order that wins the space (pin labels, free
text, place names, suburb names).

### The pixel mode

- **Raster.** The image is drawn at a *logical* resolution and scaled by an integer `pixel-scale` (1 to 4,
  default 2: 1280x720 screen pixels are a 640x360 raster; 2 keeps streets clearly drawn and the pixels
  chunky). Lines are Bresenham, clipped to the surface first. Widths in logical pixels: minor, tertiary
  streets 1; secondary 1 (2 from zoom 13.5); primary, trunk and motorway 2; rivers 2 from zoom 13; streams 1;
  rail 1, dashed; route overlays 2; every width grows by one from zoom 16 for the roads. Parks (closed
  `leisure=park` ways) are filled (even-odd scanlines) in a dim green with a brighter outline. Order:
  parks, streams and rivers, rail, streets from minor to major, then overlays, then labels.
- **Pins** are a 9x9 round mark (white ring, the overlay's colour inside), **circles** and **GeoJSON** are 1
  px outlines, **routes** 2 px.
- **Text** is a built-in 5x7 bitmap font (ASCII, and the letters of Portuguese: á à â ã é è ê í ó ò ô õ ú ü ç and
  the capitals; capitals get their accent in two rows above, g j p q y a tail below). A label is drawn
  with a 1 px halo in the land colour, so it stays legible over streets; the collision rule is the Braille one
  (pin labels win over free text, over place names, over suburb names), by rectangles instead of cells. A pin
  label goes to the right of the pin, else left, above or below.
- **Size.** The map area is all rows but the status line, in pixels: from `TIOCGWINSZ` (`ws_xpixel`,
  `ws_ypixel`), else the terminal's answer to `CSI 16 t`, else 8x16 per cell. The image is never taller than
  that, so it leaves the status row alone; the terminal's sixel scrolling is switched off (`CSI ? 80 h`).
- **Colours.** From the palette file, with the same lookup as the rest of Carbonian: an explicit file (`--palette`,
  `CARBONIAN_PALETTE_FILE`, `palette` in map.conf), else the name in `~/.config/carbonian/palette` or
  `/etc/carbonian/palette`, looked up in `~/.config/carbonian/palettes/`, `/etc/carbonian/palettes/`,
  `/usr/share/carbonian/palettes/` as `NAME.toml` (default name `oliva`; a missing file gives the built-in
  Forest colours and a note on stderr). Roles: land `tones.idle_bg`; minor, tertiary and secondary streets
  are `ansi.white` mixed into the land at 26, 44 and 68%; primary `ansi.white`; motorway and trunk
  `ansi.bright_white`; rivers `ansi.blue`, streams the same at 65%; rail `ansi.bright_black`, dashed; parks
  `ansi.green` at 20% (fill) and 42% (outline); suburb names `tones.idle_fg`; overlays and place names use the
  colour number (0 to 15) as an ANSI palette entry. `tomllib` reads the file (Python 3.11+); older Pythons
  use a small built-in reader that is enough for palette files.
- **Palette changes.** The palette is read when the pixel mode is first used and again on **SIGUSR1**, on the
  `r` key and on `carbonian-map reload`. `carbonian-palette set` does not send these by itself; a hook that
  runs `pkill -USR1 -f carbonian-map` (or `carbonian-map reload`) does.
- **Sixel encoder.** `DCS 0;1;0 q`, raster attributes, only the colours in use (at most 64; extra ones take
  the nearest used colour), then per band of 6 rows and per colour runs with `!n` repeat, `$` between
  colours, `-` between bands, `ST` at the end. The integer scaling is done in the encoder (a column's repeat
  count is multiplied, a band is built from the logical rows it covers), never by building a bigger raster.
  Each frame is wrapped in synchronized output (`CSI ? 2026 h/l`), and an image that did not change is not
  sent again (only the status line is).
- **Cache.** The base layers (land, parks, water, rail, streets) are rasterised once per (view, zoom, size,
  palette); pins, routes, circles and labels are drawn on a copy, so adding an overlay does not redraw the
  streets. A pan, a zoom, a resize, a palette change or a layer switch draws them again.

### Sixel requirements

| Where | Works? |
|---|---|
| **foot** (1.21 here) | Yes: it answers DA1 with sixel (attribute 4) and reports its cell size. |
| tmux **with sixel** (3.4+, built with `--enable-sixel`) | Yes. tmux 3.8 on the Dell answers `CSI ? 1;2;4 c` and `CSI 16 t`, so no setting is needed. |
| tmux without sixel | Only through the passthrough: `set -g allow-passthrough on` in tmux.conf and `passthrough yes` in map.conf (or `--passthrough`). The image goes out as `ESC P tmux; ESC ... ESC \` (every ESC doubled). tmux does not know what is on the screen: after leaving the pixel mode press `r`, and a pane switch can leave the image behind. With passthrough the map assumes sixel (tmux's own answer to DA1 says nothing about the outer terminal). |
| a terminal with no sixel | At start the map asks `CSI 16 t` and `CSI c` (device attributes) and waits 0.4 s; with no `4` in the answer it falls back to Braille and says `braille: no sixel ...` in the status line; `m` and `mode pixel` then answer that there is no sixel. |

`CARBONIAN_MAP_SIXEL=yes|no` overrides the question (a terminal that has sixel but does not say so).
Carbonian lives inside tmux, so check `tmux -V` (3.4 or newer) and that DA1 inside tmux has the 4:
`printf '\e[c'; read -rsd c r; echo "${r#*[}"` shows `?1;2;4` when it does.

## What is drawn

Layers (file + kind + zoom range + colour), from `map/data/`:

| Layer | Zoom | Shows |
|---|---|---|
| `countries-110m` | 0 to 3.5 | country outlines (Natural Earth 1:110m) |
| `countries-50m` | 3.5 to 12 | country outlines (Natural Earth 1:50m) |
| `places` | 0 to 7.5 | cities, biggest first, with collision-free names |
| `saopaulo` | 8 and up | OpenStreetMap: motorways and trunks (bright), primary roads, rail and subway (dim), rivers (blue); suburb names from zoom 11.5. Below 9.5 only motorways and rivers. |
| `cursino` | 12 and up | OpenStreetMap, much denser, lat -23.665..-23.585, lon -46.655..-46.580 (Cursino, Saúde, Ipiranga): motorway and trunk, primary, secondary, tertiary, residential, living street, pedestrian (all the way down), rail and subway, rivers and canals, streams (thin blue), parks (closed `leisure=park` ways, filled in the pixel mode, outlined in Braille); suburb and neighbourhood names from 12. |

Classes appear from a zoom that depends on the mode. Braille: secondary 12, tertiary 13, streams 13, park
outlines 13.5, residential and other minor streets 14 (they are noise in dots before that). Pixel: secondary
11, tertiary 12, streams 12, parks 12, minor streets 12.5.

**Layers overlap.** `saopaulo` covers the whole city at lower detail, `cursino` repeats its roads and adds
the rest. A layer can declare `cover=S,W,N,E`, the box where it is complete; where a layer with a `cover` is
active, the layers before it are not drawn inside that box (neither their lines, nor their names), so no
road is drawn twice. At the border a segment is skipped only when both its ends are inside.

Overlays are drawn above the layers: pins `●` (bright red) with their label (bright white), routes (bright
magenta), circles (bright yellow), GeoJSON (bright cyan). A higher-priority layer wins the colour of a
Braille cell. Labels never overlap: pin labels win over free text, which wins over place names.

Only the part of the data inside the window is drawn each frame, and points closer than a dot are skipped,
so a frame stays cheap (see "Performance").

## Control socket

The map listens on `$XDG_RUNTIME_DIR/carbonian-map.sock` (mode 600; `/tmp/carbonian-map-UID.sock` without
`XDG_RUNTIME_DIR`). The protocol is the shell's: connect, write **one command line**, read the reply until
EOF. The reply starts with `ok` or `error: reason`. Several clients can talk at once; the map never
blocks on a slow one.

| Command | Does |
|---|---|
| `pin ID LAT LON [color=N] [LABEL...]` | a pin with an optional label |
| `route ID [color=N] LAT,LON LAT,LON ...` | a polyline (2 to 20000 points) |
| `circle ID LAT LON RADIUS_KM [color=N] [LABEL...]` | a circle (0.001 to 20000 km) |
| `geojson ID [color=N] PATH` | Point, LineString, Polygon, Multi*, GeometryCollection, Feature, FeatureCollection; `properties.name` of a Point becomes its label. Polygons are outlines. |
| `label ID LAT LON [color=N] TEXT...` | text without a pin |
| `rm ID` | remove an overlay |
| `clear` | remove all overlays |
| `goto LAT LON [ZOOM]` | move the view |
| `zoom Z` | set the zoom (0 to 19) |
| `fit` | fit all overlays in the window |
| `list` | `ok N`, then one line per overlay: `ID kind details` |
| `get` | `ok LAT LON ZOOM COLS ROWS` |
| `snapshot` | `ok`, then the current frame as plain text lines (no ANSI). In the pixel mode it is the text of the labels (pins as `●`, names) laid out on the cell grid, with the status line, not the picture |
| `mode [braille\|pixel]` | `ok MODE`; with an argument it switches (`pixel` is refused with `error: no sixel ...` when the terminal has none) |
| `scale 1..4` | the pixel scale |
| `reload` | read the palette again |

`ID` is `[A-Za-z0-9_.-]{1,32}`; adding an existing ID replaces it. `color=N` is 0 to 15 (the terminal's ANSI
colours) or a name (`red`, `bright-cyan`, ...). At most 500 overlays and 20000 points per overlay. A
`geojson` PATH must be a readable regular file of at most 5 MB. Latitudes are -90..90, longitudes -180..180.
Control characters are stripped from labels, so a label can never send escape sequences to the terminal.
A bad command gets `error: ...` and changes nothing.

The `carbonian-map CMD ARGS...` form is the client: it sends the command, prints the reply and exits 0 on
`ok`, 1 on `error:` or when no map is running (with a message saying so). A relative `geojson` path is made
absolute first.

Shell:

```sh
carbonian-map goto -23.55 -46.63 12
carbonian-map pin home -23.5505 -46.6333 Home
carbonian-map route to-work color=bright-green -23.5505,-46.6333 -23.5614,-46.6559
carbonian-map circle walk -23.5505 -46.6333 1.5 "20 min walk"
carbonian-map fit; carbonian-map rm home
# without the client:
printf 'list\n' | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/carbonian-map.sock
```

Python:

```python
import os, socket
s = socket.socket(socket.AF_UNIX); s.connect(os.environ['XDG_RUNTIME_DIR'] + '/carbonian-map.sock')
s.sendall(b'pin home -23.5505 -46.6333 Home\n'); s.shutdown(socket.SHUT_WR)
print(s.makefile().read())          # ok pin home
```

### A route from a router (OSRM)

OSRM answers with a GeoJSON LineString when asked for `geometries=geojson`. Save it as a file and hand it to
`geojson`:

```sh
curl -s 'http://localhost:5000/route/v1/driving/-46.6333,-23.5505;-46.6559,-23.5614?overview=full&geometries=geojson' \
  | jq '.routes[0].geometry' > /tmp/route.geojson
carbonian-map geojson trip color=bright-green /tmp/route.geojson && carbonian-map fit
```

(OSRM takes `lon,lat`, like GeoJSON; the map's own commands take `lat lon`.) Any program that writes GeoJSON
works the same way. The map does not route and does not call a router itself.

## Configuration

`/etc/carbonian/map.conf`, then `~/.config/carbonian/map.conf` (it wins), following
[configuration.md](configuration.md): one `key value` per line, defaults commented in the shipped file
(`map/etc/carbonian/map.conf`). Read when the map starts. `CARBONIAN_MAP_CONF=FILE` reads only that file
(used by the tests).

| Key | Meaning |
|---|---|
| `start LAT LON [ZOOM]` | where it opens: `23.55S 46.63W 11` or `-23.55 -46.63 11` |
| `data DIR` | where layer files are looked up (repeatable; first match wins). After it: `~/.local/share/carbonian/map`, `/usr/share/carbonian/map`, `data/` next to the program |
| `layer NAME on\|off` | turn a layer on or off |
| `layer NAME FILE KIND ZOOM-FROM ZOOM-TO COLOUR [labels=ZOOM] [cover=S,W,N,E]` | add (or replace) a layer. KIND: `countries` (GeoJSON polygons), `places` (GeoJSON points with `name`, `pop_max`), `osm` (Overpass JSON). COLOUR: a name, `grey`, `default` or 0 to 15 (Braille only for `osm`). `labels=` is the zoom from which an `osm` layer writes suburb names; `cover=` is the box that hides the layers before it |
| `mode braille\|pixel` | the output mode at start (default `braille`) |
| `pixel-scale 1..4` | screen pixels per logical pixel in the pixel mode (default 2) |
| `palette auto\|NAME\|FILE` | the palette of the pixel mode (default `auto`: the system's) |
| `passthrough yes\|no` | wrap the sixel for tmux's passthrough (default `no`) |

A bad line is ignored, never fatal. A layer whose file is not found is skipped. Command-line options
(`--mode`, `--pixel-scale`, `--palette`, `--passthrough`) win over map.conf.

## Data and licences

- **Natural Earth** (admin 0 countries 1:110m and 1:50m, populated places 1:110m): public domain.
  https://www.naturalearthdata.com
- **OpenStreetMap** (`saopaulo.json`, the city of São Paulo: lat -23.68..-23.42, lon -46.80..-46.50, and
  `cursino.json`, lat -23.665..-23.585, lon -46.655..-46.580, 5 MB, 8456 elements): data under
  the **ODbL**, **© OpenStreetMap contributors**. https://www.openstreetmap.org/copyright. The attribution is
  in the status line, in `?` help and here. The sample file was cut by the server and misses part of the
  data; it is the prototype's sample and the test data. Anything derived from it (a screenshot of the map
  included) carries the same attribution.

### Adding a city

A layer is just a file, so a city is a new Overpass JSON in `~/.local/share/carbonian/map/` and one line in
`map.conf`:

```
layer lisboa lisboa.json osm 8 20 white labels=11.5
```

Fetch it once, with the network on, with a query like this (the bounding box is south, west, north, east):

```
[out:json][timeout:120];
(
  way["highway"~"^(motorway|trunk|primary)$"](38.68,-9.26,38.80,-9.08);
  way["railway"~"^(rail|subway)$"](38.68,-9.26,38.80,-9.08);
  way["waterway"="river"](38.68,-9.26,38.80,-9.08);
  node["place"="suburb"](38.68,-9.26,38.80,-9.08);
);
out geom;
```

```sh
curl -s --data-urlencode data@query.overpassql https://overpass-api.de/api/interpreter -o lisboa.json
```

Be kind to the public Overpass servers: use small bounding boxes (a city, not a country), one request at a
time, or better your own Overpass instance. On `429` (too many requests) or `502`/`504` (busy) wait a minute
or more and try again; do not loop. `out geom;` is needed so each way carries its coordinates. The map
accepts a truncated answer (it keeps the whole elements) but a complete one is better. A file that
is large (tens of MB) costs memory and load time on the Pi 2; keep the box small.

## Performance

Each file is loaded on first use, projected once, and cut into chunks of 48 points with a bounding box;
a frame only visits the chunks that touch the window, clips each segment to it and skips sub-dot steps.
Measured on the Dell (i7-7700HQ), 200x50 cells, São Paulo, three frames in a row: 24 ms at zoom 11,
18 ms at 11.6, 28 ms at zoom 10; the first frame of a layer adds its load time (about 0.25 s for the
São Paulo file). The Pi 2 was not measured; expect it to be several times slower (a Cortex-A7 is roughly
a tenth of that i7 in single-thread Python), so tens of milliseconds to a few hundred.

Measured on the Dell (i7-7700HQ, Python 3.13), pixel mode, a 1280x720 area (logical 640x360, scale 2),
`saopaulo` and `cursino` loaded (loading `cursino.json` once costs about 0.2 s):

| Zoom | Base layers drawn (cold) | Sixel encode | Frame with the cache (overlays and labels only) |
|---|---|---|---|
| 12.5 | 70 ms | 46 ms (159 KB) | 16 ms |
| 13.5 | 44 ms | 44 ms (172 KB) | 7 ms |
| 15 | 13 ms | 25 ms (88 KB) | 1 ms |

A pan or zoom costs the cold column plus the encoding (about 120 ms in the worst of these), a new pin or
label only the cached one. On a Pi 2 expect about ten times that: use `pixel-scale 3` or `4` there (the
raster has 2.25 to 4 times fewer pixels).

## Known limits

- No routing, no geocoding (no search of places by name), no tile server, no vector tiles; the map does not
  fetch anything.
- Outlines only in Braille. The pixel mode fills parks only; no buildings; the small streets exist only where
  a layer has them (`cursino`).
- The data covers the world's countries and cities coarsely, and São Paulo's main roads, rail and rivers.
  Everything else needs a layer file added by hand.
- Web Mercator: poles beyond 85 degrees are clamped; shapes crossing the antimeridian are not split.
- Braille dots in a terminal are square only if the font is; the cell's 1:2 shape is assumed.
- `●` is "ambiguous width" in some CJK locales and may take two columns there.
- One map per user session (one socket).
- Sixel could not be tried in a real foot window by the session that wrote it (no windows may be opened
  there): the encoder is checked by a decoder in the tests, and the raster by PNGs (`--png`).
- In the pixel mode the mouse and the status line work by cells, the picture by pixels: the pixel under the
  pointer is exact only when the terminal reports its cell size.
- The labels of the pixel mode are drawn in a 5x7 font, with Latin-1 letters (an unknown accent falls back
  to its plain letter, anything else to `?`).

## Future work (not implemented)

- A GL backend in carbonian-shell (a new backend class: a vertex buffer for `surface`, a draw call for `emit`),
  vector text instead of the bitmap font there, and a hook so `carbonian-palette set` sends SIGUSR1.
- A launcher slot (a key or tile that opens the map in a tmux pane) and a Rice package that installs
  `carbonian-map` with its data and `map.conf`.
- Following the GPS or a route live; a `carbonian-tweaks` schema for map.conf.

## Full screen

`carbonian-foot -f -s 14 carbonian-map --mode pixel` opens it in a foot window of its own, full screen, in a space of
its own (no tmux bar); `q` closes it. `carbonian-foot` takes any program and its arguments (docs: `carbonian-foot -h`).
