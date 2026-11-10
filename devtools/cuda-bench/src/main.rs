//! CUDA from Rust on the Dell (GTX 1050 Ti, sm_61): cudarc, kernels compiled at run time (NVRTC), cuBLAS; CPU with 1 thread and all.
use cudarc::cublas::{sys::cublasOperation_t, CudaBlas, Gemm, GemmConfig};
use cudarc::driver::{CudaContext, LaunchConfig, PushKernelArg};
use cudarc::nvrtc::compile_ptx;
use std::time::Instant;

const SRC: &str = r#"
extern "C" __global__ void saxpy(float a, const float* x, float* y, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = a * x[i] + y[i];
}
extern "C" __global__ void mandel(int* out, int n, int maxit) {
    int px = blockIdx.x * blockDim.x + threadIdx.x, py = blockIdx.y * blockDim.y + threadIdx.y;
    if (px >= n || py >= n) return;
    float cr = -2.0f + 3.0f * px / n, ci = -1.5f + 3.0f * py / n, zr = 0, zi = 0;
    int it = 0;
    while (it < maxit && zr * zr + zi * zi <= 4.0f) { float t = zr * zr - zi * zi + cr; zi = 2 * zr * zi + ci; zr = t; it++; }
    out[py * n + px] = it;
}
#define T 16
extern "C" __global__ void matmul(const float* A, const float* B, float* C, int n) {
    __shared__ float As[T][T], Bs[T][T];
    int row = blockIdx.y * T + threadIdx.y, col = blockIdx.x * T + threadIdx.x;
    float acc = 0;
    for (int k = 0; k < n; k += T) {
        As[threadIdx.y][threadIdx.x] = A[row * n + k + threadIdx.x];
        Bs[threadIdx.y][threadIdx.x] = B[(k + threadIdx.y) * n + col];
        __syncthreads();
        for (int j = 0; j < T; j++) acc += As[threadIdx.y][j] * Bs[j][threadIdx.x];
        __syncthreads();
    }
    C[row * n + col] = acc;
}
"#;

fn best<F: FnMut()>(runs: usize, mut f: F) -> f64 {
    (0..runs).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min)
}

fn par<F: Fn(usize, usize) + Sync>(threads: usize, f: F) {
    std::thread::scope(|s| { for t in 0..threads { let f = &f; s.spawn(move || f(t, threads)); } });
}

fn mandel_cpu(out: &mut [i32], n: usize, maxit: i32, t: usize, th: usize) {
    for py in (t..n).step_by(th) {
        for px in 0..n {
            let (cr, ci) = (-2.0 + 3.0 * px as f32 / n as f32, -1.5 + 3.0 * py as f32 / n as f32);
            let (mut zr, mut zi, mut it) = (0f32, 0f32, 0);
            while it < maxit && zr * zr + zi * zi <= 4.0 { let tt = zr * zr - zi * zi + cr; zi = 2.0 * zr * zi + ci; zr = tt; it += 1; }
            out[py * n + px] = it;
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = CudaContext::new(0)?;
    let stream = ctx.default_stream();
    println!("GPU: {} (sm_{}{})", ctx.name()?, ctx.attribute(cudarc::driver::sys::CUdevice_attribute::CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR)?, ctx.attribute(cudarc::driver::sys::CUdevice_attribute::CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR)?);
    let threads = std::thread::available_parallelism()?.get();
    let m = ctx.load_module(compile_ptx(SRC)?)?;
    let (saxpy, mandel, matmul) = (m.load_function("saxpy")?, m.load_function("mandel")?, m.load_function("matmul")?);

    // saxpy 64M: bytes moved = 3 * 4 * n
    let n = 64usize << 20;
    let (two, n_i) = (2.0f32, (64usize << 20) as i32);
    let x: Vec<f32> = (0..n).map(|i| (i % 7) as f32).collect();
    let mut y: Vec<f32> = vec![1.0; n];
    let gb = 12.0 * n as f64 / 1e9;
    let t1 = best(3, || { for i in 0..n { y[i] = 2.0 * x[i] + y[i]; } });
    let tn = best(3, || { let p = y.as_mut_ptr() as usize; par(threads, |t, th| { let y = p as *mut f32; for i in (t * n / th)..((t + 1) * n / th) { unsafe { *y.add(i) = 2.0 * x[i] + *y.add(i); } } }); });
    let (dx, mut dy) = (stream.memcpy_stod(&x)?, stream.memcpy_stod(&vec![1.0f32; n])?);
    let cfg = LaunchConfig::for_num_elems(n as u32);
    let tk = best(5, || { let mut b = stream.launch_builder(&saxpy); b.arg(&two).arg(&dx).arg(&mut dy).arg(&n_i); unsafe { b.launch(cfg).unwrap(); } stream.synchronize().unwrap(); });
    let tc = best(3, || { let a = stream.memcpy_stod(&x).unwrap(); let mut b = stream.memcpy_stod(&vec![1.0f32; n]).unwrap(); let mut l = stream.launch_builder(&saxpy); l.arg(&two).arg(&a).arg(&mut b).arg(&n_i); unsafe { l.launch(cfg).unwrap(); } let _ = stream.memcpy_dtov(&b).unwrap(); });
    println!("saxpy 64M   CPU 1 thread {:6.1} GB/s | CPU {} threads {:6.1} GB/s | GPU kernel {:6.1} GB/s | GPU with copies {:6.0} ms (CPU {} threads {:.0} ms)", gb / t1, threads, gb / tn, gb / tk, tc * 1e3, threads, tn * 1e3);
    drop((dx, dy));

    // mandelbrot 2048^2 (the 4096^2 of the G15 would take the 1050 Ti too long on one CPU thread): iterations counted by the kernel's own output
    let (nm, maxit) = (2048usize, 256);
    let nm_i = nm as i32;
    let mut out = vec![0i32; nm * nm];
    let t1 = best(1, || mandel_cpu(&mut out, nm, maxit, 0, 1));
    let iters: f64 = out.iter().map(|&v| v as f64).sum();
    let tn = best(2, || { let p = out.as_mut_ptr() as usize; par(threads, |t, th| { let o = unsafe { std::slice::from_raw_parts_mut(p as *mut i32, nm * nm) }; mandel_cpu(o, nm, maxit, t, th); }); });
    let mut dout = stream.alloc_zeros::<i32>(nm * nm)?;
    let mc = LaunchConfig { grid_dim: ((nm as u32 + 15) / 16, (nm as u32 + 15) / 16, 1), block_dim: (16, 16, 1), shared_mem_bytes: 0 };
    let tk = best(5, || { let mut b = stream.launch_builder(&mandel); b.arg(&mut dout).arg(&nm_i).arg(&maxit); unsafe { b.launch(mc).unwrap(); } stream.synchronize().unwrap(); });
    println!("mandelbrot {nm}^2  CPU 1 thread {:6.2} G iter/s | CPU {} threads {:6.2} | GPU {:7.2} G iter/s  ({:.0}x the {} threads)", iters / t1 / 1e9, threads, iters / tn / 1e9, iters / tk / 1e9, tn / tk, threads);

    // matmul 2048: tiled kernel, cuBLAS, CPU 1 thread (blocked) and all threads
    let nn = 2048usize;
    let nn_i = nn as i32;
    let a: Vec<f32> = (0..nn * nn).map(|i| ((i * 31) % 17) as f32 * 0.1).collect();
    let bm: Vec<f32> = (0..nn * nn).map(|i| ((i * 17) % 13) as f32 * 0.1).collect();
    let flops = 2.0 * (nn as f64).powi(3);
    let mut c = vec![0f32; nn * nn];
    let mm = |c: &mut [f32], rows: std::ops::Range<usize>| { for i in rows { for k in 0..nn { let aik = a[i * nn + k]; let (crow, brow) = (&mut c[i * nn..(i + 1) * nn], &bm[k * nn..(k + 1) * nn]); for j in 0..nn { crow[j] += aik * brow[j]; } } } };
    let t1 = best(1, || { c.fill(0.0); mm(&mut c, 0..nn); });
    let tn = best(2, || { c.fill(0.0); let p = c.as_mut_ptr() as usize; par(threads, |t, th| { let cs = unsafe { std::slice::from_raw_parts_mut(p as *mut f32, nn * nn) }; mm(cs, (t * nn / th)..((t + 1) * nn / th)); }); });
    let (da, db, mut dc) = (stream.memcpy_stod(&a)?, stream.memcpy_stod(&bm)?, stream.alloc_zeros::<f32>(nn * nn)?);
    let gc = LaunchConfig { grid_dim: ((nn / 16) as u32, (nn / 16) as u32, 1), block_dim: (16, 16, 1), shared_mem_bytes: 0 };
    let tk = best(5, || { let mut b = stream.launch_builder(&matmul); b.arg(&da).arg(&db).arg(&mut dc).arg(&nn_i); unsafe { b.launch(gc).unwrap(); } stream.synchronize().unwrap(); });
    let blas = CudaBlas::new(stream.clone())?;
    let mut dc2 = stream.alloc_zeros::<f32>(nn * nn)?;
    let tb = best(5, || { unsafe { blas.gemm(GemmConfig { transa: cublasOperation_t::CUBLAS_OP_N, transb: cublasOperation_t::CUBLAS_OP_N, m: nn as i32, n: nn as i32, k: nn as i32, alpha: 1.0f32, lda: nn as i32, ldb: nn as i32, beta: 0.0f32, ldc: nn as i32 }, &db, &da, &mut dc2).unwrap(); } stream.synchronize().unwrap(); });
    let (h1, h2) = (stream.memcpy_dtov(&dc)?, stream.memcpy_dtov(&dc2)?);
    let err = h1.iter().zip(&h2).map(|(p, q)| (p - q).abs()).fold(0f32, f32::max);
    println!("matmul {nn}   CPU 1 thread {:6.1} GFLOP/s | CPU {} threads {:6.1} | GPU tiled {:6.0} | GPU cuBLAS {:6.0} GFLOP/s  (tiled vs cuBLAS max diff {:.3})", flops / t1 / 1e9, threads, flops / tn / 1e9, flops / tk / 1e9, flops / tb / 1e9, err);
    Ok(())
}
