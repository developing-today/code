# Yarn Spinner 3.0–3.3.2 (Saliency, Storylets & Async VM) & Inkle `ink` / `bladeink` v2.1.0 (`no_std`, `.inkb` Flash Images & Seeded Determinism) vs. Ren'Py for ROC Arcade and `id` (2026)

- **Catalog Lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`, `Refs #28437`)
- **Primary Targets**: `doc/roc-arcade-program/` (deterministic narrative cartridges, dialogue VMs, replay/rollback-safe branching state), `id` (local-first Rust interactive fiction / tool-assisted narrative & branching workflows)
- **Related Catalog Reports**:
  - [Ren'Py Deterministic Rollback, Traceback Autosave & Automated Narrative Testing (Starter)](./starter-renpy-deterministic-rollback-traceback-autosave-and-automated-narrative-testing-2026.md)
  - [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
  - [WASM-4 & Firefly Zero: 64 KB WebAssembly Fantasy Consoles & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [Arduboy FX & Thumby Color (RP2350): Ultra-Constrained Flash Cartridges](./arduboy-fx-and-thumby-color-rp2350-ultra-constrained-flash-cartridge-and-micro-handheld-contracts-2026.md)
  - [OpenMW 0.49–0.51: Sandboxed `openmw-lua`, VFS Overlays & GPLv3 Boundary](./openmw-049-to-051-2025-2026-cpp-osg-sandboxed-openmw-lua-dehardcoded-combat-vfs-overlay-android-forks-and-gplv3-boundary-for-roc-arcade-2026.md)
  - [Bevy 0.16–0.20: ECS Relationships, GPU-Driven Rendering & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

Interactive narrative, branching dialogue, RPG quest state, and tutorial/attract-mode scripts are a recurring fault line for deterministic game hosts like **ROC Arcade** (`#28437`): full visual-novel engines like **Ren'Py** couple presentation, Python scripting, and rollback tightly together, while ad-hoc JSON trees quickly collapse once writers need conditional storylets, stateful visit counters, localization tables, or deterministic save/replay snapshots.

Between 2025 and December 2026, the two dominant open-source narrative scripting ecosystems—**Yarn Spinner** (`v3.0` through `v3.3.2`) and **Inkle's `ink`** (alongside its pure-Rust **`bladeink` v2.1.0**, TypeScript **`inkjs` v2.4.0**, and C++ **`inkcpp` / `inkcpp-py` v0.1.12** runtimes)—diverged along an architectural boundary that directly informs ROC Arcade and `id`:

| Dimension                               | Yarn Spinner 3.0–3.3.2 (C# Reference + Rust Port)                                                                              | Inkle `ink` 1.2.x + `bladeink` v2.1.0 (Rust)                                                                                                                         | `inkjs` v2.4.0 (TS/JS) & `inkcpp` (C++)                                                   | Ren'Py (Python Visual Novel Engine)                                |
| :-------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------- | :----------------------------------------------------------------- |
| **Core Model**                          | Node-based dialogue + **Storylets & Saliency** (`Node Groups`, `Line Groups`, `when:`, `once`, `Detour`)                       | Prose-first **weave & knot/stitch/tunnel** flow VM with `LIST` state machines                                                                                        | Full `ink` JSON/binary runtimes for web (`inkjs`) and C++/Unreal/Python (`inkcpp`)        | Full visual-novel engine (Python + ATL + built-in rollback)        |
| **Execution Architecture (2026)**       | **Async everywhere (`v3.3`)**: `ValueTask`, `IDialogueResponder`, cancellable async functions & commands (`CancellationToken`) | **Synchronous step-by-step pull VM** (`Story::new_with_seed`, explicit `set_time_source` clock)                                                                      | Pull VM (`inkjs` pure-player or `inkjs/full` compiler; `inkcpp` JSON -> binary compiler)  | Engine-owned main loop & Python pickle/rollback log                |
| **Rust / `no_std` / Embedded Fit**      | `yarnspinner` / Bevy crate on crates.io (C# 3.3 parity lags)                                                                   | **First-class**: `bladeink` v2.1.0 (`no_std + alloc`, `stream-json-parser`, **`.inkb` flash-resident binary images**), `bladeink-compiler`, `rinklecate`, `bink-ffi` | C++ (`inkcpp`) or JS/Wasm (`inkjs`)                                                       | None (CPython runtime)                                             |
| **Determinism & Snapshot Contract**     | Deterministic saliency strategies (`first`, `best`, `best_least_recent`); async host callbacks need careful replay boundaries  | **Fixed-seed PRNG** (`Story::new_with_seed`) + injected monotonic clock + serializable JSON state codec                                                              | Serializable JSON story state (watch upstream `inkle/ink#959` fallback-choice reload bug) | Built-in rollback, heavy Python state                              |
| **Localization & Tooling**              | **Best-in-class**: line IDs, CSV/Unity Localization table sorting (`3.2`), VS Code Graph View + `YSLS` language server         | Inky IDE, `inklecate`/`rinklecate` CLI stats (`-s`), tags on choices; localization requires external ID conventions                                                  | `npx inkjs` / `inkjs-compiler` (`-s` stats), `ink-proof` conformance suite                | Built-in Ren'Py translation blocks                                 |
| **Best Fit in `developing-today/code`** | **Storylet/saliency design reference & multi-line VO/localization workflows**                                                  | **Primary embedded narrative VM for ROC Arcade cartridges & `id` Rust/Wasm/handheld targets**                                                                        | **Web preview (`inkjs`) & C++ conformance checks (`ink-proof`)**                          | **Reference for rollback UX & automated narrative test harnesses** |

**Bottom-Line Recommendation**:

1. For **ROC Arcade** (`#28437`) and **`id`**, adopt **`bladeink` v2.1.0** (`bladeink` + `bladeink-compiler` + `rinklecate`) as the primary embedded narrative runtime when games or tools need branching prose, state machines, `no_std` Wasm/handheld cartridges (`.inkb` binary images), and deterministic seeded replay (`Story::new_with_seed` + injected monotonic clock).
2. Borrow **Yarn Spinner 3.x's Saliency & Storylet model** (declarative `when:` complexity scoring, `Node Groups`, `once` predicates, and `HasSalientContent` UI readiness queries) as a pure-data pattern for ROC Arcade's Roc-side dialogue/quest routers without taking on a .NET/C# runtime dependency.

## 2. Yarn Spinner 3.0–3.3.2 (2025–2026): Storylets, Saliency & the Async VM Rework

Yarn Spinner ([Yarn Spinner 3.1 FAQ](https://docs.yarnspinner.dev/3.1/faq), [YarnSpinner Core Releases](https://github.com/YarnSpinnerTool/YarnSpinner/releases), [YarnSpinner-Unity Releases](https://github.com/YarnSpinnerTool/YarnSpinner-Unity/releases)) underwent its largest architectural evolution between May 2025 (`3.0`) and December 2026 (`3.3.2`):

| Version           | Release Window | Headline Architectural Changes                                                                                                                                                                                                                                                                                 |
| :---------------- | :------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **3.0 – 3.1.4**   | May – Dec 2025 | Introduced **Storylets & Saliency** (`Node Groups`, `Line Groups`, `when:` headers, `once`, `Detour` commands), VS Code Graph View node-group visualization, and built-in saliency strategies.                                                                                                                 |
| **3.2.0 – 3.2.6** | Mar – Jun 2026 | Project-root-relative `YSLS` (Yarn Spinner Language Server) paths with instance-command subtype hints, `YarnNodeParameterAttribute` / `YarnEnumParameterAttribute`, Unity Localization line-order table sorting, `NodeDebugInfo.Range` / `IsImplicit`, and `Dialogue.HasSalientContent(nodegroup)`.            |
| **3.3.0 – 3.3.2** | Dec 2026       | **Async everywhere**: `StartDialogue`/`Start` return `ValueTask`; **`IDialogueResponder`** replaces handler delegates and `Library`; **async & cancellable functions and commands** (`CancellationToken`); **undeclared functions are now compiler errors**; variadic functions; `.NET Standard 2.1` packages. |

### 2.1 Saliency & Declarative Storylet Selection

Yarn Spinner 3's standout design contribution is turning storylet selection (popularized by _Firewatch_, _Hades_, and _Left 4 Dead_ rule databases) into a first-class, statically analyzable language primitive ([Saliency Docs](https://docs.yarnspinner.dev/write-yarn-scripts/advanced-scripting/saliency), [Node Groups Docs](https://docs.yarnspinner.dev/write-yarn-scripts/advanced-scripting/node-groups)):

- **Node Groups**: Multiple nodes share the same `title:` and carry one or more `when:` headers (e.g., `when: once`, `when: always`, `when: $has_sword`). The compiler merges them into a single dispatch node and renders them in a dedicated VS Code Graph View box with condition-complexity CodeLens annotations.
- **Deterministic Complexity Scoring**:
  - `when: always` -> complexity `0`
  - `when: $a` -> complexity `1`
  - `when: $a or $b` -> complexity `2` (number of boolean operators `and`/`or`/`not`/`xor` + `1`)
  - `when: once` -> complexity `1`
  - `when: once if $a or $b` -> complexity `3`
- **Built-In Saliency Strategies (`IContentSaliencyStrategy`)**:
  - `first`: First passing item in source order (note: **undefined order if a node group is split across multiple files**—a critical determinism hazard for ROC Arcade!).
  - `best`: Highest complexity score among passing items.
  - `best_least_recent`: Sorted by fewest prior views, then highest complexity score (first tie-breaker).
  - `random_best_least_recent`: Same as above, with random tie-breaking.
- **Readiness Probing**: `Dialogue.HasSalientContent(nodegroup)` lets UI layers display a "character has something new to say" indicator without mutating VM state.

### 2.2 The v3.3 Async `IDialogueResponder` Shift & Determinism Trade-Off

In Yarn Spinner 3.3, moving from synchronous `Library` delegates to async `IDialogueResponder` (`InvokeFunction` / `HandleCommand` taking a `CancellationToken` and returning an awaitable) eliminates awkward coroutine hacks when dialogue needs to wait for animations, network lookups, or asset streaming.

However, for **deterministic replay and rollback hosts** (such as ROC Arcade's fixed-timestep host loop), suspending a dialogue VM across arbitrary host `async` tasks breaks pure-step determinism unless the host records the resolved return values in the input/event log. Additionally, while Yarn Spinner maintains C# Unity and Godot C# support (with Godot GDScript in early access, Unreal moving from Yarn Labs to Core in 2025–2026, and a community/official `yarnspinner` Rust/Bevy crate on [crates.io](https://crates.io/crates/yarnspinner/versions)), the C# reference compiler and `v3.3` async/saliency features lead non-C# runtimes by months.

## 3. Inkle `ink` & Pure-Rust `bladeink` v2.1.0 (2025–2026): `no_std`, `.inkb` Flash Images & Seeded Determinism

While Inkle's canonical `inkle/ink` repository (`v1.2.x`) has remained relatively stable with community bug triage through late 2026 ([`inkle/ink` Issues](https://github.com/inkle/ink/issues)), the **polyglot runtime ecosystem around `ink.json`** matured dramatically in 2026:

1. **`bladeink` v2.1.0 (`bladecoder/blade-ink-rs`, Oct 17, 2026)** ([crates.io](https://crates.io/crates/bladeink), [GitHub](https://github.com/bladecoder/blade-ink-rs)):
   - **Zero-.NET Pure-Rust Stack**: Ships three coordinated crates—`bladeink` (runtime), **`bladeink-compiler`** (compiles `.ink` directly to `.ink.json` in Rust without needing C# `inklecate`), and **`rinklecate`** (CLI compiler/player)—plus `bink-ffi` C bindings for non-Rust hosts (including Roc/C-ABI shells).
   - **Unified Runtime for JSON & Flash-Resident Binary Images (`.inkb`)**: Commit `#36` (late 2026) unified JSON and **`.inkb` flash-resident binary story images** under a single runtime, complete with an `assets/ink-tts-esp32` reference target and pre-execution binary validation in `rinklecate --image`.
   - **`no_std + alloc` Feature Matrix**:
     - `default` (`std`, `serde-json-parser`): Standard desktop/server targets with system seed and clock.
     - `stream-json-parser` (`default-features = false`): Runs in **`no_std + alloc`** with incremental streaming JSON parsing (note: `serde-json-parser` without `std` is a compile-time error).
     - `binary-image` (`default-features = false`): Runs in **`no_std + alloc`**, reads embedded `.inkb` images directly from ROM/flash, and retains the JSON saved-state codec.
   - **Strict Host-Controlled Determinism**:
     - `Story::new_with_seed(json, 42)` / `Story::new_from_reader_with_seed` pins the story PRNG explicitly.
     - `story.set_time_source(|| Duration::from_millis(platform_millis()))` injects a monotonic host clock for `continue_async` time-budgeting on `no_std` targets—meaning zero ambient `std::time` or OS entropy leaks into a ROC Arcade cartridge!
2. **`inkjs` v2.4.0 (Feb 17, 2026)** ([GitHub Releases](https://github.com/y-lohse/inkjs/releases)):
   - Clean package split: `inkjs` (pure runtime player), `inkjs/full` (runtime + JS compiler), `inkjs/types` (TypeScript v5 types), and `npx inkjs` / `inkjs-compiler` CLI with `-s` story statistics.
   - Ideal for browser-based `id` or ROC Arcade web cartridge previews without shipping a Rust/Wasm compiler.
3. **`inkcpp` / `inkcpp-py` v0.1.12 (Aug 31, 2026)** ([PyPI](https://pypi.org/project/inkcpp-py/)):
   - C++ runtime with JSON-to-binary compiler, Unreal plugin, and `ink-proof` conformance verification across Ink 1.1 features.

### 3.1 Verified Upstream `ink` Failure Modes & Edge Cases (2025–2026)

Any integration in ROC Arcade or `id` should test against documented upstream `inkle/ink` failure modes ([`inkle/ink` Issues](https://github.com/inkle/ink/issues)):

- **Fallback Choice Reload Bug (`inkle/ink#959`, Nov 2025)**: Fallback choices can erroneously become visible after reloading serialized story state—critical to regression-test when wiring `bladeink` save-state snapshots to ROC Arcade rewind/save-slots.
- **Integer Arithmetic Precedence (`inkle/ink#976`, Apr 2026)** & **Knot/Variable Name Collision Stack Overflow (`inkle/ink#977`, May 2026)**: Validate `.ink` scripts in CI using `rinklecate` / `bladeink-compiler` with strict naming conventions (prefix variables vs. knots) and explicit parentheses in arithmetic expressions.
- **Glue + Choice / Tag Interactions (`inkle/ink#939`, `#950`)**: Avoid combining glue (`<>`) and inline tags on the same choice line without automated golden-transcript tests.

## 4. Cross-Platform, Wasm, Handheld & Android Implications

- **WASM-4 / Firefly Zero / RP2350 Micro-Handhelds**: `bladeink`'s `no_std + alloc` + `binary-image` (`.inkb`) mode maps directly onto flash-backed ROM cartridges (see our [Arduboy FX & Thumby Color RP2350 report](./arduboy-fx-and-thumby-color-rp2350-ultra-constrained-flash-cartridge-and-micro-handheld-contracts-2026.md) and [WASM-4 & Firefly Zero report](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)), eliminating JSON parse RAM spikes at cartridge boot.
- **WebAssembly & Android 16 KB**: Because `bladeink` is pure Rust with zero C/C++ dependencies (and `bink-ffi` exposes a clean C ABI when needed), it compiles cleanly to `wasm32-unknown-unknown`, `wasm32-wasip1`, and Android `aarch64-linux-android` without .NET/Mono runtime bloat or JNI marshalling overhead.
- **Comparison to Ren'Py Rollback**: As captured in our [Ren'Py rollback starter](./starter-renpy-deterministic-rollback-traceback-autosave-and-automated-narrative-testing-2026.md), Ren'Py excels at out-of-the-box visual-novel rollback and automated playthrough scripts, but requires bundling CPython and SDL/Ren'Py's entire UI stack. By pairing `bladeink`'s seeded VM + JSON state snapshots with ROC Arcade's fixed-timestep frame log, ROC Arcade cartridges gain Ren'Py-grade narrative rewind inside a tiny Rust/Wasm host.

## 5. Concrete Adoption Plan for ROC Arcade (`#28437`) and `id`

1. **Standardize Embedded Narrative Cartridges on `bladeink` v2.1.0**:
   - Compile `.ink` assets at build time using `bladeink-compiler` / `rinklecate --image` into validated `.inkb` binary images for release builds (and `.ink.json` for hot-reload dev workflows).
   - Mandate `Story::new_with_seed` + injected monotonic host clock (`set_time_source`) so narrative evaluation never breaks ROC Arcade's deterministic replay contract.
   - Add a CI conformance check covering `inkle/ink#959` (save/reload around fallback choices) and golden transcript diffs.
2. **Adopt Yarn Spinner 3's Saliency Complexity Scoring as a Pure-Data Pattern**:
   - For ROC Arcade games with emergent bark/quest/storylet selection (where prose-weave `.ink` files become unwieldy), implement a lightweight Roc/Rust storylet selector modeled directly on Yarn Spinner 3's deterministic complexity formula (`always = 0`, `once = +1`, `expr = bool_ops + 1`) with `best_least_recent` tie-breaking and an explicit source-order key (avoiding Yarn Spinner's cross-file `first` nondeterminism).
3. **Use `inkjs` v2.4.0 for Zero-Install Browser Playtesting**:
   - In `id` or web-hosted ROC Arcade design docs, embed `inkjs` (pure player) for instant writer playtesting of `.ink.json` artifacts before compiling `.inkb` cartridge images.

## 6. Primary References

- [Yarn Spinner 3.1 FAQ](https://docs.yarnspinner.dev/3.1/faq) — Core components, Yarn Labs roadmap (Unity, Godot, Rust/Bevy, Unreal), licensing, and Yarn Spinner 3 feature overview.
- [Yarn Spinner Core Releases (`v3.1` – `v3.3.2`)](https://github.com/YarnSpinnerTool/YarnSpinner/releases) — Async `ValueTask` VM, `IDialogueResponder`, cancellable functions/commands, undeclared-function errors, `HasSalientContent`, and `.NET Standard 2.1`.
- [Yarn Spinner for Unity Releases (`v3.2.1` – `v3.3.2`)](https://github.com/YarnSpinnerTool/YarnSpinner-Unity/releases) — Localization table sorting, relative `YSLS` paths, subtype hints, and `IAsyncTypewriter`.
- [Yarn Spinner Saliency Documentation](https://docs.yarnspinner.dev/write-yarn-scripts/advanced-scripting/saliency) — Complexity scoring rules, built-in saliency strategies (`first`, `best`, `best_least_recent`, `random_best_least_recent`), and `IContentSaliencyStrategy`.
- [Yarn Spinner Node Groups Documentation](https://docs.yarnspinner.dev/write-yarn-scripts/advanced-scripting/node-groups) — `when:` headers, `once` predicates, and Graph View grouping.
- [`bladeink` v2.1.0 on crates.io (Oct 17, 2026)](https://crates.io/crates/bladeink) & [`bladecoder/blade-ink-rs` GitHub](https://github.com/bladecoder/blade-ink-rs) — Pure-Rust `bladeink`, `bladeink-compiler`, `rinklecate`, `bink-ffi`, `no_std + alloc`, `.inkb` flash-resident binary images, `Story::new_with_seed`, and `set_time_source`.
- [`y-lohse/inkjs` Releases (`v2.4.0`, Feb 17, 2026)](https://github.com/y-lohse/inkjs/releases) — Pure-player vs. `inkjs/full`, TypeScript v5 types, and `inkjs-compiler` CLI stats.
- [`inkcpp-py` v0.1.12 on PyPI (Aug 31, 2026)](https://pypi.org/project/inkcpp-py/) — C++ Ink runtime, JSON-to-binary compiler, and `ink-proof` conformance testing.
- [`inkle/ink` GitHub Issues](https://github.com/inkle/ink/issues) — Upstream edge cases (`#959` fallback choice reload, `#976` integer precedence, `#977` knot/variable collision).
