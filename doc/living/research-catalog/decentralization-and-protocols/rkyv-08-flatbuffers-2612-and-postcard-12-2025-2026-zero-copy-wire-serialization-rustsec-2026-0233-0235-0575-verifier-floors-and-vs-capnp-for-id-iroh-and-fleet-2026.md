# `rkyv 0.8.18`, `FlatBuffers v26.12.11` & `postcard 1.2.0` (2025–2026): Zero-Copy & Compact Wire Serialization, `RUSTSEC-2026-0233`/`0235`/`0575` Security Floors, and vs. Cap'n Proto for `id`, Iroh & `fleet`

- **Category**: Decentralization & Protocols (`research-library-lane2`)
- **Status**: Completed (2026-12-28)
- **Next Refresh**: 2027-06-28
- **Refs**: `#20785`
- **Primary Targets**: `developing-today/code` (`id` P2P/Iroh wire framing, `fleet`/NATS RPC payloads, Android Kotlin/Wasm interop, `cargo-deny` supply-chain gates)

## Executive Summary

Across 2025–2026, three foundational binary serialization formats in the Rust/P2P ecosystem shipped major stability and security milestones—and exposed a sharp boundary between **trusted local zero-copy archives** and **untrusted P2P wire bytes**:

1. **`rkyv 0.8.18` (`bytecheck ^0.8`, `rancor 0.1.3`) — Mandatory `>= 0.8.17` Floor After Five 2026 RustSec Advisories**: While `rkyv 0.8` delivers unmatched pure-Rust zero-copy archive access, RustSec published five advisories in 2026 ([rustsec.org/packages/rkyv](https://rustsec.org/packages/rkyv.html)), including three August 4, 2026 archive-validation vulnerabilities—**`RUSTSEC-2026-0233`** (heap use-after-free on crafted strings even via the safe checked API), **`RUSTSEC-2026-0234`** (OOB reads on archived hash tables), and **`RUSTSEC-2026-0235`** (OOB reads on archived `Rc`/`Arc` via `rkyv::from_bytes`, leaving `rkyv 0.7` EOL/unsupported). Any codebase decoding untrusted `rkyv` bytes must enforce **`rkyv >= 0.8.17`** (current `0.8.18`).
2. **`FlatBuffers v26.12.11` (Dec 11, 2026) — Cross-Language Zero-Copy + Rust Fallible Builders & Verifier Hardening**: Google's [FlatBuffers `v26.12.11`](https://github.com/google/flatbuffers/blob/master/CHANGELOG.md) landed multi-language verifier bounds-checking fixes across Rust (`#8898`, `#9465`), C++/FlexBuffers (`#9072`, `#8988`, `#8982`, `#8966`, `#8964`, `#8853`, `#8851`), Swift (`#9081`, `#9196`), and Go (`#8776`), plus Rust fallible `try_*` `FlatBufferBuilder` APIs (`#8918`), `lookup_index_by_key` (`#8959`), $O(N)$ `create_shared_string` (`#8958`), Android build compatibility (`#8512`), Kotlin Multiplatform publishing (`#8014`), and TypeScript `--ts-undefined-for-optionals` (`#8861`).
3. **`postcard 1.2.0` (Nov 21, 2026) — Compact `no_std` Wire Framing + `RUSTSEC-2026-0575` Feature Hygiene**: Used across 8,586+ crates (20.5M downloads/month, [Lib.rs](https://lib.rs/crates/postcard)), `postcard 1.2.0` maintains a documented, stable varint wire specification ([docs.rs/postcard](https://docs.rs/postcard)) with COBS/CRC32 flavors and borrowed `&'a [u8]`/`&'a str` zero-copy decoding—but **default features pull `heapless v0.7`**, which is vulnerable to **`RUSTSEC-2026-0575`** (fixed in `heapless 0.9.4`). Production Rust services must disable default features (`default-features = false`) and select `alloc` or `heapless-v0_9`.

For `developing-today/code`, the clean architectural split is:

- **`postcard 1.2.0` (`default-features = false`, `alloc` / `heapless-v0_9`)** for compact, low-risk **Rust-to-Rust P2P wire envelopes** over Iroh QUIC streams and NATS subjects (with explicit outer size caps before decoding).
- **`FlatBuffers >= 26.12.11` (or Cap'n Proto `capnp >= 0.25.6`)** for **polyglot zero-copy schema-evolved boundaries** spanning Rust, Android/Kotlin, TypeScript/Wasm, and C++/Roc.
- **`rkyv >= 0.8.17` (`0.8.18`)** strictly for **trusted local mmap caches, IPC, or content-addressed verified blobs** (BLAKE3-verified before casting), avoiding raw untrusted P2P `rkyv` parsing where pointer-relative validation bugs carry UAF/OOB risk.

---

## Architecture & Wire-Format Design Trade-Offs

### 1. `rkyv 0.8` (Rust-Native Relative-Pointer Archives)

`rkyv` serializes Rust structs into a contiguous byte buffer where internal pointers become relative offsets (`RelPtr`), allowing direct `&Archived<T>` access with zero allocation and zero parsing. Validation is performed ahead of access via `bytecheck ^0.8` using `rancor` zero-overhead error traits.

- **Strength**: Fastest possible read path for complex Rust graphs/trees in local mmap files or shared-memory IPC; no separate IDL file.
- **Weakness**: Rust-only wire format (no native Kotlin/TS/Go/Roc codegen); no built-in schema evolution without manual version envelopes; complex unsafe pointer/metadata validation surface (as demonstrated by the 2026 `RUSTSEC-2026-0233`–`0235` cluster).

### 2. `FlatBuffers v26.12.11` (IDL-Driven Polyglot Zero-Copy)

FlatBuffers compiles `.fbs` schemas via `flatc` into table-vtable accessors across Rust, C++, Kotlin Multiplatform, TypeScript, Swift, Go, and Python. Tables support forward/backward schema evolution (append-only fields, deprecated fields) while reading directly from an aligned byte buffer after running `flatbuffers::root::<T>(buf)` (which executes the `Verifier`).

- **Strength**: True cross-language zero-copy with schema evolution; `v26.12.11` adds fallible `try_*` Rust builders (`#8918`) and hardens verifier bounds across four languages.
- **Weakness**: Larger wire footprint than varint formats (vtable overhead + alignment padding); requires `flatc` codegen in Nix/Cargo builds; lacks Cap'n Proto's built-in capability/promise-pipelining RPC.

### 3. `postcard 1.2.0` (Compact `no_std` Varint Framing)

`postcard` is a `serde`-based sequential binary encoder using LEB128/zigzag varints for all integers >8 bits, slice lengths, and enum discriminants. It supports composable `ser_flavors`/`de_flavors` (e.g., COBS framing with `0x00` sentinel, CRC32 trailers) and zero-copy borrowing of `&'a [u8]` and `&'a str` slices directly from the input buffer.

- **Strength**: Tiny wire size, tiny code size (`~4K SLoC`), `no_std` compatible from microcontrollers to servers, pure safe Rust decoding without pointer casting.
- **Weakness**: **Not self-describing** and no built-in field-tag schema evolution (adding/reordering struct fields breaks wire compatibility unless wrapped in an explicit versioned enum); requires external frame length / allocation bounds on untrusted P2P streams to prevent `CWE-770` OOM attacks when decoding `Vec`/`String`.

---

## 2025–2026 Mandatory Security Floors

Every floor below is verified directly against [RustSec](https://rustsec.org/packages/rkyv.html), [FlatBuffers CHANGELOG](https://github.com/google/flatbuffers/blob/master/CHANGELOG.md), and [Docs.rs / Fedora advisories](https://linuxsecurity.com/advisories/fedora/fedora-45-rust-heapless):

| Crate / Tool  | Mandatory Floor                             | Advisory / Reference                                    | Vulnerability & Required Action                                                                                                            |
| :------------ | :------------------------------------------ | :------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------- |
| `rkyv`        | **`>= 0.8.17`** (`0.8.18`)                  | `RUSTSEC-2026-0233`, `-0234`, `-0235`, `-0122`, `-0001` | Crafted archives caused heap UAF (strings) and OOB reads (`Rc`/`Arc`, hash tables) even via safe checked APIs; `0.7.x` is EOL/unsupported. |
| `flatbuffers` | **`>= 26.12.11`**                           | `#8898`, `#9465` (Rust); `#9072`/`#8988`/`#8982` (C++)  | Multiple verifier safety & bounds-checking fixes across Rust, C++, Swift, and Go; adopt `try_*` fallible builders.                         |
| `postcard`    | **`>= 1.2.0`** + `default-features = false` | `RUSTSEC-2026-0575` (`heapless v0.7`)                   | Default `heapless` feature pulls vulnerable `heapless v0.7`; disable default features and enable `alloc` or `heapless-v0_9` (`>= 0.9.4`).  |

---

## Comparison: `rkyv` vs. `FlatBuffers` vs. `postcard` vs. `Cap'n Proto`

| Dimension                            | `rkyv 0.8.18`                              | `FlatBuffers v26.12.11`                    | `postcard 1.2.0`                               | `Cap'n Proto` (`capnp 0.25.6`)              |
| :----------------------------------- | :----------------------------------------- | :----------------------------------------- | :--------------------------------------------- | :------------------------------------------ |
| Zero-copy reads                      | **Yes** (direct `&Archived<T>`)            | **Yes** (vtable accessor methods)          | Partial (`&'a [u8]`/`&'a str` borrow)          | **Yes** (segment reader)                    |
| Polyglot IDL / KMP / TS              | No (Rust-only)                             | **Yes** (Rust, Kotlin, TS, Swift, C++, Go) | Rust-centric (`serde`)                         | Yes (Rust, C++, TS/Cap'n Web, Go)           |
| Schema evolution                     | Manual version envelopes                   | **Built-in** (append-only tables)          | Manual versioned enums                         | **Built-in** (struct/group evolution)       |
| Wire compactness                     | Medium (alignment padding)                 | Medium (vtables + padding)                 | **Smallest** (varints, zero tags)              | Medium (64-bit word alignment; packed mode) |
| Untrusted P2P safety                 | Higher risk (complex pointer check)        | Good (with `>= 26.12.11` Verifier)         | **High** (safe sequential parser; cap lengths) | Good (with traversal/nesting limits)        |
| Best role in `developing-today/code` | Trusted local mmap / BLAKE3-verified blobs | Rust <-> Android Kotlin / TS zero-copy     | Iroh / NATS Rust-to-Rust wire frames           | Capability RPC & promise pipelining         |

Distinction between verified facts and open considerations:

- **Verified facts**: All `rkyv` 2026 RustSec IDs and `>= 0.8.17` fix floor ([RUSTSEC-2026-0233](https://rustsec.org/advisories/RUSTSEC-2026-0233.html), [RUSTSEC-2026-0235](https://rustsec.org/advisories/RUSTSEC-2026-0235.html)), `FlatBuffers v26.12.11` Dec 11, 2026 changelog items ([GitHub](https://github.com/google/flatbuffers/blob/master/CHANGELOG.md)), and `postcard 1.2.0` + `RUSTSEC-2026-0575` `heapless-v0_9` guidance ([Docs.rs](https://docs.rs/postcard)).
- **Operational considerations**: Throughput benchmarks vary heavily by payload shape (flat numeric arrays favor `rkyv`/FlatBuffers; small RPC control frames favor `postcard` due to lower byte overhead over QUIC/NATS). Always benchmark on representative `id`/`fleet` payloads rather than synthetic microbenchmarks.

---

## Cross-Platform, Wasm & Android Implications

- **Wasm (`wasm32-unknown-unknown`)**: `postcard` (`no_std`, ~4K SLoC) adds minimal Wasm binary bloat. `rkyv` works on `wasm32` (little-endian), but archived byte buffers must respect alignment requirements when loaded from JS `Uint8Array`. `FlatBuffers` supports both Rust Wasm and native TypeScript (`--ts-undefined-for-optionals`) sharing identical binary buffers across the JS/Wasm boundary.
- **Android (`id` Rust <-> Kotlin)**: `FlatBuffers v26.12.11` (with `#8512` Android Rust reflection fix and `#8014` Kotlin Multiplatform release workflow) lets Rust and Kotlin read shared `ByteBuffer` slices without JNI object-allocation churn—a strong complement to UniFFI for large list/timeline/blob metadata transfers.

---

## Concrete Relevance & Recommendations for `developing-today/code`

1. **Enforce `cargo-deny` Floors Immediately**:
   - Ban `rkyv < 0.8.17` (and `0.7.x` entirely), ban `flatbuffers < 26.12.11`, and forbid `postcard`'s default `heapless` (`v0.7`) feature (`RUSTSEC-2026-0575`) in workspace `Cargo.toml` / `deny.toml`.
2. **Adopt a Three-Tier Serialization Standard**:
   - **Untrusted P2P / Iroh / NATS Rust-to-Rust frames**: `postcard >= 1.2.0` (`default-features = false`, `alloc`) inside explicit length-delimited frames with strict max-message-size and collection-length caps.
   - **Cross-language zero-copy (`id` Rust <-> Android Kotlin / Wasm TS)**: `FlatBuffers >= 26.12.11` (always invoking `Verifier` on untrusted buffers) or `Cap'n Proto` where promise pipelining is needed.
   - **Trusted local mmap / BLAKE3-verified content-addressed caches**: `rkyv >= 0.8.17` (`0.8.18`) only after cryptographic integrity verification or within local process trust boundaries.

---

## Cross-Links & Related Catalog Entries

- [Cap'n Proto 1.4 & `capnp-rust` 0.25.6: Zero-Copy OCap RPC, Promise Pipelining & Security Limits](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
- [`capnp-rust` 0.25.6 & Cap'n Web vs. gRPC & Iroh RPC for `id`, `fleet` & Cloudflare](./capnp-rust-0256-and-capnweb-vs-grpc-and-iroh-rpc-for-id-fleet-and-cloudflare-2026.md)
- [`async-nats` 0.45–0.53, `orbit-rs`, Cargo Feature Unification & 2027 NATS Release Policy](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)
- [`bao-tree` 16 KiB Outboard Bitfields & Willow25 Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- [BLAKE3 1.8.0–1.8.9 & `bao-tree` (2025–2026): Hazmat API, Wasm SIMD & AVX-512 Hardening](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & Iroh 1.0 (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

## Primary References

- [RustSec Advisory Database — All Advisories for `rkyv`](https://rustsec.org/packages/rkyv.html)
- [RUSTSEC-2026-0233 — `rkyv` Crafted Archive Use-After-Free (`>= 0.8.17`)](https://rustsec.org/advisories/RUSTSEC-2026-0233.html)
- [RUSTSEC-2026-0235 — `rkyv` `Rc`/`Arc` Archive Validation OOB Read (`>= 0.8.17`)](https://rustsec.org/advisories/RUSTSEC-2026-0235.html)
- [google/flatbuffers — `CHANGELOG.md` (`v26.12.11`, Dec 11, 2026)](https://github.com/google/flatbuffers/blob/master/CHANGELOG.md)
- [google/flatbuffers — GitHub Releases (`v25.1.21`–`v26.12.11`)](https://github.com/google/flatbuffers/releases)
- [`postcard` `1.2.0` Documentation & `heapless-v0_9` / `RUSTSEC-2026-0575` Guidance (Docs.rs)](https://docs.rs/postcard)
- [Fedora 45 Advisory — `rust-heapless 0.9.4` & `rust-postcard 1.2.0` (`RUSTSEC-2026-0575`)](https://linuxsecurity.com/advisories/fedora/fedora-45-rust-heapless)
