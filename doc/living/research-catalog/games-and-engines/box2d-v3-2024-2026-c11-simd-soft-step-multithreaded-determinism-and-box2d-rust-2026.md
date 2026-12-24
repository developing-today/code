# Box2D v3.0–v3.1+ & `box2d-rust` (2024–2026): C11 SIMD, Soft Step Solver, Graph Coloring & Cross-Platform Determinism

- **Slug**: `box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [Box2D v3 / `box2d-rust` vs Rapier 0.30 for ROC Arcade 2D Physics (Starter)](./box2d-v3-and-box2d-rust-vs-rapier-030-for-roc-arcade-2d-physics-starter.md)
  - [Rapier 0.27–0.30 Rust Physics, Enhanced Determinism & Snapshots](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
  - [GGPO Rollback Netcode Determinism & Snapshot Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)

## 1. Architecture & Data-Oriented C11 Rewrite

Box2D v3.0 (released August 11, 2024 by Erin Catto, followed by `v3.1.0` in April 2025, `v3.1.1` in June 2025, and major 2026 additions) is a ground-up **C11** rewrite replacing Box2D v2.4's C++ OOP hierarchy with a flat handle-based API of structs, enums, and functions (IDs replace raw pointers to eliminate double-frees and dangling references) ([Releasing Box2D 3.0](https://box2d.org/posts/2024/08/releasing-box2d-3.0/), [Box2D Releases](https://github.com/erincatto/box2d/releases)).

- **Soft Step Solver (`TGS_Soft`)**: Replaces v2.4's NGS block solver with soft constraints plus sub-stepping, handling higher mass ratios, longer joint chains, and larger piles more stably while trading a slight margin on tall vertical box stacks ([Releasing Box2D 3.0](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)).
- **Graph Coloring & 4-Wide SIMD**: Inspired by `bepu` and _Noita_'s large-pile workloads, Box2D v3 partitions constraints via graph coloring so independent colors execute in parallel across worker threads and 4-wide SIMD lanes (custom SSE2/NEON replacing `SIMDE` in `v3.1`, with SSE2 as default over AVX2; kinematic bodies are treated like static bodies during coloring in 2026) ([Box2D v3.1 Release Notes](https://box2d.org/documentation/md_release__notes__v310.html), [Box2D Releases](https://github.com/erincatto/box2d/releases)).
- **Hybrid Speculative + TOI Continuous Collision**: Removes polygon skins (eliminating visual gaps), natively supports rounded polygons, runs cleanly in parallel, and prevents nearly all dynamic-vs-static tunneling without heavy movement pauses ([Releasing Box2D 3.0](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)).
- **2025–2026 Feature Expansion**: Adds optional double precision (`BOX2D_DOUBLE_PRECISION`) for worlds beyond ~20 km, **experimental recording/replay and world snapshots**, contact recycling, dynamic character mover + pogo joints, breakable joint events, one-sided chain shapes with per-segment materials, **machine-readable JSON API descriptions in `api/`** (one per precision) for automated FFI binding generators, and **Swift and Zig builds in CI** ([Box2D Releases](https://github.com/erincatto/box2d/releases)).

## 2. Determinism Engineering (Multithreaded & Cross-Platform)

Erin Catto documented a rigorous CI-enforced determinism strategy that directly informs rollback netplay and replay verification ([Box2D Determinism](https://box2d.org/posts/2024/08/determinism/)):

- **Bit-Array Contact Ordering (No Nondeterministic Atomics)**: Because worker threads racing to append broad-phase contacts to a shared array via atomics/mutexes would randomize solver order, each worker populates a thread-local bit array that the main thread merges via bitwise OR—preserving creation-order determinism across arbitrary thread counts without sorting.
- **Cross-Platform IEEE-754 + Hand-Rolled Transcendentals**: Instead of fixed-point math, Box2D v3 achieves bit-for-bit cross-platform determinism across x64 and ARM (MSVC, GCC, Clang) using hand-rolled `b2Atan2` and `b2ComputeCosSin` verified on every PR by the `Falling Hinges` CI test (checking sleep step `310` and transform hash `0x5e70e5fe`).
- **World-Creation Caveat**: Reusing a world after destroying/recreating bodies can alter internal pool free-list order; full algorithmic repeatability requires recreating the world cleanly or using deterministic snapshots.

## 3. Pure-Rust Port (`box2d-rust 1.4.0`) & Benchmarks

- **C11 Baseline (`v3.0` vs `v2.4`)**: Author tests report v3 single-threaded performance is **>2× faster than v2.4**, scaling well across cores that share L2/L3 cache ([Releasing Box2D 3.0](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)).
- **`box2d-rust 1.4.0` (Sep 2026, `crates.io`)**: A complete, safe pure-Rust port of Box2D v3.1 passing all **132 C unit tests** in both `f32` and `f64` (`double-precision`) modes while preserving bit-for-bit determinism (porting `b2Atan2` and `b2ComputeCosSin` verbatim rather than calling `std` trig) and compiling cleanly to Wasm via `wasm-pack` ([box2d-rust on crates.io](https://crates.io/crates/box2d-rust)).
  - **Benchmarks vs. C reference (`rustc 1.91.0` vs MSVC `/O2`, Intel i7-7660U, Jul 2026)**: Porting C's 4-wide `b2FloatW` contact solver as safe `[f32; 4]` lane-wise Rust plus fat LTO brought geometric-mean runtime to **~1.25× of MSVC C** (with pyramid scenes at ~1.45× due to autovectorization vs. hand-written SSE2 intrinsics; currently serial without C's work-stealing thread pool).

## 4. Failure Modes & Cross-Platform / Wasm / Android Implications

- **Bullet vs. Dynamic Tunneling**: Author notes dynamic-vs-static tunneling is nearly eliminated, whereas bullet tunneling against kinematic/dynamic bodies is less robust than pure TOI.
- **Wasm & Android**: C11 Box2D ships initial Emscripten support (`v3.1`), while `box2d-rust` provides zero-C-toolchain `wasm32` and Android ARM64 compilation with identical deterministic hashes—ideal for cross-platform web + mobile arcade play.

## 5. Concrete Relevance to ROC Arcade (`#28437`) & `id`

- **ROC Arcade 2D Physics Backend**: For physics-heavy ROC Arcade titles (pinball, pool, platformers, brick-breakers), `box2d-rust` offers a pure-Rust, `wasm32`-ready, bit-for-bit cross-platform deterministic 2D solver with built-in snapshot/replay direction—complementing or simplifying `Rapier 0.30` when 2D-only ergonomics and minimal binary size matter.
- **Roc / Zig FFI**: Box2D v3's flat C11 handle API and machine-readable `api/` JSON specs make generating safe Roc or Zig host bindings straightforward.

## 6. Primary Citations & Links

1. [Releasing Box2D 3.0 (Erin Catto, Aug 2024)](https://box2d.org/posts/2024/08/releasing-box2d-3.0/)
2. [Box2D Determinism Engineering (Erin Catto, Aug 2024)](https://box2d.org/posts/2024/08/determinism/)
3. [Box2D v3.1 Release Notes](https://box2d.org/documentation/md_release__notes__v310.html)
4. [erincatto/box2d GitHub Releases (through Oct 2026)](https://github.com/erincatto/box2d/releases)
5. [box2d-rust 1.4.0 on crates.io (Sep 2026)](https://crates.io/crates/box2d-rust)
