# carbonian-sixel

The sixel core of `carbonian_sixel.py` in Rust: the same quantiser (the colours that cover a share of the
picture kept exact, so a plot's background and the palette's colours stay the terminal's own; the rest
median-cut) and the same encoder (carbonian-map's), with the same output byte for byte.

```
carbonian-sixel --rgb WIDTHxHEIGHT [--colors N] [--pin-share F] < pixels
carbonian-sixel [--colors N] [--pin-share F] FILE.ppm...
```

`carbonian_sixel.to_sixel()` uses it when it is on the PATH (or `/usr/lib/carbonian/carbonian-sixel`) and
falls back to the Python otherwise; `CARBONIAN_SIXEL=python` keeps the Python one. The callers are
nbreport.py (the notebooks' figures), the matplotlib backend and carbonian-view (still pictures; the 3D
turning keeps its palette between frames and stays in Python).

## Why

Measured on the G15 (i7-13650HX), 30/10/2026: a 1500x950 figure takes 101 ms in the Python in-process and
13 ms here, the spawn and the pipe included (900x570: 66 and 9 ms). Before, nbreport.py started a new
python3 per figure, which imported matplotlib: 300-480 ms each. The ggplot gallery (36 figures) went from
15.5 s to 8.3 s with the Python in-process and to 6.4 s with this; the 3D one from 8.7 s to 4.7 and 3.0 s.
What is left is R (3.3 s for the ggplot gallery), the kernel's start and the LANCZOS fit to the pane.

## Building and testing

No dependencies: nothing to vendor, every port builds it with the toolchain alone (Rust 1.99.1, edition
2024, the repository's `rust-toolchain.toml`; a member of its Cargo workspace).

```
cargo build --release --locked
cargo clippy --release --all-targets          # clean
python3 tests/differential.py ../../target/release/carbonian-sixel NOTEBOOK.ipynb...
```

The differential test holds it to the Python (`branding/carbonian-notebook/usr/lib/carbonian/notebook/
carbonian_sixel.py`, the reference): the figures saved in the notebooks given (run them with
`carbonian-nb --save` first), each at its size and fitted as nbreport.py does, noise with thousands of
colours, flat colours, gradients and odd sizes, with 256 and 16 colours. 30/10: 262 of 262 identical (the
ggplot and 3D galleries). The Python's `np.argsort` of the colour counts is stable since this crate came, so
the palette no longer depends on how NumPy breaks ties.

Not packaged yet: it needs an architecture-dependent package built by the factory (its Rust toolchain is
asked of the PC). Until then it is installed by hand: `sudo install -m755 ../../target/release/carbonian-sixel
/usr/local/bin/`.
