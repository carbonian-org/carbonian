# Terminal programs to curate

First list (24/10/2026), for the user's own curation. "trixie" means in the Debian 13 archive plus ours as the Dell sees
it today (`apt-cache policy`); "no" means it is not packaged there, so it would have to be built by the factory from
source (Rust and Go programs are heavy to build for armhf: the Pi 2 is the floor and stays supported). Already in
`carbonian-rice`: neovim, tmux, btop, htop, fzf, ripgrep, fd, eza, bat, ncdu, qalc, calcurse, taskwarrior and vit, fastfetch,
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
