# Backstitch Spatial CRDT Diffs & `bijoux` (formerly `bijou64`) Canonical Varints for `id` and ROC Arcade

- **Slug**: `backstitch-spatial-crdt-diffs-and-bijou64-varints-for-id-and-roc-arcade-starter`
- **Category**: Local-First, Spatial CRDTs & Canonical Wire Encoding
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Parent Article**: [Backstitch, Subduction & Bijou64 (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Two Ink & Switch projects offer directly applicable patterns for `developing-today/code`, with one **critical upstream packaging update** discovered in December 2026:

1. **Backstitch (Automerge-backed Godot scene version control)**: Replaces fragile text-level Git merges of `.tscn` scene files with structured Automerge scene trees that guarantee loadable scenes after merge, paired with a dual-linked viewport + inspector visual diff UI ([Ink & Switch Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)). Its public alpha (`v3.0.3-alpha`, October 19, 2026, commissioned by Endless Access / Endless Foundation) adds persistent cross-session history, non-destructive reverts, in-editor branching/merging, offline sync, and one-click shareable playable links ([Endless Studios Blog](https://access.endlessstudios.com/blog/backstitch-real-time-collaboration-plugin-godot), [Godot Asset Store](https://store.godotengine.org/asset/inkandswitch/backstitch/)).
2. **`bijoux` v0.3.2 (superseding deprecated `bijou64`)**: Standalone per-width crates (`bijou32`, `bijou64` `0.2.x`, `bijou128`) are now **DEPRECATED** in favor of the unified **`bijoux`** Rust crate (`v0.3.2`) and **`bijoux_wasm`** (`@inkandswitch/bijoux` npm package) ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)). The canonical, bijective wire format is **byte-for-byte identical** (`0x00..=0xF7` direct 1-byte for `0–247`; `0xF8..=0xFF` tag + 1–8 big-endian offset payload bytes for `u64`), making non-canonical varint malleability impossible by construction for signed `id` envelopes and capability tokens.

## 2. Backstitch: Structured Scene CRDTs & Visual Diffing

### 2.1 Why Plain Git Fails on Game Scenes

In text-serialized game scenes (such as Godot `.tscn` or structured level JSON/TOML), concurrent edits to adjacent properties or child nodes trigger text conflict markers (`<<<<<<<` / `>>>>>>>`) that immediately break scene parsers and block engine loading ([Ink & Switch Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)). Backstitch models the scene graph directly in **Automerge** so structural merges always yield a syntactically valid, loadable scene.

### 2.2 Dual-Linked Spatial Diff UI & Open Invariants

- **Viewport + Inspector linking**: Changed spatial objects are highlighted in the 2D/3D viewport while unchanged elements are greyed out; non-visual property diffs (e.g., player speed) appear in a synchronized sidebar where hovering highlights the target object in the viewport ([Ink & Switch Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)).
- **Open research problems**: The Backstitch notebook explicitly notes unresolved challenges around surfacing **concurrent single-property conflicts** cleanly to designers and enforcing **move-vs.-delete** and **concurrent child-insertion** spatial invariants ([Ink & Switch Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)).
- **Workflow bridge**: In the public alpha, contributors collaborate online or offline with in-editor branching, non-destructive reverts, and one-click playable branch links while still exporting clean milestones to Git ([Endless Studios Blog](https://access.endlessstudios.com/blog/backstitch-real-time-collaboration-plugin-godot)).

## 3. `bijoux` (formerly `bijou64`): Canonical Varint Wire Format & Packaging

### 3.1 Migration from `bijou64` to `bijoux` (`v0.3.2`)

Per `inkandswitch/bijou` (active December 2026, commit `bd61f82` "Speed up (most) operations (#37)"), **do not add `bijou64` to new Rust manifests**. Use **`bijoux`** (`v0.3.2`) with module-scoped widths (`bijoux::u64`, `bijoux::i64`, `bijoux::u32`, `bijoux::i32`, `bijoux::u128`, `bijoux::i128`) and **`bijoux_wasm`** (`@inkandswitch/bijoux`) for browser/TypeScript consumers ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)).

| Variant        | Direct 1-Byte Range       | Tag Threshold         | Max Encoded Length | Properties & Wire Compatibility                                                                                    |
| -------------- | ------------------------- | --------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------ |
| `bijoux::u32`  | `0..=251`                 | `252` (`0xFC..=0xFF`) | 5 bytes            | Canonical, bijective, memcomparable; **not wire-compatible** with `u64`/`u128`                                     |
| `bijoux::u64`  | `0..=247` (`0x00..=0xF7`) | `248` (`0xF8..=0xFF`) | 9 bytes            | Byte-for-byte identical to legacy `bijou64` (e.g., `300u64` → `[0xF8, 0x34]`); canonical, bijective, memcomparable |
| `bijoux::u128` | `0..=239`                 | `240` (`0xF0..=0xFF`) | 17 bytes           | Canonical, bijective, memcomparable; **not wire-compatible** with `u32`/`u64`                                      |
| `bijoux::i64`  | `[-124, +123]` (zigzag)   | Zigzag + `u64`        | 9 bytes            | Canonical, bijective, **NOT memcomparable**                                                                        |

### 3.2 Security, Runtime & Ecosystem Properties

- **Zero-malleability canonicality**: Because every integer has exactly one valid byte sequence and every valid tag+payload maps to a unique offset integer (preventing overlong encodings like LEB128's `0x80 0x00`), signed `id` sync frames, Merkle-DAG nodes, and capability tokens cannot suffer varint-encoding malleability attacks.
- **Rust safety & constraints**: `no_std` compatible, `#![forbid(unsafe_code)]`, MSRV **`1.90.0`**, dual-licensed **MIT / Apache-2.0** (wire specification CC BY-SA 4.0) ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)).
- **Wasm / TypeScript bindings (`@inkandswitch/bijoux`)**: Maps `u32` → JS `number`, `u64`/`u128` → JS `bigint`, and batch `decodeAll*` → `Uint32Array` / `BigUint64Array` / `Array<bigint>` ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)).
- **Polyglot ports & benchmarking harness**: Community ports exist in Elixir, Go, Perl, Java (+ Rust JNI), and C#/.NET; the upstream repo ships both a `criterion` shootout (`bench:shootout`) and deterministic `gungraun` instruction-count benchmarks (`bench:gungraun`) ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)).

## 4. Trade-Offs & Failure Modes

- **Width lock-in on the wire**: Because `bijoux::u32`, `bijoux::u64`, and `bijoux::u128` use different tag thresholds (`252`, `248`, `240`), changing a protocol field's width is a **wire-breaking change**. Protocols like `id` should standardize on `bijoux::u64` for general counters/lengths/timestamps unless 128-bit values are strictly required.
- **Signed memcomparability trap**: `bijoux::i64` uses zigzag encoding and is **not** lexicographically ordered (`memcomparable`); database keys or range-indexed CRDT timestamps requiring byte-order sorting must use unsigned `bijoux::u64` (or an explicit order-preserving bias).
- **MSRV `1.90.0` floor**: Adopting `bijoux v0.3.2` requires a Rust toolchain `>= 1.90.0` across native, Android NDK, and Wasm CI targets.
- **CRDT scene bloat vs. Git milestones**: Automerge scene histories grow with fine-grained drag/edit operations; Backstitch's pattern of using CRDTs for live collaborative editing/branching while squashing clean milestones into Git keeps repository size bounded.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`@inkandswitch/bijoux` + Automerge Webviewer)**: `@inkandswitch/bijoux` provides typed-array batch decoding (`BigUint64Array`, `Uint32Array`) suitable for browser-based `id` sync clients and ROC Arcade level/replay viewers, while Backstitch-style one-click playable branch URLs align directly with static Wasm arcade builds.
- **Android (Launchpad)**: `no_std` + `#![forbid(unsafe_code)]` makes `bijoux` safe for Launchpad's Rust core (and a Java/JNI community port exists if JVM-side decoding is ever needed).

## 6. Evidence Classification

### Verified Facts

- Backstitch (Ink & Switch, notebook dated Nov 10, 2025; Paul Sonnentag, Nikita Zatkovich, Lilith Duncan, Geoffrey Litt) uses Automerge to store structured Godot scene trees, guaranteeing loadable scenes after merge, and provides a dual-linked viewport + sidebar visual diff UI; concurrent single-property conflicts and move-vs.-delete / concurrent child-insertion spatial invariants remain open research problems ([Ink & Switch Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)).
- `inkandswitch/bijou` deprecates standalone `bijou32`, `bijou64` (`0.2.x`), and `bijou128` in favor of unified `bijoux` (`v0.3.2`) and `bijoux_wasm` (`@inkandswitch/bijoux`), preserving byte-for-byte wire compatibility with `bijou64` (`0x00..=0xF7` direct, `0xF8..=0xFF` tag + 1–8 BE offset bytes, e.g., `300u64` → `[0xF8, 0x34]`), with non-wire-compatible widths (`u32`: 252/5 B, `u64`: 248/9 B, `u128`: 240/17 B), `no_std`, `#![forbid(unsafe_code)]`, MSRV `1.90.0`, dual MIT/Apache-2.0, non-memcomparable zigzag `i64`, and `bench:shootout` / `bench:gungraun` suites ([inkandswitch/bijou](https://github.com/inkandswitch/bijou)).

### Vendor / Project Claims

- Endless Studios (June 10, 2026) and the Godot Asset Store listing for Backstitch `v3.0.3-alpha` (Oct 19, 2026) report persistent cross-session history, non-destructive reverts, in-editor branching/merging, offline sync, and one-click shareable playable links ([Endless Studios Blog](https://access.endlessstudios.com/blog/backstitch-real-time-collaboration-plugin-godot), [Godot Asset Store](https://store.godotengine.org/asset/inkandswitch/backstitch/)).

### Speculation & Open Benchmark Questions

- Throughput of `bijoux::u64` vs. LEB128 and QUIC varints on 1M-entry `id` sync frames in both native Rust and Wasm should be measured directly via `inkandswitch/bijou`'s `bench:shootout` and `bench:gungraun` harnesses before locking in `id`'s v2 envelope codec.
- Which ROC Arcade level/tilemap schemas justify structured CRDT branching (multi-author level editors, dialogue/item graphs) vs. plain Git commits (single-file `App.roc` game logic) should be scoped to data-heavy cartridges first.

## 7. Primary Citations

1. [Ink & Switch: Backstitch Notebook (Nov 10, 2025)](https://www.inkandswitch.com/project/backstitch/notebook/) — Automerge scene trees, Git text-conflict failure mode, dual-linked viewport/inspector visual diff UI, and open spatial CRDT invariants.
2. [GitHub: `inkandswitch/bijou` (`bijoux` v0.3.2 & `bijoux_wasm`)](https://github.com/inkandswitch/bijou) — Deprecation of `bijou64`, unified `bijoux` crate, exact wire format & examples, width incompatibility, `no_std`/`forbid(unsafe_code)`/MSRV `1.90.0`, `@inkandswitch/bijoux` JS/Wasm API, community ports, and `criterion`/`gungraun` benchmarks.
3. [Endless Studios: Backstitch Public Alpha Announcement (June 10, 2026)](https://access.endlessstudios.com/blog/backstitch-real-time-collaboration-plugin-godot) — Public alpha collaboration features, branching/merging, and one-click shareable playable links.
4. [Godot Asset Store: Backstitch (`v3.0.3-alpha`, Oct 19, 2026)](https://store.godotengine.org/asset/inkandswitch/backstitch/) — Release version and distribution details.

## Supplemental: Relevance to `developing-today/code`

- **`id`**: Adopt **`bijoux` (`v0.3.2`, `bijoux::u64`)**—not deprecated `bijou64`—for canonical integer encoding in signed `id` sync envelopes, Merkle-DAG headers, and capability tokens so non-canonical varint malleability is impossible by construction; verify `rustc >= 1.90.0` across workspace targets and keep range-indexed keys on unsigned `bijoux::u64` (never zigzag `i64`).
- **ROC Arcade & Roc**: Apply Backstitch's structured-CRDT + Git-milestone split to data-driven level/tilemap/scene assets (JSON/CBOR/Automerge) while keeping pure `App.roc` gameplay logic in Git; pair with Wasm preview builds for one-click playable branch links.
- **Super**: Super's web/desktop workspace can import `@inkandswitch/bijoux` (`decodeAllU64` → `BigUint64Array`) to decode `id` sync frames identically in browser Wasm and native Rust, and prototype a dual-linked visual diff overlay for collaborative ROC Arcade level editing.
- **Launchpad (Android) & Fleet**: Launchpad benefits directly from `bijoux`'s `no_std` + `#![forbid(unsafe_code)]` footprint on mobile, while Fleet CI can run `bijoux` `gungraun` instruction-count regression benchmarks alongside `id` codec fuzzers.
