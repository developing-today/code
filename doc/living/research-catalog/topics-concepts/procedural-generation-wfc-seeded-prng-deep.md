---
created: 2026-12-21
last-modified: 2026-12-21
revision: 1
---

# Deterministic Procedural Generation: Wave Function Collapse (WFC) & Cross-Platform Seeded PRNGs

- **Status:** `Deep Research Complete`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`, `#28438`
- **Related Entries:** [`zkvm-lockstep-replay-formats.md`](zkvm-lockstep-replay-formats.md), [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`retroachievements-memory-triggers-hardcore.md`](../protocols-standards/retroachievements-memory-triggers-hardcore.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview & Motivation

Daily-seed arcade challenges, competitive roguelikes, and verifiable lockstep replays (`id.run/v1`, `#28438`) require **bit-identical procedural level generation** across x86_64, ARM64, and Wasm32 from a compact seed. **Wave Function Collapse (WFC)** (Maxim Gumin, 2016) provides expressive local-constraint tile/level synthesis, but naive WFC and PRNG implementations routinely break cross-platform determinism through floating-point entropy tie-breaking, unordered hash-map iteration, or unstable stdlib RNGs.

## 2. Architecture: WFC Constraint Solving & Seeded PRNGs

### Wave Function Collapse (Overlapping vs. Simple Tiled)

WFC formulates level synthesis as a Constraint Satisfaction Problem (CSP) using **AC-4 arc-consistency propagation** (Mohr & Henderson 1986, extending Paul Merrell's AC-3 Model Synthesis, 2009):

1. **Initialization**: Every grid cell holds a bitset of all allowed tile/pattern states (derived either from explicit tile-edge socket rules in the **Simple Tiled Model**, or automatically extracted `N×N` pixel/tile neighborhoods in the **Overlapping Model**).
2. **Observation**: Select the unobserved cell with the **minimal nonzero Shannon entropy** ($H = -\sum p_i \log p_i$, or simple remaining-domain count for uniform weights), then collapse it to a single pattern sampled from its weighted distribution.
3. **Propagation**: Propagate adjacency removals iteratively via AC-4 support counters until fixpoint.
4. **Contradiction Handling**: If any cell's domain becomes empty, either restart with a derived sub-seed (`seed + attempt`) or backtrack to the last decision point (as in Boris the Brave's DeBroglie library).

### Cross-Platform Deterministic PRNGs & Coordinate Hashing

- **Stream PRNGs**: Pin an explicit, versioned algorithm (`PCG32`, `Xoshiro256++`, `SplitMix64`, or `ChaCha8`) inside pure game/simulation code — **never** depend on `rand::thread_rng()`, `Math.random()`, or `StdRng` (whose underlying algorithm can change across crate major versions).
- **Stateless Coordinate Hashing**: For infinite or chunked worlds (caves, dungeons, starfields), hash `(seed, chunk_x, chunk_y, layer)` with `BLAKE3` or `xxHash64` rather than consuming a single global RNG stream, so out-of-order chunk loading never alters distant terrain.

## 3. Design Trade-Offs & Failure Modes

1. **Floating-Point Entropy Tie-Breaking Divergence**: Maxim Gumin's reference WFC breaks entropy ties by adding tiny `f64` random noise (`rng * 1e-6`) to `sum_p_log_p`. Subtle `libm` `log()` ULP differences between glibc, musl, macOS, and Wasm32 can flip which cell collapses first, diverging the entire map. **Mitigation**: Use **integer-only fixed-point entropy** (or precomputed integer `weight * log2_q16(weight)` lookup tables) and break ties strictly by `(entropy_int, prng_u32_tiebreak, cell_index)`.
2. **Unordered Iteration (`HashMap` / `HashSet`)**: Iterating a randomized-hash `HashMap` (Rust's default `SipHash`) during constraint propagation or tile-rule extraction breaks determinism immediately. **Mitigation**: Store tile rules in contiguous `Vec` / `BTreeMap` structures indexed by deterministic integer IDs.
3. **Global Structure Blindness**: Pure local-adjacency WFC guarantees valid local joins (roads connect, walls close) but cannot natively guarantee global reachability (e.g., an unbroken path from spawn to exit). **Mitigation**: Combine WFC with a coarse macro-layout pass (critical-path rooms/corridors pre-pinned as fixed boundary constraints) and a post-generation BFS reachability validator that retries with `attempt + 1` on failure.
4. **Contradiction Stalls on Large Grids**: Overlapping WFC on large `N×N` grids without backtracking can enter high contradiction rates; bound retry budgets (`max_attempts = 16`) and fall back to a deterministic macro-generator if exhausted.

## 4. Concrete Relevance to `developing-today/code`

- **ROC Arcade Daily Seeds (`#28437`, `#28438`)**: Standardize on a single pinned integer PRNG (`SplitMix64` / `PCG32`) + integer-only WFC tie-breaking across all 298+ ROC Arcade catalog apps so `score-verifier.mjs` and peer Wasm replays generate bit-identical levels from `(date_seed, validator_id)`.
- **Macro-Constraint + WFC Hybrid**: Ideal for dungeon crawlers, bomber arenas, and platformer stages where spawn/exit reachability is mathematically required for fair leaderboard competition.

## 5. Verification & Evidence Classification

- **Verified Facts**: Maxim Gumin's WFC implements AC-4 arc consistency (Mohr & Henderson 1986) over overlapping `N×N` patterns or simple tiled adjacency rules, selecting minimal nonzero Shannon entropy cells and halting/restarting on empty-domain contradictions; Boris the Brave's DeBroglie adds backtracking, hex grids, and global chiseling constraints.
- **Engineering Guidance**: Integer/fixed-point entropy tables and deterministic `Vec`/`BTreeMap` ordering eliminate cross-ISA `libm` and `HashMap` seed drift.

## 6. Primary Sources & Citations

- Maxim Gumin, `mxgmn/WaveFunctionCollapse` Repository: https://github.com/mxgmn/WaveFunctionCollapse
- Boris the Brave, _Wave Function Collapse Explained_ (April 2020): https://www.boristhebrave.com/2020/04/13/wave-function-collapse-explained/
