# Chipmunk2D & Munk2D (2025–2026): C99 MIT 2D Rigid-Body Physics, Pymunk `7.2.0+` Fork (268 Commits Ahead), Optional AVX2 Double-Precision Contact Solver & Comparison vs. Box2D v3 and Rapier `0.30`

- **Catalog lane**: Games & Engines (Lane 1)
- **Batch**: `research-library-lane1-b203-v1`
- **Status**: `r2` deep-dive reference (verified against `vibloteket/munk2d`, `viblo/pymunk`, and `slembcke/Chipmunk2D` primary documentation as of December 2026)
- **Scope**: **Chipmunk2D** (C99, MIT) and its actively maintained fork **Munk2D** (`viblo/Munk2D`, powering **Pymunk `7.2.0+`**) — architecture, zero-dependency C99 footprint, optional x86-64 AVX2 double-precision contact solver, ABI stability trade-offs, and comparison against [Box2D v3](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md), [Rapier `0.27`–`0.30`](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md), [Avian Physics](./avian-physics-04-to-08-2025-2026-ecs-native-bevy-020-obvhs-ccd-rework-and-rapier-tradeoffs-2026.md), and [Jolt Physics](./jolt-physics-v53-to-v57-2025-2026-cpp17-multicore-cross-platform-determinism-soft-bodies-wasm-and-joltc-zig-rust-bindings-vs-rapier-and-box3d-for-roc-arcade-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

**Chipmunk2D** (originally by Scott Lembcke, MIT-licensed plain C99) has been one of the classic lightweight 2D rigid-body physics engines alongside Box2D for over 15 years. Because upstream `slembcke/Chipmunk2D` moved into slow maintenance, Victor Blomqvist (author of **Pymunk**) launched **`Munk2D`** (`github.com/viblo/Munk2D` / `vibloteket/munk2d`), a friendly MIT fork now **268 commits ahead** of upstream `Chipmunk2D:master`, powering **Pymunk `7.2.0+`** and adding a portable CMake/`ctest` suite plus an **optional AVX2 double-precision contact solver** ([Munk2D GitHub](https://github.com/viblo/Munk2D); [Pymunk Changelog, Nov 22, 2026](https://www.pymunk.org/en/latest/changelog.html)).

For **ROC Arcade (`#28437`)** and `developing-today/code`:

1. **Keep Rapier `0.30` and Box2D v3 as the primary ROC Arcade 2D physics engines**: **Rapier `0.30`** gives us pure-Rust `no_std`, `serde` deterministic rollback snapshots, and zero C-FFI overhead ([sibling](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)); **Box2D v3** gives us C11 SIMD + multi-threaded Soft Step stacking stability ([sibling](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)).
2. **Use Chipmunk2D / Munk2D only for ultra-minimal C99 targets or Python/Pymunk rapid prototyping**: If a C-only/retro target needs a tiny zero-dependency C99 2D solver—or if an arcade mechanic or RL bot is prototyped in Python via Pymunk—Munk2D is remarkably fast to build and integrate.
3. **Borrow Chipmunk/Munk2D's ergonomic arcade collision-callback design**: Its user-defined collision-type pairs, per-contact impulse retrieval (driving impact SFX volume/pitch), and clean one-way platform / buoyancy hooks are an ideal API blueprint for ROC Arcade's pure-Roc physics host interface.

---

## 2. Chipmunk2D → Munk2D Architecture & 2025–2026 Evolution

### 2.1 Core Engine Design

- **Pure C99, Zero External Dependencies**: Requires only the standard C library, compiles cleanly with `cmake -B build -S . -DBUILD_DEMOS=OFF -DBUILD_TESTING=ON`, and ships a portable C test suite (`ctest`) without needing GLUT/X11 demo dependencies ([Munk2D README](https://github.com/viblo/Munk2D)).
- **Solver & Broadphase**: Uses Erin Catto's contact-persistence impulse solver, body sleeping for idle islands, a persistent contact graph across colliding bodies, and spatial queries (nearest-point, segment raycasts, shape queries, and AABB queries).
- **Rich Arcade Primitives**: Circles, line segments, convex polygons, collision filtering (bitmask layers, exclusion groups, and typed collision callbacks), collision impulse queries (for sound/particle intensity), and joint callbacks (for breakable or animated joints).

### 2.2 Munk2D Fork Divergence (268 Commits Ahead of `slembcke/Chipmunk2D`)

- **Optional AVX2 Contact Solver (`x86-64`, Double Precision)**: Munk2D adds an optional AVX2-accelerated contact solver for double-precision `x86-64` builds. It is isolated in a separate translation unit (kept separate from cross-ISA LTO), gated behind `-DMUNK2D_ENABLE_AVX2_CONTACT_SOLVER=OFF` at build time, and requires **explicit per-space runtime opt-in** so the portable baseline solver remains the default ([Munk2D README](https://github.com/viblo/Munk2D)).
- **Pymunk `7.2.0+` Primary Driver**: Pymunk formally switched from upstream Chipmunk2D to Munk2D and ported a new benchmark suite largely from Box2D ([Pymunk Docs, Nov 24, 2026](https://buildmedia.readthedocs.org/media/pdf/pymunk/latest/pymunk.pdf); [Pymunk GitHub](https://github.com/viblo/pymunk)).
- **Explicit Trade-Offs & Failure Modes**:
  - **No ABI Stability Guarantee**: Munk2D explicitly states it does _not_ aim for ABI stability between versions and relaxes strict API compatibility compared to upstream Chipmunk2D.
  - **Target Coverage Risk**: Testing happens primarily through Pymunk (Windows/Linux/macOS via CFFI); non-Pymunk bindings such as Objective-C/iOS wrappers are untested and may drift.
  - **No Multi-Threaded Solver or Built-In Rollback Snapshots**: Unlike Box2D v3 (multi-threaded C11 task graph) or Rapier `0.30` (`serde` full-world snapshots + `enhanced-determinism`), Chipmunk2D/Munk2D is single-threaded per space and requires manual state serialization for netcode rollback.

---

## 3. Comparison Matrix: Chipmunk2D / Munk2D vs. Box2D v3 vs. Rapier `0.30` vs. Avian

| Dimension                      | Chipmunk2D / Munk2D (2026)                                                           | Box2D v3 (2024–2026)                                      | Rapier `0.30` (2025–2026)                                  | Avian `0.4`–`0.8` (2025–2026)                 |
| :----------------------------- | :----------------------------------------------------------------------------------- | :-------------------------------------------------------- | :--------------------------------------------------------- | :-------------------------------------------- |
| **Language & License**         | Plain **C99** (**MIT**)                                                              | **C11** (**MIT**) + `box2d-rust`                          | Pure **Rust** (**Apache-2.0**)                             | Pure **Rust** / Bevy ECS (**MIT/Apache-2.0**) |
| **SIMD & Threading**           | Single-threaded; optional **AVX2** double-precision contact solver (`Munk2D` opt-in) | **SIMD + multi-threaded** Soft Step solver                | SIMD (`enhanced-determinism` option) + Rayon parallel      | Bevy ECS parallel schedule + OBVH             |
| **Cross-Platform Determinism** | Same-ISA single-threaded (no built-in cross-ISA guarantee)                           | Deterministic C11 (same-platform; cross-platform caveats) | **First-class `enhanced-determinism`** + `serde` snapshots | Deterministic scheduling in Bevy              |
| **Wasm & Android 16 KB**       | Compiles via Emscripten/NDK (C99 FFI required)                                       | Compiles via Emscripten/NDK (C11 FFI required)            | **Native `no_std` + Wasm + Android** (zero C FFI)          | Native Rust/Bevy (Wasm/Android)               |
| **Best Fit for ROC Arcade**    | Minimal C99 hosts & Python/Pymunk prototyping                                        | High-stacking 2D rigid-body games                         | **Default ROC Arcade 2D/3D engine** (rollback & Wasm)      | Bevy-based arcade titles                      |

---

## 4. Concrete Takeaways for ROC Arcade (`#28437`)

1. **Standardize Production ROC Arcade Titles on Rapier `0.30` (Default) or Box2D v3 (Heavy Stacking)**: Both are already evaluated in our [Box2D v3 vs. Rapier `0.30` starter](./box2d-v3-and-box2d-rust-vs-rapier-030-for-roc-arcade-2d-physics-starter.md), avoiding Munk2D's lack of ABI stability and C-FFI marshaling overhead across WebAssembly and Android.
2. **Adopt Chipmunk's Collision-Event & Impulse-Reporting Ergonomics in the Roc Host ABI**: Expose `(body_a, body_b, collision_type_pair, normal_impulse, tangent_impulse)` records from the Rust/Rapier host into pure Roc so arcade games get one-way platforms, breakable joints, and impulse-scaled audio triggers without leaking solver internals.
3. **Isolate Optional SIMD Solvers Behind Explicit Opt-In Flags**: Munk2D's separation of its optional AVX2 contact solver into a dedicated translation unit (excluded from cross-ISA LTO, opt-in per space) is a clean pattern whenever deterministic replay requires guaranteeing identical baseline math across x86-64, ARM64, and Wasm.

---

## 5. Sources & References

1. [GitHub — `viblo/Munk2D` (`vibloteket/munk2d`)](https://github.com/viblo/Munk2D) — Verified friendly fork of `slembcke/Chipmunk2D` (268 commits ahead), MIT license, C99 zero-dependency build, optional AVX2 double-precision contact solver (`-DMUNK2D_ENABLE_AVX2_CONTACT_SOLVER=OFF`), and ABI non-stability policy.
2. [Pymunk Changelog (Nov 22, 2026)](https://www.pymunk.org/en/latest/changelog.html) — Verified Pymunk migration from upstream Chipmunk2D to Munk2D.
3. [GitHub — `viblo/pymunk`](https://github.com/viblo/pymunk) — Verified MIT Pythonic wrapper over Munk2D via CFFI (`2007–2026`).
4. [Pymunk Documentation PDF (Nov 24, 2026)](https://buildmedia.readthedocs.org/media/pdf/pymunk/latest/pymunk.pdf) — Verified Munk2D foundation and new Box2D-ported benchmark suite.
5. [`galilai-group/stable-envs` Third-Party Notices](https://github.com/galilai-group/stable-envs/blob/main/THIRD_PARTY_NOTICES.md) — Verified Pymunk `7.2.0` shipping Munk2D.

### Related Sibling Catalog References

- [Box2D v3 (2024–2026): C11 SIMD, Soft Step, Multithreaded Determinism & `box2d-rust`](./box2d-v3-2024-2026-c11-simd-soft-step-multithreaded-determinism-and-box2d-rust-2026.md)
- [Box2D v3 & `box2d-rust` vs. Rapier `0.30` for ROC Arcade 2D Physics](./box2d-v3-and-box2d-rust-vs-rapier-030-for-roc-arcade-2d-physics-starter.md)
- [Rapier `0.27`–`0.30` (2025–2026): Pure-Rust `no_std`, Enhanced Determinism & `serde` Snapshots](./rapier-027-to-030-2025-2026-rust-physics-no-std-voxels-enhanced-determinism-serde-snapshots-and-bevy-rapier-archival-2026.md)
- [Avian Physics `0.4`–`0.8` (2025–2026): ECS-Native Bevy Physics, OBVHs & Rapier Trade-Offs](./avian-physics-04-to-08-2025-2026-ecs-native-bevy-020-obvhs-ccd-rework-and-rapier-tradeoffs-2026.md)
- [Jolt Physics `v5.3`–`v5.7` (2025–2026): Multicore Cross-Platform Determinism, Wasm & `joltc` Bindings](./jolt-physics-v53-to-v57-2025-2026-cpp17-multicore-cross-platform-determinism-soft-bodies-wasm-and-joltc-zig-rust-bindings-vs-rapier-and-box3d-for-roc-arcade-2026.md)
