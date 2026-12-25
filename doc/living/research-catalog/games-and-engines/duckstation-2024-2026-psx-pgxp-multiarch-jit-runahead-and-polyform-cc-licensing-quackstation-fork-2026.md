# DuckStation (2024–Dec 2026): PlayStation 1 Multi-Arch JIT, PGXP, Runahead & the GPLv3 → CC-BY-NC-ND Licensing Split (QuackStation)

- **Slug**: `duckstation-2024-2026-psx-pgxp-licensing`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [DuckStation PGXP & Runahead vs. QuackStation FOSS Packaging for ROC Arcade](./duckstation-pgxp-and-runahead-vs-quackstation-foss-packaging-for-roc-arcade-2026.md)
  - [mGBA (`0.10.5` -> `0.11`, 2025–2026)](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
  - [RPCS3 (2025–2026): 80% PS3 Playable & Namco System 357/369](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)

## 1. Executive Summary & Evolution (2024–Dec 2026)

**DuckStation** (authored by Connor McLaughlin / `stenzek`) is the benchmark modern PlayStation 1 (PSX) emulator for Windows, Linux, macOS, and Android, pairing a clean C++ core with both a Qt desktop UI and a Dear ImGui fullscreen/TV frontend ([`stenzek/duckstation`](https://github.com/stenzek/duckstation)). Across 2025–2026, DuckStation remained actively updated on a rolling release cadence (commits signed through December 23, 2026), refining SPIR-V translation, PGXP-with-runahead stability, lightgun timing, and widescreen patch automation ([`stenzek/duckstation` Releases](https://github.com/stenzek/duckstation/releases)).

Equally consequential for open-source preservation is DuckStation's **licensing trajectory**: on September 1, 2024 (`9ca6b543`), the project switched from **GPLv3** to **PolyForm Strict 1.0.0** and subsequently to **CC-BY-NC-ND** — leading Flathub to deprecate its package in late October 2025 and prompting the **QuackStation** GPLv3 hard fork on October 30, 2025 ([`cameronbosch/quackstation`](https://github.com/cameronbosch/quackstation)).

## 2. Architecture & Technical Highlights

### 2.1 Four-Architecture MIPS R3000A Recompiler/JIT

DuckStation targets **x86-64, AArch32/armv7, AArch64/ARMv8, and RISC-V/RV64** with native JIT backends, enabling full-speed PSX emulation even on low-power ARM handhelds and single-board computers ([`stenzek/duckstation`](https://github.com/stenzek/duckstation)). Late-2026 fixes include MIPS `mthi`/`mtlo` register-field encoding (`91da108`), `lwl`/`lwr` load-delay handling across block boundaries (`dc98bb1`), and GameDB per-title recompiler ICache enforcement (e.g., _Tomba!_) ([`stenzek/duckstation` Releases](https://github.com/stenzek/duckstation/releases)).

### 2.2 PGXP, Hardware Renderers & Software Accuracy

Original PSX hardware lacked a hardware Z-buffer and snapped vertices to integer screen coordinates, causing signature polygon wobble and affine texture warping. DuckStation's **PGXP (Parallel/Precision Geometry Transform Pipeline)** intercepts GTE fixed-point transforms in parallel with floating-point coordinates to provide:

- Sub-pixel geometry precision, perspective-correct texturing, and depth-buffer emulation.
- Accurate PSX semi-transparency blending via **Rasterizer Order Views (ROV) / Fragment Shader Interlock (FSI)** across **D3D11, D3D12, OpenGL, Vulkan, and Metal**, backed by a vectorized multi-threaded software renderer for edge-case titles.
- Dec 2026 GPU updates preserve SPIR-V stage interfaces for HLSL (`217cfdd`), optimize SPIR-V→GLSL translation (`629c9ce`), add a TIM texture replacement name generator (`0d7d4b7`), and extend `EnableWithWidescreen` + auto-enable PGXP patches (`#3845`).

### 2.3 Runahead, Rewind, Lightguns & RetroAchievements

- **Runahead & Rewind**: Dec 2026 refactored rewind/runahead storage (`71b03e8`) and fixed a hotkey crash when toggling PGXP while runahead is active (`34b31b4`).
- **Arcade Lightguns**: Recent commits tightened **Justifier** IRQ line timing at display edges/borders (`5d85176`, `79cf2b6`) and fixed **GunCon** held-trigger release when firing off-screen (`b8a7c66`) and GPU lightgun Y-line rounding (`ccef2fb`).
- **RetroAchievements**: Ships integrated `rcheevos` (`35a791f`) and a community cheat/patch database (`duckstation/chtdb`).

## 3. Licensing Shift & Governance Failure Mode

| Milestone                         | Date          | Impact on Ecosystem                                                                                                                                          |
| :-------------------------------- | :------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **GPLv3 → PolyForm Strict 1.0.0** | 2024-09-01    | Converted DuckStation from OSI-approved FOSS to source-available non-commercial; blocked downstream redistribution/forking under GPLv3                       |
| **Switch to CC-BY-NC-ND**         | Post-Sep 2024 | Content-oriented non-derivative license incompatible with Linux distro packaging & downstream FOSS patches                                                   |
| **Flathub Deprecation**           | Late Oct 2025 | Flathub marked the DuckStation package deprecated and stopped updates                                                                                        |
| **QuackStation Fork**             | 2025-10-30    | Hard-forked from Leah Rowe's archived final GPLv3 snapshot (`codeberg.org/vimuser/duckstation`) with new branding/logo to preserve a FOSS Linux PSX emulator |

_Fact vs. Community Commentary_: The license commits (`9ca6b543`), Flathub deprecation, and QuackStation fork creation are verified facts ([`cameronbosch/quackstation`](https://github.com/cameronbosch/quackstation)); interpersonal friction assessments belong strictly to community commentary and should be separated from the concrete legal/packaging takeaway.

## 4. Cross-Platform, Wasm & Android Implications

- **Desktop & Mobile**: First-class prebuilt releases for Windows (`x64`, `x64-sse2`, `ARM64`), Linux AppImage (`x64`, `arm64`, `armhf`, Ubuntu 22.04+ baseline), macOS Universal (`11.0+`), and Android on Google Play (`armv7`, `AArch64`, `x86_64`) ([`stenzek/duckstation` Releases](https://github.com/stenzek/duckstation/releases)).
- **Wasm**: Not a browser/Wasm target; C++ JIT + desktop GPU APIs require native execution.

## 5. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

- **Runahead + Rewind Storage Architecture**: DuckStation's separation of fast deterministic state snapshots for runahead vs. ring-buffered rewind directly informs ROC Arcade's host loop design for low-latency web/Android input.
- **Per-Game Compatibility Metadata (`GameDB`)**: Declarative overrides (`EnableWithWidescreen`, ICache flags, RAM/VRAM patch gating until reset) provide a clean pattern for ROC Arcade cartridge manifest overrides.
- **License Hygiene**: DuckStation's relicensing underscores why `developing-today/code` and ROC Arcade dependencies must be audited for OSI-approved licenses and clean CLA/contributor policies before bundling into Nix/Flatpak/Android distributions.

## 6. Primary Citations

- [`stenzek/duckstation` GitHub Repository](https://github.com/stenzek/duckstation)
- [`stenzek/duckstation` Releases (Dec 2026 rolling builds)](https://github.com/stenzek/duckstation/releases)
- [`cameronbosch/quackstation` — GPLv3 Fork & Licensing History](https://github.com/cameronbosch/quackstation)
