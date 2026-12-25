# `rkyv` 0.8.x & `bytecheck` (2025–2026): Zero-Copy Deserialization, `rancor` Errors, Alignment & `no_std`/Wasm

- **Slug**: `rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [`rkyv` 0.8 vs `postcard` & `zerocopy` for `id` Snapshots and ROC Arcade State (Starter)](./rkyv-08-vs-postcard-and-zerocopy-for-id-and-roc-arcade-starter.md)
  - [Kani Rust Verifier & Formal Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
  - [Google Highway 1.4.0 Portable SIMD & `wasm128`](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)

## 1. Architecture & 0.8.x Ecosystem (`rkyv 0.8.18`, `bytecheck 0.8.3`)

**`rkyv`** (MIT license, `v0.8.18` shipped August 2026 alongside **`bytecheck 0.8.3`**, depended on by `>800` crates with a published security policy) is Rust's leading **zero-copy deserialization** framework ([FAUN 2026 Comparison](https://faun.dev/toolbox/msgpack-rust-vs-rkyv/), [EPEL 9 Rust Packaging](https://yum.oracle.com/repo/OracleLinux/OL9/developer/EPEL/x86_64/index_src.html)).

- **Archived Twin Types (`Archived<T>`)**: Rather than parsing bytes into heap-allocated Rust structs like `serde`, `rkyv` derives a parallel archived representation for each type (`#[derive(Archive, Serialize, Deserialize)]`). `rkyv::to_bytes` serializes structs, enums, strings, and nested collections using **relative pointers**, and `rkyv::access` hands back `&Archived<T>` directly over the input byte slice with **zero parsing and zero heap allocations**.
- **Modular Sister Crates (`0.8.x`)**: `rkyv` delegates untrusted-buffer validation to **`bytecheck`** (`0.8.3`), endian-safe integer primitives to **`rend`**, and zero-cost composable error reporting to **`rancor`**.
- **Safe vs. Unchecked Access**: `rkyv::access` validates bounds, relative-pointer cycles/offsets, enum discriminants, UTF-8 validity, and alignment via `bytecheck` before casting; `access_unchecked` bypasses validation only for strictly trusted memory-mapped or in-process buffers.

## 2. Design Trade-offs & Failure Modes

| Dimension                                | Verified Fact                                                                                                                                                                                                                      | Trade-off / Failure Mode                                                                                                                                                 |
| :--------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Wire Lock-in & Portability**           | `rkyv` uses its own Rust-specific binary layout (endian-agnostic options available, not cross-language like MessagePack or Protobuf) ([FAUN 2026 Comparison](https://faun.dev/toolbox/msgpack-rust-vs-rkyv/)).                     | Ideal for Rust-to-Rust IPC, mmap caches, and local snapshots; unsuitable as a public multi-language wire protocol (unlike `serde` + `msgpack-rust` or Cap'n Proto).      |
| **Alignment Requirements**               | Zero-copy casting requires the underlying buffer to satisfy `Archived<T>` alignment.                                                                                                                                               | Passing an unaligned `&[u8]` (e.g., from a network frame or SQLite blob without `AlignedVec` or unaligned wrappers) fails `bytecheck` alignment checks at runtime.       |
| **Schema Evolution & Compile Cost**      | `rkyv_derive` proc macros add build time; struct layout changes invalidate archived bytes unless versioned.                                                                                                                        | Persisted disk files or long-lived snapshots require an explicit envelope version header (or fallback deserialization) before calling `rkyv::access`.                    |
| **Comparison vs. `zerocopy` (`0.8.63`)** | Google's `zerocopy` (`0.8.63`, Nov 2026) casts plain fixed-layout `#[repr(C)]` POD headers/frames with no relative pointers ([EPEL 9 aarch64](https://yum.oracle.com/repo/OracleLinux/OL9/developer/EPEL/aarch64/index_src.html)). | Use `zerocopy` for fixed-size network/ABI packet headers; use `rkyv` when zero-copy access over rich nested graphs, `Vec`, `String`, and `HashMap` structures is needed. |

## 3. Cross-Platform, `no_std`, Wasm & Android Implications

- **`no_std` & Embedded/Wasm**: `rkyv` builds cleanly for `no_std` targets and `wasm32`, allowing identical zero-copy snapshot inspection in browser Wasm, Android ARM64, and Linux x86_64 when paired with explicit little-endian archived primitives (`rend`).
- **Mmap & Android**: Mapping read-only game asset banks or precompiled index files directly via `mmap` + `rkyv::access` eliminates startup deserialization pauses on memory-constrained Android devices.

## 4. Concrete Relevance to Our Projects (`id`, ROC Arcade, `Fleet`)

- **`id` Local Index & Cache Layer**: `rkyv 0.8` + `bytecheck` fits local mmap-backed read caches and IPC frames between Rust components in `id` where startup latency and zero-allocation reads matter, while keeping cross-language/long-term wire formats on versioned `postcard`/CBOR.
- **ROC Arcade Asset Banks & Rollback Snapshots**: Pre-archived `rkyv` tilemap/sprite-atlas banks can load instantaneously on Desktop, Android, and Wasm without JSON/TOML parsing overhead.

## 5. Primary Citations & Links

1. [msgpack-rust vs rkyv: 2026 Architecture & Ecosystem Comparison (FAUN.dev)](https://faun.dev/toolbox/msgpack-rust-vs-rkyv/)
2. [Oracle Linux 9 EPEL x86_64 (`rust-rkyv-0.8.18`, `rust-bytecheck-0.8.3`, Aug 2026)](https://yum.oracle.com/repo/OracleLinux/OL9/developer/EPEL/x86_64/index_src.html)
3. [Oracle Linux 9 EPEL aarch64 (`rust-zerocopy-0.8.63`, Nov 2026)](https://yum.oracle.com/repo/OracleLinux/OL9/developer/EPEL/aarch64/index_src.html)
