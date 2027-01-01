# IREE (`3.12` – `3.14`, 2025–2026): MLIR AOT Compiler & Runtime, Rewritten Vulkan HAL, Data Tiling, Reproducible `.vmfb` Builds, Wasm SIMD128 & Comparison vs. ONNX Runtime, CubeCL, and OpenBLAS for `id`, Android, `fleet`, and Nix

- **Slug**: `iree-312-to-314-2025-2026-mlir-aot-compiler-hal-vulkan-rewrite-data-tiling-reproducible-vmfb-wasm-simd128-and-vs-onnx-runtime-cubecl-openblas-for-id-android-fleet-and-nix-2026`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Completed (`r2` deep dive, `2026-12-30`)
- **Next Refresh**: `2027-06-30`
- **Related Epic / Issue**: `Refs #20785`
- **Related Catalog Articles**:
  - [`faer` 0.24.4 vs. OpenBLAS 0.3.33 Pure-Rust SIMD & Hermetic Nix/Wasm](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [BLIS 2.1 Plugins, Control Trees & Rust Numerical Crates](./blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)
  - [CubeCL 0.11–0.12 & `cubek` Rust Multi-Backend GPU Compute](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
  - [Burn 0.20–0.22.1 & `burn-onnx` vs. Candle, `faer` & OpenBLAS](./burn-020-to-0221-and-burn-onnx-021-2026-type-erased-dispatch-burn-flex-cubecl-pliron-iroh-remote-compute-and-onnx-codegen-vs-candle-faer-and-openblas-2026.md)
  - [LIBXSMM 2.0 TPP JIT Small GEMM & MLIR vs. OpenBLAS/BLIS/`faer`](./libxsmm-20-tpp-2025-2026-jit-small-gemm-avx512-amx-arm64-sme-tpp-mlir-wx-abi-and-vs-openblas-0334-blis-21-and-faer-for-fleet-and-nix-2026.md)
  - [OpenBLAS 0.3.30–0.3.33 Wasm128, SME, `bfloat16` & Dynamic Arch](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
  - [Khronos Slang v2026 LLVM 21 IR, WGSL/SPIR-V & Autodiff](./khronos-slang-2025-2026-v2026-llvm21-ir-backend-libslang-compiler-dll-abi-rename-wgsl-spirv-autodiff-and-vs-wgpu-naga-cubecl-rust-gpu-for-id-and-roc-2026.md)
  - [Android NDK r28–r29 & `cargo-ndk` 16 KB Enforcement](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [Kotlin Multik 0.4.0 Android 16 KB OpenBLAS AAR vs. `faer` + UniFFI](./kotlin-multik-040-dec-2026-android-16kb-openblas-aar-lapack-without-libgfortran-jni-threadpool-and-150x-keengine-vs-faer-uniffi-2026.md)

## Executive Summary

**IREE (Intermediate Representation Execution Environment)** ([iree.dev](https://iree.dev/), [`iree-org/iree`](https://github.com/iree-org/iree)) is an **Apache-2.0 (with LLVM Exceptions)**, MLIR-based ahead-of-time (AOT) compiler and runtime hosted as a sandbox project under the LF AI & Data Foundation (since May 2024). Rather than wrapping heavyweight vendor BLAS/cuBLAS libraries at runtime, IREE compiles **both scheduling logic and dense compute kernels** from PyTorch, JAX, ONNX, TensorFlow, or StableHLO into a single portable VM FlatBuffer (`.vmfb`) paired with a tiny C runtime (scaling down to **~30 KB** on bare-metal embedded targets) ([IREE docs](https://iree.dev/)).

Across late 2026 (**IREE `3.12` through `3.14`, released November 16, 2026**), IREE crossed several milestones directly relevant to `developing-today/code`: a **rewritten Vulkan HAL driver** and experimental AMD HSA HAL (`3.12`), **reproducible `.vmfb` build outputs with provenance attestations**, **`i4`/`i2` packed quantized weights**, **experimental early data tiling (`--iree-opt-experimental-early-data-tiling`)**, **MoE `group_matmul`/`group_mmt4d` ops**, **packed `f32` layouts for Wasm SIMD128**, and commercial silicon launches (Google's open-source **Coral NPU compiler v1.0** and Synaptics **Astra SR200** in October 2026) ([IREE Blog, Nov 2026](https://iree.dev/blog/)). For `id`, Android, `fleet`, and Nix, IREE is the strongest AOT compiler-driven option when you want **zero-copy Vulkan/CPU/NPU ML or tensor execution with a small C ABI and reproducible artifacts**, whereas `faer`/BLIS/OpenBLAS remain superior for general-purpose dynamic linear algebra and `CubeCL`/`Burn` offer tighter pure-Rust ergonomics.

## History, Governance & 2025–2026 Milestones

- **Governance & Licensing**: Originally incubated at Google, IREE joined the **LF AI & Data Foundation** as a sandbox project on May 23, 2024, governed by an open Technical Steering Committee (TSC chair Maximilian Bartel outlined late-2026 priorities around first-party StableHLO, NPU backend bring-up, and end-to-end LLM runtime examples) ([IREE Blog](https://iree.dev/blog/)). Licensed under **Apache-2.0 with LLVM Exceptions** ([`iree-org/iree`](https://github.com/iree-org/iree)).
- **Datacenter & Edge Validation (2025–2026)**:
  - **April 2, 2025**: AMD submitted an IREE-based Stable Diffusion XL (SDXL) implementation to the MLPerf benchmark suite ([IREE docs](https://iree.dev/)).
  - **October 2026**: Google open-sourced its 32-bit RISC-V **Coral NPU** RTL and **IREE/MLIR compiler v1.0** under Apache-2.0, and Synaptics launched **Astra SR200** edge processors powered by the IREE compiler and runtime ([IREE Blog](https://iree.dev/blog/), [RISC-V open-source chips roundup](https://www.reddit.com/r/RISCV/comments/1yx6vq6/opensource_chips_in_2026_what_ships_in_real/)).
  - **IREE `3.12` (2026)**: Shipped a **rewritten Vulkan HAL driver** and an experimental **AMD HSA HAL** ([IREE Blog](https://iree.dev/blog/)).
  - **IREE `3.14` (Nov 16, 2026, 109 PRs since `3.13`)**: Shipped `i4`/`i2` packed quantized weights, integer-math quantized convolutions, `--iree-opt-experimental-early-data-tiling`, `LinalgExt` `group_matmul` and `group_mmt4d` (matching PyTorch `grouped_mm` for MoE), RISC-V RVV `f16`/`bf16` matmul, **packed `f32` layouts for Wasm SIMD128**, **reproducible `.vmfb` outputs** + release-candidate provenance attestations, and a Tracy `0.15` upgrade (with a breaking operand change in `iree_linalg_ext.sort`) ([IREE Blog, Nov 2026](https://iree.dev/blog/)).

## Architecture & Compilation Pipeline

IREE's core insight is **holistic AOT lowering**: instead of dispatching opaque per-op library calls from a Python/C++ interpreter loop, IREE lowers both control/dataflow scheduling and compute kernels together through MLIR dialects:

1. **Frontend Import**: Models enter via **StableHLO**, PyTorch, JAX, ONNX, or TensorFlow/TFLite ([IREE docs](https://iree.dev/)).
2. **Global Optimization & Data Tiling**: Fuses elementwise/reduction ops, packs quantized constants (`i4`/`i2`), and—with early data tiling—transforms tensor layouts into cache- and register-friendly tiled formats (e.g., `mmt4d`) to eliminate runtime repacking overhead (presented at AsiaLLVM June 2025: _Data-Tiling in IREE_, [`iree-org/iree`](https://github.com/iree-org/iree)).
3. **HAL (Hardware Abstraction Layer) & Zero-Copy Contract**: Lowers scheduling into explicit asynchronous command buffers, fences, and buffer views across CPU (static/dynamic native ELF/Mach-O/PE or embedded microkernels), **Vulkan (SPIR-V)**, CUDA/ROCm/HSA, Metal, and custom NPUs. As noted in August 2026 edge-inference architecture analyses, IREE's HAL enforces a **zero-copy buffer-identity contract** across CPU/GPU/NPU boundaries ([Edge Inference Engine analysis, Aug 2026](https://allenkuo.medium.com/edge-inference-engine-one-native-api-across-cpu-gpu-npu-and-risc-v-8e4166d1816f)).
4. **Runtime & C ABI**: Compiled artifacts ship as `.vmfb` (VM FlatBuffer) modules executed by a lightweight, embeddable **C runtime** (down to ~30 KB on bare metal, or multi-threaded on Linux/Android/macOS/Windows) with built-in **Tracy** (`0.15` in `3.14`) profiling hooks ([IREE docs](https://iree.dev/)).

## Design Trade-Offs, Failure Modes & Open Challenges

1. **Sub-Byte & Tiled Encoding Mismatches Across Compiler Boundaries**: In November 2026, IREE published a formal **encoding-aware tensor storage proposal** addressing bugs where producers, transforms, and consumers disagree on how logical values map to stored bits—especially for sub-byte types (`i4`) and tiled/padded layouts. The proposal requires explicit bit-accurate contracts and a proof before any byte-level copy, falling back to device execution otherwise ([IREE Blog, Nov 2026](https://iree.dev/blog/)).
2. **AOT Compilation Complexity & LLVM/MLIR Toolchain Weight**: While the _runtime_ is tiny, building `iree-compile` from source pulls in a full LLVM/MLIR tree—heavy for Nix/CI caches unless consuming upstream release/nightly `iree-base-compiler` binaries or caching LLVM cleanly on Cloudflare R2.
3. **Ease-of-Use vs. Runtime Flexibility**: Third-party 2026 edge-runtime comparisons rank ONNX Runtime (86/100) and LiteRT (80/100) slightly ahead of IREE (78/100) on out-of-the-box ease of use and turnkey execution providers, whereas IREE shines when ahead-of-time fusion, custom NPU/Vulkan dispatch, and minimal runtime footprint matter most ([Edge & Mobile Inference Runtimes, 2026](https://faun.dev/toolbox/compare-edge-and-mobile-inference-runtimes/)).
4. **Experimental WebAssembly Target**: Although `3.14` added packed `f32` layouts for Wasm SIMD128, IREE's official support matrix still labels **WebAssembly as experimental** ([IREE docs](https://iree.dev/)).

## Comparison vs. ONNX Runtime, CubeCL/Burn & OpenBLAS/BLIS/`faer`

| Dimension              | IREE (`3.14`)                                                  | ONNX Runtime                               | CubeCL / Burn (`0.22`)                       | OpenBLAS / BLIS / `faer`                     |
| :--------------------- | :------------------------------------------------------------- | :----------------------------------------- | :------------------------------------------- | :------------------------------------------- |
| **Core Model**         | MLIR AOT compiler + tiny C runtime (`.vmfb`)                   | Graph runtime + vendor Execution Providers | Pure-Rust JIT GPU/CPU compute + DL framework | Hand-tuned BLAS/LAPACK kernels               |
| **Runtime Footprint**  | **~30 KB** (bare-metal) to few MB (full HAL)                   | Tens to hundreds of MB (with EPs)          | Small Rust binary (no C++ runtime)           | Small–medium native lib / pure Rust (`faer`) |
| **GPU / Vulkan / NPU** | **First-class** (rewritten Vulkan HAL, HSA, Coral NPU, SPIR-V) | Vendor EPs (CUDA, TensorRT, QNN, CoreML)   | `wgpu`, CUDA, Metal, CPU SIMD                | CPU only                                     |
| **Reproducibility**    | **Reproducible `.vmfb`** + provenance (`3.14`)                 | Model file static; EP behavior varies      | Deterministic Rust/Nix builds                | Hermetic Nix builds (`faer` best)            |
| **Rust / Zig FFI**     | Clean C API (`iree/runtime/api.h`)                             | C API (`ort` crate)                        | Native Rust (zero FFI)                       | C ABI (OpenBLAS/BLIS) / Native Rust (`faer`) |
| **License**            | Apache-2.0 w/ LLVM Exceptions                                  | MIT                                        | MIT / Apache-2.0                             | BSD-3 (OpenBLAS/BLIS) / MIT (`faer`)         |

## Cross-Platform, Wasm & Android Implications

- **Android (ARM64 + Vulkan + 16 KB Pages)**: IREE targets Android natively via both CPU (NEON/SME) and its **rewritten Vulkan SPIR-V HAL** (`3.12+`), avoiding multi-hundred-MB vendor SDKs and allowing Rust/Kotlin apps (like `id`) to call a thin C runtime over JNI/UniFFI while keeping `.vmfb` model payloads out of the APK or downloaded lazily.
- **WebAssembly (`Wasm SIMD128`)**: With `3.14`'s packed `f32` SIMD128 layouts, CPU-targeted `.vmfb` modules can execute in browser/Wasmtime sandboxes, though WebAssembly remains officially experimental and lacks the turnkey WebGPU maturity of ONNX Runtime Web or `wgpu`/CubeCL.
- **Nix & Cloudflare R2**: `3.14`'s **reproducible `.vmfb` outputs** mean compiled inference/compute artifacts can be built as deterministic Nix derivations, content-addressed, and cached on Cloudflare R2 alongside `developing-today/code` binaries.

## Relevance to `developing-today/code` (`id`, Android, `fleet`, `Launchpad`, Nix)

1. **`id` On-Device Android Inference**: For on-device embeddings, OCR, or lightweight vision/audio models inside `id` on Android, IREE `3.14+` with the rewritten Vulkan HAL + `i4` quantized weights delivers a much smaller binary footprint than ONNX Runtime + vendor EPs while staying strictly Apache-2.0.
2. **Hermetic Nix Model Compilation Pipeline**: Use IREE `3.14`'s reproducible `.vmfb` compilation inside a pinned Nix derivation so `fleet` and `Launchpad` consume bit-for-bit verifiable `.vmfb` artifacts from Cloudflare R2, eliminating runtime JIT warm-up and vendor driver drift.
3. **Clear Separation from General Linear Algebra**: Keep **`faer`** (pure Rust, Wasm/Nix hermetic) and **BLIS/OpenBLAS** for general-purpose numerical/matrix algebra, **`CubeCL`** for custom Rust-authored GPU shaders, and reserve **IREE** for whole-graph ML/tensor workloads imported from PyTorch/JAX/ONNX/StableHLO.

## Primary Citations & References

1. [IREE Official Documentation (`iree.dev`)](https://iree.dev/) — Architecture, supported frameworks (JAX, ONNX, PyTorch, TF/TFLite), platform support matrix (Android, bare-metal ~30 KB, experimental Wasm), C API, Tracy profiling, and LF AI & Data governance.
2. [IREE GitHub Repository (`iree-org/iree`)](https://github.com/iree-org/iree) — Apache-2.0 with LLVM Exceptions license, release artifacts (`iree-base-compiler`, `iree-base-runtime`, `iree-base-core`), and 2025 Data-Tiling / GPU CodeGen talks.
3. [IREE Blog — November & October 2026 Ecosystem Roundups (`iree.dev/blog/`)](https://iree.dev/blog/) — IREE `3.12` rewritten Vulkan driver + AMD HSA HAL, IREE `3.14` (Nov 16, 2026) `i4`/`i2` packing, early data tiling, MoE `group_matmul`/`group_mmt4d`, Wasm SIMD128 packed `f32`, reproducible `.vmfb` + provenance attestations, Tracy `0.15`, encoding-aware tensor storage proposal, Google Coral NPU v1.0, and Synaptics Astra SR200.
4. [Edge Inference Engine: One Native API Across CPU, GPU, NPU and RISC-V (Aug 2026)](https://allenkuo.medium.com/edge-inference-engine-one-native-api-across-cpu-gpu-npu-and-risc-v-8e4166d1816f) — Analysis of IREE's zero-copy HAL buffer-identity contract across Android, Vulkan, and RISC-V.
5. [Best Edge and Mobile Inference Runtimes Compared (2026)](https://faun.dev/toolbox/compare-edge-and-mobile-inference-runtimes/) — 2026 comparative scoring of ONNX Runtime, LiteRT, ExecuTorch, ncnn, and IREE.
6. [Choosing an Inference Engine — SUSE Blog (Nov 2025)](https://www.suse.com/blog/choosing-an-inference-engine-why-choice-matters/) — Tradeoffs of compiler-driven AOT portability (IREE/TVM) vs. ONNX Runtime and OpenVINO.
7. [Open-Source Chips in 2026 — RISC-V Coral NPU Summary](https://www.reddit.com/r/RISCV/comments/1yx6vq6/opensource_chips_in_2026_what_ships_in_real/) — Confirmation of Google Coral NPU Oct 2026 Apache-2.0 RTL + IREE/MLIR compiler release.
