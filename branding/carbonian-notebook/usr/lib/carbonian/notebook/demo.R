# The five plots of demo.py in ggplot2, from the same data (demo.py --dump DIR writes the CSVs).
#   Rscript demo.R [DATADIR]      with ggplot.R generated from the palette sourced first:
#   R_PROFILE_USER=/dev/null Rscript -e 'source("~/.config/carbonian/ggplot.R"); carbonian_sixel(TRUE); source("demo.R")'
d <- if (length(commandArgs(TRUE))) commandArgs(TRUE)[1] else Sys.getenv("CARBONIAN_DEMO_DATA", "demo-data")
if (!exists("carbonian")) source(file.path(Sys.getenv("HOME"), ".config/carbonian/ggplot.R"))
lines <- read.csv(file.path(d, "lines.csv"), check.names = FALSE)
pts <- read.csv(file.path(d, "pts.csv")); hist <- read.csv(file.path(d, "hist.csv")); heat <- read.csv(file.path(d, "heat.csv"))
long <- data.frame(x = rep(lines$x, 4), y = unlist(lines[-1]), f = rep(names(lines)[-1], each = nrow(lines)))
only <- strsplit(Sys.getenv("ONLY", "1,2,3,4,5"), ",")[[1]]
p <- list(
  `1` = ggplot(long, aes(x, y, colour = f)) + geom_line(linewidth = 1) + labs(title = "Lines with a legend", x = "x (rad)", y = "y", colour = NULL) + theme(legend.position = "inside", legend.position.inside = c(.9, .85)),
  `2` = ggplot(pts, aes(a, b, colour = d)) + geom_point(size = 2) + labs(title = "Scatter with a colormap", colour = "distance"),
  `3` = ggplot(hist, aes(v)) + geom_histogram(bins = 40) + labs(title = "Histogram, two modes", x = "value", y = "count"),
  `4` = ggplot(heat, aes(x, y, fill = z)) + geom_raster(interpolate = TRUE) + scale_x_continuous(expand = c(0, 0)) + scale_y_continuous(expand = c(0, 0)) + labs(title = "Heatmap"),
  `5` = ggplot(data.frame(t = seq(0, 10, length.out = 300)) |> transform(y = exp(-t / 4) * sin(3 * t)), aes(t, y)) +
    geom_area(alpha = .25) + geom_line(linewidth = 1) + annotate("text", x = 5.5, y = -.5, label = "Olá, ação: text\nthe quick brown fox 0123456789", hjust = 0, size = 3.2) +
    annotate("text", x = 2.5, y = .8, label = "peak 0.84", size = 3.4) + labs(title = "Dark figure: text and grid", x = "time (s)", y = "amplitude"))
for (n in only) print(p[[n]])
