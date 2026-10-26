#!/usr/bin/env python3
"""Writes gallery_julia.ipynb (Makie, CairoMakie) for carbonian-galleries: make-gallery-julia.py OUT.ipynb"""
import json
import sys

CELLS = []
def md(t): CELLS.append(('markdown', t))
def code(t): CELLS.append(('code', t.strip('\n')))

md("""# Galeria de gráficos em Julia na paleta do Carbonian

Makie (CairoMakie) em 2D e 3D. O tema vem de `~/.config/carbonian/makie.jl`, que o `carbonian-palette` refaz a cada troca; sem esse arquivo, o Makie usa o tema dele.
Rode no terminal com `carbonian-gallery julia` (precisa do Julia e do CairoMakie: `carbonian-jnb --setup`). Só as bibliotecas padrão (Random, Statistics) além do Makie.""")

code('''
# Setup: CairoMakie, a paleta do Carbonian se existir, e dados com semente fixa
using CairoMakie, Random, Statistics
CairoMakie.activate!(type = "png")
let pal = joinpath(homedir(), ".config", "carbonian", "makie.jl")
    isfile(pal) && !isdefined(Main, :carbonian) && get(ENV, "CARBONIAN_PALETTE", "") != "off" && include(pal)
end
const PAL = isdefined(Main, :carbonian)
const CYC = PAL ? carbonian.cycle : Makie.wong_colors()
Random.seed!(42)
x = range(0, 4pi, length = 200)
''')

code('''
# Linha: seno e amortecimento
fig = Figure(); ax = Axis(fig[1, 1], title = "sin(x) e^(-x/6)", xlabel = "x", ylabel = "y")
lines!(ax, x, sin.(x) .* exp.(-x ./ 6), linewidth = 3)
fig
''')
code('''
# Várias linhas com legenda
fig = Figure(); ax = Axis(fig[1, 1], title = "Fases", xlabel = "x")
for (k, ph) in enumerate(0:3)
    lines!(ax, x, sin.(x .+ ph * pi / 4), linewidth = 2.5, label = "fase $(ph)π/4")
end
axislegend(ax, position = :rb)
fig
''')
code('''
# Dispersão colorida por valor
n = 300; px = randn(n); py = 0.6 .* px .+ 0.8 .* randn(n); pz = hypot.(px, py)
fig = Figure(); ax = Axis(fig[1, 1], title = "Dispersão", xlabel = "x", ylabel = "y")
sc = scatter!(ax, px, py, color = pz, markersize = 12)
Colorbar(fig[1, 2], sc, label = "distância")
fig
''')
code('''
# Bolhas: tamanho e cor
fig = Figure(); ax = Axis(fig[1, 1], title = "Bolhas", xlabel = "x", ylabel = "y")
bx, by, bs = rand(40) .* 10, rand(40) .* 10, rand(40)
scatter!(ax, bx, by, markersize = 10 .+ 40 .* bs, color = bs, alpha = 0.8)
fig
''')
code('''
# Barras
cats = ["A", "B", "C", "D", "E"]; vals = [23, 41, 12, 35, 28]
fig = Figure(); ax = Axis(fig[1, 1], title = "Barras", xticks = (1:5, cats), ylabel = "valor")
barplot!(ax, 1:5, vals, color = CYC[1:5], strokewidth = 0)
fig
''')
code('''
# Barras agrupadas
g = repeat(1:4, inner = 3); d = repeat(1:3, 4); h = [3, 5, 2, 4, 6, 3, 5, 2, 7, 4, 3, 5]
fig = Figure(); ax = Axis(fig[1, 1], title = "Barras agrupadas", xticks = (1:4, ["T1", "T2", "T3", "T4"]))
barplot!(ax, g, h, dodge = d, color = CYC[d], strokewidth = 0)
fig
''')
code('''
# Degraus
fig = Figure(); ax = Axis(fig[1, 1], title = "Degraus (stairs)", xlabel = "k")
stairs!(ax, 1:20, cumsum(randn(20)), linewidth = 3, step = :center)
fig
''')
code('''
# Faixa de confiança
m = sin.(x); s = 0.2 .+ 0.1 .* cos.(x)
fig = Figure(); ax = Axis(fig[1, 1], title = "Média e faixa", xlabel = "x")
band!(ax, x, m .- 2s, m .+ 2s, alpha = 0.3)
lines!(ax, x, m, linewidth = 3)
fig
''')
code('''
# Barras de erro
ex = 1:10; ey = 2 .* ex .+ randn(10)
fig = Figure(); ax = Axis(fig[1, 1], title = "Barras de erro", xlabel = "x", ylabel = "y")
errorbars!(ax, ex, ey, fill(1.2, 10), whiskerwidth = 10, linewidth = 2)
scatter!(ax, ex, ey, markersize = 14)
fig
''')
code('''
# Histograma
fig = Figure(); ax = Axis(fig[1, 1], title = "Histograma", xlabel = "valor", ylabel = "contagem")
hist!(ax, randn(2000), bins = 35, strokewidth = 0)
fig
''')
code('''
# Densidade
a, b = randn(1500), randn(1500) .* 0.6 .+ 2
fig = Figure(); ax = Axis(fig[1, 1], title = "Densidades", xlabel = "valor")
density!(ax, a, alpha = 0.6); density!(ax, b, alpha = 0.6)
fig
''')
code('''
# Boxplot
gr = repeat(1:4, inner = 100); bv = randn(400) .* repeat([1, 2, 1.5, 0.7], inner = 100) .+ repeat([0, 1, -1, 2], inner = 100)
fig = Figure(); ax = Axis(fig[1, 1], title = "Boxplot", xticks = (1:4, ["a", "b", "c", "d"]))
boxplot!(ax, gr, bv, color = CYC[gr])
fig
''')
code('''
# Violino
fig = Figure(); ax = Axis(fig[1, 1], title = "Violino", xticks = (1:4, ["a", "b", "c", "d"]))
violin!(ax, gr, bv, color = CYC[gr])
fig
''')
code('''
# Mapa de calor
hx = range(-3, 3, length = 80); hz = [exp(-(u^2 + v^2) / 2) * cos(3u) for u in hx, v in hx]
fig = Figure(); ax = Axis(fig[1, 1], title = "Heatmap", aspect = 1)
hm = heatmap!(ax, hx, hx, hz)
Colorbar(fig[1, 2], hm)
fig
''')
code('''
# Contornos preenchidos
fig = Figure(); ax = Axis(fig[1, 1], title = "contourf", aspect = 1)
cf = contourf!(ax, hx, hx, hz, levels = 12)
Colorbar(fig[1, 2], cf)
fig
''')
code('''
# Curvas de nível
fig = Figure(); ax = Axis(fig[1, 1], title = "contour", aspect = 1)
contour!(ax, hx, hx, hz, levels = 14, linewidth = 2, labels = true)
fig
''')
code('''
# Campo de setas
ax_, ay_ = range(-2, 2, length = 16), range(-2, 2, length = 16)
fig = Figure(); ax = Axis(fig[1, 1], title = "Campo vetorial", aspect = 1)
arrows!(ax, ax_, ay_, [-v for u in ax_, v in ay_], [u for u in ax_, v in ay_], lengthscale = 0.12, arrowsize = 9, linewidth = 2, color = CYC[1])
fig
''')
code('''
# Linhas de corrente
fig = Figure(); ax = Axis(fig[1, 1], title = "streamplot", aspect = 1)
streamplot!(ax, p -> Point2f(-p[2], p[1] - 0.2p[2]), -2..2, -2..2, colormap = :viridis)
fig
''')
code('''
# Pizza
fig = Figure(); ax = Axis(fig[1, 1], title = "Pizza", aspect = 1)
pie!(ax, [35, 25, 20, 12, 8], color = CYC[1:5], radius = 4, inner_radius = 1.6)
hidedecorations!(ax); hidespines!(ax)
fig
''')
code('''
# Eixo polar
th = range(0, 2pi, length = 300)
fig = Figure(); ax = PolarAxis(fig[1, 1], title = "Rosa polar")
lines!(ax, th, 1 .+ 0.6 .* cos.(5th), linewidth = 3)
fig
''')
code('''
# Hexbin
fig = Figure(); ax = Axis(fig[1, 1], title = "hexbin", aspect = 1)
hb = hexbin!(ax, randn(5000), randn(5000), bins = 22)
Colorbar(fig[1, 2], hb)
fig
''')
code('''
# Escala logarítmica
fig = Figure(); ax = Axis(fig[1, 1], title = "Escala log", xscale = log10, yscale = log10, xlabel = "n")
nn = 10 .^ range(0, 4, length = 40)
lines!(ax, nn, nn, linewidth = 2.5, label = "n"); lines!(ax, nn, nn .* log.(nn .+ 1), linewidth = 2.5, label = "n log n"); lines!(ax, nn, nn .^ 2, linewidth = 2.5, label = "n²")
axislegend(ax, position = :lt)
fig
''')
code('''
# Painéis: quatro eixos numa figura
fig = Figure(size = (1000, 700))
a1 = Axis(fig[1, 1], title = "linha"); lines!(a1, x, sin.(x), linewidth = 2.5)
a2 = Axis(fig[1, 2], title = "dispersão"); scatter!(a2, randn(120), randn(120))
a3 = Axis(fig[2, 1], title = "barras"); barplot!(a3, 1:6, [3, 1, 4, 1, 5, 9], strokewidth = 0)
a4 = Axis(fig[2, 2], title = "histograma"); hist!(a4, randn(800), bins = 25, strokewidth = 0)
fig
''')

md("## 3D")
code('''
# Superfície
sx = range(-3, 3, length = 70); sz = [sin(sqrt(u^2 + v^2)) / (0.5 + sqrt(u^2 + v^2)) for u in sx, v in sx]
fig = Figure(); ax = Axis3(fig[1, 1], title = "surface", azimuth = 1.2pi)
sf = surface!(ax, sx, sx, sz)
Colorbar(fig[1, 2], sf)
fig
''')
code('''
# Malha de arame
fig = Figure(); ax = Axis3(fig[1, 1], title = "wireframe", azimuth = 1.2pi)
wireframe!(ax, range(-3, 3, length = 30), range(-3, 3, length = 30), [sin(u) * cos(v) for u in range(-3, 3, length = 30), v in range(-3, 3, length = 30)], linewidth = 1.5)
fig
''')
code('''
# Superfície com sombra de contornos
fig = Figure(); ax = Axis3(fig[1, 1], title = "surface + contornos no piso", azimuth = 1.2pi)
surface!(ax, sx, sx, sz)
contour3d!(ax, sx, sx, sz, levels = 14, linewidth = 2, transformation = (:xy, -0.4))
fig
''')
code('''
# Contornos 3D
fig = Figure(); ax = Axis3(fig[1, 1], title = "contour3d", azimuth = 1.2pi)
contour3d!(ax, sx, sx, sz, levels = 20, linewidth = 2)
fig
''')
code('''
# Dispersão 3D
c3 = cumsum(randn(3, 400), dims = 2)
fig = Figure(); ax = Axis3(fig[1, 1], title = "scatter 3D (passeio aleatório)")
scatter!(ax, c3[1, :], c3[2, :], c3[3, :], color = 1:400, markersize = 10)
fig
''')
code('''
# Linha 3D: hélice
t3 = range(0, 8pi, length = 400)
fig = Figure(); ax = Axis3(fig[1, 1], title = "hélice")
lines!(ax, cos.(t3), sin.(t3), t3 ./ 6, color = t3, linewidth = 4)
fig
''')
code('''
# Atrator de Lorenz
function lorenz(n; dt = 0.01)
    p = Point3f[]; u, v, w = 1.0, 1.0, 1.0
    for _ in 1:n
        du, dv, dw = 10(v - u), u * (28 - w) - v, u * v - 8 / 3 * w
        u += dt * du; v += dt * dv; w += dt * dw
        push!(p, Point3f(u, v, w))
    end
    p
end
lz = lorenz(4000)
fig = Figure(); ax = Axis3(fig[1, 1], title = "Lorenz", azimuth = 1.4pi)
lines!(ax, lz, color = 1:length(lz), linewidth = 2)
fig
''')
code('''
# Toro (superfície paramétrica)
uu = range(0, 2pi, length = 60); vv = range(0, 2pi, length = 40)
tx = [(2 + cos(v)) * cos(u) for u in uu, v in vv]; ty = [(2 + cos(v)) * sin(u) for u in uu, v in vv]; tz = [sin(v) for u in uu, v in vv]
fig = Figure(); ax = Axis3(fig[1, 1], title = "toro", aspect = :data)
surface!(ax, tx, ty, tz, color = [cos(u) for u in uu, v in vv])
fig
''')
code('''
# Faixa de Möbius
mu = range(0, 2pi, length = 120); mv = range(-0.5, 0.5, length = 15)
mx = [(1 + v / 2 * cos(u / 2)) * cos(u) for u in mu, v in mv]; my = [(1 + v / 2 * cos(u / 2)) * sin(u) for u in mu, v in mv]; mz = [v / 2 * sin(u / 2) for u in mu, v in mv]
fig = Figure(); ax = Axis3(fig[1, 1], title = "Möbius", aspect = :data)
surface!(ax, mx, my, mz, color = [u for u in mu, v in mv])
fig
''')
code('''
# Esferas (meshscatter)
sp = randn(Point3f, 60)
fig = Figure(); ax = Axis3(fig[1, 1], title = "meshscatter", aspect = :data)
meshscatter!(ax, sp, markersize = 0.18, color = [p[3] for p in sp])
fig
''')
code('''
# Malha de uma esfera
fig = Figure(); ax = Axis3(fig[1, 1], title = "mesh: esfera", aspect = :data)
mesh!(ax, Sphere(Point3f(0), 1.0f0), color = :transparent)
wireframe!(ax, Sphere(Point3f(0), 1.0f0), linewidth = 1.5)
fig
''')
code('''
# Setas 3D
gp = [Point3f(i, j, k) for i in -1:1, j in -1:1, k in -1:1][:]
fig = Figure(); ax = Axis3(fig[1, 1], title = "arrows 3D", aspect = :data)
arrows!(ax, gp, [Vec3f(-p[2], p[1], 0.3) for p in gp], lengthscale = 0.5, arrowsize = Vec3f(0.12, 0.12, 0.18), linewidth = 0.05, color = CYC[1])
fig
''')
code('''
# Barras 3D (histograma 2D)
bn = 8; Z = [exp(-((i - 4.5)^2 + (j - 4.5)^2) / 6) for i in 1:bn, j in 1:bn]
fig = Figure(); ax = Axis3(fig[1, 1], title = "barras 3D", azimuth = 1.3pi)
meshscatter!(ax, [Point3f(i, j, 0) for i in 1:bn, j in 1:bn][:], marker = Rect3f(Vec3f(-0.4, -0.4, 0), Vec3f(0.8, 0.8, 1)),
             markersize = [Vec3f(1, 1, Z[i, j] * 3) for i in 1:bn, j in 1:bn][:], color = Z[:])
fig
''')

def build(out):
    cells = []
    for kind, text in CELLS:
        src = text.splitlines(keepends=True)
        c = {'cell_type': kind, 'metadata': {}, 'source': src}
        if kind == 'code':
            c.update(execution_count=None, outputs=[])
        cells.append(c)
    nb = {'cells': cells, 'metadata': {'kernelspec': {'display_name': 'Julia', 'language': 'julia', 'name': 'julia-1.11'},
                                       'language_info': {'file_extension': '.jl', 'mimetype': 'application/julia', 'name': 'julia'}},
          'nbformat': 4, 'nbformat_minor': 5}
    json.dump(nb, open(out, 'w'), indent=1, ensure_ascii=False)
    open(out, 'a').write('\n')


if __name__ == '__main__':
    build(sys.argv[1])
