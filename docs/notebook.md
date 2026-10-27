# A notebook in the terminal, with the plots in the session

Carbonian's terminal is foot, which draws sixel images, and tmux 3.8 is built with sixel, so a plot can be a
picture in the pane, next to the text, in the palette's colours. This page compares the ways to get there, says
which to use, and how. Code and demos: `notebook/` (README there). Tested 24/10 on the Dell, in a nested
carbonian-shell (foot 1.21 in tmux 3.8, and foot alone), same plots in every case: a line plot with a legend, a
scatter with a colormap, a histogram, a heatmap and a dark figure with text and grid, 1000x500 px, same seeded data.

## Comparison

Times are for one 1000x500 picture, matplotlib already imported, on the Dell. "Debian" means it runs with the
Debian archive alone.

| Candidate | How it looks | Speed | tmux | Dependencies | Verdict |
|---|---|---|---|---|---|
| 1. `plt.savefig` + `img2sixel` (libsixel) | Sharp text (Agg at the figure's dpi). libsixel's own 256-colour palette: white comes out as #f7f7f7 and gradients band (see the heatmap crop). In `jupyter console` it does not work at all: the kernel's stdout is printed as text and the escape codes are lost. | savefig 0.1 s + img2sixel 0.03 s | works as is | Debian: `libsixel-bin`; one line per plot, by hand | OK for a one-off in ipython; not for a notebook. |
| **2. `carbonian_mplsixel`** (our backend) | Same sharpness; flat colours kept exact (every colour covering 0.2% of the pixels is pinned, the rest median-cut), so the background, grid and text keep the palette's values; smooth gradients. Fits the pane: the figure is re-rendered at a smaller dpi, never resampled. | 0.19 s (draw 0.05, quantise 0.08, encode 0.05); 0.23 s per plot in ipython | works as is (no passthrough needed with 3.8) | Debian: matplotlib, numpy (and pil for the PNG converter); 270 lines, encoder copied from carbonian-map | **Use this.** |
| 3. `carbonian_mplstyle` (palette to matplotlib) | Figure = the terminal's background, text = ansi white, grid = `tones.line` mixed, cycle = magenta (accent), cyan, yellow, green, red, blue, then the bright ones; a `carbonian` colormap (surface, blue, accent, bright accent, white). Follows `carbonian-palette set` the next time it runs. | 0 (a dict) | n/a | stdlib; matplotlib only to apply it | **Use this** with 2; it is what makes the plots belong to the session. |
| 4. syxel (PyPI) | Draws a figure about twice as big, scaled to the terminal's width (blurrier, does not fit a pane); 2.5 s total. | 1.4 to 2 s per plot | works | PyPI | No. Slower, no palette, no sizing control. |
| 5. matplotlib-backend-sixel (PyPI) | Not run: needs ImageMagick's `convert`, which is not installed (installed in the venv, left alone). | not measured | not measured | PyPI + `imagemagick` | Skipped; candidate 2 does the same without ImageMagick. |
| 6. euporie (PyPI) | A full notebook (cells, markdown, syntax colours, menus). Inline plots show as sixel; the UI took the terminal's own colours (OSC 4/10/11), so it came out amber with the amber palette without any setting. The plot is scaled into the column width, smaller than 1000 px and less sharp than 2. In tmux, scrolling leaves remnants of images (tmux redraws sixel on scroll imperfectly); plain foot was clean at first sight. | not timed closely: the whole 8-cell demo was run and drawn within 25 s of starting | works, scroll glitches | PyPI (`euporie`, pulls prompt-toolkit 3.0.53, aiohttp, jupytext ...), kernel = the Debian ipykernel | The notebook to use when a notebook UI is wanted (venv); keys: Ctrl-Enter or Ctrl-E run, Shift-Enter or Ctrl-R run and go next, menus on the top line. |
| 7a. gnuplot `sixelgd` | Fine for line plots, thin lines and small text, no antialiasing; palette by hand (`set obj rectangle`, `lc rgb`). | 0.06 s | works | Debian `gnuplot-nox` | Good for quick data from a pipe, not a notebook. |
| 7b. plotext (PyPI) | Text only (braille/blocks), uses ANSI colour indexes so it follows the palette by itself, but cannot match a picture. plotext 6.1.0 from PyPI is broken (no `plot`), 5.3.2 works. Not looked at in foot. | instant | works | PyPI | Fallback for a console with no sixel (the Pi's framebuffer, ssh). |
| + ipython / jupyter console with 2 | `ipython3` and `jupyter console` both show the picture where the cell ran (the kernel writes to `/dev/tty`, so it works in the console client too). | as 2 | works | Debian: `ipython3`, `jupyter-console`, `python3-ipykernel` | **The default notebook-in-terminal.** |
| + ggplot2 (R) with `carbonian_ggplot.py` | `theme_carbonian()` and scales generated from the palette; the geoms whose default is black are recoloured; `carbonian_sixel(TRUE)` makes a plot print as sixel (ragg PNG, then our quantiser). Looks like the matplotlib ones. | 1.6 s for R's start and the 5 plots | works | Debian `r-cran-ggplot2`, `r-cran-ragg` (37 packages, R itself) | Do it for whoever uses R. |
| + plotnine (PyPI) | `carbonian_ggplot.use()` gives a plotnine theme and scales; it draws with matplotlib, so backend 2 shows it. | 0.2 s per plot | works | PyPI (not in Debian) | Fine in a venv. |

Captures (real foot, taken with grim of a nested session): `docs/notebook/compare-line.png` (candidates 1, 2, 4
and gnuplot), `heatmap-banding.png` (img2sixel on the left, ours on the right), `palettes-amber-ocean.png`,
`ggplot.png`, `ipython-console-euporie.png`.

## Recommendation

For plots in the session, use candidate 2 with candidate 3: `MPLBACKEND=module://carbonian_mplsixel` and
`carbonian_mplstyle.use()` in `ipython3` or `jupyter console`. It is the sharpest, the fastest, the only one that
keeps the palette's exact colours through the quantisation, fits the pane, and needs nothing outside Debian.
When someone wants a notebook file with cells, euporie in a venv works and follows the palette by itself, at the
price of a smaller, softer picture and PyPI. R and plotnine users get the same through `carbonian_ggplot.py`.

## Commands

```sh
# once: the packages (a metapackage should Recommend them, see below)
sudo apt install ipython3 jupyter-console python3-matplotlib python3-numpy python3-pil libsixel-bin

export PYTHONPATH=/usr/lib/carbonian/notebook:$PYTHONPATH       # the packages will put it there; today carbonian/notebook
MPLBACKEND=module://carbonian_mplsixel ipython3
>>> import numpy as np, matplotlib.pyplot as plt, carbonian_mplstyle
>>> carbonian_mplstyle.use()                       # the system palette; use('amber') or use('/x/y.toml') for another
>>> x = np.linspace(0, 12, 300); plt.plot(x, np.sin(x), label='sin'); plt.legend(); plt.show()

MPLBACKEND=module://carbonian_mplsixel jupyter console           # the same in the console client
python3 carbonian_mplstyle.py --install                          # ~/.config/matplotlib/stylelib/carbonian.mplstyle: plt.style.use('carbonian')
CARBONIAN_MPLSIXEL_STYLE=auto MPLBACKEND=module://carbonian_mplsixel python3 plot.py   # style on import

# ggplot2 in R
python3 carbonian_ggplot.py --install            # ~/.config/carbonian/ggplot.R; ~/.Rprofile: source("~/.config/carbonian/ggplot.R"); carbonian_sixel(TRUE)
# plotnine (venv): pip install plotnine; MPLBACKEND=module://carbonian_mplsixel python3 notebook/demo_plotnine.py

# a notebook UI (a throw-away venv; PyPI)
python3 -m venv --system-site-packages ~/.venvs/euporie && ~/.venvs/euporie/bin/pip install euporie
~/.venvs/euporie/bin/euporie-notebook --graphics sixel --run notebook/demo.ipynb
```

`carbonian-palette set NAME` changes the terminal at once; regenerate the style (`--install`) or call `use()`
again in a new session to follow it. Each demo (`demo.py`, `demo.R`, `demo_plotnine.py`, `demo.ipynb`) draws the five
plots; `demo.py --style carbonian --palette ocean` shows another palette without touching the system's.

## Galleries (carbonian-galleries)

Seven notebooks with one plot of each kind, to see the palette on every sort of chart and to copy from: `ggplot` (36 plots in R),
`matplotlib` (26), `3d` (41, matplotlib 3D) and `3d-r` (21: `persp`, `image`/`contour`, lattice, scatterplot3d) and `julia` (Makie, 2D and 3D; see "Julia" below), with `julia-tour` (language tour with code) and `julia-sim` (simulations). They are in the package
`carbonian-galleries` (`/usr/share/carbonian/galleries`); `carbonian-gallery NAME` opens one in `carbonian-notebook` with `--nav --figs`
(the figures only, a page each), any other option after the name replaces that, `--copy DIR` copies them out. R's base graphics and lattice
take the palette from the generated `~/.config/carbonian/ggplot.R` (the palette hook `50-ggplot` remakes it at each change); `rgl` and `plot3D`
are not used on purpose, they pull the OpenGL stack. `CARBONIAN_PALETTE=off` shows the libraries' own look. Running every gallery on the eight
palettes gave no error and every figure on the palette's background (the `theme_bw()` kept as ggplot2's own is the one exception).

## Turning a 3D plot (carbonian-view)

In `carbonian-view` (and so in `carbonian-notebook --nav` and `carbonian-gallery`) a 3D plot of a Python notebook can be turned: `pnb` keeps every figure with 3D axes
as a `.fig3d` (a pickle) beside its picture, the page offers `Enter: turn the 3D plot`, and the viewer unpickles it and draws it again at each view. Keys and mouse events
that arrive together are one frame; while the view changes the frame keeps its full size (no smaller preview, which flickered) and replaces the last one only when it is done; its colours are mapped
to the palette of the first frame with a table (no new quantisation). Measured on the G15: 125-260 ms for a full 1200x900 frame; a 250x250 mesh costs 1.4 s a frame in matplotlib itself, so such a plot turns slowly.
The mouse is the terminal's (SGR reporting); the arrows are the plot's only while it is grabbed (Esc or Enter lets go). A `.fig3d` is only opened if it is the user's own and not
writable by others. Not covered: R (`persp`, lattice, scatterplot3d have no figure object to keep), the pictures saved inside a `.ipynb` (`--last`).

## Known limits

- Sixel is 256 colours at most and no dithering here: gradients of a few thousand distinct colours are smooth
  enough in the demo, photographs are not the aim.
- The picture is sized when it is drawn (to the pane's pixels, minus two rows); it does not follow a later
  resize of the pane, and it scrolls with the text like any sixel. tmux keeps it only while it is in its history.
- The terminal has to answer sixel: foot, and tmux 3.8 as built here. `allow-passthrough` is off in Carbonian and
  is not needed; `CARBONIAN_MPLSIXEL_PASSTHROUGH=yes` wraps the data for a tmux that lacks sixel but allows it.
  There is no `clear` in a fresh Carbonian install (ncurses-bin is missing: zsh's command-not-found suggests it);
  Ctrl-L does the job.
- `plt.show()` prints every open figure and closes it, like an inline backend; there is no interactive window.
- euporie: scrolling in tmux leaves image remnants; its plots are scaled to the column, so use `figure.figsize`
  to match. The kernel runs the system Python, so `PYTHONPATH` must reach `carbonian_mplstyle`.
- `jupyter console` + `img2sixel` in a cell does not work (the console prints the kernel's text stream): use the
  backend, which writes to `/dev/tty`.
- The palette's magenta is the accent in every palette; on mono palettes (amber) the cycle's lines differ only in
  lightness, as the palette's colours do. Not verified: the Pi (it is frozen; numpy and matplotlib exist for armhf
  in Debian but the speed was not measured), another terminal than foot, kitty graphics.

## Debian packages for a metapackage (not edited here)

Recommends of a `carbonian-notebook` (or `carbonian-desktop`): `ipython3`, `jupyter-console`, `python3-ipykernel`,
`python3-matplotlib`, `python3-numpy`, `python3-pil`, `libsixel-bin`. Suggests: `python3-scipy`, `python3-pandas`,
`gnuplot-nox`, `r-cran-ggplot2`, `r-cran-ragg` (R, large), `visidata` (not tried). Not in Debian, left to a venv:
`euporie`, `plotnine`, `syxel`, `matplotlib-backend-sixel`, `plotext`. The `notebook/` files go to
`/usr/lib/carbonian/notebook` (they are plain Python modules; the backend and the style are stdlib + numpy +
matplotlib), with `demo*` in `/usr/share/doc`.

## Other languages (future support, noted 25/10/2026)

Nothing here is built. It is what we know, for when a second language is wanted.

**What is supported today.** Python (the sixel backend, `%figs`, `carbonian-view`) and R (the ggplot2 theme and
`carbonian_sixel(TRUE)`, both through `carbonian_ggplot.py`; R figures do not go through `%figs`). The R side needs
`r-cran-ggplot2` and `r-cran-ragg`, which are only Suggests (R is large); `carbonian_sixel` says so when they are missing.

**What other languages are used in notebooks.** Any language with a Jupyter kernel runs in `jupyter console` or euporie:
Python (`ipykernel`), R (`IRkernel`), SQL (`jupysql` magics), Julia (`IJulia`), Scala (Almond), Bash (`bash_kernel`),
JavaScript and TypeScript (`tslab`, Deno's kernel), Octave and MATLAB, and less often Java, C and C++ (`xeus-cling`), Rust
(`evcxr`), Go (`gophernotes`), Haskell, Ruby, Kotlin, C# and F# (.NET Interactive). Other formats: Quarto (Python, R, Julia,
Observable), Pluto.jl, Marimo, Zeppelin, Livebook, Mathematica, Org-babel. The kernel of a language does not draw sixel by itself:
the picture has to be produced by something in that language.

**A generic way in for any language:** make a PNG and open it with `carbonian-view` (it fits the window, a page per image).

**Julia, the one asked about.** A language for numerical and scientific computing (JIT-compiled, multiple dispatch, linear algebra
and differential equations in the box).
- Debian trixie has no `julia` package (checked 25/10/2026: `apt-cache policy julia` has no candidate). It would come from julialang.org
  (a downloaded binary, or juliaup), and its packages (`Plots`, `DifferentialEquations`, `IJulia`) are downloaded from the
  internet by `Pkg` on first use. That is outbound traffic the project's "nothing leaves without you" rule wants confirmed first:
  run it with `carbonian-netwatch` on (devtools/netwatch) and write down what it fetches.
- Plots in the terminal: `ImageInTerminal.jl` draws `Plots` and images as sixel in foot, and tmux 3.8 passes them on. Not tested here.
- Notebook: the `IJulia` kernel under `jupyter console`; Pluto.jl is a reactive notebook in a browser (not terminal).
- The first run of a package compiles for a while (minutes on the Dell); it is cached afterwards. A few hundred MB on disk.
- Open questions before building anything: which Julia packages would be worth shipping, whether a `Suggests: julia` would ever
  be possible without a Debian package, and whether the palette theme should be a `Plots.jl` theme generated like
  `carbonian_ggplot.py` does for R (the palette is read from /var/lib/carbonian/palette).

## Julia

Same idea as for R and Python, 26/10. `jnb` (`carbonian-jnb`) runs a Julia notebook cell by cell: each top-level expression is evaluated in turn (a trailing `;` hides its value,
as in the REPL), a Makie figure that is displayed (the value of a cell, or `display(fig)`) is saved as a PNG, other values print as text, an error shows and the run goes on.
`carbonian-nb` picks it for a kernel whose language is julia; the report, `--nav`, `--figs`, `--code` and `--last` are the same, since they only read text and PNGs.

- **Palette**: `carbonian_makie.py --install` writes `~/.config/carbonian/makie.jl` (`carbonian` colours, `theme_carbonian()`, `set_carbonian!()`); the hook `palette.d/60-makie` remakes it at each palette change.
  `jnb` includes it once CairoMakie is loaded (`CARBONIAN_PALETTE=off` skips it).
- **Julia itself** is not in Debian trixie. It is a Suggests, installed from julialang.org (tarball, 1.11.7 tested) or juliaup, with `carbonian-jnb --setup` adding CairoMakie to the
  shared environment `@carbonian`; a `Project.toml` in the notebook's folder (or the one above) wins, or `CARBONIAN_JULIA_PROJECT`. About 1.2 GB of `~/.julia` after the first install.
- **Cost** (G15, Julia 1.11.7, CairoMakie): installing the packages 3.5 min (precompile 154 s, 267 dependencies), 1.2 GB in `~/.julia`; the whole gallery (36 plots, one Julia process) runs in 62 s, since each new kind of plot compiles on its first use; a notebook with no Makie in it runs at once (1 s for three cells).
- **3D**: Makie's 3D plots are pictures, not turnable in `carbonian-view` (the matplotlib trick of pickling a figure has no Makie equivalent; a resident Julia process fed `azimuth/elevation`
  would be the way, and the compile time is the obstacle). Not built.
- **Not Pi**: Julia does not run well on armv7; the notebooks there stay R and Python.

## Saving a run (`--save`)

`carbonian-nb --save NOTEBOOK.ipynb` (also `carbonian-notebook FILE.ipynb --save`) runs the notebook as usual and writes the outputs back into the file, as Jupyter's
save does: the text of each cell as a stream output, an error as an error output (ename, evalue, traceback), the figures as `image/png` display data and the execution
counts; everything else in the file is kept. Afterwards `--last` shows that run. Python, R and Julia notebooks save the same nbformat (validated with nbformat in
`devtools/notebook/test-save.sh`). `--nav`, `--figs` and `--code` only change what is shown, the whole run is saved. The file is written atomically (a temporary file in
its folder, then a rename), a failed run leaves it as it was, and `--save` with `--last` is refused (exit 2, nothing runs). A file that cannot be written (the packaged
galleries) is refused before the run (exit 1) with the advice to copy it first: `carbonian-gallery --copy DIR`. Not done: a per-palette cache of the galleries' figures
and a grid (contact sheet) view in carbonian-view; both wait for the user.

## R without a hand step (26/10)

`rnb` loads the palette itself: the user's `~/.config/carbonian/ggplot.R` if it exists, else a copy it generates for the run (`palette.R`), and, when that fails for want of
ggplot2, `palette-base.R` (`carbonian_ggplot.py --base`: base graphics and lattice only). So a fresh user with no file sees R's `persp`, `plot`, `image` and lattice figures
in the palette (the background of the PNG included). `CARBONIAN_PALETTE=off` leaves R alone. Checked with a clean HOME on the G15 (ggplot2 installed); the fallback without
ggplot2 was checked only by sourcing the base file on its own.

## R outside the notebooks (26/10)

The first-setup test on a clean VM showed that a plain `R` or `Rscript` drew on white: only the notebooks (rnb) loaded the palette. carbonian-notebook now sets `R_PROFILE`
(`/etc/environment.d/60-carbonian-r.conf`, effective at the next login) to `/usr/lib/carbonian/R/Rprofile.site`, which runs Debian's `/etc/R/Rprofile.site` (a conffile of r-base-core,
not edited) and then loads the palette. For an interactive R, or with `CARBONIAN_R_PALETTE=1`: the base file (base graphics, lattice) at start, set again when graphics is attached because
hooks set while the profile runs are lost; ggplot2's theme, scales and geoms once ggplot2 is attached, applied after the top-level call that attached it (so library() does not report the
scale_* it overrides as masked objects). A non-interactive `Rscript` keeps R's white page, since it may be writing a PDF for a paper. The user's own `~/.config/carbonian/ggplot.R` wins, and
`CARBONIAN_PALETTE=off` turns it all off. Generated files: `~/.cache/carbonian/R/palette-NAME.R` and `-base.R`. Checked on the G15 (clean HOME): `plot` and a ggplot2 figure in a png both get
the palette's background. Limits: the environment file is read by the user manager, so a session started before the install needs a new login; a `library(ggplot2)` inside a function gets the theme
only after the call that contains it is over.
