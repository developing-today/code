# SIMD Acceleration, Runtime Dispatch, and Vectorized Hashing/Scanning in Rust

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track D (`D49`, `D50`, `D51`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b38`
- **Date (UTC)**: `2026-12-12T00:02:00Z`

## 1. Purpose and Scope

Local-first knowledge tools spend a disproportionate share of CPU time in byte-level kernels: cryptographic hashing, UTF-8 validation, substring search, and JSON/CBOR parsing. This supplement reviews safe runtime CPU feature dispatch (`std::arch`), battle-tested Rust SIMD crates (`blake3`, `memchr`), structural-indexing parsers (`simdjson`), and the trajectory of `std::simd` (`portable-simd`) to keep `pkgs/id` fast across x86_64 and ARM64 without sacrificing portability or safety.

## 2. Primary Precedents and Mechanisms

### D49: Runtime Feature Detection vs. Static `-C target-cpu`

- **`std::arch` Dynamic Dispatch**: Shipping a portable binary with `#[target_feature(enable = "avx2")]` guarded by `is_x86_feature_detected!("avx2")` (or `std::arch::is_aarch64_feature_detected!`) captures AVX2/AVX-512/NEON speedups on modern hosts while falling back cleanly to scalar or SSE2 baselines on older CPUs ([Rust `std::arch` docs](https://doc.rust-lang.org/std/arch/index.html)).
- **Portable SIMD (`std::simd`)**: The `rust-lang/portable-simd` project provides architecture-independent vector types (`Simd<u8, 16>`) that lower to SSE/AVX/NEON/WASM128, though it currently remains nightly-only; production stable crates should prefer proven dependencies or minimal `std::arch` wrappers ([rust-lang/portable-simd](https://github.com/rust-lang/portable-simd)).

### D50: Vectorized Hashing and Byte Scanning (`BLAKE3`, `memchr`)

- **BLAKE3 Tree Hashing**: BLAKE3's binary Merkle tree processes independent 1 KiB chunks in parallel across SIMD lanes (4-way SSE4.1/NEON, 8-way AVX2, 16-way AVX-512), achieving multi-GB/s throughput on a single core while remaining bit-for-bit identical to the scalar reference ([BLAKE3](https://github.com/BLAKE3-team/BLAKE3)).
- **`memchr` & `memmem`**: Uses SIMD two-way and Teddy/Rabin-Karp vector filters with runtime dispatch to scan megabytes of UTF-8 text per millisecond for newlines, delimiters, and literal search queries ([BurntSushi/memchr](https://github.com/BurntSushi/memchr)).

### D51: Structural Indexing for Structured Data (`simdjson`)

- **Two-Stage Vector Parsing**: `simdjson` validates UTF-8 and builds a compact bitmask of structural tokens (`{`, `}`, `:`, `,`, `"`) in a branch-free SIMD pass (Stage 1) before constructing typed values or lazy tape iterators (Stage 2), avoiding branch mispredictions on dense JSON payloads ([simdjson](https://github.com/simdjson/simdjson)).
- **Verification Discipline**: Every SIMD kernel must be paired with a scalar oracle in property/differential tests so lane-boundary bugs (unaligned tails, buffer end over-reads, endianness) are caught automatically across architectures.

## 3. Comparative Design Matrix

| Kernel Domain           | Recommended Crate / Approach                           | Stable Rust      | Runtime Dispatch                  | Scalar Equivalence Oracle     |
| :---------------------- | :----------------------------------------------------- | :--------------- | :-------------------------------- | :---------------------------- |
| Content hashing         | `blake3`                                               | Yes              | Built-in                          | Reference scalar mode         |
| Byte / literal search   | `memchr` (`memchr`, `memmem`)                          | Yes              | Built-in                          | `str::find` / slice scan      |
| Structured JSON parsing | `simd-json` / `serde_json`                             | Yes              | Built-in / N/A                    | `serde_json` canonical output |
| Custom vector kernels   | `std::arch` + fallback (or `portable-simd` on nightly) | `std::arch` only | Explicit `is_*_feature_detected!` | Mandatory `proptest` oracle   |

## 4. Concrete Implications for `pkgs/id`

1. **Delegate SIMD to audited leaf crates**: Prefer `blake3` and `memchr` over hand-rolled `unsafe` intrinsics inside `pkgs/id` business logic.
2. **Never bake `-C target-cpu=native` into release builds**: Rely on runtime feature dispatch so distributed binaries run reliably across heterogeneous x86_64 and ARM64 machines.
3. **Test tail lengths explicitly**: When benchmarking or testing byte-scanning paths, include inputs of length `0, 1, 15, 16, 17, 31, 32, 33, 63, 64, 65` to exercise every SIMD lane boundary and scalar tail.

## 5. Primary Sources (Verified HTTP 200)

1. Rust Standard Library Documentation, _`std::arch`_: https://doc.rust-lang.org/std/arch/index.html
2. BLAKE3 Team, _BLAKE3 Cryptographic Hash Function_ (GitHub): https://github.com/BLAKE3-team/BLAKE3
3. Andrew Gallant, _`memchr` Crate_ (GitHub): https://github.com/BurntSushi/memchr
4. Daniel Lemire & Geoff Langdale, _`simdjson`_ (GitHub): https://github.com/simdjson/simdjson
5. Rust Project, _`portable-simd`_ (GitHub): https://github.com/rust-lang/portable-simd
   | Kernel Domain | Recommended Crate / Approach | Stable Rust | Runtime Dispatch | Scalar Equivalence Oracle |
   | :--- | :--- | :--- | :--- | :--- |
   | Content hashing | `blake3` | Yes | Built-in | Reference scalar mode |
   | Byte / literal search | `memchr` (`memchr`, `memmem`) | Yes | Built-in | `str::find` / slice scan |
   | Structured JSON parsing | `simd-json` / `serde_json` | Yes | Built-in / N/A | `serde_json` canonical output |
   | Custom vector kernels | `std::arch` + fallback (or `portable-simd` on nightly) | `std::arch` only | Explicit `is_*_feature_detected!` | Mandatory `proptest` oracle |
6. Rust Standard Library Documentation, _`std::arch`_: https://doc.rust-lang.org/std/arch/index.html
7. BLAKE3 Team, _BLAKE3 Cryptographic Hash Function_ (GitHub): https://github.com/BLAKE3-team/BLAKE3
8. Andrew Gallant, _`memchr` Crate_ (GitHub): https://github.com/BurntSushi/memchr
9. Daniel Lemire & Geoff Langdale, _`simdjson`_ (GitHub): https://github.com/simdjson/simdjson
10. Rust Project, _`portable-simd`_ (GitHub): https://github.com/rust-lang/portable-simd
