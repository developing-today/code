# RocRay 0.12.3 on Roc 0.1.0: Zig Host, Headless Scripting, Observatory & Resource Budgets for ROC Arcade

- **Research Lane:** Lane 1 — Games & Engines
- **Batch:** `lane1-b068` (`research-library-lane1-b068-v1`)
- **Verified Date:** 2026-12-24
- **Tracking Issues:** Refs #20785, Refs #28437
- **Primary Sources:**
  - [RocRay Official Example & Roc 0.1.0 Validation](https://www.roc-lang.org/examples/RocRay/README)
  - [lukewilliamboswell/roc-ray GitHub Repository](https://github.com/lukewilliamboswell/roc-ray)
  - [RocRay Reference Manual (`docs/reference.adoc`)](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)
  - [RocRay Contributor & Host Architecture Guide (`CONTRIBUTING.md`)](https://github.com/lukewilliamboswell/roc-ray/blob/main/CONTRIBUTING.md)
  - [Roc Language Platforms Reference](https://www.roc-lang.org/docs/stable/langref/platforms/)
  - [lukewilliamboswell/roc-gui (Sibling GPUI Experiment)](https://github.com/lukewilliamboswell/roc-gui)

## Executive Summary

**RocRay** (`lukewilliamboswell/roc-ray`, UPL-1.0) is currently the most mature, actively maintained 2D game and interactive graphics platform written for the **Roc** language, pairing a **Zig (`0.17.1`) + raylib** host with prebuilt `.tar.zst` platform bundles validated against **Roc `0.1.0`** (`0.12.3`) while tracking December 2026 Roc nightlies (`nightly-2026-12-16-0107675`) via `Blueprint 0.16.0-rc.1` ([RocRay Example](https://www.roc-lang.org/examples/RocRay/README), [lukewilliamboswell/roc-ray](https://github.com/lukewilliamboswell/roc-ray)).

For the **ROC Arcade Catalog (#28437)** and `doc/roc-arcade-program/`, RocRay is more than a raylib binding: it provides a concrete, battle-tested blueprint for **how to build a safe, CI-testable, zero-toolchain-friction Roc game host**:

1. **Zero-Zig App Authoring:** Prebuilt `.tar.zst` release bundles ship compiled native hosts for Windows x64, macOS (Intel and Apple Silicon), and Linux x64 (X11/XWayland), so cartridge/game authors only run `roc build main.roc` ([RocRay Example](https://www.roc-lang.org/examples/RocRay/README)).
2. **Phase-Gated Lifecycle (`init!`, `update!`, `render!`):** Hosted effects are statically scoped to legal execution phases—`update!` receives `App.Input(Msg)` and `App.Io`, while `render!` receives only `Model` and `Draw.Frame`, enforcing a clean separation between simulation/I/O and frame drawing ([RocRay Example](https://www.roc-lang.org/examples/RocRay/README), [RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)).
3. **Built-In Headless CI & Deterministic Input Scripting:** Every compiled RocRay binary natively accepts `--host-headless`, `--host-headless-frames=N`, `--host-keys=SCRIPT`, `--host-text=SCRIPT`, `--host-drops=SCRIPT`, `--host-close=CYCLE`, and `--host-stats-record` (Observatory performance capture), routing scripted inputs through the exact same path as real window events ([RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)).
4. **Hard Host Resource Budgets & Declared Permissions:** Every host-managed buffer, queue, file read, HTTP response, and SQLite query enforces an explicit ceiling and returns structured Roc errors (`TooLarge`, `LimitExceedsMax`, `Busy`, `BufferFull`) rather than allowing unbounded host memory growth or silent truncation ([RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)).

## 1. Platform Architecture & App Contract

Per the [Roc Platforms Reference](https://www.roc-lang.org/docs/stable/langref/platforms/), Roc's standard library contains only pure functions and data structures; all I/O primitives, memory allocation policy, and sandboxing boundaries live in the platform host. RocRay implements this model using a Zig host (`build.zig.zon` on Zig `0.17.1`, vendored raylib) and exposes a paired platform header ([RocRay Example](https://www.roc-lang.org/examples/RocRay/README), [lukewilliamboswell/roc-ray](https://github.com/lukewilliamboswell/roc-ray)):

```roc
app [Model, program] {
    roc: "0.1.0",
    rr: platform "https://github.com/lukewilliamboswell/roc-ray/releases/download/0.12.3/default-5dNxpAJgNbQLwNCvyiSS44ReCG5bm2v34uKzFQH97rWC.tar.zst",
}
```

An application exports a `Model` type and a three-callback `program = { init!, update!, render! }` record:

- `init! : App.Init(Model, [])` configures window title/dimensions and initializes `Model`.
- `update! : Model, App.Input(Msg), App.Io => Try(Model, [Exit(I64)])` reads devices (mouse, keyboard, dropped files) and executes host I/O or async coroutine tasks.
- `render! : Model, Draw.Frame => Try({}, [Exit(I64)])` issues 2D draw commands (`frame.clear!`, `frame.circle!`, sprites, procedural audio/pixels) without arbitrary I/O capabilities.

Since release `0.10.0` (Sep 28, 2026), RocRay expanded beyond simple frame drawing to include `files`, `http`, `udp`, `sqlite`, `cmd`, screen capture / GIF recording, async coroutines for long-running background work, and an upgraded declared-permissions security model (up to `64` permission declarations) ([r/roc_lang 0.10.0 announcement](https://www.reddit.com/r/roc_lang/comments/1ws94tb/release_0100_lukewilliamboswellrocray/), [RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)).

## 2. Built-In Headless Testing, Scripting & Observatory Telemetry

One of RocRay's strongest engineering patterns is embedding deterministic test harnesses and telemetry directly into the platform host via `--host-*` CLI flags (stripped by the host before the Roc app inspects its arguments; unrecognized `--host-*` flags fail fast) ([RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)):

| Flag / Env Var                                                        | Function                                                                                                                      | Relevance to ROC Arcade CI                                                                                                        |
| :-------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- |
| `--host-headless` / `--host-headless-frames=N`                        | Runs N cycles without opening a window, GPU context, or audio device.                                                         | Enables zero-display Nix/Linux CI smoke tests (`./main --host-headless --host-headless-frames=3`) across every catalog cartridge. |
| `--host-keys=SCRIPT`                                                  | Holds or taps (`~`) keys on exact cycles (e.g., `3:S,4:LEFT+X,10:32`, `3:SPACE~`).                                            | Deterministic replay & automated arcade gameplay verification using the exact real-window input path.                             |
| `--host-text=SCRIPT` / `--host-drops=SCRIPT` / `--host-close=CYCLE`   | Injects typed text, file-drop events (`input.dropped`), and window-close requests on named cycles.                            | Covers high-score entry, cartridge/asset drop handlers, and clean shutdown contracts.                                             |
| `--host-debug-allocator`                                              | Enables Zig's stack-tracing allocator in Debug builds to catch host leaks.                                                    | Validates zero host-side memory leaks across cartridge reset/reload cycles.                                                       |
| `--host-stats-record` / `--host-stats-detail=summary\|standard\|full` | Records an **Observatory** performance capture (buffer 1–4096 MiB, default 32 MiB; max 4096 MiB).                             | Frame-time and allocation regression profiling for arcade cartridges.                                                             |
| `ROC_RAY_TRACE_TASKS` / `ROC_RAY_ALLOC_STATS`                         | Logs task lifecycle (spawn/queue/park/resume/deliver) and per-cycle bytes/calls allocated & freed (broken out for `update!`). | Directly surfaces per-frame allocation spikes inside `update!` that cause frame pacing jitter.                                    |

## 3. Host Resource Budgets & Failure Semantics

Rather than trusting application code with unbounded allocations, RocRay's Zig host enforces explicit ceilings on every stateful subsystem and returns typed errors to Roc code ([RocRay Reference](https://github.com/lukewilliamboswell/roc-ray/blob/main/docs/reference.adoc)):

| Subsystem                      | Verified Host Limit                                                                                                                      | Behavior on Limit Breach                                                                                              |
| :----------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| **File Reads**                 | `16 MiB` default; up to `64 MiB` via `read_bytes_with!`                                                                                  | Returns `TooLarge` (> requested limit) or `LimitExceedsMax` (> 64 MiB).                                               |
| **Byte Delivery Slots**        | `32` shared slots (file reads, dir listings, capture readbacks)                                                                          | Returns `Busy` (caller can retry once a slot frees).                                                                  |
| **Whole-File Working Buffers** | `512 MiB` total in-progress + retained by Roc lists/slices                                                                               | Returns `Busy` (reserves max working storage up front, charges actual size on delivery).                              |
| **Queued Payloads**            | `256 KiB` per payload                                                                                                                    | Returns `TooLarge` or `BufferFull`.                                                                                   |
| **HTTP Client**                | `30s` deadline; `8 MiB` default / `64 MiB` max body; `256 MiB` total working budget (reserves 2x per in-flight limit); max `3` redirects | Returns `HttpErr(Busy)` before network I/O if budget reservation unavailable; fails oversized decoded bodies cleanly. |
| **SQLite Queries**             | `1,000,000` cells; `16 MiB` text/blob default (up to `64 MiB`)                                                                           | Refuses query rather than silently truncating results.                                                                |
| **Declared Permissions**       | `64` permission declarations                                                                                                             | Enforced at host boundary across `files`, `http`, `udp`, `sqlite`, `cmd`.                                             |

## 4. Trade-Offs, Gaps & Cross-Platform / Wasm / Android Implications

- **2D Scope & Non-Engine Philosophy:** RocRay intentionally omits a visual editor, scene graph, physics engine, and asset pipeline; 3D models, cameras, and lighting are planned but not yet implemented ([lukewilliamboswell/roc-ray](https://github.com/lukewilliamboswell/roc-ray)). For arcade titles (Breakout, Pong, Snake, platformers, pixel workshops, particle demos), this minimalism is a strength rather than a flaw.
- **Desktop-Only Prebuilt Targets Today:** The default `0.12.3` bundle targets Windows x64, macOS (Intel + Apple Silicon), and Linux x64 (X11/XWayland) ([RocRay Example](https://www.roc-lang.org/examples/RocRay/README)). It does **not** yet ship WebAssembly (browser PWA) or Android NDK targets out of the box—whereas ROC Arcade requires a portable cartridge contract that can run on desktop, Wasm/web, and Android/handheld shells.
- **Rapid Compiler Tracking:** RocRay follows Roc nightlies closely (`Blueprint.lock` pinned to `nightly-2026-12-16-0107675`), so API stability is explicitly pre-1.0 ([lukewilliamboswell/roc-ray](https://github.com/lukewilliamboswell/roc-ray)). Note also the broader Roc ecosystem caveat observed in `godot-roc` (`roc-lang/roc#12305`), where shared-library (`output: Shared`) targets hit `-fPIC` codegen regressions on some Oct 2026 nightlies—reinforcing why RocRay's static-host linking model (`default-*.tar.zst`) is currently more resilient than dynamic `.so` plugin hosts ([roc-lang/roc#12305](https://github.com/roc-lang/roc/issues/12305)).
- **Sibling Ecosystem Context:** Author Luke Boswell's separate GPUI experiment (`lukewilliamboswell/roc-gui`, which also used an S-expression behavioral harness and SQLite performance observatory) is currently parked in favor of `roc-native-windows` and `roc-native-macos` ([lukewilliamboswell/roc-gui](https://github.com/lukewilliamboswell/roc-gui)).

## 5. Concrete Recommendations for `developing-today/code` & ROC Arcade (#28437)

1. **Adopt `--host-headless` & `--host-keys=SCRIPT` in the ROC Arcade Host Contract:** Standardize a `--host-*` CLI flag namespace across our ROC Arcade host shells so every catalog game can execute deterministic headless smoke tests and scripted gameplay verification in Nix/CI without a GPU or Xvfb.
2. **Adopt Phase-Restricted Effects & Typed Resource Ceilings:** Enforce RocRay's `init!`/`update!`/`render!` phase split and explicit host memory/queue budgets (`TooLarge`/`Busy`/`BufferFull`), tightened further to fantasy-console/arcade cartridge ceilings (e.g., strict per-cartridge RAM, save-slot, and audio buffer caps) and omitting `cmd`/`http`/`sqlite` from untrusted arcade cartridges.
3. **Track `ROC_RAY_ALLOC_STATS`-Style Per-Frame Allocation Telemetry:** Emit per-cycle `update!` allocation counts/bytes in debug and Observatory runs so ROC Arcade games can enforce zero-allocation or bounded-allocation steady-state frame loops.
4. **Preserve Wasm + Android Portability:** Use RocRay `0.12.3` as a desktop prototyping and reference host for Roc `0.1.0` arcade games while keeping game simulation logic in pure Roc modules decoupled from raylib-specific types, enabling compilation to both native desktop hosts and Wasm/SDL3/Android hosts.

## Related Catalog Entries

- [SDL3 3.4 2D GPU State & Mixer 3 vs. raylib 6.2 for ROC Arcade](./sdl3-34-2d-gpu-state-mixer-3-vs-raylib-62-for-roc-arcade-starter.md)
- [SDL3 3.4, Mixer 3, Image 3.4 & raylib 6.2 Audit Late-2026 Refresh](./sdl3-34-mixer-3-image-34-and-raylib-62-ros-audit-late-2026-refresh.md)
- [ROC Arcade WASM-4-Style Memory Budget and Auto-Netplay](./roc-arcade-wasm4-style-memory-budget-and-auto-netplay.md)
- [WASM-4 & Firefly Zero 2025–2026 WebAssembly Fantasy Consoles](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [Sokol Zig vs. SDL3 GPU and wgpu for ROC Arcade Host](./sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md)
