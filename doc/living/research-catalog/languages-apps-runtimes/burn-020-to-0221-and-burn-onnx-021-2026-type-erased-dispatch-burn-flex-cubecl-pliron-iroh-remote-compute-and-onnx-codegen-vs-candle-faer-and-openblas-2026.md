# Burn (`0.20.0`–`0.22.1`) and `burn-onnx` (`0.21.0`, 2026): Type-Erased Dispatch, `burn-flex`, CubeCL/Pliron, Iroh Remote Compute, and Build-Time ONNX Codegen vs. Candle, `faer`, and OpenBLAS

- **Tier**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 189)
- **Date**: `2026-12-30`
- **Tracking**: `Refs #20785`
- **Related Catalog Entries**:
  - [CubeCL `0.11`–`0.12` and `CubeK` (2025–2026): Multi-Backend GPU Compute JIT & Pliron IR](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
  - [`faer` `0.24.4` vs. OpenBLAS `0.3.33`: Pure-Rust SIMD Linear Algebra & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [OxiBLAS, `faer`, and OpenBLAS Dynamic-Arch on Zen 5 & Apple Silicon (2026)](./oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md)
  - [BLIS `2.1` (Jun 2026) and Rust Numerical Crates (`faer`, `nalgebra`, `rustfft`)](./blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)
  - [Khronos Slang `v2026` vs. WGPU/Naga, CubeCL, and `rust-gpu`](./khronos-slang-2025-2026-v2026-llvm21-ir-backend-libslang-compiler-dll-abi-rename-wgsl-spirv-autodiff-and-vs-wgpu-naga-cubecl-rust-gpu-for-id-and-roc-2026.md)
  - [Android 16 KB Page-Size Enforcement (`2025`–`2027`): NDK r28 & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Starter: Android 17 WebGPU Memory Limiter & UniFFI Coroutines for `id`](./android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter.md)
  - [Binaryen `wasm-opt` `125`–`134a`: Wasm 3.0, FP16 SIMD, and `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
  - [`cargo-bloat`, `cargo-llvm-lines`, `twiggy`, and Min-Sized Rust (2025–2026)](./cargo-bloat-012-cargo-llvm-lines-twiggy-bloaty-and-min-sized-rust-2025-2026-binary-size-and-monomorphization-profiling-for-id-roc-and-launchpad-2026.md)

## Executive Summary

Across three major 2026 releases—**Burn `0.20.0`** (Jan 15), **`0.21.0`** (May 7) + **`burn-onnx 0.21.0`** (May 14), and **`0.22.0` / `0.22.1`** (Oct 6 & Oct 20, 2026, MIT OR Apache-2.0, ~16.5k GitHub stars, Rust `1.95+` MSRV)—Tracel AI redesigned **Burn** from a generic-heavy research prototype into a fast-compiling, multi-backend Rust deep learning and tensor runtime ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/); [Burn 0.21.0 Release](https://tracel.ai/blog/release-0.21.0/); [Burn ONNX 0.21.0 Release](https://tracel.ai/blog/release-burn-onnx-0.21.0/); [Burn 0.22.1 Metrics](https://xerj.org/rust/burn-rust-deep-learning-framework)):

1. **Elimination of `B: Backend` Generics (`6.2×`–`14.7×` Faster Rebuilds)**: Burn `0.22.0` routes operations through `Tensor -> Bridge -> Dispatch -> Backend`, erasing backend type parameters from user models and moving autodiff to runtime device state (`Device::cuda(0)`, `Device::wgpu(...)`, `Device::flex().autodiff()`). Median release rebuild times dropped from **28.42 s -> 4.57 s** (CNN, `6.22×`) and **14.73 s -> 1.00 s** (Transformer, `14.73×`) ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/)).
2. **Backend Consolidation (`burn-flex` + CubeCL/Pliron)**: `burn-flex` (pure-Rust eager CPU backend supporting `std`, `no_std`, and Wasm) replaces `burn-ndarray` (deprecated); `burn-candle` was **removed** and `burn-tch` (LibTorch) **deprecated**. GPU/CPU compute unified on **CubeCL** (migrated to **Pliron IR** + LLVM AMD/NVIDIA GPU targets + **CubeCL Environment** ahead-of-time kernel/autotune deployment caches + adaptive memory pools cutting CNN peak VRAM by **49.2%**) ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/); [Burn 0.21.0 Release](https://tracel.ai/blog/release-0.21.0/)).
3. **Iroh-Powered Remote Compute**: Burn `0.22.0` adopted **Iroh** (`IrohIdentity`, `IrohTransport`, `RemoteServer`, `TokenAuthorizer`, `RemoteHost::iroh`) as its primary remote GPU/compute transport—supporting direct encrypted P2P QUIC with relay fallback, fused graph replay by ID, and direct server-to-server tensor transfers ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/)).
4. **Build-Time ONNX Codegen (`burn-onnx 0.21.0`)**: Split out of the monorepo into `tracel-ai/burn-onnx`, emitting readable Rust + memory-mapped **Burnpack (`.bpk`)** weights with zero runtime protobuf/graph interpreter, backed by an executable CI gate over **1,615 upstream ONNX v1.19.0 tests** (`717 pass`, `472/472` opset 1–24 checks green, 27 real-world model checks including SDXL, Qwen, Kokoro TTS, and Silero VAD) ([Burn ONNX 0.21.0 Release](https://tracel.ai/blog/release-burn-onnx-0.21.0/)).

**Bottom line for `developing-today/code`**: Burn `0.22.1` is now a serious pure-Rust candidate for **edge/on-device ML inference** (`burn-flex` for `no_std`/Wasm/Android CPU; `wgpu` for browser WebGPU/Android Vulkan) and **homelab/Fleet remote GPU offloading over Iroh** (`RemoteServer` + `IrohTransport` aligns directly with `id`/`fleet`'s existing Iroh mesh). For pure classical linear algebra without neural-network autodiff/fusion, keep **`faer` / OpenBLAS**; for minimal Hugging Face GGUF LLM inference, note Burn still lacks first-party GGUF support (`#1187`) and archived `burn-lm` in Sep 2026.

---

## 1. Architecture & 2026 Evolution (`0.20` -> `0.22.1`)

### 1.1 Type-Erased Dispatch & Custom Extensions (`0.21` -> `0.22`)

Historically, Burn parameterized every layer and tensor over `<B: Backend>` / `<B: AutodiffBackend>`, causing severe Rust monomorphization bloat and slow incremental rebuilds. Burn `0.21` introduced `burn-dispatch` (static enum dispatch), and Burn `0.22` completed the API transition:

- **Execution pipeline**: `Tensor<D> -> Bridge -> Dispatch -> Backend`. User structs drop `<B: Backend>` completely; device selection happens at runtime (`Device::cuda(0)`, `Device::wgpu(Default::default())`, `Device::flex()`), and autodiff becomes runtime device state (`device.autodiff()`).
- **Custom kernels (`#[backend_extension]`)**: Authors implement a backend extension trait annotated with `#[backend_extension(Autodiff, Cube, Fusion)]` and `#[fusion(dtype = ..., shape = ...)]` to register custom CubeCL kernels (including backward passes) into the lazy fusion graph without leaking backend generics. Burn's own `burn-linalg` and `burn-signal` crates use this pattern ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/)).
- **Project-level `burn.toml` (`0.21.0`)**: Centralizes fusion beam-search depth (`max_blocks`), CubeCL autotune aggressiveness (`minimal`/`balanced`/`extensive`/`full`), kernel OOB validation (`check_mode = "validate"`), stream concurrency, and per-subsystem logging without recompiling ([Burn 0.21.0 Release](https://tracel.ai/blog/release-0.21.0/)).

### 1.2 Backend Matrix After `0.22.1`

| Backend                                                       | Engine / Runtime                               | Supported Decorators          | Target Niche                                            | Status (`0.22.1`)       |
| :------------------------------------------------------------ | :--------------------------------------------- | :---------------------------- | :------------------------------------------------------ | :---------------------- |
| **CubeCL (`cuda`, `rocm`, `metal`, `vulkan`, `wgpu`, `cpu`)** | JIT via Pliron IR + LLVM / SPIR-V / WGSL / PTX | Autodiff, Fusion, Remote      | High-throughput GPU & SIMD CPU training/inference       | **Primary**             |
| **`burn-flex`**                                               | Pure-Rust eager CPU                            | Autodiff only (no fusion/JIT) | **Wasm, `no_std`, embedded, Android CPU, small models** | **Primary lightweight** |
| **`burn-remote`**                                             | **Iroh P2P QUIC** (primary) / WebSocket        | Fusion graph replay by ID     | Client -> remote GPU server / homelab cluster           | **Active (`0.22`)**     |
| **`burn-ndarray`**                                            | Legacy `ndarray` CPU (`I64` default int)       | Autodiff                      | Legacy migration only                                   | **Deprecated**          |
| **`burn-tch`**                                                | C++ LibTorch FFI                               | Autodiff                      | Legacy migration only ("will be removed")               | **Deprecated**          |
| **`burn-candle`**                                             | Hugging Face Candle bridge                     | —                             | —                                                       | **Removed in `0.22`**   |

_Note_: Burn ships **no default execution backend**—projects must explicitly enable Cargo features per backend, and `Device::default()` selects from compiled-in features rather than probing hardware dynamically ([Burn Deep Dive, Oct 2026](https://blog.redlinesoft.net/posts/burn-rust-deep-learning-framework/)).

### 1.3 `burn-onnx 0.21.0` & Burnpack (`.bpk`) Weights

Split from `burn-import` on Jan 27, 2026 into `tracel-ai/burn-onnx`, the importer runs at **build time** (`build.rs` or `onnx2burn` CLI), lowering ONNX graphs through `onnx-ir` (8 fixed-point simplification passes including scaled-dot-product attention coalescing, permute-reshape collapsing, constant folding, CSE, and DCE) into plain Rust + memory-mapped **Burnpack (`.bpk`)** weights ([Burn ONNX 0.21.0 Release](https://tracel.ai/blog/release-burn-onnx-0.21.0/)):

- **Submodule partitioning**: Graphs >200 nodes are automatically partitioned into `Submodule0..N` structs at low-width cut points—unblocking compilation of Stable Diffusion XL and Depth-Pro.
- **Explicit `LoadStrategy`**: `File` (external `.bpk`, default), `Embedded` (baked into binary for Wasm/`no_std`), `Bytes` (caller-supplied buffer—ideal for `iroh-blobs` or R2 fetched weights), and `None`.
- **External data >2 GB**: Follows ONNX sidecar weight files directly.
- **ONNX Export (`0.22.0`)**: `burn_onnx::export::OnnxExporter` captures a forward pass graph and exports `.onnx`, though operator coverage is still early (vision-validated first) ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/)).

---

## 2. Benchmarks & Verified Performance (`0.21`–`0.22`)

All numbers below are from Tracel's published `0.21.0` and `0.22.0` release benchmarks (vendor-reported, reproducible configs documented in release posts):

| Workload / Metric                         | Before                                  | After                                 | Delta               | Hardware / Notes                                       |
| :---------------------------------------- | :-------------------------------------- | :------------------------------------ | :------------------ | :----------------------------------------------------- |
| **CNN release rebuild (edit layer)**      | `28.42 s` (`0.21`)                      | `4.57 s` (`0.22`)                     | **6.22× faster**    | Median of 3 runs; `train` feature enabled              |
| **Transformer release rebuild**           | `14.73 s` (`0.21`)                      | `1.00 s` (`0.22`)                     | **14.73× faster**   | 6-layer pre-norm transformer, custom loop              |
| **CNN CUDA training step / throughput**   | `37.96 ms` / `6,744 img/s`              | `21.13 ms` / `12,116 img/s`           | **−44.3% / 1.80×**  | FP32 on RTX 4050 Laptop (50 warmup, 500 steps)         |
| **Warmed CNN / Transformer peak VRAM**    | `956` / `3,486 MiB`                     | `486` / `2,868 MiB`                   | **−49.2% / −17.7%** | Adaptive CubeCL memory pools (`0.22`)                  |
| **Fusion launch overhead (16 threads)**   | `733.06 ms` (`0.20.1`)                  | `89.19 ms` (`0.21.0`)                 | **8.2× faster**     | Shape `(1,8,8,8)`, 1024 reps; custom channel handle    |
| **4-GPU CUDA `to_device` / `all_reduce`** | `170.44` / `780.91 ms`                  | `8.03` / `126.18 ms`                  | **21.2× / 6.2×**    | Shape `(128, 512, 2048)` (`0.21.0`)                    |
| **Column-major GEMV `(4096×4096)`**       | LibTorch `171 µs` CUDA / `1.626 ms` CPU | CubeCL `174 µs` CUDA / `1.451 ms` CPU | **Parity / 1.12×**  | **Caveat**: Row-major CPU lags (`2.749` vs `1.692 ms`) |
| **CPU `argtopk(k=1, axis=0)`**            | LibTorch `26.94 ms`                     | CubeCL `645 µs`                       | **41.8× faster**    | **Caveat**: `axis=2, k=10` LibTorch wins `1.36–1.38×`  |

---

## 3. Failure Modes, Caveats & Ecosystem Gaps

1. **QLoRA Training Memory Trap (`0.22.0`)**: Although QLoRA stores frozen base weights quantized, Burn `0.22` still materializes **dense effective weights** when combining base + adapters and retains them for backward when input gradients are needed—meaning peak training VRAM can far exceed packed weights + adapters ([Burn 0.22.0 Release](https://tracel.ai/blog/release-0.22.0/)).
2. **ONNX Compliance Gaps (`burn-onnx 0.21.0`)**: Out of 1,615 official ONNX v1.19.0 backend tests, **717 pass (44%)**, while `179` fail numerical comparison, `215` fail Rust compilation, and `504` are rejected at codegen (`skip-codegen`). ONNX export in `0.22.0` is early-stage and covers only a subset of Burn ops ([Burn ONNX 0.21.0 Release](https://tracel.ai/blog/release-burn-onnx-0.21.0/)).
3. **Checkpoint Format Breakage (`0.22.0`)**: **Burnpack (`.bpk`)** replaced legacy MessagePack, binary, and JSON recorders; old checkpoints cannot be loaded directly by renaming and must be converted via a migration pass.
4. **`burn-flex` vs. `burn-ndarray` Integer DType Shift**: `burn-flex` defaults to `I32` where `burn-ndarray` defaulted to `I64`; code relying on implicit integer widths can silently diverge unless dtypes are explicit.
5. **No First-Party GGUF & `burn-lm` Archived**: GGUF remains an open design issue (`#1187`), and `tracel-ai/burn-lm` was archived on Sep 4, 2026 ahead of Tracel's upcoming embedded/server AI engine ([`burn-lm` Archive](https://github.com/tracel-ai/burn-lm)).
6. **Aggressive Rust MSRV (`1.95+`)**: Burn `0.22.x` tracks very recent stable Rust, which can lag NixOS stable channels unless pinned via a Rust overlay.

**Fact vs. Vendor Claim vs. Speculation**:

- **Verified facts**: `0.22.1` shipped Oct 20, 2026 (Rust 1.95+ MSRV, MIT OR Apache-2.0); `burn-candle` removed, `burn-ndarray` and `burn-tch` deprecated; Burn Remote uses Iroh (`IrohTransport`); `burn-onnx 0.21.0` passes 717/1,615 ONNX v1.19.0 tests and 472/472 opset 1–24 checks; `burn-lm` archived Sep 4, 2026.
- **Vendor claims**: Rebuild speedups (`6.22×–14.73×`), VRAM reductions (`-49.2%`), and CubeCL vs. LibTorch kernel benchmarks are Tracel-authored measurements (with disclosed shapes and hardware, but no independent third-party 2026 benchmark suite yet).
- **Speculation**: Tracel's unannounced embedded Rust AI engine (teased in `0.22.0` "What's Next") may eventually close the LLM/GGUF gap, but production teams should not plan around unreleased timelines.

---

## 4. Comparative Trade-Offs: Burn `0.22.1` vs. Candle vs. `faer` / OpenBLAS

| Dimension               | Burn `0.22.1` + `burn-onnx`                                                   | Hugging Face Candle                                 | `faer` `0.24` / OpenBLAS `0.3.33`                     |
| :---------------------- | :---------------------------------------------------------------------------- | :-------------------------------------------------- | :---------------------------------------------------- |
| **Primary Domain**      | Full DL training + inference + ONNX codegen                                   | Minimalist Rust inference (HF/GGUF-native)          | Pure linear algebra (GEMM, LU/QR/SVD, dense/sparse)   |
| **GPU / Portability**   | CubeCL (CUDA/ROCm/Metal/Vulkan/WebGPU/CPU) + `burn-flex` (`no_std`/Wasm)      | CUDA, Metal, CPU, Wasm (no Vulkan/ROCm/WGPU parity) | CPU SIMD (AVX2/AVX-512/NEON/Wasm128); no GPU          |
| **Model Interop**       | Build-time ONNX -> Rust + `.bpk` + SafeTensors (no GGUF)                      | SafeTensors + **GGUF** (first-class)                | Raw matrices / buffers only                           |
| **Remote Execution**    | **Built-in Iroh P2P QUIC** (`burn-remote`)                                    | None (DIY RPC)                                      | None                                                  |
| **Binary / Build Cost** | Fast incremental rebuilds (`0.22`); CubeCL adds LLVM/JIT footprint if enabled | Smallest ML crate footprint                         | Tiny (`faer` pure Rust) or C/Fortran `.so` (OpenBLAS) |

---

## 5. Cross-Platform, Wasm & Android Implications

- **WebAssembly / Browser (`id` Web, `Launchpad`)**: `burn-flex` compiles cleanly to `wasm32` (and `no_std`) with `LoadStrategy::Bytes` or `Embedded` for small CPU models (e.g., Silero VAD, embeddings), while `wgpu` targets browser WebGPU. **CubeCL Environment** (`0.22.0`) allows pre-warming and shipping compilation/autotune caches alongside Wasm/native apps so users don't pay cold shader-compile penalties.
- **Android (`id` Mobile)**: `burn-flex` + `wgpu` (Vulkan) avoid C++ LibTorch/OpenBLAS `libgfortran` packaging headaches and align cleanly with **Android 16 KB ELF page-size enforcement** when compiled via Rust/NDK r28 (`cargo-ndk`) and bridged via UniFFI. However, mobile GPU shader caches should be pre-warmed or bounded to respect Android 17's WebGPU/Vulkan memory limiter.
- **Nix / Hermetic Builds (`Fleet`)**: Pure-Rust `burn-flex` and `wgpu` (Vulkan/Metal) build hermetically in Nix without C++ LibTorch or Fortran toolchains—just ensure the Nix flake provides Rust `1.95+`.

---

## 6. Concrete Relevance to `developing-today/code`

1. **`id` (Local-First / Mobile / Browser AI Features)**: If `id` adds local embeddings, VAD, or lightweight on-device inference, **`burn-onnx` (`LoadStrategy::Bytes`) + `burn-flex` (CPU/Wasm) / `wgpu` (Vulkan/WebGPU)** gives a single pure-Rust, zero-protobuf-runtime path that can load `.bpk` weights directly from `iroh-blobs`.
2. **`Fleet` & Homelab Threadripper/GPU Nodes**: Burn `0.22.0`'s **Iroh Remote Compute** (`RemoteServer` + `IrohTransport` + `TokenAuthorizer`) is a direct architectural match for offloading heavy inference/training from laptops or Android devices to homelab GPU nodes over the same Iroh QUIC/relay fabric already evaluated for `id` and `fleet`.
3. **Pure Numerical / Scientific Computing & Roc/Zig FFI**: Do **not** replace `faer` or OpenBLAS with Burn for classical BLAS/LAPACK workloads—`faer` has zero ML framework overhead and deterministic microkernels, whereas Burn's CubeCL row-major GEMV still trails specialized BLAS.

---

## 7. Recursive Discovery & Ready-to-File Issue Specs

_GitHub write access is unavailable in this automated run; ready-to-file issue specs are recorded below for transcription._

### Newly Queued Related Items (Lane 3)

- **Hugging Face `candle` (`2025`–`2026`)**: Minimalist Rust ML inference crate with native GGUF/SafeTensors, quantized CUDA/Metal kernels, and Wasm demos vs. Burn `0.22.1`.
- **ONNX Runtime (`ort` Rust crate `2.x`, 2025–2026) & Sonos `tract`**: Dynamic-linking `.so`/`.dll` ABI boundaries, Android 16 KB alignment, and pure-Rust inference trade-offs vs. `burn-onnx` build-time codegen.
- **Burnpack (`.bpk`) vs. SafeTensors vs. GGUF**: Memory-mapped weight container formats, zero-copy alignment, and integrity verification over `iroh-blobs` / Cloudflare R2.

### Ready-to-File Issue Specs (`Refs #20785`)

1. **Research Issue (Epic `#20785`)**: _`research(lane3): Deep dive on Hugging Face candle and ort (ONNX Runtime Rust) vs. Burn 0.22.1 for on-device and GGUF inference`_
   - **Scope**: Compare binary size, Wasm/Android 16 KB packaging, GGUF quantization support, and C++ FFI/DLL boundaries across `candle`, `ort`, `tract`, and `burn-onnx`.
2. **Design & Implementation Issue (`Fleet` / `id`, `Refs #20785`)**: _`design(fleet): Prototype Burn 0.22.1 Iroh RemoteServer on homelab GPU node with TokenAuthorizer and LoadStrategy::Bytes`_
   - **Scope**: Validate running a `burn::server::RemoteServer` over `IrohTransport` on a NixOS GPU node, measuring cold vs. warmed `CubeCL Environment` cache latency and fused graph replay over LAN/relay.

---

## 8. Primary Sources

- [Tracel AI: Burn 0.22.0 — Faster Builds, Easier Extensions, and Smarter Autotuning (Oct 6, 2026)](https://tracel.ai/blog/release-0.22.0/)
- [Tracel AI: Burn 0.21.0 — Up to 8× Lower Framework Overhead, Differentiable Collectives, and `burn-flex` (May 7, 2026)](https://tracel.ai/blog/release-0.21.0/)
- [Tracel AI: Burn ONNX 0.21.0 Release — Dedicated Repo, 1,615-Test Official Gate, and Burnpack (May 14, 2026)](https://tracel.ai/blog/release-burn-onnx-0.21.0/)
- [Tracel AI: Burn 0.20.0 — Unifying CPU & GPU Kernels with CubeCL (Jan 15, 2026)](https://tracel.ai/blog/release-0.20.0/)
- [`tracel-ai/burn` GitHub Repository & Releases](https://github.com/Tracel-AI/burn/releases)
- [`tracel-ai/burn-lm` Archive Notice (Sep 4, 2026)](https://github.com/tracel-ai/burn-lm)
- [RedlineSoft: Burn — A Rust-Native Deep Learning Framework Comes of Age (Oct 9, 2026)](https://blog.redlinesoft.net/posts/burn-rust-deep-learning-framework/)
- [XERJ: Burn `0.22.1` Verified Repository & Crates.io Metrics (Dec 26, 2026)](https://xerj.org/rust/burn-rust-deep-learning-framework)
