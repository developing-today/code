---
slug: bevy-subsecond-ecs-hotpatching-workflow
title: "Bevy + Dioxus subsecond Rust ECS Hotpatching for Rapid Arcade Iteration"
category: software-tools
lane: games-and-engines
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-06-26"
related_items:
  - bevy-017-to-019-solari-headless-ui-hotpatch-2026.md
  - ../languages-apps-runtimes/mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter.md
---

# Bevy + Dioxus `subsecond` Rust ECS Hotpatching for Rapid Arcade Iteration

## 1. Executive Summary

Introduced in **[Bevy `0.17`](bevy-017-to-019-solari-headless-ui-hotpatch-2026.md)** (September 30, 2025) alongside **Dioxus `0.7`** (September 8, 2025), integrating Dioxus's **`subsecond`** binary hotpatcher lets Rust developers live-patch running Bevy ECS systems via `BEVY_ASSET_ROOT="." dx serve --hot-patch` without restarting the game or losing live world state ([Bevy 0.17 Release Blog](https://bevy.org/news/bevy-0-17/), [Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/)).

While `subsecond` cuts inner-loop gameplay, physics, and UI tuning from multi-second link/relaunch cycles to sub-second live updates, primary-source documentation and 2026 field reports expose strict operational boundaries: **it does not currently work across Cargo workspaces**, **cannot safely patch component/struct memory layouts**, **does not re-run static initializers**, and **leaks destructors on newly added globals** ([Dioxus 0.7 Hot-Reload Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)). For `developing-today/code`, `subsecond` + `wild` is a high-leverage local prototyping accelerator for Bevy experiments, while **ROC Arcade** achieves cleaner, deterministic, layout-safe hot-reloading by keeping pure **Roc** `App.roc` cores decoupled from the Rust host shell.

## 2. Architecture & Patch Mechanics

`subsecond` operates as a coordinated runtime + CLI (`dx`) binary hotpatcher rather than a dynamic-library (`dylib`) plugin loader:

| Layer                     | Component                                           | Responsibility                                                                                                                |
| :------------------------ | :-------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| **CLI Orchestrator**      | `dx serve --hot-patch` (`dioxus-cli`)               | Watches Rust sources, compiles incremental delta objects/shared patches, and streams jump-table updates to the running binary |
| **Call-Site Trampolines** | `subsecond::call(...)` / Bevy ECS system wrappers   | Indirection boundary that dispatches each system invocation through a mutable runtime function-pointer table                  |
| **Live Patch Receiver**   | `subsecond` runtime inside the running Bevy process | Loads patched machine code into executable memory and atomically swaps jump-table entries between frames                      |
| **Asset Companion**       | `BEVY_ASSET_ROOT="."` + Bevy asset hot-reloading    | Reloads shaders, textures, and scene files independently of Rust code patches                                                 |

## 3. History & Evolution

1. **Pre-`0.17` Bevy iteration bottleneck**: Rust game teams relied on `dynamic_linking` (`libbevy_dylib`), fast linkers (`lld`, `mold`, `wild`), and splitting gameplay into separate `.so`/`.dylib` crates—still requiring full app restarts and losing ECS world state on every edit.
2. **Dioxus `0.7` & Bevy `0.17` (Sep 2025)**: Dioxus shipped `subsecond` as a framework-agnostic Rust binary hotpatcher (`dx serve --hotpatch`), and Bevy `0.17` integrated first-class ECS system hotpatching out of the box (`BEVY_ASSET_ROOT="." dx serve --hot-patch`) ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/), [Bevy 0.17 Release Blog](https://bevy.org/news/bevy-0-17/)).
3. **2026 Adoption & Guardrails**: Community projects (including Iced and Ratatui) adopted `subsecond` for single-crate prototyping, while multi-crate editor spikes (e.g., [lobinuxsoft/kooch#733](https://github.com/lobinuxsoft/kooch/issues/733), Aug 2026) documented why workspace-wide or schema-mutating Rust hotpatching still requires hard restarts.

## 4. Supported Edit Boundaries vs. Mandatory Full Restarts

| Change Category                                    | Hotpatchable with `subsecond`? | Behavior & Technical Constraint                                                                                                                                                                                    |
| :------------------------------------------------- | :----------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ECS system logic & control flow**                | **Yes**                        | Function bodies inside `subsecond::call` / Bevy systems swap cleanly on the next frame                                                                                                                             |
| **Numeric constants & gameplay tuning**            | **Yes**                        | Speed, gravity, AI thresholds, and UI layout math update live without losing entity state                                                                                                                          |
| **Adding/modifying local variables & expressions** | **Yes**                        | Unlike Dioxus RSX-only reload, `subsecond` patches compiled Rust assembly in place                                                                                                                                 |
| **Struct / Component / Resource layout changes**   | **No (restart required)**      | Altering field order, sizes, or alignment invalidates existing heap/ECS archetype memory                                                                                                                           |
| **Static initializers (`static` / `LazyLock`)**    | **No**                         | Changes to static initializers are not observed after startup ([Dioxus 0.7 Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/))                                                                       |
| **New or renamed globals**                         | **Partial / caveat**           | New globals work at runtime, but their destructors are never called; renaming a global is treated as introducing a brand-new global ([Dioxus 0.7 Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)) |
| **Edits across Cargo workspace member crates**     | **No (current limitation)**    | Dioxus 0.7 docs explicitly note that `subsecond` does not currently hotpatch across a multi-crate Cargo workspace ([Dioxus 0.7 Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/))                   |

## 5. Pairing with `wild` Linker & Benchmarks

- **Linker synergy**: `subsecond` shrinks the _patch_ link step, while pairing it with **`wild 0.10+`** (incremental ELF linker) or **`mold`** shrinks both the initial cold launch and fallback full rebuilds (triggered via `r` in the `dx` TUI) when component schemas change ([`mold` & Linker Matrix](../languages-apps-runtimes/mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter.md)).
- **Missing empirical baseline (explicit gap)**: No controlled benchmark yet compares `subsecond` + `wild` vs. `subsecond` + `lld` on `developing-today/code`'s Linux Nix dev shells; a reproducible timing harness on a single-crate Bevy arcade prototype should be measured before standardizing `dx` in `flake.nix`.

## 6. Trade-Offs & Failure Modes

- **Workspace-boundary cliff**: Because `developing-today/code` is a large multi-crate Rust workspace (`pkgs/id/crates/*`), `subsecond`'s single-crate limitation means edits to shared workspace crates (`id-core`, `id-caps`, `id-worlds`) will **not** hotpatch into a running Bevy binary without a full rebuild.
- **Silent ABI / memory corruption risk**: If a developer modifies a component struct layout and `dx` fails to force a full rebuild, reading old archetype buffers with new field offsets causes undefined behavior or instant segfaults.
- **Dev-only tooling footprint**: `subsecond` + `dx` adds a dev-only binary-patching toolchain that must never leak into release builds, Nix hermetic outputs, or deterministic CI tests.
- **Non-deterministic state drift**: Repeatedly patching gameplay physics mid-session accumulates transient state that cannot be reproduced from frame 0—making `subsecond` great for _feel tuning_ but unsuitable as a substitute for deterministic replay tests.

## 7. Cross-Platform, Wasm & Android Implications

- **Linux / macOS Desktop**: Primary supported target for `dx serve --hot-patch`.
- **WebAssembly (`Super` browser host)**: Dioxus `0.7` pairs `subsecond` with `wasm-split` code splitting for web targets, though browser Wasm lacks native executable-memory patching semantics and relies on module reload/HMR patterns.
- **Android (`Launchpad`)**: `subsecond` is a desktop inner-loop dev tool, not a production mobile code-push mechanism (Android W^X / Play Store policies forbid downloading executable native code at runtime).

## 8. Evidence Classification

### Verified Facts

- Bevy `0.17` (Sep 30, 2025) integrated Dioxus `subsecond` ECS system hotpatching via `BEVY_ASSET_ROOT="." dx serve --hot-patch` ([Bevy 0.17 Release Blog](https://bevy.org/news/bevy-0-17/)).
- Dioxus `0.7` (Sep 8, 2025) introduced `subsecond` for runtime Rust assembly patching via `subsecond::call` sites ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/)).
- Official Dioxus `0.7` documentation states that `subsecond` does not currently work across a Cargo workspace, does not observe changes to static initializers, treats renamed globals as new globals, and never calls destructors for newly added runtime globals ([Dioxus 0.7 Hot-Reload Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)).

### Vendor / Project Claims

- Dioxus characterizes `subsecond` as covering "nearly every case" in Dioxus UI/app iteration without rebuilding and plans to make `--hotpatch` the default once out of experimental status ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/), [Dioxus 0.7 Docs](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)).

### Speculation & Open Design Questions

- Measuring exact incremental patch latency of `subsecond` + `wild` inside a Nix dev shell on a standalone Bevy prototype—and comparing it against Roc's native cartridge rebuild-and-replay loop for ROC Arcade—remains an open empirical benchmark.

## 9. Primary Citations

1. [Bevy 0.17 Release Blog — Rust Hotpatching with Dioxus `subsecond` (Sep 30, 2025)](https://bevy.org/news/bevy-0-17/)
2. [Dioxus 0.7 Hot-Reload Documentation — `subsecond` Limitations](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/)
3. [Dioxus 0.7 Release Blog — `subsecond` Architecture & `wasm-split` (Sep 8, 2025)](https://dioxuslabs.com/blog/release-070/)
4. [Bevy's Fifth Birthday — Bevy `0.17` / `0.18` Roadmap (Aug 10, 2025)](https://bevy.org/news/bevys-fifth-birthday/)
5. [lobinuxsoft/kooch Issue #733 — 2026 Editor Rust Hot-Patching Spike (Aug 5, 2026)](https://github.com/lobinuxsoft/kooch/issues/733)

## 10. Concrete Relevance to `developing-today/code`

- **ROC Arcade & Roc (`pkgs/id/apps/*/core/App.roc`)**: Because ROC Arcade separates pure Roc game logic from the Rust/Wasm host shell, cartridge iteration does **not** need binary assembly patching—recompiling a small `App.roc` cartridge and replaying a deterministic input log preserves clean ABI boundaries and works across native, Wasm, and Android. Use `bevy` + `subsecond` + `wild` strictly for standalone Rust/Bevy visual prototypes kept outside the main multi-crate workspace.
- **`id` & `Super`**: Do not adopt `subsecond` inside `pkgs/id` workspace crates (`id-core`, `id-store`, `id-sync`) where workspace-wide edits are unsupported and deterministic state invariants are paramount.
- **`Launchpad` & `Fleet`**: Keep `dx` / `subsecond` strictly optional in developer shells—never in `Fleet` CI release pipelines or `Launchpad` Android APK/AAB builds.
