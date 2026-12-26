# IKEMEN GO v1.0.0: MIT-Licensed Go Fighting Arcade Engine, ZSS/Lua State Scripting, Vulkan, Rollback Netplay, and Mobile/LGPL Packaging for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines
- **Batch**: `research-library-lane1-b089-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in IKEMEN GO `v1.0.0`, released September 11, 2026, and active `develop` nightlies through December 25, 2026)
- **Primary Sources**:
  - [IKEMEN GO GitHub Repository (`ikemen-engine/Ikemen-GO`)](https://github.com/ikemen-engine/Ikemen-GO)
  - [IKEMEN GO Releases (`v1.0.0`, Sep 11, 2026 + Dec 25, 2026 nightly)](https://github.com/ikemen-engine/Ikemen-GO/releases)
  - [IKEMEN GO Official Site](https://ikemen-engine.github.io/)
  - [IKEMEN GO Wiki: Lua Scripting API](https://github.com/ikemen-engine/Ikemen-GO/wiki/Lua)
  - [IKEMEN GO Wiki: New State Controllers (Rollback & Video Caveats)](<https://github.com/ikemen-engine/Ikemen-GO/wiki/State-controllers-(new)>)
  - [Issue `#3457`: Rollback Replay Tracking (`v1.0.0-rc.1`)](https://github.com/ikemen-engine/Ikemen-GO/issues/3457)
  - [Issue `#1827`: ZSS Compiler Helper Parsing Fix](https://github.com/ikemen-engine/Ikemen-GO/issues/1827)
  - [MUGEN Database: I.K.E.M.E.N Architecture & Modes](https://mugen.fandom.com/wiki/I.K.E.M.E.N)

---

## Executive Summary

**IKEMEN GO** (`v1.0.0` shipped September 11, 2026; actively maintained with signed `develop` nightlies through December 25, 2026) is the open-source, **MIT-licensed** Go reimplementation and successor to Elecbyte's closed-source 1999 fighting-game engine **M.U.G.E.N** (`1.1 Beta` compatibility). After years in `0.98`/`0.99` pre-1.0 releases, `v1.0.0` consolidated four major capabilities relevant to **ROC Arcade Catalog (`#28437`)**:

1. **Dual-layer arcade scripting (ZSS + Lua)**: Separates deterministic character combat logic (**CNS/CMD** and the structured **ZSS** state-script language compiled to engine bytecode) from outer shell/mode orchestration (**Lua** for screenpacks, story paths, Tag Team with red-life recovery, Training menus, and modularized game modes).
2. **Modern cross-platform rendering & mobile targets**: Ships OpenGL 3.3, OpenGL ES 3.2, and **Vulkan** backends (with 3D stage/motif models and MP4 storyboard video) across Windows x64, Linux x86-64 (`glibc 2.35+`), Apple Silicon macOS, **Android 13 (`arm64` API 33)**, and **iOS/iPadOS 17 (`arm64` IPA with `altstore-source.json`)**—while dropping 32-bit Windows, Win7/8, and Intel macOS.
3. **Rollback & delay-based netplay**: Integrates experimental **rollback netcode** alongside delay-based netplay for both versus and co-op arcade/survival play, surfacing concrete non-determinism hazards (such as MP4 video frames drifting out of sync with rollback-restored scene timers).
4. **Exemplary multi-license provenance hygiene**: Cleanly separates **MIT** engine code, **CC-BY 3.0** bundled default motif assets, and **LGPL v2.1** FFmpeg (dynamically linked on desktop/Android; statically linked on iOS with `src_ffmpeg.tar.gz` and `SHA256SUMS.txt` published verbatim on every GitHub release to satisfy LGPL relinking obligations).

---

## Architecture & History

### From M.U.G.E.N (1999) to IKEMEN GO `v1.0.0` (2026)

- **Origin**: M.U.G.E.N established the canonical data-driven 2D fighting-game cartridge format: sprite sheets (`.sff`), animation timelines (`.air`), command/input buffers (`.cmd`), and declarative finite-state-machine controllers (`.cns`), enabling 20+ years of community characters, stages, and fullgames—but remained closed-source freeware stalled at `1.1 Beta`.
- **Rewrite & Community Fork**: IKEMEN GO rewrote the original IKEMEN engine in **Go**, and `ikemen-engine/Ikemen-GO` became the active community fork after the original author went inactive.
- **v1.0.0 Stabilization**: Following multi-RC stabilization (`v1.0.0-rc.1` through `v1.0.0`, Sep 11, 2026), the project enforces strict regression triage against the previous stable release (`v0.99.0` → `v1.0.0`), publishes signed nightly commits on `develop`, and ships `SHA256SUMS.txt` alongside platform archives.

### Dual-Layer Scripting: ZSS Bytecode vs. Lua Shell

IKEMEN GO's cleanest architectural lesson for fighting and action-arcade runtimes is its strict separation between **inner deterministic simulation** and **outer shell/mode orchestration**:

1. **Character / Combat Layer (CNS & ZSS)**:
   - Legacy M.U.G.E.N `.cns` INI-style state controllers and the newer **ZSS** (Zantei State Script) language both compile down to an internal engine bytecode executed per-tick inside the 60 Hz match loop.
   - Supports fighting-game primitives as first-class engine semantics: `ClassicPushbox`, `Height` state controllers (`#1486`, `#1491`), `HitOverride KeepState`, `ForceCrouch`, `ModifyChar` (`#1499`), `GetHitVar(isbound)` timing, and `ExplodVar` particle/effect lifetimes (`#3896`, `#3897`).
   - Bytecode compilation isolates character authors from arbitrary host OS access while allowing legacy M.U.G.E.N characters to run unmodified alongside modern ZSS characters.
2. **Outer Shell & Game-Mode Layer (Lua)**:
   - Lua scripts control menus, character select (`select.def`), storyboards, training overlays, and match-flow modes (e.g., Tag Team with Marvel-vs.-Capcom-style red-life recovery, Simul, Turns, Survival, and modularized Ratio Team—removed from core in `v1.0.0-rc.1` and maintained as an external module).
   - Lua also bridges netplay/replay hooks (e.g., starting rollback/netplay input recording on the next match frame).

### Rendering, Audio & Video Pipeline

- **GPU Backends**: Requires OpenGL 3.3, OpenGL ES 3.2, or **Vulkan** (with Vulkan memory-allocation fallback hardening in `#3899`). Supports 2D indexed-palette/RGBA sprites alongside 3D models for stages and motifs, plus camera controls (`zoominspeed`, `zoomoutspeed`, `yscrollspeed` `#1818`).
- **Audio & Video**: Supports looped sound/BGM points (`PlaySnd`/`ModifySnd`/`ModifyBGM`) and MP4 storyboard video via **FFmpeg** (LGPL v2.1).

---

## Trade-Offs, Failure Modes & Cross-Platform Limits

| Dimension                    | IKEMEN GO `v1.0.0` (Go)                                                | M.U.G.E.N 1.1 Beta     | Ebitengine 2.10 (Go)           | Custom Rust/Roc Host + GGRS        |
| :--------------------------- | :--------------------------------------------------------------------- | :--------------------- | :----------------------------- | :--------------------------------- |
| **License & Asset Boundary** | MIT engine + CC-BY 3.0 motif + LGPL v2.1 FFmpeg (`src_ffmpeg.tar.gz`)  | Closed-source freeware | Apache-2.0 (pure Go)           | MIT/Apache-2.0 (zero LGPL deps)    |
| **Fighting-Game Primitives** | Built-in pushboxes, hitdefs, state bytecode (CNS/ZSS), 20+ yrs content | Built-in CNS/CMD       | Build from scratch             | Build from scratch in Roc/Rust     |
| **Netplay**                  | Experimental rollback + delay-based (versus & co-op)                   | None native            | External / custom              | Deterministic GGRS over WebRTC/UDP |
| **Desktop & Mobile**         | Win x64, Linux x64, macOS arm64, Android 13 arm64, iOS 17 arm64        | Windows x86 only       | Win/Mac/Linux/Android/iOS/Wasm | Win/Mac/Linux/Android/Wasm         |
| **WebAssembly / Browser**    | **Not supported** (native GL/Vulkan + FFmpeg + CGO)                    | Not supported          | Supported (`wasm32`)           | First-class (`wasm32` + WebGPU)    |

### Key Failure Modes & Engineering Gotchas

1. **Rollback vs. Asynchronous Media & Replays**:
   - The IKEMEN GO State Controllers documentation explicitly warns authors **not to rely on MP4 video frames remaining synchronized with a rollback-restored scene timer**—a classic boundary bug whenever external media decoders run outside the deterministic tick snapshot.
   - Rollback replay recording/playback (`#3457`) and async loader race conditions (e.g., async Turns loader `#3898`) show how adding rollback onto a legacy engine with background goroutines requires strict determinism audits.
2. **Go GC & CGO Overhead in 60 Hz Rollback**:
   - Unlike Rust/C++ engines with flat linear-memory snapshots (`GGRS`, `WASM-4`), Go's garbage collector and pointer-heavy object graphs make deep-copying full match state for multi-frame rollback heavier and more sensitive to allocation spikes during resimulation.
3. **ZSS Parser & Bytecode Edge Cases**:
   - Real-world bugs like `#1827` (newline before `{` in a `helper` state controller crashing the ZSS compiler) and missing `ExplodVar "z"` bytecode opcodes (`#3897`) underscore why custom DSL compilers need fuzzing and golden-corpus regression tests.
4. **No WebAssembly Target & Mobile Sideloading Friction**:
   - Because IKEMEN GO relies on native OpenGL/Vulkan/FFmpeg bindings, it cannot run inside a browser canvas like Ebitengine or a `wasm32` ROC Arcade host. On iOS 17, non-App-Store distribution relies on AltStore/SideStore (`altstore-source.json`) with 7-day free Apple ID re-signing.

---

## Relevance & Actionable Patterns for ROC Arcade (`#28437`)

1. **Two-Tier Cartridge Contract (Pure Simulation vs. Shell)**: Mirror IKEMEN GO's CNS/ZSS vs. Lua split in ROC Arcade—keep combat/gameplay state machines strictly pure, fixed-timestep, and snapshot-serializable in Roc, while keeping menus, attract loops, training overlays, and mode selection in a separate host/shell layer so rollback resimulation never touches UI or video decoders.
2. **Rollback-Safe Media Isolation**: Treat audio/video playback as strictly **presentation-only side effects** keyed off deterministic frame counters (never reading back decoder state into simulation logic), avoiding IKEMEN GO's video-vs.-rollback-timer desync hazard.
3. **LGPL & Creative Commons Release Provenance**: Adopt IKEMEN GO's release-hygiene pattern for ROC Arcade bundles—publish `SHA256SUMS.txt` on every release, keep default assets/motifs under an explicit separate license notice (CC-BY/CC0 vs. MIT/Apache-2.0 engine code), and ship exact corresponding source tarballs whenever any LGPL media dependency is linked.
4. **Modular Mode Plug-Ins**: Follow IKEMEN GO `v1.0.0`'s decision to move specialized tournament rulesets (like Ratio Team) out of the core engine into loadable modules—keeping the ROC Arcade core host lean while letting community cartridges define custom rulesets.

---

## Related Research Catalog Entries

- [GGPO Rollback Netcode: Determinism, Snapshot, and Audio Costs (2026)](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md) — Core rollback-netcode invariants that explain IKEMEN GO's video-timer desync and Go GC snapshot trade-offs.
- [GGRS & Wasm Deterministic Rollback Netcode: Safe Rust GGPO, State Checksums, and Byte-Diff Desync Debugging (2026)](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md) — Contrasts IKEMEN GO's Go rollback architecture with flat-memory Rust/Wasm rollback suitable for ROC Arcade.
- [Ebitengine 2.10: Pure Go Desktop, Application VM, and Shader Precompilation (2026)](./ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026.md) — Compares Go game-engine trade-offs (pure-Go Wasm-capable Ebitengine vs. CGO/Vulkan/FFmpeg IKEMEN GO).
- [EasyRPG Player 0.8.2 "Haste": `liblcf`, SDL3, Maniac Patch, OpenRTP, and GPLv3/MIT Boundary (2026)](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md) — Parallel clean-room open-source reimplementation of a 20+ year proprietary game engine ecosystem with strict asset/engine license separation.
- [MAME 0.285–0.289 & FBNeo/Fightcade: C++20, Lua Plugins, CHD Preservation, and GGPO Arcade Netplay (2026)](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md) — Complements IKEMEN GO from the hardware-preserved fighting-game arcade side (FBNeo/Fightcade GGPO).
