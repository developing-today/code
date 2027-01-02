# `rust-gpu` (`spirv-std 0.11`, `cargo-gpu`) & NVIDIA `cuda-oxide` (2025–2026): Rust 2024 GPU Shaders, `spirv-unknown-naga-wgsl`, `SPIR-T`, `glam` CPU/GPU ABI Parity, and Comparison vs. `wgpu`/WGSL, Slang, and CubeCL

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Snapshot Date**: 2027-01-02 (covering `EmbarkStudios/rust-gpu` Oct 2025 archival through Dec 2026 `Rust-GPU/rust-gpu` and NVIDIA `cuda-oxide` / `cutile-rs`)
- **Primary Subjects**: `Rust-GPU/rust-gpu` (`spirv-std 0.11.0`, `cargo-gpu`, `rustc_codegen_spirv`, `SPIR-T`), NVIDIA `cuda-oxide` & `cutile-rs`, `rspirv 0.13.0`, vs. `wgpu 31.0.1` + `naga 31.0.1`, Khronos Slang, and `CubeCL 0.12`

## 1. Executive Summary

Writing GPU shaders and compute kernels directly in Rust split into two distinct tracks in 2025–2026:

1. **Community `Rust-GPU/rust-gpu` (SPIR-V & WGSL Shaders)**: After `EmbarkStudios/rust-gpu` was archived read-only on October 31, 2025 ([EmbarkStudios/rust-gpu Releases](https://github.com/EmbarkStudios/rust-gpu/releases), [Rust wgpu 2026 Analysis](https://rustify.rs/articles/rust-gpu-computing-wgpu-2026)), community maintainers under **`Rust-GPU/rust-gpu`** (MIT OR Apache-2.0) shipped **`spirv-std 0.11.0`** (Oct 13, 2026; active commits through Dec 9, 2026), consolidated **`cargo-gpu`** into `/crates/cargo-gpu` (archiving the standalone `cargo-gpu` repo on Apr 15, 2026), upgraded to **Rust 2024 edition** and `nightly-2026-04-11`, made the **SPIR-T** shader IR mandatory, and added the **`spirv-unknown-naga-wgsl`** target to transpile Rust shaders to WGSL via `naga 29` alongside `vulkan1.3`, `vulkan1.4`, and `spv1.6` ([Rust-GPU Changelog](https://rust-gpu.github.io/changelog), [cargo-gpu Archive Notice](https://github.com/rust-gpu/cargo-gpu), [Are We Learning Yet GPU Map](https://www.arewelearningyet.com/gpu/)).
2. **NVIDIA `cuda-oxide` & `cutile-rs` (CUDA PTX Kernels)**: In May 2026 NVIDIA released **`cuda-oxide 0.1`**—a `rustc` codegen backend compiling thread-level Rust kernels AOT to PTX—followed by its September 8, 2026 SIMT and Tile (`cutile-rs`) track announcement, while explicitly cautioning that neither track is production-ready ([Are We Learning Yet GPU Map](https://www.arewelearningyet.com/gpu/), [cuda-oxide vs cutile-rs Pilot Gate](https://gpusmith.com/articles/en/cuda-oxide-vs-cutile-rs)).

For `developing-today/code` (`id`, `roc-arcade`, `launchpad`, and `fleet`), **`wgpu 31.0.1` + WGSL** (or Khronos Slang) remains the lower-risk production default for cross-platform graphics and browser/Android portability, while `rust-gpu` is a targeted option when strict CPU/GPU Rust type sharing (`glam >= 0.30.8`) outweighs pinned-nightly toolchain churn.

## 2. `Rust-GPU/rust-gpu` Architecture & 2026 Milestones

### 2.1 `rustc_codegen_spirv`, `SPIR-T`, and `cargo-gpu` Decoupling

`rust-gpu` replaces LLVM in `rustc` with `rustc_codegen_spirv`, lowering Rust MIR through the **`SPIR-T`** structured shader IR (now mandatory after `--no-spirt` was removed) into SPIR-V binaries validated by `spirv-val` ([Rust-GPU Changelog](https://rust-gpu.github.io/changelog), [EmbarkStudios Release Notes](https://github.com/EmbarkStudios/rust-gpu/releases)):

- **Stable Host + Pinned Nightly Shader Split (`cargo-gpu`)**: Historically, embedding `spirv-builder` in `build.rs` forced the entire host workspace onto a pinned nightly compiler. Merging **`cargo-gpu`** into `/crates/cargo-gpu` (with `cargo gpu clippy`, `cargo gpu check`, and `-p` package selection) lets host CPU crates compile on **stable Rust** while invoking `nightly-2026-04-11` strictly for shader crates ([Rust-GPU Changelog](https://rust-gpu.github.io/changelog), [cargo-gpu Repo](https://github.com/rust-gpu/cargo-gpu)).
- **2026 Target & Capability Expansion**:
  - `spirv-unknown-naga-wgsl` (`PR#493`) transpiles SPIR-V output to **WGSL** via `naga 29` for `wgpu`/WebGPU pipelines.
  - Added `vulkan1.3`, `vulkan1.4`, and `spv1.6` target triples (`PR#271`), `NonUniform` SPIR-V decorations (`PR#177`), `GL_KHR_shader_subgroup` intrinsics with `ScalarComposite` derive (`PR#14`, `PR#441`), and ray-tracing `Matrix4x3` / `RayQuery::get_intersection_triangle_vertex_positions()` (`PR#391`, `PR#343`).
- **ABI & Soundness Hardening**:
  - **CPU/GPU `glam` Layout Parity (`PR#380`)**: Fixed subtle `Vec3` layout mismatch UB between CPU and GPU by aligning `glam` layouts (`glam >= 0.30.8` required) and migrating APIs to explicit `glam` types (`PR#395`).
  - **`ByteAddressableBuffer` & `spirv-val` Fixes**: Read-only buffer reads (`PR#17`), scalar-pair store fixes (`PR#430`), `read_scalar` error propagation soundness fix (`PR#353`), and `spirv-val v2025.5+` compliance (`PR#512`, `PR#456`, `PR#379`).

## 3. NVIDIA `cuda-oxide` & `cutile-rs` (2026 Pilot Gate)

NVIDIA's `cuda-oxide` plugs into `rustc`'s codegen backend interface to compile Rust AOT to **PTX** with explicit grid, block, warp, and shared-memory control ([cuda-oxide vs cutile-rs Pilot Gate](https://gpusmith.com/articles/en/cuda-oxide-vs-cutile-rs)):

- **Strict Toolchain & Hardware Floor (Anchored Dec 24, 2026)**:
  - **GPU**: Turing (`sm_75`) minimum; defaults to Ampere (`sm_80`).
  - **Driver / Toolkit**: NVIDIA Driver `580+`, CUDA Toolkit `13.0+`, and **Clang 21** headers for binding generation.
  - **Pinned `rustc`**: Requires a **pinned stable `1.99.1`** compiler matching the exact codegen backend ABI.
  - **Host OS**: Linux (`x86_64`, `aarch64`) and Windows (MSVC); **no macOS, Android, or WebGPU/Wasm**.
- **Maturity Status**: NVIDIA explicitly states that neither `cuda-oxide` nor `cutile-rs` is production-ready; adopt only behind a strict reproducibility manifest (`rust-toolchain.toml`, `Cargo.lock --locked`, Compute Sanitizer verification, and fallback CUDA C++ kernel).

## 4. Trade-Offs & Comparison Matrix (Late 2026)

| Dimension                | `rust-gpu` (`spirv-std 0.11`)                         | `wgpu 31.0.1` + WGSL (`naga`)             | Khronos Slang (`v2026`)         | `CubeCL 0.12`                  | NVIDIA `cuda-oxide`                   |
| ------------------------ | ----------------------------------------------------- | ----------------------------------------- | ------------------------------- | ------------------------------ | ------------------------------------- |
| **Authoring Language**   | Rust (`no_std` subset)                                | WGSL                                      | Slang (HLSL-like + autodiff)    | Rust proc-macro DSL            | Rust (SIMT PTX)                       |
| **Compiler Coupling**    | Pinned nightly (`nightly-2026-04-11`) via `cargo-gpu` | Stable Rust (runtime/build WGSL)          | Standalone `libslang` compiler  | Stable Rust (JIT/AOT)          | Pinned stable `1.99.1` + CUDA `13.0+` |
| **Targets**              | Vulkan SPIR-V, WGSL (via `naga 29`)                   | Vulkan, Metal, DX12, WebGPU/Wasm, Android | SPIR-V, WGSL, DXIL, Metal, CUDA | CUDA, Vulkan, ROCm, Metal, CPU | NVIDIA PTX only (`sm_75+`)            |
| **CPU/GPU Type Sharing** | Native Rust (`glam >= 0.30.8`)                        | Manual / `encase` / `bytemuck`            | Reflection / generated structs  | Native Rust crate types        | Native Rust structs                   |
| **2026 Production Risk** | Medium-High (community fork, nightly pin)             | Low (Firefox WebGPU / Bevy default)       | Low-Medium (Khronos backed)     | Medium (pre-1.0 ML focus)      | High (preview, NVIDIA-only)           |

## 5. Failure Modes, Cross-Platform/Wasm/Android & Nix Implications

1. **Toolchain Pinning & Nix Hermeticity**: Both `rust-gpu` (`nightly-2026-04-11`) and `cuda-oxide` (pinned `1.99.1` + CUDA `13.0` + Clang 21) break rolling `rustc` upgrades (`1.100`/`1.101`). In Nix/Flakes, `cargo-gpu` must either pre-compile `.spv`/`.wgsl` artifacts into checked-in/cached build outputs or isolate a separate pinned `rust-overlay` derivation so host crates stay on workspace-standard stable Rust.
2. **Naga Version Skew on Wasm/Android**: `rust-gpu`'s `spirv-unknown-naga-wgsl` target transpiles via **`naga 29`**, while `wgpu` reached **`31.0.1`** in Dec 2026 ([Are We Learning Yet GPU Map](https://www.arewelearningyet.com/gpu/)). For WebGPU/Wasm (`id` web) and Android Vulkan (`id` Android / `roc-arcade`), always run `wgpu`/`naga 31` validation on generated WGSL/SPIR-V in CI to catch unsupported SPIR-V capabilities (e.g., `NonUniform` indexing or subgroup ops missing on mobile Vulkan / WebGPU).
3. **Silent Layout UB & Debugging Friction**: Even with `glam >= 0.30.8` alignment parity, host/shader structs crossing uniform/storage buffers still need explicit `#[repr(C)]` padding checks (`encase` or static size/offset assertions), and SPIR-V debugging remains harder than native WGSL/RenderDoc workflows.

## 6. Concrete Relevance to `id`, `roc-arcade`, `launchpad`, and `fleet`

1. **`roc-arcade` & `id` (`wgpu 31.0.1`)**: Keep **WGSL** as the primary shader format for `roc-arcade` and `id` (desktop, Android, and WebGPU/Wasm) so builds stay 100% on stable Rust + Nix without nightly `rustc_codegen_spirv` breakage. Use `rust-gpu` + `cargo-gpu` only for an opt-in experimental shader crate that emits checked-in WGSL/SPIR-V validated against `naga 31`.
2. **`fleet` & Homelab GPU Compute**: Do not deploy `cuda-oxide` in production yet; track it behind a gated pilot for custom homelab NVIDIA (`sm_80+`) kernels while relying on **CubeCL `0.12`** or **wgpu** for portable Rust compute.

## 7. Related Catalog Entries

- [`wgpu` 25–31 & `wgpu-native` C-ABI: Naga, WGSL, Android Dual-Wasm & FFI Guardrails](./wgpu-25-to-31-and-wgpu-native-c-abi-2025-2026-naga-wgsl-vulkan-metal-dx12-android-dual-wasm-ray-query-and-ffi-guardrails-for-id-roc-and-launchpad-2026.md)
- [Khronos Slang (`v2026`): LLVM 21 IR Backend, `libslang` DLL ABI, WGSL/SPIR-V & Autodiff](./khronos-slang-2025-2026-v2026-llvm21-ir-backend-libslang-compiler-dll-abi-rename-wgsl-spirv-autodiff-and-vs-wgpu-naga-cubecl-rust-gpu-for-id-and-roc-2026.md)
- [CubeCL `0.11`–`0.12` & `cubek`: Rust 2024 Multi-Backend GPU Compute JIT & `pliron` IR](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
- [Burn `0.20`–`0.22.1` & `burn-onnx`: `burn-flex`, CubeCL, `pliron` & Iroh Remote Compute](./burn-020-to-0221-and-burn-onnx-021-2026-type-erased-dispatch-burn-flex-cubecl-pliron-iroh-remote-compute-and-onnx-codegen-vs-candle-faer-and-openblas-2026.md)
- [Mojo `1.0`–`1.1` & MAX `26.6`: Open Compiler, MLIR GPU Kernels & vs. Rust/CubeCL/Zig](./mojo-10-to-11-and-max-266-2026-apache2-open-compiler-qualcomm-acquisition-mlir-gpu-kernels-apple-unified-memory-ornl-sc25-benchmarks-and-vs-rust-cubecl-zig-for-fleet-and-nix-2026.md)
- [Rust `1.101` (Dec 2026) Release Audit: Stabilizations, ABI, Cargo & Migration](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
