# `facet` (`facet-rs` `0.31`–`0.50.0-rc.7`, 2025–2026): Rust `const` Reflection, `facet-solver`, Cranelift JIT, and Compile-Time vs. Runtime Trade-Offs Against `serde`, `rkyv`, and `zerocopy` for `id` and `Fleet`

- **Category:** Languages, Apps & Runtimes (`Research Library Lane 3`)
- **Status:** Deep-dive reference (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `id` (CLI/config/schema tooling vs. hot-path wire codecs), `Fleet` (layered config, diffing, validation, and release binary budgets), `Launchpad` (schema generation & JSON/YAML/TOML/Zod interop)
- **Related Catalog Entries:**
  - [`zerocopy` `0.8`–`0.8.66` (2025–2026): Safe Transmute, Slice DSTs, `SplitAt`, and vs. `bytemuck` & `rkyv`](./zerocopy-08-to-0866-2025-2026-safe-transmute-slice-dst-split-at-byteorder-and-vs-bytemuck-rkyv-for-id-fleet-and-roc-2026.md)
  - [`rkyv` `0.8` and `bytecheck` (2025–2026): Zero-Copy Deserialization, `rancor`, Alignment, and Wasm](./rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026.md)
  - [`stabby` `72.1.16` and Rust ABI-Stable Plugin Boundaries (2025–2026)](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [`divan` and CodSpeed (2025–2026): Rust Benchmarking, CPU Instrumentation, Walltime, and CI Noise](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
  - [`gungraun` `0.18`–`0.19` (2025–2026): Deterministic Valgrind/Callgrind, Linux `perf`, and CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [Miri Tree Borrows and BorrowSanitizer (2025–2026): Rust Aliasing Provenance and Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)

## 1. Executive Summary

**`facet`** (`facet-rs/facet`) is an ambitious Rust `const` and `no_std` reflection ecosystem created to replace per-format proc-macro codegen (`serde_derive`, `schemars`, `clap`, custom diff/pretty-printers) with a single associated constant—`const SHAPE: &'static Shape`—describing each type's memory layout, fields, variants, doc comments, and vtable operations ([2025 Recap, Dec 31, 2025](https://fasterthanli.me/articles/2025-recap); [facet Getting Started, Aug 20, 2026](https://facet.rs/guide/getting-started/)).

Between November 2025 and August 2026, `facet` moved rapidly from `0.31.7` through `0.43.x` / `0.44.3` / `0.46.5` to **`0.50.0-rc.7`** (August 20, 2026), adopted **Rust 2024**, and consolidated satellite repositories (`facet-xml`, `facet-jsonschema` -> `facet-json-schema`) into the main `facet-rs/facet` monorepo on **June 18, 2026** ([GitHub Releases](https://github.com/facet-rs/facet/releases); [facet-jsonschema Archive](https://github.com/facet-rs/facet-jsonschema)).

Crucially for performance engineering, `facet`'s public benchmark history strips away hype and exposes a sharp engineering reality:

1. **Where `facet` genuinely beats `serde`:** Its bitmask-driven **`facet-solver`** resolves six long-standing `serde` `#[serde(flatten)]` / `deny_unknown_fields` / `u128` / `arbitrary_precision` architectural bugs—and `facet_format_json` deserializes flattened enums **29x faster than `serde_json`** in author-verified round-trip benchmarks ([facet#1308](https://github.com/facet-rs/facet/issues/1308); [facet-solver on Lib.rs](https://lib.rs/crates/facet-solver)). Experimental **Cranelift JIT deserialization** (`facet_json::cranelift`) also beat `serde_json` on several workloads (`1.1x`–`3x`).
2. **Where `facet` still trails `serde`:** Plain serialization remains significantly slower than `serde_json` (**5–10x** slower on some workloads in `#1308`), and the author candidly documented that early `facet` adoption actually **worsened compile times and binary sizes** whenever transitive dependencies (like `tracing`) still pulled in `serde` + `syn` ([2025 Recap](https://fasterthanli.me/articles/2025-recap)).
3. **Recommendation for `developing-today/code`:** Do **not** replace `zerocopy`/`rkyv` on `id` or `Fleet` binary hot paths, and do **not** migrate `serde` workspace-wide while `facet` is in `0.50.0-rc.x` pre-1.0 churn. Evaluate `facet` selectively for **configuration/CLI/schema/diff tooling** (`facet-args`, `facet-json-schema`, `facet-zod`, `facet-validate`, `rediff`) where `serde`'s `flatten` limitations or multi-derive boilerplate hurt most.

## 2. Architecture: `const SHAPE`, `facet-reflect`, and `facet-solver`

### 2.1 Single-Derive `const` Reflection (`facet-core` & `facet-reflect`)

Instead of generating format-specific `Serialize`/`Deserialize` visitor state machines per type, `#[derive(Facet)]` emits a static **`Shape`** descriptor (`const SHAPE: &'static Shape`) containing:

- Memory layout (`size`, `align`), type kind (struct, enum, list, map, pointer, scalar), field byte offsets, and `#[facet(...)]` attributes (such as `#[facet(cow)]` added in `#1898` for `Cow`-like enum semantics).
- Type-erased vtable function pointers (`drop_in_place`, `default_in_place`, `clone_into`, `parse`, list/map pushers).
- Optional doc-comment strings (controlled by the `doc` feature, with `--cfg facet_no_doc` available in release `RUSTFLAGS` to strip doc metadata from production binaries while keeping it in debug builds for CLI help generation via `figue` / `facet-args` — [Getting Started](https://facet.rs/guide/getting-started/)).

`facet-reflect` builds safe (internally `unsafe`-backed) value-construction and mutation APIs on top of `Shape`, including stack-friendly in-place construction (`from_raw`, `finish_in_place` in `#1889`) and mutable sequence reflection (`PokeList` in `#1886`) ([perf.facet.rs](https://perf.facet.rs/)).

### 2.2 Solving `serde`'s `flatten` Bugs with `facet-solver`

Because `serde` uses a single-pass visitor with no static schema knowledge of all valid flattened field combinations, `#[serde(flatten)]` buffers unknown tokens into an untyped `Content` enum—causing type-loss and incompatibility bugs. **`facet-solver`** replaces that buffering with a two-pass bitmask solver ([facet-solver on Lib.rs](https://lib.rs/crates/facet-solver)):

- **Inverted index (`O(1)` lookup):** Maps field names to configuration bitmasks once per schema.
- **Bitwise-AND narrowing (`O(configs / 64)`):** Probes incoming keys with **zero heap allocation**, narrows candidate enum/flatten configurations via bitwise AND, and terminates early as soon as one configuration remains.
- **Direct typed deserialization:** Once the exact configuration is resolved, Pass 2 streams values directly into the target memory offsets without an intermediate `serde_json::Value` or `Content` buffer.

| Upstream `serde` / `serde_json` Issue | Root Failure in `serde`                                                     | How `facet-solver` Resolves It                                                      |
| :------------------------------------ | :-------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- |
| `serde#2186`                          | `flatten` buffers into `Content`, losing type distinctions (`1` vs. `"1"`). | Probes keys only; deserializes values directly into the resolved typed destination. |
| `serde#1600`                          | `flatten` + `deny_unknown_fields` fails to work together.                   | Schema enumerates every valid field set per configuration.                          |
| `serde#1626`                          | `flatten` + `default` on enums breaks.                                      | Solver tracks required vs. optional fields per configuration.                       |
| `serde#1560`                          | Empty variant ambiguity falls back to "first match wins".                   | Explicit configuration enumeration with deterministic disambiguation.               |
| `serde_json#721`                      | `arbitrary_precision` + `flatten` loses numeric precision.                  | Eliminates `serde_json::Value` buffering.                                           |
| `serde_json#1155`                     | `u128` inside a flattened struct fails.                                     | Direct deserialization into `u128` without `Content` intermediary.                  |

## 3. Monorepo Ecosystem & Release Trajectory (2025–2026)

`facet` follows a rapid pre-1.0 release cadence (`36` releases / `12` breaking in `facet-solver` alone through August 2026): `0.31.7` (Nov 27, 2025) -> `0.43.1`/`0.43.2` (Jan 2026) -> `0.44.3` (Mar 16, 2026) -> `0.46.5` (May 26, 2026) -> `0.50.0-rc.5` (Jun 28, 2026) -> **`0.50.0-rc.7` (Aug 20, 2026)** ([facet-solver](https://lib.rs/crates/facet-solver); [GitHub Releases](https://github.com/facet-rs/facet/releases)).

On **June 18, 2026**, the project archived standalone satellite repositories (`facet-xml`, `facet-jsonschema`) and consolidated formats and schema generators inside `facet-rs/facet` (renaming `facet-jsonschema` -> `facet-json-schema`, alongside `facet-json`, `facet-yaml`, `facet-toml`, `facet-msgpack`, `facet-xml`, `facet-xml-node`, `facet-xdr`, `facet-value`, `facet-validate`, `facet-zod`, `facet-args`, and `rediff`).

## 4. Benchmarks & Compile-Time Reality (Verified vs. Aspirational)

To keep performance claims honest, `facet` runs a continuous regression tracker at [`perf.facet.rs`](https://perf.facet.rs/) combining **`divan`** (walltime) and **`gungraun`** (deterministic Valgrind/Callgrind instruction counts), plus explicit `facet` vs. `serde_json` deep dives in [facet#1308](https://github.com/facet-rs/facet/issues/1308):

- **Instruction-count deserialization baseline (`perf.facet.rs`):** Tracked around **`1.64x–1.65x`** of the baseline (`serde_json`) in January 2026 for general reflection-based deserialization (down dramatically from the initial **5–7x** slower prototype reported in Amos Wenger's [2025 Recap](https://fasterthanli.me/articles/2025-recap)).
- **`flatten` deserialization (`facet#1308`):** On 1,000 items with flattened enums, `facet_format_json` (single event stream after solver probing) achieved **29x faster** deserialization than `serde_json`—and **700x faster** than legacy `facet_json` (which re-parsed from byte offsets for each field).
- **Cranelift JIT deserialization (`facet_json::cranelift` in `#1308`):** Beat `serde_json` on multiple array/document benchmarks (`3x` faster on `Vec`, `1.6x` on long `Vec`, `1.4x` on short `Vec`, `1.1x` on `canada.json`).
- **Serialization overhead (`#1308`):** `serde_json` serialization remained **5–10x faster** than `facet` on several workloads, even after `facet_format_json` adopted SWAR 16-byte string escaping and `itoa`/`ryu` (which improved `long_strings` from `10.5x` to `1.17x` vs. `facet-json` and beat legacy `facet-json` on `twitter` by `+19%` serialize / `+11%` deserialize). Per-field `FormatSerializer` trait abstraction overhead remains visible on `short_strings` (`1.34x`), `nested_structs` (`1.25x`), and `options` (`1.29x`).
- **Compile-time & binary-size caveat (author-verified):** In [2025 Recap](https://fasterthanli.me/articles/2025-recap), the author noted that early `facet` builds were actually **slower to compile and produced larger binaries** than `serde`—both because `facet` emitted too much derive code and because eliminating `serde`/`syn` from a real Rust dependency graph is difficult when crates like `tracing` still pull them in. That finding triggered a dedicated codegen-shrinking effort and release-time `--cfg facet_no_doc` stripping, but teams should **measure** clean/incremental build times and binary size rather than assuming `facet` is automatically lighter than `serde`.

## 5. Failure Modes, Safety, and Cross-Platform / Wasm / Android Implications

1. **`unsafe` reflection surface (`facet-reflect`):** Constructing arbitrary Rust values from byte offsets and raw pointers (`from_raw`, `finish_in_place`, vtables) concentrates soundness risk in `facet-core`/`facet-reflect`. Any `developing-today/code` crate parsing untrusted inputs through `facet` must run **Miri (Tree Borrows)** tests in CI alongside `cargo-deny`.
2. **Pre-1.0 breaking churn (`0.50.0-rc.x`):** With 12 breaking releases across 36 versions of `facet-solver` and mid-2026 crate renames (`facet-jsonschema` -> `facet-json-schema`), pinning `facet` in public library APIs creates unnecessary downstream breakage.
3. **`no_std`, Wasm, and Android implications:**
   - `facet-core` supports `no_std` + `alloc`, while most format crates currently require `std` ([Getting Started](https://facet.rs/guide/getting-started/)).
   - **Wasm & Android binary size:** Always pass `--cfg facet_no_doc` on release Wasm and Android `.so` builds so `Shape` tables do not embed docstrings into mobile/browser bundles.
   - **Cranelift JIT is incompatible with Wasm & iOS W^X:** Runtime JIT codegen (`facet_json::cranelift`) cannot run in Wasm sandboxes or W^X-restricted iOS/Android environments; cross-platform targets must rely on the interpreted `facet-format-*` path.

## 6. Comparative Matrix: Rust Serialization, Reflection & Zero-Copy Crates (2026)

| Crate                       | Primary Mechanism                                       | Zero-Copy Wire Access                   | `flatten` / Schema Ergonomics                                                                        | Serialization Speed                                                                   | Best Role in `developing-today/code`                                                                                                      |
| :-------------------------- | :------------------------------------------------------ | :-------------------------------------- | :--------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **`facet` (`0.50.0-rc.7`)** | Single `const SHAPE` reflection + `facet-solver`        | No (in-place reflect / `#[facet(cow)]`) | **Best-in-class** (solves 6 `serde` `flatten` bugs; unified JSON/TOML/YAML/Zod/JSON Schema/CLI/diff) | Slower than `serde_json` (5–10x on some workloads); **29x faster** on `flatten` deser | Layered CLI/config (`facet-args`), schema export (`facet-json-schema`/`facet-zod`), and config diffing (`rediff`) once `0.50+` stabilizes |
| **`serde` (`1.0`)**         | Per-type proc-macro visitors                            | Limited (`#[serde(borrow)]`)            | Weak on `flatten` + `deny_unknown_fields` / `u128`                                                   | Fast, mature baseline                                                                 | Default ecosystem interop across `id`, `Fleet`, and `Launchpad`                                                                           |
| **`rkyv` (`0.8`)**          | Archived layout + `bytecheck` (`rancor`)                | **Yes** (validated zero-copy)           | N/A (binary format)                                                                                  | Very fast                                                                             | High-throughput snapshots, caches, and IPC payloads                                                                                       |
| **`zerocopy` (`0.8.66`)**   | Layout-checked safe transmute (`FromBytes`/`IntoBytes`) | **Yes** (strict aligned structs/slices) | N/A (fixed/DST binary headers)                                                                       | **Fastest** (zero-cost cast)                                                          | Wire framing, packet headers, and FFI/ABI structs in `id`, `Fleet`, and `Roc` hosts                                                       |

## 7. Concrete Relevance to `id`, `Fleet`, and `Launchpad`

- **`id` and `Fleet` hot paths:** Keep binary framing on `zerocopy` / `rkyv` and standard RPC/wire codecs on `serde` / `postcard` / `capnp`; `facet`'s serialization overhead and pre-1.0 churn make it unsuitable for hot-path network codecs today.
- **Layered config, CLI & schema generation (`Fleet` / `Launchpad`):** `facet-args` (layered config with provenance tracking and span diagnostics), `facet-json-schema`, `facet-zod`, and `rediff` directly address config-heavy CLIs where maintaining parallel `serde` + `clap` + `schemars` + TypeScript/Zod definitions causes drift.
- **Benchmarking discipline:** `facet`'s own `divan` + `gungraun` setup at `perf.facet.rs` reinforces our Lane 3 guidance to gate Rust performance claims on deterministic instruction counts rather than noisy wall-clock runs alone.

## 8. Primary Sources

- [GitHub — `facet-rs/facet` Releases (`0.50.0-rc.6` / `0.50.0-rc.7`, Aug 20, 2026)](https://github.com/facet-rs/facet/releases)
- [facet Docs — Getting Started (`--cfg facet_no_doc`, `no_std`, Updated Aug 20, 2026)](https://facet.rs/guide/getting-started/)
- [Lib.rs — `facet-solver` (`0.31.7`–`0.50.0-rc.7`, bitmask solver & resolved `serde` issues)](https://lib.rs/crates/facet-solver)
- [GitHub — `facet-rs/facet#1308`: Perf: `facet-json` (interp, cranelift) vs `facet-format` vs `serde_json` (Dec 15, 2025)](https://github.com/facet-rs/facet/issues/1308)
- [facet Performance Benchmarks Dashboard (`perf.facet.rs`, `divan` + `gungraun`)](https://perf.facet.rs/)
- [fasterthanlime — 2025 Recap: So Many Projects (Dec 31, 2025, candid compile-time/binary-size/runtime analysis)](https://fasterthanli.me/articles/2025-recap)
- [GitHub — `facet-rs/facet-jsonschema` (Archived Jun 18, 2026 -> `facet-json-schema` in monorepo)](https://github.com/facet-rs/facet-jsonschema)
- [GitHub — `facet-rs/facet-xml` (Archived Jun 18, 2026 -> monorepo)](https://github.com/facet-rs/facet-xml/issues)
