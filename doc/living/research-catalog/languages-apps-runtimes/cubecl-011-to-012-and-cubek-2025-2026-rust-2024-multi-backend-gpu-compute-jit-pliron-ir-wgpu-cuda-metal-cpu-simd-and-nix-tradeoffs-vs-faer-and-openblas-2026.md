# CubeCL (0.11–0.12) & CubeK (0.3): Rust 2024 Multi-Backend GPU/CPU Compute JIT (`pliron` IR, `wgpu 30`, CUDA, Metal, CPU SIMD) and Nix/Performance Trade-Offs vs. `faer` & OpenBLAS (2025–2026)

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Verified primary-source dossier (`2026-12-27`)
- **Upstream projects**: [`tracel-ai/cubecl`](https://github.com/tracel-ai/cubecl) (`0.11.0`–`0.11.4`, `0.12.0-pre.2`; dual-licensed `MIT OR Apache-2.0`; Rust 2024), [`tracel-ai/cubek`](https://github.com/tracel-ai/cubek) (`0.3.1`), paired with [`wgpu 30.0.1`](https://docs.rs/crate/cubecl-wgpu/latest) and [`Tracel-AI/burn`](https://github.com/Tracel-AI/burn/releases) (`0.22.1`)
- **Primary relevance**: Evaluating single-source Rust GPU/CPU compute kernels for `fleet`, `id`, and `launchpad` without maintaining separate CUDA/HIP/Metal/WGSL codebases — and deciding when pure-Rust CPU linear algebra ([`faer 0.24.4`](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md), [`colmat 0.3.6`](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)), [`OpenBLAS 0.3.35`](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md), or hand-tuned native backends remain strictly superior.

## 1. Executive Summary

**CubeCL** is Tracel AI's multi-platform compute language and JIT compiler embedded directly in Rust (`#[cube]` procedural macros). Rather than writing separate CUDA, HIP, Metal, Vulkan/SPIR-V, WebGPU/WGSL, and CPU SIMD kernels, developers write one generic Rust kernel that CubeCL expands and JIT-compiles on demand for the active runtime target ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)). Across May–November 2026, CubeCL moved rapidly from `0.10.0` through `0.11.0`–`0.11.4` into `0.12.0-pre.2`, adopted **Rust 2024**, split reusable matmul/attention/reduction kernels out into a dedicated **`cubek`** (`0.3.1`) repository, and tracked **`wgpu 30.0.1`** alongside **`burn 0.22.1`** ([`cubecl` releases](https://github.com/tracel-ai/cubecl/releases), [`cubek` releases](https://github.com/tracel-ai/cubek/releases), [`burn` releases](https://github.com/Tracel-AI/burn/releases)).

For `developing-today/code`, CubeCL is compelling when a workload genuinely needs **portable GPU compute across WebGPU, Vulkan, Metal, and CUDA/ROCm from one Rust crate** (for example, `launchpad` browser/desktop inference or `fleet` heterogeneous GPU worker nodes). However, three concrete 2026 caveats prevent treating CubeCL as a drop-in replacement for CPU BLAS or hand-tuned GPU kernels:

1. **Alpha API churn**: CubeCL explicitly documents itself as **alpha** with breaking changes between minor releases (`0.10` -> `0.11` -> `0.12-pre`) ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)).
2. **Hermetic Nix / air-gapped CI hazard on the CPU target**: The LLVM-backed CPU target fetches a **prebuilt LLVM** during build ([`lib.rs/crates/cubecl-std`](https://lib.rs/crates/cubecl-std)), which breaks network-isolated Nix derivations unless vendored or disabled in favor of pure-Rust SIMD crates.
3. **Production performance vs. hand-written native kernels**: Real-world production users (notably [`rust-dd/stochastic-rs`](https://github.com/rust-dd/stochastic-rs/releases) in November 2026) have removed CubeCL backends when they already maintained native CUDA and Metal kernels, citing slower execution on the same hardware without gaining extra hardware reach.

## 2. 2026 Release Timeline & Ecosystem Split (`cubecl` + `cubek`)

| Date (2026) | Release / Milestone                                   | Key Technical Changes                                                                                     | Primary Source                                                                                                                                                           |
| :---------- | :---------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-05-07  | `cubecl` / `cubecl-wgpu` `0.10.0`                     | Baseline pre-`0.11` multi-backend compute release                                                         | [`docs.rs/crate/cubecl-wgpu/latest`](https://docs.rs/crate/cubecl-wgpu/latest)                                                                                           |
| 2026-07-27  | `cubecl` `0.11.0-pre.1`                               | First `0.11` prerelease cycle                                                                             | [`docs.rs/crate/cubecl-wgpu/latest`](https://docs.rs/crate/cubecl-wgpu/latest)                                                                                           |
| 2026-10-06  | `cubecl` `0.11.0`                                     | Stable `0.11` cut on Rust 2024; `pliron`-based IR compilation pipeline                                    | [`github.com/tracel-ai/cubecl/releases`](https://github.com/tracel-ai/cubecl/releases)                                                                                   |
| 2026-10-20  | `cubecl` `0.11.1`                                     | Documented Wasm startup / constructor initialization overhead (`#1834`)                                   | [`github.com/tracel-ai/cubecl/releases`](https://github.com/tracel-ai/cubecl/releases)                                                                                   |
| 2026-10-21  | `cubecl` `0.11.2`                                     | Patch follow-up in `0.11.x` line                                                                          | [`docs.rs/crate/cubecl-wgpu/latest`](https://docs.rs/crate/cubecl-wgpu/latest)                                                                                           |
| 2026-10-22  | `cubecl` `0.11.3` + `cubek` `0.3.1` + `burn` `0.22.1` | Paired with `wgpu 30.0.1` (`cubecl-wgpu 0.11.3`); matmul, attention, and reductions maintained in `cubek` | [`github.com/tracel-ai/cubek/releases`](https://github.com/tracel-ai/cubek/releases), [`github.com/Tracel-AI/burn/releases`](https://github.com/Tracel-AI/burn/releases) |
| 2026-11-09  | `cubecl` `0.11.4` & `0.12.0-pre.2`                    | Maintenance patch for `0.11` alongside active `0.12` prerelease track                                     | [`docs.rs/crate/cubecl-wgpu/latest`](https://docs.rs/crate/cubecl-wgpu/latest), [`lib.rs/crates/cubecl-std`](https://lib.rs/crates/cubecl-std)                           |

**Why the `cubek` split matters**: Moving high-level compute kernels (matrix multiplication, attention, reductions) out of `tracel-ai/cubecl` into [`tracel-ai/cubek`](https://github.com/tracel-ai/cubek/releases) decouples compiler/IR work (`cubecl`) from kernel algorithm iteration (`cubek`). For downstream consumers, this means compiler bugfixes and backend upgrades (`wgpu 30.0.1`, CUDA/HIP/Metal codegen) no longer have to ship in lockstep with every matmul tiling or attention kernel tweak.

## 3. Architecture & Programming Model

### 3.1 Four-Level Parallelism Hierarchy

CubeCL models compute topology explicitly across four nested scopes so one kernel maps cleanly onto GPU warps/wavefronts and CPU cores ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)):

1. **Unit**: Single execution lane (GPU thread / CPU SIMD lane or thread unit).
2. **Plane**: Lock-step execution group within a cube (maps to CUDA warp, AMD wavefront, Metal SIMD-group, Vulkan subgroup).
3. **Cube**: Workgroup / thread block (`CUBE_POS`, `CUBE_COUNT`) with shared-memory coordination.
4. **Hypercube**: Grid dispatch over cubes. On the CPU backend, units are spread across CPU cores and cubes execute as a loop rather than hardware-scheduled GPU blocks.

### 3.2 `#[cube]`, `comptime!`, Vectorization & Autotuning

Kernels are written as Rust functions annotated with `#[cube(launch)]` (or `#[cube]` for device helpers):

- **`comptime!`**: Evaluates ordinary Rust code at kernel expansion time to bake runtime device properties (plane width, cube dimensions, vectorization factor, feature flags) directly into IR constants. This avoids hardcoding 32-wide NVIDIA warps or 64-wide AMD wavefronts into source code ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)).
- **Type-level vectorization & tensor cores**: CubeCL carries vectorization in its type system (`Line<F>`) and automatically lowers qualifying matrix operations onto hardware tensor cores / cooperative matrices where supported by the target backend ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)).
- **First-run autotuning**: Kernel launch configurations can be benchmarked on the target device at first run and cached for subsequent dispatches, trading cold-start latency for hardware-adapted occupancy.
- **`pliron` IR compiler**: Internally, CubeCL's compiler infrastructure is written in Rust and integrates the **`pliron`** MLIR-inspired IR framework (`cubecl::ir::pliron`), enabling structured IR graph walks and backend-specific lowering passes ([`docs.rs/cubecl/latest/cubecl/ir/pliron`](https://docs.rs/cubecl/latest/cubecl/ir/pliron/graph/walkers/interruptible/mutable/fn.walk_op.html)).

```rust
use cubecl::prelude::*;

#[cube(launch_unchecked)]
fn scale_add<F: Float>(
    x: &Array<Line<F>>,
    y: &Array<Line<F>>,
    out: &mut Array<Line<F>>,
    #[comptime] alpha: f32,
) {
    if ABSOLUTE_POS < out.len() {
        out[ABSOLUTE_POS] = x[ABSOLUTE_POS] * Line::new(F::new(alpha)) + y[ABSOLUTE_POS];
    }
}
```

### 3.3 Feature-Gated Runtime Decoupling

Kernel libraries written on top of CubeCL are designed to enable **zero runtime backend features** in their `Cargo.toml`, leaving the binary or application crate to select one or more concrete runtimes (`features = ["cuda" | "hip" | "metal" | "vulkan" | "webgpu" | "cpu"]`) ([`docs.rs/crate/cubecl/latest`](https://docs.rs/crate/cubecl/latest)). This pattern aligns well with workspace-wide feature unification in Cargo monorepos, provided CPU LLVM is never accidentally pulled into default features.

## 4. Operational Caveats: Nix/Hermetic Builds, WebGPU/Wasm, and Production Drop-Outs

### 4.1 CPU Backend Prebuilt-LLVM Fetch vs. Hermetic Nix Builds

[`lib.rs/crates/cubecl-std`](https://lib.rs/crates/cubecl-std) documents that enabling CubeCL's LLVM-backed CPU target **fetches a prebuilt LLVM** during the build. Inside a strict Nix sandbox (no outbound network during build phase) or an air-gapped CI runner, an implicit build-script download will fail outright or violate reproducibility guarantees.

- **Mitigation for `developing-today/code`**: Do **not** enable `cubecl`'s `cpu` feature in hermetic Nix builds unless the prebuilt LLVM archive is explicitly fetched as a fixed-output derivation (`fetchurl`) and wired via environment override, or built against a pinned nixpkgs LLVM. For CPU-only linear algebra and SIMD workloads, use pure-Rust [`faer 0.24.4`](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md), [`colmat 0.3.6`](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md), or [`pulp`/Google Highway](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md) instead, keeping Nix derivations completely pure and cacheable on our [Cloudflare R2 binary cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md).

### 4.2 WebGPU & Wasm Startup and Readback Hazards

Running `cubecl-wgpu` (`0.11.3` on `wgpu 30.0.1`) in browsers introduces two distinct failure modes that do not appear on native CUDA/Vulkan:

1. **Startup / constructor overhead**: `cubecl 0.11.1` added explicit documentation (`#1834`) covering Wasm startup initialization and constructor overhead — important for latency-sensitive `launchpad` web modules where cold start affects first interaction ([`github.com/tracel-ai/cubecl/releases`](https://github.com/tracel-ai/cubecl/releases)).
2. **Blocking GPU-to-CPU readbacks on the browser main thread**: Because WebGPU buffer mapping is asynchronous in browsers, synchronous readback paths can stall or fail. For example, a December 20, 2026 `burn` issue (`#7031`) reported a blocking readback failure in `one_hot_fill` on Chromium 156 with `wgpu 30.0.1` and `cubecl-wgpu 0.11.3`. Any `launchpad` WebGPU integration must keep readbacks strictly asynchronous (`into_data_async`) or run compute inside a Web Worker.

### 4.3 Real-World Trade-Off: `Burn 0.22.1` vs. `stochastic-rs` (Nov 2026)

Comparing two 2026 production codebases clarifies exactly where CubeCL pays off and where it does not:

- **Where CubeCL wins (`Tracel-AI/burn 0.22.1`)**: A full deep-learning framework needing broad operator coverage (via `cubek 0.3.1`) across CUDA, ROCm/HIP, Metal, Vulkan, WebGPU, and CPU without multiplying maintenance across six hand-written backend languages.
- **Where CubeCL loses (`rust-dd/stochastic-rs`, Nov 22, 2026 RC3)**: The maintainers **removed** their CubeCL backend, explaining in their release notes that _"the portable path duplicated the hand-written CUDA and Metal kernels, was slower than both on the same hardware, and bought no reach that Cuda and Metal do not already have"_ ([`github.com/rust-dd/stochastic-rs/releases`](https://github.com/rust-dd/stochastic-rs/releases)).

## 5. Decision Matrix: CubeCL/CubeK vs. `faer`, `colmat`, `OpenBLAS`, and `Highway`/`pulp`

| Dimension                               | CubeCL `0.11`–`0.12` + CubeK `0.3`                                                    | `faer 0.24.4`                                      | `colmat 0.3.6` + `threadteam`                                    | `OpenBLAS 0.3.35`                                            | Google Highway `1.4` / `pulp`                           |
| :-------------------------------------- | :------------------------------------------------------------------------------------ | :------------------------------------------------- | :--------------------------------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------------ |
| **Primary target**                      | Multi-backend GPU (CUDA/HIP/Metal/Vulkan/WebGPU) + CPU JIT                            | Pure-Rust CPU dense/sparse linear algebra          | Pure-Rust CPU linear algebra w/ caller-owned thread teams        | Native C/ASM CPU BLAS/LAPACK                                 | Portable CPU SIMD intrinsics / microkernels             |
| **Compiler / build chain**              | Rust 2024 + `pliron` IR JIT; **CPU target fetches prebuilt LLVM**                     | Pure Rust (`cargo build`, zero C/LLVM)             | Pure Rust (`cargo build`, zero C/LLVM)                           | C + Fortran/ASM toolchain                                    | C++ (`Highway`) or Pure Rust (`pulp`)                   |
| **Hermetic Nix / Wasm friendliness**    | Medium on GPU (`wgpu`); **Low on CPU target** (LLVM fetch); Wasm needs async readback | **High** (100% pure Rust, Wasm-ready)              | **High** (pure Rust, predictable threading)                      | Medium (native cross-compile, no Wasm)                       | **High** (`pulp` pure Rust) / Medium (`Highway` C++)    |
| **API stability (late 2026)**           | **Alpha** (breaking changes between minor versions)                                   | Stable `0.24.x` ecosystem                          | Active `0.3.x`                                                   | Mature C ABI                                                 | Mature (`1.4.0`)                                        |
| **Best fit in `developing-today/code`** | Cross-vendor GPU compute (`fleet` heterogeneous GPU jobs, `launchpad` WebGPU compute) | Default CPU matrix ops in `id`/`fleet`/`launchpad` | Latency-sensitive CPU services needing caller-owned thread pools | Peak native C/FFI server BLAS where C ABI is already present | Custom non-BLAS SIMD kernels (hashing, codecs, parsing) |

## 6. Architectural Recommendations for `developing-today/code`

1. **Adopt CubeCL only for genuinely cross-vendor GPU compute**: If a `fleet` worker or `launchpad` feature needs to run the same custom compute kernel on NVIDIA (CUDA), Apple Silicon (Metal), AMD/Linux (Vulkan/HIP), and browsers (WebGPU), isolate the kernels in a feature-free `*-kernels` crate using `#[cube]` and select `cubecl-wgpu` / `cubecl-cuda` / `cubecl-metal` only in the top-level binary.
2. **Keep CPU linear algebra on `faer` / `colmat` (never CubeCL's CPU backend by default)**: Avoid CubeCL's prebuilt-LLVM CPU download in Nix CI and keep CPU compute fast, deterministic, and hermetic. If JIT compilation for CPU codegen is ever needed in our stack, compare against [Cranelift `0.138`](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md) rather than pulling a second LLVM toolchain.
3. **Skip CubeCL when only CUDA + Metal matter and peak throughput is decisive**: Following the `stochastic-rs` lesson, if a workload targets only two native GPU backends and already requires hardware-tuned kernels, native CUDA/Metal (or plain `wgpu` WGSL shaders for lightweight graphics/compute) avoids CubeCL's alpha churn, autotune cold-start cost, and abstraction overhead.
4. **Enforce async readback discipline on WebGPU**: Any browser-facing `cubecl-wgpu` path must treat GPU->CPU transfers as strictly asynchronous and benchmark Wasm startup overhead (`#1834`) before shipping to `launchpad`.

## 7. Related Catalog Entries

- [`faer 0.24.4` vs. `OpenBLAS 0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [`colmat 0.3.6` & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams & LAPACK 3.12 Validation vs. `faer` and OpenBLAS](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [`OpenBLAS 0.3.34` to `0.3.35` (2026): Zen 5, Apple M `ssyrk`, and LLVM AVX-512 Refresh](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
- [Google Highway `1.4.0`: SVE, I8MM, AVX10.2, NUMA Topology, and Rust `pulp` (2026)](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md)
- [Cranelift `0.138`: Aegraph, ISLE, VeriISLE CI, and Winch vs. LLVM for Rust, Roc, and Wasmtime (2026)](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [Nix, Lix, and Cloudflare R2 Binary Cache (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
