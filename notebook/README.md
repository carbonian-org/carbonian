# notebook: Python and ggplot with plots in the terminal

Plots drawn in the session itself, as sixel pictures (foot, and tmux 3.8 which is built with sixel), in the
colours of the current palette. Debian packages only: `python3-matplotlib python3-numpy python3-pil ipython3
jupyter-console python3-ipykernel libsixel-bin` (and `r-cran-ggplot2 r-cran-ragg` for R's ggplot2). Comparison
and verdict: `docs/notebook.md`.

**Use.** Put this directory on `PYTHONPATH` (the packages will install it in `/usr/lib/carbonian/notebook`).
`MPLBACKEND=module://carbonian_mplsixel ipython3` (or `jupyter console`, or any script) sends `plt.show()` to the
terminal as a sixel picture sized to the pane (after resizing the pane tmux drops the pictures it showed:
`%replot` in IPython, or `carbonian_mplsixel.redraw()`, clears the screen and draws the last 8 figures again at the new size); `carbonian_mplstyle.use()` makes the figure the terminal's black,
the text its white, the grid `tones.line` and the colour cycle start with the accent, and
`carbonian_mplstyle.py --install` writes `~/.config/matplotlib/stylelib/carbonian.mplstyle` for
`plt.style.use('carbonian')`; after `carbonian-palette set NAME` run it again (or call `use()`, which reads the
palette every time). `carbonian_ggplot.py --install` does the same for R (`~/.config/carbonian/ggplot.R`: put
`source("~/.config/carbonian/ggplot.R"); carbonian_sixel(TRUE)` in `~/.Rprofile`) and `carbonian_ggplot.use()` for
plotnine. `demo.py`, `demo.R`, `demo_plotnine.py` and `demo.ipynb` draw the same plots (`euporie-notebook
--graphics sixel --run demo.ipynb` is the notebook UI, PyPI only).

| File | What |
|---|---|
| `carbonian_mplsixel.py` | the matplotlib backend (Agg, quantiser, sixel encoder of carbonian-map) and a PNG-to-sixel converter |
| `carbonian_mplstyle.py` | the palette to matplotlib: rcParams, `.mplstyle`, the `carbonian` colormap |
| `carbonian_ggplot.py` | the palette to ggplot: generates `ggplot.R` (theme, scales, geom defaults, `carbonian_sixel()`), plotnine theme |
| `demo.py`, `demo.R`, `demo_plotnine.py`, `demo.ipynb` | the five plots (lines with legend, scatter with colormap, histogram, heatmap, dark figure) |

Environment of the backend: `CARBONIAN_MPLSIXEL_COLORS` (256), `_FIT` (`no` keeps the figure's size),
`_PANE` (`WxH` pixels when the terminal does not say), `_PASSTHROUGH` (`yes` wraps for tmux's
`allow-passthrough`, not needed with tmux 3.8), `_STYLE` (a palette name or `auto`: apply the style on import),
`_TIMING` (a line with the times on stderr).

`test-python.ipynb` and `test-r.ipynb` (made by `make_test_notebooks.py`) try every feature, one cell each; `run_notebook.py NB.ipynb [--pause] [--only N]` runs one in the terminal on the kernel it names (`python3`, or `ir` from `r-cran-irkernel`).

Other languages (Julia and the rest) are not supported yet; what is known and the open questions are in `docs/notebook.md`, "Other languages".
