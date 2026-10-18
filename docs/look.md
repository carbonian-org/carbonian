# The look: directions to refine

Ideas for how Carbonian looks that are agreed in spirit but not designed yet. Each one says where
it applies and what it is after; the details come when it is built.

## Floating surfaces: a HUD card, much lighter

**Where:** floating panes, popups, modals, cards (the drawer's slots, notifications, menus).

**The reference:** a game HUD's "item installed" card: a dark panel with a thin border in the
accent colour; a solid accent bar down the left edge; a corner cut at an angle instead of
rounded; a small uppercase label above the panel ("INSTALLED:"), a step outside it; a couple of
status dots (LEDs) in a corner; the accent tinting the panel faintly from one side.

**For Carbonian, much lighter:** the lilac accent instead of the reference's red, and far less of
it:

- the left bar: already there on floating panes (4 px, see `shell/src/panes.c`); the reference
  for the rest;
- one cut corner (top right or bottom right), small (a cell's width or less), where a rounded
  one would be;
- the label above: the pane's title, small and uppercase, in the accent, sitting on the border
  line rather than in a header bar;
- the tint: a faint wash of the accent from the bar inwards, a few percent at most, so text
  contrast does not change;
- status dots only where they mean something (a notification's urgency, a pane's activity), never
  as decoration.

**Done so far (carbonian-shell 0.16):** floating panes have the bar, the shadow and the border's
colour spilling out, the wash, the cut corner and the title on a tag; guest windows have the cut
corner and, when they float, the same halo. The window controls are one pill for panes and
windows (`shell/src/controls.c`).

**Still to refine:** how far each goes before it turns into a costume; whether tmux popups and
menus (drawn by tmux, not the compositor) can follow with border characters alone; how it reads
at small sizes and in the text console, which has none of it.
