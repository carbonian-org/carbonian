# carbonian-mcp

Carbonian as an MCP server (Model Context Protocol): a model can see and drive the desktop with it.

- **Tools.** Three sources, only what this machine has:
  - the shell's control verbs (`ctl_state`, `ctl_night`, `ctl_vr_home`...), made at start from
    `carbonian-ctl describe` (the table in shell's `src/ctl-verbs.h`, checked against `ctl.c` by
    `tests/ctl-verbs.sh`), so they follow the installed shell;
  - built in, where it takes more than a command line: `carbonian_packages` (the carbonian packages here and
    the tools of each), `system_status`, `audio` (wpctl), `network` and `network_set` (nmcli), `brightness`,
    `notify`, `apps` and `open_app`, `open_file`, `view_3d`, `screenshot` (grim), `manual`, `suspend`; one
    whose program is missing is not offered;
  - declared by the packages for their own command lines: `/usr/share/carbonian/mcp/<package>.json` (a
    person's own in `~/.local/share/carbonian/mcp/`), a tool per entry, offered only when its program is
    installed. Today: carbonian-shell (`gpu_driver`, `screenshot_save`, `screensaver`), carbonian-home
    (`house_status`, `house_devices`, `house_scene`, `house_aircon`, `house_tv`), carbonian-vr (`vr_status`,
    `vr_runtime`), carbonian-theme (`palette_list`, `palette_set`, `browse`), carbonian-launcher
    (`launcher_search`), carbonian-vscode (`vscode_theme_preview`, `vscode_theme_apply`), carbonian-keyboard
    (`keyboard_list`), carbonian-deck (`deck_list`).
- **A package's file.** `{"package": "...", "tools": [{"name", "title", "tier", "description", "program",
  "args", "input", "required", "timeout", "partial", "detach", "paths"}]}`: `args` is the line after the
  program, each element a literal or one placeholder, `{x}` (the value as one word, left out when not
  given), `{x*}` (split into words) or `{x:LITERAL}` (LITERAL when x is given); `input` holds the JSON
  Schema properties. A value outside an enum may not start with `-`; `paths` are made absolute and must
  exist; `partial` takes the output even on a non-zero exit; `detach` leaves a window's program running.
  The format is in `src/manifest.rs`.
- **Tiers.** Every tool is `read` (only tells), `change` (the same tool puts it back) or `confirm` (lock, screens
  off, display layout, network, suspend: a person says yes first). The tier is in the description and in the
  MCP annotations (`readOnlyHint`, `destructiveHint`).
- **Resources.** `carbonian://state`, `carbonian://windows`, `carbonian://caps`, `carbonian://verbs` and
  `man://NAME.SECTION` for every manual page of a carbonian package.

Programs run with their arguments as given, never through a shell, and are stopped after 10 s (30 s for the
network and the palette). Nothing leaves the machine through this server.

    claude mcp add --scope user carbonian -- carbonian-mcp     # Claude Code
    carbonian-mcp --list                                       # the tools and their tiers

It is the first layer of the voice core (docs/voice.md): the local model calls these same tools.
