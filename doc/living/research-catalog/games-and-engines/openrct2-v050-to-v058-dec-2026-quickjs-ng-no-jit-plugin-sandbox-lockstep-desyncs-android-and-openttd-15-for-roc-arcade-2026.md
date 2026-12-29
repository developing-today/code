# OpenRCT2 `v0.5.0`–`v0.5.8` (Dec 2026) & OpenTTD `15.0`–`15.2`: `QuickJS-NG` No-JIT Plugin Sandbox, Lockstep Desyncs, Android/iOS Packaging, and Clean-Room Preservation for ROC Arcade

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 1 — Games & Engines (`games-and-engines`)
- **Refs:** `#20785`, `#28437` (`doc/roc-arcade-program/`)
- **Primary Upstream:** [`OpenRCT2/OpenRCT2` Releases (`v0.5.0`–`v0.5.8`)](https://github.com/OpenRCT2/OpenRCT2/releases), [OpenRCT2 `v0.5.8` Blog (Dec 6, 2026)](https://openrct2.io/blog/2026/12/openrct2-v0.5.8-released), [OpenRCT2 `v0.5.8` Changelog](https://openrct2.io/download/changelog/release/v0.5.8), [OpenTTD `15.0` News](https://www.openttd.org/news/2025/12/08/openttd-15-0-rc1) & [SteamDB `15.0`–`15.2`](https://steamdb.info/patchnotes/21359667/)

## 1. Executive Summary & Architectural Signal

**OpenRCT2** (`v0.5.0` Apr 12, 2026 → `v0.5.8` Dec 6, 2026, GPLv3) and **OpenTTD** (`15.0` Jan 1, 2026 → `15.2` Feb 19, 2026, GPLv2) are two of the longest-running, highest-discipline clean-room C++ game engine reimplementations in open source—each supporting deterministic online multiplayer, cross-platform desktop/mobile binaries, and sandboxed user plugins while keeping proprietary game assets strictly external to the repository.

In 2026, OpenRCT2 shipped its first major minor-version bump in nearly four years (`v0.4.0` → `v0.5.0`), anchored by a **15-month migration of its plugin runtime from Duktape to `QuickJS-NG`** (`#23465`) ([OpenRCT2 `v0.5.0` Release Notes](https://outof.games/news/8923-openrct2-version-050-has-released-spinning-cars-and-quarter-helixes-added/)). Because `QuickJS-NG` is a **no-JIT ES6+ bytecode interpreter**, it unlocks modern JavaScript plugin authoring while requiring **zero JIT memory entitlements**—eliminating the iOS/iPadOS and strict W^X sandbox blocker ([OpenRCT2Touch Build Plan](https://github.com/chrissotraidis/OpenRCT2Touch/blob/ipad/docs/openrct2-ipados-BUILD-PLAN.md)). For **ROC Arcade (`#28437`)**, OpenRCT2's `QuickJS-NG` boundary, headless CLI screenshot automation, and real-world multiplayer desync bug history provide directly reusable design patterns.

## 2. 2026 Verified Release Timeline

| Date                 | Project / Version                                                                                                                                             | Verified Highlights                                                                                                                                                                                                                                                                                                                                                                      |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Jan 1 – Feb 19, 2026 | **OpenTTD `15.0` → `15.2`** ([SteamDB](https://steamdb.info/patchnotes/21359667/))                                                                            | Replaced multiplayer company passwords with explicit player invites from the Online Players list; automatic fallback font loading for non-ASCII chat/player names; infinite-water island edges; wetlands; bridges over stations/locks/docks; NewGRF multi-railtype trains; `15.1`–`15.2` fixed FluidSynth, badge filters, and macOS ≥2× HiDPI startup crash                              |
| Apr 12, 2026         | **OpenRCT2 `v0.5.0`** ([Release Notes](https://outof.games/news/8923-openrct2-version-050-has-released-spinning-cars-and-quarter-helixes-added/))             | Replaced Duktape with **`QuickJS-NG`** (`#23465`, ES6+ plugins, no JIT); Android builds dropped manual copying of OpenRCT2 language/data files (requiring only user-owned RCT2 files); ported final missing RCT1 vehicle (Spinning Cars) and quarter helixes; fixed Windows release installer signing (`#26118`)                                                                         |
| Sep 6, 2026          | **OpenRCT2 `v0.5.5`** ([Releases](https://github.com/OpenRCT2/OpenRCT2/releases))                                                                             | Plugin graph API (`PathNavigator` & `PathConnection`, `#26423`); plugin map resize hook (`#26827`); fixed multiplayer desync when placing track designs (`#26605`) and software-renderer transparent plugin sprites (`#27023`)                                                                                                                                                           |
| Dec 6, 2026          | **OpenRCT2 `v0.5.8`** ([Blog](https://openrct2.io/blog/2026/12/openrct2-v0.5.8-released), [Changelog](https://openrct2.io/download/changelog/release/v0.5.8)) | Plugin audio playback API (`#27442`), `RideSetVisibilityAction` / `ScenerySetRestrictedAction` (`#27279`), CLI track-design screenshot command (`#27420`), update/paint cache-miss reductions (`#27407`), fixed network desync from viewing track designs (`#27134`); ships Windows x64/ARM64, Linux AppImage/tarballs, macOS universal, and Android APK (`OpenRCT2-v0.5.8-android.apk`) |

## 3. Core Architecture, Sandboxing & Failure Modes

### 3.1 `QuickJS-NG` No-JIT Sandbox vs. Native DLL Plugins

Unlike `osu!lazer`'s unsandboxed desktop-only `.dll` rulesets, OpenRCT2 embeds vendored **`QuickJS-NG`** (`src/thirdparty/quickjs-ng/`) as an interpreted ES6+ sandbox:

- **Portability without JIT entitlements:** Runs identically across Windows x64/ARM64, Linux, macOS, Android, and experimental iPadOS builds without `MAP_JIT` / W^X exemptions.
- **Explicit capability exposure:** Game mutations are exposed incrementally through typed host actions (`RideSetVisibilityAction`, `ScenerySetRestrictedAction`, `PathNavigator`, audio playback `#27442`), keeping plugin state marshaled through the engine's action layer rather than raw memory pointers.

### 3.2 Real-World Lockstep Desync & Packaging Failure Modes

Even in a mature deterministic C++ engine, 2026 bug reports highlight three subtle failure classes:

1. **UI/Preview Side-Effect Desyncs (`#26605`, `#27134`):** Simply _viewing_ or placing a track design preview triggered multiplayer network desyncs—proving that read-only UI preview paths must never mutate shared simulation RNG or cached entity state.
2. **Renderer Parity Gaps (`#27023`):** Transparent plugin sprites failed specifically in software rendering mode while working in hardware mode, underscoring why dual-renderer hosts need automated headless golden-frame tests in both modes (e.g., via OpenRCT2's CLI screenshot command `#27420`).
3. **Mobile Memory Ceilings & Input Adaptation:** Community iPadOS porting notes ([OpenRCT2Touch](https://github.com/chrissotraidis/OpenRCT2Touch/blob/ipad/docs/openrct2-ipados-BUILD-PLAN.md)) highlight that desktop-scale simulation parks can trigger mobile OOM kills under long sessions and require software framebuffer upload via Metal/SDL textures plus dedicated touch affordances (two-finger pan, confirm-on-place).
4. **Release Signing & Packaging Hygiene (`#26118`):** Even mature projects can regress release installer signing (`#26118`), reinforcing CI verification of signatures and SHA-256 manifests (`sha256sums.txt`) before publishing binaries.

### 3.3 License & Clean-Room Asset Boundary

- **OpenRCT2 (GPLv3)** and **OpenTTD (GPLv2)** keep proprietary original game data completely outside their repos; OpenRCT2 loads user-supplied RCT2 (and optional RCT1) installs, while OpenTTD pairs with open-source OpenGFX/OpenSFX/OpenMSX assets.
- Both licenses are copyleft (GPLv2/GPLv3), so **ROC Arcade (`#28437`)** should treat them strictly as architectural references and never copy code into MIT/Apache-2.0 hosts.

## 4. Concrete Relevance to ROC Arcade (`#28437`) & `id`

1. **No-JIT Bytecode/Wasm Cartridge Execution:** OpenRCT2's move from Duktape to **`QuickJS-NG`** validates that a fast, no-JIT interpreter (or interpreted Wasm via `wasmi` / `Pulley`) eliminates mobile W^X/JIT entitlement blockers while preserving portable scripting across Android, iOS, desktop, and browser.
2. **Strict Separation of Preview UI vs. Simulation State:** ROC Arcade's host and rollback/lockstep cartridges should enforce immutable read-only views for UI previews, replays, and level inspectors so inspecting a cartridge or track never mutates deterministic simulation state (`#27134`).
3. **Headless CLI Screenshot Testing (`#27420`):** Expose a first-class `roc-arcade screenshot <cartridge> <frame>` CLI subcommand to run automated golden-frame regressions across both software and GPU backends in Nix CI.
4. **Invite-Based Multiplayer Over Shared Passwords (OpenTTD `15.0`):** For `id`-backed ROC Arcade lobbies, prefer cryptographic peer invitations (via `id` / Iroh node IDs) over legacy shared room passwords.

## 5. Related Research Catalog Notes

- [OpenRA 2026 Playtests: .NET 10, ARM64, Fixed-Point Lockstep, and GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [Luanti 5.10–5.18.1: Voxel Platform, Mod Sandbox, SSCSM, and Wasm OPFS](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)
- [EasyRPG Player 0.8.2: `liblcf`, SDL3, OpenRTP, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
- [ScummVM 2026 CalVer (`2026.1`–`2026.4`): MetaEngine, OSystem, and Event Recorder](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
- [Cemu 2.4–2.6 & May 2026 Release Supply-Chain Compromise: Immutable Binary Lessons](./cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md)
- [SDL3 3.4: `SDL_GPU` API, App Callbacks, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
