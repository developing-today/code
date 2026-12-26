# UZDoom `5.0.0`–`5.0.3` (Oct 2025 GZDoom Fork): ZScript `5.0`, MBF21/ID24 Cross-Port Standards, Parser Security Fixes, and GPLv3+ Governance for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b081`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: `doc/roc-arcade-program/`, ROC Arcade Catalog (`#28437`), content-vs-engine packaging (IWAD/PK3/UMAPINFO), untrusted-mod parser hardening, deterministic replay vs. feature-engine split, and GPLv3+/MIT tooling boundaries
- **Related catalog notes**:
  - [Cemu `2.4`–`2.6` and May 2026 GitHub Release Supply-Chain Compromise: Immutable Binary Lessons](./cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md)
  - [EasyRPG Player `0.8.2` "Haste" (Dec 2026): `liblcf`, SDL3, Maniac Patch, OpenRTP, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
  - [`mkxp-z` `2.4.2`: RGSS, MRI Ruby, ANGLE, Mega Surface, Android 16 KB, and GPLv2/GPLv3 OpenSSL Boundary](./mkxp-z-242-rgss-mri-ruby-angle-mega-surface-android-16kb-and-gplv2-gplv3-openssl-boundary-for-roc-arcade-2026.md)
  - [PICO-8 `0.2.6`–`0.2.7` (2024–2026): Untrusted Cart Security Patch, Z8Lua, and Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [ScummVM 2026 CalVer (`2026.1`–`2026.4`): MetaEngine, OSystem, Event Recorder, and Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)

## Executive Summary

On **October 14, 2025**, active ZDoom/GZDoom maintainers forked **`UZDoom/UZDoom`** (_Ultimate ZDoom_, GPLv3+) following governance and AI-code policy disagreements ([PortVerdict UZDoom vs. GZDoom](https://portverdict.com/vs/uzdoom-vs-gzdoom/); [Skulltag UZDoom Overview](https://www.skulltag.com/doom/source-ports/uzdoom/)). By December 2026, **`ZDoom/gzdoom` is officially archived on GitHub** (`archived: true`, frozen at `g4.14.2` from May 3, 2025), while **UZDoom** is the official continuation hosted on [`zdoom.org`](https://zdoom.org/downloads) and Verified Flathub (`org.zdoom.UZDoom`, 183k+ installs), shipping **`4.14.3`** (Nov 2025) and the **`5.0.0`–`5.0.3`** series (Aug 28 – Sep 23, 2026; [ZDoom Wiki `5.x`](https://zdoom.org/wiki/UZDoom_version_history/5.x); [`UZDoom/UZDoom` Releases](https://github.com/UZDoom/UZDoom/releases)). Four concrete engineering lessons stand out for **ROC Arcade Catalog (`#28437`)**:

1. **Critical Security Patches on Untrusted Mod Parsers (`5.0.0`–`5.0.1`)**: UZDoom `5.0` closed buffer overflows in **DECORATE user variables**, the **multiplayer lobby**, and the **voxel renderer**, plus an out-of-bounds string access in **`MODELDEF` path parsing** (`5.0.1`) — all unpatched in frozen GZDoom `g4.14.2` — and pairs releases with GPG-signed `_release.json.asc` manifests ([`UZDoom/UZDoom` Releases](https://github.com/UZDoom/UZDoom/releases); [PortVerdict](https://portverdict.com/vs/uzdoom-vs-gzdoom/)).
2. **Modular Engine + MIT Rust Scripting Tooling**: While the core C++ engine is **GPLv3+** (`Vulkan`/`OpenGL 4.5` recommended, `GL 3.3` hardware floor, `GLES 2.0` software/simple floor, `ZVulkan`, `ZWidget` [Zlib], `ZMusic`, `acc`), the UZDoom org ships standalone **MIT-licensed Rust** static-analysis tooling — [`UZDoom/zscript_parser`](https://github.com/UZDoom) and `UZDoom/zscdoc` — plus a TypeScript VS Code extension (`UZDoom-VSCode`, MIT), cleanly separating editor/LSP tooling from the GPLv3+ runtime.
3. **Cross-Port Standards (`DEHEXTRA`, `DSDHacked`, `MBF21`, `UMAPINFO`, Partial `ID24`)**: UZDoom supports Doom, Doom II, Heretic, Hexen, Strife, and Freedoom via shared IWAD search paths (`DOOMWADDIR`/`DOOMWADPATH`), drag-and-drop WAD/PK3/DEH/BEX launching (`5.0.1`), and cross-port specs including ID24 intermission screens via `UMAPINFO` ([Doomworld Cross-Port Collab](https://www.doomworld.com/forum/topic/159069-doom-cross-port-collab-compatibility-issues-thread/)).
4. **Explicit Feature-Engine vs. Demo-Exact Engine Boundary**: Like GZDoom, UZDoom **cannot play back bit-exact 1993 Doom or Boom `.lmp` demos** and uses peer-to-peer netcode (up to 64 players) rather than client-server; speedrunning and strict demo preservation remain on **DSDA-Doom `v0.30.2`** and **Woof!** ([PortVerdict](https://portverdict.com/vs/uzdoom-vs-gzdoom/)).

## 1. Architecture: Multi-Backend C++ Engine, IWAD/PK3 Layering & ZScript `5.0`

- **Data-Engine Separation**: Base commercial or open IWADs (`doom.wad`, `doom2.wad`, `freedoom`, `heretic`, `hexen`, `strife`) live in shared `IWADSearch.Directories` (`$DOOMWADDIR`, `$DOOMWADPATH`, `$HOME/.local/share/games/uzdoom`) and are never duplicated per port. Mods overlay declaratively via `.wad`, `.pk3` (ZIP archives), `.deh`/`.bex` patches, and per-IWAD `[*.Autoload]` sections ([Issue `#2027` config layout](https://github.com/UZDoom/UZDoom/issues/2027)).
- **Renderers & Observability**: Four backends (`Vulkan`, `OpenGL`, `GLES`, `Software`) with `5.0.x` adding restructured dynamic light linking, IQM skeletal bones, ZScript Behaviors, `stat rendergraph` frametime visualization (`5.0.2`), and decoupled animation fixes ([`UZDoom/UZDoom` Releases](https://github.com/UZDoom/UZDoom/releases)).
- **Scripting & Cross-Port Standards**: Combines ZDoom's object-oriented **ZScript** and **ACS** bytecode with cross-port declarative standards (`DEHEXTRA`, `DSDHacked`, `MBF21`, `UMAPINFO`, partial `ID24`) that let map authors enforce gameplay intent (e.g., `require`/`allow`/`disallow` for jumping, crouching, and freeaim).

## 2. Comparison: UZDoom `5.0.3` vs. Archived GZDoom `g4.14.2` vs. DSDA-Doom / Woof!

| Dimension                   | UZDoom `5.0.3` (Sep 23, 2026)                                                                                                | GZDoom `g4.14.2` (May 2025)                                           | DSDA-Doom `v0.30.2` / Woof!                                        |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------ |
| **Maintenance Status**      | Active official `zdoom.org` continuation; rolling `x-preview` builds through Dec 2026                                        | **Archived** (`ZDoom/gzdoom` read-only on GitHub)                     | Active community-maintained preservation/speedrun ports            |
| **Security & Provenance**   | Patches `5.0` DECORATE/lobby/voxel/MODELDEF overflows; GPG-signed `_release.json.asc`; Verified Flathub                      | Unpatched for `5.0` parser/lobby overflows; unverified legacy Flathub | Focused smaller C/C++ surface; no ZScript VM                       |
| **Scripting & Standards**   | **ZScript 5.0**, ACS, UDMF, MBF21, UMAPINFO, partial ID24, 3D floors, Vulkan                                                 | ZScript 4.14, ACS, UDMF, MBF21                                        | Strict Vanilla/Boom/MBF21/ID24; **bit-exact `.lmp` demo playback** |
| **Multiplayer & Platforms** | Up to 64-player P2P; Win x64, macOS ARM64 DMG, Linux x86_64 AppImage/Flatpak; **no official Wasm/Android/Intel Mac/Win ARM** | Frozen                                                                | Demo-centric / traditional netplay                                 |

## 3. Verified Failure Modes, Packaging Caveats & Security Lessons

1. **Major-Version Save-State Breakage**: Serialized saves from `g4.14.2` / `4.14.3` do not transfer reliably into `5.0.x`, and `5.0.3` shipped one day after `5.0.2` specifically to fix a save-loading regression ([`UZDoom/UZDoom` Releases](https://github.com/UZDoom/UZDoom/releases); [PortVerdict](https://portverdict.com/vs/uzdoom-vs-gzdoom/)).
2. **Untrusted Mod / Asset Parsers Are High-Risk Attack Surfaces**: Even mature C++ game engines suffer memory-corruption bugs in mod parsers (`DECORATE`, `MODELDEF`, voxel renderer, multiplayer lobby). Running third-party cartridges/mods in native C++ without memory-safe parsers or sandboxing exposes players to RCE.
3. **Platform Coverage Gaps (`5.0.3`)**: Official `5.0.3` lacks Intel Mac, Windows ARM64, first-party Android APKs, and WebAssembly builds; known `5.0` issues include a crash when `i_discordrpc=true` and macOS audio glitches ([`UZDoom/UZDoom` Releases](https://github.com/UZDoom/UZDoom/releases); [Skulltag](https://www.skulltag.com/doom/source-ports/uzdoom/)).
4. **Upstream Governance & Bus-Factor Risk**: The Oct 2025 GZDoom -> UZDoom split shows how governance or AI-policy disputes can freeze a flagship upstream repo overnight; Verified Flathub ownership, GPG release manifests, and clean separation of user IWAD data made side-by-side migration painless.

## 4. Fact vs. Community Claim vs. Speculation

- **Verified facts**: UZDoom forked from GZDoom on Oct 14, 2025 under GPLv3+; `ZDoom/gzdoom` is archived at `g4.14.2`; UZDoom shipped `5.0.0` (Aug 28, 2026) through `5.0.3` (Sep 23, 2026) with DECORATE/lobby/voxel/MODELDEF overflow fixes, GPG-signed manifests, Verified Flathub (`org.zdoom.UZDoom`), and MIT Rust `zscript_parser`/`zscdoc` repos; no vanilla `.lmp` demo compatibility; no official Intel Mac, Windows ARM, Android, or Wasm `5.0.3` builds.
- **Community claims**: "Effortless setup and smooth performance" and "most GZDoom mods load unchanged" (mod authors still must verify post-fork behavior).
- **Speculation / open questions**: Whether UZDoom will ship full ID24 compliance and ARM64 Linux/Android/Windows builds in `5.1+`, and whether `UZDoom/zscript_parser` (Rust) will evolve into a reusable static security linter for untrusted `.pk3` mods.

## 5. Concrete Relevance to ROC Arcade Catalog (`#28437`)

1. **Decouple Immutable Base Assets from Engine & Mod Overlays**: Follow Doom's `IWAD` + `PWAD`/`.pk3` + `UMAPINFO` model in ROC Arcade so users store base game assets once and switch hosts/engines without duplicating data or losing provenance.
2. **Tag Deterministic-Replay vs. Unconstrained-Feature Cartridges Explicitly**: Like Doom's clean boundary between `UZDoom` (rich ZScript/Vulkan, no `.lmp` demo sync) and `DSDA-Doom`/`Woof!` (strict deterministic `.lmp` playback), ROC Arcade's catalog schema should declare whether a cartridge supports deterministic replay/rollback (`GGRS`) and version its save-state schema so host upgrades never silently corrupt mid-run saves.
3. **Keep Cartridge Tooling & Linters Permissively Licensed (MIT/Apache-2.0) in Rust**: UZDoom's split between GPLv3+ C++ runtime and MIT Rust `zscript_parser`/`zscdoc` validates keeping ROC Arcade's schema parsers, validators, and LSPs permissively licensed and memory-safe — eliminating the C++ parser overflow class (`DECORATE`/`MODELDEF`/voxel) on untrusted community cartridges.
4. **Ship Signed Release Manifests**: Adopt UZDoom's GPG-signed `_release.json.asc` pattern alongside our Cemu supply-chain lessons for all ROC Arcade host binaries.

## References

1. [GitHub — `UZDoom/UZDoom` Releases (`5.0.0`–`5.0.3` security fixes, `MODELDEF` OOB fix, `stat rendergraph`, known issues)](https://github.com/UZDoom/UZDoom/releases)
2. [GitHub — `UZDoom` Organization (`UZDoom`, `zscript_parser` [Rust/MIT], `zscdoc` [Rust/MIT], `ZWidget`, `ZVulkan`, `ZMusic`, `acc`)](https://github.com/UZDoom)
3. [ZDoom Official Downloads — UZDoom as current primary port & hardware requirements](https://zdoom.org/downloads)
4. [ZDoom Wiki — _UZDoom version history / 5.x_ (`5.0.0` Aug 28 – `5.0.3` Sep 23, 2026)](https://zdoom.org/wiki/UZDoom_version_history/5.x)
5. [PortVerdict — _UZDoom vs GZDoom (2026): Fork Verdict & Mods_ (Oct 14, 2025 split, `ZDoom/gzdoom` archival, Verified Flathub, save migration & DSDA-Doom boundary)](https://portverdict.com/vs/uzdoom-vs-gzdoom/)
6. [Skulltag — _UZDoom: Download, Setup & What Changed From GZDoom (2026)_ (64-player P2P, DEHEXTRA/DSDHacked/MBF21/UMAPINFO/ID24, platform matrix)](https://www.skulltag.com/doom/source-ports/uzdoom/)
7. [Doomworld — _[Doom Cross Port Collab] Compatibility issues thread_ (Jul–Sep 2026, UZDoom ID24 intermission screens & UMAPINFO movement flags)](https://www.doomworld.com/forum/topic/159069-doom-cross-port-collab-compatibility-issues-thread/)
8. [GitHub — `UZDoom/UZDoom#2027` (`uzdoom.ini` IWAD/FileSearch/Autoload config structure, Oct 30, 2026)](https://github.com/UZDoom/UZDoom/issues/2027)
