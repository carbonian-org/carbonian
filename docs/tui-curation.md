# Terminal programs to curate

First list (24/10/2026), for the user's own curation. "trixie" means in the Debian 13 archive plus ours as the Dell sees
it today (`apt-cache policy`); "no" means it is not packaged there, so it would have to be built by the factory from
source (Rust and Go programs are heavy to build for armhf: the Pi 2 is the floor and stays supported). Already in
`carbonian-rice`: neovim, tmux, btop, htop, skim (sk; fzf while the launcher runs it), ripgrep, fd, eza, bat, ncdu, qalc, calcurse, taskwarrior and vit, fastfetch,
cmatrix, tty-clock, cbonsai, pipes.sh. Criteria: Wayland only (a terminal program is fine), no telemetry, works in foot
(sixel, true colour, the Nerd Font), light enough for the Pi where it can be.

## Every day

| Area | In trixie | Not packaged |
|---|---|---|
| Files | ranger, lf, nnn, mc | yazi (image previews) |
| Git | lazygit, tig, git-delta | gitui, difftastic |
| Disk, system | gdu, duf, glances, tokei, hyperfine | bottom |
| Network | nethogs, iftop, gping, mtr-tiny, trippy, xh, httpie | bandwhich |
| Notes, tasks, calendar | khal + vdirsyncer + todoman, sc-im, visidata | nb, jrnl |
| Mail, feeds, chat | aerc, neomutt, newsboat, weechat, irssi | himalaya |
| Music, audio | cmus, mpd + ncmpcpp, cava, mpv (video: `--vo=sixel`) | ncspot, termusic |
| Images, documents | chafa, timg, glow (markdown) | viu, mdcat |
| Data | jq, hexyl, visidata | fx, jless, csvlens, tabiew |
| Shell quality of life | zoxide, atuin, tealdeer, just, entr, navi no, gum | watchexec |
| Passwords | pass | gopass |
| Editors, multiplexers | micro, kakoune, fish | helix, zellij |
| Dictionaries, translation | sdcv, translate-shell | |
| Browsers | w3m, lynx | browsh |

(atuin: its history sync is optional; keep it off.)

## More advanced, like the map

- **Graphics in foot (sixel):** chafa and timg show images; `mpv --vo=sixel` plays video; gnuplot has a sixel terminal for
  plots; the map has its own sixel backend. A Carbonian image viewer (`carbonian-view`) and a plot helper could share
  carbonian-map's sixel encoder.
- **Maps and geography:** a GPX or GeoJSON track viewer on carbonian-map (the socket already draws routes and pins);
  a weather radar or earthquake feed drawn on it (needs the network, so opt-in); geocoding stays outside the map.
- **Dashboards:** a sixel version of the hardware monitor (graphs of CPU, GPU, network over time), cava as a widget,
  taskwarrior and calendar on one screen.
- **Terminal tools that pair with the CRT styles and shaders:** cava, cmatrix, a sixel clock, asciinema for recording.
- **Our own, small and offline:** a unit and currency converter on qalc, a journal, a man-page reader with search,
  a colour-palette inspector for the palettes (the contrast tables, live).

## Next

Choose areas, then for each: one program, how it looks with the palettes and styles, how it behaves in a small pane
(the Pi's), and where it goes (rice, or a metapackage of its own such as carbonian-dev-tools).

## Spotify: spotatui (user side only, not in the archive)

spotatui (a Spotify client in Rust, MIT, a fork of the abandoned spotify-tui; github.com/LargeModGames/spotatui) is on the Dell
as a binary the user downloaded (`/usr/local/bin/spotatui`). It is NOT packaged, not in `carbonian-rice` and not in the archive, on
purpose: the MIT licence covers the code, but using it depends on Spotify's own terms (its API, a developer key of the user's, and a
Premium account for the native streaming), which are not ours to redistribute or to answer for; if Spotify objected, nothing of the
distribution should depend on it. The hot spot's player is the same story (see STATE.md, "Hot spot").

- **Privacy:** on a first run it offers an anonymous "global song counter" with the default on (Y). Keep
  `behavior: enable_global_song_count: false` in `~/.config/spotatui/config.yml` (the Dell has it); it is the only telemetry-like feature
  we found, and the principle is no telemetry.
- **Palette:** no repackaging or patch is needed. Its shipped theme (preset `Default (Cyan)`) is fixed RGB, and the colours under `theme:` only
  count when `preset: Custom` (spotatui writes the preset on every save and a named preset wins); the home banner has its own animated RGB
  gradient, `behavior.banner_gradient`. Applied on the Dell (24/10; old files `config.yml.bak-*`): `preset: Custom`, `banner_gradient: false`,
  and a `theme:` of colour names, which are the terminal's ANSI slots: active, banner, selected, playbar progress and highlighted lyrics `Magenta`
  (the accent in every palette), hovered `LightMagenta`, inactive `DarkGray`, errors `Red`/`LightRed`, hint `Yellow`, progress text `White`, the
  rest `Reset`. Seen in the hot spot on the Amber palette: banner, selection and titles take the accent. spotatui also ships a preset
  `Terminal (ANSI)` built only from the terminal's colours (not tried).
- Not verified: the other screens (playbar, settings, lyrics) on each palette; cover art colours (`behavior.cover_art_theme`, off).

### spotatui: a build of our own (parked, to come back to)

Read on 24/10 from a clone of github.com/LargeModGames/spotatui at 93b6fc1 (0.46.0, MIT, LICENSE = Alexander Keliris 2021). Not built.
- Palette: hard-coded RGB is almost all in `src/core/theme.rs` (the presets); outside it only the banner gradient (`tui/ui/home.rs`) and the cover
  art colours (`cover_art.rs`, `cover_theme.rs`, off by default). The `Terminal (ANSI)` preset uses Cyan as its accent, not Magenta. A small patch could
  add a `Carbonian` preset (accent Magenta, the rest ANSI) as the default and `banner_gradient` off by default.
- Network and telemetry: the default Cargo features are `telemetry`, `self-update` (asks GitHub), `discord-rpc` and an announcement feed. A build with
  `--no-default-features` plus `tui`, `streaming`, `mpris`, `scripting`, `audio-viz-cpal` leaves them out: the build that fits "no telemetry".
- Cost: `rust-version = 1.90` and trixie has 1.85, so it needs a rustup toolchain; the crates come from crates.io; an estimate of 20 to 40 minutes and
  several GB, not measured; armhf (the Pi 2) is not realistic. The factory's patch system works on Debian sources only, so this would be a
  script in `devtools/` that clones a tag, applies our patch and builds for the user's machine: user side, never in the archive.
