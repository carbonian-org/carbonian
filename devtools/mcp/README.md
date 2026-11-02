# carbonian-mcp

Carbonian as an MCP server (Model Context Protocol): a model can see and drive the desktop with it.

- **Tools.** The shell's control verbs (`ctl_state`, `ctl_night`, `ctl_vr_home`...) are made at start from
  `carbonian-ctl describe` (the table in shell's `src/ctl-verbs.h`, checked against `ctl.c` by
  `tests/ctl-verbs.sh`), so they follow the installed shell. Beside them are chosen system utilities:
  `system_status`, `audio` (wpctl), `network` and `network_set` (nmcli), `brightness`, `palette`, `notify`,
  `apps` and `open_app`, `open_file`, `view_3d`, `vr_status`, `screenshot` (grim), `manual`, `suspend`; and
  the house's devices of carbonian-home (LG ThinQ air conditioners, Samsung TVs, the scenes of home.conf):
  `house_status`, `house_aircon`, `house_tv`, `house_scene`.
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
