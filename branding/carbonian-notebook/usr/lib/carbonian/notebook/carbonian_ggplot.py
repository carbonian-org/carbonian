#!/usr/bin/env python3
"""carbonian_ggplot: the palette for ggplot, both flavours: R's ggplot2 and Python's plotnine.

    carbonian_ggplot.py [NAME|FILE.toml] > carbonian-ggplot.R     the R file (see below); no NAME = the system palette
    carbonian_ggplot.py --install [NAME]                          ~/.config/carbonian/ggplot.R and R_PROFILE hint
    carbonian_ggplot.py --base [NAME] > file.R                    the same without what needs ggplot2 (an R without it)
    import carbonian_ggplot; carbonian_ggplot.use()               plotnine: theme_carbonian() + colour scales

The R file defines theme_carbonian() (and theme_carbonian_void()), scale_{colour,fill}_carbonian(), the continuous scales, makes both
the defaults (theme_set, ggplot2.discrete.*, scale_*_continuous), recolours the geoms whose default is
black, carbonian_par()/carbonian_lattice() (base graphics and lattice take the palette on every new page or device), and carbonian_sixel(TRUE) which makes a plot print as a sixel picture (ragg PNG -> img2sixel)
instead of opening a window. Source it from ~/.Rprofile:  source("~/.config/carbonian/ggplot.R")
Colours come from the same palette as the matplotlib style (carbonian_mplstyle.py): the figure is the
terminal's background, text its foreground, grid lines tones.line, the cycle starts with the accent.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import carbonian_mplstyle as ms


def r_vec(xs):
    return 'c(%s)' % ', '.join('"#%s"' % x for x in xs)


def r_source(pal, gg=True):
    """The R file. gg=False leaves out what needs ggplot2 (the theme, the scales, the geom defaults): the base graphics and lattice part alone, for an R without it."""
    c = ms.colors(pal)
    grid = ms.mix(c['bg'], c['line'], 0.8)
    tick = ms.mix(c['fg'], c['bg'], 0.25)
    src = '''# carbonian-ggplot.R, generated from the palette "%(name)s" by carbonian_ggplot.py; do not edit.
# Regenerate after `carbonian-palette set NAME`:  carbonian_ggplot.py --install
suppressPackageStartupMessages(library(ggplot2))
carbonian <- list(bg = "#%(bg)s", panel = "#%(panel)s", line = "#%(line)s", grid = "#%(grid)s", fg = "#%(fg)s",
                  tick = "#%(tick)s", bright = "#%(bright)s", accent = "#%(accent)s",
                  cycle = %(cycle)s,
                  ramp = %(ramp)s,
                  # PNG -> sixel: our quantiser if python3 and numpy can run it, else libsixel's img2sixel
                  sixel = if (nzchar(Sys.getenv("CARBONIAN_MPLSIXEL")) || file.exists("%(mod)s")) c("python3", Sys.getenv("CARBONIAN_MPLSIXEL", "%(mod)s")) else "img2sixel")

theme_carbonian <- function(base_size = 11, base_family = "DejaVu Sans Mono") {
  ggplot2::theme_minimal(base_size = base_size, base_family = base_family) %%+replace%% theme(
    plot.background = element_rect(fill = carbonian$bg, colour = NA),
    panel.background = element_rect(fill = carbonian$bg, colour = NA),
    panel.grid.major = element_line(colour = carbonian$grid, linewidth = 0.4),
    panel.grid.minor = element_blank(),
    text = element_text(colour = carbonian$fg),
    plot.title = element_text(colour = carbonian$bright, hjust = 0.5, size = rel(1.1), margin = margin(b = 8)),
    axis.text = element_text(colour = carbonian$tick),
    axis.title = element_text(colour = carbonian$fg),
    axis.ticks = element_line(colour = carbonian$line),
    axis.line = element_line(colour = carbonian$line),
    legend.background = element_rect(fill = carbonian$bg, colour = NA),
    legend.key = element_rect(fill = NA, colour = NA),
    legend.text = element_text(colour = carbonian$fg),
    strip.text = element_text(colour = carbonian$bright),
    strip.background = element_rect(fill = carbonian$panel, colour = NA),
    plot.margin = margin(10, 14, 10, 10))
}
scale_colour_carbonian <- function(...) discrete_scale("colour", palette = function(n) rep_len(carbonian$cycle, n), ...)
scale_fill_carbonian <- function(...) discrete_scale("fill", palette = function(n) rep_len(carbonian$cycle, n), ...)
scale_colour_carbonian_c <- function(...) scale_colour_gradientn(colours = carbonian$ramp, ...)
scale_fill_carbonian_c <- function(...) scale_fill_gradientn(colours = carbonian$ramp, ...)

# the defaults: the theme, the discrete scales (the accent first), the continuous ones, the geoms
theme_set(theme_carbonian())
options(ggplot2.discrete.colour = list(carbonian$cycle), ggplot2.discrete.fill = list(carbonian$cycle))
scale_colour_continuous <- function(...) scale_colour_carbonian_c(...)
scale_fill_continuous <- function(...) scale_fill_carbonian_c(...)
scale_colour_discrete <- function(...) scale_colour_carbonian(...)
scale_fill_discrete <- function(...) scale_fill_carbonian(...)
# an ordered factor takes a ramp of the palette (without its darkest step, which is the background), not viridis
scale_colour_ordinal <- function(...) discrete_scale("colour", palette = function(n) grDevices::colorRampPalette(carbonian$ramp[-1])(n), ...)
scale_fill_ordinal <- function(...) discrete_scale("fill", palette = function(n) grDevices::colorRampPalette(carbonian$ramp[-1])(n), ...)
# theme_carbonian_void(): the palette's theme without axes or grid (pies, maps). Named, not a replacement for theme_void().
theme_carbonian_void <- function(base_size = 11, ...) theme_carbonian(base_size) +
  theme(axis.text = element_blank(), axis.title = element_blank(), axis.ticks = element_blank(), axis.line = element_blank(),
        panel.grid = element_blank(), panel.grid.major = element_blank(), panel.grid.minor = element_blank())   # the specific elements win over panel.grid
for (g in c("point", "line", "path", "smooth", "text", "label", "step", "area", "density", "freqpoly", "hline", "vline", "abline", "segment"))
  try(update_geom_defaults(g, list(colour = carbonian$accent)), silent = TRUE)
for (g in c("bar", "col", "area", "density", "boxplot", "violin", "tile", "raster"))
  try(update_geom_defaults(g, list(fill = carbonian$accent)), silent = TRUE)
update_geom_defaults("text", list(colour = carbonian$fg))
update_geom_defaults("label", list(colour = carbonian$fg, fill = carbonian$panel))
update_geom_defaults("bar", list(fill = carbonian$accent, colour = NA))
update_geom_defaults("col", list(fill = carbonian$accent, colour = NA))
update_geom_defaults("boxplot", list(fill = carbonian$panel, colour = carbonian$accent))

# base graphics (plot, persp, image, contour, hist...): the palette on every new page, and its cycle as palette()
carbonian_par <- function() graphics::par(bg = carbonian$bg, fg = carbonian$fg, col = carbonian$fg, col.axis = carbonian$tick,
                                          col.lab = carbonian$fg, col.main = carbonian$bright, col.sub = carbonian$tick)
palette(carbonian$cycle)
setHook("before.plot.new", function() carbonian_par())

# lattice (wireframe, cloud, levelplot, xyplot...): its theme from the palette, for every new device
carbonian_lattice <- function() {
  th <- lattice::standard.theme(color = TRUE)
  th$background$col <- carbonian$bg
  for (k in c("plot.symbol", "plot.line", "plot.polygon", "box.dot", "box.rectangle", "box.umbrella", "dot.symbol", "dot.line", "add.line", "reference.line"))
    th[[k]]$col <- if (k == "reference.line") carbonian$grid else if (k %%in%% c("dot.line", "box.umbrella")) carbonian$line else carbonian$accent
  for (k in c("superpose.symbol", "superpose.line", "superpose.polygon")) th[[k]]$col <- carbonian$cycle
  th$regions$col <- grDevices::colorRampPalette(carbonian$ramp)(100)
  th$strip.background$col <- rep(carbonian$panel, 7); th$strip.shingle$col <- rep(carbonian$line, 7); th$strip.border$col <- rep(carbonian$line, 7)
  th$axis.line$col <- carbonian$line; th$axis.text$col <- carbonian$tick
  th$par.xlab.text$col <- carbonian$fg; th$par.ylab.text$col <- carbonian$fg; th$par.zlab.text$col <- carbonian$fg
  th$par.main.text$col <- carbonian$bright; th$par.sub.text$col <- carbonian$tick
  th$add.text$col <- carbonian$fg
  th
}
if (requireNamespace("lattice", quietly = TRUE)) lattice::lattice.options(default.theme = carbonian_lattice)

# carbonian_sixel(TRUE): a plot prints in the terminal as a sixel picture, sized for the pane.
carbonian_sixel <- function(on = TRUE) {
  for (pkg in c("ggplot2", "ragg")) if (on && !requireNamespace(pkg, quietly = TRUE))
    stop("carbonian_sixel needs the R package ", pkg, ": sudo apt install r-cran-", pkg, call. = FALSE)
  if (on) assign("print.ggplot", function(x, newpage = is.null(vp), vp = NULL, ...) {
      f <- tempfile(fileext = ".png"); on.exit(unlink(f))
      w <- as.integer(Sys.getenv("CARBONIAN_GG_WIDTH", "1000")); h <- as.integer(Sys.getenv("CARBONIAN_GG_HEIGHT", "500"))
      ragg::agg_png(f, width = w, height = h, res = 100, background = carbonian$bg)
      ggplot2:::print.ggplot(x, newpage = newpage, vp = vp)
      invisible(dev.off())
      system2(carbonian$sixel[1], c(carbonian$sixel[-1], f))
      # the VR home, when it runs, gets it too (its background made clear)
      vr <- file.path(Sys.getenv("XDG_RUNTIME_DIR", "/tmp"), "carbonian-vr-figures.sock")
      if (Sys.getenv("CARBONIAN_VR_FIGURES") != "no" && file.exists(vr) && nzchar(Sys.which("carbonian-vr-figure")))
        system2("carbonian-vr-figure", c("--key", "auto", if (!is.null(x$labels$title)) c("--title", shQuote(x$labels$title)), f),
                stdout = FALSE, stderr = FALSE)
      invisible(x)
    }, envir = globalenv())
  else if (exists("print.ggplot", envir = globalenv(), inherits = FALSE)) rm("print.ggplot", envir = globalenv())
  invisible(on)
}
''' % dict(name=pal['name'], bg=c['bg'], panel=c['panel'], line=c['line'], grid=grid, fg=c['fg'], tick=tick,
           bright=c['bright'], accent=c['cycle'][0], mod=os.path.join(os.path.dirname(os.path.abspath(__file__)), 'carbonian_mplsixel.py'), cycle=r_vec(c['cycle']), ramp=r_vec(c['ramp']))
    if not gg:
        src = src.replace('suppressPackageStartupMessages(library(ggplot2))\n', '', 1)
        a, b = src.index('theme_carbonian <- function('), src.index('# base graphics (plot')
        src = src[:a] + src[b:]
    return src


def theme_carbonian(palette=None):
    """A plotnine theme from the palette: theme_gray with the colours replaced (plotnine draws with matplotlib)."""
    import plotnine as p9
    pal = palette if isinstance(palette, dict) else ms.read_palette(palette)
    c = ms.colors(pal)
    h = lambda x: '#' + x
    grid = h(ms.mix(c['bg'], c['line'], 0.8))
    tick = h(ms.mix(c['fg'], c['bg'], 0.25))
    return p9.theme_minimal(base_family='DejaVu Sans Mono') + p9.theme(
        figure_size=(10, 5), dpi=100,
        plot_background=p9.element_rect(fill=h(c['bg']), color=h(c['bg'])),
        panel_background=p9.element_rect(fill=h(c['bg'])),
        panel_grid_major=p9.element_line(color=grid, size=0.6), panel_grid_minor=p9.element_blank(),
        text=p9.element_text(color=h(c['fg'])), plot_title=p9.element_text(color=h(c['bright'])),
        axis_text=p9.element_text(color=tick), axis_ticks=p9.element_line(color=h(c['line'])),
        axis_line=p9.element_line(color=h(c['line'])),
        legend_background=p9.element_rect(fill=h(c['bg'])), legend_key=p9.element_rect(fill=h(c['bg'])),
        strip_text=p9.element_text(color=h(c['bright'])), strip_background=p9.element_rect(fill=h(c['panel'])))


def scales(palette=None):
    """plotnine scales for the palette: [colour, fill, continuous colour, continuous fill]."""
    import plotnine as p9
    c = ms.colors(ms.read_palette(palette) if not isinstance(palette, dict) else palette)
    cyc, ramp = ['#' + x for x in c['cycle']], ['#' + x for x in c['ramp']]
    return [p9.scale_color_manual(cyc), p9.scale_fill_manual(cyc),
            p9.scale_color_gradientn(ramp), p9.scale_fill_gradientn(ramp)]


def use(palette=None):
    """Make the palette plotnine's default (theme_set) and return the list of scales to add with +."""
    import plotnine as p9
    p9.theme_set(theme_carbonian(palette))
    return scales(palette)


def main(argv):
    args = [a for a in argv if not a.startswith('--')]
    pal = ms.read_palette(args[0] if args else None)
    if '--base' in argv:                  # no ggplot2 needed: base graphics and lattice only
        sys.stdout.write(r_source(pal, gg=False))
    elif '--install' in argv:
        d = os.path.expanduser('~/.config/carbonian')
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, 'ggplot.R'), 'w') as f:
            f.write(r_source(pal))
        print('wrote', os.path.join(d, 'ggplot.R'), '(palette %s); add source("~/.config/carbonian/ggplot.R") to ~/.Rprofile' % pal['name'])
    else:
        sys.stdout.write(r_source(pal))


if __name__ == '__main__':
    main(sys.argv[1:])
