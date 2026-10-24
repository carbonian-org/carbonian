# carbonian-map: an offline map in the terminal

`carbonian-map` draws a map with Braille characters (2x4 dots per cell) in any terminal. It uses
only the terminal's own 16 ANSI colours (SGR 30-37, 90-97, default), never 24-bit or 256 colours, so
the map follows whatever `carbonian-palette` sets. It is one Python 3 file with no dependencies
(it runs on the Pi 2), it never touches the network, and it can be **drawn on by other programs**:
pins, routes, circles, GeoJSON, labels, moving and zooming the view, through a unix socket.

Source: `map/` in the carbonian repository (`map/carbonian-map`, `map/data/`, `map/etc/carbonian/map.conf`,
tests in `map/test_carbonian_map.py`).

## Running

```
carbonian-map                  the interactive map (also: carbonian-map tui)
carbonian-map pin home -23.55 -46.63 Home      draw on the running map (see "Control socket")
carbonian-map --once --size 120x40 --pin -23.55,-46.63,Home     one frame on stdout, no terminal needed
```

`--once` options: `--size COLSxROWS` (default: the terminal, else 120x40), `--center LAT,LON`,
`--zoom Z`, `--pin LAT,LON,LABEL`, `--route LAT,LON:LAT,LON:...`, `--circle LAT,LON,KM,LABEL`,
`--geojson PATH` (each may be repeated), `--ansi` (colours; plain text by default). It is how the
tests and the screenshots are made.

### Keys and mouse

| Key | Does |
|---|---|
| arrows, `h` `j` `k` `l` | pan |
| `+` `=` / `-` `_` | zoom in / out (half a step) |
| `0` | back to the start view (`start` in map.conf) |
| `f` | fit all overlays |
| `c` | clear all overlays |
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

## What is drawn

Layers (file + kind + zoom range + colour), from `map/data/`:

| Layer | Zoom | Shows |
|---|---|---|
| `countries-110m` | 0 to 3.5 | country outlines (Natural Earth 1:110m) |
| `countries-50m` | 3.5 to 12 | country outlines (Natural Earth 1:50m) |
| `places` | 0 to 7.5 | cities, biggest first, with collision-free names |
| `saopaulo` | 8 and up | OpenStreetMap: motorways and trunks (bright), primary roads, rail and subway (dim), rivers (blue); suburb names from zoom 11.5. Below 9.5 only motorways and rivers. |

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
| `snapshot` | `ok`, then the current frame as plain text lines (no ANSI) |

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
| `layer NAME FILE KIND ZOOM-FROM ZOOM-TO COLOUR [labels=ZOOM]` | add (or replace) a layer. KIND: `countries` (GeoJSON polygons), `places` (GeoJSON points with `name`, `pop_max`), `osm` (Overpass JSON). COLOUR: a name, `grey`, `default` or 0 to 15. `labels=` is the zoom from which an `osm` layer writes suburb names |

A bad line is ignored, never fatal. A layer whose file is not found is skipped.

## Data and licences

- **Natural Earth** (admin 0 countries 1:110m and 1:50m, populated places 1:110m): public domain.
  https://www.naturalearthdata.com
- **OpenStreetMap** (`saopaulo.json`, the city of São Paulo: lat -23.68..-23.42, lon -46.80..-46.50): data under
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

## Known limits

- No routing, no geocoding (no search of places by name), no tile server, no vector tiles; the map does not
  fetch anything.
- Outlines only: no filled areas, no buildings, no small streets in the sample data.
- The data covers the world's countries and cities coarsely, and São Paulo's main roads, rail and rivers.
  Everything else needs a layer file added by hand.
- Web Mercator: poles beyond 85 degrees are clamped; shapes crossing the antimeridian are not split.
- Braille dots in a terminal are square only if the font is; the cell's 1:2 shape is assumed.
- `●` is "ambiguous width" in some CJK locales and may take two columns there.
- One map per user session (one socket).

## Future work (not implemented)

- A launcher slot (a key or tile that opens the map in a tmux pane) and a Rice package that installs
  `carbonian-map` with its data and `map.conf`.
- Following the GPS or a route live; a `carbonian-tweaks` schema for map.conf.
