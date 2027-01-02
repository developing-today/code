# Veloren (`v0.17`–`v0.18`, Jan 2026): Pure-Rust Voxel Action-RPG, Headless Client-Server `specs` ECS, `wgpu`, Server-Distributed WASM `.plugin.tar` Architecture, Airshipper, and GPLv3 Boundary for ROC Arcade

- **Research lane:** Lane 1 — Games & Engines (`developing-today/code`, `Refs #20785`, `Refs #28437`)
- **Snapshot date:** 2027-01-02 (covering `v0.17.0` Dec 2024 through `v0.18.0` Jan 2026 and late-2026 updates)
- **Primary sources:** [Veloren Official Site](https://veloren.net/), [Veloren Owner's Manual — Project Architecture](https://book.veloren.net/contributors/developers/codebase-structure.html), [Veloren Owner's Manual — Writing a Plugin](https://book.veloren.net/contributors/modders/writing-a-plugin.html), [Veloren Wiki Updates](https://wiki.veloren.net/wiki/Updates), [Veloren CHANGELOG](https://github.com/veloren/veloren/blob/master/CHANGELOG.md), [Airshipper Launcher](https://github.com/veloren/Airshipper)
- **License & governance:** **GPLv3** (code and copyleft modifications must remain GPLv3); community volunteer project hosted on GitLab (`gitlab.com/veloren/veloren`) ([HN Discussion, Mar 2025](https://news.ycombinator.com/item?id=43517337), [r/Veloren](https://www.reddit.com/r/Veloren/comments/qk3qqx/concerns_about_modifying_game_files_and/)).

## 1. Executive Summary

**Veloren** is the largest long-running, production-playable pure-Rust open-source 3D game built on a **custom engine** (not Bevy or Fyrox): an open-world multiplayer voxel action-RPG that shipped **`v0.17.0`** on December 28, 2024 and **`v0.18.0`** on January 23–24, 2026, with continuous rolling merges distributed via its **Airshipper** launcher (`0.18.1.0`) ([Veloren Wiki Updates](https://wiki.veloren.net/wiki/Updates), [Naja Tech Blog](https://tech.naja.io/blog/rust-game-dev-revolution.html), [Airshipper](https://github.com/veloren/Airshipper)).

For `developing-today/code`'s **ROC Arcade Catalog (`#28437`)**, Veloren is a high-signal real-world case study in four areas: (1) **strict headless-backend / pluggable-frontend crate separation**, (2) **server-pushed WebAssembly `.plugin.tar` modding with declarative `Action` emission**, (3) **multi-channel client-server networking** (even in single-player at 30 TPS), and (4) the real-world **compile-time and rolling-distribution trade-offs** of large Rust game workspaces.

## 2. Architecture: Multi-Crate Headless Engine & `specs` ECS

As documented in [Veloren: An Owner's Manual](https://book.veloren.net/contributors/developers/codebase-structure.html), Veloren splits its workspace into independent Rust crates to parallelize builds and avoid frontend lock-in:

- **Headless Backends (`server`, `client`, `world`, `common`):**
  - `server` runs authoritative simulation at a fixed **30 ticks per second (~33 ms/tick)**—used even in single-player via an embedded local server ([Diva Thesis](https://www.diva-portal.org/smash/get/diva2:1568738/FULLTEXT01.pdf)).
  - `client` is non-prescriptive about rendering, supporting `chat-only`, `spectator`, and `character` modes.
  - `world` encapsulates procedural voxel worldgen and historical simulation independently of live sessions.
  - Both client and server share a **`specs` ECS** data model and `common` behavior crates ([HN Discussion, Mar 2025](https://news.ycombinator.com/item?id=43517337)).
- **Pluggable Frontends (`voxygen`, `server-cli`, `Teloren`, `chat-cli`):**
  - **`voxygen`** is the default 3D frontend built on **`wgpu`** (Vulkan, DX12, Metal) with voxel models authored in MagicaVoxel. Because `wgpu` lacks geometry shaders, shadow cubemap rendering had to be restructured into separate per-face render passes ([Veloren Devblog 100](https://veloren.net/blog/devblog-100/)).
  - Alternative frontends—including **`Teloren`** (nethack-style terminal client) and **`chat-cli`**—prove the headless `client` crate contract works without a 3D renderer ([Project Architecture](https://book.veloren.net/contributors/developers/codebase-structure.html)).
- **Multi-Channel Networking & Server Scaling Lessons:**
  - Early single-channel compression caused head-of-line blocking and redundant per-recipient serialization; Veloren split traffic into separate channels (`PING`, `CHUNK`, `GAMESTATE`) with shared message serialization and selective compression ([Veloren Devblog 100](https://veloren.net/blog/devblog-100/)).
  - Broad-phase entity-to-entity collision checks (`O(N^2)` naive scaling across ~3,000 loaded entities = 9M checks) historically dominated server CPU budgets below 30 players, reinforcing the need for spatial indexing and parallel ECS passes to stay inside the 33 ms tick budget ([Veloren Devblog 100](https://veloren.net/blog/devblog-100/)).

## 3. Server-Distributed WASM Plugin System (`.plugin.tar`)

Veloren's plugin architecture ([Writing a Plugin](https://book.veloren.net/contributors/modders/writing-a-plugin.html)) is directly comparable to ROC Arcade's cartridge/modding model:

1. **Archive format:** Each plugin is a `.plugin.tar` containing `plugin.toml` metadata plus one or more `.wasm` modules compiled from Rust `cdylib` crates depending on `veloren-plugin-rt` / `veloren-plugin-api`.
2. **Server-to-client distribution:** Plugins live on the server and are transmitted automatically to connecting clients on join (in single-player, both the internal server and internal client load the same archive), eliminating manual client mod-pack synchronization.
3. **Event-in / Action-out sandbox:** Plugins register `#[event_handler]` functions (e.g., `PluginLoadEvent`, `ChatCommandEvent`, plus ECS data retrieval noted in [CHANGELOG.md](https://github.com/veloren/veloren/blob/master/CHANGELOG.md)) and mutate world state strictly by emitting declarative host commands via `emit_action(Action::...)` rather than holding raw host memory pointers.

## 4. Operational Trade-Offs & Comparison vs. Bevy / Fyrox

| Dimension                | Veloren (Custom Engine, `v0.18`)                                                                                                              | Bevy (`0.18`–`0.20`)                   | Fyrox (`1.0`)                        |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | ------------------------------------ |
| **Architecture**         | Custom `specs` ECS + `wgpu` + headless `client`/`server` crates                                                                               | Modular ECS + `wgpu` + BSN scenes      | Editor-first scene-graph Rust engine |
| **Modding / Sandboxing** | Server-pushed `.plugin.tar` WASM (`#[event_handler]` + `Action`)                                                                              | Third-party / WIT + Wasmtime patterns  | Native Rust hot-reload / scripting   |
| **Distribution Reality** | Rolling `master` requires **Airshipper** launcher to stay protocol-compatible with servers                                                    | App-bundled native / WASM              | Multi-platform CLI export            |
| **License**              | **GPLv3** (copyleft)                                                                                                                          | MIT / Apache 2.0                       | MIT                                  |
| **Primary Friction**     | Multi-minute Rust rebuild cycles (devs even prototyped trees via Minecraft plugins for 3s iteration); distro/Nix packages lag server protocol | Rapid breaking API churn across minors | Smaller ecosystem than Bevy/Godot    |

## 5. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Validate the Event-In / Action-Out WASM Plugin Pattern:** Veloren's `.plugin.tar` model (`plugin.toml` + `.wasm` + `#[event_handler]` -> `emit_action(Action)`) is a clean, pure-functional boundary that aligns directly with **Roc's effect-free application / platform host model** and enables seamless server-pushed game cartridges/mods in ROC Arcade without client pre-installation.
2. **Decouple Headless Simulation from Rendering Early:** Veloren's ability to run `server-cli`, `chat-cli`, and `Teloren` against the exact same `common`/`client` crates demonstrates how ROC Arcade games should separate deterministic simulation crates from `wgpu`/browser/Android frontends—making headless CI testing and automated bot replays trivial.
3. **Avoid Rolling-Protocol Drift on Nix:** Veloren's Airshipper requirement highlights a critical distribution trap: if client/server network protocols break on every `master` commit, Nix/OS package repositories cannot keep up. For `id` and ROC Arcade, pin explicit versioned wire protocols (`N-1` client compatibility) so Nix-packaged clients remain compatible with hosted servers.
4. **Respect the GPLv3 Boundary:** Treat Veloren strictly as an architectural and UX reference; do not vendor GPLv3 Veloren crates into permissively licensed `developing-today/code` runtimes.

## 6. Related Research Catalog Entries

- [Bevy 0.19: BSN, Resources as Components, GPU Clustering, and `bevy_ggrs` 0.22 (2026)](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
- [Fyrox 1.0 (March 2026): Editor-First Rust Game Engine, Scene Graph, Hot Reloading, and Multiplatform CLI Export](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
- [`ggez` 0.9.3–0.10.0 (Oct 2026): Pure-Rust LÖVE-Inspired 2D Framework, `wgpu` 29, `winit` 30, and vs. Macroquad/Bevy/Fyrox](./ggez-093-to-0100-oct-2026-pure-rust-love-inspired-2d-framework-wgpu-29-winit-30-zip-vfs-and-vs-macroquad-bevy-020-fyrox-10-for-roc-arcade-2026.md)
- [Bitsy 3D, Borksy, Bipsi, Binksi, Mosi, and Goxel 0.15.1: Micro-Engine Forks, Voxel Authoring, and Nix Asset Pipelines](./bitsy-3d-borksy-bipsi-binksi-mosi-and-goxel-0151-micro-engine-forks-voxel-authoring-and-nix-asset-pipelines-for-roc-arcade-2026.md)
- [Agones 1.53–1.63 (2025–2026): CNCF Sandbox Counters/Lists, Extism WASM FleetAutoscaler, Rust SDK, and vs. OpenKruiseGame/Colyseus/GGRS](./agones-153-to-163-2025-2026-cncf-sandbox-counters-lists-stable-extism-wasm-fleetautoscaler-rust-sdk-restricted-sidecar-and-vs-openkruisegame-colyseus-ggrs-for-roc-arcade-and-fleet-2026.md)
- [Voxlap, Roxlap, BetterSpades, and OpenSpades: Pure-Voxel Retro Engines, VXL/KV6/KVX/KFA, 3D DDA Brickmap, and ROC Arcade Lessons](./voxlap-roxlap-betterspades-and-openspades-pure-voxel-retro-engines-vxl-kv6-kvx-kfa-3d-dda-brickmap-and-roc-arcade-lessons-2026.md)
