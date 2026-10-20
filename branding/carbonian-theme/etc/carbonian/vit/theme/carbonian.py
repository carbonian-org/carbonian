# The Carbonian theme for VIT: only the terminal's first 16 colours, which are the palette's, so it
# follows the palette. In the 16-colour columns urwid turns "dark gray" into bold black (invisible
# on the palette's own background), so the 256-colour columns, the ones used under tmux, name the
# colours by index: h0 black (the palette's background), h5 the accent, h13 its bright one, h8
# the muted grey, h1 red; "default" is the terminal's own background and text.
# (name, fg, bg, mono, fg for 256 colours, bg for 256 colours)
theme = [
    ('list-header', '', '', '', '', ''),
    ('list-header-column', 'light magenta,bold', 'default', '', 'h13,bold', 'default'),
    ('list-header-column-separator', 'dark gray', 'default', '', 'h8', 'default'),
    ('striped-table-row', 'default', 'default', '', 'default', 'default'),
    ('reveal focus', 'black', 'dark magenta', 'standout', 'h0', 'h5'),
    ('message status', 'light magenta', 'default', 'standout', 'h13', 'default'),
    ('message error', 'black', 'dark red', 'standout', 'h0', 'h1'),
    ('status', 'dark gray', 'default', '', 'h8', 'default'),
    ('flash off', 'default', 'default', 'standout', 'default', 'default'),
    ('flash on', 'light magenta', 'default', 'standout', 'h13', 'default'),
    ('pop_up', 'default', 'black', '', 'default', 'h0'),
    ('button action', 'black', 'dark magenta', '', 'h0', 'h5'),
    ('button cancel', 'default', 'dark gray', '', 'default', 'h8'),
]
