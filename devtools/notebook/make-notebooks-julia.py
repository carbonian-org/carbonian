#!/usr/bin/env python3
"""Writes the Julia example notebooks (julia_tour, julia_simulacoes) for carbonian-galleries: make-notebooks-julia.py OUTDIR"""
import json
import os
import sys

SETUP = '''
# Setup: CairoMakie e a paleta do Carbonian, se existir (só bibliotecas padrão além do Makie)
using CairoMakie, LinearAlgebra, Random, Statistics, Printf
CairoMakie.activate!(type = "png")
let pal = joinpath(homedir(), ".config", "carbonian", "makie.jl")
    isfile(pal) && !isdefined(Main, :carbonian) && get(ENV, "CARBONIAN_PALETTE", "") != "off" && include(pal)
end
const CYC = isdefined(Main, :carbonian) ? carbonian.cycle : Makie.wong_colors()
Random.seed!(7)
println("Julia ", VERSION, " | ", Threads.nthreads(), " thread(s)")
'''


def make(path, intro, cells):
    out = []
    def md(t): out.append(('markdown', t))
    def code(t): out.append(('code', t.strip('\n')))
    md(intro)
    code(SETUP)
    for kind, text in cells:
        (md if kind == 'md' else code)(text)
    nb_cells = []
    for kind, text in out:
        c = {'cell_type': kind, 'metadata': {}, 'source': text.splitlines(keepends=True)}
        if kind == 'code':
            c.update(execution_count=None, outputs=[])
        nb_cells.append(c)
    nb = {'cells': nb_cells, 'metadata': {'kernelspec': {'display_name': 'Julia', 'language': 'julia', 'name': 'julia-1.11'},
                                          'language_info': {'file_extension': '.jl', 'mimetype': 'application/julia', 'name': 'julia'}},
          'nbformat': 4, 'nbformat_minor': 5}
    with open(path, 'w') as f:
        json.dump(nb, f, indent=1, ensure_ascii=False)
        f.write('\n')


TOUR = [
('md', '## Funções'),
('code', '''
# Três jeitos de escrever uma função
f(x) = x^2 - 2x + 1                      # forma curta
g = x -> sin(x) * exp(-x / 4)            # anônima
function h(x; a = 2.0, b = 0.5)          # com argumentos nomeados
    a * x^2 + b
end
println("f(3) = ", f(3), " | g(1.5) = ", round(g(1.5), digits = 4), " | h(2; a = 1) = ", h(2; a = 1))
println("o ponto transforma qualquer função em vetorizada: ", f.(1:5))
'''),
('code', '''
# As funções vistas: f, g e h num gráfico (f.(x) aplica elemento a elemento)
x = range(-1, 6, length = 300)
fig = Figure(); ax = Axis(fig[1, 1], title = "f, g e h", xlabel = "x")
lines!(ax, x, f.(x), linewidth = 3, label = "f(x) = x² − 2x + 1")
lines!(ax, x, g.(x), linewidth = 3, label = "g(x) = sin(x) e^(−x/4)")
lines!(ax, x, h.(x; a = 0.3), linewidth = 3, label = "h(x; a = 0.3)")
ylims!(ax, -2, 12); axislegend(ax, position = :lt)
fig
'''),
('md', '## Despacho múltiplo\n\nO método que roda é escolhido pelos tipos de **todos** os argumentos. É o centro da linguagem.'),
('code', '''
# Tipos e métodos: a mesma função area, um método por forma
abstract type Forma end
struct Circulo <: Forma; r::Float64; end
struct Retangulo <: Forma; w::Float64; h::Float64; end
struct Triangulo <: Forma; a::Float64; b::Float64; c::Float64; end
area(s::Circulo) = pi * s.r^2
area(s::Retangulo) = s.w * s.h
area(s::Triangulo) = (p = (s.a + s.b + s.c) / 2; sqrt(p * (p - s.a) * (p - s.b) * (p - s.c)))
formas = [Circulo(1.5), Retangulo(2, 3), Triangulo(3, 4, 5), Circulo(0.5)]
for s in formas
    @printf("%-10s area = %.3f\\n", nameof(typeof(s)), area(s))
end
'''),
('code', '''
# Despacho em dois argumentos: o que acontece quando duas formas se encontram
encontro(a::Circulo, b::Circulo) = "dois círculos: soma dos raios $(a.r + b.r)"
encontro(a::Forma, b::Forma) = "formas diferentes: áreas $(round(area(a), digits = 2)) e $(round(area(b), digits = 2))"
encontro(a::Circulo, b::Retangulo) = "círculo dentro de retângulo? " * string(2a.r <= min(b.w, b.h))
println(encontro(formas[1], formas[4])); println(encontro(formas[1], formas[2])); println(encontro(formas[2], formas[3]))
'''),
('code', '''
# Áreas das formas num gráfico de barras
fig = Figure(); ax = Axis(fig[1, 1], title = "Área de cada forma", xticks = (1:4, ["círculo 1.5", "retângulo 2×3", "triângulo 3-4-5", "círculo 0.5"]), ylabel = "área")
barplot!(ax, 1:4, area.(formas), color = CYC[1:4], strokewidth = 0)
fig
'''),
('md', '## Matemática: séries, métodos numéricos, álgebra linear'),
('code', '''
# Série de Taylor de sin(x): cada termo a mais encosta mais na curva
taylor(x, n) = sum((-1)^k * x^(2k + 1) / factorial(2k + 1) for k in 0:n)
x = range(-2pi, 2pi, length = 400)
fig = Figure(); ax = Axis(fig[1, 1], title = "Taylor de sin(x) com 1, 2, 3 e 5 termos", xlabel = "x")
lines!(ax, x, sin.(x), color = :white, linewidth = 4, label = "sin(x)")
for (n, c) in zip((0, 1, 2, 4), CYC[1:4])
    lines!(ax, x, taylor.(x, n), color = c, linewidth = 2, label = "$(n + 1) termos")
end
ylims!(ax, -3, 3); axislegend(ax, position = :lb)
fig
'''),
('code', '''
# Método de Newton para √2: o erro cai quadraticamente (o número de dígitos certos dobra)
newton(f, df, x0, n) = accumulate((x, _) -> x - f(x) / df(x), 1:n; init = x0)
xs = newton(x -> x^2 - 2, x -> 2x, 3.0, 7)
erro = abs.(xs .- sqrt(2))
for (k, (v, e)) in enumerate(zip(xs, erro)); @printf("passo %d: %.15f  erro %.2e\\n", k, v, e); end
fig = Figure(); ax = Axis(fig[1, 1], title = "Newton para √2", xlabel = "passo", ylabel = "erro", yscale = log10)
scatterlines!(ax, 1:7, max.(erro, 1e-17), markersize = 14, linewidth = 3)
fig
'''),
('code', '''
# Álgebra linear está na biblioteca padrão: resolver Ax = b e os autovalores de A
A = [4.0 1 0; 1 3 1; 0 1 2]; b = [1.0, 2, 3]
x = A \\ b
println("A \\\\ b = ", round.(x, digits = 4), " | resíduo ", norm(A * x - b))
e = eigen(Symmetric(A))
println("autovalores: ", round.(e.values, digits = 4))
println("A = U Λ Uᵀ confere: ", isapprox(e.vectors * Diagonal(e.values) * e.vectors', A))
'''),
('code', '''
# Elipse de uma matriz: A leva o círculo unitário numa elipse, e os autovetores são os eixos
M = [2.0 0.8; 0.8 1.0]; t = range(0, 2pi, length = 200)
circ = [cos.(t) sin.(t)]'; ell = M * circ
ev = eigen(Symmetric(M))
fig = Figure(); ax = Axis(fig[1, 1], title = "M leva o círculo numa elipse", aspect = DataAspect())
lines!(ax, circ[1, :], circ[2, :], linewidth = 2, label = "círculo unitário")
lines!(ax, ell[1, :], ell[2, :], linewidth = 3, label = "M · círculo")
for (k, c) in enumerate(CYC[3:4])
    v = ev.vectors[:, k] * ev.values[k]
    arrows!(ax, [0.0], [0.0], [v[1]], [v[2]], color = c, linewidth = 3, arrowsize = 14)
end
axislegend(ax, position = :lt)
fig
'''),
('md', '## Desempenho'),
('code', '''
# Um laço escrito à mão é rápido (o código é compilado a cada tipo de entrada)
function soma_quadrados(v)
    s = 0.0
    @inbounds for x in v; s += x * x; end
    s
end
v = rand(10_000_000)
soma_quadrados(v); sum(abs2, v)              # a primeira chamada compila
t1 = @elapsed soma_quadrados(v); t2 = @elapsed sum(abs2, v)
@printf("laço à mão: %.1f ms | sum(abs2, v): %.1f ms | para 10 milhões de números\\n", 1000t1, 1000t2)
'''),
('code', '''
# Mandelbrot: 700×500 pontos, até 80 iterações, calculado em Julia puro
function mandel(c; n = 80)
    z = 0.0im
    for k in 1:n
        z = z * z + c
        abs2(z) > 4 && return k
    end
    n
end
xs = range(-2.2, 0.8, length = 700); ys = range(-1.1, 1.1, length = 500)
t = @elapsed M = [mandel(complex(a, b)) for a in xs, b in ys]
@printf("%d pontos em %.0f ms\\n", length(M), 1000t)
fig = Figure(size = (1000, 720)); ax = Axis(fig[1, 1], title = "Mandelbrot", aspect = DataAspect())
hm = heatmap!(ax, xs, ys, M, colormap = isdefined(Main, :carbonian) ? carbonian.ramp : :viridis)
hidedecorations!(ax); Colorbar(fig[1, 2], hm, label = "iterações")
fig
'''),
]

SIM = [
('md', '## Equações diferenciais, escritas à mão\n\nUm integrador de Runge–Kutta de 4ª ordem em 6 linhas; funciona para qualquer sistema `du/dt = F(u)`.'),
('code', '''
# RK4 genérico: avança o estado u com o passo dt
function rk4(F, u0, dt, n)
    us = Vector{typeof(u0)}(undef, n + 1); us[1] = u0
    for k in 1:n
        u = us[k]
        k1 = F(u); k2 = F(u + dt / 2 * k1); k3 = F(u + dt / 2 * k2); k4 = F(u + dt * k3)
        us[k + 1] = u + dt / 6 * (k1 + 2k2 + 2k3 + k4)
    end
    us
end
pend(u) = [u[2], -sin(u[1]) - 0.15u[2]]       # pêndulo com atrito: u = (ângulo, velocidade)
tr = rk4(pend, [2.5, 0.0], 0.02, 1500)
println("ângulo final: ", round(tr[end][1], digits = 4), " (o atrito leva o pêndulo ao repouso)")
'''),
('code', '''
# Pêndulo: o ângulo no tempo e o retrato de fase (a espiral é o atrito)
t = range(0, 30, length = 1501)
fig = Figure(size = (1100, 520))
a1 = Axis(fig[1, 1], title = "ângulo × tempo", xlabel = "t", ylabel = "θ"); lines!(a1, t, first.(tr), linewidth = 3)
a2 = Axis(fig[1, 2], title = "retrato de fase", xlabel = "θ", ylabel = "dθ/dt")
for (θ0, c) in zip((0.5, 1.5, 2.5, 3.0), CYC)
    p = rk4(pend, [θ0, 0.0], 0.02, 1500); lines!(a2, first.(p), last.(p), color = c, linewidth = 2.5)
end
fig
'''),
('code', '''
# Lorenz em 3D: o caos determinístico
lorenz(u) = [10(u[2] - u[1]), u[1] * (28 - u[3]) - u[2], u[1] * u[2] - 8 / 3 * u[3]]
L = rk4(lorenz, [1.0, 1.0, 1.0], 0.01, 6000)
fig = Figure(); ax = Axis3(fig[1, 1], title = "Atrator de Lorenz", azimuth = 1.4pi)
lines!(ax, Point3f.(L), color = 1:length(L), linewidth = 2)
fig
'''),
('code', '''
# Sensibilidade às condições iniciais: duas trajetórias que partem a 1e-6 uma da outra
L2 = rk4(lorenz, [1.0 + 1e-6, 1.0, 1.0], 0.01, 6000)
d = [norm(a - b) for (a, b) in zip(L, L2)]
fig = Figure(); ax = Axis(fig[1, 1], title = "Distância entre as trajetórias (escala log)", xlabel = "t", ylabel = "|Δ|", yscale = log10)
lines!(ax, range(0, 60, length = length(d)), max.(d, 1e-8), linewidth = 3)
fig
'''),
('md', '## Probabilidade e estatística'),
('code', '''
# Monte Carlo: π pela razão de pontos dentro do círculo
n = 4000; p = rand(2, n) .* 2 .- 1; dentro = vec(sum(abs2, p, dims = 1) .<= 1)
println("π ≈ ", 4 * mean(dentro), " com ", n, " pontos (erro típico ", round(4 * sqrt(pi / 4 * (1 - pi / 4) / n), digits = 3), ")")
fig = Figure(); ax = Axis(fig[1, 1], title = "π ≈ $(round(4 * mean(dentro), digits = 3))", aspect = DataAspect())
scatter!(ax, p[1, dentro], p[2, dentro], markersize = 5, color = CYC[1])
scatter!(ax, p[1, .!dentro], p[2, .!dentro], markersize = 5, color = CYC[5])
fig
'''),
('code', '''
# Teorema central do limite: a média de n uniformes fica normal
fig = Figure(size = (1100, 420))
for (j, n) in enumerate((1, 2, 30))
    ax = Axis(fig[1, j], title = "média de $n uniforme(s)")
    hist!(ax, [mean(rand(n)) for _ in 1:20000], bins = 40, normalization = :pdf, strokewidth = 0)
end
fig
'''),
('code', '''
# Regressão linear por mínimos quadrados (A \\ y) com faixa de incerteza
x = sort(rand(60) .* 10); y = 1.5 .* x .+ 2 .+ randn(60) .* 2
X = [ones(60) x]; β = X \\ y; res = y - X * β; s = sqrt(sum(abs2, res) / 58)
println("intercepto ", round(β[1], digits = 2), " | inclinação ", round(β[2], digits = 3), " | σ resíduos ", round(s, digits = 2))
xx = range(0, 10, length = 100)
fig = Figure(); ax = Axis(fig[1, 1], title = "y = $(round(β[1], digits = 1)) + $(round(β[2], digits = 2)) x", xlabel = "x", ylabel = "y")
band!(ax, xx, β[1] .+ β[2] .* xx .- 2s, β[1] .+ β[2] .* xx .+ 2s, alpha = 0.25)
lines!(ax, xx, β[1] .+ β[2] .* xx, linewidth = 3); scatter!(ax, x, y, markersize = 10, color = CYC[3])
fig
'''),
('md', '## Sistemas dinâmicos e autômatos'),
('code', '''
# Mapa logístico: o diagrama de bifurcação, 800 valores de r × 150 pontos
rs = range(2.8, 4.0, length = 800); pts_r = Float64[]; pts_x = Float64[]
for r in rs
    x = 0.5
    for _ in 1:300; x = r * x * (1 - x); end
    for _ in 1:150; x = r * x * (1 - x); push!(pts_r, r); push!(pts_x, x); end
end
fig = Figure(size = (1100, 650)); ax = Axis(fig[1, 1], title = "Mapa logístico: xₙ₊₁ = r xₙ (1 − xₙ)", xlabel = "r", ylabel = "x")
scatter!(ax, pts_r, pts_x, markersize = 1.2, color = (CYC[1], 0.35))
fig
'''),
('code', '''
# Jogo da vida: um planador e um oscilador em 4 gerações
function passo(G)
    n, m = size(G); N = zeros(Int, n, m)
    for i in 1:n, j in 1:m
        N[i, j] = sum(G[mod1(i + a, n), mod1(j + b, m)] for a in -1:1, b in -1:1) - G[i, j]
    end
    @. Int((N == 3) | ((G == 1) & (N == 2)))
end
G = zeros(Int, 18, 18)
for (i, j) in ((2, 3), (3, 4), (4, 2), (4, 3), (4, 4)); G[i, j] = 1; end       # planador
for j in 10:12; G[12, j] = 1; end                                              # piscadeira
fig = Figure(size = (1100, 300))
for k in 1:4
    ax = Axis(fig[1, k], title = "geração $((k - 1) * 4)", aspect = 1); hidedecorations!(ax)
    heatmap!(ax, G, colormap = [:transparent, CYC[1]])
    for _ in 1:4; G = passo(G); end
end
fig
'''),
('md', '## Equações em derivadas parciais'),
('code', '''
# Difusão de calor 1D por diferenças finitas: o pico se espalha e o calor chega às bordas
nx, nt = 120, 400; α = 0.2
U = zeros(nt, nx); U[1, 50:70] .= 1.0
for k in 1:nt - 1
    for i in 2:nx - 1
        U[k + 1, i] = U[k, i] + α * (U[k, i - 1] - 2U[k, i] + U[k, i + 1])
    end
end
fig = Figure(size = (1000, 650)); ax = Axis(fig[1, 1], title = "∂u/∂t = α ∂²u/∂x²", xlabel = "x", ylabel = "tempo")
hm = heatmap!(ax, 1:nx, 1:nt, U', colormap = isdefined(Main, :carbonian) ? carbonian.ramp : :viridis)
Colorbar(fig[1, 2], hm, label = "temperatura")
fig
'''),
('code', '''
# A onda 1D numa superfície: u(x, t) pela equação ∂²u/∂t² = c² ∂²u/∂x² (extremos fixos)
nx, nt = 100, 160; c2 = 0.25
W = zeros(nt, nx); W[1, :] = exp.(-((1:nx) .- 30) .^ 2 ./ 30); W[2, :] = W[1, :]
for k in 2:nt - 1, i in 2:nx - 1
    W[k + 1, i] = 2W[k, i] - W[k - 1, i] + c2 * (W[k, i - 1] - 2W[k, i] + W[k, i + 1])
end
fig = Figure(); ax = Axis3(fig[1, 1], title = "Onda numa corda", xlabel = "x", ylabel = "t", azimuth = 1.3pi)
sf = surface!(ax, 1:nx, 1:nt, W')
Colorbar(fig[1, 2], sf)
fig
'''),
]

if __name__ == '__main__':
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    make(os.path.join(out, 'gallery_julia_tour.ipynb'),
         '# Um passeio pelo Julia\n\nFunções, tipos e despacho múltiplo, matemática (séries, Newton, álgebra linear) e desempenho, cada ideia com seu gráfico em Makie na paleta do Carbonian. Só a biblioteca padrão (LinearAlgebra, Random, Statistics, Printf) além do CairoMakie. Abra com `carbonian-gallery julia-tour`.',
         TOUR)
    make(os.path.join(out, 'gallery_julia_sim.ipynb'),
         '# Simulações em Julia\n\nEquações diferenciais com um Runge–Kutta escrito aqui, Monte Carlo, regressão, caos, autômatos e PDEs (calor e onda). Tudo em Julia puro, sem pacotes além do CairoMakie. Abra com `carbonian-gallery julia-sim`.',
         SIM)
