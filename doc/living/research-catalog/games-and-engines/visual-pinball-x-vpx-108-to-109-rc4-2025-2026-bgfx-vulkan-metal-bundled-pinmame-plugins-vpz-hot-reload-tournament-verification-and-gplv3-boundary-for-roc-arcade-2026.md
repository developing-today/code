# Visual Pinball X (VPX 10.8.0–10.9.0 RC4, 2025–2026): BGFX Default Renderer (Vulkan/Metal/D3D12/WebGPU), Bundled PinMAME/B2S/PUP/DOF Plugin ABI, VPZ Hot-Reload, Tournament Verification, and GPLv3+ Boundary for ROC Arcade

- **Catalog Lane**: Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Active Reference Deep-Dive (Verified December 26, 2026)
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **License & Copyleft Boundary**: **GPLv3+** (migrated from legacy Visual Pinball license by October 2025 for the vast majority of files; study architecture and contracts only—do not copy code into permissive ROC Arcade crates).

## Executive Summary

Between **VPX `10.8.0`** (January 2025) and **`10.9.0` Release Candidate 4** (December 2026), **Visual Pinball X (`vpinball/vpinball`)** completed the most sweeping architectural modernization in its 25-year history. What began as a Windows-only DirectX 9 pinball table simulator scripted in Visual Basic Script (VBS) with a fragile constellation of separate Windows COM components (VPinMAME, B2S Server, PinUP Popper/PUP, DMDext, DOF) has been rebuilt into a **single cross-platform, multithreaded C++ arcade engine** targeting **Windows, Linux (x64/ARM, Raspberry Pi, RK3588), macOS, iOS/iPadOS, Android, Meta Quest, and WebAssembly** ([vpinball/vpinball README](https://github.com/vpinball/vpinball)).

For **ROC Arcade (`#28437`)**, VPX `10.9.0` offers five unusually concrete architectural lessons that directly parallel cabinet, cartridge, and multi-screen arcade host design:

1. **BGFX default renderer with decoupled simulation & Vulkan frame pacing**: Legacy DirectX 9 and OpenGL builds are deprecated in favor of **BGFX** (Vulkan, Metal, DirectX 11/12, OpenGL/ES, WebGPU), decoupling rendering from gameplay across CPU cores for low, stable input latency, Variable Refresh Rate (VRR) displays, and Vulkan frame pacing ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases); [Arcade Punks — VPX 10.9.0 Beta 2](https://www.arcadepunks.com/visual-pinball-x-10-9-0-beta-2-bundled-pinmame-b2s-and-pup-plus-a-built-in-frontend/)).
2. **Bundled plugin pipeline with shared opaque BGRA surface ABI**: PinMAME (`libPinMAME`), B2S backglass, PUP, AltSound, FlexDMD, Serum DMD colorizer, and early Direct Output Framework (DOF for shakers, fans, lights) now ship in-box as plugins, sharing a zero-conversion **opaque BGRA texture/display format** across ancillary displays—plus support for bundling external out-of-tree plugins on iOS, Android, and Web ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)).
3. **VPZ folder-pack hot-reload & atomic save safety**: After `10.9.0 Beta 1` (Dec 7, 2026) had to be pulled due to a critical VPZ file-handling bug, `Beta 2` through `RC 4` hardened atomic saving (a failed save never corrupts an existing file; folder packs only overwrite an existing pack or empty directory) and added **undoable VPZ hot-reload** that never clobbers unsaved script edits ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)).
4. **Built-in multi-screen cabinet frontend + ImGui Live Editor (`F12`)**: Launching VPX without a table opens a first-party YAML-themed table wheel with filters, attract mode, ancillary display test-card previews, and self-capture of table stills/videos, while pressing `F12` mid-game opens a realtime ImGui Live Editor for cabinet playtest tweaks ([Arcade Punks — VPX 10.9.0 Beta 2](https://www.arcadepunks.com/visual-pinball-x-10-9-0-beta-2-bundled-pinmame-b2s-and-pup-plus-a-built-in-frontend/)).
5. **Tournament mode & locked-table integrity verification**: Tournament files verify that both the table data and its scripts are unmodified, and locked tables enforce author difficulty while blocking ball control, outliner edits, and custom user physics sets ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)).

## 1. Architecture & 2025–2026 Release Evolution (`10.8.0` -> `10.9.0 RC4`)

Visual Pinball was originally created by Randy Davis, open-sourced in 2010, and today preserves **over 1,100 real/unique pinball machines from ~100 manufacturers** alongside **over 700 original creations** (more than 3,500 total released tables including mods and variants) ([vpinball/vpinball README](https://github.com/vpinball/vpinball)).

### Release Timeline & Failure-Mode Recovery

| Milestone | Date | Key Architectural Change / Operational Lesson |
| --- | --- | --- |
| **VPX `10.8.0`** | Jan 2025 | Last major stable release built around separate DX9/OpenGL backends and external VPinMAME/B2S installs; Reinhard tonemapping default before AgX additions ([Changelog.txt](https://github.com/vpinball/vpinball/blob/master/docs/Changelog.txt)). |
| **License Migration** | Oct 2025 | Vast majority of source files migrated from the legacy Visual Pinball license to **GPLv3+** ([vpinball/LICENSE](https://github.com/vpinball/vpinball/blob/master/LICENSE)). |
| **VPX `10.9.0 Beta 1`** | Dec 7, 2026 | First public 10.9 build; **all downloads pulled** after a critical bug in the new VPZ file-handling path ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)). |
| **VPX `10.9.0 Beta 2`** | Dec 12–20, 2026 | Replaced Beta 1 with atomic safer saving, restored tournament verification, Vulkan frame pacing via BGFX update, and bundled plugins ([Arcade Punks](https://www.arcadepunks.com/visual-pinball-x-10-9-0-beta-2-bundled-pinmame-b2s-and-pup-plus-a-built-in-frontend/)). |
| **VPX `10.9.0 RC1–RC4`** | Dec 2026 | Shared opaque BGRA plugin display format, FlexDMD parity fixes (requiring 1/25 DMD and 1/2 segment brightness rescaling from Beta 1/2), restored Android 13 & Windows 8/8.1 compatibility, out-of-tree plugin bundling for iOS/Android/Web, and Live Editor locked-table save/playtest fixes ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)). |

## 2. Rendering, Physics, Input & Cabinet Multi-Screen Pipeline

### BGFX & Decoupled Simulation Loop

- **Single cross-API renderer**: BGFX replaces platform-divergent DX9 and OpenGL codepaths, targeting **Vulkan, Metal, DirectX 11/12, OpenGL/ES, and WebGPU**. WCG/HDR rendering is currently supported via the BGFX D3D11/12 build ([vpinball/vpinball README](https://github.com/vpinball/vpinball)).
- **Latency & frame pacing**: The multithreaded engine decouples rendering from gameplay simulation across CPU cores to keep flipper input latency low and stable, adding **VRR display support** and **Vulkan frame pacing** (plus Wayland/Mesa fixes in RC builds) ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)).
- **Physical cabinet model**: In `10.9.0`, nudging runs through a simulated physical cabinet model regardless of whether input comes from keyboard keys, a gamepad stick, or a physical hardware accelerometer, and the **tilt plumb bob** is simulated directly inside the physics engine with a live tuning overlay ([Arcade Punks — VPX 10.9.0 Beta 2](https://www.arcadepunks.com/visual-pinball-x-10-9-0-beta-2-bundled-pinmame-b2s-and-pup-plus-a-built-in-frontend/)).
- **Unified SDL input & OpenXR VR**: All input now routes through **SDL** (supporting multi-bindings per action, button combinations, and staged flippers configured in-game), while VR was rewritten on **OpenXR** with Linux and macOS support and VR controller nudging/plunger input ([Arcade Punks — VPX 10.9.0 Beta 2](https://www.arcadepunks.com/visual-pinball-x-10-9-0-beta-2-bundled-pinmame-b2s-and-pup-plus-a-built-in-frontend/)).

### Bundled Plugin Pipeline & Ancillary Displays

Virtual pinball cabinets drive multiple synchronized displays (playfield, backglass, DMD/alphanumeric score display, topper) plus physical solenoids/shakers/LEDs. VPX `10.9.0` eliminates the historical Windows COM registry sprawl by bundling:

- **Emulation & media**: `PinMAME` (via `libPinMAME`, with Windows fallback to existing VPinMAME folders), `B2S` backglass, `PUP` video packs, `AltSound`, `FlexDMD`, `Serum` DMD colorizer (note: legacy `.cRZ` and `.PAC` formats dropped in favor of Serum or VNI/PAL; colorizations can now drive speaker lights), and an early port of **DOF (Direct Output Framework)** ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases); [r/virtualpinball VPX 10.9.0 Beta thread](https://www.reddit.com/r/virtualpinball/comments/1yfzsa0/vpx_1090_beta_prerelease/)).
- **Zero-copy display handoff**: RC2 introduced a **shared opaque BGRA texture/display format** across the plugin pipeline so 32-bit color sources avoid per-frame pixel format conversions, and ancillary displays clear properly when content ends instead of freezing stale frames ([vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases)).

## 3. Cross-Platform, Android, and WebAssembly Implications

| Target Platform | VPX 10.9.0 Support & Packaging Notes | Relevance to ROC Arcade & `id` |
| --- | --- | --- |
| **Linux / SBCs** | Native x64 and ARM builds including **Raspberry Pi** and **RK3588**, plus Vulkan/Wayland/Mesa BGFX fixes and OpenXR VR. | Validates BGFX/Vulkan + SDL input on low-cost ARM cabinet appliances alongside Batocera/muOS. |
| **Android & iOS** | Free App Store and Play Store builds; RC builds restored **Android 13** support and enabled **out-of-tree plugin bundling** for custom mobile builds. | Demonstrates how a single C++ core + plugin registry can ship on mobile without dynamic plugin loading violations. |
| **WebAssembly (Web)** | Browser target via WebAssembly + BGFX WebGPU/GLES, with out-of-tree plugin bundling at build time. | Confirms that static/build-time plugin composition is the clean escape hatch when Wasm/iOS prohibit arbitrary runtime shared-library loading. |
| **Windows** | Recommended 64-bit BGFX standalone build; experimental ARM64; Windows 8/8.1 restored in RC. | Shows how a legacy Windows-centric ecosystem can deprecate DX9 without breaking backward compatibility for 3,500+ existing tables. |

Sources: [vpinball/vpinball README](https://github.com/vpinball/vpinball), [vpinball GitHub Releases](https://github.com/vpinball/vpinball/releases).

## 4. Concrete Relevance & Design Lessons for ROC Arcade (`#28437`)

1. **Atomic cartridge/pack saves + undoable hot-reload**: VPX's Beta 1 VPZ rollback and Beta 2 recovery illustrate a strict rule ROC Arcade's cartridge author tools should adopt from day one: write-to-temp + atomic rename so a failed save never corrupts a cartridge, refuse to overwrite non-empty non-pack directories, and treat external file changes as undoable hot-reload events that never overwrite unsaved in-editor script buffers.
2. **Tournament / competitive integrity contract**: VPX's tournament mode (verifying table + script immutability) and locked-table mode (disabling debug ball control, outliner edits, and custom physics overrides) map cleanly to ROC Arcade's planned **hardcore / leaderboard cartridge mode**—signing or hashing both cartridge bytecode/assets and host physics config before accepting leaderboard scores.
3. **Shared opaque BGRA ancillary-display surface**: For ROC Arcade cabinet builds (marquee, secondary score/DMD strip, dual-screen handhelds), adopting a single canonical pixel format (opaque BGRA/RGBA8) across host and plugin/overlay pipelines avoids per-frame conversion overhead and stale-frame bugs on scene teardown.
4. **Built-in YAML-themed frontend with live test-card previews**: Embedding a minimal, zero-external-dependency cabinet launcher (with YAML themes, attract mode, and display-profile rotation test cards) removes the setup friction that historically required third-party Windows frontends.
5. **Strict GPLv3+ clean-room boundary**: Because VPX migrated to **GPLv3+** by October 2025, ROC Arcade hosts and `id` crates must treat VPX strictly as a design/architecture reference—never copying VPX physics, shader, or plugin C++ code into permissive repositories.

## Related Catalog Entries

- [exA-Arcadia and JVS/JAMMA Arcade Hardware Standards (2025–2026): 1-Frame I/O, 4-Slot Cartridges, and 60Hz Cabinet Contracts](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [MAME (`0.285`–`0.289`) and FBNeo / Fightcade (2026): C++20, Lua Plugins, CHD Preservation, and GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [Batocera Linux (`v43` Glasswing to `v44` Malachite): Wayland `labwc`, Lightguns, and Cabinet Appliance Architecture for ROC Arcade](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
- [ES-DE (`3.3`–`3.5.0`): Multi-System Frontend, `gamelist.xml`, Dual-Screen Companion, and Android Licensing for ROC Arcade](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
- [SDL3 (`3.4`, 2026): `SDL_GPU` API, App Callbacks, Vulkan/D3D12/Metal, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
