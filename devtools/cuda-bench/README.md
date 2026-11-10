# cuda-bench

CUDA from Rust on a Carbonian machine: a small benchmark of what the GPU gives over the CPU, written with
[cudarc](https://crates.io/crates/cudarc) 0.19 (kernels compiled at run time by NVRTC, cuBLAS for the matrix product,
CUDA libraries opened at run time with `dynamic-loading`).

It times, on the GPU and on the CPU (1 thread and all of them): saxpy on 64M floats, a Mandelbrot set, and a 2048x2048
matrix product (a tiled kernel and cuBLAS; the two results are compared).

    PATH=/usr/local/cuda/bin:$PATH RUSTUP_TOOLCHAIN=1.99.1 cargo build --release
    ./target/release/cuda-bench

Needs the NVIDIA driver and a CUDA toolkit (the Cargo feature `cuda-12090` matches the Dell's CUDA 12.9; the G15 has 13.4:
change the feature to the toolkit's).

Measured (02/11/2026, kernel 7.3.1-carbonian, same on 6.12):

| | Dell (GTX 1050 Ti, CUDA 12.9) | G15 (RTX 3050 Laptop, CUDA 13.4) |
|---|---|---|
| saxpy 64M, GPU kernel | 99.8 GB/s | 160 GB/s |
| Mandelbrot | 72.3 G iter/s (2048²) | 351 G iter/s (4096²) |
| matmul 2048, tiled | 347 GFLOP/s | 772 GFLOP/s |
| matmul 2048, cuBLAS | 2160 GFLOP/s | 5743 GFLOP/s |
