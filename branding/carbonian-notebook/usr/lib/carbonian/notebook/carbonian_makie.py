#!/usr/bin/env python3
"""carbonian_makie: the palette for Julia's Makie (CairoMakie, GLMakie).

    carbonian_makie.py [NAME|FILE.toml] > carbonian-makie.jl     the Julia file; no NAME = the system palette
    carbonian_makie.py --install [NAME]                          ~/.config/carbonian/makie.jl

The Julia file defines `carbonian` (a NamedTuple of colours), theme_carbonian() and set_carbonian!() (which makes it Makie's current
theme, with the palette's cycle and colormap). Load it after `using CairoMakie` with  include(joinpath(homedir(), ".config/carbonian/makie.jl")). The colours are the
ones of the matplotlib style and of ggplot (carbonian_mplstyle.py): the figure is the terminal's background, text its foreground.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import carbonian_mplstyle as ms


def jl_vec(xs):
    return '[%s]' % ', '.join('colorant"#%s"' % x for x in xs)


def jl_source(pal):
    c = ms.colors(pal)
    grid = ms.mix(c['bg'], c['line'], 0.8)
    tick = ms.mix(c['fg'], c['bg'], 0.25)
    return '''# carbonian-makie.jl, generated from the palette "%(name)s" by carbonian_makie.py; do not edit.
# Regenerate after `carbonian-palette set NAME`:  carbonian_makie.py --install
# needs CairoMakie (or GLMakie) loaded: it uses Theme, set_theme! and colorant""

const carbonian = (bg = colorant"#%(bg)s", panel = colorant"#%(panel)s", line = colorant"#%(line)s", grid = colorant"#%(grid)s",
                   fg = colorant"#%(fg)s", tick = colorant"#%(tick)s", bright = colorant"#%(bright)s", accent = colorant"#%(accent)s",
                   cycle = %(cycle)s,
                   ramp = %(ramp)s)

function theme_carbonian(; fontsize = 14)
    axis = (backgroundcolor = carbonian.bg, bottomspinecolor = carbonian.line, leftspinecolor = carbonian.line,
            topspinecolor = carbonian.line, rightspinecolor = carbonian.line, xgridcolor = carbonian.grid, ygridcolor = carbonian.grid,
            xtickcolor = carbonian.line, ytickcolor = carbonian.line, xticklabelcolor = carbonian.tick, yticklabelcolor = carbonian.tick,
            xlabelcolor = carbonian.fg, ylabelcolor = carbonian.fg, titlecolor = carbonian.bright, xminorgridvisible = false, yminorgridvisible = false,
            topspinevisible = false, rightspinevisible = false)
    Theme(fontsize = fontsize, backgroundcolor = carbonian.bg, textcolor = carbonian.fg, linecolor = carbonian.accent,
          palette = (color = carbonian.cycle, patchcolor = carbonian.cycle, marker = [:circle, :utriangle, :rect, :diamond, :cross, :xcross]),
          colormap = carbonian.ramp, size = (1000, 625), figure_padding = 16,
          Axis = axis,
          Axis3 = (xgridcolor = carbonian.grid, ygridcolor = carbonian.grid, zgridcolor = carbonian.grid, xspinecolor_1 = carbonian.line,
                   yspinecolor_1 = carbonian.line, zspinecolor_1 = carbonian.line, xspinecolor_2 = carbonian.line, yspinecolor_2 = carbonian.line,
                   zspinecolor_2 = carbonian.line, xspinecolor_3 = carbonian.line, yspinecolor_3 = carbonian.line, zspinecolor_3 = carbonian.line,
                   xticklabelcolor = carbonian.tick, yticklabelcolor = carbonian.tick, zticklabelcolor = carbonian.tick,
                   xlabelcolor = carbonian.fg, ylabelcolor = carbonian.fg, zlabelcolor = carbonian.fg, titlecolor = carbonian.bright,
                   xtickcolor = carbonian.line, ytickcolor = carbonian.line, ztickcolor = carbonian.line,
                   xgridvisible = true, ygridvisible = true, zgridvisible = true, backgroundcolor = carbonian.bg),
          Legend = (framevisible = false, labelcolor = carbonian.fg, titlecolor = carbonian.bright, backgroundcolor = carbonian.bg),
          Colorbar = (labelcolor = carbonian.fg, ticklabelcolor = carbonian.tick, tickcolor = carbonian.line, spinecolor = carbonian.line))
end

# the palette as Makie's current theme (CairoMakie.activate!() is the caller's)
set_carbonian!(; kwargs...) = (set_theme!(theme_carbonian(; kwargs...)); nothing)
set_carbonian!()
''' % dict(name=pal['name'], bg=c['bg'], panel=c['panel'], line=c['line'], grid=grid, fg=c['fg'], tick=tick,
           bright=c['bright'], accent=c['cycle'][0], cycle=jl_vec(c['cycle']), ramp=jl_vec(c['ramp']))


def main(argv):
    args = [a for a in argv if not a.startswith('--')]
    pal = ms.read_palette(args[0] if args else None)
    if '--install' in argv:
        d = os.path.expanduser('~/.config/carbonian')
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, 'makie.jl'), 'w') as f:
            f.write(jl_source(pal))
        print('wrote', os.path.join(d, 'makie.jl'), '(palette %s)' % pal['name'])
    else:
        sys.stdout.write(jl_source(pal))


if __name__ == '__main__':
    main(sys.argv[1:])
