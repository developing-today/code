# Google `LiteRT v2.5.0` & Meta `ExecuTorch v1.0`–`v1.6.0` (2025–2026): Post-NNAPI Android NPU Plugin ABIs, `AHardwareBuffer` Zero-Copy, Selective-Ops Static Linking & Rust FFI (`executorch 0.14.0`) for `id`, `fleet`, and `launchpad`

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b234-v1`
- **Status**: `r2` deep-dive reference (verified against `google-ai-edge/LiteRT` `v2.5.0` Dec 23, 2026, `pytorch/executorch` `v1.0`–`v1.6.0` through Nov 2026, `docs.pytorch.org/executorch/stable/using-executorch-android.html`, and `executorch` `0.14.0` / `executorch-sys` Docs.rs as of Dec 2026)
- **Scope**: Post-NNAPI on-device ML/GenAI execution runtimes on Android, embedded, desktop, and browser — focusing on **Google LiteRT `v2.x` (`v2.5.0`, Dec 2026)** and **Meta ExecuTorch (`v1.0`–`v1.6.0`, Oct 2025–Nov 2026)**, their C/C++/Kotlin/Rust ABI boundaries, vendor NPU `.so` plugin & PODAI dynamic delivery mechanics, selective-ops `+whole-archive` static linking, and zero-copy `AHardwareBuffer` / Vulkan / XNNPACK pipelines; contrasted against [IREE `3.12`–`3.14`](./iree-312-to-314-2025-2026-mlir-aot-compiler-hal-vulkan-rewrite-data-tiling-reproducible-vmfb-wasm-simd128-and-vs-onnx-runtime-cubecl-openblas-for-id-android-fleet-and-nix-2026.md), [Burn `0.20`–`0.22.1`](./burn-020-to-0221-and-burn-onnx-021-2026-type-erased-dispatch-burn-flex-cubecl-pliron-iroh-remote-compute-and-onnx-codegen-vs-candle-faer-and-openblas-2026.md), [CubeCL `0.11`–`0.12`](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md), [Rust Dynamic Library Loading](./rust-dynamic-library-loading-2025-2026-libloading-091-dlopen2-090-dlopen-rs-090-search-order-hardening-and-ffi-abi-guardrails-for-id-fleet-and-roc-2026.md), [AGP `9.5`–`9.6` & Gradle `9.9.3`–`9.9.4`](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md), and [Android R8 Full Mode & JNI Rust Startup](./android-r8-full-mode-baseline-and-startup-profiles-dex-layout-optimization-agp-9-macrobenchmark-and-jni-rust-app-startup-2026.md).

---

## 1. Executive Summary & Architectural Verdict

With Android's legacy **NNAPI deprecated**, on-device ML and GenAI execution on Android in 2026 consolidated around direct vendor NPU plugins behind three framework front doors: **Google LiteRT** (Apache-2.0), **Meta ExecuTorch** (BSD, PyTorch Foundation), and **ONNX Runtime Mobile** (`1.32.0`, Nov 2026) ([Android 2026 On-Device AI Stack](https://www.forasoft.com/blog/article/neural-networks-on-android-369); [AI Model Runtimes Field Guide](https://gist.github.com/ashokvarmamatta/d6613e8484baf8c014134e519d689a66)).

1. **Google `LiteRT v2.5.0` (Dec 23, 2026, Apache-2.0)** completes the shift from TensorFlow Lite's legacy `Interpreter` API to the **`CompiledModel` API** (automated CPU/GPU/NPU selection, true async execution, zero-copy `AHardwareBuffer` → NPU & OpenGL/OpenCL interop, ML Drift GPU engine, XNNPACK CPU kernels, out-of-tree NPU dispatch/compiler plugin ABI, and Google Play for On-device AI "AI Packs") ([`google-ai-edge/LiteRT`](https://github.com/google-ai-edge/litert); [LiteRT Android Docs](https://developers.google.com/edge/litert/android); [LiteRT Dec 2026 Release](https://developers.google.com/edge/litert/releases/litert_dec)). Critically, `v2.5.0` introduces **`reject_partial_compilation`** so NPU compilation hard-fails instead of silently falling back unsupported operators to CPU, alongside **LiteRT-LM (`0.21`)** for quantized LLMs and **LiteRT.js** (Jul 2026, WebGPU + Wasm) for browsers ([Google AI Edge](https://developers.google.com/edge)).
2. **Meta `ExecuTorch v1.0` (Oct 2025) → `v1.6.0` (Nov 12, 2026, BSD)** pairs direct `torch.export` → `.pte` / `.ptd` lowering with a tiny, `-fno-exceptions -fno-rtti`, `no_std`-friendly C++ runtime (`libexecutorch.a` + `libexecutorch_core.a`) spanning Cortex-M microcontrollers to Android (`xnnpack`, `qnn`, `vulkan` AAR flavors), iOS/macOS (Core ML / MLX), and desktop/server (CUDA/ROCm AOTI, OpenVINO, Vulkan) ([`pytorch/executorch` Releases](https://github.com/pytorch/executorch/releases); [ExecuTorch Android Docs](https://docs.pytorch.org/executorch/stable/using-executorch-android.html)). Its late-2026 `1.4`–`1.6` releases expanded Python wheels into a linkable C++ SDK, added multi-method export, schema-version checks on `.pte`/`.ptd`, capacity-aware shared-offset memory planning, and improved Vulkan quantized execution. The community **`executorch` `0.14.0` / `executorch-sys`** Rust crate (Nov 14, 2026, Apache-2.0) wraps this static-linking surface directly for Rust binaries—including `no_std` targets ([`executorch_sys` Docs.rs](https://docs.rs/executorch-sys); [Are We Learning Yet](https://www.arewelearningyet.com/inference/)).

### Concrete Verdict for `developing-today/code`

- **`id` Android (camera/vision/local embeddings on flagship & mid-range Android)**: Default to **LiteRT `v2.5.0` `CompiledModel` API** (C++ NDK or Kotlin) with **PODAI AI Packs** for vendor NPU `.so` delivery, **`AHardwareBuffer`** zero-copy input buffers, and **`reject_partial_compilation`** enabled in CI for NPU-targeted models.
- **Rust-embedded / `no_std` / PyTorch-native workloads (`fleet`, `id` Rust core, edge nodes)**: Prefer **`ExecuTorch v1.6+` via `executorch` `0.14.0`** (selective-ops static linking with `EXECUTORCH_SELECT_OPS_LIST` and `+whole-archive`) when models originate in PyTorch and must embed inside a single Rust binary without JVM/JNI or C++ stdlib bloat—or keep pure-Rust **`Burn` / `CubeCL`** when avoiding C++/CMake toolchains in hermetic Nix builds is paramount.
- **Browser / Wasm (`id` web, `Launchpad`)**: Prefer **`LiteRT.js`** (WebGPU + Wasm, Jul 2026) over ExecuTorch's still-experimental browser path, or **`IREE` Wasm SIMD128** / **`Burn` wgpu**.

---

## 2. Google `LiteRT v2.x` (`v2.5.0`) Architecture, Plugin ABI & Delivery

### 2.1 `CompiledModel` API & Zero-Copy Buffer Interoperability

- **Deprecation of Manual Delegate Wiring**: Legacy TFLite `Interpreter` code required manually instantiating and ordering vendor delegates (NNAPI, GPU, Hexagon). `LiteRT v2`'s **`CompiledModel` API** (minimum Android API 26 / NDK `r26a+`) accepts declarative accelerator preferences (`Accelerator.NPU` with automatic fallback to GPU via **ML Drift** or CPU via **XNNPACK**), supports true asynchronous execution, and exposes a tensor-centric C++ `Tensor` API ([LiteRT Android](https://developers.google.com/edge/litert/android); [LiteRT GitHub](https://github.com/google-ai-edge/litert)).
- **Zero-Copy `AHardwareBuffer` Path**: Native Hardware Buffer Interoperability passes Android `AHardwareBuffer` frames (from Camera2/MediaCodec) directly into NPU/GPU `TensorBuffer`s and auto-converts OpenGL/OpenCL buffers, eliminating CPU readback copies on real-time vision pipelines ([MediaTek NPU & LiteRT](https://developers.googleblog.com/mediatek-npu-and-litert-powering-the-next-generation-of-on-device-ai/)).
- **`v2.5.0` Partial-Compilation Guard (Dec 23, 2026)**: Enabling **`reject_partial_compilation`** causes NPU compilation to fail loudly if _any_ operator would fall back to CPU, eliminating silent latency cliffs caused by graph partitioning across NPU↔CPU boundaries. `v2.5.0` also eliminates CPU fallbacks for Gemma text/vision/audio encoders on MediaTek NeuroPilot NPUs, adds custom GPU operator guides (`ADDING_CUSTOM_GPU_OP.md`), and ships `arm64e` iOS xcframework slices ([LiteRT Dec 2026 Release](https://developers.google.com/edge/litert/releases/litert_dec); [Android 2026 On-Device AI](https://www.forasoft.com/blog/article/neural-networks-on-android-369)).

### 2.2 Out-of-Tree NPU Plugin ABI & PODAI Dynamic Delivery

- **Decoupled Vendor `.so` Plugins**: LiteRT exposes a standalone NPU dispatch and compiler plugin boundary (`Build Your Own NPU Backend`), enabling Qualcomm Hexagon, MediaTek NeuroPilot, Samsung Exynos, Google Tensor, Arm, and Intel OpenVINO (May 2026) backends to ship outside the core LiteRT repository without recompiling the core runtime.
- **APK Size & ABI Hygiene via PODAI**: Rather than bundling every SoC's AOT-compiled binary and NPU runtime `.so` into the base APK, LiteRT exports an **AI Pack** for **Google Play for On-device AI (PODAI)**, which delivers only the matching SoC's AOT artifact and vendor dispatch `.so` at install time. (Caution for `id` Android: sideloaded / F-Droid / non-Play distributions cannot rely on PODAI and must fall back cleanly to on-device compilation or GPU/XNNPACK.)

---

## 3. Meta `ExecuTorch v1.0`–`v1.6.0` Architecture, Static Linking & Rust FFI

### 3.1 Compiler Pipeline, Memory Planning & `v1.4`–`v1.6` Evolution

- **Strict AOT Export (`torch.export` → `.pte` + `.ptd`)**: ExecuTorch consumes PyTorch graphs lowered via `torch.export` into FlatBuffers-encoded `.pte` program files and optional `.ptd` external flat-tensor weight files. Late-2026 releases (`v1.4`–`v1.6.0`, Nov 12, 2026) added schema-version validation on `.pte`/`.ptd`, multi-method export (e.g., prefill + decode in one program), capacity-aware memory planning with shared-buffer offsets, off-graph KV-cache layouts, bounded cancellation, and batched LLM request scheduling ([`pytorch/executorch` Releases](https://github.com/pytorch/executorch/releases)).
- **Android AAR Flavors & QNN ABI Coupling**: From `v1.0.0` onward, official Android AARs publish as `release/VERSION-FLAVOR/` (`xnnpack`, `qnn`, or `vulkan`), and the backend flavor must match the exported `.pte` model. The `qnn` flavor is **`arm64-v8a`-only** and tightly coupled to a matching Qualcomm QNN Runtime Maven dependency (`QNN_SDK_ROOT` version parity required). Notably, ExecuTorch's Java/Kotlin `Module` and task-level APIs remain explicitly flagged as **experimental** in official docs, making the C++ API (or Rust FFI) the stability anchor ([ExecuTorch Android Docs](https://docs.pytorch.org/executorch/stable/using-executorch-android.html)).

### 3.2 Zero-Stdlib C++ Core & Rust FFI (`executorch 0.14.0` / `executorch-sys`)

Unlike LiteRT's dynamic NPU plugin orientation, ExecuTorch excels at **minimal static linking** into Rust and embedded binaries ([`executorch_sys` Docs.rs](https://docs.rs/executorch-sys)):

- **Minimal Static Footprint (`no_std` Compatible)**: Compile the C++ runtime with `-DEXECUTORCH_OPTIMIZE_SIZE=ON -DCMAKE_BUILD_TYPE=Release` (`-fno-exceptions -fno-rtti`) and `-DEXECUTORCH_PAL_DEFAULT=minimal` (overriding the Platform Abstraction Layer at runtime via `executorch::platform::register_platform_impl`).
- **Selective Operator Linking Hazard (`+whole-archive`)**: The `executorch` crate (`0.14.0`, Nov 14, 2026) links `libexecutorch.a` and `libexecutorch_core.a` plus optional static extensions (`libextension_data_loader.a`, `libextension_module_static.a`, `libextension_tensor.a`, `libextension_flat_tensor.a`, `libetdump.a` + `flatcc`). Because operators register via static constructors, `executorch_selected_kernels` (generated from `EXECUTORCH_SELECT_OPS_LIST`) **must** be linked with `+whole-archive`, whereas full kernel libraries (`portable_kernels`) are linked without it—otherwise the linker strips registered ops and models fail at runtime with missing-kernel errors.

---

## 4. Comparative Matrix: On-Device Inference Runtimes (Dec 2026)

| Dimension                      | **Google LiteRT `v2.5.0`**                                                                                   | **Meta ExecuTorch `v1.6.0`**                                                             | **ONNX Runtime Mobile `1.32.0`**                             | **Pure-Rust (`Burn` / `CubeCL`)**                 |
| :----------------------------- | :----------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------ |
| **License & Governance**       | Apache-2.0 (Google AI Edge)                                                                                  | BSD (PyTorch Foundation / Meta)                                                          | MIT (Microsoft)                                              | MIT / Apache-2.0 (Community)                      |
| **Model Input & Format**       | TF, Keras, JAX, PyTorch → `.tflite` (+ LiteRT-LM)                                                            | PyTorch `torch.export` → `.pte` + `.ptd`                                                 | ONNX (PyTorch/HF native)                                     | Native Rust / ONNX codegen                        |
| **Android NPU / GPU Stack**    | **First-class** (`CompiledModel`, PODAI AI Packs, `AHardwareBuffer`, ML Drift, `reject_partial_compilation`) | Strong (`xnnpack`, `qnn` `arm64-v8a`, `vulkan` AARs; Kotlin APIs still experimental)     | Mature (Hexagon/GPU delegates; single cross-platform binary) | GPU via `wgpu`/Vulkan; no vendor NPU delegate ABI |
| **Rust / `no_std` / Embedded** | C++ `CompiledModel` API (wrap via `cxx`/bindgen); Linux/Android/iOS/Web                                      | **Best-in-class** (`executorch 0.14.0` `no_std` crate; Cortex-M / Ethos-U / `-fno-rtti`) | `ort` crate (dynamic/static C++ FFI)                         | **Zero C++/CMake**; ideal for hermetic Nix        |
| **Browser / Wasm**             | **Production** (`LiteRT.js`, WebGPU + Wasm, Jul 2026)                                                        | Experimental                                                                             | Mature (`onnxruntime-web`)                                   | Native `wasm32` + WebGPU (`wgpu`)                 |

---

## 5. Failure Modes, ABI Hazards & Fact vs. Claim Boundaries

- **Verified Facts**: LiteRT `v2.5.0` (Dec 23, 2026) `reject_partial_compilation` and `arm64e` slices, `CompiledModel` API minimum Android API 26 / NDK `r26a`, `AHardwareBuffer` interop, ExecuTorch `v1.0` (Oct 2025) → `v1.6.0` (Nov 12, 2026) C++ SDK/Vulkan/QNN/multi-method `.pte`/`.ptd` schema checks, Android AAR `release/VERSION-FLAVOR/` naming & experimental Java/Kotlin warning, and `executorch` `0.14.0` / `executorch-sys` `+whole-archive` / `-fno-exceptions -fno-rtti` static linking rules are directly verified from upstream docs, releases, and Docs.rs.
- **Unverified / Directional Claims**: Comparative composite scores (e.g., FAUN's 79 vs. 78 editorial rubric) and broad latency claims ("sub-100ms inference") are hardware- and model-dependent; benchmark every candidate model on target `arm64-v8a` hardware with `ETDump` or LiteRT profiling before committing.
- **Top Failure Modes**:
  1. **Silent NPU → CPU Graph Partitioning**: Without `reject_partial_compilation` (LiteRT `2.5.0`) or ExecuTorch delegation verification, a single unsupported op forces host↔NPU tensor copies every inference step, erasing NPU speedups.
  2. **Linker Dead-Stripping of Static Op Registries**: Linking `executorch_selected_kernels` without `+whole-archive` silently drops operator registrations in Rust/Cargo builds.
  3. **Vendor NPU SDK Version Skew & Non-Play Distribution**: Pinning an ExecuTorch QNN AAR against a mismatched Qualcomm QNN runtime Maven version causes runtime load crashes; relying solely on Google Play PODAI AI Packs breaks sideloaded/enterprise Android builds unless a GPU/XNNPACK fallback is tested.
  4. **C++ Standard Library & 16 KB Page Alignment Conflicts on Android**: Mixing `libc++_shared.so` across JNI/Rust/C++ runtimes and failing to verify 16 KB ELF `PT_LOAD` alignment on vendor NPU `.so`s causes Android 15+/16+ install or load failures.

---

## 6. Concrete Relevance & Actionable Next Steps for `developing-today/code`

1. **`id` Android (Zero-Copy Vision & Local Embeddings)**: If `id` Android adds local OCR, document/camera segmentation, or on-device semantic search (`EmbeddingGemma`), adopt **LiteRT `v2.5.0` `CompiledModel`** via C++/NDK (or Kotlin) with `AHardwareBuffer` input, **always** testing both the NPU (`reject_partial_compilation`) path and the non-Play GPU/XNNPACK fallback path under AGP `9.5+` and 16 KB ELF page-alignment checks.
2. **`id` / `fleet` Rust Core (Embedded PyTorch Models)**: When embedding small PyTorch models inside Rust services or CLI tools, evaluate **`executorch` `0.14.0`** with `EXECUTORCH_SELECT_OPS_LIST`, `-fno-exceptions -fno-rtti`, and explicit `+whole-archive` Cargo link flags—measuring binary-size and Nix hermetic-build overhead against pure-Rust `Burn`/`CubeCL`.
3. **`id` Web & `Launchpad`**: Track **`LiteRT.js`** (WebGPU + Wasm) for client-side browser inference without shipping server-side GPU inference endpoints.

---

## 7. Primary Sources & References

- Google LiteRT repository, releases & Android docs: [`google-ai-edge/LiteRT`](https://github.com/google-ai-edge/litert) · [LiteRT Releases](https://github.com/google-ai-edge/LiteRT/releases) · [LiteRT Dec 2026 Release (`v2.5.0`)](https://developers.google.com/edge/litert/releases/litert_dec) · [LiteRT for Android](https://developers.google.com/edge/litert/android) · [Google AI Edge Hub](https://developers.google.com/edge) · [MediaTek NPU & LiteRT (`AHardwareBuffer` / PODAI)](https://developers.googleblog.com/mediatek-npu-and-litert-powering-the-next-generation-of-on-device-ai/)
- Meta ExecuTorch repository, releases, Android & Rust FFI docs: [`pytorch/executorch` Releases (`v1.4`–`v1.6.0`)](https://github.com/pytorch/executorch/releases) · [Using ExecuTorch on Android](https://docs.pytorch.org/executorch/stable/using-executorch-android.html) · [`executorch_sys` Docs.rs](https://docs.rs/executorch-sys) · [Are We Learning Yet — `executorch 0.14.0`](https://www.arewelearningyet.com/inference/)
- Ecosystem comparisons (late 2026): [On-Device AI on Android (Dec 2026)](https://www.forasoft.com/blog/article/neural-networks-on-android-369) · [ExecuTorch vs LiteRT (2026)](https://faun.dev/toolbox/executorch-vs-litert/) · [AI Model Runtimes Field Guide (Dec 2026)](https://gist.github.com/ashokvarmamatta/d6613e8484baf8c014134e519d689a66)
