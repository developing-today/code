# `google/zerocopy` (`0.8.0`–`0.8.66`, 2025–2026): Sound Safe Transmutation, Custom Slice DSTs, `SplitAt`, Byteorder Framing & `bytemuck`/`rkyv` Trade-Offs for `id`, `Fleet` & ROC

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026.md](./rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026.md)
  - [miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
  - [kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
  - [wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [eclipse-iceoryx2-011-zero-copy-rust-ipc-network-gateways-simulation-clock-and-c-cpp-python-abi-for-fleet-and-roc-2026.md](./eclipse-iceoryx2-011-zero-copy-rust-ipc-network-gateways-simulation-clock-and-c-cpp-python-abi-for-fleet-and-roc-2026.md)

## 1. Architecture & 2025–2026 Evolution (`0.8.0` -> `0.8.66`)

**`google/zerocopy`** (`Apache-2.0` / `MIT`, `no_std`-compatible) is Google's foundational Rust crate for **sound, zero-cost memory reinterpretation and transmutation** across byte buffers, network packets, file headers, and C/FFI boundaries ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest)). Throughout 2025 and 2026, the `0.8.x` line advanced rapidly to `0.8.63`–`0.8.66` (with 100% documentation coverage across 260 public items and `zerocopy-derive` kept in lockstep), becoming the default low-level transmutation layer for security-critical Rust codebases including Google and Cloudflare production components ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest), [Cloudflare Third-Party Notices](https://developers.cloudflare.com/cloudflare-one/cloud-workload-security/legal/third-party-licenses.txt)).

Core architectural pillars of the `0.8.x` series:

- **Factored Conversion & Marker Traits**:
  - **Conversion traits**: `FromZeros` (any all-zero byte sequence is a valid inhabitant), `FromBytes` (any arbitrary byte sequence is valid), and `IntoBytes` (no uninitialized padding bytes—safe to view as `&[u8]`) ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest)).
  - **Derivable safety markers**: `KnownLayout` (enables compile-time layout reasoning, including for dynamically sized types), `Immutable` (proves absence of interior mutability via shared references), and `Unaligned` (proves alignment requirement is 1, enabling unaligned casts without copying) ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest)).
  - **Byteorder-aware numerics (`zerocopy::byteorder`)**: Endian-explicit integer types (e.g., `big_endian::U32`, `little_endian::U64`) that implement `Unaligned` + `FromBytes` + `IntoBytes`, eliminating manual `from_be_bytes`/`to_le_bytes` boilerplate and alignment faults when parsing wire formats.
- **Custom Slice DSTs (`0.8.0`) & `#[derive(SplitAt)]` (`0.8.25`, Apr 28, 2025)**:
  - `0.8.0` unlocked safe, zero-copy initialization and reference casting (`ref_from_bytes`) into **custom slice dynamically sized types (DSTs)**—`#[repr(C)]` structs whose trailing field is a bare slice (e.g., `struct Packet { length: u8, body: [u8] }`) ([Zerocopy 0.8.25 Announcement](https://www.reddit.com/r/rust/comments/1k9xsnk/zerocopy_0825_split_almost_everything/)).
  - `0.8.25` introduced **`#[derive(SplitAt)]`**, generalizing `slice::split_at` to any custom slice DST. Rather than returning a naive tuple, `split_at` returns an intermediate `Split` wrapper that **safely resolves overlapping trailing padding** between the left DST and the remaining right byte slice—all in place with zero copies ([Zerocopy 0.8.25 Announcement](https://www.reddit.com/r/rust/comments/1k9xsnk/zerocopy_0825_split_almost_everything/)).
- **Real-World Systems Adoption (`wild` Linker Migration, Oct 2026)**:
  - In **`wild` `0.9.0` (Oct 23, 2026)**, the high-speed Rust ELF linker replaced **all uses of `bytemuck` with `zerocopy`** (`#1210`) ([wild-linker/wild Releases](https://github.com/wild-linker/wild/releases/)), demonstrating `zerocopy`'s maturity for high-throughput binary object/section parsing where alignment, padding, and slice DSTs matter.

## 2. Design Trade-Offs & Failure Modes

- **Padding Bytes & Uninitialized Memory Soundness**:
  - Viewing a Rust struct containing uninitialized padding bytes as `&[u8]` is immediate undefined behavior (UB) in Rust's abstract machine. `zerocopy`'s `#[derive(IntoBytes)]` rejects types with internal or trailing padding at compile time, forcing explicit padding fields or `Unaligned` byteorder primitives.
- **Interior Mutability & Aliasing Model Compatibility**:
  - `zerocopy` explicitly targets soundness under **both Rust's current memory model and future formal models** (Stacked Borrows / Tree Borrows / strict provenance), separating `Immutable` from `FromBytes`/`IntoBytes` so types containing `UnsafeCell` (such as atomics or `Cell`) cannot silently leak unsynchronized byte views ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest)).
- **Relationship to Project Safe Transmute**:
  - `zerocopy` explicitly notes that even as `rustc`/`core` lands low-level building blocks from **Project Safe Transmute**, higher-level ergonomic crates like `zerocopy` will remain necessary for safe reference casting, DSTs, and byteorder abstractions ([Docs.rs `zerocopy`](https://docs.rs/crate/zerocopy/latest)).
- **Explicit Scope Boundary (Not a Schema Parser)**:
  - As `zerocopy` co-maintainer `jswrenn` noted in the `0.8.25` release discussion, `zerocopy` operates strictly on **existing Rust type layouts**—it does not parse arbitrary multi-variable-length schemas or bitfields on its own; callers either declare matching `#[repr(C)]` layouts + `SplitAt` or layer getters/bitfield crates on top ([Zerocopy 0.8.25 Discussion](https://www.reddit.com/r/rust/comments/1k9xsnk/zerocopy_0825_split_almost_everything/)).
- **Verification Synergy (`Miri` + `Kani`)**:
  - While `zerocopy` eliminates most user-written `unsafe` casts, any custom `unsafe` wrapper around raw FFI/DMA/shared-memory buffers should pair **Miri** (dynamic aliasing check) with **Kani** (bounded model checking, ASE '26, including Kani's opt-in `valid-value` and `uninit-memory` MIR shadow-memory passes) ([Kani ASE '26 Paper](https://arxiv.org/html/2607.01504v1)).

## 3. Comparison: `zerocopy` vs. `bytemuck` vs. `rkyv`

| Dimension                         | `zerocopy` (`0.8.0`–`0.8.66`)                                                                          | `bytemuck` (`1.x`)                                                                                                                                         | `rkyv` (`0.8` + `bytecheck`)                                                 |
| :-------------------------------- | :----------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| **Primary Role**                  | Sound low-level transmutation, byteorder framing, custom slice DSTs                                    | Minimalist `Pod`/`Zeroable` casting + transparent wrappers                                                                                                 | Full zero-copy (de)serialization framework for object graphs                 |
| **Custom Slice DSTs & `SplitAt`** | First-class (`KnownLayout`, `ref_from_bytes`, `#[derive(SplitAt)]` with safe padding-overlap handling) | Not supported for custom slice DSTs                                                                                                                        | Handles variable-length `ArchivedVec`/`ArchivedString` via relative pointers |
| **Interior Mutability**           | Explicitly modeled via `Immutable` marker (supports types permitting interior mutation where sound)    | Does not support interior-mutability casting ([jswrenn comparison](https://www.reddit.com/r/rust/comments/1k9xsnk/zerocopy_0825_split_almost_everything/)) | Read-only archived views (or `Seal` for validated in-place mutation)         |
| **Transparent Wrappers**          | Not yet supported as generic wrapper abstraction                                                       | First-class (`TransparentWrapper`)                                                                                                                         | Via derive/wrapper codecs                                                    |
| **Wire / Network Parsing**        | Built-in `zerocopy::byteorder` (`Unaligned` endian-explicit primitives)                                | Manual endian conversion / separate crate                                                                                                                  | Fixed archived wire representation (endian-configurable)                     |
| **Ecosystem Signal (2026)**       | Google, Cloudflare, `wild` `0.9.0` (migrated off `bytemuck` in `#1210`)                                | Ubiquitous in graphics (`wgpu` vertex buffers, shaders)                                                                                                    | High-throughput RPC, snapshot, and cache persistence                         |

## 4. Cross-Platform, Wasm, Android & DLL/ABI Implications

- **Android (`arm64-v8a` / `armv7`) & Strict Alignment**:
  - ARM targets and Rust's alignment validity rules make unaligned pointer dereferences UB even when hardware tolerates them. Using `zerocopy::byteorder` types (which implement `Unaligned`) guarantees alignment-1 safety when decoding packets or mmap'd assets across Android JNI (`pkgs/id/android`), desktop, and Wasm.
- **WebAssembly (`wasm32`) & Shared Linear Memory**:
  - `zerocopy` is `no_std`, zero-allocation, and compiles down to bounds-checked pointer casts with zero runtime overhead—ideal for parsing host/guest binary frames across Wasm linear memory (`id`, `Launchpad`, and ROC Arcade cartridge headers).
- **C / Zig / Roc DLL Boundaries**:
  - Paired with `#[repr(C)]` and `Unaligned` or explicit padding checks (`IntoBytes`), `zerocopy` turns raw `*const u8` + `len` slices crossing Rust <-> Zig / Roc C-ABI boundaries into typed Rust structs without `memcpy` or manual `unsafe` pointer arithmetic.

## 5. Concrete Relevance to `id`, `Fleet`, `Launchpad`, `Super` & ROC

1. **`id-codec` & `id-sync` Binary Envelopes**:
   - Replace hand-rolled cursor slicing or `unsafe` casts in fixed-header + variable-payload frames with `#[repr(C)]` custom slice DSTs (`#[derive(FromBytes, KnownLayout, Immutable, SplitAt)]`) and `zerocopy::byteorder` primitives, getting compile-time padding/alignment proofs and zero-copy prefix/suffix splitting.
2. **`Fleet` & `Super` Telemetry / IPC Buffers**:
   - Combine `zerocopy` with `iceoryx2` shared-memory IPC or `io_uring` completion buffers to inspect fixed-header binary frames in place while keeping `Miri` and `Kani` verification green.
3. **ROC Arcade Cartridge Headers & Asset Tables**:
   - Validate cartridge headers and trailing payload slices (`Packet { header, payload: [u8] }`) in-place via `ref_from_bytes` + `SplitAt`, avoiding heap allocations on constrained Wasm/Android hosts while reserving `rkyv` (`0.8` + `bytecheck`) for deeper nested scene/save-state graphs.
4. **Workspace Standardization (`zerocopy` vs. `bytemuck`)**:
   - Following `wild` `0.9.0`'s migration (`#1210`), standardize new `developing-today/code` binary-parsing crates on `zerocopy` `0.8.x` (keeping `bytemuck` only where GPU crates like `wgpu` specifically require `Pod`/`TransparentWrapper`).

## 6. Verification Notes & Source Provenance

- **Verified Facts**: Crate versions (`0.8.0`, `0.8.25`, `0.8.63`, `0.8.66`), trait names (`FromZeros`, `FromBytes`, `IntoBytes`, `KnownLayout`, `Immutable`, `Unaligned`, `SplitAt`), `zerocopy::byteorder`, `wild` `0.9.0` migration `#1210` (Oct 23, 2026), Cloudflare third-party usage, `jswrenn`'s `zerocopy`/`bytemuck`/`rkyv` expressivity comparison, and Kani ASE '26 MIR passes are all verified from primary documentation, release notes, and author posts.
- **Unverified / Open Questions**: Exact compile-time overhead delta of `zerocopy-derive` `0.8.66` vs. `bytemuck_derive` on `developing-today/code`'s full Rust workspace was not benchmarked locally in this producer-only docs run.
