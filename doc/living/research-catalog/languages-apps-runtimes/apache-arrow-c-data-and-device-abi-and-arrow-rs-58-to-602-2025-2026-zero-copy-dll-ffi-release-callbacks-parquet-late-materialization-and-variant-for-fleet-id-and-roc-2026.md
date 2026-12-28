# Apache Arrow C Data / Device Data ABI & `arrow-rs` (`58.0`–`60.2`, 2025–2026): Zero-Copy DLL/FFI Release Callbacks, Parquet Late Materialization, and `parquet-variant` for `fleet`, `id` & Roc

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Verified primary-source dossier (`2026-12-27`)
- **Upstream projects**: [`apache/arrow-rs`](https://github.com/apache/arrow-rs) (`58.0.0`–`60.2.0`, Jan–Nov 2026; `Apache-2.0`; MSRV `1.88` as of `60.0.0`), [Arrow C Data Interface](https://arrow.apache.org/blog/2020/05/03/introducing-arrow-c-data-interface/), [Arrow C Device Data Interface](https://arrow.apache.org/docs/format/CDeviceDataInterface.html)
- **Primary relevance**: Evaluating Apache Arrow's zero-dependency C ABI (`ArrowSchema`, `ArrowArray`, `ArrowDeviceArray`) as a zero-copy columnar data-exchange contract across Rust, Zig, C/C++, Python, and Roc DLL/plugin boundaries — and tracking `arrow-rs` / `parquet` `58`–`60.2` performance and security improvements for `fleet`, `id`, and `atlas` analytics pipelines.

## 1. Executive Summary

Cross-language dynamic linking (`.so` / `.dll` / `.dylib`) usually forces an ugly trade-off: serialize every batch across the FFI boundary (JSON, Protobuf, CBOR), or lock both sides to matching compiler toolchains and memory allocators. The **Apache Arrow C Data Interface** and **C Device Data Interface** solve this for tabular/columnar payloads with **two plain C structs (`ArrowSchema`, `ArrowArray`) and zero link-time dependencies**: any two runtimes in the same process — even ABI-incompatible toolchains like Rust, Zig, Python, R, C++, or a Roc host — can pass columnar memory buffers **zero-copy** while keeping buffer deallocation strictly inside the producer via a **`release` callback** ([Introducing the Arrow C Data Interface](https://arrow.apache.org/blog/2020/05/03/introducing-arrow-c-data-interface/), [Arrow C Device Data Interface](https://arrow.apache.org/docs/format/CDeviceDataInterface.html)).

On the Rust implementation side, **`apache/arrow-rs`** (which releases `arrow`, `arrow-flight`, `parquet`, and `parquet_derive` in lockstep monthly) shipped a major wave of 2026 upgrades across **`58.0.0` -> `60.2.0`**: bumping MSRV to **Rust `1.88`**, splitting out **`arrow-cmp`** for fast `RunEndArray` kernels, implementing **Parquet late materialization** (`ReadPlan` + `RowSelection` RLE/bitmask pruning), adding **`parquet-variant`** semi-structured support, **PARQUET-2249 IEEE 754 total order**, Parquet column encryption key metadata, and `FixedShapeTensor` shape APIs ([`apache/arrow-rs` releases](https://github.com/apache/arrow-rs/releases), [`arrow-rs 60.0.0` #9880](https://github.com/apache/arrow-rs/issues/9880), [Late Materialization Deep Dive](https://arrow.apache.org/blog/2025/12/11/parquet-late-materialization-deep-dive/)).

## 2. Arrow C Data & C Device Data ABI Mechanics

### 2.1 Zero-Dependency In-Process DLL Contract

Unlike IDL-driven FFI generators ([Diplomat](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)) or Rust-to-Rust ABI shims ([`stabby`](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)), the Arrow C Data Interface requires **no shared library, no link-time dependency, and no code generator** — only pasting two standard-C struct definitions (`ArrowSchema` and `ArrowArray`) into a header or `#[repr(C)]` module ([Introducing the Arrow C Data Interface](https://arrow.apache.org/blog/2020/05/03/introducing-arrow-c-data-interface/)).

- **Separated schema & data**: `ArrowSchema` encodes data types using a compact format string plus length-prefixed optional metadata; `ArrowArray` carries raw buffer pointers (`const void** buffers`), null count, length, offset, and children. Streaming record batches send `ArrowSchema` once and reuse it across thousands of `ArrowArray` chunks.
- **Producer-owned lifetime (`release` + `private_data`)**: Every exported struct carries a `void (*release)(struct ArrowArray*)` function pointer and an opaque `void* private_data`. When the consumer finishes reading, it calls `release(array)`, which runs inside the **producer's** binary and allocator (e.g., decrementing a Rust `Arc` or C++ `shared_ptr`). This eliminates cross-DLL heap corruption when a Rust `.so` hands memory to a Zig or Python consumer.
- **Move semantics & single-owner invariant**: When moving an `ArrowArray` or `ArrowDeviceArray` struct to a new owner, the mover **MUST set the source struct's `release` pointer to `NULL` without invoking it**, guaranteeing exactly one live owner and preventing double-free bugs ([Arrow C Device Data Interface](https://arrow.apache.org/docs/format/CDeviceDataInterface.html)).
- **Immutability contract**: Both producer and consumer MUST treat exported buffer memory as immutable for the lifetime of the struct.

### 2.2 Arrow C Device Data Interface (GPU / Accelerator Zero-Copy)

For GPU or accelerator buffers (CUDA, Vulkan/WebGPU, Metal, ROCm), **`ArrowDeviceArray`** and **`ArrowDeviceArrayStream`** extend the C Data Interface without duplicating lifetime hooks ([Arrow C Device Data Interface](https://arrow.apache.org/docs/format/CDeviceDataInterface.html)):

- Embeds `ArrowArray` directly and adds `device_id` (`int64_t`), `device_type` (`ArrowDeviceType`), and `sync_event` (`void*`).
- **Synchronization rule**: If `sync_event != NULL`, the consumer **must** synchronize on that device event before reading buffer contents; if `sync_event == NULL`, the producer guarantees the device memory is immediately safe to read.
- **Unified cleanup**: All device buffer and `sync_event` cleanup lives inside the embedded `ArrowArray.private_data` and `ArrowArray.release` callback.
- **Async stream rules (`ArrowAsyncProducer`)**: Schema objects passed to `on_schema` must be moved and released independently by the consumer; the consumer must never call `ArrowAsyncProducer` methods from inside its own release callback.

## 3. `arrow-rs` & `parquet` 2026 Release Evolution (`58.0`–`60.2`)

| Date (2026) | Version                        | Key Changes & Security / Bug Fixes                                                                                                                                                                                                                                                                               | Primary Source                                                                           |
| :---------- | :----------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- |
| 2026-01     | `58.0.0`                       | Fixed `ArrowArrayStreamReader` errors on zero-column record batches (`#9394`); added `zstd` `windowLog` override to `WriterProperties` (`#9367`)                                                                                                                                                                 | [`arrow-rs` #8466](https://github.com/apache/arrow-rs/issues/8466)                       |
| 2026-03     | 2025–2026 Highlights           | Highlighted `parquet-variant` (`125` PRs), `parquet` (`333` PRs), `arrow-avro` (`48` PRs), and Arrow infra migration off Voltron Data to Arrow-managed AWS                                                                                                                                                       | [Arrow 2025 Highlights](https://arrow.apache.org/blog/2026/03/19/arrow-2025-highlights/) |
| 2026-08     | `60.0.0`                       | Bumped MSRV `1.85` -> **`1.88`** (`#10254`); new **`arrow-cmp`** crate optimizing `take` for `RunEndArrays` (`#10325`); **PARQUET-2249 IEEE 754 total order** (`#9619`); `PageIndexBuilder`/`PageIndexProvider` (`#10842`); Parquet `FILE` logical type (`#10109`); removed `flight-sql-experimental` (`#10335`) | [`arrow-rs` #9880](https://github.com/apache/arrow-rs/issues/9880)                       |
| 2026-10-23  | `60.1.0`                       | `FixedShapeTensor` logical & raw shape APIs (`#11247`, `#11249`); `filter` fast path with known selected-row count (`#11206`); non-primitive Parquet map keys (`#11229`)                                                                                                                                         | [`arrow-rs` releases](https://github.com/apache/arrow-rs/releases)                       |
| 2026-11-13  | `57.3.3` / `58.4.2` / `59.3.3` | Maintenance backports fixing Parquet bloom filter writing errors on encrypted columns (`#12191`, `#12192`)                                                                                                                                                                                                       | [`arrow-rs` releases](https://github.com/apache/arrow-rs/releases)                       |
| 2026-11-18  | `60.2.0`                       | Exposed Parquet encryption key metadata by column name (`#11733`); Flight SQL schema listing docs (`#11897`); ISO 8601 timestamp parsing without seconds (`#11179`)                                                                                                                                              | [`arrow-rs` releases](https://github.com/apache/arrow-rs/releases)                       |

### 3.1 Parquet Late Materialization (`arrow-rs` Reader Architecture)

A December 2025 engineering deep dive by Qiwei Huang and Andrew Lamb detailed how `arrow-rs`'s Parquet reader acts as a lightweight query engine powering DataFusion ([Late Materialization Deep Dive](https://arrow.apache.org/blog/2025/12/11/parquet-late-materialization-deep-dive/)):

- **`ReadPlan` / `ReadPlanBuilder`**: Evaluates filter predicates one column at a time instead of pre-reading all predicate columns up front, progressively tightening the surviving row subset.
- **`RowSelection`**: Carries sparsity downstream using either Run-Length Encoded `RowSelector` runs (skip/select N rows) or an Arrow `BooleanBuffer` bitmask.
- **`ArrayReader`**: Uses the tightened `RowSelection` to skip entire Parquet pages and avoid decoding discarded values, drastically cutting CPU and memory bandwidth on selective scans.

## 4. Failure Modes, Soundness Hazards & Cross-Platform Limits

1. **In-process only (not IPC/shared-memory safe)**: The C Data Interface exchanges raw virtual memory pointers and function pointers (`release`), which are strictly **valid only within a single address space**. For multi-process zero-copy IPC across separate processes on a node, pair Arrow IPC format with shared-memory transport such as [Eclipse `iceoryx2`](./eclipse-iceoryx2-011-zero-copy-rust-ipc-network-gateways-simulation-clock-and-c-cpp-python-abi-for-fleet-and-roc-2026.md).
2. **Unloading a producer DLL while consumer arrays are still alive**: Because `ArrowArray.release` points into the producer `.so`/`.dll` text segment, calling `dlclose` on a plugin before every exported `ArrowArray` and `ArrowSchema` has been released causes an immediate jump-to-unmapped-memory crash. Plugin hosts must reference-count loaded libraries against active FFI exports or keep plugins pinned for process lifetime.
3. **Aliasing & provenance UB across Rust/Zig/C boundaries**: Exporting Rust buffers across raw C pointers requires strict adherence to immutability and provenance rules; validate FFI wrappers under [Miri Tree Borrows / BorrowSanitizer](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md) and cross-compiler layout checks with [`abi-cafe` / `abidiff`](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md).
4. **Encrypted Parquet + Bloom filter regression**: Teams still pinned to `57.x`–`59.x` writing encrypted Parquet files with Bloom filters must upgrade to at least `57.3.3` / `58.4.2` / `59.3.3` or `60.2.0` (`#12191`/`#12192`).
5. **Wasm & Android considerations**: `arrow-rs` core crates (`arrow-array`, `arrow-schema`, `parquet`) compile cleanly to `wasm32` and Android ARM64 (pure Rust, no C++ Arrow dependency), making `arrow-rs` ideal for hermetic Nix builds; however, C Data Interface FFI pointers across Wasm linear-memory module boundaries still require explicit shared-memory or copy adapters (Component Model / `wit-bindgen`).

## 5. Comparative Matrix: Arrow C Data ABI vs. `stabby`, `diplomat`, `PyO3`, and `iceoryx2`

| Mechanism                     | Scope                                         | Zero-Copy Bulk Data?                      | Allocator Isolation          | Best Fit in `developing-today/code`                                    |
| :---------------------------- | :-------------------------------------------- | :---------------------------------------- | :--------------------------- | :--------------------------------------------------------------------- |
| **Arrow C Data / Device ABI** | In-process C ABI (any language + GPU buffers) | **Yes** (columnar buffers + `sync_event`) | Producer `release` callback  | Bulk tabular/tensor/telemetry exchange across Rust/Zig/Python/Roc DLLs |
| **`stabby 72.x`**             | In-process Rust <-> Rust plugins              | Yes (ABI-stable Rust types/vtables)       | Rust allocator / vtable drop | Dynamic Rust-only plugin interfaces                                    |
| **Diplomat `0.15`–`0.17`**    | In-process Rust -> C/C++/Kotlin/Wasm          | Slice/borrow views                        | Generated opaque destructors | General object/API bindings (not bulk columnar streams)                |
| **`PyO3 0.30`**               | In-process Rust <-> Python (`abi3`)           | Via Arrow PyCapsule (`__arrow_c_array__`) | Python / Rust `release`      | Python data/ML tooling calling Rust `arrow-rs` zero-copy               |
| **Eclipse `iceoryx2`**        | Cross-process / network IPC                   | **Yes** (POSIX shared memory)             | Shared-memory pool           | Multi-process `fleet` node IPC (carrying Arrow IPC payloads)           |

## 6. Concrete Recommendations for `developing-today/code`

1. **Standardize on the Arrow C Data Interface for bulk columnar plugin/FFI data**: Whenever a Rust crate in `fleet` or `id` exchanges batches of telemetry, embeddings (`FixedShapeTensor`), or analytics rows with Python (`PyO3` PyCapsule), Zig, or a Roc host in-process, pass `ArrowArray`/`ArrowSchema` rather than inventing bespoke C structs or serializing JSON.
2. **Pin `arrow-rs` / `parquet` to `>=60.2.0` (Rust MSRV `>=1.88`)**: Captures `arrow-cmp`, Parquet late materialization, IEEE 754 total order (`PARQUET-2249`), column encryption key metadata, and the Nov 2026 encrypted Bloom filter fixes in one pure-Rust dependency tree that builds hermetically in Nix.
3. **Never `dlclose` a producer plugin while `ArrowArray` handles exist**: Track active Arrow FFI exports per loaded plugin handle (or keep plugins loaded until shutdown) so `release` callbacks never jump into unmapped `.so`/`.dll` memory.

## 7. Related Catalog Entries

- [`abi-cafe` & `libabigail` `abidiff`: Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Eclipse `iceoryx2 0.11`: Zero-Copy Rust IPC, Network Gateways, and C/C++/Python ABI for `fleet` and Roc (2026)](./eclipse-iceoryx2-011-zero-copy-rust-ipc-network-gateways-simulation-clock-and-c-cpp-python-abi-for-fleet-and-roc-2026.md)
- [`stabby 72.116` & Rust ABI-Stable Plugin Boundaries (2025–2026)](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
- [`PyO3 0.28` to `0.30.1` (2026): Windows `raw-dylib`, Free-Threaded Python 3.15, and `abi3` Soundness](./pyo3-028-to-0301-2026-windows-raw-dylib-linking-free-threaded-python-315-abi3-soundness-and-rustsec-fixes-2026.md)
- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing, Provenance, and Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- [Diplomat `0.12` to `0.15` (2025–2026): Zero-IDL Rust C ABI FFI Lifetimes for Kotlin, C++, and Wasm](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
